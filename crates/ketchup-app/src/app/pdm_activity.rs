//! Local PDM review: the dialog, and its operations on a thread.
//!
//! Releasing, verifying, comparing and listing a repository ran in the frame of
//! their button, with a cancel flag nobody could set, so a large or slow
//! repository froze the window (review 2026-11-26 R1126ac §6.4, P3 PDM). They
//! run on a thread now; the window shows them as file activity, and Cancel
//! stops them before they write anything. A cancel and the write of a release
//! race for one atomic state ([`PdmCancel`]), so a cancelled release never
//! leaves a file.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use ketchup_application::pdm_workflow::{PdmCancel, PdmWorkflowError};

use crate::*;

/// What a PDM operation answered.
pub(crate) enum PdmOutcome {
    Catalog(Result<Vec<ReleaseCatalogEntry>, PdmWorkflowError>),
    Opened(Result<ReleaseManifest, PdmWorkflowError>),
    Compared(Result<ReleaseComparison, PdmWorkflowError>),
    Created(Result<ReleaseManifest, PdmWorkflowError>),
}

/// A PDM operation running on its thread.
pub(crate) struct PdmJob {
    receiver: Receiver<PdmOutcome>,
    cancelled: Arc<PdmCancel>,
    document_id: u64,
}

impl PdmJob {
    /// Cancelled and waiting for its thread to answer; the window is free.
    fn stopping(&self) -> bool {
        self.cancelled.is_cancelled()
    }
}

impl KetchupApp {
    /// A PDM operation runs and was not cancelled.
    pub(crate) fn pdm_running(&self) -> bool {
        self.reviews
            .pdm_job
            .as_ref()
            .is_some_and(|job| !job.stopping())
    }

    /// Stops the running PDM operation. A release that already claimed its
    /// write is not stopped: it keeps running and is reported as created.
    pub(crate) fn cancel_pdm_job(&mut self) {
        if let Some(job) = &self.reviews.pdm_job {
            job.cancelled.cancel();
        }
    }

    /// The next PDM operation's thread meets the test at the returned barrier
    /// when it starts and again before it works, so a test can act while it
    /// surely runs.
    #[cfg(feature = "testing")]
    pub fn headless_hold_next_pdm_job(&mut self) -> Arc<std::sync::Barrier> {
        let gate = Arc::new(std::sync::Barrier::new(2));
        self.reviews.pdm_gate = Some(Arc::clone(&gate));
        gate
    }

    fn start_pdm_job(
        &mut self,
        context: &egui::Context,
        work: impl FnOnce(&PdmCancel) -> PdmOutcome + Send + 'static,
    ) {
        let (sender, receiver) = channel();
        let cancelled = Arc::new(PdmCancel::default());
        let (repaint, thread_cancelled) = (context.clone(), Arc::clone(&cancelled));
        #[cfg(feature = "testing")]
        let gate = self.reviews.pdm_gate.take();
        std::thread::spawn(move || {
            #[cfg(feature = "testing")]
            if let Some(gate) = gate {
                gate.wait();
                gate.wait();
            }
            if sender.send(work(&thread_cancelled)).is_ok() {
                repaint.request_repaint();
            }
        });
        self.reviews.pdm_job = Some(PdmJob {
            receiver,
            cancelled,
            document_id: self.document.current().document_id().0,
        });
    }

    pub(super) fn poll_pdm_job(&mut self, context: &egui::Context) {
        let Some(job) = self.reviews.pdm_job.take() else {
            return;
        };
        match job.receiver.try_recv() {
            Ok(outcome) => self.show_pdm_outcome(outcome, job.document_id),
            Err(TryRecvError::Empty) => {
                self.reviews.pdm_job = Some(job);
                return;
            }
            Err(TryRecvError::Disconnected) => {
                self.digest = self.catalog.text("pdm-thread-stopped");
            }
        }
        context.request_repaint();
    }

    fn show_pdm_outcome(&mut self, outcome: PdmOutcome, document_id: u64) {
        let dialog = self.reviews.pdm_review_dialog.as_mut();
        let key = match outcome {
            PdmOutcome::Catalog(Ok(catalog)) => {
                if let Some(pending) = dialog {
                    if let Some(latest) = catalog
                        .iter()
                        .rev()
                        .find(|entry| entry.document_id == document_id)
                    {
                        if pending.parent_release_id.is_empty() {
                            pending.parent_release_id.clone_from(&latest.release_id);
                        }
                        if pending.release_id.is_empty() {
                            pending.release_id.clone_from(&latest.release_id);
                        }
                    }
                    pending.catalog = catalog;
                }
                "pdm-catalog-ready"
            }
            PdmOutcome::Opened(Ok(manifest)) => {
                if let Some(pending) = dialog {
                    pending.opened = Some(manifest);
                }
                "pdm-open-verified"
            }
            PdmOutcome::Compared(Ok(comparison)) => {
                if let Some(pending) = dialog {
                    pending.comparison = Some(comparison);
                }
                "pdm-comparison-ready"
            }
            PdmOutcome::Created(Ok(manifest)) => {
                if let Some(pending) = dialog {
                    pending.release_id.clone_from(&manifest.release_id);
                    pending.parent_release_id.clone_from(&manifest.release_id);
                    pending.opened = Some(manifest);
                }
                "pdm-release-created"
            }
            PdmOutcome::Catalog(Err(PdmWorkflowError::Cancelled))
            | PdmOutcome::Opened(Err(PdmWorkflowError::Cancelled))
            | PdmOutcome::Compared(Err(PdmWorkflowError::Cancelled))
            | PdmOutcome::Created(Err(PdmWorkflowError::Cancelled)) => "digest-cancelled",
            PdmOutcome::Catalog(Err(error))
            | PdmOutcome::Opened(Err(error))
            | PdmOutcome::Compared(Err(error)) => {
                self.digest = error.to_string();
                return;
            }
            PdmOutcome::Created(Err(error)) => {
                self.digest = failed("pdm.create", error).reason_text().to_owned();
                return;
            }
        };
        self.digest = self.catalog.text(key);
    }

    pub(crate) fn show_pdm_review_window(&mut self, context: &egui::Context) {
        // A running operation is picked up with the file activity; a cancelled
        // one, which that no longer shows, here.
        if self.reviews.pdm_job.as_ref().is_some_and(PdmJob::stopping) {
            self.poll_pdm_job(context);
        }
        let Some(mut pending) = self.reviews.pdm_review_dialog.take() else {
            return;
        };
        let idle = self.reviews.pdm_job.is_none();
        let mut open = true;
        let mut refresh = false;
        let mut open_release = false;
        let mut compare = false;
        let mut create = false;
        let mut cancel = false;
        egui::Window::new(self.catalog.text("pdm-review-title"))
            .id(egui::Id::new(crate::app::dialog_keys::PDM))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .show(context, |ui| {
                self.pdm_review_fields(ui, &mut pending);
                let button = |ui: &mut egui::Ui, key: &str| {
                    ui.add_enabled(idle, egui::Button::new(self.catalog.text(key)))
                        .clicked()
                };
                ui.horizontal(|ui| {
                    refresh = button(ui, "pdm-catalog-refresh");
                    open_release = button(ui, "pdm-open-release");
                    compare = button(ui, "pdm-compare-releases");
                });
                ui.horizontal(|ui| {
                    create = button(ui, "pdm-confirm-create");
                    if ui.button(self.catalog.text("dialog-cancel")).clicked() {
                        cancel = true;
                    }
                });
            });

        if idle && (refresh || open_release || compare || create) {
            self.start_pdm_request(context, &pending, [refresh, open_release, compare, create]);
        }
        if open && !cancel {
            self.reviews.pdm_review_dialog = Some(pending);
        } else {
            // Closing the dialog stops what it started.
            self.cancel_pdm_job();
        }
    }

    fn pdm_review_fields(&self, ui: &mut egui::Ui, pending: &mut PdmReviewDialog) {
        ui.label(format!(
            "Revision {} · Epoch {} · SHA-256 {}",
            pending.source.revision, pending.source.mutation_epoch, pending.source.canonical_digest
        ));
        for (label, value) in [
            ("pdm-repository", &mut pending.repository),
            ("pdm-parent-release", &mut pending.parent_release_id),
            ("pdm-release-id", &mut pending.release_id),
            ("pdm-compare-release", &mut pending.compare_release_id),
            ("pdm-audit-actor", &mut pending.actor),
            ("pdm-audit-note", &mut pending.note),
        ] {
            ui.horizontal(|ui| {
                ui.label(self.catalog.text(label));
                ui.text_edit_singleline(value);
            });
        }
        ui.label(self.catalog.text("pdm-dependencies"));
        ui.text_edit_multiline(&mut pending.dependencies);
        ui.label(self.catalog.text("pdm-dependencies-help"));
        if !pending.catalog.is_empty() {
            ui.separator();
            ui.label(self.catalog.format(
                "pdm-catalog-count",
                &BTreeMap::from([("count", pending.catalog.len().to_string())]),
            ));
            for entry in pending.catalog.iter().rev().take(4) {
                ui.monospace(format!(
                    "{} · r{} · {} · {} dependencies",
                    entry.release_id, entry.revision, entry.audit.actor, entry.dependency_count
                ));
            }
        }
        if let Some(manifest) = &pending.opened {
            ui.separator();
            ui.label(self.catalog.text("pdm-open-verified"));
            ui.monospace(format!(
                "{} · r{} · SHA-256 {}",
                manifest.release_id, manifest.document.revision, manifest.document.canonical_digest
            ));
        }
        if let Some(comparison) = &pending.comparison {
            ui.separator();
            let verdict = match comparison.conflict_verdict {
                ReleaseConflictVerdict::AlreadyCurrent => "already current",
                ReleaseConflictVerdict::FastForward => "fast forward",
                ReleaseConflictVerdict::IncomingBehind => "incoming behind",
                ReleaseConflictVerdict::DivergedConflict => "diverged conflict",
                ReleaseConflictVerdict::UnrelatedConflict => "unrelated conflict",
            };
            ui.label(format!(
                "{}: {verdict} · document changed: {} · dependency changes: {}",
                self.catalog.text("pdm-comparison"),
                comparison.document_changed,
                comparison.dependency_changes.len()
            ));
        }
    }

    /// Starts the operation whose button was pressed, on the state the
    /// dialog was opened for.
    fn start_pdm_request(
        &mut self,
        context: &egui::Context,
        pending: &PdmReviewDialog,
        [refresh, open_release, compare, create]: [bool; 4],
    ) {
        let current =
            PdmDocumentState::observed(self.document.current(), self.document.mutation_epoch());
        let source = pending.source.clone();
        let repository = pending.repository.clone();
        let release_id = pending.release_id.trim().to_owned();
        if refresh {
            self.start_pdm_job(context, move |cancelled| {
                PdmOutcome::Catalog(LocalPdmWorkflow::new().catalog(
                    &current,
                    &source,
                    &repository,
                    cancelled,
                ))
            });
        } else if open_release {
            self.start_pdm_job(context, move |cancelled| {
                PdmOutcome::Opened(
                    LocalPdmWorkflow::new()
                        .open(&current, &source, &repository, &release_id, cancelled)
                        .map(|release| release.manifest),
                )
            });
        } else if compare {
            let other = pending.compare_release_id.trim().to_owned();
            self.start_pdm_job(context, move |cancelled| {
                PdmOutcome::Compared(LocalPdmWorkflow::new().compare(
                    &current,
                    &source,
                    &repository,
                    &release_id,
                    &other,
                    cancelled,
                ))
            });
        } else if create {
            let request = match pdm_create_request(pending) {
                Ok(request) => request,
                Err(rejection) => {
                    self.digest = rejection.reason_text().to_owned();
                    return;
                }
            };
            let container_data = self.file.container_data.clone();
            self.start_pdm_job(context, move |cancelled| {
                PdmOutcome::Created(LocalPdmWorkflow::new().create(
                    &current,
                    &container_data,
                    &source,
                    &request,
                    true,
                    cancelled,
                ))
            });
        }
    }
}

fn pdm_create_request(pending: &PdmReviewDialog) -> Result<PdmCreateReleaseRequest, Rejection> {
    let dependencies = pending
        .dependencies
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            line.split_once('=')
                .map(|(logical, source)| (logical.trim(), source.trim()))
                .filter(|(logical, source)| !logical.is_empty() && !source.is_empty())
                .map(|(logical, source)| ReleaseDependencyInput::new(logical, source))
                .ok_or_else(|| {
                    Rejection::new("pdm.dependency_line", RejectionPhase::Validation)
                        .target(line.to_owned())
                        .reason(format!(
                            "PDM dependency line {line:?} must use logical/path=source/path"
                        ))
                })
        })
        .collect::<Result<Vec<_>, Rejection>>()?;
    Ok(PdmCreateReleaseRequest {
        repository: PathBuf::from(pending.repository.trim()),
        parent_release_id: (!pending.parent_release_id.trim().is_empty())
            .then(|| pending.parent_release_id.trim().to_owned()),
        dependencies,
        audit: ReleaseAudit::new(
            pending.actor.trim(),
            super::document::current_unix_time_ms()?,
            pending.note.trim(),
        ),
    })
}
