//! A candidate edit evaluated by the exact worker before it is committed.
//! Writing a body's graph does not say that the kernel can build it: a fillet
//! too large for its edge used to be committed, and the part disappeared behind
//! a status line that reported success (review R1223og-PP-1, R1223og-PP-2). The
//! face Push/Pull evaluates its preview in the background; the other tools ask
//! on Enter. Both commit the solids they were shown.
use crate::*;
use ketchup_application::evaluation::{
    EvaluationReport, EvidenceStatus, ProducerKey, publish_exact_products,
    start_exact_evaluation_scoped,
};

/// Longest a confirmation waits for the exact result of its edit: a backstop
/// only, the worker ends each request well before it.
const CONFIRMATION_WAIT: Duration = Duration::from_secs(60);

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
    /// Whether the worker answered and refused the geometry; without it no
    /// worker answered at all.
    refused: bool,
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

/// The words about the shape in the worker's `reason`, which also names its
/// operation, input and backend; those are in the log.
fn worker_diagnostic(reason: &str) -> &str {
    reason
        .split_once("diagnostic=")
        .map_or(reason, |(_, said)| {
            said.split_once("; input_digest=")
                .map_or(said, |(said, _)| said)
        })
}

/// What the worker answered about a body it could not build.
fn refusal_reason(report: &EvaluationReport) -> Option<&str> {
    report
        .producers
        .iter()
        .find_map(|producer| match &producer.render {
            EvidenceStatus::Failed { reason } => Some(worker_diagnostic(reason)),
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
            refused: false,
        }))
    }

    /// Publishes the finished evaluation into its own store, or records why it
    /// has no complete exact result. `wait` blocks for it (the worker bounds
    /// each request, so it ends with the products or the reason they did not
    /// come); otherwise an evaluation still running is left alone and this
    /// answers false.
    pub(crate) fn finish(&mut self, wait: bool) -> bool {
        let Some(task) = self.task.take() else {
            return false;
        };
        let result = if wait {
            Ok(task.wait(CONFIRMATION_WAIT))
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
                self.refused = refusal.is_some();
                Err(candidate_rejection(
                    refusal
                        .or(report.not_evaluated.as_deref())
                        .unwrap_or("the exact evaluation is incomplete"),
                ))
            });
        self.ready = report.is_ok();
        self.failure = report.err();
        true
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
                registry
                    .insert_current(snapshot, Arc::clone(package))
                    .map_err(|error| failed("exact_candidate.result", error))?;
            }
        }
        Ok(merged)
    }
}

impl KetchupApp {
    /// Waits for the exact solid `definition_id` has in `snapshot`, a preview
    /// about to be committed. A body the worker cannot build is an error with
    /// its reason; `None` when no worker is connected or none answers, and the
    /// edit is then committed unchecked.
    pub(crate) fn evaluate_candidate(
        &self,
        snapshot: Snapshot,
        definition_id: DefinitionId,
    ) -> Result<Option<ExactCandidate>, Rejection> {
        if self.exact.worker_path.is_none() {
            return Ok(None);
        }
        let Some(mut candidate) = ExactCandidate::start(self, snapshot, definition_id)? else {
            return Ok(None);
        };
        candidate.finish(true);
        if candidate.ready {
            return Ok(Some(candidate));
        }
        match candidate.failure.filter(|_| candidate.refused) {
            Some(refusal) => Err(refusal),
            None => Ok(None),
        }
    }

    /// Refuses a program edit whose `part` the exact worker cannot build, while
    /// the document's program is still the old one.
    pub(crate) fn check_program_part(
        &self,
        plan: &ketchup_application::RuleProgramPlan,
        part: &str,
    ) -> Result<(), Rejection> {
        let ketchup_application::RuleProgramChange::Incremental(batch) = &plan.change else {
            return Ok(());
        };
        let snapshot = self
            .document
            .preview_batch(batch)
            .map_err(|error| failed("exact_candidate.program", error))?;
        let definition_id = snapshot
            .occurrences()
            .find(|occurrence| occurrence.name() == part)
            .map(|occurrence| occurrence.definition_id());
        match definition_id {
            Some(definition_id) => self.evaluate_candidate(snapshot, definition_id).map(drop),
            None => Ok(()),
        }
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

    /// Shows why the exact worker refused an edit that was not committed. The
    /// tool keeps its preview, so another value can be typed.
    pub(crate) fn report_exact_refusal(&mut self, refusal: &Rejection) {
        self.status_key = "digest-exact-refused";
        self.digest = self.catalog.format(
            self.status_key,
            &BTreeMap::from([("reason", candidate_failure_text(refusal))]),
        );
    }
    /// The text of the hint card: how the tool works, or why the exact worker
    /// refused its last value. The status line cuts such a reason off before
    /// the value that would fit.
    pub(crate) fn tool_hint(&self) -> String {
        if self.status_key == "digest-exact-refused" && self.tool_preview.is_some() {
            self.digest.clone()
        } else {
            self.catalog.text(self.tool_hint_key())
        }
    }
}
