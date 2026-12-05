//! An STL file is read and reviewed off the window's thread (#2999 LM-6).
//! Reading, parsing and preparing the review of 2.6 million triangles takes
//! about 1.9 s, which froze the window; it now shows the work with a Cancel, as
//! for a STEP or IGES file. Choosing another unit in the review prepares the
//! new review the same way, and Import verifies and builds the reviewed
//! proposal on a thread too (1.3 s); the window then only takes its revision,
//! and a saved model's work-recovery checkpoint of it is written on a thread.

use crate::import_source::read_import_source_until;
use crate::*;
use ketchup_model::document::{ProposalCommitError, ProposalStage, StagedProposalCommit};
use ketchup_model::import::{StlImportError, parse_stl_until};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// The review of an STL file, or why it could not be prepared.
pub(crate) type StlReview = Result<StlImportPreviewPlan, ImportError>;

/// The review of `source` against `snapshot`: its bytes parsed in `source.unit`,
/// planned, and the proposal prepared. It needs nothing of the window.
pub(crate) fn review_stl_source(
    snapshot: &Snapshot,
    source: ImportSourcePlan<ImportLengthUnit>,
) -> StlReview {
    review_stl_source_until(snapshot, source, &AtomicBool::new(false))
}

/// [`review_stl_source`] that stops soon after `cancelled` is set.
fn review_stl_source_until(
    snapshot: &Snapshot,
    source: ImportSourcePlan<ImportLengthUnit>,
    cancelled: &AtomicBool,
) -> StlReview {
    let units = ImportUnitDecision::new(source.unit, ImportUnitAuthority::UserDeclared);
    let review = bounded_parser::run_bounded_parser(source.format, || {
        parse_stl_until(&source.source, units, cancelled)
    })
    .map_err(|error| source.failed(error))?
    .map_err(|error| source.failed(error))?;
    if cancelled.load(Ordering::Relaxed) {
        return Err(source.failed(StlImportError::Cancelled));
    }
    review_parsed_stl(snapshot, source, review)
}

/// The review of `source` against `snapshot` from the `review` already parsed
/// from its bytes.
pub(crate) fn review_parsed_stl(
    snapshot: &Snapshot,
    source: ImportSourcePlan<ImportLengthUnit>,
    review: ParsedStlMesh,
) -> StlReview {
    let source_name = source.verify_seal(snapshot)?;
    let units = ImportUnitDecision::new(source.unit, ImportUnitAuthority::UserDeclared);
    let batch = plan_parsed_stl_import(
        snapshot,
        review.clone(),
        source.source_sha256,
        source.source_byte_len,
        source_name,
        units,
    )
    .map_err(|error| source.failed(error))?;
    let proposal = snapshot
        .prepare_proposal_with_context(batch, ProposalContext::canonical_preview())
        .map_err(|error| source.failed(error))?;
    Ok(StlImportPreviewPlan {
        source,
        review,
        proposal,
    })
}

/// Whether the reviewed mesh, planned against `snapshot`, gives exactly the
/// batch the review's proposal carries. The sealed bytes are the reviewed ones
/// and their parsed mesh stands, so the file is neither read nor parsed again.
pub(crate) fn check_reviewed_stl_batch(
    snapshot: &Snapshot,
    plan: &StlImportPreviewPlan,
) -> Result<(), ImportError> {
    let source = &plan.source;
    let source_name = source.verify_seal(snapshot)?;
    let units = ImportUnitDecision::new(source.unit, ImportUnitAuthority::UserDeclared);
    let batch = plan_parsed_stl_import(
        snapshot,
        plan.review.clone(),
        source.source_sha256,
        source.source_byte_len,
        source_name,
        units,
    )
    .map_err(|error| source.failed(error))?;
    if plan.proposal.batch() != &batch {
        return Err(source.error(ImportFailure::ReviewChanged));
    }
    Ok(())
}

/// The reviewed proposal checked, verified and built on `stage`.
fn stage_stl_import(
    stage: ProposalStage,
    plan: &StlImportPreviewPlan,
) -> Result<StagedProposalCommit, ImportError> {
    check_reviewed_stl_batch(&stage.current(), plan)?;
    stage
        .commit(&plan.proposal)
        .map_err(|error| plan.source.failed(error))
}

/// The Import of a reviewed STL being verified and built on a thread.
pub(crate) struct StlImportTask {
    pending: Arc<PendingStlImport>,
    /// The document or edit context changed since Import: the review is stale.
    pub(super) invalidated: bool,
    /// How often the Import was verified again because the document changed
    /// under it without the review going stale.
    pub(super) restaged: u32,
    receiver: Receiver<Result<StagedProposalCommit, ImportError>>,
}

/// An STL review being prepared on a thread.
pub(crate) struct StlReviewTask {
    path: PathBuf,
    /// The review replaces the open one's unit instead of opening a new one.
    unit_change: bool,
    document: DocumentId,
    revision: u64,
    receiver: Receiver<StlReview>,
    /// Set when the task is dropped, cancelled or replaced: the thread stops reading and
    /// parsing and lets the memory go (review 2026-12-02 R1202ac-STL-1300).
    cancelled: Arc<AtomicBool>,
}

impl Drop for StlReviewTask {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

impl KetchupApp {
    /// Reads the STL file at `path` and prepares its review: on a thread while
    /// the window shows it, else here.
    pub(crate) fn start_stl_import_review(&mut self, path: PathBuf) {
        let snapshot = self.document.current();
        let review = move |path: &Path, cancelled: &AtomicBool| -> StlReview {
            let source = read_import_source_until(ImportFormat::Stl, path, cancelled)?;
            let source = ImportSourcePlan::seal(
                ImportFormat::Stl,
                path.to_owned(),
                source,
                ImportLengthUnit::Millimetre,
                &snapshot,
            );
            review_stl_source_until(&snapshot, source, cancelled)
        };
        match self.file.activity.context.clone() {
            Some(context) => self.queue_stl_review(path, false, &context, review),
            None => {
                let review = review(&path, &AtomicBool::new(false));
                self.open_stl_review(path, review, true);
            }
        }
    }

    /// Prepares the open review again from its sealed bytes in `source.unit`:
    /// on a thread while the window shows it, else here.
    pub(crate) fn start_stl_unit_review(&mut self, source: ImportSourcePlan<ImportLengthUnit>) {
        let snapshot = self.document.current();
        let path = source.path.clone();
        let review = move |_: &Path, cancelled: &AtomicBool| {
            review_stl_source_until(&snapshot, source, cancelled)
        };
        match self.file.activity.context.clone() {
            Some(context) => self.queue_stl_review(path, true, &context, review),
            None => {
                let review = review(&path, &AtomicBool::new(false));
                self.replace_stl_review(review, true);
            }
        }
    }

    /// Runs `review` on a thread; the window picks up its result.
    pub(crate) fn queue_stl_review(
        &mut self,
        path: PathBuf,
        unit_change: bool,
        context: &egui::Context,
        review: impl FnOnce(&Path, &AtomicBool) -> StlReview + Send + 'static,
    ) {
        let snapshot = self.document.current();
        let (sender, receiver) = channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        let (thread_path, repaint, thread_cancelled) =
            (path.clone(), context.clone(), Arc::clone(&cancelled));
        std::thread::spawn(move || {
            if sender.send(review(&thread_path, &thread_cancelled)).is_ok() {
                repaint.request_repaint();
            }
        });
        // A review still being prepared is dropped here, and so cancelled.
        self.file.activity.stl_reviewing = Some(StlReviewTask {
            path,
            unit_change,
            document: snapshot.document_id(),
            revision: snapshot.revision_id(),
            receiver,
            cancelled,
        });
    }

    pub(super) fn poll_stl_review(&mut self, context: &egui::Context) {
        let Some(task) = self.file.activity.stl_reviewing.take() else {
            return;
        };
        let review = match task.receiver.try_recv() {
            Ok(review) => review,
            Err(TryRecvError::Empty) => {
                self.file.activity.stl_reviewing = Some(task);
                return;
            }
            Err(TryRecvError::Disconnected) => Err(ImportError::failed(
                ImportFormat::Stl,
                "the thread that reviews the file stopped",
            )),
        };
        let snapshot = self.document.current();
        // An edit while the review was prepared (by MCP, say) makes it stale.
        let current =
            task.document == snapshot.document_id() && task.revision == snapshot.revision_id();
        if task.unit_change {
            self.replace_stl_review(review, current);
        } else {
            self.open_stl_review(task.path.clone(), review, current);
        }
        context.request_repaint();
    }

    /// Stops preparing an STL review; an open review keeps its unit.
    pub(super) fn cancel_stl_review(&mut self) {
        // Dropping the task tells its thread to stop.
        self.file.activity.stl_reviewing = None;
    }

    fn open_stl_review(&mut self, path: PathBuf, review: StlReview, current: bool) {
        let review = review.and_then(|plan| {
            if current {
                Ok(plan)
            } else {
                Err(plan.source.error(ImportFailure::ReviewStale))
            }
        });
        match review {
            Ok(plan) => self.modal.open(PendingStlImport {
                plan,
                review_error: None,
                invalidated: false,
            }),
            Err(reason) => {
                self.modal.close::<PendingStlImport>();
                self.report_import_failure(&path, &reason);
            }
        }
    }

    /// Imports the reviewed STL: verified and built on a thread while the
    /// window shows it, else here.
    pub(crate) fn start_stl_import(&mut self, pending: PendingStlImport) {
        let context = self.file.activity.context.clone();
        self.verify_stl_import(Arc::new(pending), context, 0);
    }

    /// Verifies and builds `pending` on a thread that repaints `context`, else
    /// here; `restaged` counts the earlier attempts the document outran.
    fn verify_stl_import(
        &mut self,
        pending: Arc<PendingStlImport>,
        context: Option<egui::Context>,
        restaged: u32,
    ) {
        let threaded = !pending.invalidated
            && pending.review_error.is_none()
            // A program following the batch extends it: that commit stays here.
            && matches!(
                self.plan_underlay_program_update(pending.plan.proposal.batch()),
                Ok(None)
            );
        let Some(context) = context.filter(|_| threaded) else {
            if let Err(error) = self.import_stl_from(&pending) {
                // The import has shown the refusal; logged with its cause (TST-140).
                ketchup_rejection::log!("STL import refused: {error}");
            }
            return;
        };
        let stage = self.document.proposal_stage();
        let (sender, receiver) = channel();
        let thread_pending = Arc::clone(&pending);
        std::thread::spawn(move || {
            if sender
                .send(stage_stl_import(stage, &thread_pending.plan))
                .is_ok()
            {
                context.request_repaint();
            }
        });
        self.file.activity.stl_importing = Some(StlImportTask {
            pending,
            invalidated: false,
            restaged,
            receiver,
        });
    }

    pub(super) fn poll_stl_import(&mut self, context: &egui::Context) {
        let Some(task) = self.file.activity.stl_importing.take() else {
            return;
        };
        let staged = match task.receiver.try_recv() {
            Ok(staged) => staged,
            Err(TryRecvError::Empty) => {
                self.file.activity.stl_importing = Some(task);
                return;
            }
            Err(TryRecvError::Disconnected) => Err(ImportError::failed(
                ImportFormat::Stl,
                "the thread that imports the file stopped",
            )),
        };
        context.request_repaint();
        let source = &task.pending.plan.source;
        let result = match staged {
            _ if task.invalidated => Err(source.error(ImportFailure::ReviewStale)),
            Err(error) => Err(error),
            Ok(staged) => match self.complete_mutation_checkpointed_on_thread(context, |document| {
                document.publish_staged_proposal(staged)
            }) {
                Ok(_) => Ok(()),
                // The document changed without the review going stale (an exact
                // result came in): verified again against it as it is now, on a
                // thread too; here it froze the window as long as the first
                // time (review R1202ac §4).
                Err(WorkRecoveryMutationError::Mutation(ProposalCommitError::Stale(_))) => {
                    let pending = Arc::clone(&task.pending);
                    self.verify_stl_import(pending, Some(context.clone()), task.restaged + 1);
                    return;
                }
                Err(error) => Err(source.failed(error)),
            },
        };
        if let Err(error) = self.report_import_outcome(source, result) {
            // The import has shown the refusal; logged with its cause (TST-140).
            ketchup_rejection::log!("STL import refused: {error}");
        }
        drop(task);
    }

    /// Stops an Import being verified on a thread: nothing is imported.
    pub(super) fn cancel_stl_import(&mut self) {
        self.file.activity.stl_importing = None;
    }

    fn replace_stl_review(&mut self, review: StlReview, current: bool) {
        let Some(pending) = self.modal.get_mut::<PendingStlImport>() else {
            return;
        };
        match review {
            Ok(plan) => {
                pending.plan = plan;
                pending.review_error = None;
            }
            Err(error) => pending.review_error = Some(error.to_string()),
        }
        pending.invalidated |= !current;
    }
}
