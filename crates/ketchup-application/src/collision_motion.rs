//! Continuous rigid-motion clearance, using the same isolated exact pair queries as static checks.
use super::*;
use ketchup_geometry::prismatic::Aabb;
use ketchup_model::assembly_joint::AssemblyJointKind;
use ketchup_model::document::Transform;
use ketchup_model::tolerance::APPROXIMATION;

/// One moving solid against one fixed solid. `zero_transform` places the moving
/// graph in the joint's frame at position zero; the axis is expressed in that frame.
/// Both transforms and the axis must use the same world frame. Other driven joints
/// must be resolved by the caller, not silently treated as this one rigid motion.
pub struct ExactMotionPair {
    pub moving: ExactBRepGraph,
    pub obstacle: ExactBRepGraph,
    pub zero_transform: Transform,
    pub obstacle_transform: Transform,
    pub motion: AssemblyJointKind,
    pub from: f64,
    pub to: f64,
    pub tolerance_mm: f64,
    /// Least distance the solids keep, met within [`CONTACT_FIT_MM`]; 0 asks
    /// only that they stay apart.
    pub clearance_mm: f64,
    /// Permit the existing native contact tolerance only with a whole-interval hull proof.
    pub allow_contact: bool,
    /// Most poses to measure, at most [`MAX_MOTION_QUERIES`].
    pub max_queries: usize,
}

#[derive(Clone, Copy)]
struct Interval {
    from: f64,
    to: f64,
    depth: u32,
}

impl Interval {
    fn midpoint(self) -> f64 {
        self.from * 0.5 + self.to * 0.5
    }
    fn json(self) -> Value {
        json!([self.from, self.to])
    }
}

/// Convex enclosures of the moving solid at position zero and the obstacle.
struct Enclosures {
    moving: Vec<pieces::Piece>,
    obstacle: Vec<pieces::Piece>,
}

pub const MAX_MOTION_QUERIES: usize = 256;
const MAX_MOTION_DEPTH: u32 = 24;
pub(super) const PLANES_METHOD: &str = "separating_planes_over_interval";

impl ExactMotionPair {
    /// The distance every pose has to exceed.
    fn least_mm(&self) -> f64 {
        self.tolerance_mm.max(self.clearance_mm - CONTACT_FIT_MM)
    }

    fn enclosures(&self) -> Option<Enclosures> {
        Some(Enclosures {
            moving: planes::enclosure(&self.moving, self.zero_transform)?,
            obstacle: planes::enclosure(&self.obstacle, self.obstacle_transform)?,
        })
    }

    fn planes_clear(&self, enclosures: &Enclosures, interval: Interval) -> bool {
        planes::clear(
            &enclosures.moving,
            self.motion,
            [interval.from, interval.to],
            &enclosures.obstacle,
            self.least_mm(),
        )
    }

    /// `candidates` measuring only what the solids share besides what they share at `modelled`.
    fn besides(
        &self,
        candidates: &[ExactPairCandidate],
        modelled: f64,
    ) -> Option<Vec<ExactPairCandidate>> {
        let left = self.moving_at(modelled)?;
        let right = self.obstacle_transform;
        let let_in = Some([
            *left.rigid_inverse()?.compose(right).matrix(),
            *right.rigid_inverse()?.compose(left).matrix(),
        ]);
        Some(
            (candidates.iter())
                .map(|candidate| ExactPairCandidate {
                    let_in,
                    ..candidate.clone()
                })
                .collect(),
        )
    }

    /// Where the solids meet, or the gap between them, at `position`.
    fn place_mm(&self, enclosures: &Enclosures, position: f64) -> Option<[[f64; 3]; 2]> {
        let place = self.motion.with_position(position)?.transform_from_zero()?;
        let moving: Vec<_> = (enclosures.moving.iter())
            .map(|piece| piece.placed(place))
            .collect();
        Some(planes::meeting_box(&moving, &enclosures.obstacle))
    }

    fn bounds(&self) -> Option<Aabb> {
        let coordinates = bounds::certified_bounds(&self.moving)?
            .world(*self.zero_transform.matrix(), 0.0)?
            .coordinates();
        Aabb::new(coordinates[0], coordinates[1]).ok()
    }

    /// Where the moving solid is at `position`.
    fn moving_at(&self, position: f64) -> Option<Transform> {
        let travelled = self.motion.with_position(position)?.transform_from_zero()?;
        Some(travelled.compose(self.zero_transform))
    }

    fn candidate(&self, position: f64) -> Option<ExactPairCandidate> {
        Some(ExactPairCandidate {
            left_graph: 0,
            right_graph: 1,
            left_transform: *self.moving_at(position)?.matrix(),
            right_transform: *self.obstacle_transform.matrix(),
            let_in: None,
        })
    }

    /// Whether the moving solid's pieces, swept over the whole interval, at most
    /// touch the obstacle's; None unless the interval is a straight translation.
    fn contact_envelope(&self, interval: Interval) -> Option<bool> {
        if !self.allow_contact || !matches!(self.motion, AssemblyJointKind::Prismatic { .. }) {
            return None;
        }
        let (start, end) = (
            self.candidate(interval.from)?.left_transform,
            self.candidate(interval.to)?.left_transform,
        );
        if [0, 1, 2, 4, 5, 6, 8, 9, 10]
            .iter()
            .any(|&i| start[i] != end[i])
        {
            return None;
        }
        let sweep = [3, 7, 11].map(|i| end[i] - start[i]);
        let moving =
            pieces::local_pieces(&self.moving)?.world(Transform::from_matrix(start).ok()?)?;
        let obstacle = pieces::local_pieces(&self.obstacle)?.world(self.obstacle_transform)?;
        Some(pieces::sweep_clear(
            &moving.pieces,
            sweep,
            &obstacle.pieces,
            self.tolerance_mm,
        ))
    }

    fn travel(&self, bounds: Aabb, interval: Interval) -> Option<f64> {
        let mid = interval.midpoint();
        let left = self
            .motion
            .interval_displacement_bound_mm(bounds, mid, interval.from)?;
        let right = self
            .motion
            .interval_displacement_bound_mm(bounds, mid, interval.to)?;
        Some(left.max(right))
    }
}

/// Read-only clearance over the entire requested interval, not just sampled poses.
/// A positive native common volume proves a collision. An exact distance greater
/// than the conservative travel bound plus tolerance proves a whole interval clear,
/// and so does a plane between convex enclosures at every position of the interval.
/// With a required clearance, a measured pose nearer than it is a violation.
/// Contact requires opt-in and a whole translation swept-hull proof within native
/// tolerance. Unsupported bounds, cancellation and exhausted work remain incomplete.
pub fn exact_motion_pair_with_worker(
    pair: &ExactMotionPair,
    sources: &ketchup_model::persistence::Blobs,
    worker_path: Option<PathBuf>,
    timeout: Duration,
    cancelled: Arc<AtomicBool>,
) -> Value {
    let started = Instant::now();
    let mut report = json!({
        "state": "incomplete", "complete": false,
        "method": "occt_distance_with_interval_displacement_bound",
        "requested_interval": [pair.from, pair.to],
        "required_clearance_mm": pair.clearance_mm,
        "contact_policy": if pair.allow_contact { "native_tolerance_with_translation_swept_hull" } else { "positive_clearance" },
        "position_unit": if matches!(pair.motion, AssemblyJointKind::Prismatic { .. }) { "mm" } else { "degrees" },
        "checked_pose_count": 0, "verified_intervals": [], "unresolved_intervals": [],
        "issues": [], "not_evaluated": [],
        "resource_limits": {"max_queries": pair.max_queries.min(MAX_MOTION_QUERIES), "max_depth": MAX_MOTION_DEPTH}
    });
    if !pair.tolerance_mm.is_finite()
        || pair.tolerance_mm < 0.0
        || !pair.clearance_mm.is_finite()
        || pair.clearance_mm < 0.0
        || pair.candidate(pair.from).is_none()
        || pair.candidate(pair.to).is_none()
    {
        report["not_evaluated"] = json!([{"reason": "invalid_motion_interval_or_tolerance"}]);
        return report;
    }
    let graphs = vec![pair.moving.clone(), pair.obstacle.clone()];
    if let Some(reason) = graph_failure(&graphs) {
        report["not_evaluated"] = json!([reason]);
        return report;
    }
    let worker_path = crate::evaluation::exact_worker_or_installed(worker_path);
    let full = Interval {
        from: pair.from,
        to: pair.to,
        depth: 0,
    };
    // Endpoints are checked explicitly; they can be penetrating even when the midpoint is clear.
    let mut pending = vec![
        full,
        Interval {
            to: pair.from,
            ..full
        },
        Interval {
            from: pair.to,
            ..full
        },
    ];
    let bounds = pair.bounds();
    let enclosures = pair.enclosures();
    let mut checked = 0;
    let mut verified = Vec::new();
    let mut unresolved = Vec::new();
    let mut issues = Vec::new();
    let mut reasons = Vec::new();
    while !pending.is_empty() {
        if cancelled.load(Ordering::Acquire) || started.elapsed() >= timeout {
            reasons.push(json!({"reason": if cancelled.load(Ordering::Acquire) { "motion_cancelled" } else { "motion_timeout" }}));
            unresolved.extend(pending.iter().map(|i| i.json()));
            break;
        }
        let remaining = pair
            .max_queries
            .min(MAX_MOTION_QUERIES)
            .saturating_sub(checked);
        if remaining == 0 {
            reasons.push(json!({"reason": "motion_query_limit"}));
            unresolved.extend(pending.iter().map(|i| i.json()));
            break;
        }
        let batch: Vec<_> = pending.drain(..pending.len().min(remaining)).collect();
        let candidates = (batch.iter())
            .map(|interval| pair.candidate(interval.midpoint()))
            .collect();
        let answers = match pose_answers(
            pair.tolerance_mm,
            candidates,
            &graphs,
            sources,
            &worker_path,
            timeout.saturating_sub(started.elapsed()),
            &cancelled,
        ) {
            Ok(answers) => answers,
            Err(reason) => {
                reasons.push(reason);
                unresolved.extend(batch.iter().chain(&pending).map(|i| i.json()));
                break;
            }
        };
        checked += answers.len();
        for (interval, answer) in batch.into_iter().zip(answers) {
            let answer = match answer {
                Ok(answer) => answer,
                // OCCT could not measure this pose: it stays unresolved, the rest go on.
                Err(cause) => {
                    reasons.push(json!({"reason": "exact_pose_failed",
                        "position": interval.midpoint(), "cause": cause.to_string()}));
                    unresolved.push(interval.json());
                    continue;
                }
            };
            classify_interval(
                pair,
                (bounds, enclosures.as_ref()),
                interval,
                answer,
                &mut verified,
                &mut unresolved,
                &mut issues,
                &mut pending,
            );
        }
        if !issues.is_empty() {
            unresolved.extend(pending.iter().map(|i| i.json()));
            break;
        }
    }
    let complete = unresolved.is_empty() && reasons.is_empty();
    report["state"] = json!(if !issues.is_empty() {
        "failed"
    } else if complete {
        "passed"
    } else {
        "incomplete"
    });
    report["complete"] = json!(complete);
    report["checked_pose_count"] = json!(checked);
    report["verified_intervals"] = json!(verified);
    report["unresolved_intervals"] = json!(unresolved);
    report["issues"] = json!(issues);
    if !complete && reasons.is_empty() {
        reasons.push(json!({"reason": if bounds.is_none() { "uncertified_motion_envelope" } else { "unresolved_motion_intervals" }}));
    }
    report["not_evaluated"] = json!(reasons);
    report
}

/// What the native worker measures of each of `candidates`, one per pose, in their order,
/// or why it did not get through them.
pub(super) fn pose_answers(
    tolerance_mm: f64,
    candidates: Option<Vec<ExactPairCandidate>>,
    graphs: &[ExactBRepGraph],
    sources: &ketchup_model::persistence::Blobs,
    worker_path: &Option<PathBuf>,
    timeout: Duration,
    cancelled: &AtomicBool,
) -> Result<Vec<ExactPairAnswer>, Value> {
    let started = Instant::now();
    // Each pose carries its position: workers may answer ranges of the
    // batch in any order and in several parts.
    let candidates: Vec<_> = (candidates
        .ok_or_else(|| json!({"reason": "invalid_intermediate_motion_pose"}))?
        .into_iter()
        .enumerate())
    .map(|(pose, candidate)| (pose, pose, candidate))
    .collect();
    let mut answers: Vec<_> = candidates.iter().map(|_| None).collect();
    let worker_cancelled = Arc::new(AtomicBool::new(false));
    let receiver = start_pair_batches(
        worker_path.clone(),
        candidates,
        graphs.to_vec(),
        sources.clone(),
        tolerance_mm,
        Arc::clone(&worker_cancelled),
    );
    while answers.iter().any(Option::is_none) {
        let failure = match receive_pair_batch(
            &receiver,
            Some(cancelled),
            &worker_cancelled,
            timeout.saturating_sub(started.elapsed()),
        ) {
            Ok(Ok(entries)) => {
                for (pose, _, answer) in entries {
                    if let Some(slot) = answers.get_mut(pose).filter(|slot| slot.is_none()) {
                        *slot = Some(answer);
                    }
                }
                continue;
            }
            Ok(Err(error)) => error.evidence(),
            Err(error) => {
                json!({"reason": "motion_worker_wait_failed", "cause": error.to_string()})
            }
        };
        worker_cancelled.store(true, Ordering::Release);
        return Err(failure);
    }
    Ok(answers.into_iter().flatten().collect())
}

/// Steps of the travel [`run_into_beyond_modelled`] measures.
const LET_IN_STEPS: u32 = 32;

/// How a pair that shares volume where it is modelled, at `modelled`, meets over the travel.
pub(super) enum LetIn {
    /// It shares none there.
    Not,
    /// At the measured poses, this many, it shared no more than that and nothing elsewhere.
    Kept(usize),
    /// It did: the first such pose on each side of `modelled`, as issues of the pair.
    RunInto(Vec<Value>, usize),
}

/// Hardware let into the moving part shares volume with it as modelled, and less or as
/// much of it as the part moves on. Where that volume grows the part runs deeper into the
/// obstacle (review run 1895); where it shares any besides it, into something else of the
/// obstacle, however much of the first it has left behind (review run 1897).
pub(super) fn run_into_beyond_modelled(
    pair: &ExactMotionPair,
    modelled: f64,
    worker_path: Option<PathBuf>,
    timeout: Duration,
    cancelled: &AtomicBool,
) -> Result<LetIn, Value> {
    let started = Instant::now();
    let step = (pair.to - pair.from) / f64::from(LET_IN_STEPS);
    let travel = (0..=LET_IN_STEPS).map(|i| pair.from + step * f64::from(i));
    let (before, after): (Vec<_>, Vec<_>) = travel
        .filter(|position| *position != modelled)
        .partition(|position| *position < modelled);
    let positions: Vec<_> = std::iter::once(modelled)
        .chain(before.iter().rev().copied())
        .chain(after)
        .collect();
    let worker_path = crate::evaluation::exact_worker_or_installed(worker_path);
    let measured = |candidates: Option<Vec<ExactPairCandidate>>| {
        let answers = pose_answers(
            pair.tolerance_mm,
            candidates,
            &[pair.moving.clone(), pair.obstacle.clone()],
            &BTreeMap::new(),
            &worker_path,
            timeout.saturating_sub(started.elapsed()),
            cancelled,
        )?;
        (positions.iter().zip(answers))
            .map(|(position, answer)| {
                answer.map_err(|cause| {
                    json!({"reason": "exact_pose_failed", "position": position, "cause": cause.to_string()})
                })
            })
            .collect::<Result<Vec<_>, _>>()
    };
    let candidates: Option<Vec<_>> = (positions.iter())
        .map(|position| pair.candidate(*position))
        .collect();
    let besides = (candidates.as_deref()).and_then(|poses| pair.besides(poses, modelled));
    let shared = measured(candidates)?;
    if shared[0].relation != ExactPairRelation::Penetrating {
        return Ok(LetIn::Not);
    }
    let elsewhere = measured(besides)?;
    let as_modelled = shared[0].common_volume_mm3;
    let negligible = APPROXIMATION * as_modelled.max(1.0);
    let poses: Vec<_> = (positions.iter().zip(shared).zip(elsewhere))
        .map(|((position, shared), elsewhere)| (*position, shared, elsewhere.common_volume_mm3))
        .collect();
    let enclosures = pair.enclosures();
    let (before, after) = poses[1..].split_at(before.len());
    let mut issues = Vec::new();
    for side in [before, after] {
        let mut least = as_modelled;
        let met = side.iter().find(|(_, shared, elsewhere)| {
            let grown = shared.common_volume_mm3 > least + negligible;
            least = least.min(shared.common_volume_mm3);
            grown || *elsewhere > negligible
        });
        issues.extend(met.map(|(position, shared, elsewhere)| {
            let mut issue = json!({"kind": "collision", "position": position,
                "where_mm": enclosures.as_ref().and_then(|e| pair.place_mm(e, *position)),
                "common_volume_mm3": shared.common_volume_mm3,
                "common_volume_as_modelled_mm3": as_modelled, "distance_mm": shared.distance_mm});
            if *elsewhere > negligible {
                issue["common_volume_elsewhere_mm3"] = json!(elsewhere);
            }
            issue
        }));
    }
    Ok(if issues.is_empty() {
        LetIn::Kept(poses.len())
    } else {
        LetIn::RunInto(issues, poses.len())
    })
}

fn graph_failure(graphs: &[ExactBRepGraph]) -> Option<Value> {
    graphs.iter().find_map(|graph| {
        graph
            .to_bytes()
            .err()
            .map(|error| json!({"reason": "invalid_exact_graph", "cause": error.to_string()}))
    })
}

#[allow(clippy::too_many_arguments)]
fn classify_interval(
    pair: &ExactMotionPair,
    (bounds, enclosures): (Option<Aabb>, Option<&Enclosures>),
    interval: Interval,
    answer: ExactPairQueryResult,
    verified: &mut Vec<Value>,
    unresolved: &mut Vec<Value>,
    issues: &mut Vec<Value>,
    pending: &mut Vec<Interval>,
) {
    if answer.relation == ExactPairRelation::Penetrating {
        issues.push(json!({"kind": "collision", "position": interval.midpoint(),
            "where_mm": enclosures.and_then(|e| pair.place_mm(e, interval.midpoint())),
            "common_volume_mm3": answer.common_volume_mm3, "distance_mm": answer.distance_mm}));
        // A witness proves failure, not that all other positions were checked.
        unresolved.push(interval.json());
        return;
    }
    if pair.clearance_mm > 0.0 && answer.distance_mm < pair.least_mm() {
        issues.push(json!({"kind": "clearance", "position": interval.midpoint(),
            "where_mm": enclosures.and_then(|e| pair.place_mm(e, interval.midpoint())),
            "distance_mm": answer.distance_mm, "required_mm": pair.clearance_mm}));
        unresolved.push(interval.json());
        return;
    }
    let travel = if interval.from == interval.to {
        Some(0.0)
    } else {
        bounds.and_then(|b| pair.travel(b, interval))
    };
    if let Some(travel) = travel
        && answer.distance_mm > travel + pair.least_mm()
    {
        verified.push(
            json!({"interval": interval.json(), "sample_position": interval.midpoint(),
            "distance_mm": answer.distance_mm, "maximum_displacement_mm": travel,
            "clearance_lower_bound_mm": answer.distance_mm - travel - pair.tolerance_mm}),
        );
        return;
    }
    if pair.contact_envelope(interval) == Some(true) {
        verified.push(
            json!({"interval": interval.json(), "sample_position": interval.midpoint(),
            "method": "translation_swept_hull_with_native_contact_tolerance",
            "contact_tolerance_mm": CONTACT_FIT_MM, "distance_mm": answer.distance_mm}),
        );
        return;
    }
    if enclosures.is_some_and(|e| pair.planes_clear(e, interval)) {
        verified.push(
            json!({"interval": interval.json(), "sample_position": interval.midpoint(),
            "method": PLANES_METHOD, "distance_mm": answer.distance_mm,
            "clearance_lower_bound_mm": pair.least_mm()}),
        );
        return;
    }
    let mid = interval.midpoint();
    if travel.is_none()
        || interval.depth >= MAX_MOTION_DEPTH
        || mid == interval.from
        || mid == interval.to
    {
        unresolved.push(interval.json());
    } else {
        pending.push(Interval {
            to: mid,
            depth: interval.depth + 1,
            ..interval
        });
        pending.push(Interval {
            from: mid,
            depth: interval.depth + 1,
            ..interval
        });
    }
}
