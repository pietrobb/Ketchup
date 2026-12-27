//! A candidate edit evaluated by the exact worker before it is committed.
//! Writing a body's graph does not say that the kernel can build it: a fillet
//! too large for its edge used to be committed, and the part disappeared behind
//! a status line that reported success (review R1223og-PP-1, R1223og-PP-2). A
//! tool may have its preview evaluated in the background, see
//! `live_exact_preview`; the others ask on Enter. Both commit the solids they
//! were shown. None of them stops the window for it: see `exact_confirmation`.
use crate::bounds::body_volume_mm3;
use crate::program_transform::PlannedProgramEdit;
use crate::*;
use ketchup_application::evaluation::{
    EvaluationReport, EvidenceStatus, ExactEvaluationError, ProducerKey, publish_exact_products,
    start_exact_evaluation_scoped,
};
use std::rc::Rc;

/// Longest a confirmed edit waits for its exact result, starting the worker
/// included. The worker has as long for one request alone, so this wait
/// ends first, and the edit is then refused as not finished in time.
pub(crate) const CONFIRMATION_WAIT: Duration = Duration::from_secs(60);

/// Why a candidate has no complete exact result.
enum Unfinished {
    /// There is nothing to build: the shape is one exact geometry does not have.
    NothingToBuild,
    OutOfTime,
    /// The kernel answered that it cannot build the shape.
    Kernel,
    /// No worker could be started, or its answer is missing or unusable.
    NoResult,
}

/// The exact evaluation of the one definition a candidate edit changes.
pub(crate) struct ExactCandidate {
    definition_id: DefinitionId,
    pub(crate) source: ExactSource,
    pub(crate) document: DocumentStore,
    pub(crate) task: Option<ExactEvaluationTask>,
    pub(crate) render: ExactResultRegistry,
    pub(crate) topology: ExactResultRegistry,
    pub(crate) ready: bool,
    /// Why the exact evaluation did not finish, in the words of the worker; the user reads
    /// [`KetchupApp::exact_refusal`].
    pub(crate) failure: Option<Rejection>,
    unfinished: Unfinished,
}

fn candidate_rejection(reason: &str) -> Rejection {
    Rejection::new("exact_candidate.evaluation", RejectionPhase::Evaluation).reason(reason)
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

/// The catalog message for a feature the kernel cannot build: what does not work and what to
/// change. `None` for one that builds nothing by itself.
fn kernel_refusal_key(kind: &FeatureKind) -> Option<&'static str> {
    match kind {
        FeatureKind::Pad(_) => Some("error-exact-outline"),
        FeatureKind::Revolve { .. } => Some("error-exact-revolve"),
        FeatureKind::PlanarOffset { .. } => Some("error-exact-offset"),
        FeatureKind::Sweep { .. } => Some("error-exact-sweep"),
        FeatureKind::Loft { .. } => Some("error-exact-loft"),
        FeatureKind::EdgeFinish {
            kind: EdgeFinishKind::Fillet,
            ..
        } => Some("error-exact-round"),
        FeatureKind::EdgeFinish {
            kind: EdgeFinishKind::Chamfer,
            ..
        } => Some("error-exact-chamfer"),
        FeatureKind::Shell { .. } => Some("error-exact-shell"),
        FeatureKind::FaceOffset { .. } => Some("error-exact-face"),
        _ => None,
    }
}

/// The largest radius or distance the kernel found to fit, with its catalog message; it names
/// one in its words about an edge finish (`largest_fit_hint` in native_finish.cc).
fn largest_fit(diagnostic: &str) -> Option<(&'static str, f64)> {
    let (_, said) = diagnostic.split_once("; the largest ")?;
    let (what, value) = said.split_once(" found to fit is ")?;
    let key = match what {
        "radius" => "error-exact-round-largest",
        "distance" => "error-exact-chamfer-largest",
        _ => return None,
    };
    let (value, _) = value.split_once(" mm")?;
    let largest =
        crate::length_input::parse_number(value, crate::length_input::DecimalSeparator::Point)?;
    Some((key, largest))
}

/// What the worker answered about a body it could not build.
fn refusal_reason(report: &EvaluationReport) -> Option<&str> {
    report
        .producers
        .iter()
        .find_map(|producer| match &producer.render {
            EvidenceStatus::Failed { reason } | EvidenceStatus::Refused { reason } => {
                Some(reason.as_str())
            }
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
            definition_id,
            source,
            document,
            task: Some(task),
            render: ExactResultRegistry::default(),
            topology: ExactResultRegistry::default(),
            ready: false,
            failure: None,
            unfinished: Unfinished::NoResult,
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
                    (_, Some(_)) => Unfinished::Kernel,
                    (None, None) if !report.needs_retry() => Unfinished::NothingToBuild,
                    (_, None) => Unfinished::NoResult,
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

    /// The solid evaluated for `definition_id`, if it is the one the edit changes.
    pub(crate) fn package(&self, definition_id: DefinitionId) -> Option<Arc<ExactBodyPackage>> {
        if definition_id != self.definition_id {
            return None;
        }
        let snapshot = self.document.current();
        self.render.get_render(&snapshot, definition_id).cloned()
    }

    /// The solid evaluated for the shape the edit changes.
    pub(crate) fn changed_package(&self) -> Option<Arc<ExactBodyPackage>> {
        self.package(self.definition_id)
    }

    /// The volume of the solid evaluated.
    pub(crate) fn volume_mm3(&self) -> Option<f64> {
        let package = self.changed_package()?;
        Some(body_volume_mm3(&package))
    }

    /// The results `known` that still hold for `snapshot`, with the `evaluated` ones added.
    fn over(
        known: &ExactResultRegistry,
        evaluated: &ExactResultRegistry,
        snapshot: &Snapshot,
    ) -> Result<ExactResultRegistry, Rejection> {
        let mut merged = ExactResultRegistry::carried_forward(snapshot, known);
        for package in evaluated.values() {
            // An edit that leaves the solid as it was carried its result along.
            if merged.get_result(&package.result_key()).is_some() {
                continue;
            }
            merged
                .insert_current(snapshot, Arc::clone(package))
                .map_err(|error| failed("exact_candidate.result", error))?;
        }
        Ok(merged)
    }

    /// The solids the document has with this edit, for drawing it.
    pub(crate) fn render_over(
        &self,
        known: &ExactResultRegistry,
    ) -> Result<ExactResultRegistry, Rejection> {
        Self::over(known, &self.render, &self.document.current())
    }
}

impl KetchupApp {
    /// The exact solid `definition_id` has in `snapshot`, a preview about to be
    /// committed. A body the worker cannot build is an error with its reason,
    /// and so is one it does not finish or is still building; `None` when no
    /// worker is connected or there is nothing to build, and the edit is then
    /// committed unchecked.
    pub(crate) fn evaluate_candidate(
        &mut self,
        snapshot: Snapshot,
        definition_id: DefinitionId,
    ) -> Result<Option<Rc<ExactCandidate>>, Rejection> {
        if self.exact.worker_path.is_none() {
            return Ok(None);
        }
        let Some(candidate) = self.calculated_candidate(snapshot, definition_id)? else {
            return Ok(None);
        };
        match self.candidate_refusal(&candidate) {
            Some(refusal) => Err(refusal),
            None => Ok(candidate.ready.then_some(candidate)),
        }
    }

    /// Why the edit of the finished `candidate` cannot be made. The live preview and Enter
    /// ask the same, so that neither says what the other does not do.
    pub(crate) fn candidate_refusal(&self, candidate: &ExactCandidate) -> Option<Rejection> {
        let Some(failure) = candidate.failure.clone() else {
            return self.loose_groove_refusal(candidate);
        };
        (!matches!(candidate.unfinished, Unfinished::NothingToBuild))
            .then(|| self.exact_refusal(candidate, failure))
    }

    /// `failure` of `candidate` in the user's language: what cannot be built and what to
    /// change. The words of the worker stay as its cause.
    pub(crate) fn exact_refusal(
        &self,
        candidate: &ExactCandidate,
        failure: Rejection,
    ) -> Rejection {
        let refusal = match candidate.unfinished {
            Unfinished::NothingToBuild | Unfinished::NoResult => {
                self.catalog.refusal("error-exact-no-result")
            }
            Unfinished::OutOfTime => self.catalog.refusal("error-exact-out-of-time"),
            Unfinished::Kernel => match largest_fit(failure.reason_text()) {
                Some((key, largest)) => self.catalog.refusal_with(
                    key,
                    &BTreeMap::from([("largest", self.user_decimal(format_decimals(largest, 6)))]),
                ),
                None => self.catalog.refusal(self.refused_feature_key(candidate)),
            },
        };
        refusal.caused_by(failure)
    }

    /// The message for the first feature the edit of `candidate` added or changed.
    fn refused_feature_key(&self, candidate: &ExactCandidate) -> &'static str {
        let (before, after) = (self.document.current(), candidate.document.current());
        after
            .definition(candidate.definition_id)
            .into_iter()
            .flat_map(|definition| definition.feature_ids())
            .filter_map(|id| {
                let kind = after.feature(*id)?.kind();
                let same = (before.feature(*id)).is_some_and(|feature| feature.kind() == kind);
                (!same).then(|| kernel_refusal_key(kind)).flatten()
            })
            .next()
            .unwrap_or("error-exact-other")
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
        let render = ExactCandidate::over(&self.exact.results, &candidate.render, snapshot)?;
        let known = &self.exact.topology_results;
        let topology = ExactCandidate::over(known, &candidate.topology, snapshot)?;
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
        if !refusal.causes().is_empty() {
            ketchup_rejection::log!("exact edit refused: {}", refusal.causes().join(": "));
        }
        self.status_key = "digest-exact-refused";
        let reason = refusal.reason_text().to_owned();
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
        } else if self.status_key == "digest-exact-refused"
            && (self.tool_preview.is_some()
                || matches!(
                    self.active_tool,
                    ActiveTool::Sweep | ActiveTool::PlanarOffset
                ))
        {
            self.digest.clone()
        } else {
            self.catalog.text(self.tool_hint_key())
        }
    }
}
