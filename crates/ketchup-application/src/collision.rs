//! Snapshot-bound solid collision evidence, independent of render tessellation.
#[path = "collision_bounds.rs"]
mod bounds;
#[path = "collision_measurements.rs"]
mod measurements;
#[path = "collision_motion.rs"]
mod motion;
#[path = "collision_order.rs"]
mod order;
#[path = "collision_pieces.rs"]
mod pieces;
#[path = "collision_motion_planes.rs"]
mod planes;
use crate::group_connectivity::validation_context as validation_context_with_groups;
use crate::validation::AssistantValidationSelection;
use crate::worker_pool::ExactWorkerUnavailable;
use ketchup_geometry::contact_patch::ContactPatch;
use ketchup_interaction::spatial::{
    SpatialQueryError, overlapping_bounds_for_sources_with_cancellation, overlapping_bounds_pairs,
};
use ketchup_model::document::{
    BodyId, DefinitionId, FeatureId, InstancePath, InstancePathStep, OccurrenceId, SceneOccurrence,
    Snapshot,
};
use ketchup_model::exact_brep_graph::{ExactBRepGraph, ExactBRepOperation};
use ketchup_model::exact_product::{
    ExactProductError, ExactResultRegistry, ExactSnapshotPreparation,
};
use ketchup_model::exact_validation::{
    GeneralBodyParticipant, GeneralBodyValidationError, GeneralClearanceCase,
    GravitySupportContact, GravitySupportInput, general_body_input_bytes,
    general_body_narrow_phase, general_body_validation_policy, general_body_validator_descriptor,
};
use ketchup_model::persistence::ContainerData;
use ketchup_model::tolerance::limits;
use ketchup_model::tolerance::{CONTACT_FIT_MM, TolerancePolicy};
use ketchup_model::validation::{
    DIAGNOSTIC_SCHEMA_V1, DiagnosticLocation, DiagnosticSeverity, EvidenceClass, EvidenceCounts,
    ValidationDiagnostic, ValidationInvocation, ValidationReport, ValidationState,
};
use ketchup_program::ExactPair;
use ketchup_rejection::{Reason, dropped};
use ketchup_scheduler::pair_query::{MAX_EXACT_PAIR_CANDIDATES, MAX_EXACT_PAIR_GRAPHS};
use ketchup_scheduler::{
    ExactPairAnswer, ExactPairCandidate, ExactPairQueryResult, ExactPairRelation, WorkerError,
};
use measurements::required_pairs;
pub use motion::{ExactMotionPair, exact_motion_pair_with_worker};
#[path = "collision_motion_program.rs"]
mod motion_program;
pub use motion_program::{ProgramMotionCheck, verify_rule_program_motion};
#[path = "collision_motion_conditions.rs"]
mod motion_conditions;
pub(crate) use motion_conditions::settle_motion_conditions;
#[path = "collision_free_spaces.rs"]
mod free_spaces;
pub(crate) use free_spaces::settle_free_spaces;
#[path = "collision_assembly.rs"]
mod assembly;
pub use assembly::verify_rule_program_assembly;
#[path = "collision_access.rs"]
mod access;
pub use access::verify_rule_program_tool_access;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
    mpsc,
};
use std::time::{Duration, Instant};

// Refuse the entire collision workload above this envelope; never truncate it.
const MAX_COLLISION_BODIES: usize = 512;
const MAX_SCOPED_COLLISION_OCCURRENCES: usize = 10_000;
const MAX_SCOPED_COLLISION_BODIES: usize = 10_000;
const MAX_SCOPED_COLLISION_CANDIDATES: usize = 10_000;
// Pair batches send at most MAX_EXACT_PAIR_GRAPHS graphs each; this bounds the whole check.
const MAX_COLLISION_UNIQUE_GRAPHS: usize = 10_000;
// Program checks: most declared assembly steps or tool approaches checked, and most
// pairs one motion or tool-access check evaluates before it reports a work limit.
const MAX_PROGRAM_DECLARATIONS: usize = 128;
const MAX_PROGRAM_CHECK_PAIRS: usize = 128;

/// An occurrence scope bound to one immutable canonical snapshot. Reusing it
/// after any mutation, Undo/Redo, or document replacement fails closed.
#[derive(Clone, Debug)]
pub struct CollisionScope {
    document_id: u64,
    revision: u64,
    canonical_digest: String,
    occurrence_ids: BTreeSet<OccurrenceId>,
    measured_pairs: BTreeSet<(InstancePath, InstancePath)>,
    /// The parts whose bodies are checked, shown or hidden; `None` checks the
    /// shown parts.
    population: Option<BTreeSet<InstancePath>>,
}

impl CollisionScope {
    pub fn bind(
        snapshot: &Snapshot,
        occurrence_ids: impl IntoIterator<Item = OccurrenceId>,
    ) -> Self {
        Self {
            document_id: snapshot.document_id().0,
            revision: snapshot.revision_id(),
            canonical_digest: snapshot.canonical_digest(),
            occurrence_ids: occurrence_ids.into_iter().collect(),
            measured_pairs: BTreeSet::new(),
            population: None,
        }
    }

    /// The parts a production export makes, shown or hidden, checked against
    /// each other only: a hidden floor of the production scope counts, a shown
    /// part outside it (the concept) does not.
    fn among(snapshot: &Snapshot, parts: BTreeSet<InstancePath>) -> Self {
        Self::bind(snapshot, parts.iter().map(InstancePath::root_occurrence)).against(parts)
    }

    /// Checks the scope against `parts` only, shown or hidden.
    pub(crate) fn against(mut self, parts: BTreeSet<InstancePath>) -> Self {
        self.population = Some(parts);
        self
    }

    /// The visible parts of `after` that `before` did not show the same way
    /// (new, moved, shown again, or of a definition that changed or is in
    /// `reshaped`), bound to `after`. Checked against every visible body they
    /// cover the changed parts and their neighbours (AGENTS.md §3). `None`
    /// when no visible part changed.
    pub fn changed_parts(
        before: &Snapshot,
        after: &Snapshot,
        reshaped: &BTreeSet<DefinitionId>,
    ) -> Option<Self> {
        let placed = before
            .scene_query()
            .into_iter()
            .filter(|occurrence| occurrence.visible)
            .map(|occurrence| {
                (
                    occurrence.instance_path,
                    (occurrence.definition_id, occurrence.transform),
                )
            })
            .collect::<BTreeMap<_, _>>();
        let changed = after
            .scene_query()
            .into_iter()
            .filter(|occurrence| {
                occurrence.visible
                    && (placed.get(&occurrence.instance_path)
                        != Some(&(occurrence.definition_id, occurrence.transform))
                        || reshaped.contains(&occurrence.definition_id)
                        || before.definition(occurrence.definition_id)
                            != after.definition(occurrence.definition_id))
            })
            .map(|occurrence| occurrence.instance_path.root_occurrence())
            .collect::<BTreeSet<_>>();
        (!changed.is_empty()).then(|| Self::bind(after, changed))
    }

    fn is_current(&self, snapshot: &Snapshot) -> bool {
        self.document_id == snapshot.document_id().0
            && self.revision == snapshot.revision_id()
            && self.canonical_digest == snapshot.canonical_digest()
    }
}

/// No-worker compatibility entry point. Only canonical translated rectangular
/// extrusions are analytically evaluated; all other solids fail closed.
pub fn assistant_validation_context(
    snapshot: &Snapshot,
    exact_results: &ExactResultRegistry,
    selection: &AssistantValidationSelection,
) -> Value {
    let collision = collision_report(snapshot, selection, None, None, None, None, None);
    // No exact pass: gravity decides from the analytic envelopes alone.
    let contacts = ExactGravityContacts {
        contacts: Vec::new(),
        complete: true,
        joined: Vec::new(),
    };
    validation_context_with_groups(snapshot, exact_results, selection, collision, &contacts)
}

/// The exact bearing contacts the collision pass measured, and whether that
/// pass checked every pair. A pass that stopped early leaves pairs unchecked.
#[derive(Default)]
pub(crate) struct ExactGravityContacts {
    contacts: Vec<GravitySupportContact>,
    complete: bool,
    /// The program's declared joints the pass measured as joined.
    joined: Vec<[InstancePath; 2]>,
}

impl ExactGravityContacts {
    pub(crate) fn joined(&self) -> &[[InstancePath; 2]] {
        &self.joined
    }

    pub(crate) fn bind(&self, input: GravitySupportInput) -> GravitySupportInput {
        input
            .with_exact_contacts(self.contacts.clone())
            .with_exact_coverage(self.complete)
    }

    /// A pass that stopped early still hands over the pairs it did check;
    /// gravity treats the rest as unchecked rather than as no contact.
    fn collect(&mut self, areas: ContactAreas, failures: &mut Vec<Value>) {
        let contacts = areas
            .into_iter()
            .map(|((left, right), patches)| GravitySupportContact::new(left, right, patches))
            .collect::<Result<Vec<_>, _>>();
        match contacts {
            Ok(contacts) => {
                self.complete = failures.is_empty();
                self.contacts = contacts;
            }
            Err(error) => failures.push(json!({
                "reason": "invalid_exact_gravity_contact",
                "detail": format!("{error:?}"),
            })),
        }
    }
}

/// Shared desktop/session/repair entry point. `None` discovers the worker beside
/// the executable. Container blobs must belong to this snapshot's document.
/// Read-only: no registry publication, canonical mutation, or Undo entry.
pub fn assistant_validation_context_with_worker(
    snapshot: &Snapshot,
    exact_results: &ExactResultRegistry,
    selection: &AssistantValidationSelection,
    container: &ContainerData,
    worker_path: Option<PathBuf>,
    timeout: Duration,
) -> Value {
    assistant_validation_context_with_worker_cancellation(
        snapshot,
        exact_results,
        selection,
        container,
        worker_path,
        timeout,
        Arc::new(AtomicBool::new(false)),
    )
}

pub fn assistant_validation_context_with_worker_cancellation(
    snapshot: &Snapshot,
    exact_results: &ExactResultRegistry,
    selection: &AssistantValidationSelection,
    container: &ContainerData,
    worker_path: Option<PathBuf>,
    timeout: Duration,
    cancellation: Arc<AtomicBool>,
) -> Value {
    local_validation_context_with_worker_cancellation(
        snapshot,
        exact_results,
        selection,
        container,
        worker_path,
        timeout,
        cancellation,
        None,
    )
}

/// The validation of an edit: collision runs over `changed` (see
/// [`CollisionScope::changed_parts`]) and their neighbours. Gravity and group
/// connectivity follow load and contact paths through the whole model, so a
/// selection that asks for them checks the whole visible model.
#[allow(clippy::too_many_arguments)]
pub fn local_validation_context_with_worker_cancellation(
    snapshot: &Snapshot,
    exact_results: &ExactResultRegistry,
    selection: &AssistantValidationSelection,
    container: &ContainerData,
    worker_path: Option<PathBuf>,
    timeout: Duration,
    cancellation: Arc<AtomicBool>,
    changed: Option<&CollisionScope>,
) -> Value {
    let scope = changed.filter(|_| {
        !selection.requested.contains("gravity_support")
            && !selection.requested.contains("group_connectivity")
    });
    let mut gravity_contacts = ExactGravityContacts::default();
    let collision = collision_report(
        snapshot,
        selection,
        Some((container, worker_path, timeout)),
        scope,
        Some(cancellation),
        Some(&mut gravity_contacts),
        None,
    );
    validation_context_with_groups(
        snapshot,
        exact_results,
        selection,
        collision,
        &gravity_contacts,
    )
}

/// Exact collision validation for a snapshot-bound occurrence scope. Spatial
/// bounds may only reject pairs; every retained in-scope or boundary pair is
/// sent through the same native BRep worker as full-model validation.
pub fn scoped_collision_report_with_worker(
    snapshot: &Snapshot,
    container: &ContainerData,
    worker_path: Option<PathBuf>,
    timeout: Duration,
    scope: &CollisionScope,
    cancelled: Arc<AtomicBool>,
) -> Value {
    collision_report(
        snapshot,
        &AssistantValidationSelection::only(&["collision"]),
        Some((container, worker_path, timeout)),
        Some(scope),
        Some(cancelled),
        None,
        None,
    )
}

pub struct FabricationCollisionValidation {
    pub cases: Vec<GeneralClearanceCase>,
    pub report: ValidationReport,
}

/// Why the fabrication participants cannot be bound to a collision check.
#[derive(Debug, Clone, PartialEq)]
pub enum FabricationCollisionError {
    /// The same body of the same instance was listed twice.
    DuplicateParticipant(InstancePath),
    /// A participant pair is not a valid clearance case.
    InvalidClearance(GeneralBodyValidationError),
}

impl std::fmt::Display for FabricationCollisionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::DuplicateParticipant(path) => {
                write!(f, "duplicate fabrication collision participant {path:?}")
            }
            Self::InvalidClearance(error) => write!(f, "invalid fabrication clearance: {error}"),
        }
    }
}

impl std::error::Error for FabricationCollisionError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::DuplicateParticipant(_) => None,
            Self::InvalidClearance(error) => Some(error),
        }
    }
}

/// Why the imported exact sources of a collision check cannot be loaded.
#[derive(Debug, Clone, PartialEq, Eq)]
enum CollisionSourceError {
    MissingBlob,
    InvalidBlob,
}

impl CollisionSourceError {
    fn code(&self) -> &'static str {
        match self {
            Self::MissingBlob => "missing_imported_source_blob",
            Self::InvalidBlob => "invalid_imported_source_blob",
        }
    }
}

/// Bind the ordinary full-model native BRep collision result to the complete,
/// deterministic set of manufacturing participants consumed by fabrication.
pub fn fabrication_collision_validation_with_worker(
    snapshot: &Snapshot,
    participants: &[GeneralBodyParticipant],
    container: &ContainerData,
    worker_path: Option<PathBuf>,
    timeout: Duration,
) -> Result<FabricationCollisionValidation, FabricationCollisionError> {
    let mut participants = participants.to_vec();
    participants.sort_by(|left, right| {
        left.instance_path()
            .cmp(right.instance_path())
            .then_with(|| left.source().cmp(right.source()))
    });
    if let Some(pair) = participants.windows(2).find(|pair| {
        pair[0].instance_path() == pair[1].instance_path() && pair[0].source() == pair[1].source()
    }) {
        return Err(FabricationCollisionError::DuplicateParticipant(
            pair[0].instance_path().clone(),
        ));
    }
    // The cases only bind the participant set to the report: the native check
    // below covers every pair with a participant, not just the listed ones. A
    // chain names each participant with n - 1 cases; all n² pairs would be
    // gigabytes for a model of 1800 members.
    let cases = participants
        .windows(2)
        .map(|pair| {
            GeneralClearanceCase::new(pair[0].clone(), pair[1].clone(), 0.0)
                .map_err(FabricationCollisionError::InvalidClearance)
        })
        .collect::<Result<Vec<_>, _>>()?;

    // Scoped to the participants, the parts the export makes, shown or hidden:
    // each is checked against the others, and the scope admits whole buildings
    // (the unscoped scene stops at 512 occurrences). Without participants the
    // whole shown model is checked.
    let scope = (!participants.is_empty()).then(|| {
        CollisionScope::among(
            snapshot,
            participants
                .iter()
                .map(|participant| participant.instance_path().clone())
                .collect(),
        )
    });
    let collision = collision_report(
        snapshot,
        &AssistantValidationSelection::only(&["collision"]),
        Some((container, worker_path, timeout)),
        scope.as_ref(),
        None,
        None,
        None,
    );
    let policy = general_body_validation_policy();
    let mut descriptor = general_body_validator_descriptor();
    descriptor.implementation_id =
        "ketchup.application.general-bodies.native-brep-common-volume.v1".to_owned();
    descriptor.implementation_version = "1.0.0".to_owned();
    let input = general_body_input_bytes(&cases);
    let invocation = ValidationInvocation::bind(snapshot, &descriptor, &policy, Vec::new(), &input);
    let complete = collision["complete"].as_bool() == Some(true);
    let state = match (complete, collision["state"].as_str()) {
        (true, Some("passed")) => ValidationState::Passed,
        (true, Some("failed")) => ValidationState::Failed,
        _ => ValidationState::NotEvaluated,
    };
    let diagnostics = collision["issues"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|issue| ValidationDiagnostic {
            schema: DIAGNOSTIC_SCHEMA_V1,
            code: issue["code"]
                .as_str()
                .unwrap_or("collision.detected")
                .to_owned(),
            severity: DiagnosticSeverity::Error,
            evidence_class: EvidenceClass::Exact,
            location: DiagnosticLocation {
                entity: None,
                exact_body: None,
                joint: None,
            },
            policy_id: invocation.policy_id.clone(),
            policy_version: invocation.policy_version,
            evidence: issue.to_string(),
        })
        .collect::<Vec<_>>();
    let mut unresolved_conditions = collision["not_evaluated"]
        .as_array()
        .into_iter()
        .flatten()
        .map(Value::to_string)
        .collect::<Vec<_>>();
    unresolved_conditions.extend(
        collision["unavailable_occurrences"]
            .as_array()
            .into_iter()
            .flatten()
            .map(Value::to_string),
    );
    if state == ValidationState::NotEvaluated && unresolved_conditions.is_empty() {
        unresolved_conditions.push("native BRep collision validation was incomplete".to_owned());
    }
    Ok(FabricationCollisionValidation {
        cases,
        report: ValidationReport {
            invocation,
            state,
            evidence_counts: EvidenceCounts {
                exact: collision["checked_pair_count"]
                    .as_u64()
                    .and_then(|count| usize::try_from(count).ok())
                    .unwrap_or(0),
                tolerant: 0,
            },
            diagnostics,
            assumptions: vec![
                "certified world bounds reject only disjoint pairs".to_owned(),
                "non-penetrating panel hulls decide their pairs analytically".to_owned(),
                "every other retained pair is evaluated by native BRep common volume".to_owned(),
            ],
            unresolved_conditions,
        },
    })
}

struct Body {
    occurrence: SceneOccurrence,
    body_id: BodyId,
    producer: FeatureId,
    graph: Option<usize>,
    analytic: Option<GeneralBodyParticipant>,
}
/// Why the exact pair check stopped before every candidate pair was answered.
#[derive(Debug)]
enum ExactPairFailure {
    WorkerUnavailable(ExactWorkerUnavailable),
    /// The worker refused a batch of candidate pairs.
    Batch {
        cause: WorkerError,
    },
    /// The worker answered a batch with fewer or more results than pairs.
    Incomplete {
        expected: usize,
        received: usize,
    },
}

impl ExactPairFailure {
    fn cancel_remaining(&self, cancelled: &AtomicBool) -> Value {
        let evidence = if cancelled.load(Ordering::Acquire) {
            json!({"reason": "exact_collision_cancelled"})
        } else {
            self.evidence()
        };
        cancelled.store(true, Ordering::Release);
        evidence
    }

    fn evidence(&self) -> Value {
        match self {
            Self::WorkerUnavailable(ExactWorkerUnavailable::NotFound) => {
                json!({"reason": "exact_worker_unavailable"})
            }
            Self::WorkerUnavailable(ExactWorkerUnavailable::Checkout { cause }) => {
                json!({"reason": "exact_worker_unavailable", "cause": cause.to_string()})
            }
            Self::Batch { cause } => {
                json!({"reason": "exact_pair_batch_failed", "cause": cause.to_string()})
            }
            Self::Incomplete { expected, received } => json!({
                "reason": "exact_pair_batch_incomplete", "expected": expected, "received": received
            }),
        }
    }
}

fn start_pair_batches(
    path: Option<PathBuf>,
    pairs: Vec<(usize, usize, ExactPairCandidate)>,
    graphs: Vec<ExactBRepGraph>,
    sources: ketchup_model::persistence::Blobs,
    contact_tolerance_mm: f64,
    cancelled: Arc<AtomicBool>,
) -> mpsc::Receiver<ExactPairBatch> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        send_exact_pair_batches(
            path.as_deref(),
            &pairs,
            &graphs,
            &sources,
            contact_tolerance_mm,
            &cancelled,
            &tx,
        );
    });
    rx
}

fn receive_pair_batch(
    receiver: &mpsc::Receiver<ExactPairBatch>,
    request_cancelled: Option<&AtomicBool>,
    worker_cancelled: &AtomicBool,
    timeout: Duration,
) -> Result<ExactPairBatch, mpsc::RecvTimeoutError> {
    let started = Instant::now();
    loop {
        if request_cancelled.is_some_and(|flag| flag.load(Ordering::Acquire)) {
            worker_cancelled.store(true, Ordering::Release);
            return Ok(Err(ExactPairFailure::Batch {
                cause: WorkerError::Cancelled,
            }));
        }
        let remaining = timeout.saturating_sub(started.elapsed());
        match receiver.recv_timeout(remaining.min(Duration::from_millis(10))) {
            Err(mpsc::RecvTimeoutError::Timeout) if started.elapsed() < timeout => continue,
            result => return result,
        }
    }
}

const RANGES_PER_WORKER: usize = 6;
const PAIRS_PER_IDLE_WORKER: usize = 16;

/// Isolated workers for `left_graphs` distinct left solids: one per eight of
/// them, so process startup never dominates, and at most one per two cores.
/// A check with fewer left solids, such as one changed part against its
/// neighbours, still spreads its `pairs`, one worker per sixteen, over the
/// `idle` workers already running, but starts none for that: a start costs
/// about as much as it would save. The flag says whether only the first worker
/// may be started.
fn pair_worker_count(left_graphs: usize, pairs: usize, idle: usize) -> (usize, bool) {
    let limit = crate::worker_pool::parallel_worker_limit();
    let started = limit.min(left_graphs / 8);
    let running = limit.min(pairs.div_ceil(PAIRS_PER_IDLE_WORKER)).min(idle);
    if running > started.max(1) {
        (running, true)
    } else {
        (started.max(1), false)
    }
}

/// How a pair check runs: on one worker, or on `workers` side by side. When
/// only idle workers may run, `idle` holds one for each, taken from the pool
/// before any range starts.
enum PairWorkers {
    Serial,
    Parallel {
        workers: usize,
        idle: Vec<crate::worker_pool::PooledExactWorker>,
    },
}

/// The workers a check of `pairs` between `left_graphs` left solids runs on.
/// Idle workers are counted whatever their memory share, so when only they may
/// run the check takes those that can be its share first and runs on as many
/// as it got (review 2026-10-24 EX-24); fewer than two leave it serial.
fn pair_workers(path: Option<&Path>, left_graphs: usize, pairs: usize) -> PairWorkers {
    let (workers, idle_only) =
        pair_worker_count(left_graphs, pairs, crate::worker_pool::idle_workers(path));
    if workers == 1 {
        return PairWorkers::Serial;
    }
    if !idle_only {
        return PairWorkers::Parallel {
            workers,
            idle: Vec::new(),
        };
    }
    let idle: Vec<_> = std::iter::from_fn(|| crate::worker_pool::checkout_idle(path, workers))
        .take(workers)
        .collect();
    if idle.len() < 2 {
        for unused in idle {
            unused.release();
        }
        return PairWorkers::Serial;
    }
    PairWorkers::Parallel {
        workers: idle.len(),
        idle,
    }
}

/// Independent graph ranges use several isolated workers; small checks keep one.
/// Results are forwarded in range order, regardless of worker completion order.
fn send_exact_pair_batches(
    path: Option<&Path>,
    pairs: &[(usize, usize, ExactPairCandidate)],
    graphs: &[ExactBRepGraph],
    sources: &ketchup_model::persistence::Blobs,
    contact_tolerance_mm: f64,
    cancelled: &AtomicBool,
    tx: &mpsc::Sender<ExactPairBatch>,
) {
    let left_graphs: BTreeSet<_> = pairs.iter().map(|pair| pair.2.left_graph).collect();
    let (workers, idle) = match pair_workers(path, left_graphs.len(), pairs.len()) {
        PairWorkers::Serial => {
            send_serial_pair_batches(
                path,
                pairs,
                graphs,
                sources,
                contact_tolerance_mm,
                cancelled,
                tx,
            );
            return;
        }
        PairWorkers::Parallel { workers, idle } => (workers, idle),
    };
    let mut idle = idle.into_iter();
    let own: Vec<_> = (0..workers).map(|_| idle.next()).collect();
    // Pair costs vary widely, so workers take small ranges from a shared queue
    // instead of one fixed share each; a range keeps neighbouring solids together.
    let ranks = order::locality_ranks(
        pairs
            .iter()
            .map(|pair| (pair.2.left_graph, pair.2.right_graph)),
    );
    let mut ordered = pairs.to_vec();
    ordered.sort_by_key(|pair| {
        let (left, right) = (ranks[&pair.2.left_graph], ranks[&pair.2.right_graph]);
        (left.min(right), left.max(right))
    });
    let ranges = ordered
        .chunks(ordered.len().div_ceil(workers * RANGES_PER_WORKER))
        .collect::<Vec<_>>();
    let (senders, receivers): (Vec<_>, Vec<_>) = ranges.iter().map(|_| mpsc::channel()).unzip();
    // A range nobody claims, because every worker stopped, must not block forwarding.
    let senders = std::sync::Mutex::new(senders.into_iter().map(Some).collect::<Vec<_>>());
    let next = AtomicUsize::new(0);
    let running = AtomicUsize::new(workers);
    let (ranges, senders, next, running) = (&ranges, &senders, &next, &running);
    let retry = std::thread::scope(|scope| {
        for idle in own {
            scope.spawn(move || {
                let claim = || {
                    let index = next.fetch_add(1, Ordering::AcqRel);
                    let sender = senders.lock().ok()?.get_mut(index)?.take()?;
                    Some((ranges[index], sender))
                };
                if let Some((range, range_tx)) = claim() {
                    let checked_out = match idle {
                        Some(supervisor) => Ok(supervisor),
                        None => crate::worker_pool::checkout_sharing(path, workers, cancelled),
                    };
                    match checked_out {
                        Ok(mut supervisor) => {
                            let mut current = Some((range, range_tx));
                            while let Some((range, range_tx)) = current.take() {
                                if !send_pair_range(
                                    &mut supervisor,
                                    range,
                                    graphs,
                                    sources,
                                    contact_tolerance_mm,
                                    cancelled,
                                    &range_tx,
                                ) {
                                    break;
                                }
                                current = claim();
                                if current.is_none() {
                                    // Every claimed range succeeded: the worker is reusable.
                                    supervisor.release();
                                    break;
                                }
                            }
                        }
                        Err(unavailable) => {
                            // The query that asked has stopped waiting.
                            dropped(
                                range_tx
                                    .send(Err(ExactPairFailure::WorkerUnavailable(unavailable))),
                                Reason::NobodyWaiting,
                            );
                        }
                    }
                } else if let Some(unused) = idle {
                    unused.release();
                }
                if running.fetch_sub(1, Ordering::AcqRel) == 1
                    && let Ok(mut senders) = senders.lock()
                {
                    senders.clear();
                }
            });
        }
        forward_ranges(ranges, receivers, tx, cancelled)
    });
    // Review 2026-10-26 EX-40: what a worker stopped at its share of the memory left is
    // asked again of one worker with the whole budget, once the others have stopped.
    for range in retry {
        if cancelled.load(Ordering::Acquire) {
            return;
        }
        send_serial_pair_batches(
            path,
            range,
            graphs,
            sources,
            contact_tolerance_mm,
            cancelled,
            tx,
        );
    }
}

/// Forwards to `tx` the answers to `ranges`, each from its receiver, in range order, and
/// returns the pairs a worker stopped at its memory share left unanswered, to ask again
/// of one worker alone; with them every range no worker was left to take.
fn forward_ranges<'a, T>(
    ranges: &[&'a [T]],
    receivers: Vec<mpsc::Receiver<ExactPairBatch>>,
    tx: &mpsc::Sender<ExactPairBatch>,
    cancelled: &AtomicBool,
) -> Vec<&'a [T]> {
    let mut left = Vec::new();
    let mut out_of_memory = false;
    for (range, range_rx) in ranges.iter().zip(receivers) {
        let (mut answered, mut stopped) = (0, false);
        for result in range_rx {
            match result {
                Err(ExactPairFailure::Batch {
                    cause: WorkerError::MemoryLimit { .. },
                }) => out_of_memory = true,
                result => {
                    match &result {
                        Ok(entries) => answered += entries.len(),
                        Err(_) => stopped = true,
                    }
                    if tx.send(result).is_err() {
                        cancelled.store(true, Ordering::Release);
                        return Vec::new();
                    }
                }
            }
        }
        if !stopped && answered < range.len() {
            left.push(&range[answered..]);
        }
    }
    if out_of_memory { left } else { Vec::new() }
}

/// Asks one exact worker about `pairs` in batches the worker accepts and sends
/// each answered batch, or the failure that stopped the check, to `tx`.
fn send_serial_pair_batches(
    path: Option<&Path>,
    pairs: &[(usize, usize, ExactPairCandidate)],
    graphs: &[ExactBRepGraph],
    sources: &ketchup_model::persistence::Blobs,
    contact_tolerance_mm: f64,
    cancelled: &AtomicBool,
    tx: &mpsc::Sender<ExactPairBatch>,
) {
    let mut supervisor = match crate::worker_pool::checkout(path, cancelled) {
        Ok(supervisor) => supervisor,
        Err(unavailable) => {
            if tx
                .send(Err(ExactPairFailure::WorkerUnavailable(unavailable)))
                .is_err()
            {
                cancelled.store(true, Ordering::Release);
            }
            return;
        }
    };
    if send_pair_range(
        &mut supervisor,
        pairs,
        graphs,
        sources,
        contact_tolerance_mm,
        cancelled,
        tx,
    ) {
        supervisor.release();
    }
}

/// Sends every answered batch of `pairs` to `tx`; false when a failure (also
/// sent) or a closed receiver stopped it.
fn send_pair_range(
    supervisor: &mut crate::worker_pool::PooledExactWorker,
    pairs: &[(usize, usize, ExactPairCandidate)],
    graphs: &[ExactBRepGraph],
    sources: &ketchup_model::persistence::Blobs,
    contact_tolerance_mm: f64,
    cancelled: &AtomicBool,
    tx: &mpsc::Sender<ExactPairBatch>,
) -> bool {
    let mut offset = 0;
    while offset < pairs.len() {
        let mut end = offset;
        let mut unique = BTreeSet::new();
        while end < pairs.len() && end - offset < MAX_EXACT_PAIR_CANDIDATES {
            let pair = &pairs[end].2;
            let mut next = unique.clone();
            next.insert(pair.left_graph);
            next.insert(pair.right_graph);
            if next.len() > MAX_EXACT_PAIR_GRAPHS {
                break;
            }
            unique = next;
            end += 1;
        }
        let candidates = pairs[offset..end]
            .iter()
            .map(|p| p.2.clone())
            .collect::<Vec<_>>();
        match supervisor.query_exact_brep_pairs_with_cancellation(
            graphs,
            &candidates,
            sources,
            contact_tolerance_mm,
            cancelled,
        ) {
            Ok(results) if results.len() == candidates.len() => {
                let entries = pairs[offset..end]
                    .iter()
                    .zip(results)
                    .map(|((l, r, _), result)| (*l, *r, result))
                    .collect::<Vec<_>>();
                if tx.send(Ok(entries)).is_err() {
                    cancelled.store(true, Ordering::Release);
                    return false;
                }
            }
            Ok(results) => {
                if tx
                    .send(Err(ExactPairFailure::Incomplete {
                        expected: candidates.len(),
                        received: results.len(),
                    }))
                    .is_err()
                {
                    cancelled.store(true, Ordering::Release);
                }
                return false;
            }
            Err(cause) => {
                if tx.send(Err(ExactPairFailure::Batch { cause })).is_err() {
                    cancelled.store(true, Ordering::Release);
                }
                return false;
            }
        }
        offset = end;
    }
    true
}

/// One answered batch of candidate pairs, or why the check stopped.
type ExactPairBatch = Result<Vec<(usize, usize, ExactPairAnswer)>, ExactPairFailure>;

fn path_json(path: &InstancePath) -> Value {
    json!({"root_occurrence_id": path.root_occurrence().0, "steps": path.steps().iter().map(|step| match step {
        InstancePathStep::Group(id) => json!({"group_id": id.0}),
        InstancePathStep::Occurrence(id) => json!({"occurrence_id": id.0}),
    }).collect::<Vec<_>>()})
}
fn identity(body: &Body) -> Value {
    json!({"occurrence_id": body.occurrence.instance_path.root_occurrence().0,
        "instance_path": path_json(&body.occurrence.instance_path), "name": body.occurrence.occurrence_name,
        "definition_id": body.occurrence.definition_id.0, "body_id": body.body_id.0,
        "producer_feature_id": body.producer.0})
}
fn issue(left: &Body, right: &Body, evidence: Value) -> Value {
    json!({"code": "collision.detected", "severity": "error", "evidence_class": "exact",
        "left_occurrence_id": left.occurrence.instance_path.root_occurrence().0,
        "right_occurrence_id": right.occurrence.instance_path.root_occurrence().0,
        "left_name": left.occurrence.occurrence_name, "right_name": right.occurrence.occurrence_name,
        "left_instance_path": path_json(&left.occurrence.instance_path), "right_instance_path": path_json(&right.occurrence.instance_path),
        "left": identity(left), "right": identity(right), "evidence": evidence})
}

/// Shared face area of each pair of parts, by the first part's outward normal.
type ContactAreas = BTreeMap<(InstancePath, InstancePath), Vec<ContactPatch>>;

/// Adds the shared area of bodies `left` and `right`, `patches` facing out of `left`.
fn add_contact_area(
    areas: &mut ContactAreas,
    bodies: &[Body],
    left: usize,
    right: usize,
    patches: &[ContactPatch],
) {
    let (left, right) = (
        &bodies[left].occurrence.instance_path,
        &bodies[right].occurrence.instance_path,
    );
    if left == right {
        return;
    }
    let (key, reversed) = if left <= right {
        ((left.clone(), right.clone()), false)
    } else {
        ((right.clone(), left.clone()), true)
    };
    // Every pair the pass checked stays listed, with or without shared area.
    let entry = areas.entry(key).or_default();
    for patch in patches {
        let patch = if reversed { patch.reversed() } else { *patch };
        // Bodies of one part can share area in the same direction: one patch.
        match entry.iter_mut().find(|known| known.normal == patch.normal) {
            Some(known) => known.area_mm2 += patch.area_mm2,
            None => entry.push(patch),
        }
    }
}

fn contact_candidates(
    snapshot: &Snapshot,
    selection: &AssistantValidationSelection,
    bodies: &[Body],
    scoped: &BTreeSet<usize>,
) -> BTreeSet<(usize, usize)> {
    if !selection.requested.contains("group_connectivity")
        && !selection.requested.contains("gravity_support")
    {
        return BTreeSet::new();
    }
    crate::contact_joints::candidates(
        snapshot,
        bodies.iter().map(|body| &body.occurrence.instance_path),
    )
    .into_iter()
    .filter(|(a, b)| scoped.contains(a) || scoped.contains(b))
    .collect()
}

fn collision_hulls(graphs: &[ExactBRepGraph], bodies: &[Body]) -> Vec<Option<pieces::Hull>> {
    let local = graphs.iter().map(pieces::local_pieces).collect::<Vec<_>>();
    bodies
        .iter()
        .map(|body| {
            local
                .get(body.graph?)?
                .as_ref()?
                .world(body.occurrence.transform)
        })
        .collect()
}

/// Exact answers by the full paths of two leaf instances, smaller path first.
pub type ExactPairFacts = BTreeMap<(InstancePath, InstancePath), ExactPair>;

/// The contact rule of a program's report (review PRG-5, R-4): solids whose
/// common solid is no thicker than [`CONTACT_FIT_MM`] touch, so a press fit
/// is not a collision here either.
fn penetrates_past_contact_fit(result: &ExactPairQueryResult) -> bool {
    result.relation == ExactPairRelation::Penetrating && result.common_thickness_mm > CONTACT_FIT_MM
}

/// The exact answer for bodies `left` and `right`. A pair OCCT could not
/// measure is listed in `failures` as unchecked, never as a pass.
fn answered(
    bodies: &[Body],
    (left, right, answer): (usize, usize, ExactPairAnswer),
    failures: &mut Vec<Value>,
) -> Option<(usize, usize, ExactPairQueryResult)> {
    answer
        .map(|result| (left, right, result))
        .map_err(|cause| {
            failures.push(
                json!({"reason": "exact_pair_failed", "cause": cause.to_string(),
                "left": identity(&bodies[left]), "right": identity(&bodies[right])}),
            );
        })
        .ok()
}

fn exact_pair(result: &ExactPairQueryResult) -> ExactPair {
    ExactPair {
        common_volume_mm3: result.common_volume_mm3,
        common_thickness_mm: result.common_thickness_mm,
        contact_area_mm2: result.common_contact_area_mm2,
        distance_mm: Some(result.distance_mm),
    }
}

/// Merges body pairs only within the same two leaf instances.
fn add_pair_fact(
    facts: Option<&mut ExactPairFacts>,
    bodies: &[Body],
    (left, right): (usize, usize),
    fact: ExactPair,
    tolerance: TolerancePolicy,
) {
    let Some(facts) = facts else {
        return;
    };
    let (left, right) = (
        &bodies[left].occurrence.instance_path,
        &bodies[right].occurrence.instance_path,
    );
    if left == right {
        return;
    }
    let tolerance = tolerance.linear_mm();
    facts
        .entry((left.min(right).clone(), left.max(right).clone()))
        .and_modify(|known| {
            known.common_volume_mm3 += fact.common_volume_mm3;
            known.common_thickness_mm = known.common_thickness_mm.max(fact.common_thickness_mm);
            known.contact_area_mm2 += fact.contact_area_mm2;
            known.distance_mm = match (known.distance_mm, fact.distance_mm) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (Some(a), None) | (None, Some(a)) if a <= tolerance => Some(a),
                _ => None,
            };
        })
        .or_insert(fact);
}

/// Exact answers for every pair of a snapshot-bound occurrence scope with
/// any visible body, from the same native pass as
/// [`scoped_collision_report_with_worker`]. Pairs the bounds reject are
/// apart and have no entry.
pub fn scoped_exact_pairs_with_worker(
    snapshot: &Snapshot,
    container: &ContainerData,
    worker_path: Option<PathBuf>,
    timeout: Duration,
    scope: &CollisionScope,
    cancelled: Arc<AtomicBool>,
) -> (Value, ExactPairFacts) {
    let mut facts = ExactPairFacts::new();
    let report = collision_report(
        snapshot,
        &AssistantValidationSelection::only(&["collision"]),
        Some((container, worker_path, timeout)),
        Some(scope),
        Some(cancelled),
        None,
        Some(&mut facts),
    );
    (report, facts)
}

/// The bodies a definition ends in, each with the feature producing it.
type TerminalBodies = Result<Vec<(BodyId, FeatureId)>, ExactProductError>;

/// The visible occurrences, or those of the scope's population shown or
/// hidden. The others only count against the scene bound; the body limits of
/// the collision check count the checked ones. `None` (with the reason in
/// `report`) when the scene is past its bound.
fn visible_scene(
    snapshot: &Snapshot,
    scope: Option<&CollisionScope>,
    report: &mut Value,
) -> Option<Vec<SceneOccurrence>> {
    let population = scope.and_then(|scope| scope.population.as_ref());
    match snapshot.scene_query_bounded(
        MAX_SCOPED_COLLISION_OCCURRENCES,
        limits::INSTANCE_PATH_STEPS,
        limits::REPORT_TEXT_BYTES,
    ) {
        Ok(occurrences) => Some(
            occurrences
                .into_iter()
                .filter(|occurrence| {
                    population.map_or(occurrence.visible, |parts| {
                        parts.contains(&occurrence.instance_path)
                    })
                })
                .collect(),
        ),
        Err(exceeded) => {
            report["state"] = json!("not_evaluated");
            report["visible_occurrence_count"] = Value::Null;
            report["visible_occurrence_count_at_least"] = json!(exceeded.observed_at_least);
            report["not_evaluated"] = json!([{
                "reason": "collision_scene_resource_limit",
                "resource": format!("{:?}", exceeded.kind),
                "limit": exceeded.limit,
                "observed_at_least": exceeded.observed_at_least,
            }]);
            None
        }
    }
}

/// The report of a check that stopped before it finished, for `reason`.
fn not_evaluated(mut report: Value, reason: Value) -> Value {
    report["state"] = json!("not_evaluated");
    report["not_evaluated"] = json!([reason]);
    report
}

/// Why the check has to stop now: the request was cancelled, or a scoped check
/// ran past the worker's `timeout`.
fn interrupted(
    cancellation: Option<&Arc<AtomicBool>>,
    scoped: bool,
    timeout: Option<Duration>,
    started: Instant,
) -> Option<Value> {
    if cancellation.is_some_and(|cancelled| cancelled.load(Ordering::Acquire)) {
        return Some(json!({"reason": "exact_collision_cancelled"}));
    }
    timeout
        .filter(|timeout| scoped && started.elapsed() >= *timeout)
        .map(|timeout| json!({"reason": "exact_collision_timeout", "timeout_ms": timeout.as_millis()}))
}

/// Bodies, limits and running totals of the exact worker pass of one report.
struct ExactTally<'a> {
    bodies: &'a [Body],
    scoped: &'a BTreeSet<usize>,
    tolerance: TolerancePolicy,
    cancelled: Option<&'a AtomicBool>,
    deadline: (Instant, Duration),
    failures: &'a mut Vec<Value>,
    checked: &'a mut usize,
    checked_bodies: &'a mut BTreeSet<usize>,
    issues: &'a mut Vec<Value>,
    /// Present when the report collects gravity contacts.
    areas: Option<&'a mut ContactAreas>,
    facts: Option<&'a mut ExactPairFacts>,
}

/// What [`ExactTally`] has gathered, kept to be put back.
struct TallyState {
    failures: Vec<Value>,
    checked: usize,
    checked_bodies: BTreeSet<usize>,
    issues: Vec<Value>,
    areas: Option<ContactAreas>,
    facts: Option<ExactPairFacts>,
}

impl ExactTally<'_> {
    /// Asks the worker for `pairs`. A worker pair answers only for two solids
    /// that passed the native validity oracle a self-query repeats, so a solid
    /// in an answered pair needs no self-query. Any worker failure runs the
    /// check again with every self-query, so the report lists exactly the
    /// failures it always did.
    fn ask_worker(
        &mut self,
        path: Option<PathBuf>,
        pairs: Vec<(usize, usize, ExactPairCandidate)>,
        graphs: Vec<ExactBRepGraph>,
        sources: ketchup_model::persistence::Blobs,
    ) {
        #[cfg(test)]
        let keep_paired = tests::KEEP_PAIRED_SELF_QUERIES.get();
        #[cfg(not(test))]
        let keep_paired = false;
        if keep_paired {
            self.run_pass(path, pairs, graphs, sources);
            return;
        }
        let paired = pairs
            .iter()
            .filter(|(left, right, _)| left != right)
            .flat_map(|(left, right, _)| [*left, *right])
            .collect::<BTreeSet<_>>();
        let fast = pairs
            .iter()
            .filter(|(left, right, _)| left != right || !paired.contains(left))
            .cloned()
            .collect::<Vec<_>>();
        let before = self.state();
        let timed_out = self.run_pass(path.clone(), fast, graphs.clone(), sources.clone());
        if self.failures.len() == before.failures.len()
            || timed_out
            || self
                .cancelled
                .is_some_and(|flag| flag.load(Ordering::Acquire))
        {
            return;
        }
        #[cfg(test)]
        if tests::SPEND_TIME_BEFORE_RETRY.get() {
            let (_, timeout) = self.deadline;
            self.deadline.0 = Instant::now()
                .checked_sub(timeout)
                .unwrap_or(self.deadline.0);
        }
        let first = self.state();
        self.restore(before);
        // Review 2026-10-29 EX-63: the second pass has what is left of the same
        // deadline. Out of time, the report keeps what the first pass found, so
        // it still names the failed pairs, and says the second did not finish.
        if self.run_pass(path, pairs, graphs, sources) {
            let timeout = self.failures.pop();
            self.restore(first);
            self.failures.extend(timeout);
        }
    }

    fn state(&self) -> TallyState {
        TallyState {
            failures: self.failures.clone(),
            checked: *self.checked,
            checked_bodies: self.checked_bodies.clone(),
            issues: self.issues.clone(),
            areas: self.areas.as_deref().cloned(),
            facts: self.facts.as_deref().cloned(),
        }
    }

    fn restore(&mut self, state: TallyState) {
        *self.failures = state.failures;
        *self.checked = state.checked;
        *self.checked_bodies = state.checked_bodies;
        *self.issues = state.issues;
        if let (Some(known), Some(areas)) = (self.areas.as_deref_mut(), state.areas) {
            *known = areas;
        }
        if let (Some(known), Some(facts)) = (self.facts.as_deref_mut(), state.facts) {
            *known = facts;
        }
    }

    /// One worker pass over `pairs`; true when it ran out of time.
    fn run_pass(
        &mut self,
        path: Option<PathBuf>,
        pairs: Vec<(usize, usize, ExactPairCandidate)>,
        graphs: Vec<ExactBRepGraph>,
        sources: ketchup_model::persistence::Blobs,
    ) -> bool {
        // A failed check stops its workers, not the enclosing edit or chat request.
        let cancelled = Arc::new(AtomicBool::new(false));
        let tolerance_mm = self.tolerance.linear_mm();
        let rx = start_pair_batches(
            path,
            pairs,
            graphs,
            sources,
            tolerance_mm,
            cancelled.clone(),
        );
        let (started, timeout) = self.deadline;
        loop {
            let remaining = timeout.saturating_sub(started.elapsed());
            match receive_pair_batch(&rx, self.cancelled, &cancelled, remaining) {
                Ok(Ok(entries)) => self.add_answers(entries),
                Ok(Err(failure)) => {
                    self.failures.push(failure.cancel_remaining(&cancelled));
                    return false;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => return false,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    cancelled.store(true, Ordering::Release);
                    self.failures.push(json!({"reason": "exact_collision_timeout", "timeout_ms": timeout.as_millis()}));
                    return true;
                }
            }
        }
    }

    fn add_answers(&mut self, entries: Vec<(usize, usize, ExactPairAnswer)>) {
        let bodies = self.bodies;
        #[cfg(test)]
        let entries = tests::rejected_by_test(bodies, entries);
        for (left, right, result) in entries
            .into_iter()
            .filter_map(|entry| answered(bodies, entry, self.failures))
        {
            let scoped = self.scoped;
            self.checked_bodies.extend(
                [left, right]
                    .into_iter()
                    .filter(|index| scoped.contains(index)),
            );
            if left == right {
                continue;
            }
            *self.checked += 1;
            if let Some(areas) = self.areas.as_deref_mut() {
                add_contact_area(areas, bodies, left, right, &result.contact_patches);
            }
            let fact = exact_pair(&result);
            add_pair_fact(
                self.facts.as_deref_mut(),
                bodies,
                (left, right),
                fact,
                self.tolerance,
            );
            if penetrates_past_contact_fit(&result) {
                self.issues.push(issue(&bodies[left], &bodies[right], json!({"method": "occt_brep_common_volume", "common_volume_mm3": result.common_volume_mm3, "distance_mm": result.distance_mm})));
            }
        }
    }
}

/// The report before any check ran: the resource limits and state "skipped".
fn skipped_report(snapshot: &Snapshot, exact_worker: bool) -> Value {
    json!({"document_id": snapshot.document_id().0,
        "revision": snapshot.revision_id(), "canonical_digest": snapshot.canonical_digest(),
        "state": "skipped", "complete": false, "checked_occurrence_count": 0,
        "checked_body_count": 0, "checked_pair_count": 0, "total_pair_count": 0,
        "broad_phase_rejected_pair_count": 0, "narrow_phase_pair_count": 0,
        "issue_count": 0, "issues_complete": true, "issues": [], "not_evaluated": [], "unavailable_occurrences": [],
        "resource_limits": {"max_bodies": MAX_COLLISION_BODIES,
            "max_scoped_occurrences": MAX_SCOPED_COLLISION_OCCURRENCES,
            "max_scoped_bodies": MAX_SCOPED_COLLISION_BODIES,
            "max_scoped_candidates": MAX_SCOPED_COLLISION_CANDIDATES,
            "max_scene_path_steps": limits::INSTANCE_PATH_STEPS,
            "max_scene_text_bytes": limits::REPORT_TEXT_BYTES,
            "max_unique_graphs": MAX_COLLISION_UNIQUE_GRAPHS,
            "max_graphs_per_batch": MAX_EXACT_PAIR_GRAPHS,
            "max_pairs_per_batch": MAX_EXACT_PAIR_CANDIDATES},
        "method": if exact_worker {"worker_brep_common_volume"} else {"canonical_box_analytic"}})
}

/// Records the requested `scope` in `report`; why the check cannot run on it, if
/// it cannot.
fn bind_requested_scope(
    snapshot: &Snapshot,
    scope: &CollisionScope,
    report: &mut Value,
) -> Option<Value> {
    report["scope"] = json!({
        "mode": "snapshot_bound_occurrences",
        "requested_occurrence_count": scope.occurrence_ids.len(),
        "snapshot_bound": true,
    });
    if !scope.is_current(snapshot) {
        return Some(json!({"reason": "stale_collision_scope"}));
    }
    if scope.occurrence_ids.is_empty() {
        return Some(json!({"reason": "empty_collision_scope"}));
    }
    if scope.occurrence_ids.len() > MAX_SCOPED_COLLISION_OCCURRENCES {
        return Some(json!({
            "reason": "collision_scope_resource_limit",
            "actual": scope.occurrence_ids.len(),
            "limit": MAX_SCOPED_COLLISION_OCCURRENCES,
        }));
    }
    let missing = scope
        .occurrence_ids
        .iter()
        .filter(|id| snapshot.occurrence(**id).is_none())
        .map(|id| id.0)
        .collect::<Vec<_>>();
    (!missing.is_empty()).then(|| {
        json!({
            "reason": "missing_collision_scope_occurrences",
            "occurrence_ids": missing,
        })
    })
}

/// What every step of one collision report past its scope reads.
struct ReportRun<'a> {
    snapshot: &'a Snapshot,
    /// The requested scope, or the whole visible model past the small-scene limit.
    scope: Option<&'a CollisionScope>,
    cancellation: Option<&'a Arc<AtomicBool>>,
    /// The exact worker's timeout; `None` for the analytic box check.
    timeout: Option<Duration>,
    started: Instant,
    tolerance: TolerancePolicy,
}

/// The bodies one report checks, and the exact graphs the worker gets for them.
struct CollectedBodies {
    bodies: Vec<Body>,
    graphs: Vec<ExactBRepGraph>,
    graph_indices: BTreeMap<(DefinitionId, FeatureId), usize>,
    graph_bytes: usize,
    unavailable: Vec<Value>,
}

impl ReportRun<'_> {
    fn interrupted(&self) -> Option<Value> {
        interrupted(
            self.cancellation,
            self.scope.is_some(),
            self.timeout,
            self.started,
        )
    }

    /// Every visible body of `visible`, with its exact graph when the worker
    /// checks, or its analytic box when it does not. `Err` is why the check stops.
    fn collect_bodies(
        &self,
        visible: &[SceneOccurrence],
        exact_preparation: &ExactSnapshotPreparation,
    ) -> Result<CollectedBodies, Value> {
        let mut collected = CollectedBodies {
            bodies: Vec::new(),
            graphs: Vec::new(),
            graph_indices: BTreeMap::new(),
            graph_bytes: 0,
            unavailable: Vec::new(),
        };
        let mut graph_failures = BTreeMap::new();
        let mut graph_attempt_count = 0usize;
        let mut terminal_cache: BTreeMap<DefinitionId, TerminalBodies> = BTreeMap::new();
        for occurrence in visible {
            if let Some(reason) = self.interrupted() {
                return Err(reason);
            }
            let terminals = terminal_cache
                .entry(occurrence.definition_id)
                .or_insert_with(|| {
                    exact_preparation
                        .terminal_features(occurrence.definition_id)
                        .map(|terminals| terminals.into_iter().collect())
                });
            let terminals = match terminals {
                Ok(terminals) => terminals,
                Err(error) => {
                    collected.unavailable.push(json!({"occurrence_id": occurrence.instance_path.root_occurrence().0,
                        "instance_path": path_json(&occurrence.instance_path), "name": occurrence.occurrence_name,
                        "reason": format!("unavailable_body_producers: {error:?}")}));
                    continue;
                }
            };
            for (body_id, producer) in terminals.iter().copied().filter(|(id, _)| {
                self.snapshot
                    .definition(occurrence.definition_id)
                    .and_then(|definition| definition.body(*id))
                    .is_some_and(|body| body.visible())
            }) {
                if let Some(reason) = self.interrupted() {
                    return Err(reason);
                }
                if self.scope.is_none() && collected.bodies.len() == MAX_COLLISION_BODIES {
                    return Err(
                        json!({"reason": "collision_body_resource_limit", "limit": MAX_COLLISION_BODIES}),
                    );
                }
                if self.scope.is_some() && collected.bodies.len() == MAX_SCOPED_COLLISION_BODIES {
                    return Err(json!({"reason": "scoped_collision_body_resource_limit",
                        "limit": MAX_SCOPED_COLLISION_BODIES}));
                }
                // Never accept render packages as proof that the canonical solid is a box.
                // Native-worker validation does not consume this analytic fallback.
                let analytic = self
                    .timeout
                    .is_none()
                    .then(|| {
                        GeneralBodyParticipant::accept_made(
                            self.snapshot,
                            &ExactResultRegistry::default(),
                            occurrence.instance_path.clone(),
                            self.tolerance,
                        )
                        .ok()
                        .filter(|body| matches!(body.evidence_class(), EvidenceClass::Exact))
                    })
                    .flatten();
                let mut body = Body {
                    occurrence: occurrence.clone(),
                    body_id,
                    producer,
                    graph: None,
                    analytic,
                };
                if self.timeout.is_some() {
                    let key = (occurrence.definition_id, producer);
                    if let Some(index) = collected.graph_indices.get(&key) {
                        body.graph = Some(*index);
                    } else if let Some(reason) = graph_failures.get(&key) {
                        let mut entry = identity(&body);
                        entry["reason"] = json!(reason);
                        collected.unavailable.push(entry);
                    } else {
                        if graph_attempt_count == MAX_COLLISION_UNIQUE_GRAPHS {
                            return Err(json!({
                                "reason": "exact_graph_count_resource_limit",
                                "limit": MAX_COLLISION_UNIQUE_GRAPHS,
                            }));
                        }
                        graph_attempt_count += 1;
                        let graph = exact_preparation.graph(occurrence.definition_id, producer);
                        if let Some(reason) = self.interrupted().filter(|_| graph.is_ok()) {
                            return Err(reason);
                        }
                        match graph {
                            Ok(graph) => match graph.to_bytes() {
                                Ok(bytes) => {
                                    collected.graph_bytes =
                                        collected.graph_bytes.saturating_add(bytes.len());
                                    body.graph = Some(collected.graphs.len());
                                    collected.graph_indices.insert(key, collected.graphs.len());
                                    collected.graphs.push(graph);
                                }
                                Err(error) => {
                                    let reason = format!("exact_graph_unavailable: {error}");
                                    graph_failures.insert(key, reason.clone());
                                    let mut entry = identity(&body);
                                    entry["reason"] = json!(reason);
                                    collected.unavailable.push(entry);
                                }
                            },
                            Err(error) => {
                                let reason = format!("exact_graph_unavailable: {error}");
                                graph_failures.insert(key, reason.clone());
                                let mut entry = identity(&body);
                                entry["reason"] = json!(reason);
                                collected.unavailable.push(entry);
                            }
                        }
                    }
                } else if body.analytic.is_none() {
                    let mut entry = identity(&body);
                    entry["reason"] = json!("exact_worker_required_for_non_box_geometry");
                    collected.unavailable.push(entry);
                }
                collected.bodies.push(body);
            }
        }
        Ok(collected)
    }

    /// The indices of the bodies the scope checks, all of them without one. A
    /// scoped occurrence with no visible exact body is listed unavailable.
    fn scoped_body_indices(
        &self,
        collected: &mut CollectedBodies,
        report: &mut Value,
    ) -> BTreeSet<usize> {
        let bodies = &collected.bodies;
        let scoped_indices = self
            .scope
            .map(|scope| {
                bodies
                    .iter()
                    .enumerate()
                    .filter_map(|(index, body)| {
                        scope
                            .occurrence_ids
                            .contains(&body.occurrence.instance_path.root_occurrence())
                            .then_some(index)
                    })
                    .collect::<BTreeSet<_>>()
            })
            .unwrap_or_else(|| (0..bodies.len()).collect());
        if let Some(scope) = self.scope {
            let resolved = scoped_indices
                .iter()
                .map(|index| bodies[*index].occurrence.instance_path.root_occurrence())
                .collect::<BTreeSet<_>>();
            for id in scope.occurrence_ids.difference(&resolved) {
                collected.unavailable.push(json!({
                    "occurrence_id": id.0,
                    "reason": "scoped_occurrence_has_no_visible_exact_body",
                }));
            }
            report["scope"]["resolved_occurrence_count"] = json!(resolved.len());
            report["scope"]["scoped_body_count"] = json!(scoped_indices.len());
        }
        scoped_indices
    }

    /// The broad phase of the exact check: the pairs whose bounds overlap, every
    /// pair `contact_pairs` must measure, and every pair of a body without a
    /// certified bound; and how many pairs the bounds rejected. `Err` is why the
    /// check stops.
    fn broad_phase(
        &self,
        collected: &CollectedBodies,
        scoped_indices: &BTreeSet<usize>,
        contact_pairs: &BTreeSet<(usize, usize)>,
        total_pairs: usize,
        failures: &mut Vec<Value>,
        report: &mut Value,
    ) -> Result<(BTreeSet<(usize, usize)>, usize), Value> {
        let bodies = &collected.bodies;
        let local_bounds =
            bounds::local_bounds(self.snapshot, &collected.graphs, &collected.graph_indices);
        let world_bounds = bodies
            .iter()
            .map(|body| {
                local_bounds.get(body.graph?).copied().flatten()?.world(
                    *body.occurrence.transform.matrix(),
                    self.tolerance.linear_mm(),
                )
            })
            .collect::<Vec<_>>();
        let bounded = world_bounds
            .iter()
            .enumerate()
            .filter_map(|(index, bounds)| bounds.map(|bounds| (index, bounds.coordinates())))
            .collect::<Vec<_>>();
        let bounded_scoped_count = bounded
            .iter()
            .filter(|(index, _)| scoped_indices.contains(index))
            .count();
        let bounded_relevant_pairs = bounded_scoped_count
            * bounded.len().saturating_sub(bounded_scoped_count)
            + bounded_scoped_count * bounded_scoped_count.saturating_sub(1) / 2;
        let bounded_coordinates = bounded
            .iter()
            .map(|(_, coordinates)| *coordinates)
            .collect::<Vec<_>>();
        let never_cancelled = AtomicBool::new(false);
        let spatial_cancelled = self
            .cancellation
            .map_or(&never_cancelled, |cancelled| &**cancelled);
        let spatial_pairs = if self.scope.is_some() {
            let scoped_sources = bounded
                .iter()
                .enumerate()
                .filter_map(|(position, (body_index, _))| {
                    scoped_indices.contains(body_index).then_some(position)
                })
                .collect::<Vec<_>>();
            overlapping_bounds_for_sources_with_cancellation(
                &bounded_coordinates,
                &scoped_sources,
                MAX_SCOPED_COLLISION_CANDIDATES,
                spatial_cancelled,
            )
        } else {
            overlapping_bounds_pairs(&bounded_coordinates)
        };
        let mut spatial_complete = true;
        let mut candidates = match spatial_pairs {
            Ok((candidate_pairs, _)) => candidate_pairs
                .into_iter()
                .map(|(left, right)| (bounded[left].0, bounded[right].0))
                .collect::<BTreeSet<_>>(),
            Err(error) if self.scope.is_some() => {
                spatial_complete = false;
                failures.push(json!({
                    "reason": if error == SpatialQueryError::CandidateLimitExceeded {
                        "collision_candidate_resource_limit"
                    } else {
                        "collision_spatial_index_failed"
                    },
                    "detail": format!("{error:?}"),
                    "limit": MAX_SCOPED_COLLISION_CANDIDATES,
                }));
                BTreeSet::new()
            }
            Err(_) => (0..bodies.len())
                .flat_map(|left| (left + 1..bodies.len()).map(move |right| (left, right)))
                .collect(),
        };
        if let Some(reason) = self.interrupted() {
            return Err(reason);
        }
        candidates.extend(contact_pairs.iter().copied());
        let unbounded = world_bounds
            .iter()
            .enumerate()
            .filter_map(|(index, bounds)| bounds.is_none().then_some(index))
            .collect::<Vec<_>>();
        let broad_rejected;
        if self.scope.is_none() {
            // An uncertifiable bound can reject nothing in full-model mode.
            for &unbounded in &unbounded {
                candidates.extend((0..bodies.len()).filter_map(|other| {
                    (other != unbounded).then_some((unbounded.min(other), unbounded.max(other)))
                }));
            }
            broad_rejected = total_pairs.saturating_sub(candidates.len());
        } else {
            broad_rejected = if spatial_complete {
                bounded_relevant_pairs.saturating_sub(candidates.len())
            } else {
                0
            };
            // An uncertifiable bound (e.g. a revolved solid) can reject nothing:
            // pair it with every body it is relevant to, like full-model mode.
            for &unbounded in &unbounded {
                let partners: Vec<usize> = if scoped_indices.contains(&unbounded) {
                    (0..bodies.len()).collect()
                } else {
                    scoped_indices.iter().copied().collect()
                };
                candidates.extend(partners.into_iter().filter_map(|other| {
                    (other != unbounded).then_some((unbounded.min(other), unbounded.max(other)))
                }));
            }
            let boundary_occurrences = candidates
                .iter()
                .flat_map(|(left, right)| [*left, *right])
                .filter(|index| !scoped_indices.contains(index))
                .map(|index| bodies[index].occurrence.instance_path.clone())
                .collect::<BTreeSet<_>>();
            report["scope"]["boundary_occurrence_count"] = json!(boundary_occurrences.len());
            report["scope"]["candidate_coverage_complete"] = json!(spatial_complete);
            report["scope"]["indexed_body_count"] = json!(bounded.len());
        }
        Ok((candidates, broad_rejected))
    }
}

/// The bought parts' STEP sources the exact graphs import, from `container`.
fn imported_sources(
    container: &ContainerData,
    graphs: &[ExactBRepGraph],
) -> Result<ketchup_model::persistence::Blobs, CollisionSourceError> {
    let mut sources = BTreeMap::new();
    for graph in graphs {
        for node in &graph.nodes {
            if let ExactBRepOperation::ImportedExact {
                source_sha256,
                source_byte_len,
                ..
            } = &node.operation
            {
                let hash = source_sha256
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect::<String>();
                if sources.contains_key(&hash) {
                    continue;
                }
                let source = container
                    .blobs()
                    .get(&hash)
                    .ok_or(CollisionSourceError::MissingBlob)?;
                if source.len() as u64 != *source_byte_len
                    || ketchup_model::graph::sha256_bytes(source) != *source_sha256
                {
                    return Err(CollisionSourceError::InvalidBlob);
                }
                sources.insert(hash, std::sync::Arc::clone(source));
            }
        }
    }
    Ok(sources)
}

/// Every visible solid must pass native validation, even with no neighbors.
/// These self-queries never contribute issues or checked pair counts; solids
/// that get a worker pair drop theirs.
fn self_queries(
    bodies: &[Body],
    scoped_indices: &BTreeSet<usize>,
) -> Vec<(usize, usize, ExactPairCandidate)> {
    let mut pairs = Vec::new();
    for (index, body) in bodies.iter().enumerate() {
        if !scoped_indices.contains(&index) {
            continue;
        }
        if let Some(graph) = body.graph {
            pairs.push((
                index,
                index,
                ExactPairCandidate {
                    left_graph: graph,
                    right_graph: graph,
                    left_transform: *body.occurrence.transform.matrix(),
                    right_transform: *body.occurrence.transform.matrix(),
                    let_in: None,
                },
            ));
        }
    }
    pairs
}

/// The check without the exact worker: every pair of analytic boxes.
fn analytic_pass(
    bodies: &[Body],
    tolerance: TolerancePolicy,
    checked: &mut usize,
    checked_bodies: &mut BTreeSet<usize>,
    issues: &mut Vec<Value>,
    failures: &mut Vec<Value>,
) {
    for (index, body) in bodies.iter().enumerate() {
        if body.analytic.is_some() {
            checked_bodies.insert(index);
        }
    }
    for left in 0..bodies.len() {
        for right in left + 1..bodies.len() {
            if let (Some(l), Some(r)) = (&bodies[left].analytic, &bodies[right].analytic) {
                match general_body_narrow_phase(l, r, tolerance) {
                Ok(result) => { *checked += 1; if result.signed_separation_mm < -CONTACT_FIT_MM.max(tolerance.linear_mm()) {
                    issues.push(issue(&bodies[left], &bodies[right], json!({"method": "canonical_box_analytic", "signed_separation_mm": result.signed_separation_mm})));
                } },
                Err(error) => failures.push(json!({"left": identity(&bodies[left]), "right": identity(&bodies[right]), "reason": format!("{error:?}")})),
            }
            }
        }
    }
}

impl ExactTally<'_> {
    /// The narrow phase before the worker: separated hulls prove no contact;
    /// touching hulls prove contact only for faces no cut reaches. Cuts may
    /// remove the entire bearing face, so the other `candidates` go to OCCT
    /// through `pairs`. Returns how many pairs the hulls decided.
    fn decide_by_hulls(
        &mut self,
        candidates: BTreeSet<(usize, usize)>,
        contact_pairs: &BTreeSet<(usize, usize)>,
        graphs: &[ExactBRepGraph],
        exact_gaps: bool,
        pairs: &mut Vec<(usize, usize, ExactPairCandidate)>,
    ) -> usize {
        let bodies = self.bodies;
        let graph_block = MAX_EXACT_PAIR_GRAPHS / 2;
        let mut candidates = candidates.into_iter().collect::<Vec<_>>();
        candidates
            .sort_by_key(|(left, right)| (left / graph_block, right / graph_block, *left, *right));
        let world_hulls = collision_hulls(graphs, bodies);
        let mut hull_decided = 0usize;
        for (left, right) in candidates {
            let (Some(l), Some(r)) = (bodies[left].graph, bodies[right].graph) else {
                continue;
            };
            if !contact_pairs.contains(&(left, right))
                && let (Some(a), Some(b)) = (&world_hulls[left], &world_hulls[right])
            {
                let decided = pieces::measure(a, b, self.tolerance.linear_mm(), exact_gaps);
                if let Some((patches, distance_mm)) = decided {
                    *self.checked += 1;
                    hull_decided += 1;
                    if let Some(areas) = self.areas.as_deref_mut() {
                        add_contact_area(areas, bodies, left, right, &patches);
                    }
                    add_pair_fact(
                        self.facts.as_deref_mut(),
                        bodies,
                        (left, right),
                        ExactPair {
                            common_volume_mm3: 0.0,
                            common_thickness_mm: 0.0,
                            contact_area_mm2: patches.iter().map(|patch| patch.area_mm2).sum(),
                            distance_mm,
                        },
                        self.tolerance,
                    );
                    continue;
                }
            }
            pairs.push((
                left,
                right,
                ExactPairCandidate {
                    left_graph: l,
                    right_graph: r,
                    left_transform: *bodies[left].occurrence.transform.matrix(),
                    right_transform: *bodies[right].occurrence.transform.matrix(),
                    let_in: None,
                },
            ));
        }
        hull_decided
    }
}

fn collision_report(
    snapshot: &Snapshot,
    selection: &AssistantValidationSelection,
    worker: Option<(&ContainerData, Option<PathBuf>, Duration)>,
    scope: Option<&CollisionScope>,
    cancellation: Option<Arc<AtomicBool>>,
    mut gravity_contacts: Option<&mut ExactGravityContacts>,
    pair_facts: Option<&mut ExactPairFacts>,
) -> Value {
    let started = Instant::now();
    let timeout = worker.as_ref().map(|(_, _, timeout)| *timeout);
    let collect_gravity_contacts = worker.is_some()
        && gravity_contacts.is_some()
        && selection.requested.contains("gravity_support");
    let mut group_facts = ExactPairFacts::new();
    // Gravity reads the measured joint pairs to know which joints hold.
    let (exact_gaps, mut pair_facts) = if selection.requested.contains("group_connectivity")
        || (pair_facts.is_none() && collect_gravity_contacts)
    {
        (false, Some(&mut group_facts))
    } else {
        (pair_facts.is_some(), pair_facts)
    };
    let tolerance = snapshot.tolerance();
    let mut report = skipped_report(snapshot, worker.is_some());
    if !selection.is_valid()
        || (!selection.requested.contains("collision")
            && !collect_gravity_contacts
            && !selection.requested.contains("group_connectivity"))
    {
        return report;
    }
    if let Some(reason) = interrupted(cancellation.as_ref(), scope.is_some(), None, started) {
        return not_evaluated(report, reason);
    }
    if let Some(reason) = scope.and_then(|scope| bind_requested_scope(snapshot, scope, &mut report))
    {
        return not_evaluated(report, reason);
    }
    let Some(visible) = visible_scene(snapshot, scope, &mut report) else {
        return report;
    };
    // A whole model past the small-scene limit (1800 parts) is checked by the
    // spatially indexed scoped pass with every visible occurrence in scope.
    let whole_model_scope = (scope.is_none() && visible.len() > MAX_COLLISION_BODIES).then(|| {
        report["scope"] = json!({
            "mode": "whole_visible_model",
            "requested_occurrence_count": visible.len(),
            "snapshot_bound": true,
        });
        CollisionScope::bind(
            snapshot,
            visible
                .iter()
                .map(|occurrence| occurrence.instance_path.root_occurrence()),
        )
    });
    let run = ReportRun {
        snapshot,
        scope: scope.or(whole_model_scope.as_ref()),
        cancellation: cancellation.as_ref(),
        timeout,
        started,
        tolerance,
    };
    let scope = run.scope;
    if let Some(reason) = run.interrupted() {
        return not_evaluated(report, reason);
    }
    let exact_preparation = match ExactSnapshotPreparation::new(snapshot) {
        Ok(preparation) => preparation,
        Err(error) => {
            return not_evaluated(
                report,
                json!({
                    "reason": "invalid_exact_dependency_graph",
                    "detail": format!("{error:?}"),
                }),
            );
        }
    };
    if let Some(reason) = run.interrupted() {
        return not_evaluated(report, reason);
    }
    report["visible_occurrence_count"] = json!(visible.len());
    let mut collected = match run.collect_bodies(&visible, &exact_preparation) {
        Ok(collected) => collected,
        Err(reason) => return not_evaluated(report, reason),
    };
    let scoped_indices = run.scoped_body_indices(&mut collected, &mut report);
    let bodies = &collected.bodies;
    let scoped_body_count = scoped_indices.len();
    let total_pairs = if scope.is_some() {
        scoped_body_count * bodies.len().saturating_sub(scoped_body_count)
            + scoped_body_count * scoped_body_count.saturating_sub(1) / 2
    } else {
        bodies.len() * bodies.len().saturating_sub(1) / 2
    };
    let mut issues = Vec::new();
    let mut failures = Vec::new();
    let mut exact_contact_areas = ContactAreas::new();
    let mut checked = 0;
    let mut broad_rejected = 0;
    let mut checked_bodies = BTreeSet::new();
    if let Some((container, worker_path, timeout)) = worker {
        if let Some(reason) = run.interrupted() {
            return not_evaluated(report, reason);
        }
        let sources = imported_sources(container, &collected.graphs);
        let mut pairs = self_queries(bodies, &scoped_indices);
        let contact_pairs = required_pairs(snapshot, selection, bodies, &scoped_indices, scope);
        let broad_phase = run.broad_phase(
            &collected,
            &scoped_indices,
            &contact_pairs,
            total_pairs,
            &mut failures,
            &mut report,
        );
        let candidates = match broad_phase {
            Ok((candidates, rejected)) => {
                broad_rejected = rejected;
                candidates
            }
            Err(reason) => return not_evaluated(report, reason),
        };
        checked = broad_rejected;
        let mut tally = ExactTally {
            bodies,
            scoped: &scoped_indices,
            tolerance,
            cancelled: cancellation.as_deref(),
            deadline: (started, timeout),
            failures: &mut failures,
            checked: &mut checked,
            checked_bodies: &mut checked_bodies,
            issues: &mut issues,
            areas: collect_gravity_contacts.then_some(&mut exact_contact_areas),
            facts: pair_facts.as_deref_mut(),
        };
        let hull_decided = tally.decide_by_hulls(
            candidates,
            &contact_pairs,
            &collected.graphs,
            exact_gaps,
            &mut pairs,
        );
        report["hull_decided_pair_count"] = json!(hull_decided);
        let path = crate::evaluation::exact_worker_or_installed(worker_path);
        match sources {
            Err(error) => tally.failures.push(json!({"reason": error.code()})),
            Ok(_) if pairs.is_empty() => {}
            Ok(sources) => tally.ask_worker(path, pairs, collected.graphs, sources),
        }
    } else {
        analytic_pass(
            bodies,
            tolerance,
            &mut checked,
            &mut checked_bodies,
            &mut issues,
            &mut failures,
        );
    }
    if !collected.unavailable.is_empty() {
        failures.push(json!({"reason": "incomplete_exact_geometry_coverage"}));
    }
    if checked != total_pairs || checked_bodies.len() != scoped_body_count {
        failures.push(json!({"reason": "incomplete_exact_pair_coverage",
            "unchecked_pair_count": total_pairs.saturating_sub(checked),
            "unchecked_scoped_body_count": scoped_body_count.saturating_sub(checked_bodies.len())}));
    }
    if collect_gravity_contacts && let Some(output) = gravity_contacts.take() {
        output.collect(exact_contact_areas, &mut failures);
        if let Some(facts) = pair_facts.as_deref() {
            output.joined = crate::contact_joints::verified(snapshot, facts);
        }
    }
    let checked_occurrences = checked_bodies
        .iter()
        .map(|i| &bodies[*i].occurrence.instance_path)
        .collect::<BTreeSet<_>>()
        .len();
    report["state"] = json!(if !issues.is_empty() {
        "failed"
    } else if failures.is_empty() {
        "passed"
    } else {
        "not_evaluated"
    });
    report["complete"] = json!(failures.is_empty());
    report["checked_occurrence_count"] = json!(checked_occurrences);
    report["checked_body_count"] = json!(checked_bodies.len());
    report["total_body_count"] = json!(if scope.is_some() {
        scoped_body_count
    } else {
        bodies.len()
    });
    report["model_body_count"] = json!(bodies.len());
    report["graph_bytes"] = json!(collected.graph_bytes);
    report["checked_pair_count"] = json!(checked);
    report["broad_phase_rejected_pair_count"] = json!(broad_rejected);
    report["narrow_phase_pair_count"] = json!(checked - broad_rejected);
    report["total_pair_count"] = json!(total_pairs);
    report["issue_count"] = json!(issues.len());
    report["issues"] = json!(issues);
    report["not_evaluated"] = json!(failures);
    report["unavailable_occurrences"] = json!(collected.unavailable);
    crate::group_connectivity::finish_collision(report, snapshot, selection, pair_facts.as_deref())
}

#[cfg(test)]
#[path = "../../ketchup-model/tests/support/integration_support.rs"]
mod integration_support;

#[cfg(test)]
mod tests {
    use super::*;

    thread_local! {
        /// Sends every solid's self-query again, as before #2574.
        pub(super) static KEEP_PAIRED_SELF_QUERIES: std::cell::Cell<bool> =
            const { std::cell::Cell::new(false) };
        /// Occurrence names whose every worker answer, self-query included,
        /// fails as a pair OCCT could not measure.
        static REJECTED_SOLIDS: std::cell::RefCell<Vec<&'static str>> =
            const { std::cell::RefCell::new(Vec::new()) };
        /// The first pass of a check the worker failed takes all its time.
        pub(super) static SPEND_TIME_BEFORE_RETRY: std::cell::Cell<bool> =
            const { std::cell::Cell::new(false) };
    }

    pub(super) fn rejected_by_test(
        bodies: &[Body],
        entries: Vec<(usize, usize, ExactPairAnswer)>,
    ) -> Vec<(usize, usize, ExactPairAnswer)> {
        REJECTED_SOLIDS.with_borrow(|names| {
            let rejected =
                |index: usize| names.contains(&bodies[index].occurrence.occurrence_name.as_str());
            entries
                .into_iter()
                .map(|(left, right, answer)| {
                    if rejected(left) || rejected(right) {
                        (
                            left,
                            right,
                            Err(WorkerError::Transport("rejected by test".into())),
                        )
                    } else {
                        (left, right, answer)
                    }
                })
                .collect()
        })
    }

    /// #2574: a solid in a worker pair drops its self-query; the report and the
    /// pair facts stay what the self-query of every solid gave, also when the
    /// worker rejects a paired solid and a solid without neighbours.
    #[test]
    fn dropping_self_queries_of_paired_solids_leaves_report_and_pair_facts_identical() {
        let _turn = super::integration_support::file_turn();
        let source = "box('under', (100, 100, 18))
drilled = box('drilled', (100, 100, 18), at=(0, 0, 18))
hole(drilled, 'z+', at=(50, 50), diameter=8, depth=8)
box('lid', (100, 100, 18), at=(0, 0, 36))
bored = box('bored', (100, 100, 18), at=(0, 300, 0))
hole(bored, 'z+', at=(50, 50), diameter=8, depth=18, through=True)
box('beside', (100, 100, 18), at=(100, 300, 0))
box('alone', (50, 50, 18), at=(1000, 1000, 0))";
        let mut session = crate::DocumentSession::new(crate::SessionSettings::default());
        let program = ketchup_model::document::RuleProgramSource {
            variants: Default::default(),
            file_name: "self-query.star".into(),
            source: source.into(),
            overrides: BTreeMap::new(),
        };
        let snapshot = session.apply_rule_program(program, false).unwrap().snapshot;
        let container = ContainerData::default();
        let check = |keep: bool| {
            KEEP_PAIRED_SELF_QUERIES.set(keep);
            let mut facts = ExactPairFacts::new();
            let report = collision_report(
                &snapshot,
                &AssistantValidationSelection::only(&["collision"]),
                Some((&container, None, Duration::from_secs(120))),
                None,
                None,
                None,
                Some(&mut facts),
            );
            KEEP_PAIRED_SELF_QUERIES.set(false);
            (report, facts)
        };
        let (before, before_facts) = check(true);
        let (after, after_facts) = check(false);
        assert_eq!(before["complete"], true, "{before:#}");
        assert_eq!(before["checked_body_count"], 6, "{before:#}");
        assert!(!before_facts.is_empty());
        assert_eq!(after, before);
        assert_eq!(after_facts, before_facts);

        REJECTED_SOLIDS.set(vec!["drilled", "alone"]);
        let (before, before_facts) = check(true);
        let (after, after_facts) = check(false);
        REJECTED_SOLIDS.set(Vec::new());
        let failed = |report: &Value, left: &str, right: &str| {
            report["not_evaluated"]
                .as_array()
                .unwrap()
                .iter()
                .any(|failure| {
                    failure["reason"] == "exact_pair_failed"
                        && failure["left"]["name"] == left
                        && failure["right"]["name"] == right
                })
        };
        // 'drilled' is rejected in its self-query and in its exact pair with 'lid'.
        assert!(failed(&before, "drilled", "drilled"), "{before:#}");
        assert!(failed(&before, "drilled", "lid") || failed(&before, "lid", "drilled"));
        assert!(failed(&before, "alone", "alone"), "{before:#}");
        assert_eq!(after, before);
        assert_eq!(after_facts, before_facts);
    }

    /// Review 2026-10-29 EX-63: a check the worker failed is asked again, by
    /// the same deadline. When the first pass took all of it, the report still
    /// names the pairs that failed and says the second pass ran out of time,
    /// where it said only that the check ran out of time.
    #[test]
    fn a_failed_check_asked_again_out_of_time_still_names_what_failed() {
        let _turn = super::integration_support::file_turn();
        let mut session = crate::DocumentSession::new(crate::SessionSettings::default());
        let program = ketchup_model::document::RuleProgramSource {
            variants: Default::default(),
            file_name: "retry.star".into(),
            source: "drilled = box('drilled', (100, 100, 18))
hole(drilled, 'z+', at=(50, 50), diameter=8, depth=8)
box('lid', (100, 100, 18), at=(0, 0, 18))
box('alone', (50, 50, 18), at=(1000, 1000, 0))"
                .into(),
            overrides: BTreeMap::new(),
        };
        let snapshot = session.apply_rule_program(program, false).unwrap().snapshot;
        let container = ContainerData::default();
        REJECTED_SOLIDS.set(vec!["drilled", "alone"]);
        SPEND_TIME_BEFORE_RETRY.set(true);
        let report = collision_report(
            &snapshot,
            &AssistantValidationSelection::only(&["collision"]),
            Some((&container, None, Duration::from_secs(120))),
            None,
            None,
            None,
            None,
        );
        SPEND_TIME_BEFORE_RETRY.set(false);
        REJECTED_SOLIDS.set(Vec::new());
        let reasons = report["not_evaluated"].as_array().unwrap();
        let failed = |left: &str, right: &str| {
            reasons.iter().any(|failure| {
                failure["reason"] == "exact_pair_failed"
                    && failure["left"]["name"] == left
                    && failure["right"]["name"] == right
            })
        };
        // 'drilled' lies under 'lid', so its self-query is left to the second pass.
        assert!(
            failed("drilled", "lid") || failed("lid", "drilled"),
            "{report:#}"
        );
        assert!(!failed("drilled", "drilled"), "{report:#}");
        assert!(failed("alone", "alone"), "{report:#}");
        assert!(
            reasons
                .iter()
                .any(|failure| failure["reason"] == "exact_collision_timeout"),
            "{report:#}"
        );
        assert_eq!(report["complete"], false, "{report:#}");
    }

    #[test]
    fn lost_parallel_receiver_cancels_workers_and_joins() {
        let _turn = super::integration_support::file_turn();
        let path = crate::evaluation::exact_worker_candidates()
            .into_iter()
            .find(|path| path.is_file())
            .expect("native exact worker required");
        let mut session = crate::DocumentSession::new(crate::SessionSettings::default());
        let applied = session.apply_rule_program(
            ketchup_model::document::RuleProgramSource { variants: Default::default(),
                file_name: "cancel.star".into(),
                source: "for i in range(20):\n    p=box('part '+str(i),(100,100,18),at=(i*200,0,0))\n    for j in range(32):\n        hole(p,'z+',at=(10+(j%8)*10,10+(j//8)*20),diameter=4,depth=8)\n".into(),
                overrides: BTreeMap::new(),
            }, false).unwrap();
        let mut graphs: Vec<_> = applied
            .snapshot
            .occurrences()
            .map(|occurrence| {
                let definition = applied
                    .snapshot
                    .definition(occurrence.definition_id())
                    .unwrap();
                ExactBRepGraph::from_snapshot(
                    &applied.snapshot,
                    definition.id(),
                    *definition.feature_ids().last().unwrap(),
                )
                .unwrap()
            })
            .collect();
        assert_eq!(graphs.len(), 20);
        // Fail the first range before native loading; the other has real drilled bodies to build.
        graphs[0].graph_digest = "invalid graph identity".into();
        let pairs: Vec<_> = (0..graphs.len())
            .map(|index| {
                (
                    index,
                    index,
                    ExactPairCandidate {
                        left_graph: index,
                        right_graph: index,
                        left_transform: *ketchup_model::document::Transform::identity().matrix(),
                        right_transform: *ketchup_model::document::Transform::identity().matrix(),
                        let_in: None,
                    },
                )
            })
            .collect();
        let cancelled = Arc::new(AtomicBool::new(false));
        let worker_cancelled = cancelled.clone();
        let (tx, rx) = mpsc::channel();
        drop(rx);
        let (finished, done) = mpsc::channel();
        let coordinator = std::thread::spawn(move || {
            send_exact_pair_batches(
                Some(&path),
                &pairs,
                &graphs,
                &BTreeMap::new(),
                0.01,
                &worker_cancelled,
                &tx,
            );
            finished.send(()).unwrap();
        });
        done.recv_timeout(Duration::from_secs(15))
            .expect("cancelled workers must terminate and join");
        coordinator.join().unwrap();
        assert!(cancelled.load(Ordering::Acquire));
        assert_eq!(
            session.snapshot().scene_query(),
            applied.snapshot.scene_query()
        );
    }

    #[test]
    fn hulls_decide_apart_and_bearing_pairs_and_leave_a_face_a_hole_reaches_exact() {
        let source = "box('under', (100, 100, 18))
drilled = box('drilled', (100, 100, 18), at=(0, 0, 18))
hole(drilled, 'z+', at=(50, 50), diameter=8, depth=8)
box('lid', (100, 100, 18), at=(0, 0, 36))
bored = box('bored', (100, 100, 18), at=(0, 300, 0))
hole(bored, 'z+', at=(50, 50), diameter=8, depth=18, through=True)
box('beside', (100, 100, 18), at=(100, 300, 0))";
        let mut session = crate::DocumentSession::new(crate::SessionSettings::default());
        let program = ketchup_model::document::RuleProgramSource {
            variants: Default::default(),
            file_name: "hulls.star".into(),
            source: source.into(),
            overrides: BTreeMap::new(),
        };
        let snapshot = session.apply_rule_program(program, false).unwrap().snapshot;
        let hulls: BTreeMap<_, _> = (snapshot.scene_query().into_iter())
            .map(|part| {
                let definition = snapshot.definition(part.definition_id).unwrap();
                let feature = *definition.feature_ids().last().unwrap();
                let graph = ExactBRepGraph::from_snapshot(&snapshot, definition.id(), feature);
                let hull = pieces::local_pieces(&graph.ok()?)?.world(part.transform)?;
                Some((
                    crate::rule_program_part_name(&snapshot, &part.instance_path)?,
                    hull,
                ))
            })
            .collect::<Option<_>>()
            .unwrap();
        // Pair, gap read, contact area and distance (`None` asks OCCT): a hole
        // reaching the bearing face (blind: top; through: top and bottom) asks.
        let tolerance = snapshot.tolerance().linear_mm();
        for (a, b, gap, answer) in [
            ("drilled", "bored", false, Some((0.0, None))),
            ("drilled", "bored", true, None),
            ("drilled", "under", true, Some((10_000.0, Some(0.0)))),
            ("drilled", "lid", true, None),
            ("lid", "drilled", true, None),
            ("bored", "beside", true, Some((1_800.0, Some(0.0)))),
        ] {
            let measured = pieces::measure(&hulls[a], &hulls[b], tolerance, gap);
            let area = |p: Vec<ContactPatch>| p.iter().map(|p| p.area_mm2).sum::<f64>().round();
            assert_eq!(measured.map(|(p, gap)| (area(p), gap)), answer, "{a} / {b}");
        }
    }

    /// Review 2026-10-26 EX-40: a worker running beside others stopped at its share of
    /// the memory failed the whole check, which one worker alone with the whole budget
    /// passed. What it left, and the ranges no worker was left to take, are asked again;
    /// the stop itself is not passed on.
    #[test]
    fn pairs_a_worker_left_at_its_memory_share_are_asked_again_alone() {
        let ranges: [&[u8]; 3] = [&[0, 1, 2], &[3, 4], &[5]];
        let answer = |pair: usize| Ok(vec![(pair, pair, Err(WorkerError::Cancelled))]);
        let receivers = (0..ranges.len())
            .map(|range| {
                let (sender, receiver) = mpsc::channel();
                match range {
                    0 => {
                        sender.send(answer(0)).unwrap();
                        sender
                            .send(Err(ExactPairFailure::Batch {
                                cause: WorkerError::MemoryLimit { bytes: 1 << 30 },
                            }))
                            .unwrap();
                    }
                    1 => {} // Every worker had stopped before it.
                    _ => sender.send(answer(5)).unwrap(),
                }
                receiver
            })
            .collect();
        let (tx, rx) = mpsc::channel();
        let retry = forward_ranges(&ranges, receivers, &tx, &AtomicBool::new(false));
        assert_eq!(retry, [&[1u8, 2][..], &[3, 4][..]]);
        drop(tx);
        let forwarded = rx.iter().collect::<Vec<_>>();
        assert_eq!(forwarded.len(), 2, "{forwarded:?}");
        assert!(forwarded.iter().all(Result::is_ok), "{forwarded:?}");
    }

    /// Review 2026-10-24 EX-24: a check spread over idle workers took them one by one as
    /// its ranges started. Idle workers whose memory share did not fit were counted all
    /// the same, so the first range started a new worker and the others found none.
    /// Its own module, so its turn keeps the other pool tests from filling or
    /// draining the idle pool while it counts it.
    mod idle_pool {
        use super::*;

        #[test]
        fn a_check_spread_over_idle_workers_takes_them_before_it_starts_and_starts_none() {
            let _turn = crate::collision::integration_support::file_turn();
            let path = crate::evaluation::exact_worker_candidates()
                .into_iter()
                .find(|path| path.is_file())
                .expect("native exact worker required");
            let (most, _) = pair_worker_count(usize::MAX, 0, 0);
            if most < 2 {
                return; // This machine's budget runs exact workers one at a time.
            }
            let pairs = most * PAIRS_PER_IDLE_WORKER;
            let cancelled = AtomicBool::new(false);
            let idle = |share: usize| {
                crate::worker_pool::clear_idle();
                let workers: Vec<_> = (0..most)
                    .map(|_| {
                        crate::worker_pool::checkout_sharing(Some(&path), share, &cancelled)
                            .unwrap()
                    })
                    .collect();
                for worker in workers {
                    worker.release();
                }
            };
            // Idle workers of the share this check gives each: it takes all of them.
            idle(most);
            match pair_workers(Some(&path), 1, pairs) {
                PairWorkers::Parallel { workers, idle } => {
                    assert_eq!((workers, idle.len()), (most, most));
                    for worker in idle {
                        worker.release();
                    }
                }
                PairWorkers::Serial => panic!("{most} idle workers were not used"),
            }
            // Idle workers of the whole budget cannot be its share: the check runs on one.
            idle(1);
            assert!(matches!(
                pair_workers(Some(&path), 1, pairs),
                PairWorkers::Serial
            ));
            assert_eq!(crate::worker_pool::idle_count(), most);
            crate::worker_pool::clear_idle();
        }
    }

    #[test]
    fn every_worker_a_pair_check_can_start_stays_warm_for_the_next_check() {
        let _turn = super::integration_support::file_turn();
        let path = crate::evaluation::exact_worker_candidates()
            .into_iter()
            .find(|path| path.is_file())
            .expect("native exact worker required");
        let (most, _) = pair_worker_count(usize::MAX, 0, 0);
        let cancelled = AtomicBool::new(false);
        let workers: Vec<_> = (0..most)
            .map(|_| crate::worker_pool::checkout(Some(&path), &cancelled).unwrap())
            .collect();
        for worker in workers {
            worker.release();
        }
        assert_eq!(crate::worker_pool::idle_count(), most);
    }

    /// Review 2026-10-24 EX-20: each of the up to twelve workers a pair check runs side
    /// by side could commit half the computer's memory.
    #[test]
    fn the_workers_of_one_pair_check_share_one_workers_memory() {
        let _turn = super::integration_support::file_turn();
        let path = crate::evaluation::exact_worker_candidates()
            .into_iter()
            .find(|path| path.is_file())
            .expect("native exact worker required");
        let budget = ketchup_scheduler::exact_worker_memory_bytes();
        let (most, _) = pair_worker_count(usize::MAX, 0, 0);
        let cancelled = AtomicBool::new(false);
        let workers: Vec<_> = (0..most)
            .map(|_| crate::worker_pool::checkout_sharing(Some(&path), most, &cancelled).unwrap())
            .collect();
        let committed: usize = workers.iter().map(|worker| worker.memory_limit()).sum();
        assert!(
            committed <= budget,
            "{most} workers may commit {committed} of {budget}"
        );
        for worker in workers {
            worker.release();
        }
        // They stay warm for the next check of as many, and a request of one worker
        // gets the whole budget instead of one of their shares.
        let again = crate::worker_pool::checkout_idle(Some(&path), most).unwrap();
        assert!(again.memory_limit() <= budget / most);
        again.release();
        let alone = crate::worker_pool::checkout(Some(&path), &cancelled).unwrap();
        assert_eq!(alone.memory_limit(), budget);
    }

    /// Spread over idle workers, a motion batch comes back in several range
    /// batches in locality order; every pose still gets its own answer.
    #[test]
    fn a_motion_check_spread_over_idle_workers_answers_every_pose() {
        use ketchup_model::assembly_joint::{AssemblyJointAxis, AssemblyJointKind};
        let _turn = super::integration_support::file_turn();
        let path = crate::evaluation::exact_worker_candidates()
            .into_iter()
            .find(|path| path.is_file())
            .expect("native exact worker required");
        let (most, _) = pair_worker_count(usize::MAX, 0, 0);
        let cancelled = AtomicBool::new(false);
        let workers: Vec<_> = (0..most)
            .map(|_| crate::worker_pool::checkout(Some(&path), &cancelled).unwrap())
            .collect();
        for worker in workers {
            worker.release();
        }
        let mut session = crate::DocumentSession::new(crate::SessionSettings::default());
        let applied = session
            .apply_rule_program(
                ketchup_model::document::RuleProgramSource {
                    variants: Default::default(),
                    file_name: "motion.star".into(),
                    source: "box('moving',(2,2,2))\nbox('obstacle',(30,2,2),at=(0,2,0))".into(),
                    overrides: BTreeMap::new(),
                },
                false,
            )
            .unwrap();
        let snapshot = &applied.snapshot;
        let body = |name: &str| {
            let occurrence = snapshot
                .scene_query()
                .into_iter()
                .find(|p| {
                    crate::rule_program_part_name(snapshot, &p.instance_path).as_deref()
                        == Some(name)
                })
                .unwrap();
            let definition = snapshot.definition(occurrence.definition_id).unwrap();
            let graph = ExactBRepGraph::from_snapshot(
                snapshot,
                definition.id(),
                *definition.feature_ids().last().unwrap(),
            )
            .unwrap();
            (graph, occurrence.transform)
        };
        let (moving, zero_transform) = body("moving");
        let (obstacle, obstacle_transform) = body("obstacle");
        let pair = ExactMotionPair {
            moving,
            obstacle,
            zero_transform,
            obstacle_transform,
            motion: AssemblyJointKind::Prismatic {
                axis: AssemblyJointAxis::new([1., 0., 0.], [0.; 3]),
                limits: None,
                position_mm: 0.,
            },
            from: 0.,
            to: 20.,
            tolerance_mm: 0.001,
            clearance_mm: 0.0,
            allow_contact: false,
            max_queries: motion::MAX_MOTION_QUERIES,
        };
        let report = exact_motion_pair_with_worker(
            &pair,
            &BTreeMap::new(),
            Some(path),
            Duration::from_secs(60),
            Arc::new(AtomicBool::new(false)),
        );
        assert_eq!(report["checked_pose_count"], 256, "{report}");
        assert_eq!(report["state"], "incomplete", "{report}");
        assert_eq!(
            report["not_evaluated"][0]["reason"], "motion_query_limit",
            "{report}"
        );
    }

    #[test]
    fn pair_failures_report_their_kind_and_keep_the_worker_cause() {
        let spawn = || WorkerError::Spawn("no such file".to_owned());
        let unavailable = ExactPairFailure::WorkerUnavailable(ExactWorkerUnavailable::Checkout {
            cause: spawn(),
        });
        assert_eq!(
            unavailable.evidence(),
            json!({"reason": "exact_worker_unavailable", "cause": spawn().to_string()})
        );
        assert_eq!(
            ExactPairFailure::WorkerUnavailable(ExactWorkerUnavailable::NotFound).evidence(),
            json!({"reason": "exact_worker_unavailable"})
        );
        assert_eq!(
            ExactPairFailure::Batch {
                cause: WorkerError::Cancelled
            }
            .evidence()["reason"],
            "exact_pair_batch_failed"
        );
        assert_eq!(
            ExactPairFailure::Incomplete {
                expected: 3,
                received: 1
            }
            .evidence(),
            json!({"reason": "exact_pair_batch_incomplete", "expected": 3, "received": 1})
        );
    }
}
