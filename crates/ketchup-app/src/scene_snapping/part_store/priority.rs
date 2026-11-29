//! How the threads building parts' snaps are scheduled. On Windows they run
//! below the frames, so the frames drawn right after an edit go first (SI-8
//! A/B 2026-11-29), and back at normal priority while a click waits for
//! them: on a busy machine a lowered build kept a click waiting 122 ms for a
//! part that builds in 10 (SI-8 click-wait probe 2026-11-29). Elsewhere
//! there is no per-thread priority that works everywhere, so they stay.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

#[cfg(not(windows))]
use elsewhere::{Handle, LOWEST, NORMAL, current_thread, set};
#[cfg(windows)]
use win::{Handle, LOWEST, NORMAL, current_thread, set};

/// The build threads of one store. Clones share them.
#[derive(Clone, Default)]
pub(super) struct Builders(Arc<Mutex<Threads>>);

#[derive(Default)]
struct Threads {
    running: Vec<(u64, Handle)>,
    next: u64,
    /// How many waits for the builds are running.
    raised: usize,
}

/// The calling thread, a build thread until this is dropped.
pub(super) struct Lowered {
    builders: Builders,
    id: u64,
}

/// The build threads at normal priority until this is dropped.
pub(super) struct Raised(Builders);

impl Builders {
    fn threads(&self) -> MutexGuard<'_, Threads> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Lowers the calling thread, at once unless a wait raised the builds.
    pub(super) fn lower_current(&self) -> Lowered {
        let mut threads = self.threads();
        let id = threads.next;
        threads.next += 1;
        if let Some(thread) = current_thread() {
            set(&thread, if threads.raised > 0 { NORMAL } else { LOWEST });
            threads.running.push((id, thread));
        }
        Lowered {
            builders: self.clone(),
            id,
        }
    }

    /// Runs the build threads, and those that start meanwhile, at normal
    /// priority while a click waits for them.
    pub(super) fn raise(&self) -> Raised {
        let mut threads = self.threads();
        threads.raised += 1;
        if threads.raised == 1 {
            for (_, thread) in &threads.running {
                set(thread, NORMAL);
            }
        }
        Raised(self.clone())
    }
}

impl Drop for Lowered {
    fn drop(&mut self) {
        self.builders
            .threads()
            .running
            .retain(|(id, _)| *id != self.id);
    }
}

impl Drop for Raised {
    fn drop(&mut self) {
        let mut threads = self.0.threads();
        threads.raised -= 1;
        if threads.raised == 0 {
            for (_, thread) in &threads.running {
                set(thread, LOWEST);
            }
        }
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
}

#[cfg(test)]
mod tests {
    /// A build thread runs below the frames, at normal priority while a
    /// click waits for the builds, and below them again after; one that
    /// starts during the wait starts at normal priority.
    #[cfg(windows)]
    #[test]
    #[allow(unsafe_code)]
    fn a_click_waiting_for_the_builds_runs_them_at_normal_priority() {
        use super::*;
        use std::sync::mpsc;
        use windows_sys::Win32::System::Threading::{GetCurrentThread, GetThreadPriority};
        let builders = Builders::default();
        let build_thread = |builders: &Builders| {
            let builders = builders.clone();
            let (ask, asked) = mpsc::channel::<()>();
            let (tell, told) = mpsc::channel();
            let thread = std::thread::spawn(move || {
                let _lower_guard = builders.lower_current();
                for () in asked {
                    // SAFETY: only reads the calling thread's priority.
                    tell.send(unsafe { GetThreadPriority(GetCurrentThread()) })
                        .expect("the test asks");
                }
            });
            (ask, told, thread)
        };
        let priority = |(ask, told, _): &(mpsc::Sender<()>, mpsc::Receiver<i32>, _)| {
            ask.send(()).expect("the thread runs");
            told.recv().expect("the thread answers")
        };
        let first = build_thread(&builders);
        assert_eq!(priority(&first), LOWEST);
        let raised = builders.raise();
        assert_eq!(priority(&first), NORMAL);
        let second = build_thread(&builders);
        assert_eq!(priority(&second), NORMAL);
        drop(raised);
        assert_eq!(priority(&first), LOWEST);
        assert_eq!(priority(&second), LOWEST);
        for (ask, _, thread) in [first, second] {
            drop(ask);
            thread.join().expect("the thread ends");
        }
        assert!(builders.threads().running.is_empty());
    }
}
