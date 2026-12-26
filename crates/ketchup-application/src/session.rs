//! Stateful, GUI-independent canonical CAD authoring. All lengths are millimetres.
use crate::{
    evaluation::*,
    plan_assistant_cad_edit_program,
    validation::{AssistantValidationSelection, assistant_validation_context_with_worker},
};
use ketchup_assistant::sidecar::{AssistantCadEditProgram, AssistantRejectionDiagnostic};
use ketchup_model::document::{
    CanonicalCommand, CanonicalError, CommandBatch, DocumentStore, OccurrenceId, Proposal,
    ProposalBudget, ProposalCommitError, ProposalContext, ProposalPrepareError, Snapshot,
    VerifiedProposalCommit,
};
use ketchup_model::exact_product::ExactResultRegistry;
use ketchup_model::persistence::{self, ContainerData};
use ketchup_rejection::{Reason, dropped};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[derive(Clone, Debug)]
pub struct SessionSettings {
    /// None discovers the verified worker beside this executable or its parent.
    pub exact_worker_path: Option<PathBuf>,
    pub evaluation_timeout: Duration,
}
impl Default for SessionSettings {
    fn default() -> Self {
        Self {
            exact_worker_path: None,
            evaluation_timeout: Duration::from_secs(30),
        }
    }
}
#[derive(Clone, Copy, Debug, Default)]
pub struct SaveOptions {
    pub overwrite: bool,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecoveryState {
    requested_path: PathBuf,
    source_path: PathBuf,
    /// The file a work-recovery checkpoint opened in its place was made from;
    /// the session's own checkpoints are made from it too. None for a backup.
    work_recovery_base: Option<persistence::FileIdentity>,
}
impl RecoveryState {
    #[must_use]
    pub fn requested_path(&self) -> &Path {
        &self.requested_path
    }
    #[must_use]
    pub fn source_path(&self) -> &Path {
        &self.source_path
    }
}
#[derive(Debug)]
pub enum SessionError {
    Planning(Box<AssistantRejectionDiagnostic>),
    Prepare(ProposalPrepareError),
    Commit(ProposalCommitError),
    Canonical(CanonicalError),
    Persistence(persistence::FilePersistenceError),
    /// The file opened review-only; the audit names the losses or unknown extensions.
    ReviewOnly(Box<persistence::LoadAudit>),
    NoUndo,
    NoRedo,
    Evaluation(ExactEvaluationError),
}
impl std::fmt::Display for SessionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Persistence(error) => error.fmt(f),
            Self::Prepare(error) => error.fmt(f),
            _ => write!(f, "{self:?}"),
        }
    }
}
impl std::error::Error for SessionError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Persistence(error) => Some(error),
            _ => None,
        }
    }
}

pub struct DocumentSession {
    document: DocumentStore,
    container_data: ContainerData,
    settings: SessionSettings,
    path: Option<PathBuf>,
    recovery: Option<RecoveryState>,
    file_identity: Option<persistence::FileIdentity>,
    work_recovery_identity: Option<persistence::FileIdentity>,
    work_recovery_lock: Option<persistence::WorkRecoveryLock>,
    pending_work_recovery_cleanup: Option<(PathBuf, persistence::FileIdentity)>,
    saved_digest: Option<String>,
    exact_results: ExactResultRegistry,
    topology_results: ExactResultRegistry,
    full_exact_baseline: Option<ExactSource>,
    incremental_exact_plan: Option<IncrementalExactPlan>,
    load_notices: Vec<persistence::LoadNotice>,
    work_recovery_set_aside: Option<Result<PathBuf, persistence::FilePersistenceError>>,
}
impl Default for DocumentSession {
    fn default() -> Self {
        Self::new(SessionSettings::default())
    }
}
impl DocumentSession {
    pub fn new(settings: SessionSettings) -> Self {
        Self {
            document: DocumentStore::new(),
            container_data: ContainerData::default(),
            settings,
            path: None,
            recovery: None,
            file_identity: None,
            work_recovery_identity: None,
            work_recovery_lock: None,
            pending_work_recovery_cleanup: None,
            saved_digest: None,
            exact_results: ExactResultRegistry::default(),
            topology_results: ExactResultRegistry::default(),
            full_exact_baseline: None,
            incremental_exact_plan: None,
            load_notices: Vec::new(),
            work_recovery_set_aside: None,
        }
    }
    /// Everything the open of this session's file did other than read the file
    /// as it is, in order.
    #[must_use]
    pub fn load_notices(&self) -> &[persistence::LoadNotice] {
        &self.load_notices
    }
    /// Where the unusable work-recovery checkpoint beside the opened file was
    /// moved so that this session can write its own, or why it could not be.
    #[must_use]
    pub fn work_recovery_set_aside(
        &self,
    ) -> Option<Result<&Path, &persistence::FilePersistenceError>> {
        self.work_recovery_set_aside
            .as_ref()
            .map(|moved| moved.as_deref())
    }
    /// Review-only and invalid input never replaces a live session.
    pub fn open(path: impl AsRef<Path>, settings: SessionSettings) -> Result<Self, SessionError> {
        let requested_path = path.as_ref();
        let recovery_lock = persistence::WorkRecoveryLock::acquire(requested_path)
            .map_err(SessionError::Persistence)?;
        let loaded = persistence::load_file_with_source(requested_path)
            .map_err(SessionError::Persistence)?;
        let work_recovery_base = loaded.work_recovery_base();
        let (outcome, source_path, source_bytes, work_recovery_identity) = loaded.into_parts();
        let load_notices = outcome.audit().notices.clone();
        let (document, container_data) = outcome
            .into_editable_with_container()
            .map_err(|candidate| SessionError::ReviewOnly(Box::new(candidate.audit().clone())))?;
        let recovery = (source_path != requested_path).then(|| RecoveryState {
            requested_path: requested_path.to_owned(),
            source_path,
            work_recovery_base,
        });
        // A checkpoint this file cannot use would refuse every later one. One
        // that cannot be moved aside does not stop the file from opening, as in
        // the window: the edits are refused until it is gone, and it is named.
        let work_recovery_set_aside = load_notices
            .iter()
            .any(|notice| matches!(notice, persistence::LoadNotice::WorkRecoveryUnusable { .. }))
            .then(|| persistence::set_aside_work_recovery(requested_path, &recovery_lock));
        let saved_digest = Some(document.history_digest());
        Ok(Self {
            document,
            container_data,
            settings,
            path: recovery.is_none().then(|| requested_path.to_owned()),
            file_identity: recovery
                .is_none()
                .then(|| persistence::FileIdentity::from_bytes(&source_bytes)),
            work_recovery_identity,
            work_recovery_lock: work_recovery_identity.map(|_| recovery_lock),
            pending_work_recovery_cleanup: None,
            recovery,
            saved_digest,
            exact_results: ExactResultRegistry::default(),
            topology_results: ExactResultRegistry::default(),
            full_exact_baseline: None,
            incremental_exact_plan: None,
            load_notices,
            work_recovery_set_aside,
        })
    }
    /// No-clobber publication is atomic, including when another process creates the destination.
    /// Explicit overwrite uses the core's atomic save/recovery implementation.
    /// The file holds the current revision; the Undo history stays in the session.
    pub fn save(
        &mut self,
        path: impl AsRef<Path>,
        options: SaveOptions,
    ) -> Result<(), SessionError> {
        let path = path.as_ref();
        self.retry_pending_work_recovery_cleanup()?;
        let owns_target = self.work_recovery_lock.is_some()
            && (self.path.as_deref() == Some(path)
                || self
                    .recovery
                    .as_ref()
                    .is_some_and(|recovery| recovery.requested_path == path));
        let _target_lock = if owns_target {
            None
        } else {
            Some(persistence::WorkRecoveryLock::acquire(path).map_err(SessionError::Persistence)?)
        };
        let active_target = self.path.as_deref() == Some(path)
            || self
                .recovery
                .as_ref()
                .is_some_and(|recovery| recovery.requested_path == path);
        let expected_recovery = active_target
            .then_some(self.work_recovery_identity)
            .flatten();
        persistence::check_work_recovery_identity(path, expected_recovery)
            .map_err(SessionError::Persistence)?;
        let mut publication_error = None;
        let prepared = persistence::prepare_document(&self.document, &self.container_data)
            .map_err(|error| {
                SessionError::Persistence(persistence::FilePersistenceError::Format(error))
            })?;
        let saved_identity = prepared.identity();
        let expected_identity = (self.path.as_deref() == Some(path))
            .then_some(self.file_identity)
            .flatten();
        let mode = match (options.overwrite, expected_identity) {
            (true, Some(expected)) => persistence::Publish::IfUnchanged(expected),
            (true, None) => persistence::Publish::Replace,
            (false, _) => persistence::Publish::IfAbsent,
        };
        let result = persistence::publish_document(path, &prepared, mode);
        if let Err(error) = result {
            if error.published_identity(path).is_none() {
                return Err(SessionError::Persistence(error));
            }
            publication_error = Some(error);
        }
        let owned_recovery_path = self.path.clone().or_else(|| {
            self.recovery
                .as_ref()
                .map(|recovery| recovery.requested_path.clone())
        });
        if let (Some(recovery_path), Some(recovery_identity)) =
            (owned_recovery_path, self.work_recovery_identity)
            && persistence::clear_work_recovery(&recovery_path, Some(recovery_identity)).is_err()
        {
            self.pending_work_recovery_cleanup = Some((recovery_path, recovery_identity));
        }
        self.path = Some(path.to_owned());
        self.recovery = None;
        self.file_identity = Some(saved_identity);
        self.work_recovery_identity = None;
        self.work_recovery_lock = None;
        self.saved_digest = Some(self.document.history_digest());
        match publication_error {
            Some(error) => Err(SessionError::Persistence(error)),
            None => Ok(()),
        }
    }
    pub fn snapshot(&self) -> Snapshot {
        self.document.current()
    }
    pub fn rule_program(&self) -> Option<&ketchup_model::document::RuleProgramSource> {
        self.document.current_rule_program()
    }
    pub(crate) fn document_store(&self) -> &DocumentStore {
        &self.document
    }
    pub fn container_data(&self) -> &ContainerData {
        &self.container_data
    }
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }
    pub fn recovery_state(&self) -> Option<&RecoveryState> {
        self.recovery.as_ref()
    }
    fn retry_pending_work_recovery_cleanup(&mut self) -> Result<(), SessionError> {
        let Some((path, identity)) = self.pending_work_recovery_cleanup.clone() else {
            return Ok(());
        };
        persistence::clear_work_recovery(&path, Some(identity))
            .map_err(SessionError::Persistence)?;
        self.pending_work_recovery_cleanup = None;
        Ok(())
    }
    /// Where this session checkpoints its work and the file the checkpoints
    /// are made from: its own file, or the one a checkpoint was opened for.
    fn checkpoint_target(&self) -> Option<(&Path, persistence::FileIdentity)> {
        match (&self.path, self.file_identity, &self.recovery) {
            (Some(path), Some(identity), _) => Some((path, identity)),
            (
                _,
                _,
                Some(RecoveryState {
                    requested_path,
                    work_recovery_base: Some(base),
                    ..
                }),
            ) => Some((requested_path, *base)),
            _ => None,
        }
    }
    fn acquire_work_recovery_lock(&mut self) -> Result<(), SessionError> {
        if self.work_recovery_lock.is_none()
            && let Some((path, _)) = self.checkpoint_target()
        {
            self.work_recovery_lock = Some(
                persistence::WorkRecoveryLock::acquire(path).map_err(SessionError::Persistence)?,
            );
        }
        Ok(())
    }
    pub fn write_work_recovery_checkpoint(&mut self) -> Result<bool, SessionError> {
        // The cleanup stays pending and the next save reports it; the
        // checkpoint of the work in hand is written regardless.
        dropped(
            self.retry_pending_work_recovery_cleanup(),
            Reason::RetriedLater,
        );
        self.mutate_with_work_recovery(|_| Ok(()))?;
        Ok(self.work_recovery_identity.is_some())
    }
    fn write_work_recovery_checkpoint_for(
        document: &DocumentStore,
        container_data: &ContainerData,
        target: Option<(&Path, persistence::FileIdentity)>,
        saved_digest: Option<&str>,
        work_recovery_identity: Option<persistence::FileIdentity>,
    ) -> Result<Option<persistence::FileIdentity>, SessionError> {
        let Some((path, identity)) = target else {
            return Ok(work_recovery_identity);
        };
        let current_digest = document.history_digest();
        if saved_digest == Some(current_digest.as_str()) {
            persistence::clear_work_recovery(path, work_recovery_identity)
                .map_err(SessionError::Persistence)?;
            return Ok(None);
        }
        persistence::publish_work_recovery(
            path,
            document,
            container_data,
            identity,
            work_recovery_identity,
        )
        .map(Some)
        .map_err(SessionError::Persistence)
    }
    pub fn is_modified(&self) -> bool {
        self.recovery.is_some()
            || self.saved_digest.as_ref() != Some(&self.document.history_digest())
    }
    pub fn visible_undo_steps(&self) -> usize {
        self.document.visible_undo_steps()
    }
    pub fn visible_redo_steps(&self) -> usize {
        self.document.visible_redo_steps()
    }
    pub fn mutation_epoch(&self) -> u64 {
        self.document.mutation_epoch()
    }
    pub fn exact_results(&self) -> &ExactResultRegistry {
        &self.exact_results
    }
    pub fn topology_results(&self) -> &ExactResultRegistry {
        &self.topology_results
    }
    pub fn incremental_exact_plan(&self) -> Option<&IncrementalExactPlan> {
        self.incremental_exact_plan.as_ref()
    }
    /// Observational planning. The returned proposal retains the core's revision and policy checks.
    pub fn plan_cad_program(
        &self,
        program: &AssistantCadEditProgram,
        selection: &BTreeSet<OccurrenceId>,
    ) -> Result<Proposal, SessionError> {
        let batch = plan_assistant_cad_edit_program(
            &self.document,
            selection,
            &self.topology_results,
            program,
        )
        .map_err(SessionError::Planning)?;
        self.plan_commands(batch)
    }
    /// Generic canonical operations, including grounding, use the same proposal gate.
    /// No human confirmation or high-risk authorization is synthesized.
    pub fn plan_commands(&self, batch: CommandBatch) -> Result<Proposal, SessionError> {
        self.document
            .prepare_proposal_with_context(batch, ProposalContext::local_assistant_model())
            .map_err(SessionError::Prepare)
    }
    fn mutate_with_work_recovery<T>(
        &mut self,
        mutate: impl FnOnce(&mut DocumentStore) -> Result<T, SessionError>,
    ) -> Result<T, SessionError> {
        self.acquire_work_recovery_lock()?;
        let before = self.snapshot();
        let container_data = &self.container_data;
        let target = self
            .checkpoint_target()
            .map(|(path, identity)| (path.to_owned(), identity));
        let path = target.as_ref().map(|(path, _)| path.as_path());
        // Opened in place of its file, the work matches no saved state: the
        // file beside the checkpoint holds less, so the checkpoint is kept.
        let saved_digest = self
            .recovery
            .is_none()
            .then_some(self.saved_digest.as_deref())
            .flatten();
        let work_recovery_identity = self.work_recovery_identity;
        let mut next_work_recovery_identity = work_recovery_identity;
        let mut publication_error = None;
        let result = self.document.try_canonical_transaction(mutate, |document| {
            let checkpoint = Self::write_work_recovery_checkpoint_for(
                document,
                container_data,
                target
                    .as_ref()
                    .map(|(path, identity)| (path.as_path(), *identity)),
                saved_digest,
                work_recovery_identity,
            );
            match checkpoint {
                Ok(identity) => next_work_recovery_identity = identity,
                Err(SessionError::Persistence(error))
                    if path.is_some_and(|path| {
                        error
                            .published_identity(&persistence::work_recovery_path(path))
                            .is_some()
                    }) =>
                {
                    next_work_recovery_identity = path.and_then(|path| {
                        error.published_identity(&persistence::work_recovery_path(path))
                    });
                    publication_error = Some(SessionError::Persistence(error));
                }
                Err(error) => return Err(error),
            }
            Ok(())
        });
        if result.is_ok() {
            self.work_recovery_identity = next_work_recovery_identity;
        }
        if self.work_recovery_identity.is_none() {
            self.work_recovery_lock = None;
        }
        if let Some(error) = publication_error {
            self.update_incremental_exact_plan(&before);
            self.rebind();
            return Err(error);
        }
        result
    }
    pub fn apply_proposal(&mut self, proposal: &Proposal) -> Result<Snapshot, SessionError> {
        self.apply_proposal_verified(proposal)?;
        Ok(self.snapshot())
    }
    pub fn apply_proposal_verified(
        &mut self,
        proposal: &Proposal,
    ) -> Result<VerifiedProposalCommit, SessionError> {
        let before = self.snapshot();
        let committed = self.mutate_with_work_recovery(|document| {
            document
                .commit_verified_proposal(proposal)
                .map_err(SessionError::Commit)
        })?;
        self.update_incremental_exact_plan(&before);
        self.rebind();
        Ok(committed)
    }
    /// One bounded program is one Undo step. Created IDs can be obtained by snapshot diff.
    pub fn apply_cad_program(
        &mut self,
        program: &AssistantCadEditProgram,
        selection: &BTreeSet<OccurrenceId>,
    ) -> Result<Snapshot, SessionError> {
        let proposal = self.plan_cad_program(program, selection)?;
        self.apply_proposal(&proposal)
    }
    /// Replaces the document with the model of a program already evaluated,
    /// without evaluating it again, as the program's `source`. The session
    /// keeps its file, the file's other container entries and its recovery
    /// checkpoint, which now holds the replacement (review 2026-10-17 M-3).
    /// The replacement is one Undo step: Undo brings back the document as it
    /// was, not an empty one (review 2026-10-18 M-3). What is no part of the model, as
    /// underlays and guides, stays.
    ///
    /// # Errors
    /// The model cannot be published as a document.
    pub fn replace_with_rule_model(
        &mut self,
        model: &ketchup_program::ProgramModel,
        source: ketchup_model::document::RuleProgramSource,
    ) -> Result<Snapshot, crate::RuleProgramApplyError> {
        let mut replacement = Self::new(self.settings.clone());
        replacement.document =
            (self.document.new_replacement()).map_err(SessionError::Canonical)?;
        let batch =
            crate::rule_groups::plan_rule_model_batch(&replacement.document, model, &|| false)?;
        replacement.apply_rule_commands_with_source(batch, source)?;
        let before = self.snapshot();
        self.mutate_with_work_recovery(|document| {
            document
                .publish_replacement(&replacement.document)
                .map(drop)
                .map_err(SessionError::Canonical)
        })?;
        self.update_incremental_exact_plan(&before);
        self.rebind();
        Ok(self.snapshot())
    }

    /// Builds the model of a program already evaluated into this session's
    /// still empty document, bound to `source`, for a scratch document a
    /// program check measures and throws away. Unlike
    /// [`Self::replace_with_rule_model`] it builds the model once: no proposal
    /// trial builds, no second session to publish from, no Undo step and no
    /// recovery checkpoint. It keeps the gate's size limit
    /// ([`ProposalBudget::RULE_PROGRAM`]). `stop` is asked between the
    /// commands; once it answers yes the build ends with `Ok(None)`.
    ///
    /// # Errors
    /// The model is over the size limit or cannot be built as a document.
    pub fn build_rule_model_scratch(
        &mut self,
        model: &ketchup_program::ProgramModel,
        source: ketchup_model::document::RuleProgramSource,
        stop: &dyn Fn() -> bool,
    ) -> Result<Option<Snapshot>, crate::RuleProgramApplyError> {
        if stop() {
            return Ok(None);
        }
        let batch = crate::rule_groups::plan_rule_model_batch(&self.document, model, stop);
        // A plan stopped between its steps is a build stopped.
        if stop() {
            return Ok(None);
        }
        let batch = batch?;
        self.document
            .validate_batch_budget(&batch, ProposalBudget::RULE_PROGRAM)
            .map_err(SessionError::Prepare)?;
        if self
            .document
            .apply_batch_until(&batch, stop)
            .map_err(SessionError::Canonical)?
            .is_none()
        {
            return Ok(None);
        }
        self.document
            .bind_rule_program(source)
            .map_err(SessionError::Canonical)?;
        Ok(Some(self.snapshot()))
    }

    /// Publishes a canonical program edit and its source in one undoable transaction.
    pub fn apply_rule_commands_with_source(
        &mut self,
        batch: CommandBatch,
        source: ketchup_model::document::RuleProgramSource,
    ) -> Result<Snapshot, SessionError> {
        if batch.commands().is_empty() {
            return self.replace_rule_program_source(source);
        }
        let proposal = self
            .document
            .prepare_proposal_with_context(batch, ProposalContext::rule_program())
            .map_err(SessionError::Prepare)?;
        let before = self.snapshot();
        self.mutate_with_work_recovery(|document| {
            document
                .commit_verified_proposal(&proposal)
                .map_err(SessionError::Commit)?;
            document
                .bind_rule_program(source)
                .map_err(SessionError::Canonical)
        })?;
        self.update_incremental_exact_plan(&before);
        self.rebind();
        Ok(self.snapshot())
    }

    /// Publishes a source-only edit in the existing document's undo history.
    pub fn replace_rule_program_source(
        &mut self,
        source: ketchup_model::document::RuleProgramSource,
    ) -> Result<Snapshot, SessionError> {
        if self.rule_program() == Some(&source) {
            return Ok(self.snapshot());
        }
        self.mutate_with_work_recovery(|document| {
            document
                .replace_rule_program_source(source)
                .map_err(SessionError::Canonical)
        })?;
        Ok(self.snapshot())
    }

    pub fn set_grounded(
        &mut self,
        id: OccurrenceId,
        grounded: bool,
    ) -> Result<Snapshot, SessionError> {
        let proposal = self.plan_commands(CommandBatch::new(vec![
            CanonicalCommand::SetOccurrenceGrounded { id, grounded },
        ]))?;
        self.apply_proposal(&proposal)
    }
    fn update_incremental_exact_plan(&mut self, before: &Snapshot) {
        self.incremental_exact_plan = Some(plan_incremental_exact_evaluation(
            before,
            &self.snapshot(),
            self.full_exact_baseline.as_ref(),
        ));
        self.full_exact_baseline = None;
    }
    fn rebind(&mut self) {
        rebind_exact_results(
            &self.snapshot(),
            &mut self.exact_results,
            &mut self.topology_results,
        );
    }
    pub fn undo(&mut self) -> Result<Snapshot, SessionError> {
        let before = self.snapshot();
        let snapshot =
            self.mutate_with_work_recovery(|document| document.undo().ok_or(SessionError::NoUndo))?;
        self.update_incremental_exact_plan(&before);
        self.rebind();
        Ok(snapshot)
    }
    pub fn redo(&mut self) -> Result<Snapshot, SessionError> {
        let before = self.snapshot();
        let snapshot =
            self.mutate_with_work_recovery(|document| document.redo().ok_or(SessionError::NoRedo))?;
        self.update_incremental_exact_plan(&before);
        self.rebind();
        Ok(snapshot)
    }
    pub fn start_exact_evaluation_task(&mut self) -> ExactEvaluationTask {
        self.start_scoped_exact_evaluation_task(None)
    }
    pub fn start_incremental_exact_evaluation_task(&mut self) -> ExactEvaluationTask {
        let scope = self.incremental_exact_plan.as_ref().and_then(|plan| {
            if let ExactEvaluationSelection::Scoped(scope) = &plan.selection {
                Some(scope.clone())
            } else {
                None
            }
        });
        self.start_scoped_exact_evaluation_task(scope.as_ref())
    }
    pub fn start_scoped_exact_evaluation_task(
        &mut self,
        scope: Option<&BTreeSet<ProducerKey>>,
    ) -> ExactEvaluationTask {
        self.rebind();
        let path =
            crate::evaluation::exact_worker_or_installed(self.settings.exact_worker_path.clone());
        start_exact_evaluation_scoped(
            self.snapshot(),
            &self.container_data,
            &self.exact_results,
            &self.topology_results,
            path,
            scope,
            || {},
        )
    }
    pub fn publish_exact_evaluation(
        &mut self,
        task: &ExactEvaluationTask,
        products: ExactEvaluationProducts,
    ) -> Result<EvaluationReport, SessionError> {
        let mut exact_results = self.exact_results.clone();
        let mut topology_results = self.topology_results.clone();
        let report = self.mutate_with_work_recovery(|document| {
            publish_exact_products(
                document,
                &mut exact_results,
                &mut topology_results,
                task,
                products,
            )
            .map_err(SessionError::Evaluation)
        })?;
        self.exact_results = exact_results;
        self.topology_results = topology_results;
        self.full_exact_baseline = report
            .establishes_full_baseline()
            .then(|| report.source.clone());
        self.incremental_exact_plan = None;
        Ok(report)
    }
    pub fn evaluate(&mut self) -> Result<EvaluationReport, SessionError> {
        self.evaluate_with_timeout(self.settings.evaluation_timeout)
    }
    pub fn evaluate_incremental(&mut self) -> Result<EvaluationReport, SessionError> {
        self.evaluate_incremental_with_timeout(self.settings.evaluation_timeout)
    }
    /// Evaluates the current incremental plan under one preparation + worker deadline.
    pub fn evaluate_incremental_with_timeout(
        &mut self,
        timeout: Duration,
    ) -> Result<EvaluationReport, SessionError> {
        let started = Instant::now();
        if timeout.is_zero() {
            return Err(SessionError::Evaluation(ExactEvaluationError::TimedOut));
        }
        let task = self.start_incremental_exact_evaluation_task();
        let products = task
            .wait(timeout.saturating_sub(started.elapsed()))
            .map_err(SessionError::Evaluation)?;
        if started.elapsed() >= timeout {
            task.cancel();
            return Err(SessionError::Evaluation(ExactEvaluationError::TimedOut));
        }
        self.publish_exact_evaluation(&task, products)
    }
    /// Evaluates with a per-call budget including preparation and waiting, checked before publication.
    /// Zero refuses evaluation without changing state, even when results are already current.
    pub fn evaluate_with_timeout(
        &mut self,
        timeout: Duration,
    ) -> Result<EvaluationReport, SessionError> {
        let started = Instant::now();
        if timeout.is_zero() {
            return Err(SessionError::Evaluation(ExactEvaluationError::TimedOut));
        }
        let task = self.start_exact_evaluation_task();
        let products = task
            .wait(
                timeout
                    // Preparation consumes the same budget as worker execution.
                    .saturating_sub(started.elapsed()),
            )
            .map_err(SessionError::Evaluation)?;
        if started.elapsed() >= timeout {
            task.cancel();
            return Err(SessionError::Evaluation(ExactEvaluationError::TimedOut));
        }
        self.publish_exact_evaluation(&task, products)
    }
    pub fn validators(&self, selection: &AssistantValidationSelection) -> serde_json::Value {
        assistant_validation_context_with_worker(
            &self.snapshot(),
            &self.exact_results,
            selection,
            &self.container_data,
            self.settings.exact_worker_path.clone(),
            self.settings.evaluation_timeout,
        )
    }
}
