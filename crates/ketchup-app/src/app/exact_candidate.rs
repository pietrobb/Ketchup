//! A candidate edit evaluated by the exact worker before it is committed.
//! Writing a body's graph does not say that the kernel can build it: a fillet
//! too large for its edge used to be committed, and the part disappeared behind
//! a status line that reported success (review R1223og-PP-1, R1223og-PP-2). The
//! face Push/Pull evaluates its preview in the background; the other tools ask
//! on Enter. Both commit the solids they were shown. None of them stops the
//! window for it: see `exact_confirmation`.
use crate::bounds::body_volume_mm3;
use crate::program_transform::PlannedProgramEdit;
use crate::*;
use ketchup_application::evaluation::{
    EvaluationReport, EvidenceStatus, ExactEvaluationError, ProducerKey, publish_exact_products,
    start_exact_evaluation_scoped,
};

/// Longest a confirmed edit waits for its exact result, starting the worker
/// included. The worker has as long for one request alone, so this wait
/// ends first, and the edit is then refused as not finished in time.
pub(crate) const CONFIRMATION_WAIT: Duration = Duration::from_secs(60);

/// Why a candidate has no complete exact result.
enum Unfinished {
    /// No worker could be started or there was nothing for it to build.
    NotAsked,
    OutOfTime,
    /// The kernel answered that it cannot build the shape.
    Kernel,
    /// The worker got the geometry and its answer is missing or unusable.
    NoResult,
}

/// The exact evaluation of the one definition a candidate edit changes.
pub(crate) struct ExactCandidate {
    pub(crate) source: ExactSource,
    pub(crate) document: DocumentStore,
    pub(crate) task: Option<ExactEvaluationTask>,
    pub(crate) render: ExactResultRegistry,
    pub(crate) topology: ExactResultRegistry,
    pub(crate) ready: bool,
    /// Why the exact evaluation did not finish.
    pub(crate) failure: Option<Rejection>,
    unfinished: Unfinished,
}

pub(crate) fn candidate_rejection(reason: &str) -> Rejection {
    Rejection::new("exact_candidate.evaluation", RejectionPhase::Evaluation).reason(reason)
}

/// The reason of a failed evaluation followed by its causes.
pub(crate) fn candidate_failure_text(failure: &Rejection) -> String {
    let mut said = vec![failure.reason_text().to_owned()];
    for cause in failure.causes() {
        if !said.contains(&cause) {
            said.push(cause);
        }
    }
    said.join(": ")
}

/// The words of the kernel about the shape in the worker's `reason`, which also
/// names its operation, input and backend; those are in the log.
fn kernel_diagnostic(reason: &str) -> Option<&str> {
    let (_, said) = reason.split_once("diagnostic=")?;
    Some(
        said.split_once("; input_digest=")
            .map_or(said, |(said, _)| said),
    )
}

/// What to change about the outline, axis or distance of feature `id` when the kernel
/// cannot build it; its own words do not say (AGENTS.md section 2).
fn kernel_refusal_hint(snapshot: &Snapshot, id: FeatureId) -> Option<&'static str> {
    match snapshot.feature(id)?.kind() {
        FeatureKind::Pad(_) => Some("hint-exact-outline"),
        FeatureKind::Revolve { .. } => Some("hint-exact-revolve"),
        // A pocket or boss: the outline of the tool it cuts or joins.
        FeatureKind::Boolean { tool: body, .. }
        | FeatureKind::RigidTransform { target: body, .. } => kernel_refusal_hint(snapshot, *body),
        _ => None,
    }
}

/// What the worker answered about a body it could not build.
fn refusal_reason(report: &EvaluationReport) -> Option<&str> {
    report
        .producers
        .iter()
        .find_map(|producer| match &producer.render {
            EvidenceStatus::Failed { reason } => Some(reason.as_str()),
            _ => None,
        })
}

impl ExactCandidate {
    /// Starts evaluating the solid `definition_id` has in `snapshot`; `None`
    /// when the definition holds no feature.
    pub(crate) fn start(
        app: &KetchupApp,
        snapshot: Snapshot,
        definition_id: DefinitionId,
    ) -> Result<Option<Self>, Rejection> {
        let Some(feature_id) = snapshot
            .definition(definition_id)
            .and_then(|definition| definition.feature_ids().last())
            .copied()
        else {
            return Ok(None);
        };
        // The products publish into a store over the preview itself; the
        // document is neither copied nor written and read back.
        let document = DocumentStore::from_snapshot(&snapshot).map_err(|error| {
            candidate_rejection("the preview cannot be evaluated").caused_by(error)
        })?;
        let source = ketchup_application::evaluation::exact_source(&snapshot);
        let worker = app.exact.worker_path.clone().or_else(|| {
            exact_worker_candidates()
                .into_iter()
                .find(|path| path.is_file())
        });
        let task = start_exact_evaluation_scoped(
            snapshot,
            &app.file.container_data,
            &ExactResultRegistry::default(),
            &ExactResultRegistry::default(),
            worker,
            Some(&BTreeSet::from([ProducerKey {
                definition_id,
                feature_id,
            }])),
            || {},
        );
        Ok(Some(Self {
            source,
            document,
            task: Some(task),
            render: ExactResultRegistry::default(),
            topology: ExactResultRegistry::default(),
            ready: false,
            failure: None,
            unfinished: Unfinished::NotAsked,
        }))
    }

    /// Publishes the finished evaluation into its own store, or records why it
    /// has no complete exact result. `wait` blocks for it that long and then
    /// gives it up; otherwise an evaluation still running is left alone and
    /// this answers false.
    pub(crate) fn finish(&mut self, wait: Option<Duration>) -> bool {
        let Some(task) = self.task.take() else {
            return false;
        };
        self.unfinished = Unfinished::NoResult;
        let result = if let Some(wait) = wait {
            Ok(task.wait(wait))
        } else {
            match task.poll() {
                Err(TryRecvError::Empty) => {
                    self.task = Some(task);
                    return false;
                }
                result => result.map_err(|error| {
                    candidate_rejection("the exact evaluation stopped without an answer")
                        .caused_by(error)
                }),
            }
        };
        let report = result
            .and_then(|products| {
                products.map_err(|error| {
                    if error == ExactEvaluationError::TimedOut {
                        self.unfinished = Unfinished::OutOfTime;
                    }
                    candidate_rejection("the exact evaluation failed").caused_by(error)
                })
            })
            .and_then(|products| {
                publish_exact_products(
                    &mut self.document,
                    &mut self.render,
                    &mut self.topology,
                    &task,
                    products,
                )
                .map_err(|error| {
                    candidate_rejection("the exact result could not be published").caused_by(error)
                })
            })
            .and_then(|report| {
                if report.complete && report.topology_complete {
                    return Ok(());
                }
                let refusal = refusal_reason(&report);
                let diagnostic = refusal.and_then(kernel_diagnostic);
                self.unfinished = match (refusal, diagnostic) {
                    (None, _) => Unfinished::NotAsked,
                    (Some(_), None) => Unfinished::NoResult,
                    (Some(_), Some(_)) => Unfinished::Kernel,
                };
                Err(candidate_rejection(
                    diagnostic
                        .or(refusal)
                        .or(report.not_evaluated.as_deref())
                        .unwrap_or("the exact evaluation is incomplete"),
                ))
            });
        self.ready = report.is_ok();
        self.failure = report.err();
        true
    }

    /// The volume of the solid evaluated for `definition_id`.
    pub(crate) fn volume_mm3(&self, definition_id: DefinitionId) -> Option<f64> {
        let snapshot = self.document.current();
        let package = self.render.get_render(&snapshot, definition_id)?;
        Some(body_volume_mm3(package))
    }

    /// The results of `app` that still hold for `snapshot`, with these added.
    fn results_over(
        &self,
        app: &KetchupApp,
        snapshot: &Snapshot,
    ) -> Result<[ExactResultRegistry; 2], Rejection> {
        let mut merged = [
            ExactResultRegistry::carried_forward(snapshot, &app.exact.results),
            ExactResultRegistry::carried_forward(snapshot, &app.exact.topology_results),
        ];
        for (registry, evaluated) in merged.iter_mut().zip([&self.render, &self.topology]) {
            for package in evaluated.values() {
                // An edit that leaves the solid as it was carried its result along.
                if registry.get_result(&package.result_key()).is_some() {
                    continue;
                }
                registry
                    .insert_current(snapshot, Arc::clone(package))
                    .map_err(|error| failed("exact_candidate.result", error))?;
            }
        }
        Ok(merged)
    }
}

impl KetchupApp {
    /// The exact solid `definition_id` has in `snapshot`, a preview about to be
    /// committed. A body the worker cannot build is an error with its reason,
    /// and so is one it does not finish or is still building; `None` when no
    /// worker is connected or none starts, and the edit is then committed
    /// unchecked.
    pub(crate) fn evaluate_candidate(
        &mut self,
        snapshot: Snapshot,
        definition_id: DefinitionId,
    ) -> Result<Option<ExactCandidate>, Rejection> {
        if self.exact.worker_path.is_none() {
            return Ok(None);
        }
        let Some(mut candidate) = self.calculated_candidate(snapshot, definition_id)? else {
            return Ok(None);
        };
        let Some(failure) = candidate.failure.take() else {
            return Ok(Some(candidate));
        };
        match candidate.unfinished {
            Unfinished::NotAsked => Ok(None),
            Unfinished::NoResult => Err(failure),
            Unfinished::OutOfTime => Err(self.catalog.refusal("error-exact-out-of-time")),
            Unfinished::Kernel => {
                let snapshot = candidate.document.current();
                let hint = snapshot
                    .definition(definition_id)
                    .and_then(|definition| definition.feature_ids().last())
                    .and_then(|id| kernel_refusal_hint(&snapshot, *id));
                Err(match hint {
                    Some(hint) => failure.fix_hint(self.catalog.text(hint)),
                    None => failure,
                })
            }
        }
    }

    /// Gives up on an exact result sooner than a user would wait for it.
    #[cfg(feature = "testing")]
    pub fn headless_set_exact_confirmation_wait(&mut self, wait: Duration) {
        self.exact.confirmation_wait = wait;
    }

    /// The program edit `planned` back once the exact worker has built its `part`, while
    /// the document's program is still the old one.
    pub(crate) fn check_program_part(
        &mut self,
        planned: PlannedProgramEdit,
        part: &str,
    ) -> Result<PlannedProgramEdit, Rejection> {
        let ketchup_application::RuleProgramChange::Incremental(batch) = &planned.plan.change
        else {
            return Ok(planned);
        };
        let snapshot = self
            .document
            .preview_batch(batch)
            .map_err(|error| failed("exact_candidate.program", error))?;
        let definition_id = snapshot
            .occurrences()
            .find(|occurrence| occurrence.name() == part)
            .map(|occurrence| occurrence.definition_id());
        if let Some(definition_id) = definition_id
            && let Err(refusal) = self.evaluate_candidate(snapshot, definition_id)
        {
            self.confirming_plan(planned);
            return Err(refusal);
        }
        Ok(planned)
    }

    /// Commits, as one Undo step, the edit `snapshot` previews, with the exact
    /// solid `candidate` evaluated for it.
    pub(crate) fn commit_candidate(
        &mut self,
        snapshot: &Snapshot,
        candidate: Option<&ExactCandidate>,
        apply: impl FnOnce(&mut DocumentStore) -> Result<(), Rejection>,
    ) -> Result<(), Rejection> {
        let Some(candidate) = candidate else {
            return self
                .complete_mutation_with_work_recovery(apply)
                .map_err(|error| failed("exact_candidate.commit", error));
        };
        let [render, topology] = candidate.results_over(self, snapshot)?;
        self.complete_mutation_and_exact_results_with_work_recovery(
            move |document, exact_results, topology_results| {
                apply(document)?;
                document
                    .register_exact_reference_evidence(&render)
                    .map_err(|error| failed("exact_candidate.render_evidence", error))?;
                document
                    .register_exact_reference_evidence(&topology)
                    .map_err(|error| failed("exact_candidate.topology_evidence", error))?;
                *exact_results = render;
                *topology_results = topology;
                Ok::<(), Rejection>(())
            },
        )
        .map_err(|error| failed("exact_candidate.commit", error))
    }

    /// Shows why the exact worker refused an edit that was not committed, and
    /// what to change. The tool keeps its preview, so another value can be typed.
    pub(crate) fn report_exact_refusal(&mut self, refusal: &Rejection) {
        if self.report_calculating(refusal) {
            return;
        }
        self.status_key = "digest-exact-refused";
        let mut reason = candidate_failure_text(refusal);
        let hint = refusal.fix_hint_text();
        if !hint.is_empty() {
            reason = format!("{reason}. {hint}");
        }
        self.digest = self
            .catalog
            .format(self.status_key, &BTreeMap::from([("reason", reason)]));
    }

    /// The text of the hint card: how the tool works, or why the exact worker
    /// refused its last value or that it still builds it. The status line cuts
    /// such a reason off before the value that would fit.
    pub(crate) fn tool_hint(&self) -> String {
        if self.confirmation_running() {
            self.catalog.text("status-exact-calculating")
        } else if self.status_key == "digest-exact-refused" && self.tool_preview.is_some() {
            self.digest.clone()
        } else {
            self.catalog.text(self.tool_hint_key())
        }
    }
}
