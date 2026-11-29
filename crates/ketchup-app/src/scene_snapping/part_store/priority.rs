//! How the threads building parts' snaps are scheduled. On Windows they
//! build below the frames, so the frames drawn right after an edit go first
//! (SI-8 A/B 2026-11-29), and at normal priority while a click waits for
//! them: on a busy machine a lowered build kept a click waiting 122 ms for a
//! part that builds in 10 (SI-8 click-wait probe 2026-11-29). Only a build
//! lowers its own thread, only while no click waits, and never holding a
//! lock: a thread lowered holding a lock a click needs can keep it waiting
//! seconds, until Windows runs the starved thread. A build lowers itself
//! before it claims its part, so a click builds a part a starved thread has
//! not begun on itself (SI-8 click-wait trace 2026-11-29: claimed first, the
//! click waited for the thread to run again after the raise, up to 27 ms).
//! A thread a click raised stays at normal priority until its build ends.
//! Elsewhere there is no per-thread priority that works everywhere, so they
//! stay.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

#[cfg(not(windows))]
use elsewhere::{Handle, LOWEST, NORMAL, current_thread, set, set_current};
#[cfg(windows)]
use win::{Handle, LOWEST, NORMAL, current_thread, set, set_current};

/// The build threads of one store. Clones share them.
#[derive(Clone, Default)]
pub(super) struct Builders(Arc<Shared>);

#[derive(Default)]
struct Shared {
    /// How many clicks wait for the builds.
    raised: AtomicUsize,
    threads: Mutex<Threads>,
}

#[derive(Default)]
struct Threads {
    building: Vec<(u64, Handle)>,
    next: u64,
}

/// The calling thread back at normal priority, and no longer building, when
/// this is dropped.
struct BuildingRestore<'a> {
    builders: &'a Builders,
    id: u64,
}

/// The build threads at normal priority, and those that start meanwhile,
/// until this is dropped; those it raised stay there until their build ends.
pub(super) struct Raised(Builders);

impl Builders {
    fn threads(&self) -> MutexGuard<'_, Threads> {
        self.0
            .threads
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs `build` on the calling thread lowered, unless a click waits for
    /// the builds, and back at normal priority after.
    pub(super) fn lowered<T>(&self, build: impl FnOnce() -> T) -> T {
        self.lowered_after(|| {}, build)
    }

    /// [`Self::lowered`], running `before_lowering` when the thread found no
    /// click waiting and is about to lower itself.
    fn lowered_after<T>(&self, before_lowering: impl FnOnce(), build: impl FnOnce() -> T) -> T {
        let Some(thread) = current_thread() else {
            return build();
        };
        let id = {
            let mut threads = self.threads();
            let id = threads.next;
            threads.next += 1;
            threads.building.push((id, thread));
            id
        };
        let _building_restore = BuildingRestore { builders: self, id };
        // Building from here on, so a click counted after this raises it.
        if self.0.raised.load(Ordering::SeqCst) == 0 {
            before_lowering();
            set_current(LOWEST);
            // A click counted before that may have raised it already.
            if self.0.raised.load(Ordering::SeqCst) > 0 {
                set_current(NORMAL);
            }
        }
        build()
    }

    /// Runs the builds at normal priority while a click waits for them.
    pub(super) fn raise(&self) -> Raised {
        self.0.raised.fetch_add(1, Ordering::SeqCst);
        for (_, thread) in &self.threads().building {
            set(thread, NORMAL);
        }
        Raised(self.clone())
    }
}

impl Drop for BuildingRestore<'_> {
    fn drop(&mut self) {
        // Normal before it takes the lock: no other thread lowers it.
        set_current(NORMAL);
        self.builders
            .threads()
            .building
            .retain(|(id, _)| *id != self.id);
    }
}

impl Drop for Raised {
    fn drop(&mut self) {
        self.0.0.raised.fetch_sub(1, Ordering::SeqCst);
    }
}

#[cfg(windows)]
mod win {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::Foundation::DuplicateHandle;
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, GetCurrentThread, SetThreadPriority, THREAD_SET_INFORMATION,
    };
    pub(super) use windows_sys::Win32::System::Threading::{
        THREAD_PRIORITY_LOWEST as LOWEST, THREAD_PRIORITY_NORMAL as NORMAL,
    };

    pub(super) type Handle = OwnedHandle;

    /// A handle to the calling thread that another thread can schedule by.
    #[allow(unsafe_code)]
    pub(super) fn current_thread() -> Option<Handle> {
        let mut handle = std::ptr::null_mut();
        // SAFETY: the pseudo handles of the calling process and thread are
        // always valid, and `DuplicateHandle` only writes `handle` when it
        // opens a new handle to the thread, which then has no other owner.
        unsafe {
            if DuplicateHandle(
                GetCurrentProcess(),
                GetCurrentThread(),
                GetCurrentProcess(),
                &mut handle,
                THREAD_SET_INFORMATION,
                0,
                0,
            ) == 0
            {
                None
            } else {
                Some(OwnedHandle::from_raw_handle(handle))
            }
        }
    }

    #[allow(unsafe_code)]
    pub(super) fn set(thread: &Handle, priority: i32) {
        // SAFETY: `thread` is an open handle with `THREAD_SET_INFORMATION`,
        // and `SetThreadPriority` only changes how that thread is scheduled.
        unsafe { SetThreadPriority(thread.as_raw_handle(), priority) };
    }

    pub(super) fn set_current(priority: i32) {
        if let Some(thread) = current_thread() {
            set(&thread, priority);
        }
    }
}

#[cfg(not(windows))]
mod elsewhere {
    pub(super) type Handle = ();
    pub(super) const LOWEST: i32 = 0;
    pub(super) const NORMAL: i32 = 0;

    pub(super) fn current_thread() -> Option<Handle> {
        None
    }

    pub(super) fn set(_thread: &Handle, _priority: i32) {}

    pub(super) fn set_current(_priority: i32) {}
}

#[cfg(windows)]
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[allow(unsafe_code)]
    fn current() -> i32 {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, GetThreadPriority};
        // SAFETY: only reads the calling thread's priority.
        unsafe { GetThreadPriority(GetCurrentThread()) }
    }

    /// What the test asks a build thread.
    enum Ask {
        Priority,
        EndBuild,
    }

    /// A thread running `builds` builds one after another, each until the
    /// test ends it, telling its priority when asked.
    struct BuildThread {
        ask: mpsc::Sender<Ask>,
        told: mpsc::Receiver<i32>,
        thread: std::thread::JoinHandle<i32>,
    }

    impl BuildThread {
        fn start(builders: &Builders, builds: usize) -> Self {
            let builders = builders.clone();
            let (ask, asked) = mpsc::channel();
            let (tell, told) = mpsc::channel();
            let thread = std::thread::spawn(move || {
                for _ in 0..builds {
                    builders.lowered(|| {
                        for ask in &asked {
                            match ask {
                                Ask::Priority => tell.send(current()).expect("the test asks"),
                                Ask::EndBuild => break,
                            }
                        }
                    });
                }
                current()
            });
            Self { ask, told, thread }
        }

        fn priority(&self) -> i32 {
            self.ask.send(Ask::Priority).expect("the thread builds");
            self.told.recv().expect("the thread answers")
        }

        fn end_build(&self) {
            self.ask.send(Ask::EndBuild).expect("the thread builds");
        }

        fn join(self) -> i32 {
            self.thread.join().expect("the thread ends")
        }
    }

    /// A build runs below the frames, at normal priority while a click
    /// waits for the builds, and stays there until it ends; one that starts
    /// during the wait, also on a thread the click raised, starts at normal
    /// priority. Once no click waits, a new build is lowered again. A thread
    /// is at normal priority again once its build is done, so it takes no
    /// lock lowered.
    #[test]
    fn a_click_waiting_for_the_builds_runs_them_at_normal_priority() {
        let builders = Builders::default();
        let first = BuildThread::start(&builders, 3);
        assert_eq!(first.priority(), LOWEST);
        let raised = builders.raise();
        assert_eq!(first.priority(), NORMAL);
        let second = BuildThread::start(&builders, 1);
        assert_eq!(second.priority(), NORMAL);
        first.end_build();
        assert_eq!(first.priority(), NORMAL);
        drop(raised);
        assert_eq!(first.priority(), NORMAL);
        assert_eq!(second.priority(), NORMAL);
        first.end_build();
        assert_eq!(first.priority(), LOWEST);
        first.end_build();
        second.end_build();
        assert_eq!(first.join(), NORMAL);
        assert_eq!(second.join(), NORMAL);
        assert!(builders.threads().building.is_empty());
    }

    /// A click counted after a build found none waiting, before it lowers
    /// itself, still runs that build at normal priority.
    #[test]
    fn a_click_counted_as_a_build_lowers_itself_runs_it_at_normal_priority() {
        let builders = Builders::default();
        let thread = std::thread::spawn({
            let builders = builders.clone();
            move || {
                let mut raised = None;
                let priority = builders.lowered_after(|| raised = Some(builders.raise()), current);
                (raised.is_some(), priority, current())
            }
        });
        let (clicked, building, after) = thread.join().expect("the thread ends");
        assert!(clicked);
        assert_eq!(building, NORMAL);
        assert_eq!(after, NORMAL);
        assert!(builders.threads().building.is_empty());
    }
}
