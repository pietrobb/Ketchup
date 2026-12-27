//! Program planning and exact checks run off the UI thread. Publication remains
//! one UI-thread transaction, guarded by the original document and request authority.
#[cfg(test)]
#[path = "program_check_failure_tests.rs"]
pub(super) mod failure_tests;
pub(super) mod step_files;
#[cfg(test)]
#[path = "program_plan_tests.rs"]
mod tests;
use super::program_changes::{self, BASELINE_WAIT, Baseline, beside_report};
use super::*;
use crate::delivery::Deliver;
use crate::program_edit::ProgramEdit;
use ketchup_application::program_imports::ImportFiles;
use ketchup_application::program_isolation::{CheckDeadline, complete_pending_checks};
use ketchup_application::{ExactBaseline, RuleProgramApplyError, RuleProgramPlan};
use ketchup_model::document::RuleProgramSource;
use ketchup_program::{ProgramModel, Report, needs_exact_check};
use step_files::StepFiles;

/// Plans the program and lists its report, both off the UI thread when queued.
/// `deadline` is the request's and bounds the report. An applied program's
/// exact check runs after the answer on its own time
/// ([`PROGRAM_BACKGROUND_CHECK_TIME`]); one only checked gets what the report
/// left of the request. When an exact
/// check follows (`exact_follows` and the model has candidates), it re-derives
/// the issues and relations, so the report lists only the collisions it
/// settles; [`complete_pending_checks`] lists the rest wherever the report is
/// published without that check. `cancel` is the request's: a request given up
/// ends the planner's worker instead of leaving it busy (review 2026-11-02 MCP-101).
/// `files` reads the STEP files of the program's bought parts.
fn plan_with_report(
    document: &DocumentStore,
    source: &RuleProgramSource,
    given: &[String],
    deadline: CheckDeadline,
    exact_follows: bool,
    cancel: &ketchup_program::CancelToken,
    files: &mut dyn ImportFiles,
) -> Result<(RuleProgramPlan, Report), RuleProgramApplyError> {
    let plan = ketchup_application::plan_rule_program_reading(
        document,
        source,
        files,
        CheckDeadline::start(),
        cancel,
    )?;
    refuse_given_overrides(&plan.evaluated.model, given)?;
    let report = if exact_follows && needs_exact_check(&plan.evaluated.model) {
        plan.report_before_exact(deadline, cancel)
    } else {
        plan.report(deadline, cancel)
    };
    Ok((plan, report))
}

/// The code of a request whose own parameter value the program refuses.
pub(super) const OVERRIDE_REFUSED: &str = "param_override_refused";

/// An apply request's program, whether it replaces the document, the
/// parameters it sets and the folder of its STEP files.
pub(super) type ProgramRequest = (RuleProgramSource, bool, Vec<String>, Option<PathBuf>);

/// What to do about a program refused with `code`.
pub(super) fn fix_hint(code: &str) -> &'static str {
    match code {
        OVERRIDE_REFUSED => {
            "Give the parameter a value it takes (inside its range, whole for a count), or leave it out of overrides to keep its default."
        }
        ketchup_application::program_imports::IMPORT_FAILED => {
            "Put a STEP file the exact kernel reads at the path purchased() names, relative to the program's file, and apply the program from its file again."
        }
        _ => {
            "Fix the line named in details.location (its excerpt is the evaluated text) and apply or patch again."
        }
    }
}

/// A value `given` by the request that the program refuses (outside the
/// parameter's range, or no whole number of a count) fails it, applied or only
/// checked, before anything stores it (review 2026-11-06 r23 P3: apply stored
/// it and the model was built with the default, as set_params refuses).
pub(super) fn refuse_given_overrides(
    model: &ProgramModel,
    given: &[String],
) -> Result<(), RuleProgramApplyError> {
    let Some((param, value)) = model.params.iter().find_map(|param| {
        let value = param.refused_override?;
        given.contains(&param.name).then_some((param, value))
    }) else {
        return Ok(());
    };
    let why = if ketchup_program::eval::is_whole_override(param, value) {
        format!(
            "is outside {}",
            ketchup_program::eval::range_text(param.min, param.max)
        )
    } else {
        ketchup_program::eval::WHOLE_ONLY.to_owned()
    };
    Err(RuleProgramApplyError::Program {
        code: OVERRIDE_REFUSED.to_owned(),
        message: format!(
            "param {} = {} {why}",
            param.name,
            ketchup_program::eval::number_text(value)
        ),
        location: None,
    })
}

pub(super) const PROGRAM_EXACT_TIMEOUT: Duration = Duration::from_secs(20);
/// How much longer than its deadline a program request's check is waited for.
pub(super) const PROGRAM_EXACT_GRACE: Duration = Duration::from_secs(5);
/// An apply answers once its model is published and its exact check ended, or
/// this long after the request started, whichever comes first: a check still
/// running then, and the report's own checks, finish in the background into
/// the report (`program action=report`), not into the answer.
pub(super) const PROGRAM_EXACT_RUNNING_AFTER: Duration = Duration::from_secs(2);
/// How long the checks of an apply may run in the background after it answered.
/// They no longer hold the request, so the connection's wait does not bound
/// them; the next request that edits ends them sooner.
pub(super) const PROGRAM_BACKGROUND_CHECK_TIME: Duration = Duration::from_secs(300);

/// The one deadline of a program request, taken when it starts: its report and
/// exact check share it, applied or only checked, and it ends early enough to
/// answer before the connection gives up on the request.
pub(super) fn program_request_deadline() -> CheckDeadline {
    CheckDeadline::after(ketchup_mcp::PROGRAM_RESPONSE_WAIT.saturating_sub(PROGRAM_EXACT_GRACE))
}

pub(super) struct AppliedProgram {
    edit: ProgramEdit,
    report: Report,
    model: ProgramModel,
    before: Snapshot,
    after: Snapshot,
    stamp: Stamp,
    undo_steps: usize,
    source_diff: Value,
    baseline: Option<Baseline>,
}

impl AppliedProgram {
    pub(super) fn result(&self, exact: Option<Value>) -> Value {
        let mut result = program_edit_result(
            self.edit,
            (&self.report, &self.model),
            &self.before,
            &self.after,
            &self.stamp,
            self.undo_steps,
            exact,
        );
        result["source_diff"] = self.source_diff.clone();
        program_changes::attach(&mut result, self.baseline.as_ref(), &self.report);
        result
    }

    fn needs_exact_check(&self) -> bool {
        needs_exact_check(&self.model)
    }
}

pub(super) enum ProgramCheckJob {
    Planning(ProgramPlanJob),
    Checking(Box<ExactCheckJob>),
    Validating(super::program_validate::ProgramValidationJob),
    Measuring(super::measurement::MeasurementJob),
    DryRun(super::program_dry_run::DryRunJob),
    PluginPreparing(super::plugin::PluginPrepareJob),
    Plugin(super::plugin::PluginJob),
    VariantExport(super::program_variant_export::VariantExportJob),
    DwgImport(super::dwg_import::DwgImportJob),
    ExchangeExport(super::exchange_export::ExchangeExportJob),
    CamExport(super::exchange_export::cam_nc_export::CamExportJob),
    Presentation(super::exchange_export::PresentationJob),
    DrawingExport(super::drawing_export::DrawingExportJob),
    ProjectDrawings(super::project_drawings_job::ProjectDrawingsExportJob),
    Reporting(super::program_access::ProgramReportJob),
}

impl ProgramCheckJob {
    /// The flag that ends the job as its client giving up the request does:
    /// each job's poll stops its worker and answers once it is set.
    pub(super) fn request_cancelled(&self) -> &AtomicBool {
        match self {
            Self::Planning(job) => &job.cancelled,
            Self::Checking(job) => &job.cancelled,
            Self::Validating(job) => &job.cancelled,
            Self::Measuring(job) => &job.cancelled,
            Self::DryRun(job) => &job.cancelled,
            Self::PluginPreparing(job) => &job.answer.cancelled,
            Self::Plugin(job) => &job.cancelled,
            Self::VariantExport(job) => &job.cancelled,
            Self::DwgImport(job) => &job.cancelled,
            Self::ExchangeExport(job) => &job.cancelled,
            Self::CamExport(job) => &job.cancelled,
            Self::Presentation(job) => &job.cancelled,
            Self::DrawingExport(job) => &job.cancelled,
            Self::ProjectDrawings(job) => &job.cancelled,
            Self::Reporting(job) => &job.answer.cancelled,
        }
    }

    /// Ends the job of a document that goes (closed, or another one opened):
    /// as its client giving up the request does, and a check its apply
    /// already answered stops its exact check and the report's own checks too,
    /// so the next poll frees the window instead of holding it for up to
    /// [`PROGRAM_BACKGROUND_CHECK_TIME`] (R1126ac P3). The report says why its
    /// checks did not finish.
    pub(super) fn end_with_document(&mut self) {
        self.request_cancelled().store(true, Ordering::Release);
        if let Self::Checking(job) = self {
            job.worker_cancelled.store(true, Ordering::Release);
            job.stop_completion();
            if job.applied.report.checks_pending() {
                job.applied.report.stop_pending_checks(&checks_stopped(
                    "document_closed",
                    "the document was closed before them".to_owned(),
                ));
            }
        }
    }

    /// Ends the job of a bridge being dropped (another client takes the
    /// window over, or the user disconnects) as its client cancelling it
    /// would: its worker stops and what it kept in the window is put back.
    /// It sends no answer, so the connection says why it ended (review
    /// 2026-11-04 MCP-141).
    pub(super) fn abandon(&mut self, app: &mut KetchupApp, document_epoch: u64) {
        self.request_cancelled().store(true, Ordering::Release);
        match self {
            Self::Checking(job) => {
                job.worker_cancelled.store(true, Ordering::Release);
                job.stop_completion();
            }
            Self::Plugin(job) => job.stop_worker(),
            Self::ProjectDrawings(job) => job.abandon(app, document_epoch),
            _ => {}
        }
    }
}

pub(super) struct ProgramPlanJob {
    id: u64,
    reply: mpsc::SyncSender<Response>,
    cancelled: Arc<AtomicBool>,
    source: RuleProgramSource,
    replace: bool,
    before: Stamp,
    /// When the request started: its answer waits for the exact check only
    /// until [`PROGRAM_EXACT_RUNNING_AFTER`] after it.
    started: Instant,
    receiver: mpsc::Receiver<Result<PlannedProgram, RuleProgramApplyError>>,
}

/// A program's plan, its report, the bytes of the STEP files it read, and the
/// report of the state before it when none was at hand.
type PlannedProgram = (RuleProgramPlan, Report, Vec<Vec<u8>>, Option<Report>);

pub(super) struct ExactCheckJob {
    id: u64,
    reply: Option<mpsc::SyncSender<Response>>,
    cancelled: Arc<AtomicBool>,
    worker_cancelled: Arc<AtomicBool>,
    started: Instant,
    /// How long the check may run ([`PROGRAM_BACKGROUND_CHECK_TIME`] for an apply).
    time: Duration,
    /// How long after the check started the apply answers without its verdict.
    answer_after: Duration,
    applied: AppliedProgram,
    receiver: mpsc::Receiver<(Report, Option<Value>, Option<ExactBaseline>)>,
    /// The verdict reached without the check's issues, published once the
    /// report's own checks have run.
    verdict: Option<Value>,
    /// Those checks, run when the report is published without the exact
    /// check's issues ([`complete_pending_checks`]).
    completion: Option<PendingChecks>,
}

/// The checks a report left for its exact check, running off the UI thread.
pub(super) struct PendingChecks {
    cancelled: Arc<AtomicBool>,
    receiver: mpsc::Receiver<Report>,
}

impl ExactCheckJob {
    /// Starts the checks the report left for the exact check; what is left of
    /// the check's time bounds them, or [`PENDING_CHECKS_TIME`] when less is
    /// left.
    ///
    /// [`PENDING_CHECKS_TIME`]: ketchup_application::program_isolation::PENDING_CHECKS_TIME
    fn complete_report(&mut self, context: &egui::Context) {
        let mut report = self.applied.report.clone();
        let model = self.applied.model.clone();
        let deadline = CheckDeadline::after(self.time.saturating_sub(self.started.elapsed()));
        let cancelled = Arc::new(AtomicBool::new(false));
        let cancel = ketchup_program::CancelToken::from(Arc::clone(&cancelled));
        let (sender, receiver) = mpsc::sync_channel(1);
        let repaint = context.clone();
        let spawn = std::thread::Builder::new()
            .name("ketchup-live-program-report".into())
            .spawn(move || {
                complete_pending_checks(&mut report, &model, deadline, &cancel);
                sender.deliver(report);
                repaint.request_repaint();
            });
        match spawn {
            Ok(_) => {
                self.completion = Some(PendingChecks {
                    cancelled,
                    receiver,
                })
            }
            Err(error) => self.applied.report.stop_pending_checks(&checks_stopped(
                "job_worker_unavailable",
                format!("could not start the program checks: {error}"),
            )),
        }
    }

    /// Takes the report of [`Self::complete_report`] when it is there.
    fn poll_completion(&mut self) {
        let Some(completion) = &self.completion else {
            return;
        };
        let report = match completion.receiver.try_recv() {
            Ok(report) => report,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                let mut report = self.applied.report.clone();
                report.stop_pending_checks(&checks_stopped(
                    "program_worker_disconnected",
                    "the program checks stopped before returning a result".to_owned(),
                ));
                report
            }
        };
        self.completion = None;
        // The exact check may have re-derived the issues meanwhile.
        if self.applied.report.checks_pending() {
            self.applied.report = report;
        }
    }

    fn stop_completion(&mut self) {
        if let Some(completion) = self.completion.take() {
            completion.cancelled.store(true, Ordering::Release);
        }
    }
}

fn checks_stopped(code: &'static str, message: String) -> ketchup_program::ProgramError {
    ketchup_program::ProgramError {
        code,
        message,
        location: None,
    }
}

fn unfinished(reason: &str) -> Value {
    json!({"state": "incomplete", "not_evaluated": [{"reason": reason}]})
}

/// How a client gets the verdict of a check its apply answered before.
const EXACT_CHECK_RUNNING_NEXT: &str = "program action=report with this stamp answers busy \
    while the check runs, then pages its exact_collisions; the next request that edits the \
    model or starts a job ends the check, and the report then names exact_check_superseded. \
    Showing or hiding a tag and saving or showing a view leave it running: use the stamp \
    they answer with.";

/// Whether `request` leaves the document as it is, so a check an apply answered before
/// runs on: reads, and a picture, view, selection, section or save, which an AI commonly
/// asks for right after an apply (review R1126ac §4 P3).
pub(super) const fn edits_nothing(request: &Request) -> bool {
    matches!(
        request,
        Request::Status {}
            | Request::Summary {}
            | Request::ListValidators {}
            | Request::Operations { .. }
            | Request::EditContext { .. }
            | Request::Query { .. }
            | Request::Detail { .. }
            | Request::Mass { .. }
            | Request::SurfaceControlNet(_)
            | Request::WorksetStatus { .. }
            | Request::BatchJobStatus { .. }
            | Request::Program { .. }
            | Request::ProgramContext { .. }
            | Request::ProgramPiece { .. }
            | Request::ProgramReport { .. }
            | Request::Hello { .. }
            | Request::Image(_)
            | Request::Selection { .. }
            | Request::View { .. }
            | Request::SavedViews { .. }
            | Request::Section { .. }
            | Request::Save { .. }
    )
}

/// Whether `request` changes the document but not its model: what is shown of it and its
/// saved views. The check of the model runs on, and [`LiveBridge::follow_view_changes`]
/// takes its answer to the revision the request makes.
pub(super) const fn changes_only_the_view(request: &Request) -> bool {
    matches!(
        request,
        Request::SaveView { .. } | Request::ShowView { .. } | Request::TagVisibility { .. }
    )
}

impl LiveBridge {
    /// Takes the last report of the program, with the verdict of its exact check, to the
    /// current revision when only the view changed since, whoever changed it: a layer
    /// switched through MCP or in the window, a view shown, or an Undo of either.
    pub(super) fn follow_view_changes(&mut self, app: &KetchupApp) {
        let follows = |stamp: &Stamp| {
            stamp.mutation_epoch != app.document.mutation_epoch()
                && stamp.document_id == app.document.current().document_id().0
                && app.document.shows_model_of(stamp.revision)
        };
        if let Some((stamp, report, _, exact)) = &mut self.program_report
            && follows(stamp)
        {
            *stamp = app.live_bridge_stamp();
            if let Some(exact) = exact {
                let shown = app.document.current();
                ketchup_application::refresh_hidden_parts(exact, &shown, report);
            }
        }
        if let Some((stamp, _)) = &mut self.program_baseline
            && follows(stamp)
        {
            *stamp = app.live_bridge_stamp();
        }
    }

    /// Ends a check whose apply already answered when `queued` needs the window or changes
    /// the model.
    pub(super) fn supersede_check_for(&mut self, queued: &Queued) {
        // Another client's request would find the window busy with the check.
        let same_client = self.session == queued.session;
        if !(edits_nothing(&queued.request)
            || same_client && changes_only_the_view(&queued.request))
        {
            self.supersede_answered_check();
        }
    }

    /// Ends a check whose apply already answered, so the request that needs the
    /// window gets it instead of busy. The report's own checks stop with it,
    /// and a report still waiting for them says they did not finish.
    pub(super) fn supersede_answered_check(&mut self) {
        match self.program_check_job.take() {
            Some(ProgramCheckJob::Checking(mut job)) if job.reply.is_none() => {
                job.worker_cancelled.store(true, Ordering::Release);
                job.stop_completion();
                if job.applied.report.checks_pending() {
                    job.applied.report.stop_pending_checks(&checks_stopped(
                        "superseded",
                        "the next request that edits ended the check before them".to_owned(),
                    ));
                }
                self.program_report = Some((
                    job.applied.stamp,
                    job.applied.report,
                    "apply_report",
                    Some(unfinished("exact_check_superseded")),
                ));
            }
            job => self.program_check_job = job,
        }
    }

    pub(super) fn program_source(
        app: &KetchupApp,
        request: Request,
        ui_busy: bool,
        cancelled: &AtomicBool,
    ) -> Result<ProgramRequest, &'static str> {
        let request = Self::expand_program_patch(app, request)?;
        let Request::ApplyProgram {
            expected,
            source,
            overrides,
            file_name,
            replace_document,
            source_folder,
        } = request
        else {
            return Err("invalid_params");
        };
        // The folder of the program's STEP files: a folder on a local drive,
        // judged by its text before anything touches it, since looking at a
        // share sends it the user's NTLM hash (review 2026-11-26 R1126ac-SEC-1200).
        if source_folder
            .as_deref()
            .is_some_and(|folder| !drawings::local_absolute_path(folder))
        {
            return Err(program_access::invalid(
                "source_folder",
                "The program's folder must be an absolute folder on a local drive, not a network share or device.",
                "Apply the program from its file (source_path) on a local drive.",
            ));
        }
        let folder = source_folder.map(PathBuf::from);
        if folder.as_ref().is_some_and(|folder| !folder.is_dir()) {
            return Err("invalid_params");
        }
        Self::guard(app, &expected)?;
        Self::available(app, ui_busy)?;
        Self::require_request_authority(cancelled)?;
        let current = app.document.current_rule_program();
        let stored = current
            .filter(|program| {
                file_name
                    .as_ref()
                    .is_none_or(|name| *name == program.file_name)
            })
            .map(|program| &program.overrides);
        // The values this request sets, not those it keeps: one stored before
        // the program narrowed its range still opens (review 2026-11-06 P3).
        let given = overrides
            .iter()
            .flatten()
            .filter(|(name, value)| stored.and_then(|stored| stored.get(*name)) != Some(*value))
            .map(|(name, _)| name.clone())
            .collect();
        // A whole program sent again for the same file keeps what the window
        // stored for it; dropping that silently undid a Push/Pull.
        let overrides = overrides.unwrap_or_else(|| stored.cloned().unwrap_or_default());
        let file_name = file_name
            .or_else(|| current.map(|program| program.file_name.clone()))
            .unwrap_or_else(|| "model.star".to_owned());
        // Saved variants belong to the program of this file, not to one source text.
        let variants = current
            .filter(|program| program.file_name == file_name)
            .map(|program| program.variants.clone())
            .unwrap_or_default();
        Ok((
            RuleProgramSource {
                variants,
                file_name,
                source,
                overrides,
            },
            replace_document,
            given,
            folder,
        ))
    }

    // The synchronous executor is used by the in-process harness. The live queue
    // uses start_queued_apply_program, but both publish through this same path.
    pub(super) fn apply_program(
        &mut self,
        app: &mut KetchupApp,
        request: Request,
        ui_busy: bool,
        cancelled: &AtomicBool,
    ) -> Result<AppliedProgram, &'static str> {
        let (source, replace, given, folder) =
            Self::program_source(app, request, ui_busy, cancelled)?;
        let before = app.live_bridge_stamp();
        let mut files = self.step_files(app, folder, &source, Arc::new(AtomicBool::new(false)));
        // This path answers without an exact check.
        let unreported = self.unreported(app, &before);
        let ((plan, report), earlier) =
            beside_report(unreported, program_request_deadline().remaining(), || {
                plan_with_report(
                    &app.document,
                    &source,
                    &given,
                    program_request_deadline(),
                    false,
                    &ketchup_program::CancelToken::default(),
                    &mut files,
                )
            })
            .map_err(program_failure)?;
        let planned = (plan, report, files.into_sources(), earlier);
        self.publish_program(app, source, replace, planned, &before, cancelled)
    }

    /// The reader of `source`'s STEP files: from the folder the request gave,
    /// kept for later applies of the same file (a Push/Pull, set_params), or
    /// the one an earlier apply gave for it.
    fn step_files(
        &mut self,
        app: &KetchupApp,
        given: Option<PathBuf>,
        source: &RuleProgramSource,
        cancelled: Arc<AtomicBool>,
    ) -> StepFiles {
        self.program_folder.files(
            given,
            &source.file_name,
            Self::worker_path(app),
            cancelled,
            &app.document.current(),
        )
    }

    fn publish_program(
        &mut self,
        app: &mut KetchupApp,
        source: RuleProgramSource,
        replace: bool,
        (plan, report, step_sources, earlier): PlannedProgram,
        before_stamp: &Stamp,
        cancelled: &AtomicBool,
    ) -> Result<AppliedProgram, &'static str> {
        Self::guard(app, &Some(before_stamp.clone()))?;
        Self::require_request_authority(cancelled)?;
        // The document keeps the bytes of the STEP files its bought parts
        // were read from; the exact evaluation reads them there.
        for bytes in step_sources {
            app.file
                .container_data
                .insert_import_blob(bytes)
                .map_err(|error| {
                    super::rejection_records::failed_because("commit_rejected", error)
                })?;
        }
        let before = app.document.current();
        let source_diff = super::program_access::source_diff(
            app.document
                .current_rule_program()
                .map_or("", |program| program.source.as_str()),
            &source.source,
        );
        let (edit, evaluated) = app
            .publish_program_plan(source, replace, Vec::new(), plan)
            .map_err(program_failure)?;
        let model = evaluated.model;
        self.pending = None;
        let stamp = app.live_bridge_stamp();
        if stamp.document_id != before_stamp.document_id {
            // The program's folder goes with the document this apply made.
            let given = self.program_folder.given_by_request();
            self.invalidate_document_context();
            self.program_folder.restore_given(given);
        } else {
            self.query.invalidate();
        }
        self.observed = Some(stamp.clone());
        // A program that made a new document changed nothing of the old one's.
        let baseline = (stamp.document_id == before_stamp.document_id)
            .then(|| {
                self.baseline(before_stamp)
                    .or_else(|| Baseline::of(before_stamp, earlier.as_ref()?))
            })
            .flatten()
            .map(|baseline| baseline.followed_by(&model));
        self.program_baseline = baseline.clone().map(|baseline| (stamp.clone(), baseline));
        self.program_report = Some((stamp.clone(), report.clone(), "apply_report", None));
        Ok(AppliedProgram {
            edit,
            report,
            model,
            before,
            after: app.document.current(),
            stamp,
            undo_steps: app.undo_step_count(),
            source_diff,
            baseline,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn start_queued_apply_program(
        &mut self,
        app: &mut KetchupApp,
        context: &egui::Context,
        id: u64,
        reply: mpsc::SyncSender<Response>,
        cancelled: Arc<AtomicBool>,
        request: Request,
        ui_busy: bool,
        deadline: CheckDeadline,
    ) {
        take_error_details();
        if self.program_check_job.is_some() {
            Self::reply(
                app,
                id,
                &reply,
                Err(failure(
                    "busy",
                    "An earlier program apply is still planning or checking its geometry.",
                    json!({}),
                )),
            );
            return;
        }
        let (source, replace, given, folder) =
            match Self::program_source(app, request, ui_busy, &cancelled) {
                Ok(sourced) => sourced,
                Err(code) => {
                    Self::reply(app, id, &reply, Err(code));
                    return;
                }
            };
        let mut files = self.step_files(app, folder, &source, Arc::clone(&cancelled));
        let document = app.document.fork_for_planning();
        let before = app.live_bridge_stamp();
        let unreported = self.unreported(app, &before);
        let worker_source = source.clone();
        let cancel = ketchup_program::CancelToken::from(Arc::clone(&cancelled));
        let (sender, receiver) = mpsc::sync_channel(1);
        let repaint = context.clone();
        let spawn = std::thread::Builder::new()
            .name("ketchup-live-program-plan".into())
            .spawn(move || {
                let result = beside_report(unreported, BASELINE_WAIT, || {
                    plan_with_report(
                        &document,
                        &worker_source,
                        &given,
                        deadline,
                        true,
                        &cancel,
                        &mut files,
                    )
                })
                .map(|((plan, report), earlier)| (plan, report, files.into_sources(), earlier));
                sender.deliver(result);
                repaint.request_repaint();
            });
        if let Err(error) = spawn {
            Self::reply(
                app,
                id,
                &reply,
                Err(failure(
                    "job_worker_unavailable",
                    "Could not start the program planner.",
                    json!({"cause": error.to_string()}),
                )),
            );
            return;
        }
        self.program_check_job = Some(ProgramCheckJob::Planning(ProgramPlanJob {
            id,
            reply,
            cancelled,
            source,
            replace,
            before,
            started: Instant::now(),
            receiver,
        }));
        context.request_repaint_after(Duration::from_millis(10));
    }

    fn poll_program_plan(
        &mut self,
        app: &mut KetchupApp,
        context: &egui::Context,
        job: ProgramPlanJob,
    ) {
        let result = match job.receiver.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => {
                self.program_check_job = Some(ProgramCheckJob::Planning(job));
                context.request_repaint_after(Duration::from_millis(10));
                return;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                Self::reply(
                    app,
                    job.id,
                    &job.reply,
                    Err(failure(
                        "program_worker_disconnected",
                        "The program planner stopped before returning a result.",
                        json!({}),
                    )),
                );
                return;
            }
        };
        take_error_details();
        let result = Self::available(app, ui_busy(context)).and_then(|()| {
            let plan = result.map_err(program_failure)?;
            self.publish_program(
                app,
                job.source,
                job.replace,
                plan,
                &job.before,
                &job.cancelled,
            )
        });
        match result {
            Ok(applied) => self.start_program_exact(
                app,
                context,
                (job.id, job.reply, job.cancelled),
                applied,
                job.started,
            ),
            Err(code) => Self::reply(app, job.id, &job.reply, Err(code)),
        }
    }

    fn start_program_exact(
        &mut self,
        app: &KetchupApp,
        context: &egui::Context,
        (id, reply, cancelled): (u64, mpsc::SyncSender<Response>, Arc<AtomicBool>),
        applied: AppliedProgram,
        requested: Instant,
    ) {
        if !applied.needs_exact_check() {
            Self::reply(app, id, &reply, Ok(applied.result(None)));
            return;
        }
        // The answer does not wait for the check, so the request's deadline
        // does not bound it either.
        let deadline = CheckDeadline::after(PROGRAM_BACKGROUND_CHECK_TIME);
        let mut report = applied.report.clone();
        let model = applied.model.clone();
        let base = applied.before.clone();
        let snapshot = applied.after.clone();
        let container = app.file.container_data.clone();
        let worker_path = Self::worker_path(app);
        let worker_cancelled = Arc::new(AtomicBool::new(false));
        let thread_cancelled = Arc::clone(&worker_cancelled);
        let baseline = self.exact_baseline.clone();
        let (sender, receiver) = mpsc::sync_channel(1);
        let repaint = context.clone();
        let spawn = std::thread::Builder::new()
            .name("ketchup-live-program-check".into())
            .spawn(move || {
                let edit = ketchup_application::ProgramEdit {
                    baseline: baseline.as_deref(),
                    before: &base,
                    after: &snapshot,
                };
                let (exact, next) = ketchup_application::verify_rule_program_exact_since(
                    edit,
                    &model,
                    &mut report,
                    &container,
                    worker_path,
                    deadline,
                    thread_cancelled,
                );
                sender.deliver((report, exact, next));
                repaint.request_repaint();
            });
        if let Err(error) = spawn {
            let mut applied = applied;
            if applied.report.checks_pending() {
                // No thread for the report's own checks either.
                applied.report.stop_pending_checks(&checks_stopped(
                    "job_worker_unavailable",
                    format!("could not start the program checks: {error}"),
                ));
                self.program_report = Some((
                    applied.stamp.clone(),
                    applied.report.clone(),
                    "apply_report",
                    None,
                ));
            }
            let exact = unfinished("job_worker_unavailable");
            Self::reply(app, id, &reply, Ok(applied.result(Some(exact))));
            return;
        }
        self.program_check_job = Some(ProgramCheckJob::Checking(Box::new(ExactCheckJob {
            id,
            reply: Some(reply),
            cancelled,
            worker_cancelled,
            started: Instant::now(),
            time: deadline.remaining(),
            answer_after: PROGRAM_EXACT_RUNNING_AFTER.saturating_sub(requested.elapsed()),
            applied,
            receiver,
            verdict: None,
            completion: None,
        })));
        context.request_repaint_after(Duration::from_millis(10));
    }

    pub(super) fn poll_program_check_job(&mut self, app: &mut KetchupApp, context: &egui::Context) {
        let Some(job) = self.program_check_job.take() else {
            return;
        };
        let mut job = match job {
            ProgramCheckJob::Planning(job) => {
                self.poll_program_plan(app, context, job);
                return;
            }
            ProgramCheckJob::Checking(job) => job,
            ProgramCheckJob::Measuring(job) => {
                self.poll_measurement(app, context, job);
                return;
            }
            ProgramCheckJob::Validating(job) => {
                self.poll_program_validation(app, context, job);
                return;
            }
            ProgramCheckJob::DryRun(job) => {
                self.poll_program_dry_run(app, context, job);
                return;
            }
            ProgramCheckJob::PluginPreparing(job) => {
                self.poll_plugin_preparing(app, context, job);
                return;
            }
            ProgramCheckJob::Plugin(job) => {
                self.poll_plugin(app, context, job);
                return;
            }
            ProgramCheckJob::VariantExport(job) => {
                self.poll_variant_export(app, context, job);
                return;
            }
            ProgramCheckJob::DwgImport(job) => {
                self.poll_dwg_import(app, context, job);
                return;
            }
            ProgramCheckJob::ExchangeExport(job) => {
                self.poll_exchange_export(app, context, job);
                return;
            }
            ProgramCheckJob::CamExport(job) => {
                self.poll_cam_export(app, context, job);
                return;
            }
            ProgramCheckJob::Presentation(job) => {
                self.poll_presentation(app, context, job);
                return;
            }
            ProgramCheckJob::DrawingExport(job) => {
                self.poll_drawing_export(app, context, job);
                return;
            }
            ProgramCheckJob::ProjectDrawings(job) => {
                self.poll_project_drawings_export(app, context, job);
                return;
            }
            ProgramCheckJob::Reporting(job) => {
                self.poll_program_report(app, context, job);
                return;
            }
        };
        job.poll_completion();
        if job.verdict.is_none() {
            job.verdict = if job.cancelled.load(Ordering::Acquire) {
                job.worker_cancelled.store(true, Ordering::Release);
                Some(unfinished("request_cancelled"))
            } else if job.started.elapsed() > job.time + PROGRAM_EXACT_GRACE {
                job.worker_cancelled.store(true, Ordering::Release);
                Some(unfinished("exact_collision_timeout"))
            } else {
                match job.receiver.try_recv() {
                    Ok((report, exact, next)) => {
                        job.applied.report = report;
                        self.exact_baseline = next.map(Arc::new);
                        Some(exact.unwrap_or_else(|| unfinished("exact_result_missing")))
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        Some(unfinished("exact_collision_worker_disconnected"))
                    }
                    Err(mpsc::TryRecvError::Empty) => None,
                }
            };
        }
        let running = job.reply.is_some() && job.started.elapsed() >= job.answer_after;
        // Published without the exact check's issues, the report needs its own.
        if job.applied.report.checks_pending()
            && (job.verdict.is_some() || running)
            && job.completion.is_none()
        {
            job.complete_report(context);
        }
        let exact = if job.applied.report.checks_pending() {
            None
        } else {
            job.verdict.take()
        };
        if let Some(exact) = exact {
            job.stop_completion();
            self.program_report = Some((
                job.applied.stamp.clone(),
                job.applied.report.clone(),
                "apply_report",
                Some(exact.clone()),
            ));
            if let Some(reply) = &job.reply {
                Self::reply(app, job.id, reply, Ok(job.applied.result(Some(exact))));
            }
            context.request_repaint();
        } else {
            // The answer waits neither for the report's own checks nor for a
            // check still running: both finish into the report.
            if (running || job.verdict.is_some())
                && let Some(reply) = job.reply.take()
            {
                let exact = job.verdict.clone().unwrap_or_else(|| {
                    let mut running = unfinished("exact_check_running");
                    running["not_evaluated"][0]["next"] = json!(EXACT_CHECK_RUNNING_NEXT);
                    running
                });
                let result = job.applied.result(Some(exact));
                Self::reply(app, job.id, &reply, Ok(result));
            }
            self.program_check_job = Some(ProgramCheckJob::Checking(job));
            context.request_repaint_after(Duration::from_millis(10));
        }
    }
}
