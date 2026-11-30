//! The snap points, edges and circles of exact parts, kept across revisions
//! while a part's mesh and the turn and scale of its placement stay the same.
//! An edit of one part rebinds every package to the new revision and a move
//! changes only where a part is, so the other parts, and a moved one, keep
//! their snaps instead of building them again: for the whole 655k-triangle
//! reference import that took ~0.7 s, and the first click after any edit
//! waited for it. Only a move is reused: a part that is turned or scaled
//! builds its snaps again, because they and their groups' boxes are kept
//! turned and scaled, and only a move can be added to them afterwards.

use super::{SNAP_GROUP_SIZE, SceneSnapGeometry};
use crate::{ExactBodyPackage, SelectionId, Vec3};
use ketchup_model::document::{DefinitionId, FeatureId, InstancePath, Transform};
use ketchup_model::exact_product::{BodyResultIdentity, ExactResultKey};
use ketchup_rejection::{Reason, dropped};
use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError, mpsc};
use std::time::{Duration, Instant};

/// One part's snaps, empty until they are built.
pub(super) type SharedPartSnaps = Arc<PartSnaps>;

/// How long a click waits for other threads, from when it began, before it
/// does their work itself. In bg160 a part of 5,828 triangles built in
/// ~11 ms, and a click's own builds took at most 12.2 ms on the busy
/// machine, while a click behind a build thread that went off the CPU
/// waited 114 ms. The one deadline holds for the store's thread answering
/// the slot's ask and for the builds of the parts, so a click never waits
/// 15 ms twice; a part's build is also waited for while it runs no longer
/// than `build_budget` of the part.
pub(super) const STALL_BUDGET: Duration = Duration::from_millis(15);

/// A part's build gets `STALL_BUDGET` for each this many triangles.
const BUDGET_TRIANGLES: usize = 5_800;

/// How long a build of a part of `triangles` may run before it has
/// stalled: `STALL_BUDGET` for each `BUDGET_TRIANGLES`, at least one. The
/// largest part of the reference import, 145,285 triangles, gets 390 ms,
/// so a click soon after its edit waits for the rest of its build instead
/// of building it again on the UI thread.
fn build_budget(triangles: usize) -> Duration {
    let shares = triangles.div_ceil(BUDGET_TRIANGLES).max(1);
    STALL_BUDGET * u32::try_from(shares).unwrap_or(u32::MAX)
}

/// Runs a click's `wait` for another thread, which ends by `deadline`.
#[cfg(not(test))]
pub(super) fn waited<T>(_deadline: Instant, wait: impl FnOnce() -> T) -> T {
    wait()
}

/// Runs a click's `wait` for another thread, which ends by `deadline`, and
/// notes the deadline on this thread.
#[cfg(test)]
pub(super) fn waited<T>(deadline: Instant, wait: impl FnOnce() -> T) -> T {
    CLICK_WAITS.with(|waits| waits.borrow_mut().push(deadline));
    wait()
}

#[cfg(test)]
thread_local! {
    /// The deadline of each wait of a click on this thread.
    pub(super) static CLICK_WAITS: std::cell::RefCell<Vec<Instant>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// A part's snaps and who builds them.
#[derive(Default)]
pub(super) struct PartSnaps {
    built: OnceLock<SceneSnapGeometry>,
    building: Mutex<Building>,
    /// Told when a build on another thread ends, built or panicked.
    ended: Condvar,
    /// Set when no other thread will build them any more: its build ended,
    /// built or panicked, or the store dropped the build unrun. Read by a
    /// hover without the lock.
    settled: std::sync::atomic::AtomicBool,
    /// How many times a click built them.
    #[cfg(test)]
    built_by_click: std::sync::atomic::AtomicUsize,
    /// Told each time a click begins to wait for them.
    #[cfg(test)]
    click_waits: OnceLock<mpsc::Sender<()>>,
    /// Their `build_budget`, set by a test.
    #[cfg(test)]
    budget: OnceLock<Duration>,
}

#[derive(Clone, Copy, Default)]
enum Building {
    #[default]
    Nobody,
    /// On another thread, since then.
    Elsewhere(Instant),
    /// By a click.
    Here,
}

impl PartSnaps {
    pub(super) fn get(&self) -> Option<&SceneSnapGeometry> {
        self.built.get()
    }

    fn building(&self) -> MutexGuard<'_, Building> {
        self.building.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether a thread is to build them now: not when they are built or a
    /// click builds them.
    fn begin_elsewhere(&self) -> bool {
        let mut building = self.building();
        if self.built.get().is_some() || matches!(*building, Building::Here) {
            return false;
        }
        *building = Building::Elsewhere(Instant::now());
        true
    }

    /// Keeps what the thread's build built, unless a click's build finished
    /// first, and tells a waiting click.
    fn end_elsewhere(
        &self,
        built: Result<SceneSnapGeometry, BuildPanicked>,
    ) -> Result<(), BuildPanicked> {
        let kept = built.map(|built| keep(&self.built, built));
        *self.building() = Building::Nobody;
        self.ended.notify_all();
        kept
    }
}

/// A part's snaps are dropped once this many requests that had parts to
/// build did not ask for them. An edit builds its part once however many
/// interaction caches follow it, and a move or an undo builds none, so an
/// undo of up to this many edits finds every part it brings back, and a
/// dragged part does not pile them up.
const KEPT_EDITS: u64 = 4;

/// The occurrence's profile snaps are numbered below this, from 0; its
/// profile circles from 2^31; its bodies by `snap_numbers`.
pub(super) const PART_INDEX_BASE: u32 = 0x4000_0000;
/// Bodies with 2^24 snap numbers each, from `PART_INDEX_BASE`.
const WIDE_BODIES: u32 = 64;
/// Bodies after those with 2^20 numbers each, from 3 * 2^30.
const NARROW_BODIES: u32 = 1024;

/// Where interaction caches get their parts' snaps. Parts missing from it
/// are built on other threads when they are large together, else by the
/// first search that asks. Clones share the snaps.
#[derive(Clone, Default)]
pub(crate) struct SnapPartStore {
    parts: Arc<Mutex<Parts>>,
    /// The store's own thread, which runs `ask`s in order.
    asks: Arc<OnceLock<mpsc::Sender<Ask>>>,
    /// The threads building parts on other threads, started with the first
    /// such part and ending after the last clone.
    builds: Arc<OnceLock<Builds>>,
    /// How many asks were sent.
    #[cfg(test)]
    sent: Arc<std::sync::atomic::AtomicUsize>,
}

/// Work with the store, run on its own thread.
type Ask = Box<dyn FnOnce(&SnapPartStore) + Send>;

#[derive(Default)]
struct Parts {
    /// How many requests had parts to build.
    edits: u64,
    /// Parts by the hash of their key, so a request finds the parts it has
    /// without copying their keys. Two keys with the same hash share an
    /// entry: the newer part replaces the older, built again when asked.
    by_part: BTreeMap<u64, Part>,
    /// Parts waiting to be built on another thread, one per part: a newer
    /// revision of a part replaces the older one.
    waiting: BTreeMap<PartSlot, Job>,
    /// The hash of the key of each part being built on another thread.
    running: BTreeMap<PartSlot, u64>,
    /// How many parts' snaps were asked for that the store did not have.
    started: usize,
    /// How many of them were to be built on another thread.
    started_elsewhere: usize,
    /// How many parts the builds for other threads built.
    #[cfg(test)]
    built_elsewhere: usize,
    /// Starts no build on another thread: a test runs them.
    #[cfg(test)]
    held: bool,
    /// The next build on another thread panics.
    #[cfg(test)]
    panic_next: bool,
    /// The next build on another thread meets a test at the first barrier
    /// once it has begun, and goes on when the test meets it at the second.
    #[cfg(test)]
    stall_next: Option<Arc<[std::sync::Barrier; 2]>>,
    /// Told each time a build on another thread has ended and let go of
    /// its part.
    #[cfg(test)]
    build_ends: Option<mpsc::Sender<()>>,
    /// Goes when the parts go, after the last thread holding them ended.
    #[cfg(test)]
    ended: Option<mpsc::Sender<()>>,
}

#[cfg(test)]
impl Drop for Parts {
    fn drop(&mut self) {
        if let Some(ended) = self.ended.take() {
            drop(ended);
        }
    }
}

/// A part by the occurrence it is placed as, what its mesh is made from
/// (the revision its package is bound to aside), the size of the mesh, the
/// bits of its placement's turn and scale (a move keeps the key), and its
/// place among the occurrence's bodies.
type PartKey = (InstancePath, ExactResultKey, usize, usize, [u64; 9], u32);

/// A part across its revisions: its occurrence, the feature that makes it
/// and its place among the occurrence's bodies.
type PartSlot = (InstancePath, DefinitionId, FeatureId, u32);

/// A part to build on another thread.
struct Job {
    hash: u64,
    snaps: SharedPartSnaps,
    source: PartSource,
}

impl Drop for Job {
    /// Run or not, the build is over: a hover asks no frames for it.
    fn drop(&mut self) {
        self.snaps
            .settled
            .store(true, std::sync::atomic::Ordering::Release);
    }
}

struct Part {
    key: PartKey,
    snaps: SharedPartSnaps,
    last_request: u64,
    elsewhere: bool,
}

/// What one part's snaps are built from.
#[derive(Clone)]
pub(super) struct PartSource {
    pub(super) package: Arc<ExactBodyPackage>,
    /// The occurrence's snap reference for this body.
    pub(super) reference: SelectionId,
    pub(super) transform: Transform,
    pub(super) ordinal: u32,
}

/// A part's snaps, placed by its occurrence's turn and scale but not its
/// move, and the move that takes them to the world.
pub(super) struct PlacedPart {
    snaps: SharedPartSnaps,
    pub(super) offset: Vec3,
    /// Built on another thread: a hover skips the part until they are
    /// ready, a click waits for them unless that build stalls.
    elsewhere: bool,
    source: PartSource,
}

impl PlacedPart {
    /// The snaps, built here unless another thread builds them; `None`
    /// while that runs.
    pub(super) fn ready(&self) -> Option<&SceneSnapGeometry> {
        if self.elsewhere {
            self.snaps.get()
        } else {
            Some(self.snaps.built.get_or_init(|| build(&self.source)))
        }
    }

    /// Whether another thread may still build the snaps: a hover that
    /// skipped them wants the frame after. Builds nothing, takes no lock.
    pub(super) fn pending(&self) -> bool {
        // `settled` first: once set, a build that ended has kept its snaps.
        self.elsewhere
            && !self
                .snaps
                .settled
                .load(std::sync::atomic::Ordering::Acquire)
            && self.snaps.built.get().is_none()
    }

    /// Builds the snaps here unless they are built. A build of them on
    /// another thread is waited for until `deadline`, or longer while it
    /// runs within the part's `build_budget`: on a busy machine that thread
    /// may not run for a long while. Then they are built here as well, and
    /// the build that finishes first is kept.
    pub(super) fn build_unless_built(&self, deadline: Instant) {
        let snaps = &*self.snaps;
        let budget = self.build_budget();
        let mut building = snaps.building();
        while snaps.built.get().is_none() {
            let Building::Elsewhere(since) = *building else {
                *building = Building::Here;
                break;
            };
            let deadline = deadline.max(since + budget);
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            #[cfg(test)]
            if let Some(waits) = snaps.click_waits.get() {
                waits.send(()).expect("the test waits");
            }
            building = waited(deadline, || {
                snaps
                    .ended
                    .wait_timeout(building, left)
                    .unwrap_or_else(PoisonError::into_inner)
                    .0
            });
        }
        drop(building);
        if snaps.built.get().is_none() {
            #[cfg(test)]
            snaps
                .built_by_click
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            keep(&snaps.built, build(&self.source));
        }
    }

    fn build_budget(&self) -> Duration {
        #[cfg(test)]
        if let Some(budget) = self.snaps.budget.get() {
            return *budget;
        }
        build_budget(self.source.package.triangles().len())
    }

    /// The part with its snaps built here again and grouped by `group_size`.
    #[cfg(test)]
    pub(super) fn regrouped(&self, group_size: usize) -> Self {
        let mut snaps = build(&self.source);
        snaps.index(group_size);
        Self {
            snaps: Arc::new(PartSnaps {
                built: OnceLock::from(snaps),
                ..PartSnaps::default()
            }),
            offset: self.offset,
            elsewhere: false,
            source: self.source.clone(),
        }
    }
}

impl SnapPartStore {
    /// Runs `ask` on the store's own thread, after every ask before it. A
    /// request walks every part of the scene: in the frame after an edit of
    /// the reference import it took about as long as the rest of the
    /// frame's refresh, so the frame asks and goes on.
    pub(super) fn ask(&self, ask: impl FnOnce(&Self) + Send + 'static) {
        let asks = self.asks.get_or_init(|| {
            let (send, receive) = mpsc::channel::<Ask>();
            // Without the sender, so the thread ends with the last clone.
            let store = Self {
                parts: Arc::clone(&self.parts),
                asks: Arc::default(),
                builds: Arc::clone(&self.builds),
                #[cfg(test)]
                sent: Arc::clone(&self.sent),
            };
            std::thread::spawn(move || {
                for ask in receive {
                    ask(&store);
                }
            });
            send
        });
        #[cfg(test)]
        self.sent.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        // The thread is gone only if an ask panicked: run it here.
        if let Err(mpsc::SendError(ask)) = asks.send(Box::new(ask)) {
            ask(self);
        }
    }

    /// Waits until every ask so far has run.
    #[cfg(test)]
    pub(crate) fn settled(&self) {
        let (send, receive) = mpsc::channel();
        self.ask(move |_| send.send(()).expect("the asker waits"));
        receive.recv().expect("asks run in order");
    }

    /// How many asks were sent, a test's own included.
    #[cfg(test)]
    pub(crate) fn asks_sent(&self) -> usize {
        self.sent.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Blocks the store's thread until a test meets it at the returned
    /// barrier: the asks after wait for it.
    #[cfg(test)]
    pub(crate) fn block_asks(&self) -> Arc<std::sync::Barrier> {
        let barrier = Arc::new(std::sync::Barrier::new(2));
        let blocked = Arc::clone(&barrier);
        self.ask(move |_| {
            blocked.wait();
        });
        barrier
    }

    /// Each of `sources` placed, in order. When those the store does not
    /// have reach `background_triangles` together, they start building on
    /// other threads at once, each part after a build of an older revision
    /// of it that still runs.
    pub(super) fn request(
        &self,
        sources: Vec<PartSource>,
        background_triangles: usize,
    ) -> Vec<PlacedPart> {
        let (placed, unused) = self.place(sources, background_triangles);
        unused.free();
        placed
    }

    /// As `request`, handing the placed parts to `answer` before the snaps
    /// the store let go of are freed: a frame waiting for the parts does
    /// not wait for the free. The thread freeing them, if any.
    pub(super) fn answer(
        &self,
        sources: Vec<PartSource>,
        background_triangles: usize,
        answer: impl FnOnce(Vec<PlacedPart>),
    ) -> Option<std::thread::JoinHandle<()>> {
        let (placed, unused) = self.place(sources, background_triangles);
        answer(placed);
        unused.free()
    }

    fn place(
        &self,
        sources: Vec<PartSource>,
        background_triangles: usize,
    ) -> (Vec<PlacedPart>, Unused) {
        let mut guard = self.parts.lock().unwrap_or_else(PoisonError::into_inner);
        let store = &mut *guard;
        let hashes: Vec<u64> = sources.iter().map(key_hash).collect();
        let has = |store: &Parts, hash: &u64, source: &PartSource| {
            store
                .by_part
                .get(hash)
                .is_some_and(|part| is_key_of(&part.key, source))
        };
        let missing_triangles: Option<usize> = sources
            .iter()
            .zip(&hashes)
            .filter(|(source, hash)| !has(store, hash, source))
            .map(|(source, _)| source.package.triangles().len())
            .reduce(|sum, triangles| sum + triangles);
        if missing_triangles.is_some() {
            store.edits += 1;
        }
        let edit = store.edits;
        let elsewhere =
            missing_triangles.is_some_and(|missing| missing > 0 && missing >= background_triangles);
        let mut unused = Unused::default();
        let mut missing = Vec::new();
        let mut placed = Vec::with_capacity(sources.len());
        for (source, hash) in sources.into_iter().zip(hashes) {
            let part = match store.by_part.entry(hash) {
                Entry::Occupied(entry) if is_key_of(&entry.get().key, &source) => entry.into_mut(),
                entry => {
                    let snaps = SharedPartSnaps::default();
                    missing.push(Job {
                        hash,
                        snaps: Arc::clone(&snaps),
                        source: source.clone(),
                    });
                    let part = Part {
                        key: key(&source),
                        snaps,
                        last_request: edit,
                        elsewhere,
                    };
                    match entry {
                        Entry::Occupied(mut other) => {
                            unused.let_go(other.insert(part));
                            other.into_mut()
                        }
                        Entry::Vacant(entry) => entry.insert(part),
                    }
                }
            };
            part.last_request = edit;
            let matrix = source.transform.matrix();
            placed.push(PlacedPart {
                snaps: Arc::clone(&part.snaps),
                offset: Vec3::new(matrix[3], matrix[7], matrix[11]),
                elsewhere: part.elsewhere,
                source,
            });
        }
        let old: Vec<u64> = store
            .by_part
            .iter()
            .filter(|(_, part)| part.last_request + KEPT_EDITS < edit)
            .map(|(hash, _)| *hash)
            .collect();
        for hash in old {
            unused.remove(store, hash);
        }
        store.started += missing.len();
        for job in missing {
            // A part's newer revision replaces the older one waiting for its
            // build, and the snaps of one still being built are dropped when
            // done: they never take the newer one's place.
            let slot = slot(&job.source);
            if let Some(older) = store.waiting.remove(&slot) {
                unused.remove(store, older.hash);
                unused.jobs.push(older);
            }
            if let Some(older) = store.running.get(&slot).copied()
                && older != job.hash
            {
                unused.remove(store, older);
            }
            if elsewhere {
                store.started_elsewhere += 1;
                store.waiting.insert(slot, job);
            }
        }
        let dropped: Vec<PartSlot> = store
            .waiting
            .iter()
            .filter(|(_, job)| {
                !store
                    .by_part
                    .get(&job.hash)
                    .is_some_and(|part| Arc::ptr_eq(&part.snaps, &job.snaps))
            })
            .map(|(slot, _)| slot.clone())
            .collect();
        unused
            .jobs
            .extend(dropped.iter().filter_map(|slot| store.waiting.remove(slot)));
        let jobs = to_dispatch(store);
        drop(guard);
        // Sent with the store unlocked, as by a build that finishes.
        self.dispatch(jobs);
        (placed, unused)
    }

    /// Hands `jobs` to the build threads, the largest part first, as the
    /// triangle indices are built.
    fn dispatch(&self, mut jobs: Vec<(PartSlot, Job)>) {
        if jobs.is_empty() {
            return;
        }
        let builds = self
            .builds
            .get_or_init(|| Builds::start(&self.parts, build_threads()));
        jobs.sort_by_key(|(_, job)| std::cmp::Reverse(triangles(job)));
        for job in jobs {
            // The threads are gone only with the store: build it here.
            if let Err(mpsc::SendError(job)) = builds.send.send(job) {
                build_here(&self.parts, vec![job]);
            }
        }
    }

    /// Drops every part's snaps, as when the document goes. Snaps still
    /// being built are finished for nobody.
    pub(crate) fn clear(&self) {
        let mut store = self.parts.lock().unwrap_or_else(PoisonError::into_inner);
        store.by_part.clear();
        store.waiting.clear();
    }

    /// How many parts' snaps were built, and how many of them on another
    /// thread.
    #[cfg(test)]
    pub(crate) fn started(&self) -> (usize, usize) {
        self.settled();
        let store = self.parts.lock().unwrap_or_else(PoisonError::into_inner);
        (store.started, store.started_elsewhere)
    }

    /// How many parts the builds on other threads built.
    #[cfg(test)]
    pub(crate) fn built_elsewhere(&self) -> usize {
        self.settled();
        self.parts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .built_elsewhere
    }

    /// Leaves the parts to build on other threads waiting until
    /// `run_held_builds`.
    #[cfg(test)]
    pub(crate) fn hold_builds(&self) {
        self.settled();
        self.parts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .held = true;
    }

    /// Stalls the next build on another thread once it has begun: it meets
    /// the test at the first returned barrier and goes on when the test
    /// meets it at the second. The receiver is told each time a build on
    /// another thread has ended.
    #[cfg(test)]
    pub(crate) fn stall_next_build(&self) -> (Arc<[std::sync::Barrier; 2]>, mpsc::Receiver<()>) {
        let stall = Arc::new([std::sync::Barrier::new(2), std::sync::Barrier::new(2)]);
        let (ends, ended) = mpsc::channel();
        let mut store = self.parts.lock().unwrap_or_else(PoisonError::into_inner);
        store.stall_next = Some(Arc::clone(&stall));
        store.build_ends = Some(ends);
        (stall, ended)
    }

    /// Builds the waiting parts here, as another thread would.
    #[cfg(test)]
    pub(crate) fn run_held_builds(&self) {
        self.settled();
        let mut jobs = take_waiting(&mut self.parts.lock().unwrap_or_else(PoisonError::into_inner));
        jobs.sort_by_key(|(_, job)| triangles(job));
        build_here(&self.parts, jobs);
    }
}

/// What a request let go of. A large part's snaps are many small
/// allocations: freeing those of the parts an edit replaced took up to
/// ~2 ms, so they are freed on a thread of their own, not on the store's,
/// where the asks after the request, as a slot's for its parts, would wait
/// for the free.
#[derive(Default)]
struct Unused {
    /// Built snaps. Snaps not built yet are dropped at once: a build of
    /// them still running then skips them.
    snaps: Vec<SharedPartSnaps>,
    jobs: Vec<Job>,
}

impl Unused {
    fn let_go(&mut self, part: Part) {
        if part.snaps.get().is_some() {
            self.snaps.push(part.snaps);
        }
    }

    fn remove(&mut self, store: &mut Parts, hash: u64) {
        if let Some(part) = store.by_part.remove(&hash) {
            self.let_go(part);
        }
    }

    /// Frees what was let go of on a new thread; the thread, if any.
    fn free(self) -> Option<std::thread::JoinHandle<()>> {
        (!self.snaps.is_empty() || !self.jobs.is_empty())
            .then(|| std::thread::spawn(move || drop(self)))
    }
}

/// The waiting parts with no build of them running, now running, unless
/// builds are held.
fn to_dispatch(store: &mut Parts) -> Vec<(PartSlot, Job)> {
    #[cfg(test)]
    if store.held {
        return Vec::new();
    }
    take_waiting(store)
}

/// One thread per two cores that builds the parts sent to it. They are
/// started once: a thread started for each edit's parts began ~30 ms after
/// the edit on a busy machine (median of 20, up to 109 ms), after the click
/// that wanted the parts had built them itself; a thread already waiting
/// wakes within microseconds. When the store goes, its sender goes and the
/// threads end after what was sent; nothing waits for them, as the frame
/// that drops the document's store would wait for a build of a part.
struct Builds {
    send: mpsc::Sender<(PartSlot, Job)>,
}

impl Builds {
    fn start(parts: &Arc<Mutex<Parts>>, threads: usize) -> Self {
        let (send, receive) = mpsc::channel::<(PartSlot, Job)>();
        let receive = Arc::new(Mutex::new(receive));
        for _ in 0..threads {
            let parts = Arc::clone(parts);
            let receive = Arc::clone(&receive);
            std::thread::spawn(move || {
                loop {
                    // One thread waits for the next part and the others for
                    // the receiver, all of them blocked.
                    let next = receive
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .recv();
                    match next {
                        Ok(job) => build_here(&parts, vec![job]),
                        // The store is gone.
                        Err(mpsc::RecvError) => break,
                    }
                }
            });
        }
        Self { send }
    }
}

/// A part's snap build that panicked, with the panic's message.
struct BuildPanicked(String);

impl std::fmt::Display for BuildPanicked {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "a part's snap build panicked ({}): a click builds it",
            self.0
        )
    }
}

/// One build thread per two cores.
fn build_threads() -> usize {
    (std::thread::available_parallelism().map_or(1, std::num::NonZero::get) / 2).max(1)
}

fn triangles(job: &Job) -> usize {
    job.source.package.triangles().len()
}

/// The waiting parts with no build of them running, now running.
fn take_waiting(store: &mut Parts) -> Vec<(PartSlot, Job)> {
    let slots: Vec<PartSlot> = store
        .waiting
        .keys()
        .filter(|slot| !store.running.contains_key(*slot))
        .cloned()
        .collect();
    let mut jobs = Vec::with_capacity(slots.len());
    for slot in slots {
        if let Some(job) = store.waiting.remove(&slot) {
            store.running.insert(slot.clone(), job.hash);
            jobs.push((slot, job));
        }
    }
    jobs
}

fn slot(source: &PartSource) -> PartSlot {
    (
        source.reference.instance_path.clone(),
        source.package.definition_id(),
        source.package.producer_feature_id(),
        source.ordinal,
    )
}

fn key(source: &PartSource) -> PartKey {
    (
        source.reference.instance_path.clone(),
        source.package.content_key(),
        source.package.vertices().len(),
        source.package.triangles().len(),
        turn(source),
        source.ordinal,
    )
}

/// The bits of the turn and scale of `source`'s placement.
fn turn(source: &PartSource) -> [u64; 9] {
    let m = source.transform.matrix();
    [m[0], m[1], m[2], m[4], m[5], m[6], m[8], m[9], m[10]].map(f64::to_bits)
}

/// A part's key with its texts borrowed, as `key` would make it of a
/// source and as it is kept.
type KeyView<'a> = (
    &'a InstancePath,
    [u64; 3],
    [&'a str; 7],
    usize,
    usize,
    [u64; 9],
    u32,
);

fn source_view(source: &PartSource) -> KeyView<'_> {
    let identity: &BodyResultIdentity = match source.package.as_ref() {
        ExactBodyPackage::Graph(package) => &package.identity,
        ExactBodyPackage::Imported(package) => &package.identity,
    };
    // Every field named: one added to the identity has to be placed here
    // and in `kept_view`, as `content_key` places it.
    let BodyResultIdentity {
        schema,
        document_id,
        source_revision: _,
        source_digest: _,
        definition_id,
        profile_feature_id: _,
        extrusion_feature_id: _,
        producer_feature_id,
        canonical_input_digest,
        exact_input_digest,
        result_fingerprint,
        evaluator,
        backend,
        tolerance,
    } = identity;
    (
        &source.reference.instance_path,
        [document_id.0, definition_id.0, producer_feature_id.0],
        [
            canonical_input_digest,
            exact_input_digest,
            evaluator,
            backend,
            tolerance,
            schema,
            result_fingerprint,
        ]
        .map(String::as_str),
        source.package.vertices().len(),
        source.package.triangles().len(),
        turn(source),
        source.ordinal,
    )
}

fn kept_view(key: &PartKey) -> KeyView<'_> {
    let (instance_path, content, vertices, triangles, turn, ordinal) = key;
    let ExactResultKey {
        document_id,
        source_revision: _,
        source_digest: _,
        definition_id,
        producer_feature_id,
        canonical_input_digest,
        exact_input_digest,
        evaluator,
        backend,
        tolerance,
        schema,
        result_fingerprint,
    } = content;
    (
        instance_path,
        [document_id.0, definition_id.0, producer_feature_id.0],
        [
            canonical_input_digest,
            exact_input_digest,
            evaluator,
            backend,
            tolerance,
            schema,
            result_fingerprint,
        ]
        .map(String::as_str),
        *vertices,
        *triangles,
        *turn,
        *ordinal,
    )
}

/// Whether `key` is the key of `source`, without making it.
fn is_key_of(key: &PartKey, source: &PartSource) -> bool {
    kept_view(key) == source_view(source)
}

/// The hash of the key of `source`, without making it.
fn key_hash(source: &PartSource) -> u64 {
    let mut hasher = DefaultHasher::new();
    source_view(source).hash(&mut hasher);
    hasher.finish()
}

/// Builds `jobs` here, the last first, then the newer revision of each part
/// that waited for its build, the largest first. A part a click built while
/// this build stalled keeps the click's snaps. A build that panics leaves
/// its snaps unbuilt, for the click that wants them to build, and the next
/// part is built.
fn build_here(parts: &Mutex<Parts>, mut jobs: Vec<(PartSlot, Job)>) {
    while let Some((slot, job)) = jobs.pop() {
        // Nobody holds snaps the store dropped meanwhile, and a click that
        // came first builds them: skip them.
        if Arc::strong_count(&job.snaps) > 1 && job.snaps.begin_elsewhere() {
            let built = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                #[cfg(test)]
                if std::mem::take(
                    &mut parts
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .panic_next,
                ) {
                    panic!("a test's snap build panics");
                }
                #[cfg(test)]
                {
                    let stall = {
                        let mut store = parts.lock().unwrap_or_else(PoisonError::into_inner);
                        store.built_elsewhere += 1;
                        store.stall_next.take()
                    };
                    if let Some(stall) = stall {
                        stall[0].wait();
                        stall[1].wait();
                    }
                }
                build(&job.source)
            }));
            // The panic hook reported the panic.
            let built = built.map_err(|payload| {
                BuildPanicked(crate::bounded_parser::panic_message(payload.as_ref()).to_owned())
            });
            dropped(job.snaps.end_elsewhere(built), Reason::PanicReported);
        }
        drop(job);
        let newer = {
            let mut store = parts.lock().unwrap_or_else(PoisonError::into_inner);
            store.running.remove(&slot);
            #[cfg(test)]
            if let Some(ends) = &store.build_ends {
                dropped(ends.send(()), Reason::NobodyWaiting);
            }
            to_dispatch(&mut store)
        };
        if !newer.is_empty() {
            jobs.extend(newer);
            jobs.sort_by_key(|(_, job)| triangles(job));
        }
    }
}

/// Makes `built` the part's snaps unless another build of them finished
/// first; that one is kept, as both are the same snaps.
fn keep(snaps: &OnceLock<SceneSnapGeometry>, built: SceneSnapGeometry) {
    if let Err(same) = snaps.set(built) {
        drop(same);
    }
}

/// The first `ElementId::Snap` number of an occurrence's body `ordinal`
/// and how many it has. No two bodies share a number however many there
/// are: a body past the wide and narrow ones has none, and a body that runs
/// out of numbers offers no more numbered edges.
fn snap_numbers(ordinal: u32) -> (u32, u32) {
    if ordinal < WIDE_BODIES {
        (PART_INDEX_BASE + (ordinal << 24), 1 << 24)
    } else if ordinal - WIDE_BODIES < NARROW_BODIES {
        (0xC000_0000 + ((ordinal - WIDE_BODIES) << 20), 1 << 20)
    } else {
        (0, 0)
    }
}

fn build(source: &PartSource) -> SceneSnapGeometry {
    let (index_base, index_limit) = snap_numbers(source.ordinal);
    let mut geometry = SceneSnapGeometry {
        index_base,
        index_limit,
        ..SceneSnapGeometry::default()
    };
    let transform = source.transform;
    add_surface(&mut geometry, source, &|point: Vec3| {
        turned_model_point(transform, point)
    });
    geometry.index(SNAP_GROUP_SIZE);
    geometry
}

/// The edges and circles of `source`'s mesh, placed by `place`.
fn add_surface(
    geometry: &mut SceneSnapGeometry,
    source: &PartSource,
    place: &dyn Fn(Vec3) -> Vec3,
) {
    let package = &source.package;
    let positions: Vec<_> = package.vertices().iter().map(|v| v.position_mm).collect();
    let triangles: Vec<_> = package
        .triangles()
        .iter()
        .map(|t| t.vertex_indices)
        .collect();
    let groups: Vec<_> = (0..triangles.len())
        .map(|i| match package.as_ref() {
            ExactBodyPackage::Graph(p) => p.triangle_face_ordinals.get(i).copied(),
            ExactBodyPackage::Imported(p) => p.triangle_face_ordinals.get(i).copied(),
        })
        .collect();
    geometry.surface(
        &source.reference,
        place,
        &positions,
        &triangles,
        &groups,
        package.edge_evidence(),
    );
}

/// `transform_model_point` without the move. Adding the move to it gives
/// the mesh's points `transform_model_point` gives, bit for bit; points
/// derived from them before the move is added, edge midpoints and circle
/// axes, agree with the whole-scene build within rounding.
fn turned_model_point(transform: Transform, point: Vec3) -> Vec3 {
    let matrix = transform.matrix();
    Vec3::new(
        matrix[0] * point.x + matrix[1] * point.y + matrix[2] * point.z,
        matrix[4] * point.x + matrix[5] * point.y + matrix[6] * point.z,
        matrix[8] * point.x + matrix[9] * point.y + matrix[10] * point.z,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ElementId, SnapKind};
    use ketchup_model::document::OccurrenceId;
    use ketchup_model::exact_product::ExactFaceRole;
    use std::collections::BTreeSet;

    /// The default box as a body of occurrence 1 placed by `transform`. Its
    /// package has no B-rep edges, so every edge of its mesh gets an
    /// `ElementId::Snap` number.
    fn box_body(transform: Transform) -> PartSource {
        let snapshot = crate::KetchupApp::new().document.current();
        let package = ketchup_model::testing::box_package(
            &snapshot,
            crate::INITIAL_BOX_DEFINITION,
            FeatureId(2),
            "result",
            &[
                ExactFaceRole::Top,
                ExactFaceRole::Bottom,
                ExactFaceRole::LinearSide,
            ],
        )
        .expect("the default box compiles to an exact graph");
        PartSource {
            package: Arc::new(package),
            reference: SelectionId {
                definition_id: crate::INITIAL_BOX_DEFINITION,
                instance_path: InstancePath::root(OccurrenceId(1)),
                element: ElementId::Snap {
                    feature_id: FeatureId(2),
                    index: 0,
                },
            },
            transform,
            ordinal: 0,
        }
    }

    #[test]
    fn a_source_is_found_by_its_key_unless_it_is_turned() {
        let body = box_body(Transform::from_translation(0.0, 0.0, 0.0).unwrap());
        let moved = PartSource {
            transform: Transform::from_translation(5.0, -2.0, 1.0).unwrap(),
            ..body.clone()
        };
        let turned = PartSource {
            transform: Transform::from_matrix([
                0.0, -1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
            ])
            .expect("a quarter turn"),
            ..body.clone()
        };
        let kept = key(&body);
        assert!(is_key_of(&kept, &body));
        assert!(is_key_of(&kept, &moved), "a move keeps the key");
        assert_eq!(key_hash(&body), key_hash(&moved));
        assert!(!is_key_of(&kept, &turned), "a turn changes the key");
        let other = PartSource {
            ordinal: 1,
            ..body.clone()
        };
        assert!(!is_key_of(&kept, &other));
        assert_ne!(key_hash(&body), key_hash(&other));
    }

    #[test]
    fn built_snaps_the_store_lets_go_of_are_freed() {
        let store = SnapPartStore::default();
        let body = box_body(Transform::from_translation(0.0, 0.0, 0.0).unwrap());
        let placed = store.request(vec![body.clone()], usize::MAX);
        placed[0].ready().expect("a part built here is ready");
        let snaps = Arc::downgrade(&placed[0].snaps);
        drop(placed);
        let mut edit = body;
        for ordinal in 1..=KEPT_EDITS {
            edit.ordinal = u32::try_from(ordinal).unwrap();
            drop(store.request(vec![edit.clone()], usize::MAX));
        }
        edit.ordinal = u32::try_from(KEPT_EDITS + 1).unwrap();
        store
            .answer(vec![edit], usize::MAX, |_| {
                assert!(
                    snaps.strong_count() > 0,
                    "the parts are answered before the snaps let go of are freed"
                );
            })
            .expect("the store let go of built snaps")
            .join()
            .expect("freeing them ends");
        assert_eq!(
            snaps.strong_count(),
            0,
            "the store still holds the snaps it let go of"
        );
    }

    #[test]
    fn asks_run_in_order_off_the_asking_thread() {
        let store = SnapPartStore::default();
        let asker = std::thread::current().id();
        let (send, receive) = mpsc::channel();
        for n in 0..20 {
            let send = send.clone();
            store.ask(move |_| {
                send.send((n, std::thread::current().id()))
                    .expect("the test waits");
            });
        }
        drop(send);
        let ran: Vec<_> = receive.iter().collect();
        assert_eq!(
            ran.iter().map(|(n, _)| *n).collect::<Vec<_>>(),
            (0..20).collect::<Vec<_>>()
        );
        assert!(ran.iter().all(|(_, thread)| *thread != asker));
    }

    /// Drops the store and waits for the build threads, which hold the
    /// parts, to end.
    fn threads_ended(store: SnapPartStore) -> bool {
        let (send, ended) = mpsc::channel();
        store
            .parts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .ended = Some(send);
        drop(store);
        ended.recv_timeout(std::time::Duration::from_secs(60))
            == Err(mpsc::RecvTimeoutError::Disconnected)
    }

    /// Edits' parts go to the threads started with the first, and the
    /// threads, when the store goes, build what was sent and end.
    #[test]
    fn the_build_threads_start_once_and_end_with_the_store() {
        let store = SnapPartStore::default();
        let body = box_body(Transform::from_translation(0.0, 0.0, 0.0).unwrap());
        let mut placed = Vec::new();
        for ordinal in 0..3 {
            let edit = PartSource {
                ordinal,
                ..body.clone()
            };
            placed.extend(store.request(vec![edit], 0));
            // The store and each build thread hold the parts; no ask ran, so
            // the store's own thread does not.
            assert_eq!(
                Arc::strong_count(&store.parts),
                1 + build_threads(),
                "one thread per two cores, however many parts"
            );
        }
        assert!(threads_ended(store), "a build thread outlived the store");
        assert!(
            placed.iter().all(|part| part.snaps.get().is_some()),
            "every part sent was built on the threads"
        );
    }

    /// A build that panics leaves its part for the click to build, and the
    /// thread builds the next part.
    #[test]
    fn a_build_that_panics_leaves_its_part_to_the_click_and_the_thread_goes_on() {
        let store = SnapPartStore::default();
        assert!(store.builds.set(Builds::start(&store.parts, 1)).is_ok());
        store
            .parts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .panic_next = true;
        let body = box_body(Transform::from_translation(0.0, 0.0, 0.0).unwrap());
        let first = store.request(vec![body.clone()], 0);
        let second = store.request(vec![PartSource { ordinal: 1, ..body }], 0);
        // The one thread builds what was sent, in order, before it ends.
        assert!(threads_ended(store), "the build thread outlived the store");
        assert!(
            first[0].snaps.get().is_none(),
            "the panicked build built it"
        );
        first[0].build_unless_built(Instant::now() + STALL_BUDGET);
        assert!(first[0].snaps.get().is_some(), "the click builds the part");
        assert!(
            second[0].snaps.get().is_some(),
            "the thread built the next part after the panic"
        );
    }

    /// A store with one build thread whose build of the part `request`
    /// places next begins, meets the test at the first barrier and goes on
    /// when the test meets it at the second.
    fn stalled_store() -> (SnapPartStore, Arc<[std::sync::Barrier; 2]>) {
        let store = SnapPartStore::default();
        assert!(store.builds.set(Builds::start(&store.parts, 1)).is_ok());
        let stall = Arc::new([std::sync::Barrier::new(2), std::sync::Barrier::new(2)]);
        store
            .parts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .stall_next = Some(Arc::clone(&stall));
        (store, stall)
    }

    /// A click waits for a build of its part on another thread only until
    /// its deadline: then it builds the part itself,
    /// and keeps its snaps when the thread's build finishes later.
    #[test]
    fn a_click_builds_a_part_whose_build_on_another_thread_stalls() {
        let (store, stall) = stalled_store();
        let body = box_body(Transform::from_translation(0.0, 0.0, 0.0).unwrap());
        let placed = store.request(vec![body], 0);
        // The thread's build of the part has begun and does not go on.
        stall[0].wait();
        placed[0].build_unless_built(Instant::now() + STALL_BUDGET);
        let clicked: *const SceneSnapGeometry =
            placed[0].snaps.get().expect("the click built the part");
        stall[1].wait();
        assert!(threads_ended(store), "the build thread outlived the store");
        assert!(
            std::ptr::eq(placed[0].snaps.get().expect("built"), clicked),
            "the thread's later build took the place of the click's"
        );
        assert_eq!(
            placed[0]
                .snaps
                .built_by_click
                .load(std::sync::atomic::Ordering::Relaxed),
            1
        );
    }

    /// A click that waits for a build of its part on another thread, which
    /// finishes within the click's budget, takes the thread's snaps: the
    /// part is built once.
    #[test]
    fn a_click_takes_the_snaps_of_a_build_that_finishes_while_it_waits() {
        let (store, stall) = stalled_store();
        let body = box_body(Transform::from_translation(0.0, 0.0, 0.0).unwrap());
        let placed = store.request(vec![body], 0);
        stall[0].wait();
        let (send, waits) = mpsc::channel();
        assert!(placed[0].snaps.click_waits.set(send).is_ok());
        std::thread::scope(|scope| {
            let click = scope.spawn(|| {
                placed[0].build_unless_built(Instant::now() + Duration::from_secs(60));
            });
            // The click waits, holding the part's lock until it does, so the
            // thread's build ends while the click waits.
            waits
                .recv()
                .expect("the click waits for the thread's build");
            stall[1].wait();
            click.join().expect("the click ends");
        });
        assert!(placed[0].snaps.get().is_some(), "the part is built");
        assert_eq!(
            placed[0]
                .snaps
                .built_by_click
                .load(std::sync::atomic::Ordering::Relaxed),
            0,
            "the click built the part as well"
        );
        assert_eq!(store.built_elsewhere(), 1, "the thread built it once");
        assert!(threads_ended(store), "the build thread outlived the store");
    }

    /// A placed part: its snaps, its move (exactly, as `{:?}` writes it),
    /// whether another thread builds it, what it is built from and the hash
    /// of its key.
    type Placed = (*const PartSnaps, String, bool, SelectionId, u32, u64);

    /// The placed parts, in order.
    fn placed(parts: &[PlacedPart]) -> Vec<Placed> {
        parts
            .iter()
            .map(|part| {
                (
                    Arc::as_ptr(&part.snaps),
                    format!("{:?}", part.offset),
                    part.elsewhere,
                    part.source.reference.clone(),
                    part.source.ordinal,
                    key_hash(&part.source),
                )
            })
            .collect()
    }

    fn built_by_click(part: &PlacedPart) -> usize {
        part.snaps
            .built_by_click
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    /// The deadlines of the clicks' waits on this thread so far, taken.
    fn click_waits() -> Vec<Instant> {
        CLICK_WAITS.with(std::cell::RefCell::take)
    }

    /// Whether `deadlines` are one deadline, `STALL_BUDGET` after a click
    /// that began at `began` and returned at `returned`.
    fn one_click_deadline(deadlines: &[Instant], began: Instant, returned: Instant) -> bool {
        deadlines.iter().all(|deadline| *deadline == deadlines[0])
            && deadlines.first().is_some_and(|deadline| {
                (began + STALL_BUDGET..=returned + STALL_BUDGET).contains(deadline)
            })
    }

    #[test]
    fn a_parts_build_budget_grows_with_its_triangles() {
        assert_eq!(build_budget(0), STALL_BUDGET);
        assert_eq!(build_budget(12), STALL_BUDGET);
        assert_eq!(build_budget(BUDGET_TRIANGLES), STALL_BUDGET);
        assert_eq!(build_budget(BUDGET_TRIANGLES + 1), STALL_BUDGET * 2);
        assert_eq!(
            build_budget(145_285),
            Duration::from_millis(390),
            "the reference import's largest part"
        );
    }

    /// A click whose own deadline has passed still waits for a build of
    /// its part on another thread that runs within the part's budget, as
    /// the build of a large part does long after an edit, and takes its
    /// snaps: the UI thread does not build the part again.
    #[test]
    fn a_click_waits_for_a_slow_build_within_its_parts_budget() {
        let (store, stall) = stalled_store();
        let body = box_body(Transform::from_translation(0.0, 0.0, 0.0).unwrap());
        let placed = store.request(vec![body], 0);
        stall[0].wait();
        assert!(placed[0].snaps.budget.set(Duration::from_secs(60)).is_ok());
        let (send, waits) = mpsc::channel();
        assert!(placed[0].snaps.click_waits.set(send).is_ok());
        std::thread::scope(|scope| {
            let click = scope.spawn(|| placed[0].build_unless_built(Instant::now()));
            waits
                .recv()
                .expect("the click waits for the thread's build");
            stall[1].wait();
            click.join().expect("the click ends");
        });
        assert!(placed[0].snaps.get().is_some(), "the part is built");
        assert_eq!(
            built_by_click(&placed[0]),
            0,
            "the click built the part as well"
        );
        assert_eq!(store.built_elsewhere(), 1, "the thread built it once");
        assert!(threads_ended(store), "the build thread outlived the store");
    }

    /// A store whose one build thread stalls in the build of a placed part,
    /// whose own thread is blocked at the returned barrier, and a slot of
    /// that part asked behind it, with how many times the slot's scene was
    /// walked.
    fn ask_and_build_stalled() -> (
        SnapPartStore,
        Arc<[std::sync::Barrier; 2]>,
        Arc<std::sync::Barrier>,
        super::super::SnapGeometrySlot,
        Arc<std::sync::atomic::AtomicUsize>,
    ) {
        let (store, stall) = stalled_store();
        let body = box_body(Transform::from_translation(0.0, 0.0, 0.0).unwrap());
        drop(store.request(vec![body.clone()], 0));
        // The thread's build of the part has begun and does not go on.
        stall[0].wait();
        let blocked = Arc::new(std::sync::Barrier::new(2));
        let ask_blocked = Arc::clone(&blocked);
        store.ask(move |_| {
            ask_blocked.wait();
        });
        let walks = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let walked = Arc::clone(&walks);
        let slot = super::super::SnapGeometrySlot::asking(
            &store,
            0,
            SceneSnapGeometry::default,
            move || {
                walked.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                vec![body.clone()]
            },
        );
        (store, stall, blocked, slot, walks)
    }

    /// A click whose slot's ask waits behind a blocked ask and whose part's
    /// build on another thread stalls waits for both until one deadline,
    /// `STALL_BUDGET` after the click began; then it places and builds the
    /// part itself and returns while both are still blocked. The slot's
    /// ask, run after, walks no scene.
    #[test]
    fn a_click_waits_one_deadline_when_the_ask_and_the_build_stall() {
        let (store, stall, blocked, slot, walks) = ask_and_build_stalled();
        let (send, clicked) = mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(move || {
                let began = Instant::now();
                slot.wait_for_build();
                let returned = Instant::now();
                let parts = slot.parts();
                send.send((
                    parts.len(),
                    parts.iter().all(|part| part.snaps.get().is_some()),
                    parts.iter().map(built_by_click).sum::<usize>(),
                    click_waits(),
                    began,
                    returned,
                ))
                .expect("the test waits");
            });
            // Met only after the click returned, or after it hung that long.
            let returned = clicked.recv_timeout(Duration::from_secs(10));
            blocked.wait();
            stall[1].wait();
            let (parts, built, by_click, deadlines, began, returned) =
                returned.expect("the click waited for the blocked threads");
            assert_eq!(
                (parts, built, by_click),
                (1, true, 1),
                "the click placed and built its one part itself"
            );
            assert!(
                !deadlines.is_empty(),
                "the click did not wait for its parts"
            );
            assert!(
                one_click_deadline(&deadlines, began, returned),
                "a wait of the click had a deadline of its own"
            );
        });
        store.settled();
        assert_eq!(
            walks.load(std::sync::atomic::Ordering::Relaxed),
            1,
            "the slot's ask walked the scene again after the click placed its parts"
        );
        assert_eq!(store.started(), (1, 1), "the click placed the part again");
    }

    /// A click whose parts came but whose part's build on another thread
    /// stalls waits for the build until the deadline it had for the parts,
    /// `STALL_BUDGET` after the click began, then builds the part itself.
    #[test]
    fn a_click_waits_for_its_parts_and_a_stalled_build_until_one_deadline() {
        let (store, stall) = stalled_store();
        let body = box_body(Transform::from_translation(0.0, 0.0, 0.0).unwrap());
        drop(store.request(vec![body.clone()], 0));
        stall[0].wait();
        let slot = super::super::SnapGeometrySlot::asking(
            &store,
            0,
            SceneSnapGeometry::default,
            move || vec![body.clone()],
        );
        // The store's thread has answered before the click.
        store.settled();
        let began = Instant::now();
        slot.wait_for_build();
        let returned = Instant::now();
        let deadlines = click_waits();
        stall[1].wait();
        // The wait for the build is skipped when the deadline passed first.
        assert!(
            !deadlines.is_empty(),
            "the click did not wait for its parts"
        );
        assert!(
            one_click_deadline(&deadlines, began, returned),
            "a wait of the click had a deadline of its own"
        );
        assert_eq!(
            slot.parts().iter().map(built_by_click).sum::<usize>(),
            1,
            "the click did not build the stalled part"
        );
    }

    /// A click that places its parts itself while the store's thread walks
    /// the slot's scene takes nothing from that thread's later answer: it
    /// holds the same parts with the same snaps, and none is placed or built
    /// again.
    #[test]
    fn a_late_answer_places_and_builds_nothing_again() {
        let store = SnapPartStore::default();
        let walking = Arc::new([std::sync::Barrier::new(2), std::sync::Barrier::new(2)]);
        let stalled = Arc::clone(&walking);
        let first = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let body = box_body(Transform::from_translation(0.0, 0.0, 0.0).unwrap());
        let slot = super::super::SnapGeometrySlot::asking(
            &store,
            usize::MAX,
            SceneSnapGeometry::default,
            move || {
                // The store's thread walks first and stalls; the click does not.
                if first.swap(false, std::sync::atomic::Ordering::SeqCst) {
                    stalled[0].wait();
                    stalled[1].wait();
                }
                (0..3)
                    .map(|ordinal| PartSource {
                        ordinal,
                        transform: Transform::from_translation(f64::from(ordinal) * 50.0, 0.0, 0.0)
                            .unwrap(),
                        ..body.clone()
                    })
                    .collect()
            },
        );
        walking[0].wait();
        let (send, clicked) = mpsc::channel();
        std::thread::scope(|scope| {
            let click = scope.spawn(move || {
                slot.wait_for_build();
                send.send(()).expect("the test waits");
                slot
            });
            // Met only after the click returned, or after it hung that long.
            let returned = clicked.recv_timeout(Duration::from_secs(10));
            walking[1].wait();
            returned.expect("the click waited for the walking store thread");
            let slot = click.join().expect("the click ends");
            store.settled();
            let parts = slot.parts();
            assert!(
                parts.iter().all(|part| built_by_click(part) == 1),
                "a part was built twice"
            );
            assert_eq!(
                store.started(),
                (3, 0),
                "the late answer placed a part again"
            );
            let late = slot
                .asked
                .as_ref()
                .expect("the slot asked")
                .answer
                .try_recv()
                .expect("the store's thread answered late");
            assert_eq!(placed(&late.1), placed(parts));
        });
    }

    /// A click whose store thread answered takes that answer: the scene is
    /// walked once, there, and each part is placed and built once. Placing
    /// them here gives the same parts in the same order and builds nothing.
    #[test]
    fn a_click_takes_the_store_threads_parts_and_builds_each_once() {
        let store = SnapPartStore::default();
        let walkers = Arc::new(Mutex::new(Vec::new()));
        let walked = Arc::clone(&walkers);
        let body = box_body(Transform::from_translation(0.0, 0.0, 0.0).unwrap());
        let slot = super::super::SnapGeometrySlot::asking(
            &store,
            usize::MAX,
            SceneSnapGeometry::default,
            move || {
                walked
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(std::thread::current().id());
                (0..3)
                    .map(|ordinal| PartSource {
                        ordinal,
                        transform: Transform::from_translation(f64::from(ordinal) * 50.0, 0.0, 0.0)
                            .unwrap(),
                        ..body.clone()
                    })
                    .collect()
            },
        );
        // The store's thread has answered before the click.
        store.settled();
        slot.wait_for_build();
        let walkers = walkers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        assert_eq!(walkers.len(), 1, "the scene was walked again");
        assert_ne!(
            walkers[0],
            std::thread::current().id(),
            "the click walked the scene itself"
        );
        let parts = slot.parts();
        assert_eq!(
            parts
                .iter()
                .map(|part| part.source.ordinal)
                .collect::<Vec<_>>(),
            [0, 1, 2]
        );
        assert!(parts.iter().all(|part| part.snaps.get().is_some()));
        assert!(
            parts.iter().all(|part| built_by_click(part) == 1),
            "a part was built twice"
        );
        assert_eq!(store.started(), (3, 0), "a part was placed twice");
        let here = (slot.asked.as_ref().expect("the slot asked").here)();
        assert_eq!(placed(&here), placed(parts));
        assert_eq!(store.started(), (3, 0), "placing them here started a part");
    }

    /// The parts a click places from its own copy of a scene are the store
    /// thread's answer for that scene, in order and with the same snaps.
    #[test]
    fn a_click_places_the_parts_the_store_thread_answers() {
        let snapshot = crate::KetchupApp::new().document.current();
        let package = ketchup_model::testing::box_package(
            &snapshot,
            crate::INITIAL_BOX_DEFINITION,
            FeatureId(2),
            "result",
            &[
                ExactFaceRole::Top,
                ExactFaceRole::Bottom,
                ExactFaceRole::LinearSide,
            ],
        )
        .expect("the default box compiles to an exact graph");
        let results = crate::ExactResultRegistry::accept(&snapshot, [Arc::new(package)])
            .expect("the box's package is accepted");
        let store = SnapPartStore::default();
        let slot = super::super::SnapGeometrySlot::asking(
            &store,
            usize::MAX,
            SceneSnapGeometry::default,
            move || super::super::part_sources(&snapshot, &results),
        );
        let asked = slot.asked.as_ref().expect("the slot asked");
        let (_, answered) = asked
            .answer
            .recv_timeout(Duration::from_secs(60))
            .expect("the store's thread answers");
        assert!(!answered.is_empty(), "the scene has a part");
        let here = (asked.here)();
        assert_eq!(placed(&here), placed(&answered));
        assert_eq!(
            store.started().0,
            answered.len(),
            "placing them here started a part"
        );
    }

    /// A hover whose store thread is blocked returns at once with no
    /// snaps, places, walks and builds nothing, and
    /// asks for another frame. Once the thread answers, the next hover
    /// snaps to the part the build thread built, and the click after takes
    /// the parts the hover kept: it waits for nothing, walks no scene and
    /// builds nothing.
    #[test]
    fn a_hover_takes_its_parts_once_they_come_and_the_click_after_asks_for_none() {
        let store = SnapPartStore::default();
        store.hold_builds();
        let blocked = store.block_asks();
        let walks = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let walked = Arc::clone(&walks);
        let body = box_body(Transform::from_translation(0.0, 0.0, 0.0).unwrap());
        let slot = super::super::SnapGeometrySlot::asking(
            &store,
            0,
            SceneSnapGeometry::default,
            move || {
                walked.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                vec![body.clone()]
            },
        );
        let (send, hovered) = mpsc::channel();
        let walked = Arc::clone(&walks);
        let slot = std::thread::scope(|scope| {
            let hover = scope.spawn(move || {
                let layers = slot
                    .layers(SceneSnapGeometry::default, false)
                    .map(|layers| layers.len());
                send.send((
                    layers,
                    slot.parts_to_show(),
                    walked.load(std::sync::atomic::Ordering::Relaxed),
                ))
                .expect("the test waits");
                slot
            });
            // Met only after the hover returned, or after it hung that long.
            let returned = hovered.recv_timeout(Duration::from_secs(10));
            blocked.wait();
            assert_eq!(
                returned.expect("the hover waited for the blocked store thread"),
                (Some(0), true, 0),
                "the hover took snaps, or asked for no frame, or walked the scene"
            );
            hover.join().expect("the hover ends")
        });
        store.settled();
        assert_eq!(
            store.started(),
            (1, 1),
            "the store's thread placed the part to build on another thread"
        );
        store.run_held_builds();
        let layers = slot
            .layers(SceneSnapGeometry::default, false)
            .map(|layers| layers.len());
        assert_eq!(layers, Some(2), "the hover after the answer has no part");
        assert!(!slot.parts_to_show(), "the hover asked for another frame");
        CLICK_WAITS.with(|waits| waits.borrow_mut().clear());
        slot.wait_for_build();
        assert!(click_waits().is_empty(), "the click waited");
        assert_eq!(
            walks.load(std::sync::atomic::Ordering::Relaxed),
            1,
            "the scene was walked again"
        );
        assert_eq!(slot.parts().iter().map(built_by_click).sum::<usize>(), 0);
        assert_eq!(store.built_elsewhere(), 1, "the part was built again");
        assert_eq!(store.started(), (1, 1), "a part was placed again");
    }

    /// The scene's snaps are built once, on the store's thread with the
    /// parts: the first hover after the answer builds none of them.
    #[test]
    fn the_store_thread_builds_the_scene_snaps_the_hover_takes() {
        let store = SnapPartStore::default();
        let builders = Arc::new(Mutex::new(Vec::new()));
        let built = Arc::clone(&builders);
        let body = box_body(Transform::from_translation(0.0, 0.0, 0.0).unwrap());
        let slot = super::super::SnapGeometrySlot::asking(
            &store,
            usize::MAX,
            move || {
                built
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(std::thread::current().id());
                SceneSnapGeometry::default()
            },
            move || vec![body.clone()],
        );
        store.settled();
        let layers = slot
            .layers(|| panic!("the hover built the scene's snaps"), false)
            .map(|layers| layers.len());
        assert_eq!(
            layers,
            Some(2),
            "the hover lacked the scene's or the part's snaps"
        );
        let builders = builders
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        assert_eq!(builders.len(), 1, "the scene's snaps were built again");
        assert_ne!(
            builders[0],
            std::thread::current().id(),
            "the hovering thread built the scene's snaps"
        );
    }

    #[test]
    fn seventy_bodies_of_one_part_never_share_a_snap_number() {
        let body = box_body(Transform::from_translation(0.0, 0.0, 0.0).unwrap());
        let bodies = (0..70)
            .map(|ordinal| PartSource {
                ordinal,
                ..body.clone()
            })
            .collect();
        let mut numbers = Vec::new();
        for part in SnapPartStore::default().request(bodies, usize::MAX) {
            let snaps = part.ready().expect("a part built here is ready");
            let before = numbers.len();
            numbers.extend(
                snaps
                    .points
                    .iter()
                    .map(|(reference, _, _)| reference)
                    .chain(snaps.edges.iter().map(|(reference, _)| reference))
                    .filter_map(|reference| match &reference.element {
                        ElementId::Snap { index, .. } => Some(*index),
                        _ => None,
                    }),
            );
            assert!(numbers.len() > before, "every body offers numbered snaps");
        }
        let unique: BTreeSet<_> = numbers.iter().collect();
        assert_eq!(unique.len(), numbers.len(), "two snaps share a number");
    }

    /// A part turned and moved by fractions of a millimetre snaps where the
    /// whole-scene build, which placed every point with
    /// `transform_model_point`, put its snaps, within rounding.
    #[test]
    fn a_turned_and_moved_part_snaps_where_the_whole_scene_build_put_it() {
        let (sin, cos) = 30_f64.to_radians().sin_cos();
        let transform = Transform::from_matrix([
            cos, -sin, 0.0, 10.37, sin, cos, 0.0, -5.123, 0.0, 0.0, 1.0, 3.0071, 0.0, 0.0, 0.0, 1.0,
        ])
        .expect("a turn and a move");
        let body = box_body(transform);
        let mut scene = SceneSnapGeometry {
            index_limit: PART_INDEX_BASE,
            ..SceneSnapGeometry::default()
        };
        add_surface(&mut scene, &body, &|point| {
            crate::transform_model_point(transform, point)
        });
        let placed = SnapPartStore::default().request(vec![body], usize::MAX);
        let part = placed[0].ready().expect("a part built here is ready");
        let offset = placed[0].offset;
        let near = |at: &Vec3, scene_at: &Vec3| (*at + offset).distance(*scene_at) <= 1e-4;
        assert!(
            part.points
                .iter()
                .any(|(_, kind, _)| *kind == SnapKind::Midpoint),
            "the part has edge midpoints"
        );
        assert_eq!(part.points.len(), scene.points.len());
        for ((_, kind, at), (_, scene_kind, scene_at)) in part.points.iter().zip(&scene.points) {
            assert_eq!(kind, scene_kind);
            assert!(
                near(at, scene_at),
                "{kind:?} {at:?} + {offset:?} is not {scene_at:?}"
            );
        }
        assert_eq!(part.edges.len(), scene.edges.len());
        for ((_, points), (_, scene_points)) in part.edges.iter().zip(&scene.edges) {
            assert_eq!(points.len(), scene_points.len());
            assert!(
                points
                    .iter()
                    .zip(scene_points)
                    .all(|(at, scene_at)| near(at, scene_at))
            );
        }
    }
}
