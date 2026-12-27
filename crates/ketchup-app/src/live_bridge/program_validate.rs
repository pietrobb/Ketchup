//! Explicit program validation reads an immutable snapshot without publishing an edit.
use super::program_check::{ProgramCheckJob, program_request_deadline};
use super::*;
use crate::delivery::Deliver;
#[cfg(test)]
#[path = "program_validation_job_tests.rs"]
mod job_tests;
#[cfg(test)]
#[path = "program_validation_tests.rs"]
mod tests;
use ketchup_application::verify_rule_program_all;
use ketchup_model::document::RuleProgramSource;
use ketchup_model::persistence::ContainerData;

pub(super) struct ProgramValidationJob {
    id: u64,
    reply: mpsc::SyncSender<Response>,
    pub(super) cancelled: Arc<AtomicBool>,
    before: Stamp,
    started: Instant,
    receiver:
        mpsc::Receiver<Result<(Value, ketchup_program::Report), ketchup_program::ProgramError>>,
}

struct ValidationOptions {
    undo_steps: usize,
    assembly: bool,
    tool_access: bool,
    motion: Option<ketchup_application::ProgramMotionCheck>,
    checks: Option<(
        ketchup_application::AssistantValidationSelection,
        ketchup_model::exact_product::ExactResultRegistry,
    )>,
}

impl ValidationOptions {
    fn new(
        app: &KetchupApp,
        validators: Option<Vec<String>>,
        motion: Option<ketchup_application::ProgramMotionCheck>,
    ) -> Self {
        let assembly = validators
            .as_ref()
            .is_some_and(|names| names.iter().any(|n| n == "assembly_path"));
        let tool_access = validators
            .as_ref()
            .is_some_and(|names| names.iter().any(|n| n == "tool_access"));
        let validators = validators
            .map(|mut names| {
                names.retain(|name| name != "assembly_path" && name != "tool_access");
                names
            })
            .filter(|names| !(assembly || tool_access) || !names.is_empty());
        Self {
            undo_steps: app.undo_step_count(),
            assembly,
            tool_access,
            motion,
            checks: validators.map(|names| {
                let names = names.iter().map(String::as_str).collect::<Vec<_>>();
                (
                    ketchup_application::AssistantValidationSelection::only(&names),
                    app.exact.results.clone(),
                )
            }),
        }
    }
}

fn merge_check(result: &mut Value, name: &str, check: Value) {
    result["validation"]["state"] = json!(if result["validation"]["state"] == "failed"
        || check["state"] == "failed"
    {
        "failed"
    } else if result["validation"]["state"] == "passed"
        && check["state"] == "passed"
        && check["complete"] == true
    {
        "passed"
    } else {
        "incomplete"
    });
    result["validation"][name] = check;
}

fn validate(
    source: RuleProgramSource,
    snapshot: Snapshot,
    container: ContainerData,
    worker_path: Option<PathBuf>,
    cancelled: Arc<AtomicBool>,
    stamp: Stamp,
    options: ValidationOptions,
) -> Result<(Value, ketchup_program::Report), ketchup_program::ProgramError> {
    // The deadline of an apply: validating what an apply checked reaches its verdict.
    let deadline = program_request_deadline();
    let (evaluated, mut report) = ketchup_application::program_isolation::run_program(
        &source.file_name,
        &source.source,
        &source.overrides,
        deadline,
        &ketchup_program::CancelToken::from(Arc::clone(&cancelled)),
    )?;
    let exact = verify_rule_program_all(
        &snapshot,
        &evaluated.model,
        &mut report,
        &container,
        worker_path.clone(),
        deadline,
        cancelled.clone(),
    );
    let mut result = program_edit_result(
        crate::program_edit::ProgramEdit::Unchanged,
        (&report, &evaluated.model),
        &snapshot,
        &snapshot,
        &stamp,
        options.undo_steps,
        exact,
    );
    program_changes::preview_relations(&mut result, &report);
    if options.assembly {
        let check = ketchup_application::verify_rule_program_assembly(
            &snapshot,
            &evaluated.model,
            worker_path.clone(),
            deadline.remaining(),
            cancelled.clone(),
        );
        merge_check(&mut result, "assembly_path", check);
    }
    if options.tool_access {
        let check = ketchup_application::verify_rule_program_tool_access(
            &snapshot,
            &evaluated.model,
            worker_path.clone(),
            deadline.remaining(),
            cancelled.clone(),
        );
        merge_check(&mut result, "tool_access", check);
    }
    if let Some(motion) = options.motion {
        let check = ketchup_application::verify_rule_program_motion(
            &snapshot,
            &evaluated.model,
            &motion,
            worker_path.clone(),
            deadline.remaining(),
            cancelled.clone(),
        );
        merge_check(&mut result, "motion", check);
        program_validation_summary::name_unchecked_travel(
            &mut result["validation"],
            &evaluated.model,
            Some(&motion),
        );
    }
    if let Some((selection, exact_results)) = options.checks {
        let checks =
            ketchup_application::validation::assistant_validation_context_with_worker_cancellation(
                &snapshot,
                &exact_results,
                &selection,
                &container,
                worker_path,
                deadline.remaining(),
                cancelled,
            );
        let state = if result["validation"]["state"] == "failed" || checks["state"] == "failed" {
            "failed"
        } else if result["validation"]["state"] == "passed"
            && checks["state"] == "passed"
            && checks["complete"] == true
        {
            "passed"
        } else {
            "incomplete"
        };
        result["validation"]["state"] = json!(state);
        result["validation"]["document_checks"] = checks;
    }
    result["validation_only"] = json!(true);
    result["canonical_mutation"] = json!(false);
    result["validation_scope"] = json!("all_program_parts");
    Ok((result, report))
}

impl LiveBridge {
    pub(super) fn validate_program(
        &mut self,
        app: &KetchupApp,
        expected: Option<Stamp>,
        cancelled: Arc<AtomicBool>,
        validators: Option<Vec<String>>,
        motion: Option<ketchup_application::ProgramMotionCheck>,
    ) -> Result<Value, &'static str> {
        Self::guard(app, &expected)?;
        Self::require_request_authority(&cancelled)?;
        let source = app
            .document
            .current_rule_program()
            .cloned()
            .ok_or_else(|| {
                failure(
                    "program_rejected",
                    "No Starlark program owns this document to validate.",
                    json!({}),
                )
            })?;
        validate(
            source,
            app.document.current(),
            app.file.container_data.clone(),
            Self::worker_path(app),
            cancelled,
            app.live_bridge_stamp(),
            ValidationOptions::new(app, validators, motion),
        )
        .map(|(value, report)| {
            self.program_report =
                Some((app.live_bridge_stamp(), report, "explicit_validation", None));
            value
        })
        .map_err(|error| failed_because("program_rejected", error))
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn start_queued_validate_program(
        &mut self,
        app: &KetchupApp,
        context: &egui::Context,
        id: u64,
        reply: mpsc::SyncSender<Response>,
        cancelled: Arc<AtomicBool>,
        expected: Option<Stamp>,
        validators: Option<Vec<String>>,
        motion: Option<ketchup_application::ProgramMotionCheck>,
    ) {
        take_error_details();
        let prepared = (|| {
            Self::guard(app, &expected)?;
            Self::require_request_authority(&cancelled)?;
            if self.program_check_job.is_some() {
                return Err(failure(
                    "busy",
                    "A program is already planning or checking geometry.",
                    json!({}),
                ));
            }
            app.document.current_rule_program().cloned().ok_or_else(|| {
                failure(
                    "program_rejected",
                    "No Starlark program owns this document to validate.",
                    json!({}),
                )
            })
        })();
        let source = match prepared {
            Ok(source) => source,
            Err(error) => {
                Self::reply(app, id, &reply, Err(error));
                return;
            }
        };
        let snapshot = app.document.current();
        let container = app.file.container_data.clone();
        let worker_path = Self::worker_path(app);
        let before = app.live_bridge_stamp();
        let stamp = before.clone();
        let options = ValidationOptions::new(app, validators, motion);
        let worker_cancelled = Arc::clone(&cancelled);
        let (sender, receiver) = mpsc::sync_channel(1);
        let repaint = context.clone();
        let spawn = std::thread::Builder::new()
            .name("ketchup-program-validate".into())
            .spawn(move || {
                let result = validate(
                    source,
                    snapshot,
                    container,
                    worker_path,
                    worker_cancelled,
                    stamp,
                    options,
                );
                sender.deliver(result);
                repaint.request_repaint();
            });
        if let Err(error) = spawn {
            Self::reply(
                app,
                id,
                &reply,
                Err(failed_because("job_worker_unavailable", error)),
            );
            return;
        }
        self.program_check_job = Some(ProgramCheckJob::Validating(ProgramValidationJob {
            id,
            reply,
            cancelled,
            before,
            started: Instant::now(),
            receiver,
        }));
        context.request_repaint_after(Duration::from_millis(10));
    }

    pub(super) fn poll_program_validation(
        &mut self,
        app: &KetchupApp,
        context: &egui::Context,
        job: ProgramValidationJob,
    ) {
        take_error_details();
        let result = if let Err(error) = Self::guard(app, &Some(job.before.clone())) {
            job.cancelled.store(true, Ordering::Release);
            Err(error)
        } else if let Err(error) = Self::require_request_authority(&job.cancelled) {
            Err(error)
        } else if job.started.elapsed() > ketchup_mcp::PROGRAM_RESPONSE_WAIT {
            job.cancelled.store(true, Ordering::Release);
            Err(failure(
                "job_worker_unavailable",
                "Program validation timed out; no model changes were made.",
                json!({}),
            ))
        } else {
            match job.receiver.try_recv() {
                Ok(result) => result
                    .map(|(value, report)| {
                        self.program_report =
                            Some((job.before.clone(), report, "explicit_validation", None));
                        value
                    })
                    .map_err(|error| failed_because("program_rejected", error)),
                Err(mpsc::TryRecvError::Empty) => {
                    self.program_check_job = Some(ProgramCheckJob::Validating(job));
                    context.request_repaint_after(Duration::from_millis(10));
                    return;
                }
                Err(error) => Err(failed_because("program_worker_disconnected", error)),
            }
        };
        Self::reply(app, job.id, &job.reply, result);
    }
}
