//! Settles the motion conditions a program states (`expect_motion()`) on the
//! exact solids, as part of every exact check of the program.
use super::motion_program::{
    FASTENED_LEFT_BEHIND, IMPORT_UNREAD, LEFT_BEHIND_HINT, MotionRules, MotionScene, bodies,
    summarize_pairs, verify_motion_in_scene,
};
use super::*;
use crate::program_isolation::CheckDeadline;
use ketchup_program::expect::Comparison;
use ketchup_program::motion::{CoveredMotion, MOTION_BLOCKED, MOTION_UNVERIFIED};
use ketchup_program::{Issue, Measured, ProgramModel, Report, Severity};

/// Replaces the unverified motion conditions of `report` by what the solids
/// say and lists every condition with its result; `None` when the program
/// states none.
pub(crate) fn settle_motion_conditions(
    snapshot: &Snapshot,
    model: &ProgramModel,
    report: &mut Report,
    worker_path: Option<PathBuf>,
    deadline: CheckDeadline,
    cancelled: Arc<AtomicBool>,
) -> Option<Value> {
    let covered = model.covered_motions();
    if covered.is_empty() {
        return None;
    }
    let scene = bodies(snapshot, model, &cancelled);
    let mut issues = std::mem::take(&mut report.issues);
    issues.retain(|issue| issue.kind != MOTION_UNVERIFIED);
    let mut results = Vec::new();
    for (index, covered) in covered.iter().enumerate() {
        let mut result = if index < MAX_PROGRAM_DECLARATIONS {
            check(
                snapshot,
                &scene,
                model,
                covered,
                worker_path.clone(),
                deadline.remaining(),
                Arc::clone(&cancelled),
            )
        } else {
            json!({"state": "incomplete", "pairs": [],
                "not_evaluated": [{"reason": "motion_condition_limit", "limit": MAX_PROGRAM_DECLARATIONS}]})
        };
        match result["state"].as_str() {
            Some("passed") => {}
            Some("failed") => {
                issues.extend(blocked(covered, &result));
                // What else is in the way is not known, and is not free.
                if leaves_open(&result) {
                    issues.push(unverified(covered, &result));
                }
            }
            _ => issues.push(unverified(covered, &result)),
        }
        summarize_pairs(&mut result);
        // The pairs that hold are only counted.
        if let Some(pairs) = result["pairs"].as_array_mut() {
            pairs.retain(|pair| pair["state"] != "passed");
        }
        result["name"] = json!(covered.condition.name);
        result["motion"] = json!(covered.motion.name);
        result["unit"] = json!(covered.unit());
        result["required_clearance_mm"] = json!(covered.condition.clearance_mm);
        result["ignored_parts"] = json!(covered.ignored);
        result["unchecked_parts"] = json!(covered.unchecked);
        results.push(result);
    }
    report.set_issues(issues);
    Some(json!(results))
}

fn check(
    snapshot: &Snapshot,
    scene: &MotionScene,
    model: &ProgramModel,
    covered: &CoveredMotion<'_>,
    worker_path: Option<PathBuf>,
    timeout: Duration,
    cancelled: Arc<AtomicBool>,
) -> Value {
    let clearance_mm = covered.condition.clearance_mm;
    let mut report = verify_motion_in_scene(
        snapshot,
        scene,
        model,
        &ProgramMotionCheck {
            name: covered.motion.name.clone(),
            from: covered.from,
            to: covered.to,
        },
        &MotionRules {
            absent: &covered.unchecked,
            touching: &covered.ignored,
            allow_contact: clearance_mm == 0.0,
            clearance_mm,
            fastened_moves: true,
        },
        worker_path,
        timeout,
        cancelled,
    );
    // Listed as unchecked_parts: they are there, only not checked.
    if let Some(fields) = report.as_object_mut() {
        fields.remove("absent_parts");
    }
    report
}

fn name(body: &Value) -> String {
    body["name"].as_str().unwrap_or("").to_owned()
}

/// The name in a message; what is hidden is not seen in the way.
fn shown_name(body: &Value) -> String {
    let hidden = if body["hidden"] == true {
        " (hidden)"
    } else {
        ""
    };
    format!("{}{hidden}", name(body))
}

/// Three decimals, as the other measured values of a report.
fn round(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0 + 0.0
}

/// One error per pair in the way, with the nearest measured pose.
fn blocked(covered: &CoveredMotion<'_>, result: &Value) -> Vec<Issue> {
    let pairs = result["pairs"].as_array().map_or(&[][..], Vec::as_slice);
    pairs
        .iter()
        .filter_map(|pair| {
            let hits = pair["issues"].as_array()?;
            let depth = |hit: &Value| hit["distance_mm"].as_f64().unwrap_or(0.0);
            let hit = hits.iter().min_by(|a, b| depth(a).total_cmp(&depth(b)))?;
            let (moving, obstacle) = (shown_name(&pair["moving"]), shown_name(&pair["obstacle"]));
            let required = pair["required_clearance_mm"].as_f64().unwrap_or(0.0);
            let (found, measured) = if hit["kind"] == "clearance" {
                let found = format!(
                    "{moving} comes within {} mm of {obstacle}",
                    round(depth(hit))
                );
                let measured = Measured::of(depth(hit), "mm");
                (
                    found,
                    Some(measured.required(Comparison::AtLeast, required)),
                )
            } else {
                let let_in = match hit["common_volume_as_modelled_mm3"].as_f64() {
                    Some(volume) => format!(" ({} mm\u{b3} as modelled)", round(volume)),
                    None => String::new(),
                };
                let elsewhere = match hit["common_volume_elsewhere_mm3"].as_f64() {
                    Some(volume) => {
                        format!(", at least {} mm\u{b3} of it elsewhere", round(volume))
                    }
                    None => String::new(),
                };
                let shared = hit["common_volume_mm3"].as_f64();
                let found = format!(
                    "{moving} runs into {obstacle}, sharing {} mm\u{b3}{let_in}{elsewhere},",
                    round(shared.unwrap_or(0.0))
                );
                (found, shared.map(|volume| Measured::of(volume, "mm\u{b3}")))
            };
            Some(Issue {
                measured,
                source_lines: Vec::new(),
                subject: Some(covered.subject()),
                severity: Severity::Error,
                kind: MOTION_BLOCKED,
                message: format!(
                    "{}: {found} at {} {} of motion {}; required: {}",
                    covered.condition.name,
                    round(hit["position"].as_f64().unwrap_or(0.0)),
                    covered.unit(),
                    covered.motion.name,
                    covered.requirement(required)
                ),
                parts: vec![name(&pair["moving"]), name(&pair["obstacle"])],
                where_mm: serde_json::from_value(hit["where_mm"].clone()).ok(),
                hint: covered.condition.hint.clone(),
            })
        })
        .collect()
}

/// A pair neither clear nor known to be in the way.
fn open_pair(result: &Value) -> Option<&Value> {
    (result["pairs"].as_array()?.iter()).find(|pair| pair["state"] == "incomplete")
}

/// Whether the check left a pair of the motion open, or did not get to it.
fn leaves_open(result: &Value) -> bool {
    let missed = result["not_evaluated"].as_array();
    missed.is_some_and(|reasons| !reasons.is_empty()) || open_pair(result).is_some()
}

/// Most parts a message names; the issue lists them all.
const NAMED_PARTS: usize = 5;

/// The first of `names` in a message, and how many more there are.
fn listed(names: &[String]) -> String {
    let more = match names.len().saturating_sub(NAMED_PARTS) {
        0 => String::new(),
        more => format!(" and {more} more"),
    };
    format!("{}{more}", names[..names.len().min(NAMED_PARTS)].join(", "))
}

fn unverified(covered: &CoveredMotion<'_>, result: &Value) -> Issue {
    let first = |value: &Value| {
        value["not_evaluated"][0]["reason"]
            .as_str()
            .map(str::to_owned)
    };
    let open = open_pair(result);
    let mut parts = None;
    let named = |kind: &str, field: &str| -> Vec<String> {
        (result["not_evaluated"].as_array().into_iter().flatten())
            .filter(|reason| reason["reason"] == kind)
            .filter_map(|reason| Some(reason[field].as_str()?.to_owned()))
            .collect()
    };
    let unread = named(IMPORT_UNREAD, "part");
    if !unread.is_empty() {
        let reason = format!(
            "not read from a STEP file yet, so of unknown shape: {}",
            listed(&unread)
        );
        let hint = format!(
            "{} List a part that need not be checked in unchecked=.",
            ketchup_program::expect::READ_THE_FILE
        );
        let mut issue = covered.unverified(&reason, hint);
        issue.parts = unread;
        return issue;
    }
    let left = named(FASTENED_LEFT_BEHIND, "part");
    if !left.is_empty() {
        let joined: Vec<String> = (left.iter().zip(named(FASTENED_LEFT_BEHIND, "joint")))
            .map(|(part, joint)| format!("{part} (joint {joint})"))
            .collect();
        let reason = format!(
            "fastened to the moving parts but left standing: {}",
            listed(&joined)
        );
        let mut issue = covered.unverified(&reason, LEFT_BEHIND_HINT.to_owned());
        issue.parts = left;
        return issue;
    }
    let reason = first(result)
        .or_else(|| {
            let pair = open?;
            let (moving, obstacle) = (shown_name(&pair["moving"]), shown_name(&pair["obstacle"]));
            let reason = format!("{moving} and {obstacle}: {}", first(pair)?);
            parts = Some(vec![name(&pair["moving"]), name(&pair["obstacle"])]);
            Some(reason)
        })
        .unwrap_or_else(|| "motion_check_incomplete".to_owned());
    let hint = if reason == "driven_parent_frame_not_supported" {
        "Check the motion with the motion that carries it at position 0."
    } else if parts.is_some() {
        "If the two touch by design (a pivot, a runner), list the part in ignore=; otherwise leave them a clearance and validate again."
    } else {
        "Validate the program again; fewer or simpler parts near the motion take less work."
    };
    let mut issue = covered.unverified(&reason, hint.to_owned());
    if let Some(parts) = parts {
        issue.parts = parts;
    }
    issue
}
