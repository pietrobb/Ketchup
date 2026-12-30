//! The work-recovery checkpoint of an imported STL is written on a thread
//! (#2999 LM-6). In a saved model the checkpoint of 2.6 million imported
//! triangles is 62 MB and took 0.45 s to write, which froze the window in the
//! frame that published the import. Whatever next reads or replaces the
//! checkpoint first takes that write's result.

use crate::*;
use ketchup_model::persistence::{self, FileIdentity, FilePersistenceError};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// How long a typed note can be missing from the work-recovery checkpoint: it is
/// not written at every letter.
const NOTES_BEHIND: std::time::Duration = std::time::Duration::from_secs(1);

/// When an edit's work-recovery checkpoint is written.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Checkpoint {
    /// With the edit, in its transaction: an edit whose checkpoint cannot be
    /// written is undone.
    WithEdit,
    /// On a thread once the edit is published: a write that fails is reported,
    /// and the next frame writes the checkpoint again.
    OnThread,
}

pub(crate) struct CheckpointTask {
    pub(super) path: PathBuf,
    pub(super) receiver: Receiver<Result<FileIdentity, FilePersistenceError>>,
}

impl KetchupApp {
    /// Completes `mutate` as [`Self::complete_mutation_with_work_recovery`] does,
    /// but writes its checkpoint on a thread that repaints `context`.
    pub(crate) fn complete_mutation_checkpointed_on_thread<T, E>(
        &mut self,
        context: &egui::Context,
        mutate: impl FnOnce(&mut DocumentStore) -> Result<T, E>,
    ) -> Result<T, WorkRecoveryMutationError<E>> {
        // Activities are polled after the frame put its context away; without
        // one the checkpoint would be written here, in the frame.
        let frame = self.file.activity.context.replace(context.clone());
        let completed = self.complete_mutation_with_publication(
            Checkpoint::OnThread,
            |document| mutate(document).map(|value| (value, ())),
            |_, ()| {},
        );
        self.file.activity.context = frame;
        completed
    }

    /// Writes the checkpoint of the window's edits on a thread where one is due;
    /// without a window to repaint, here.
    pub(super) fn start_background_checkpoint(&mut self) {
        let Some(context) = self.file.activity.context.clone() else {
            self.refresh_work_recovery_checkpoint();
            return;
        };
        if self.file.activity.saving.is_some() || self.reading_document() || !self.is_dirty() {
            return;
        }
        let Some((path, base)) = self.checkpoint_target() else {
            return;
        };
        if let Err(error) = self.acquire_work_recovery_lock() {
            self.report_file_persistence_error("error-save-document", &path, &error);
            if self.file.work_recovery_identity.is_none() {
                self.file.work_recovery_lock = None;
            }
            return;
        }
        if self.file.work_recovery_off {
            return;
        }
        let document = self.document.fork_for_planning();
        let container = self.file.container_data.clone();
        let expected = self.file.work_recovery_identity;
        let worker_path = path.clone();
        let (sender, receiver) = channel();
        std::thread::spawn(move || {
            let written = persistence::publish_work_recovery(
                &worker_path,
                &document,
                &container,
                base,
                expected,
            );
            if sender.send(written).is_ok() {
                context.request_repaint();
            }
        });
        // Nothing else writes the checkpoint until this write is settled.
        self.file.work_recovery_digest = Some(self.document.history_digest());
        self.file.activity.checkpointing = Some(CheckpointTask { path, receiver });
    }

    /// Writes the checkpoint again, on a thread, for notes typed since: they change
    /// no revision, so [`Self::refresh_work_recovery_checkpoint`] sees nothing new.
    pub(super) fn checkpoint_typed_notes(&mut self, context: &egui::Context) {
        let Some(since) = self.viewer_prep.recovery_behind else {
            return;
        };
        let left = NOTES_BEHIND.saturating_sub(since.elapsed());
        if !left.is_zero() {
            context.request_repaint_after(left);
            return;
        }
        if !self.settle_background_checkpoint(false)
            || self.file.pending_work_recovery_cleanup.is_some()
        {
            return;
        }
        self.viewer_prep.recovery_behind = None;
        self.file.work_recovery_digest = None;
        let frame = self.file.activity.context.replace(context.clone());
        self.start_background_checkpoint();
        self.file.activity.context = frame;
    }

    /// Takes the result of the checkpoint written on a thread, waiting for it
    /// when `wait`. False while it is still being written.
    pub(crate) fn settle_background_checkpoint(&mut self, wait: bool) -> bool {
        let Some(task) = self.file.activity.checkpointing.take() else {
            return true;
        };
        let received = if wait {
            task.receiver.recv().ok()
        } else {
            match task.receiver.try_recv() {
                Ok(written) => Some(written),
                Err(TryRecvError::Empty) => {
                    self.file.activity.checkpointing = Some(task);
                    return false;
                }
                Err(TryRecvError::Disconnected) => None,
            }
        };
        let written = received.unwrap_or_else(|| {
            Err(FilePersistenceError::Io(std::io::Error::other(
                "the thread that writes the work-recovery checkpoint stopped",
            )))
        });
        match written {
            Ok(identity) => self.file.work_recovery_identity = Some(identity),
            Err(error) => {
                match error.published_identity(&persistence::work_recovery_path(&task.path)) {
                    Some(identity) => self.file.work_recovery_identity = Some(identity),
                    // Still due: the next frame writes it.
                    None => self.file.work_recovery_digest = None,
                }
                self.report_file_persistence_error("error-save-document", &task.path, &error);
            }
        }
        if self.file.work_recovery_identity.is_none() {
            self.file.work_recovery_lock = None;
        }
        true
    }
}
