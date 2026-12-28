//! Bind a declared program motion to canonical solids and full instance paths.
use super::motion::LetIn;
use super::*;
use ketchup_model::document::Transform;
use ketchup_program::{ProgramModel, model::Part, motion::ProgramMotion};

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProgramMotionCheck {
    pub name: String,
    pub from: f64,
    pub to: f64,
}

pub(super) struct MotionBody {
    pub(super) occurrence: SceneOccurrence,
    body_id: BodyId,
    /// The program part the body belongs to; none for geometry drawn by hand.
    pub(super) name: Option<String>,
    pub(super) graph: ExactBRepGraph,
    /// Convex pieces around the body where it stands.
    enclosure: Option<Vec<pieces::Piece>>,
}

/// The solids a motion is checked with: every part of the program, shown or
/// hidden, and what is shown beside it. Hiding a layer is a matter of display
/// and must not decide whether a door can open.
#[derive(Default)]
pub(super) struct MotionScene {
    pub(super) bodies: Vec<MotionBody>,
    /// Why solids that belong to it are missing.
    pub(super) unavailable: Vec<Value>,
    /// Hidden geometry the program did not make, left out: `ignore=` cannot name it.
    pub(super) hidden_outside_program: BTreeSet<String>,
    /// Bought parts the scene lacks, as their STEP file was not read: nobody
    /// knows whether they stand in the way (review run 1775).
    unread: BTreeSet<String>,
}

/// Why a motion or an approach is open: the file of a part near it was not read.
pub(super) const IMPORT_UNREAD: &str = "import_unread";
/// Why a motion is open: a part fastened to what moves was left standing, so
/// nobody knows what it hits (review run 1883).
pub(super) const FASTENED_LEFT_BEHIND: &str = "fastened_part_does_not_move";
pub(super) const LEFT_BEHIND_HINT: &str = "Put the part in the group() that the motion moves. If it stands still, ground it or join it to what it stands on; if it need not be checked, list it in unchecked= of expect_motion().";

impl MotionScene {
    /// The unread parts that leave a motion of `moving` open: each one that
    /// takes part in it and is not another version of all that moves.
    pub(super) fn unread_parts(
        &self,
        model: &ProgramModel,
        moving: &[&Part],
        absent: &BTreeSet<String>,
        alternatives: &mut AlternativePairs,
    ) -> Vec<Value> {
        let moves = |part: &Part| moving.iter().any(|mover| mover.name == part.name);
        let parts = model.parts_by_name();
        (self.unread.iter())
            .filter(|name| !absent.contains(*name))
            .filter_map(|name| {
                let part = parts.get(name.as_str()).copied()?;
                let mut open = moves(part) || moving.is_empty();
                for mover in moving.iter().filter(|_| !moves(part)) {
                    open |= !alternatives.skip(model, Some(mover), Some(part));
                }
                open.then(
                    || json!({"reason": IMPORT_UNREAD, "part": name, "file": part.unread_import()}),
                )
            })
            .collect()
    }
}

/// What a motion is held to and which parts do not take part.
pub(super) struct MotionRules<'a> {
    pub(super) absent: &'a BTreeSet<String>,
    /// Those that touch the moving ones by design: held to no clearance, but not
    /// to be run into.
    pub(super) touching: &'a BTreeSet<String>,
    pub(super) allow_contact: bool,
    pub(super) clearance_mm: f64,
    /// Whether what is fastened to the moving parts moves with them; not when
    /// they are only being put in place.
    pub(super) fastened_moves: bool,
}

/// Pairs of which only one part is made (`alternatives()`): not checked, as no
/// collision is reported between them, but named in the result.
#[derive(Default)]
pub(super) struct AlternativePairs(BTreeSet<[String; 2]>);

impl AlternativePairs {
    /// Whether the two are such a pair, which is then noted.
    pub(super) fn skip(
        &mut self,
        model: &ProgramModel,
        moving: Option<&Part>,
        obstacle: Option<&Part>,
    ) -> bool {
        let (Some(moving), Some(obstacle)) = (moving, obstacle) else {
            return false;
        };
        let skip = model.are_alternatives(moving, obstacle);
        if skip {
            (self.0).insert([moving.name.clone(), obstacle.name.clone()]);
        }
        skip
    }

    pub(super) fn report(self, report: &mut Value) {
        report["alternatives_not_checked_total"] = json!(self.0.len());
        report["alternatives_not_checked"] =
            json!(self.0.iter().take(REPORTED_PAIRS).collect::<Vec<_>>());
    }
}

fn selection<'a>(
    model: &'a ProgramModel,
    request: &ProgramMotionCheck,
) -> Result<(&'a ProgramMotion, BTreeSet<String>, Transform), Value> {
    let motion = model
        .motions
        .iter()
        .find(|m| m.name == request.name)
        .ok_or_else(|| json!({"reason": "unknown_motion", "name": request.name}))?;
    if !motion.limits.contains(request.from) || !motion.limits.contains(request.to) {
        return Err(
            json!({"reason": "motion_outside_declared_limits", "limits": [motion.limits.min(), motion.limits.max()]}),
        );
    }
    let moving = model.member_names(&motion.endpoints[1]);
    for other in &model.motions {
        if other.name != motion.name && other.position != 0.0 {
            let parent = model.member_names(&other.endpoints[1]);
            if moving.is_subset(&parent) {
                return Err(
                    json!({"reason": "driven_parent_frame_not_supported", "parent_motion": other.name}),
                );
            }
        }
    }
    let inverse = motion
        .transform()
        .and_then(Transform::rigid_inverse)
        .ok_or_else(|| json!({"reason": "invalid_current_motion_pose"}))?;
    Ok((motion, moving, inverse))
}

/// Far bodies cost a motion no native query, so a large model fits.
pub(super) fn bodies(
    snapshot: &Snapshot,
    model: &ProgramModel,
    cancelled: &AtomicBool,
) -> MotionScene {
    let stopped = |reason: Value| MotionScene {
        unavailable: vec![reason],
        ..MotionScene::default()
    };
    let mut found = MotionScene::default();
    let program_parts = model.parts_by_name();
    let scene = match snapshot.scene_query_bounded(
        MAX_SCOPED_COLLISION_OCCURRENCES,
        limits::INSTANCE_PATH_STEPS,
        limits::REPORT_TEXT_BYTES,
    ) {
        Ok(scene) => scene,
        Err(error) => {
            return stopped(json!({"reason": "motion_scene_limit", "cause": error.to_string()}));
        }
    };
    let preparation = match ExactSnapshotPreparation::new(snapshot) {
        Ok(preparation) => preparation,
        Err(error) => {
            return stopped(
                json!({"reason": "invalid_exact_dependency_graph", "cause": error.to_string()}),
            );
        }
    };
    let MotionScene {
        bodies,
        unavailable,
        hidden_outside_program,
        unread,
    } = &mut found;
    unread.extend(
        (model.parts.iter())
            .filter(|part| part.unread_import().is_some())
            .map(|part| part.name.clone()),
    );
    for occurrence in scene {
        if cancelled.load(Ordering::Acquire) {
            unavailable.push(json!({"reason": "motion_cancelled"}));
            break;
        }
        let name = crate::rule_program_part_name(snapshot, &occurrence.instance_path);
        if let Some(name) = &name {
            unread.remove(name);
        }
        if !occurrence.visible
            && !(name.as_deref()).is_some_and(|name| program_parts.contains_key(name))
        {
            hidden_outside_program.insert(name.unwrap_or(occurrence.occurrence_name));
            continue;
        }
        let terminals = match preparation.terminal_features(occurrence.definition_id) {
            Ok(terminals) => terminals,
            Err(error) => {
                unavailable.push(json!({"reason": "unavailable_body_producers", "instance_path": path_json(&occurrence.instance_path), "cause": error.to_string()}));
                continue;
            }
        };
        for (body_id, producer) in terminals {
            if !snapshot
                .definition(occurrence.definition_id)
                .and_then(|d| d.body(body_id))
                .is_some_and(|b| b.visible())
            {
                continue;
            }
            if bodies.len() >= MAX_SCOPED_COLLISION_BODIES {
                unavailable.push(json!({"reason": "motion_geometry_resource_limit"}));
                return found;
            }
            match preparation.graph(occurrence.definition_id, producer) {
                Ok(graph) => {
                    if let Err(error) = graph.to_bytes() {
                        unavailable.push(json!({"reason": "invalid_exact_graph", "cause": error.to_string()}));
                        continue;
                    }
                    let enclosure = planes::enclosure(&graph, occurrence.transform);
                    bodies.push(MotionBody { name: name.clone(), occurrence: occurrence.clone(), body_id, graph, enclosure });
                }
                Err(error) => unavailable.push(json!({"reason": "exact_graph_unavailable", "instance_path": path_json(&occurrence.instance_path), "cause": error.to_string()})),
            }
        }
    }
    found
}

pub(super) fn body_identity(body: &MotionBody) -> Value {
    let mut identity = json!({"name": body.name.as_ref().unwrap_or(&body.occurrence.occurrence_name),
        "instance_path": path_json(&body.occurrence.instance_path), "body_id": body.body_id.0});
    if !body.occurrence.visible {
        identity["hidden"] = json!(true);
    }
    identity
}

/// Check one named motion, with all other joints held at their current poses.
/// Internal pairs of the rigid moving set are excluded; they do not change during
/// this motion. Geometry not owned by the program still participates as obstacles.
pub fn verify_rule_program_motion(
    snapshot: &Snapshot,
    model: &ProgramModel,
    request: &ProgramMotionCheck,
    worker_path: Option<PathBuf>,
    timeout: Duration,
    cancelled: Arc<AtomicBool>,
) -> Value {
    let started = Instant::now();
    let mut report = verify_motion_in_scene(
        snapshot,
        &bodies(snapshot, model, &cancelled),
        model,
        request,
        &MotionRules {
            absent: &BTreeSet::new(),
            touching: &BTreeSet::new(),
            allow_contact: false,
            clearance_mm: 0.0,
            fastened_moves: true,
        },
        worker_path,
        timeout.saturating_sub(started.elapsed()),
        cancelled,
    );
    summarize_pairs(&mut report);
    report
}

/// The result of a pair that convex enclosures already prove clear, so far
/// apart bodies ask nothing of the native worker.
fn clear_of(
    mover: &[pieces::Piece],
    obstacle: &MotionBody,
    motion: &ProgramMotion,
    request: &ProgramMotionCheck,
    least_mm: f64,
) -> Option<Value> {
    let interval = [request.from, request.to];
    planes::clear(
        mover,
        motion.kind,
        interval,
        obstacle.enclosure.as_deref()?,
        least_mm,
    )
    .then(|| {
        json!({"state": "passed", "complete": true, "checked_pose_count": 0,
        "requested_interval": interval, "unresolved_intervals": [], "issues": [], "not_evaluated": [],
        "verified_intervals": [{"interval": interval, "method": motion::PLANES_METHOD,
            "clearance_lower_bound_mm": least_mm}]})
    })
}

/// Poses measured of a pair that touches by design: turning about a pivot it stays in
/// contact, which no number of poses settles, so both ends and every 1/32 of the travel do.
const TOUCHING_QUERIES: usize = 33;

/// Whether nothing but the contact is open of a measured pair that touches by design.
fn only_contact_open(result: &Value) -> bool {
    let of_contact = [
        "unresolved_motion_intervals",
        "motion_query_limit",
        "uncertified_motion_envelope",
    ];
    let mut reasons = result["not_evaluated"].as_array().into_iter().flatten();
    result["state"] == "incomplete"
        && reasons.all(|reason| of_contact.iter().any(|open| reason["reason"] == *open))
}

/// The motion with every pair it was checked for; [`summarize_pairs`] shortens
/// that to what a report lists.
#[allow(clippy::too_many_arguments)]
pub(super) fn verify_motion_in_scene(
    snapshot: &Snapshot,
    scene: &MotionScene,
    model: &ProgramModel,
    request: &ProgramMotionCheck,
    rules: &MotionRules<'_>,
    worker_path: Option<PathBuf>,
    timeout: Duration,
    cancelled: Arc<AtomicBool>,
) -> Value {
    let started = Instant::now();
    let mut report = json!({"state": "incomplete", "complete": false, "name": request.name,
        "requested_interval": [request.from, request.to], "pairs": [], "not_evaluated": [],
        "scope": "moving_solids_against_stationary_solids",
        "assumptions": ["Parts of the program count shown or hidden; hidden_outside_program names hidden geometry that was left out.",
            "Of two parts of alternatives() only one is made: alternatives_not_checked names such pairs.",
            "Other joints stay at their current positions; this is not simultaneous motion.",
            "Internal pairs of the rigid moving set are checked by static validation, not this motion check."]});
    let (motion, moving, inverse) = match selection(model, request) {
        Ok(selection) => selection,
        Err(reason) => {
            report["not_evaluated"] = json!([reason]);
            return report;
        }
    };
    let mut unavailable = scene.unavailable.clone();
    report["hidden_outside_program"] = json!(scene.hidden_outside_program);
    report["absent_parts"] = json!(rules.absent);
    if started.elapsed() >= timeout || cancelled.load(Ordering::Acquire) {
        unavailable.push(json!({"reason": "motion_timeout_or_cancellation"}));
    }
    let named = |body: &MotionBody, names: &BTreeSet<String>| {
        body.name.as_ref().is_some_and(|name| names.contains(name))
    };
    let (movers, obstacles): (Vec<_>, Vec<_>) = (scene.bodies)
        .iter()
        .filter(|body| !named(body, rules.absent))
        .partition(|body| named(body, &moving));
    let parts = model.parts_by_name();
    let part = |body: &MotionBody| parts.get(body.name.as_deref()?).copied();
    let mut alternatives = AlternativePairs::default();
    let moving_parts: Vec<&Part> = (moving.difference(rules.absent))
        .filter_map(|name| parts.get(name.as_str()).copied())
        .collect();
    unavailable.extend(scene.unread_parts(model, &moving_parts, rules.absent, &mut alternatives));
    if rules.fastened_moves {
        let left = model.left_behind(&motion.endpoints[0], &moving);
        unavailable.extend(
            (left.into_iter())
                .filter(|(part, _)| !rules.absent.contains(*part))
                .map(|(part, joint)| {
                    json!({"reason": FASTENED_LEFT_BEHIND, "part": part, "joint": joint.name, "hint": LEFT_BEHIND_HINT})
                }),
        );
    }
    if movers.is_empty() {
        unavailable.push(json!({"reason": "no_moving_solids"}));
    }
    let mut pairs = Vec::new();
    let mut failed = false;
    let mut measured = 0;
    let tolerance_mm = snapshot.tolerance().linear_mm();
    let mut not_proven = Vec::new();
    let placed: Vec<_> = (movers.iter())
        .map(|left| {
            let zero_transform = inverse.compose(left.occurrence.transform);
            (
                *left,
                zero_transform,
                planes::enclosure(&left.graph, zero_transform),
            )
        })
        .collect();
    // Contact meant is measured last, so it takes no time from what must stay clear.
    'pairs: for by_design in [false, true] {
        let (clearance_mm, allow_contact, max_queries) = if by_design {
            (0.0, true, TOUCHING_QUERIES)
        } else {
            (
                rules.clearance_mm,
                rules.allow_contact,
                motion::MAX_MOTION_QUERIES,
            )
        };
        let least_mm = tolerance_mm.max(clearance_mm - CONTACT_FIT_MM);
        let all =
            (placed.iter()).flat_map(|left| obstacles.iter().map(move |right| (left, *right)));
        for ((left, zero_transform, mover), right) in all {
            let touches = named(left, rules.touching) || named(right, rules.touching);
            if touches != by_design || alternatives.skip(model, part(left), part(right)) {
                continue;
            }
            if measured >= MAX_PROGRAM_CHECK_PAIRS
                || started.elapsed() >= timeout
                || cancelled.load(Ordering::Acquire)
            {
                unavailable.push(json!({"reason": "motion_work_limit_or_cancellation", "checked_pairs": pairs.len(), "total_pairs": movers.len() * obstacles.len()}));
                break 'pairs;
            }
            if let Some(mut clear) = mover
                .as_deref()
                .and_then(|mover| clear_of(mover, right, motion, request, least_mm))
            {
                clear["moving"] = body_identity(left);
                clear["obstacle"] = body_identity(right);
                pairs.push(clear);
                continue;
            }
            measured += 1;
            let pair = ExactMotionPair {
                moving: left.graph.clone(),
                obstacle: right.graph.clone(),
                zero_transform: *zero_transform,
                obstacle_transform: right.occurrence.transform,
                motion: motion.kind,
                from: request.from,
                to: request.to,
                tolerance_mm,
                clearance_mm,
                allow_contact,
                max_queries,
            };
            let mut result = exact_motion_pair_with_worker(
                &pair,
                &BTreeMap::new(),
                worker_path.clone(),
                timeout.saturating_sub(started.elapsed()),
                Arc::clone(&cancelled),
            );
            if by_design {
                let mut reason =
                    only_contact_open(&result).then_some("contact_measured_at_poses_only");
                if result["state"] == "failed" {
                    let let_in = motion::run_into_beyond_modelled(
                        &pair,
                        motion.position,
                        worker_path.clone(),
                        timeout.saturating_sub(started.elapsed()),
                        &cancelled,
                    );
                    match let_in {
                        Ok(LetIn::Not) => {}
                        Ok(LetIn::Kept(poses)) => {
                            reason = Some("overlaps_as_modelled");
                            result["checked_pose_count"] = json!(poses);
                        }
                        Ok(LetIn::RunInto(issues, poses)) => {
                            result["issues"] = json!(issues);
                            result["checked_pose_count"] = json!(poses);
                        }
                        // It collides, but whether only where it is let in is not known.
                        Err(cause) => {
                            result["state"] = json!("incomplete");
                            result["issues"] = json!([]);
                            result["not_evaluated"] = json!([cause]);
                        }
                    }
                }
                if let Some(reason) = reason {
                    not_proven.push(json!({"reason": reason,
                        "moving": body_identity(left), "obstacle": body_identity(right),
                        "checked_pose_count": result["checked_pose_count"]}));
                    continue;
                }
            }
            result["moving"] = body_identity(left);
            result["obstacle"] = body_identity(right);
            failed |= result["state"] == "failed";
            pairs.push(result);
        }
    }
    let complete = unavailable.is_empty() && pairs.iter().all(|p| p["complete"] == true);
    report["state"] = json!(if failed {
        "failed"
    } else if complete {
        "passed"
    } else {
        "incomplete"
    });
    report["complete"] = json!(complete);
    report["pairs"] = Value::Array(pairs);
    report["touching_not_proven"] = Value::Array(not_proven);
    alternatives.report(&mut report);
    report["not_evaluated"] = json!(unavailable);
    report
}

/// Most pairs a report lists in full, failed and incomplete pairs first.
const REPORTED_PAIRS: usize = 16;

pub(super) fn summarize_pairs(report: &mut Value) {
    let Value::Array(mut pairs) = report["pairs"].take() else {
        return;
    };
    report["pairs_total"] = json!(pairs.len());
    report["pairs_truncated"] = json!(pairs.len() > REPORTED_PAIRS);
    pairs.sort_by_key(|p| {
        if p["state"] == "failed" {
            0
        } else if p["complete"] != true {
            1
        } else {
            2
        }
    });
    pairs.truncate(REPORTED_PAIRS);
    for pair in &mut pairs {
        for field in ["verified_intervals", "unresolved_intervals", "issues"] {
            if let Some(items) = pair[field].as_array_mut() {
                let total = items.len();
                items.truncate(8);
                pair[format!("{field}_total")] = json!(total);
                pair[format!("{field}_truncated")] = json!(total > 8);
            }
        }
    }
    report["pairs"] = Value::Array(pairs);
}
