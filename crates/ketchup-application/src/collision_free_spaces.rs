//! Settles on the exact solids which parts reach into a free space a program
//! keeps clear (`keep_clear()`), where their boxes and profiles cannot tell.
use super::*;
use crate::program_isolation::CheckDeadline;
use ketchup_model::document::{DocumentStore, Transform};
use ketchup_program::clearance::{FREE_SPACE_UNVERIFIED, NearSpace, undecided};
use ketchup_program::model::Part;
use ketchup_program::{ProgramModel, Report};

/// The bodies of a part as places in the list of graphs, or the reason it has none.
type Bodies = Result<Vec<(usize, Transform)>, Value>;

/// The bodies of the parts `wanted` of `snapshot`, shown or hidden; their graphs
/// are added to `graphs`.
fn solids(
    snapshot: &Snapshot,
    wanted: &BTreeSet<&str>,
    graphs: &mut Vec<ExactBRepGraph>,
) -> Result<BTreeMap<String, Bodies>, Value> {
    let preparation = ExactSnapshotPreparation::new(snapshot).map_err(
        |error| json!({"reason": "invalid_exact_dependency_graph", "cause": error.to_string()}),
    )?;
    let mut found = BTreeMap::new();
    for occurrence in snapshot.scene_query() {
        let name = crate::rule_program_part_name(snapshot, &occurrence.instance_path);
        if let Some(name) = name.filter(|name| wanted.contains(name.as_str())) {
            found.insert(name, bodies(snapshot, &preparation, &occurrence, graphs));
        }
    }
    Ok(found)
}

fn bodies(
    snapshot: &Snapshot,
    preparation: &ExactSnapshotPreparation,
    occurrence: &SceneOccurrence,
    graphs: &mut Vec<ExactBRepGraph>,
) -> Bodies {
    let id = occurrence.definition_id;
    let terminals = (preparation.terminal_features(id)).map_err(
        |error| json!({"reason": "unavailable_body_producers", "cause": error.to_string()}),
    )?;
    let mut bodies = Vec::new();
    for (body, producer) in terminals {
        let shown = (snapshot.definition(id))
            .and_then(|definition| definition.body(body))
            .is_some_and(|body| body.visible());
        if !shown {
            continue;
        }
        let graph = (preparation.graph(id, producer)).map_err(
            |error| json!({"reason": "exact_graph_unavailable", "cause": error.to_string()}),
        )?;
        graph.to_bytes().map_err(
            |error| json!({"reason": "invalid_exact_graph", "cause": error.to_string()}),
        )?;
        bodies.push((graphs.len(), occurrence.transform));
        graphs.push(graph);
    }
    Ok(bodies)
}

/// The bodies of the spaces themselves. They are tool bodies, which no document
/// holds, so they are built in one of their own that is thrown away.
fn zones(
    open: &[NearSpace<'_>],
    graphs: &mut Vec<ExactBRepGraph>,
    stop: &dyn Fn() -> bool,
) -> Result<BTreeMap<String, Bodies>, Value> {
    let zones: BTreeMap<&str, &Part> = (open.iter())
        .map(|near| (near.zone.name.as_str(), near.zone))
        .collect();
    let model = ProgramModel {
        parts: zones.values().map(|zone| (*zone).clone()).collect(),
        ..ProgramModel::default()
    };
    let mut document = DocumentStore::new();
    let batch = crate::rule_groups::plan_rule_model_batch(&document, &model, stop).map_err(
        |error| json!({"reason": "free_space_build_failed", "cause": error.to_string()}),
    )?;
    (document.apply_batch_until(&batch, stop))
        .map_err(|error| json!({"reason": "free_space_build_failed", "cause": error.to_string()}))?
        .ok_or_else(|| json!({"reason": "time_limit"}))?;
    solids(&document.current(), &zones.into_keys().collect(), graphs)
}

/// What the solids of each of `open` share with the space, or why it is not known.
fn measured(
    snapshot: &Snapshot,
    open: &[NearSpace<'_>],
    container: &ContainerData,
    worker_path: Option<PathBuf>,
    deadline: CheckDeadline,
    cancelled: &AtomicBool,
) -> Result<Vec<Result<ExactPair, Value>>, Value> {
    let stop = || deadline.remaining().is_zero() || cancelled.load(Ordering::Acquire);
    if stop() {
        return Err(json!({"reason": "time_limit"}));
    }
    let mut graphs = Vec::new();
    let zones = zones(open, &mut graphs, &stop)?;
    let wanted = open.iter().map(|near| near.part.name.as_str()).collect();
    let parts = solids(snapshot, &wanted, &mut graphs)?;
    let of = |solids: &BTreeMap<String, Bodies>, part: &Part| -> Bodies {
        match solids.get(&part.name) {
            Some(Ok(bodies)) if bodies.is_empty() => None,
            bodies => bodies.cloned(),
        }
        .unwrap_or_else(|| Err(json!({"reason": "no_exact_solid", "body": part.name})))
    };
    let mut candidates = Vec::new();
    // Which of the candidates are of each, or why it has none.
    let mut asked = Vec::new();
    for near in open {
        let first = candidates.len();
        let pair = of(&zones, near.zone).and_then(|zone| Ok((zone, of(&parts, near.part)?)));
        asked.push(pair.map(|(zone, part)| {
            for (left_graph, left) in zone {
                candidates.extend(part.iter().map(|(right_graph, right)| ExactPairCandidate {
                    left_graph,
                    right_graph: *right_graph,
                    left_transform: *left.matrix(),
                    right_transform: *right.matrix(),
                    let_in: None,
                }));
            }
            first..candidates.len()
        }));
    }
    let sources =
        imported_sources(container, &graphs).map_err(|error| json!({"reason": error.code()}))?;
    let answers = motion::pose_answers(
        snapshot.tolerance().linear_mm(),
        Some(candidates),
        &graphs,
        &sources,
        &crate::evaluation::exact_worker_or_installed(worker_path),
        deadline.remaining(),
        cancelled,
    )?;
    let shared = |of_it: std::ops::Range<usize>| {
        let mut whole = ExactPair::default();
        for answer in &answers[of_it] {
            let shared = answer.as_ref().map_err(
                |error| json!({"reason": "exact_pair_failed", "cause": error.to_string()}),
            )?;
            whole.common_volume_mm3 += shared.common_volume_mm3;
            whole.common_thickness_mm = whole.common_thickness_mm.max(shared.common_thickness_mm);
        }
        Ok(whole)
    };
    Ok((asked.into_iter())
        .map(|of_it| of_it.and_then(shared))
        .collect())
}

/// Replaces the undecided free spaces of `report` by what the solids say; `None`
/// when the boxes decided them all.
pub(crate) fn settle_free_spaces(
    snapshot: &Snapshot,
    model: &ProgramModel,
    report: &mut Report,
    container: &ContainerData,
    worker_path: Option<PathBuf>,
    deadline: CheckDeadline,
    cancelled: &AtomicBool,
) -> Option<Value> {
    let open: Vec<_> = undecided(model).collect();
    if open.is_empty() {
        return None;
    }
    let answers = measured(snapshot, &open, container, worker_path, deadline, cancelled)
        .unwrap_or_else(|reason| open.iter().map(|_| Err(reason.clone())).collect());
    let mut issues = std::mem::take(&mut report.issues);
    issues.retain(|issue| {
        issue.kind != FREE_SPACE_UNVERIFIED
            || !(open.iter()).any(|near| issue.parts == [near.part.name.as_str()])
    });
    let (mut occupied, mut not_evaluated) = (0, Vec::new());
    for (near, answer) in open.iter().zip(answers) {
        match answer {
            Ok(shared) => {
                let found = near.settled(shared);
                occupied += usize::from(found.is_some());
                issues.extend(found);
            }
            Err(mut reason) => {
                issues.push(near.unverified(
                    "whether its solid does was not measured",
                    format!(
                        "The exact shape check did not finish ({}); validate again.",
                        reason["reason"].as_str().unwrap_or("exact_pair_failed")
                    ),
                ));
                reason["part"] = json!(near.part.name);
                not_evaluated.push(reason);
            }
        }
    }
    report.set_issues(issues);
    Some(json!({
        "state": if occupied > 0 { "failed" } else if not_evaluated.is_empty() { "passed" } else { "incomplete" },
        "measured_pair_count": open.len() - not_evaluated.len(),
        "occupied": occupied,
        "not_evaluated": not_evaluated,
    }))
}
