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
use ketchup_model::exact_product::ExactResultKey;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// One part's snaps, empty until they are built.
pub(super) type SharedPartSnaps = Arc<OnceLock<SceneSnapGeometry>>;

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
}

#[derive(Default)]
struct Parts {
    /// How many requests had parts to build.
    edits: u64,
    by_part: BTreeMap<PartKey, Part>,
    /// Parts waiting to be built on another thread, one per part: a newer
    /// revision of a part replaces the older one.
    waiting: BTreeMap<PartSlot, Job>,
    /// The revision of each part being built on another thread.
    running: BTreeMap<PartSlot, PartKey>,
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
    key: PartKey,
    snaps: SharedPartSnaps,
    source: PartSource,
}

struct Part {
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
    /// ready, a click waits for them.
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
            Some(self.snaps.get_or_init(|| build(&self.source)))
        }
    }

    /// Waits for snaps another thread is building; builds them here when
    /// it has not begun on them yet.
    pub(super) fn wait(&self) {
        self.snaps.get_or_init(|| build(&self.source));
    }

    /// The part with its snaps built here again and grouped by `group_size`.
    #[cfg(test)]
    pub(super) fn regrouped(&self, group_size: usize) -> Self {
        let mut snaps = build(&self.source);
        snaps.index(group_size);
        Self {
            snaps: Arc::new(OnceLock::from(snaps)),
            offset: self.offset,
            elsewhere: false,
            source: self.source.clone(),
        }
    }
}

impl SnapPartStore {
    /// Each of `sources` placed, in order. When those the store does not
    /// have reach `background_triangles` together, they start building on
    /// other threads at once, each part after a build of an older revision
    /// of it that still runs.
    pub(super) fn request(
        &self,
        sources: Vec<PartSource>,
        background_triangles: usize,
    ) -> Vec<PlacedPart> {
        let mut guard = self.parts.lock().unwrap_or_else(PoisonError::into_inner);
        let store = &mut *guard;
        let keys: Vec<PartKey> = sources.iter().map(key).collect();
        let missing_triangles: usize = sources
            .iter()
            .zip(&keys)
            .filter(|(_, key)| !store.by_part.contains_key(*key))
            .map(|(source, _)| source.package.triangles().len())
            .sum();
        if keys.iter().any(|key| !store.by_part.contains_key(key)) {
            store.edits += 1;
        }
        let edit = store.edits;
        let elsewhere = missing_triangles > 0 && missing_triangles >= background_triangles;
        let mut missing = Vec::new();
        let mut placed = Vec::with_capacity(sources.len());
        for (source, key) in sources.into_iter().zip(keys) {
            let part = store.by_part.entry(key.clone()).or_insert_with(|| {
                let snaps = SharedPartSnaps::default();
                missing.push(Job {
                    key: key.clone(),
                    snaps: Arc::clone(&snaps),
                    source: source.clone(),
                });
                Part {
                    snaps,
                    last_request: edit,
                    elsewhere,
                }
            });
            part.last_request = edit;
            let matrix = source.transform.matrix();
            placed.push(PlacedPart {
                snaps: Arc::clone(&part.snaps),
                offset: Vec3::new(matrix[3], matrix[7], matrix[11]),
                elsewhere: part.elsewhere,
                source,
            });
        }
        store
            .by_part
            .retain(|_, part| part.last_request + KEPT_EDITS >= edit);
        store.started += missing.len();
        for job in missing {
            // A part's newer revision replaces the older one waiting for its
            // build, and the snaps of one still being built are dropped when
            // done: they never take the newer one's place.
            let slot = slot(&job.key);
            if let Some(older) = store.waiting.remove(&slot) {
                store.by_part.remove(&older.key);
            }
            if let Some(older) = store.running.get(&slot)
                && *older != job.key
            {
                store.by_part.remove(older);
            }
            if elsewhere {
                store.started_elsewhere += 1;
                store.waiting.insert(slot, job);
            }
        }
        store
            .waiting
            .retain(|_, job| store.by_part.contains_key(&job.key));
        dispatch(&self.parts, store);
        placed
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
        let store = self.parts.lock().unwrap_or_else(PoisonError::into_inner);
        (store.started, store.started_elsewhere)
    }

    /// How many parts the builds on other threads built.
    #[cfg(test)]
    pub(crate) fn built_elsewhere(&self) -> usize {
        self.parts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .built_elsewhere
    }

    /// Leaves the parts to build on other threads waiting until
    /// `run_held_builds`.
    #[cfg(test)]
    pub(crate) fn hold_builds(&self) {
        self.parts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .held = true;
    }

    /// Builds the waiting parts here, as another thread would.
    #[cfg(test)]
    pub(crate) fn run_held_builds(&self) {
        let jobs = take_waiting(&mut self.parts.lock().unwrap_or_else(PoisonError::into_inner));
        build_all(&self.parts, jobs);
    }
}

/// Starts building on another thread every waiting part with no build of
/// it running.
fn dispatch(parts: &Arc<Mutex<Parts>>, store: &mut Parts) {
    #[cfg(test)]
    if store.held {
        return;
    }
    let jobs = take_waiting(store);
    if !jobs.is_empty() {
        let parts = Arc::clone(parts);
        std::thread::spawn(move || {
            lower_priority();
            build_all(&parts, jobs);
        });
    }
}

/// Lets the frames drawn while snaps build go first: right after an edit the
/// build overlaps the redraw of the edited part, and on a busy machine the
/// first frame after the edit waited several ms for it (SI-8 A/B 2026-11-29).
#[cfg(windows)]
#[allow(unsafe_code)]
fn lower_priority() {
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_LOWEST,
    };
    // SAFETY: `GetCurrentThread` is a pseudo handle to the calling thread,
    // and `SetThreadPriority` only changes how that thread is scheduled.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST) };
}

/// Elsewhere there is no per-thread priority that works everywhere, so it stays.
#[cfg(not(windows))]
fn lower_priority() {}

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
            store.running.insert(slot.clone(), job.key.clone());
            jobs.push((slot, job));
        }
    }
    jobs
}

fn slot(key: &PartKey) -> PartSlot {
    (
        key.0.clone(),
        key.1.definition_id,
        key.1.producer_feature_id,
        key.5,
    )
}

fn key(source: &PartSource) -> PartKey {
    let m = source.transform.matrix();
    (
        source.reference.instance_path.clone(),
        source.package.content_key(),
        source.package.vertices().len(),
        source.package.triangles().len(),
        [m[0], m[1], m[2], m[4], m[5], m[6], m[8], m[9], m[10]].map(f64::to_bits),
        source.ordinal,
    )
}

/// Builds `jobs` on up to one thread per two cores, the largest part
/// first, as the triangle indices are built; each part done starts the
/// newer revision of it that waited.
fn build_all(parts: &Arc<Mutex<Parts>>, mut jobs: Vec<(PartSlot, Job)>) {
    jobs.sort_by_key(|(_, job)| std::cmp::Reverse(job.source.package.triangles().len()));
    let next = AtomicUsize::new(0);
    let threads = (std::thread::available_parallelism().map_or(1, std::num::NonZero::get) / 2)
        .max(1)
        .min(jobs.len());
    let build_next = || {
        while let Some((slot, job)) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
            // Nobody holds snaps the store dropped meanwhile: skip them.
            if Arc::strong_count(&job.snaps) > 1 {
                job.snaps.get_or_init(|| {
                    #[cfg(test)]
                    {
                        parts
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .built_elsewhere += 1;
                    }
                    build(&job.source)
                });
            }
            let mut store = parts.lock().unwrap_or_else(PoisonError::into_inner);
            store.running.remove(slot);
            dispatch(parts, &mut store);
        }
    };
    std::thread::scope(|scope| {
        for _ in 1..threads {
            scope.spawn(|| {
                lower_priority();
                build_next();
            });
        }
        build_next();
    });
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

    /// A thread building snaps gives way to the one drawing frames.
    #[cfg(windows)]
    #[test]
    #[allow(unsafe_code)]
    fn build_threads_run_below_the_frames() {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, GetThreadPriority, THREAD_PRIORITY_LOWEST,
        };
        // SAFETY: both only read the calling thread's scheduling priority.
        let priority = || unsafe { GetThreadPriority(GetCurrentThread()) };
        let (normal, lowered) = std::thread::spawn(move || {
            let normal = priority();
            lower_priority();
            (normal, priority())
        })
        .join()
        .expect("the thread runs");
        assert!(normal > THREAD_PRIORITY_LOWEST);
        assert_eq!(lowered, THREAD_PRIORITY_LOWEST);
    }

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
