//! Separate accepted edits, declared intent and exact evidence; absence is not a pass.
use ketchup_program::near_gap::NEAR_GAP;
use ketchup_program::snap_fit::SnapStatus;
use ketchup_program::{Issue, ProgramModel, Report, Severity, StockVerdict};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// Member check counts and bearing joints by status; null for a program without
/// them and without declared loads.
pub(super) fn statics_summary(report: &Report) -> Value {
    let (uncalculated, tags_unused) = (&report.loads.uncalculated, &report.loads.tags_unused);
    let edge_on = edge_on(report);
    if report.design.is_empty()
        && report.joints.is_empty()
        && uncalculated.is_empty()
        && tags_unused.is_empty()
        && edge_on.is_null()
    {
        return Value::Null;
    }
    let joints_not_verified = report
        .joints
        .iter()
        .filter(|joint| joint.status == "not_verified")
        .count();
    json!({
        "members": (!report.design.is_empty()).then(|| report.design.summary()),
        "bearing_joints": report.joints.len(),
        "bearing_joints_not_verified": joints_not_verified,
        "unassigned_loads": &report.loads.unassigned,
        "uncalculated": uncalculated,
        "tags_unused": tags_unused,
        "edge_on": edge_on,
        "loads_considered": "gravity_only",
        "not_checked": ketchup_program::member_check::NOT_CHECKED,
    })
}

/// The parts standing on edge that take none of an area load on them, so that what
/// they rest on is checked without it; null without one.
fn edge_on(report: &Report) -> Value {
    let found = &report.loads.edge_on;
    if found.is_empty() {
        return Value::Null;
    }
    json!({
        "count": found.len(),
        "parts": found.iter().take(8)
            .map(|(part, loads)| json!({"part": part, "area_loads": loads})).collect::<Vec<_>>(),
        "hint": ketchup_program::loads::AREA_LOAD_EDGE_ON_HINT,
    })
}

/// The declared braces and diaphragms that hold nothing of a member, each with why;
/// null without one. A member may pass without them, yet not as the program says.
fn ignored_bracing(report: &Report) -> Value {
    let ignored = &report.loads.ignored_bracing;
    if ignored.is_empty() {
        return Value::Null;
    }
    json!({
        "count": ignored.len(),
        "declarations": ignored.iter().take(8).map(|one| json!({
            "parts": one.parts.iter().take(8).collect::<Vec<_>>(),
            "found": one.reason, "hint": one.hint,
        })).collect::<Vec<_>>(),
    })
}

/// The fasteners joints name where their parts do not touch, which hold nothing;
/// null without one.
fn stray_fasteners(report: &Report) -> Value {
    let stray = &report.loads.stray_fasteners;
    if stray.is_empty() {
        return Value::Null;
    }
    json!({
        "state": "incomplete",
        "count": stray.iter().map(|joint| joint.at_mm.len()).sum::<usize>(),
        "joints": stray.iter().take(8).map(|joint| json!({
            "parts": joint.parts, "count": joint.at_mm.len(),
            "at_mm": joint.at_mm.iter().take(8).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "hint": "These fasteners hold nothing. Give fasteners=[...] of the joint at points where its two parts touch, or move the parts so that they touch there.",
    })
}

/// Whether the tools of `workshop()` were checked against every made part, and
/// under `walls` the parts whose walls no `min_wall` was given for and the edge
/// finishes the walls were not measured to. A check that did not run, or has
/// not yet, is never `checked`. Machining known not to keep to the workshop is
/// `failed`, whatever else is open; what `accept_limit()` accepts of it is listed.
pub(super) fn workshop_tools(report: &Report) -> Value {
    let mut tools = tools_state(report);
    let missed = &report.bom.limits_missed;
    if !missed.is_empty() {
        let parts = missed.values().flatten().collect::<BTreeSet<_>>();
        let counts = (missed.iter())
            .map(|(kind, parts)| (kind, parts.len()))
            .collect::<BTreeMap<_, _>>();
        tools["state"] = json!("failed");
        tools["limits_missed"] = json!({
            "issues": counts,
            "part_count": parts.len(),
            "parts": parts.iter().take(8).collect::<Vec<_>>(),
            "details": "program action=report section=issues: the place, the measured value and the limit of each",
        });
    }
    let accepted = &report.bom.limits_accepted;
    if !accepted.is_empty() {
        tools["limits_accepted"] = json!({
            "count": accepted.len(),
            "accepted": accepted.iter().take(8).collect::<Vec<_>>(),
        });
    }
    let open = &report.bom.walls_unverified;
    let finishes = &report.bom.finishes_unverified;
    if open.is_empty() && finishes.is_empty() {
        return tools;
    }
    let mut walls = json!({"state": "not_verified"});
    if !open.is_empty() {
        walls["part_count"] = json!(open.len());
        walls["parts"] = json!(open.iter().take(8).collect::<Vec<_>>());
        walls["missing"] = json!(
            "No limit was given for the walls left beside, under and between the holes, pockets, cuts and inward outlines of these parts, so a thin one is not reported: give the workshop() that makes them min_wall=."
        );
    }
    if !finishes.is_empty() {
        walls["finish_count"] = json!(finishes.len());
        walls["finishes"] = json!(finishes.iter().take(8).collect::<Vec<_>>());
        walls["finishes_missing"] = json!(
            "The walls to these chamfers and fillets were not measured, so a thin one is not reported. Measured are finishes of the edge between an end of an extruded part and a side of it or of a cut, and between two straight sides, unless the edge ends at an earlier finish (name edges that meet in one chamfer() or fillet() call) or machining runs out over it at a slant below 30 degrees (let it cross the edge more squarely)."
        );
    }
    tools["walls"] = walls;
    tools
}

fn tools_state(report: &Report) -> Value {
    let open = &report.bom.tools_unverified;
    let stopped =
        (report.issues.iter()).any(|issue| issue.kind == ketchup_program::CHECKS_UNVERIFIED);
    if open.is_empty() && !stopped && !report.checks_pending() {
        return json!({"state": "checked",
            "not_covered": "An outline of a part that only bulges out: how it is sawn or rounded."});
    }
    let missing = if open.is_empty() {
        "The checks of the program have not finished."
    } else {
        "Declare the tools these parts are made with: workshop(drills=[(diameter, reach)], cutters=[(diameter, reach)]). A part changed by subtract(), intersect(), union(), shell() or push_pull() stays unverified: make its recesses with hole(), pocket() or cut(). So does one whose body is no extrusion, and one whose own outline turns inwards along more than the cutters reach: make that rebate or groove with pocket() in the side it is milled from. So does one with a fillet() or chamfer() of an inner corner beside a curve, of one piece (name#1) of a side, or too large for its sides: draw the arc in the profile instead."
    };
    json!({
        "state": if report.checks_pending() { "pending" } else { "not_verified" },
        "part_count": open.len(),
        "parts": open.iter().take(8).collect::<Vec<_>>(),
        "missing": missing,
    })
}

/// Names in `validation` the declared motions whose travel was not checked from
/// end to end: not by the conditions of the program, nor by `asked`, the motion
/// the call itself checks. Not asked for, so named without a verdict.
pub(super) fn name_unchecked_travel(
    validation: &mut Value,
    model: &ProgramModel,
    asked: Option<&ketchup_application::ProgramMotionCheck>,
) {
    let open =
        model.unchecked_travel(asked.map(|asked| (asked.name.as_str(), asked.from, asked.to)));
    if let Some(left) = validation["not_assessed"].as_array_mut() {
        left.retain(|name| name != "motion_travel");
        if !open.is_empty() {
            left.push(json!("motion_travel"));
        }
    }
    validation["motion_travel"] = if open.is_empty() {
        Value::Null
    } else {
        json!({
            "state": "not_assessed",
            "motion_count": open.len(),
            "motions": open.iter().take(8).collect::<Vec<_>>(),
            "missing": "Whether these motions hit anything on the way was not checked beyond the checked ranges: state expect_motion(name) in the program, which every check then settles, or validate with the motion argument over the whole travel.",
        })
    };
}

/// What the checked motions of the program leave out or cannot prove, by its own
/// `unchecked=` and `ignore=`; null when that is nothing.
fn motions_not_proven(exact: Option<&Value>) -> Value {
    let mut open = Vec::new();
    for motion in exact
        .and_then(|exact| exact["motions"].as_array())
        .into_iter()
        .flatten()
    {
        let listed = |field: &str| motion[field].as_array().into_iter().flatten();
        open.extend(listed("unchecked_parts").map(
            |part| json!({"motion": motion["motion"], "parts": [part], "reason": "unchecked_by_the_program"}),
        ));
        open.extend(listed("touching_not_proven").map(|pair| {
            json!({"motion": motion["motion"], "reason": pair["reason"],
                "parts": [pair["moving"]["name"], pair["obstacle"]["name"]]})
        }));
    }
    if open.is_empty() {
        return Value::Null;
    }
    json!({"count": open.len(), "parts": open.iter().take(8).collect::<Vec<_>>(),
        "details": "exact_collisions.motions: unchecked_parts and touching_not_proven of each motion"})
}

/// The verdict of the `thermal_check()` build-ups, and what the open ones miss;
/// null for a program without them. One the report does not hold was not checked.
fn thermal_summary(report: &Report, model: &ProgramModel) -> Value {
    if model.thermal.is_empty() {
        return Value::Null;
    }
    let checks = &report.thermal.buildups;
    let failed = (checks.iter())
        .filter(|check| check.status == "fail")
        .map(|check| check.name.as_str())
        .collect::<Vec<_>>();
    let open = (model.thermal.iter())
        .filter_map(
            |buildup| match checks.iter().find(|c| c.name == buildup.name) {
                Some(check) if check.status == "not_verified" => {
                    Some(json!({"name": check.name, "missing": check.missing}))
                }
                Some(_) => None,
                None => Some(json!({"name": buildup.name,
                    "missing": ["The checks of the program have not finished."]})),
            },
        )
        .collect::<Vec<_>>();
    json!({
        "state": if !failed.is_empty() { "failed" } else if !open.is_empty() { "incomplete" } else { "passed" },
        "buildup_count": model.thermal.len(),
        "failed_count": failed.len(),
        "failed": failed.iter().take(8).collect::<Vec<_>>(),
        "not_verified_count": open.len(),
        "not_verified": open.iter().take(8).collect::<Vec<_>>(),
        "details": "program action=report section=thermal: each build-up with U or R and its limit, inner surface and condensation",
    })
}

/// The verdict of the `snap_fit()` tongues, each in the plastic of its part, and
/// what the open ones miss; null for a program without them. One the report
/// does not hold was not checked.
fn snap_fit_summary(report: &Report, model: &ProgramModel) -> Value {
    if model.snap_fits.is_empty() {
        return Value::Null;
    }
    let checks = &report.snap_fit.tongues;
    let failed = (checks.iter())
        .filter(|check| matches!(check.status, SnapStatus::Fail | SnapStatus::Breaks))
        .map(|check| {
            json!({"name": check.name, "part": check.part, "material": check.material,
                "status": check.status, "passes_in": check.passes_in()})
        })
        .collect::<Vec<_>>();
    let open = (model.snap_fits.iter())
        .filter_map(
            |tongue| match checks.iter().find(|check| check.name == tongue.name) {
                Some(check) if check.status == SnapStatus::NotEvaluated => {
                    Some(json!({"name": check.name, "missing": check.missing}))
                }
                Some(_) => None,
                None => Some(json!({"name": tongue.name,
                    "missing": ["The checks of the program have not finished."]})),
            },
        )
        .collect::<Vec<_>>();
    json!({
        "state": if !failed.is_empty() { "failed" } else if !open.is_empty() { "incomplete" } else { "passed" },
        "method": "estimate_until_a_printed_piece_confirms_it",
        "tongue_count": model.snap_fits.len(),
        "failed_count": failed.len(),
        "failed": failed.iter().take(8).collect::<Vec<_>>(),
        "not_evaluated_count": open.len(),
        "not_evaluated": open.iter().take(8).collect::<Vec<_>>(),
        "details": "program action=report section=snap_fit: each tongue in every known plastic, snapping in and opening apart, with strain, margin and force",
    })
}

/// The measured gaps under 1 mm the program does not say are meant; null without
/// one. Whether each is a slip or meant is open until it is closed or stated.
fn near_gaps(report: &Report) -> Value {
    // The issue past the last one listed names no parts.
    let (pairs, more): (Vec<_>, Vec<_>) = (report.issues.iter())
        .filter(|issue| issue.kind == NEAR_GAP)
        .partition(|issue| !issue.parts.is_empty());
    if pairs.is_empty() && more.is_empty() {
        return Value::Null;
    }
    json!({
        "state": "incomplete",
        "count": pairs.len(),
        "more_left_out": !more.is_empty(),
        "pairs": pairs.iter().take(8).map(|issue| json!({
            "parts": issue.parts, "found": issue.message, "measured": issue.measured,
            "where_mm": issue.where_mm,
        })).collect::<Vec<_>>(),
        "missing": "Whether these gaps are meant: close each, or state it with expect_gap(a, b, mm), which then checks it, or by a joint() of the two with max_gap of at most 1 mm.",
        "details": "program action=report section=issues: every near_gap with its place and hint",
    })
}

/// The parts that touch nothing held or standing on the floor, each with the
/// nearest part within 20 mm that does; null without one. Whether each is a slip
/// or meant is open until it is held or stated to be. Where nothing looked for
/// them, that is said without a verdict.
fn floating_parts(report: &Report, model: &ProgramModel) -> Value {
    if !model.looks_for_floating_parts() && model.parts.iter().any(|part| part.is_solid()) {
        return json!({
            "state": "not_assessed",
            "missing": "Nothing looked for parts that hang in the air: there is no floor(), and no part is grounded or stands on z = 0. State floor(z) for the height the parts stand on, or grounded=True on a part that something outside the program holds.",
        });
    }
    let floating = (report.issues.iter())
        .filter(|issue| issue.kind == "floating_part")
        .collect::<Vec<_>>();
    if floating.is_empty() {
        return Value::Null;
    }
    let names = (floating.iter())
        .flat_map(|issue| issue.parts.iter().map(String::as_str))
        .collect::<BTreeSet<_>>();
    let nearest = |part: &str| {
        (report.relations.iter())
            .filter_map(|relation| {
                let [a, b] = relation.parts.each_ref().map(String::as_str);
                let other = if a == part {
                    b
                } else if b == part {
                    a
                } else {
                    return None;
                };
                let gap = relation.gap_mm.filter(|_| !names.contains(other))?;
                Some((gap, other, relation.approx))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(gap, other, approx)| json!({"part": other, "gap_mm": gap, "approx": approx}))
    };
    json!({
        "state": "incomplete",
        "count": names.len(),
        "parts": floating.iter().take(8).map(|issue| json!({
            "part": issue.parts.first(), "found": issue.message, "where_mm": issue.where_mm,
            "nearest": issue.parts.first().and_then(|part| nearest(part)),
        })).collect::<Vec<_>>(),
        "missing": "What holds these parts: move each onto a part that is held, connect it with a joint(), or state with grounded=True that something outside the program holds it.",
        "details": "program action=report section=issues: every floating_part with its place; section=relations: how far it is from its neighbours",
    })
}

/// The assembly groups whose parts do not all touch and that nothing in the
/// program states as meant; null without one. Whether each is a slip or meant is
/// open until the parts touch or it is stated.
fn disconnected_groups(report: &Report, model: &ProgramModel) -> Value {
    let apart = ketchup_program::unstated_separations(report, model);
    if apart.is_empty() {
        return Value::Null;
    }
    json!({
        "state": "incomplete",
        "count": apart.len(),
        "groups": apart.iter().take(8).map(|group| json!({
            "found": group.issue.message, "where_mm": group.issue.where_mm,
            "set_count": group.sets.len(),
            "sets": group.sets.iter().take(8)
                .map(|set| set.iter().take(8).collect::<Vec<_>>()).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "missing": "Whether these sets are meant to be apart: move them into contact, connect them with a joint() whose max_gap covers the gap, state the gap with expect_gap(a, b, mm), or, where the parts are grouped only to be found together, use group(..., kind=\"logical\").",
        "details": "program action=report section=issues: every disconnected_group with its place and hint",
    })
}

/// The walls at holes under the 3 mm kept where no `min_wall` is declared; null
/// without one. Whether each is a slip or meant is open until it is thicker or
/// stated. One under a declared `min_wall` is in `workshop_tools`.
fn thin_walls(report: &Report, model: &ProgramModel) -> Value {
    let walls = ketchup_program::workshop::undeclared_thin_walls(report, model);
    if walls.is_empty() {
        return Value::Null;
    }
    json!({
        "state": "incomplete",
        "count": walls.len(),
        "walls": walls.iter().take(8).map(|issue| json!({
            "part": issue.parts.first(), "found": issue.message, "measured": issue.measured,
            "where_mm": issue.where_mm,
        })).collect::<Vec<_>>(),
        "missing": "Whether walls this thin at holes are meant: drill shallower, use a thicker part, declare the least wall the workshop keeps with workshop(min_wall=...), or state a single one with accept_limit().",
        "details": "program action=report section=issues: every hole_wall_too_thin and opposing_holes_wall_too_thin with its place and hint",
    })
}

/// What the program itself says is wrong or open in what it makes; null without
/// it. Parts of `alternatives()` made more than once and a tag of `production()`
/// no part carries are open until they are put right; ordered parts it leaves out
/// may be meant and nothing can state so, so they are named without a verdict.
/// Taken from the model, so a report that lists only part of its issues hides none.
fn production(model: &ProgramModel) -> Value {
    let issues = ketchup_program::production_issues(model);
    if issues.is_empty() {
        return Value::Null;
    }
    let (twice, rest): (Vec<_>, Vec<_>) =
        (issues.iter()).partition(|issue| issue.kind == ketchup_program::ALTERNATIVES_COUNTED);
    let (unused, left_out): (Vec<_>, Vec<_>) =
        (rest.into_iter()).partition(|issue| issue.kind == ketchup_program::PRODUCTION_TAG_UNUSED);
    let open = !twice.is_empty() || !unused.is_empty();
    let named = |issues: &[&Issue]| {
        (issues.iter().take(8))
            .map(|issue| {
                json!({"found": issue.message, "part_count": issue.parts.len(),
                    "parts": issue.parts.iter().take(8).collect::<Vec<_>>(), "hint": issue.hint})
            })
            .collect::<Vec<_>>()
    };
    json!({
        "state": if open { "incomplete" } else { "not_assessed" },
        "counted_twice": named(&twice),
        "unused_tags": named(&unused),
        "not_ordered": named(&left_out),
        "details": "program action=report section=issues: production_counts_alternatives, production_tag_unused and production_leaves_out_ordered_parts",
    })
}

/// What the program, or a library helper it calls, warns of with `check()`; null
/// without one. Each is open until it is put right or stated as meant.
/// Taken from the model, so a report that lists only part of its issues hides none.
fn program_warnings(model: &ProgramModel) -> Value {
    let warned = (model.declared_issues.iter())
        .filter(|issue| issue.severity == Severity::Warning)
        .collect::<Vec<_>>();
    if warned.is_empty() {
        return Value::Null;
    }
    json!({
        "state": "incomplete",
        "count": warned.len(),
        "warnings": warned.iter().take(8).map(|issue| json!({
            "found": issue.message, "part_count": issue.parts.len(),
            "parts": issue.parts.iter().take(8).collect::<Vec<_>>(), "hint": issue.hint,
        })).collect::<Vec<_>>(),
        "details": "program action=report section=issues: every program_condition_failed",
    })
}

/// The variables a loop gives another value than the program set, which a later
/// line then uses; null without one. Whether that is meant is open.
fn overwritten_variables(report: &Report) -> Value {
    let found = (report.issues.iter())
        .filter(|issue| issue.kind == ketchup_program::LOOP_OVERWRITES_VARIABLE)
        .collect::<Vec<_>>();
    if found.is_empty() {
        return Value::Null;
    }
    json!({
        "state": "incomplete",
        "count": found.len(),
        "variables": found.iter().take(8)
            .map(|issue| json!({"found": issue.message, "hint": issue.hint})).collect::<Vec<_>>(),
    })
}

/// The values given under a name the program has no parameter of, by the request or
/// kept from before a `param()` was renamed; null without one. The model was built
/// without them, so it is not the one asked for.
fn unused_overrides(report: &Report) -> Value {
    let unused = &report.unused_overrides;
    if unused.is_empty() {
        return Value::Null;
    }
    let names = (report.params.iter())
        .map(|param| param.name.as_str())
        .collect::<Vec<_>>();
    json!({
        "state": "incomplete",
        "count": unused.len(),
        "values": unused.iter().take(8).map(|name| json!({
            "name": name, "found": ketchup_program::unused_override_message(name, &names),
        })).collect::<Vec<_>>(),
        "hint": "The model was built without these values. Apply the program again with overrides that name only its parameters: they replace the stored ones, and {} clears them.",
    })
}

/// Whether the stock the program declares holds every piece, the pieces it does
/// not and those cut more than once for one thing; null when no made part is of a
/// material with `stock()`. Taken from the plans, so a report that lists only part
/// of its issues hides none.
fn cutting_summary(report: &Report) -> Value {
    let state = match report.stock() {
        StockVerdict::None => return Value::Null,
        StockVerdict::Pass => "passed",
        StockVerdict::Fail => "failed",
        StockVerdict::NotVerified => "incomplete",
    };
    let (untried, unfit): (Vec<_>, Vec<_>) = (report.bom.cutting.iter())
        .flat_map(|plan| plan.unplaced.iter().map(move |piece| (plan, piece)))
        .partition(|(_, piece)| piece.past_limit);
    json!({
        "state": state,
        "unplaced_count": unfit.len(),
        "unplaced": unfit.iter().take(8).map(|(plan, piece)| json!({
            "part": piece.part, "material": plan.material,
            "reason": piece.reason, "measured": piece.measured,
        })).collect::<Vec<_>>(),
        "not_tried_count": untried.len(),
        "counted_twice_count": report.bom.cutting_counted_twice.len(),
        "counted_twice": report.bom.cutting_counted_twice.iter().take(8).collect::<Vec<_>>(),
        "details": "program action=report section=cutting: every piece on its bar or sheet, and as unplaced each that no stock() of its material holds",
    })
}

/// Whether the issue says that a check is open, not that it found something. A
/// member that only may not be carried is a warning.
fn leaves_open(issue: &Issue) -> bool {
    issue.kind.ends_with("_unverified")
        || issue.kind == "import_unread"
        || (issue.kind == "member_not_carried" && issue.severity == Severity::Warning)
}

pub(super) fn summary(report: &Report, model: &ProgramModel, exact: Option<&Value>) -> Value {
    let has = |kind: &str| report.issues.iter().any(|issue| issue.kind == kind);
    let exact_complete = exact.is_some_and(|value| value["state"] == "verified");
    let unverified = report.issues.iter().any(leaves_open);
    let thermal = thermal_summary(report, model);
    let snap_fit = snap_fit_summary(report, model);
    let near_gaps = near_gaps(report);
    let floating_parts = floating_parts(report, model);
    let disconnected_groups = disconnected_groups(report, model);
    let thin_walls = thin_walls(report, model);
    let production = production(model);
    let program_warnings = program_warnings(model);
    let overwritten_variables = overwritten_variables(report);
    let unused_overrides = unused_overrides(report);
    let stray_fasteners = stray_fasteners(report);
    let cutting = cutting_summary(report);
    let distances = exact.map(|value| &value["distance_measurements_state"]);
    let distance_incomplete = distances.is_some_and(|value| value == "incomplete");
    let required_exact_distances = !ketchup_program::exact::measured_pairs(model).is_empty();
    // A report that lists only part of itself may have left out a failure,
    // and one whose checks stopped, or still run, checked nothing.
    let partial = report.checks_pending()
        || report.truncated.is_some()
        || has(ketchup_program::REPORT_TRUNCATED)
        || has(ketchup_program::CHECKS_UNVERIFIED);
    let intents = model.expectations.len() + model.motion_conditions.len();
    let dimensions = if intents == 0 {
        "not_requested"
    } else if has("expectation_failed")
        || has(ketchup_program::motion::MOTION_BLOCKED)
        || has("motion_condition_invalid")
    {
        "failed"
    } else if partial
        || has("expectation_unverified")
        || has(ketchup_program::motion::MOTION_UNVERIFIED)
        || (required_exact_distances && (!exact_complete || distance_incomplete))
    {
        "incomplete"
    } else {
        "passed"
    };
    let collision_count = report
        .issues
        .iter()
        .filter(|issue| issue.kind == "collision")
        .count();
    let holes = model
        .parts
        .iter()
        .map(|part| part.finished_holes().count())
        .sum::<usize>();
    let mut not_assessed = vec!["assembly_access", "machine_specific_export"];
    if floating_parts["state"] == "not_assessed" {
        not_assessed.push("floating_parts");
    }
    // workshop() asks for the tool check: a part it does not cover is no pass.
    let tools = if model.workshops.is_empty() {
        not_assessed.push("workshop_tools");
        Value::Null
    } else {
        workshop_tools(report)
    };
    let tools_open = !tools.is_null() && (tools["state"] != "checked" || !tools["walls"].is_null());
    let mut load_state = None;
    let (uncalculated, tags_unused) = (&report.loads.uncalculated, &report.loads.tags_unused);
    // As in Report::statics(): a bearing joint or a declared load asks for the
    // check without members, and a load on no part, on fewer than it names, or
    // on one that takes none of it, and bracing that holds nothing leave it open
    // with them.
    let edge_on = edge_on(report);
    let ignored_bracing = ignored_bracing(report);
    let load_capacity = if report.design.is_empty()
        && report.joints.is_empty()
        && report.loads.unassigned.is_empty()
        && uncalculated.is_empty()
        && tags_unused.is_empty()
        && edge_on.is_null()
        && ignored_bracing.is_null()
    {
        not_assessed.insert(0, "load_capacity");
        Value::Null
    } else {
        let members = report.design.summary();
        let open = report
            .joints
            .iter()
            .filter(|joint| joint.status == "not_verified")
            .map(|joint| json!({"joint": joint.joint, "parts": joint.parts, "missing": joint.missing}))
            .collect::<Vec<_>>();
        let joints_open = open.len();
        let joints_failed = report
            .joints
            .iter()
            .filter(|joint| joint.status == "fail")
            .count();
        let unassigned = report.loads.unassigned.len();
        let state = if members.fail > 0 || joints_failed > 0 {
            "failed"
        } else if members.not_verified > 0
            || joints_open > 0
            || unassigned > 0
            || !uncalculated.is_empty()
            || !tags_unused.is_empty()
            || !edge_on.is_null()
            || !ignored_bracing.is_null()
        {
            "incomplete"
        } else {
            "passed"
        };
        load_state = Some(state);
        json!({
            "state": state,
            "method": "ec5_member_check_computed_not_authorized_design",
            "scope": "load_path_members_and_bearing_joints",
            "loads_considered": "gravity_only",
            "not_checked": ketchup_program::member_check::NOT_CHECKED,
            "members": members.members, "fail": members.fail, "not_verified": members.not_verified,
            "bearing_joints_not_verified": joints_open,
            "joints_open": open.iter().take(8).collect::<Vec<_>>(),
            "bearing_joints_failed": joints_failed,
            "unassigned_loads": unassigned,
            "uncalculated": uncalculated,
            "tags_unused": tags_unused,
            "edge_on": edge_on,
            "ignored_bracing": ignored_bracing,
            "own_weight_uncounted": &report.loads.own_weight.uncounted,
            "own_weight_left_out": &report.loads.own_weight.left_out
        })
    };
    // A requested load, tool, stock, thermal or snap-fit check is part of the
    // verdict: an overloaded member or a missed workshop limit fails it.
    let state = if report.errors > 0
        || load_state == Some("failed")
        || tools["state"] == "failed"
        || cutting["state"] == "failed"
        || thermal["state"] == "failed"
        || snap_fit["state"] == "failed"
    {
        "failed"
    } else if !exact_complete
        || partial
        || unverified
        || !near_gaps.is_null()
        || floating_parts["state"] == "incomplete"
        || !disconnected_groups.is_null()
        || !thin_walls.is_null()
        || production["state"] == "incomplete"
        || !program_warnings.is_null()
        || !overwritten_variables.is_null()
        || !unused_overrides.is_null()
        || !stray_fasteners.is_null()
        || distance_incomplete
        || tools_open
        || cutting["state"] == "incomplete"
        || thermal["state"] == "incomplete"
        || snap_fit["state"] == "incomplete"
        || load_state == Some("incomplete")
    {
        "incomplete"
    } else {
        "passed"
    };
    let mut summary = json!({
        "load_capacity": load_capacity,
        "state": state,
        "program": {"state": "accepted", "method": "starlark_evaluation"},
        "declared_intent": {
            "state": dimensions, "checks": intents,
            "method": "program_constraints_with_available_exact_evidence",
            "scope": "declared_expectations_only",
            "motions_not_proven": motions_not_proven(exact)
        },
        "geometry": {
            "state": if exact_complete { "verified" } else if exact.is_some() { "incomplete" } else { "not_evaluated" },
            "scope": "requested_exact_pairs",
            "reason": if exact.is_none() { json!("exact_check_not_run") } else { Value::Null },
            "not_evaluated": exact.map(|value| &value["not_evaluated"])
        },
        "collisions": {
            "state": if collision_count > 0 { "failed" } else if exact_complete && !report.checks_pending() && !has("collision_unverified") && !has(ketchup_program::CHECKS_UNVERIFIED) && !has(ketchup_program::REPORT_TRUNCATED) { "passed" } else { "incomplete" },
            "count": collision_count,
            "scope": "program_parts_and_requested_exact_pairs"
        },
        "joints_and_holes": {
            "state": if report.checks_pending() { "pending" } else if has(ketchup_program::HOLE_UNVERIFIED) || has(ketchup_program::JOINT_UNVERIFIED) || !stray_fasteners.is_null() { "incomplete" } else { "checked" },
            "method": "declared_geometry_rules",
            "joints": model.joints.len(), "holes": holes,
            "scope": "declared_joints_and_machining_only",
            "exact_manufacturing_verification": "not_evaluated"
        },
        "workshop_tools": tools,
        "cutting": cutting,
        "thermal": thermal,
        "snap_fit": snap_fit,
        "near_gaps": near_gaps,
        "floating_parts": floating_parts,
        "disconnected_groups": disconnected_groups,
        "thin_walls": thin_walls,
        "production": production,
        "program_warnings": program_warnings,
        "overwritten_variables": overwritten_variables,
        "unused_overrides": unused_overrides,
        "stray_fasteners": stray_fasteners,
        "not_assessed": not_assessed
    });
    name_unchecked_travel(&mut summary, model, None);
    summary
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Review run 1754: a hole through what a trim left failed no check, and
    /// one in a part whose shape is not followed read as checked.
    #[test]
    fn a_hole_is_judged_on_the_finished_part_or_not_called_checked() {
        let judged = |shaped: &str, depth: f64| {
            let source = format!(
                "p=box('p',(200,100,30),grounded=True)\n{shaped}\nhole(p,'z+',at=(100,50),diameter=8,depth={depth})\n"
            );
            let (evaluated, report) =
                ketchup_program::run("hole.star", &source, &BTreeMap::new()).unwrap();
            let exact = json!({"state":"verified"});
            let said = summary(&report, &evaluated.model, Some(&exact));
            [&said["state"], &said["joints_and_holes"]["state"]]
                .map(|v| v.as_str().unwrap().to_owned())
        };
        let trim = "trim(p,(0,0,12),(0,0,-1))";
        assert_eq!(judged(trim, 20.0), ["failed", "checked"]);
        assert_eq!(judged(trim, 12.0), ["passed", "checked"]);
        let shell = "shell(p,thickness=5,open=['z-'])";
        assert_eq!(judged(shell, 12.0), ["incomplete", "incomplete"]);
    }

    /// Review run 1755: a joint whose parts' solids were not measured is not
    /// among the checked ones.
    #[test]
    fn a_joint_the_solids_were_not_measured_for_is_not_called_checked() {
        let judged = |cut: &str| {
            let source = format!(
                "post=box('post',(60,60,800),grounded=True)\n{cut}\nbeam=box('beam',(60,60,60),at=(0,0,802),grounded=True)\njoint(post,beam,kind='fixed',max_gap=3)\n"
            );
            let (evaluated, report) =
                ketchup_program::run("joint.star", &source, &BTreeMap::new()).unwrap();
            let exact = json!({"state":"verified"});
            let said = summary(&report, &evaluated.model, Some(&exact));
            [&said["state"], &said["joints_and_holes"]["state"]]
                .map(|v| v.as_str().unwrap().to_owned())
        };
        assert_eq!(judged(""), ["passed", "checked"]);
        let trim = "trim(post,(0,0,700),(0,0,1))";
        assert_eq!(judged(trim), ["incomplete", "incomplete"]);
    }

    #[test]
    fn accepted_program_is_not_exact_validation_and_incomplete_distance_is_not_pass() {
        let (evaluated, report) = ketchup_program::run("check.star", "a=box('a',(10,10,10))\nhole(a,'z+',at=(5,5),diameter=2,depth=2)\nb=box('b',(10,10,10),at=(0,0,660))\nexpect_gap(a,b,650)", &BTreeMap::new()).unwrap();
        let absent = summary(&report, &evaluated.model, None);
        assert_eq!(absent["program"]["state"], "accepted");
        assert_eq!(absent["geometry"]["state"], "not_evaluated");
        assert_eq!(absent["state"], "incomplete");
        assert_eq!(absent["declared_intent"]["state"], "incomplete");
        let exact = json!({"state":"verified", "distance_measurements_state":"incomplete"});
        let partial = summary(&report, &evaluated.model, Some(&exact));
        assert_eq!(partial["state"], "incomplete");
        assert_eq!(partial["declared_intent"]["state"], "incomplete");
        assert_eq!(partial["joints_and_holes"]["holes"], 1);
        assert_eq!(
            partial["joints_and_holes"]["exact_manufacturing_verification"],
            "not_evaluated"
        );
    }

    /// D-3, D-4 (review 2026-10-17): a report that lists only part of itself,
    /// or whose checks stopped, neither passes nor passes the declared intent.
    #[test]
    fn a_shortened_or_unchecked_report_never_passes() {
        let source = "a=box('a',(10,10,10))\nb=box('b',(10,10,10),at=(0,0,660),grounded=True)\nexpect_gap(a,b,650)";
        let (evaluated, report) =
            ketchup_program::run("apart.star", source, &BTreeMap::new()).unwrap();
        let exact = json!({"state":"verified", "distance_measurements_state":"complete"});
        let whole = summary(&report, &evaluated.model, Some(&exact));
        assert_eq!(whole["state"], "passed", "{whole}");
        assert_eq!(whole["declared_intent"]["state"], "passed");
        let stopped = ketchup_program::ProgramError {
            code: "check_deadline",
            message: "out of time".to_owned(),
            location: None,
        };
        for (name, partial) in [
            ("shortened", report.first(0, 0)),
            (
                "unfinished",
                ketchup_program::Report::unfinished(&evaluated, &stopped),
            ),
        ] {
            let partial = summary(&partial, &evaluated.model, Some(&exact));
            assert_eq!(partial["state"], "incomplete", "{name}: {partial}");
            assert_eq!(
                partial["declared_intent"]["state"], "incomplete",
                "{name}: {partial}"
            );
        }
    }

    /// A program that names its tools asks for the tool check: a part it does
    /// not cover leaves the summary incomplete, and says which part.
    #[test]
    fn a_part_the_declared_tools_were_not_checked_for_is_no_pass() {
        let exact = json!({"state":"verified", "distance_measurements_state":"complete"});
        let summarized = |workshop: &str, recess: &str| {
            let source = format!(
                "{workshop}\np = box('plate', (200, 100, 18), at = (1000, 0, 0), material = 'MDF', grounded = True)\n{recess}"
            );
            let (evaluated, report) =
                ketchup_program::run("tools.star", &source, &BTreeMap::new()).unwrap();
            assert_eq!(report.errors, 0, "{:?}", report.issues);
            summary(&report, &evaluated.model, Some(&exact))
        };
        let tools =
            "workshop(drills = [(5, 40), (8, 12)], cutters = [(8, 20), (12, 40)], min_wall = 4)";
        let seat =
            "subtract(p, box('t', (60, 40, 10), at = (1050, 30, 9), tool = True), name = 'seat')";
        let bored = "hole(p, 'z+', at = (50, 50), diameter = 5, depth = 10)";

        let open = summarized(tools, seat);
        assert_eq!(open["state"], "incomplete", "{open:#}");
        assert_eq!(open["workshop_tools"]["state"], "not_verified");
        assert_eq!(open["workshop_tools"]["part_count"], 1);
        assert_eq!(open["workshop_tools"]["parts"], json!(["plate"]));

        let checked = summarized(tools, bored);
        assert_eq!(checked["state"], "passed", "{checked:#}");
        assert_eq!(checked["workshop_tools"]["state"], "checked");

        // A check that did not run found no part unverified, and none checked.
        let source = format!("{tools}\np = box('plate', (200, 100, 18), grounded = True)\n{bored}");
        let (evaluated, _) = ketchup_program::run("tools.star", &source, &BTreeMap::new()).unwrap();
        let stopped = ketchup_program::ProgramError {
            code: "check_deadline",
            message: "out of time".to_owned(),
            location: None,
        };
        let report = ketchup_program::Report::unfinished(&evaluated, &stopped);
        let stopped = summary(&report, &evaluated.model, Some(&exact));
        assert_eq!(stopped["workshop_tools"]["state"], "not_verified");
        assert_eq!(stopped["workshop_tools"]["part_count"], 0);

        // Without workshop() the check was not asked for: no verdict, but named.
        let unasked = summarized("", bored);
        assert_eq!(unasked["state"], "passed", "{unasked:#}");
        assert_eq!(unasked["workshop_tools"], Value::Null);
        let left = unasked["not_assessed"].as_array().unwrap();
        assert!(left.contains(&json!("workshop_tools")), "{unasked:#}");
    }

    /// Review run 1796: a slot too narrow for every cutter failed when `cut()`
    /// made it, and passed when it was drawn in the outline.
    #[test]
    fn a_slot_in_the_outline_gets_the_verdict_of_the_same_cut() {
        let exact = json!({"state":"verified", "distance_measurements_state":"complete"});
        let summarized = |part: &str| {
            let source = format!(
                "workshop(drills = [(5, 40)], cutters = [(8, 40)], corner_radius = 4, min_wall = 4)\n{part}"
            );
            let (evaluated, report) =
                ketchup_program::run("slot.star", &source, &BTreeMap::new()).unwrap();
            assert_eq!(report.errors, 0, "{:?}", report.issues);
            summary(&report, &evaluated.model, Some(&exact))
        };
        let plate = "p = box('plate', (200, 100, 18), grounded = True)\n";
        let cut = format!(
            "{plate}cut(p, profile = [(97, 60), (103, 60), (103, 101), (97, 101)], through = True, name = 'slot')\n"
        );
        let drawn = |distance: u32, right: u32| {
            format!(
                "extrude('plate', profile = [(0, 0), (200, 0), (200, 100), ({right}, 100), ({right}, 60), (97, 60), (97, 100), (0, 100)], distance = {distance}, grounded = True)\n"
            )
        };
        for source in [cut, drawn(18, 103)] {
            let failed = summarized(&source);
            assert_eq!(failed["state"], "failed", "{failed:#}");
            let tools = &failed["workshop_tools"];
            assert_eq!(
                tools["limits_missed"]["issues"],
                json!({"cutter_too_wide": 1})
            );
        }
        for source in [plate.to_owned(), drawn(18, 105)] {
            let passed = summarized(&source);
            assert_eq!(passed["state"], "passed", "{passed:#}");
            assert_eq!(passed["workshop_tools"]["state"], "checked");
        }
        // Longer than the cutter reaches: not known how it is made, so no pass.
        let open = summarized(&drawn(900, 105));
        assert_eq!(open["state"], "incomplete", "{open:#}");
        assert_eq!(open["workshop_tools"]["state"], "not_verified");
        assert_eq!(open["workshop_tools"]["parts"], json!(["plate"]));
    }

    /// Review run 1798: an inner corner rounded to the cutter's radius with
    /// `fillet()` failed, and passed when the same arc was drawn in the profile.
    #[test]
    fn a_filleted_inner_corner_gets_the_verdict_of_the_same_arc() {
        let exact = json!({"state":"verified", "distance_measurements_state":"complete"});
        let summarized = |corner: &str, finish: &str| {
            let source = format!(
                "workshop(drills = [(5, 40)], cutters = [(8, 40)], min_wall = 4)
p = extrude('plate', profile = [['a', (0, 0), (200, 0)], ['b', (200, 0), (200, 40)], {corner}, ['e', (60, 100), (0, 100)], ['f', (0, 100), (0, 0)]], distance = 18, grounded = True)
{finish}"
            );
            let (evaluated, report) =
                ketchup_program::run("corner.star", &source, &BTreeMap::new()).unwrap();
            assert_eq!(report.errors, 0, "{:?}", report.issues);
            summary(&report, &evaluated.model, Some(&exact))
        };
        let sharp = "['c', (200, 40), (60, 40)], ['d', (60, 40), (60, 100)]";
        let drawn = "['c', (200, 40), (64, 40)], ['r', (64, 40), (60, 44), {'center': (64, 44), 'clockwise': True}], ['d', (60, 44), (60, 100)]";
        let fillet =
            |radius: u32| format!("fillet(p, edges = [['c', 'd']], radius = {radius}, name = 'i')");
        for (corner, finish) in [(drawn, String::new()), (sharp, fillet(4))] {
            let passed = summarized(corner, &finish);
            assert_eq!(passed["state"], "passed", "{passed:#}");
            assert_eq!(passed["workshop_tools"]["state"], "checked");
        }
        for finish in [String::new(), fillet(2)] {
            let failed = summarized(sharp, &finish);
            assert_eq!(failed["state"], "failed", "{failed:#}");
            assert_eq!(
                failed["workshop_tools"]["limits_missed"]["issues"],
                json!({"inner_corner_too_tight": 1})
            );
        }
        let open = summarized(sharp, &fillet(4).replace("'c'", "'c#1'"));
        assert_eq!(open["state"], "incomplete", "{open:#}");
        assert_eq!(open["workshop_tools"]["state"], "not_verified");
    }

    /// Review run 1722: with tools but no `min_wall`, 0.5 mm left under a
    /// pocket gave no warning and the summary passed.
    #[test]
    fn walls_without_a_declared_limit_are_no_pass() {
        let exact = json!({"state":"verified", "distance_measurements_state":"complete"});
        let pocket = "pocket(p, 'z+', rect = (50, 30, 110, 70), depth = 17.5, id = 'seat')";
        let bore = "hole(p, 'z+', at = (50, 50), diameter = 5, depth = 10)";
        let summarized = |shops: &str, machining: &str| {
            let source = format!(
                "{shops}\np = box('plate', (200, 100, 18), material = 'MDF', grounded = True)\n{machining}"
            );
            let (evaluated, report) =
                ketchup_program::run("walls.star", &source, &BTreeMap::new()).unwrap();
            let thin = (report.issues.iter())
                .filter(|issue| issue.kind == ketchup_program::workshop::WALL_TOO_THIN)
                .map(|issue| issue.message.clone())
                .collect::<Vec<_>>();
            (summary(&report, &evaluated.model, Some(&exact)), thin)
        };
        let shop = |rest: &str| {
            format!("workshop(drills = [(5, 40)], cutters = [(8, 20)], corner_radius = 4{rest})")
        };
        let others = shop(", min_wall = 4, materials = 'steel'");
        for (shops, machining) in [
            (shop(""), pocket),
            (shop(""), bore),
            // The limit of another material's workshop is not this part's.
            (format!("{others}\n{}", shop("")), pocket),
        ] {
            let (open, thin) = summarized(&shops, machining);
            assert_eq!(thin, Vec::<String>::new());
            assert_eq!(open["state"], "incomplete", "{open:#}");
            let tools = &open["workshop_tools"];
            assert_eq!(tools["state"], "checked", "{open:#}");
            assert_eq!(tools["walls"]["state"], "not_verified", "{open:#}");
            assert_eq!(tools["walls"]["part_count"], 1);
            assert_eq!(tools["walls"]["parts"], json!(["plate"]));
            let missing = tools["walls"]["missing"].as_str().unwrap();
            assert!(missing.contains("min_wall"), "{missing}");
        }
        // With the limit the thin floor is measured, and nothing is open.
        let (given, thin) = summarized(&shop(", min_wall = 4"), pocket);
        assert_eq!(thin.len(), 1, "{thin:?}");
        assert!(thin[0].contains("0.5 mm") && thin[0].contains("at least 4 mm"));
        assert_eq!(given["workshop_tools"]["walls"], Value::Null);
        assert_eq!(given["state"], "failed", "{given:#}");
        // A part without machining has no wall to ask about.
        let (plain, _) = summarized(&shop(""), "");
        assert_eq!(plain["state"], "passed", "{plain:#}");
        assert_eq!(plain["workshop_tools"]["walls"], Value::Null);
    }

    /// Review run 1723: 0.7 mm left between a pocket and a chamfer passed.
    #[test]
    fn a_thin_wall_at_a_chamfer_is_reported_or_no_pass() {
        let exact = json!({"state":"verified", "distance_measurements_state":"complete"});
        let summarized = |part: &str| {
            let source = format!(
                "workshop(drills = [(5, 40)], cutters = [(8, 20)], corner_radius = 4, min_wall = 4)\n{part}"
            );
            let (evaluated, report) =
                ketchup_program::run("bevel.star", &source, &BTreeMap::new()).unwrap();
            assert_eq!(report.errors, 0, "{:?}", report.issues);
            let thin = (report.issues.iter())
                .filter(|issue| issue.kind == ketchup_program::workshop::WALL_TOO_THIN)
                .map(|issue| issue.message.clone())
                .collect::<Vec<_>>();
            (summary(&report, &evaluated.model, Some(&exact)), thin)
        };
        let plate = "p = box('plate', (200, 100, 18), grounded = True)\n";
        let seat = "pocket(p, 'z+', rect = (50, 6.5, 110, 40), depth = 13.5, id = 'seat')\n";
        let bevel = "chamfer(p, edges = [['z-', 'y-']], distance = 10, name = 'bevel')\n";
        let (measured, thin) = summarized(&format!("{plate}{bevel}{seat}"));
        assert_eq!(thin.len(), 1, "{thin:?}");
        assert!(thin[0].contains("seat and bevel") && thin[0].contains("0.707 mm"));
        assert_eq!(measured["workshop_tools"]["walls"], Value::Null);
        assert_eq!(measured["state"], "failed", "{measured:#}");
        assert_eq!(
            summarized(&format!("{plate}{seat}")).1,
            Vec::<String>::new()
        );

        // Named on one side, a fillet runs on round smooth corners (run 1724).
        let round = "p = extrude('plate', profile = round_corners([[0, 0], [200, 0], [200, 100], [0, 100]], 20), distance = 18, grounded = True)\nfillet(p, edges = [['end', 'segment1']], radius = 3, name = 'ease')\nhole(p, 'end', at = (192.5, 50), diameter = 5, depth = 9, id = 'h')\n";
        let (_, thin) = summarized(round);
        assert_eq!(thin.len(), 1, "{thin:?}");
        assert!(thin[0].contains("h and ease in plate: 2 mm"), "{thin:?}");

        // A groove open at the far side hid the wall at its end (run 1725).
        for start in [20, -1] {
            let groove = round.replace(
                "hole(p, 'end', at = (192.5, 50), diameter = 5, depth = 9, id = 'h')",
                &format!("pocket(p, 'end', rect = ({start}, 45, 195, 55), depth = 9, id = 'h')"),
            );
            let (failed, thin) = summarized(&groove);
            assert_eq!(failed["state"], "failed", "{failed:#}");
            assert_eq!(thin.len(), 1, "{thin:?}");
            assert!(thin[0].contains("h and ease in plate: 2 mm"), "{thin:?}");
        }

        // An edge between a line and an arc: named, and no pass.
        let half = "p = extrude('plate', profile = [['bow', [100, 0], [0, 0], {'center': (50, 0), 'clockwise': False}], ['flat', [0, 0], [100, 0]]], distance = 18, grounded = True)\nfillet(p, edges = [['bow', 'flat']], radius = 2, name = 'ease')\nhole(p, 'end', at = (50, 20), diameter = 5, depth = 9)\n";
        let (open, _) = summarized(half);
        assert_eq!(open["state"], "incomplete", "{open:#}");
        let walls = &open["workshop_tools"]["walls"];
        assert_eq!(walls["state"], "not_verified", "{open:#}");
        assert_eq!(walls["finishes"], json!(["ease in plate"]));
        assert_eq!(walls["parts"], Value::Null);
    }

    /// Review run 1726: 2 mm left where the workshop keeps 4 gave a warning,
    /// `checked` tools and a passed summary.
    #[test]
    fn a_missed_workshop_limit_fails_the_summary() {
        let exact = json!({"state":"verified", "distance_measurements_state":"complete"});
        let evaluate = |least: f64, machining: &str| {
            let source = format!(
                "workshop(drills = [(5, 12), (6, 40)], cutters = [(8, 6)], corner_radius = 1, min_wall = {least})\np = box('plate', (200, 100, 18), grounded = True)\n{machining}"
            );
            ketchup_program::run("missed.star", &source, &BTreeMap::new()).unwrap()
        };
        let bore = |at: &str, d: u32, depth: f64| {
            format!("hole(p, 'z+', at = ({at}), diameter = {d}, depth = {depth})\n")
        };
        let pocket = |width: u32, depth: u32| {
            format!(
                "pocket(p, 'z+', rect = (50, 30, 90, {}), depth = {depth})\n",
                30 + width
            )
        };
        let facing = "hole(p, 'z+', at = (50, 50), diameter = 5, depth = 7.5)\nhole(p, 'z-', at = (50, 50), diameter = 5, depth = 7.5)\n";
        // As wide as the plate, in 6 mm grooves (review run 1743).
        let bent = "cut(p, profile = [(40, 20), (120, 20), (120, 26), (46, 26), (46, 80), (40, 80)], depth = 5, name = 'bent')\n";
        // Out at both edges of the plate (review run 1744).
        let across = "cut(p, profile = [(-1, 30), (201, 30), (201, 36), (-1, 36)], depth = 5, name = 'across')\n";
        // Shorter in the plate than it is wide (review run 1745).
        let notch = "pocket(p, 'z+', rect = (50, -1, 56, 3), depth = 5)\n";
        for (least, machining, kind) in [
            (4.0, bore("50, 4.5", 5, 10.0), "wall_too_thin"),
            (4.0, bore("50, 50", 7, 10.0), "drill_missing"),
            (4.0, bore("50, 50", 5, 13.0), "tool_too_short"),
            (4.0, pocket(6, 5), "cutter_too_wide"),
            (4.0, bent.to_owned(), "cutter_too_wide"),
            (4.0, across.to_owned(), "cutter_too_wide"),
            (4.0, notch.to_owned(), "cutter_too_wide"),
            (4.0, pocket(40, 5), "inner_corner_too_tight"),
            (7.0, bore("50, 50", 5, 12.0), "hole_wall_too_thin"),
            (4.0, facing.to_owned(), "opposing_holes_wall_too_thin"),
        ] {
            let (evaluated, report) = evaluate(least, &machining);
            assert_eq!(report.errors, 0, "{:?}", report.issues);
            let failed = summary(&report, &evaluated.model, Some(&exact));
            assert_eq!(failed["state"], "failed", "{kind}: {failed:#}");
            let tools = &failed["workshop_tools"];
            assert_eq!(tools["state"], "failed", "{kind}: {failed:#}");
            assert_eq!(tools["limits_missed"]["issues"], json!({kind: 1}));
            assert_eq!(tools["limits_missed"]["parts"], json!(["plate"]));
            // A list cut short does not hide it.
            let short = summary(&report.first(0, 0), &evaluated.model, Some(&exact));
            assert_eq!(short["state"], "failed", "{kind}: {short:#}");
        }
        // 2.5 mm behind the hole is under the 3 mm kept without a workshop,
        // but not under what this one declares; 1.5 mm is.
        for (depth, state) in [(15.5, "passed"), (16.5, "failed")] {
            let (evaluated, report) = evaluate(2.0, &bore("50, 50", 6, depth));
            assert!(
                (report.issues.iter()).any(|issue| issue.kind == "hole_wall_too_thin"),
                "{:?}",
                report.issues
            );
            let summary = summary(&report, &evaluated.model, Some(&exact));
            assert_eq!(summary["state"], state, "{summary:#}");
        }
        // What is known to be wrong stands beside what is not known.
        let seat = "subtract(p, box('t', (60, 40, 10), at = (120, 30, 9), tool = True))\n";
        let (evaluated, report) = evaluate(4.0, &format!("{}{seat}", bore("50, 50", 7, 10.0)));
        let mixed = summary(&report, &evaluated.model, Some(&exact));
        assert_eq!(mixed["state"], "failed", "{mixed:#}");
        assert_eq!(mixed["workshop_tools"]["parts"], json!(["plate"]));
        assert_eq!(
            mixed["workshop_tools"]["limits_missed"]["issues"],
            json!({"drill_missing": 1})
        );
    }

    /// Review run 2040: a bar longer than every declared stock was measured and
    /// reported, and the summary passed without a word of it.
    #[test]
    fn a_piece_no_declared_stock_holds_fails_the_summary() {
        let exact = json!({"state":"verified", "distance_measurements_state":"complete"});
        let evaluate = |source: &str| {
            let (evaluated, report) =
                ketchup_program::run("stock.star", source, &BTreeMap::new()).unwrap();
            assert_eq!(report.errors, 0, "{:?}", report.issues);
            (evaluated, report)
        };
        let bar = |length: u32| {
            format!(
                "bar_stock('KVH', [6000], kerf = 4)\nbox('stud', ({length}, 60, 120), material = 'KVH', grounded = True)"
            )
        };
        let board = |width: u32| {
            format!(
                "sheet_stock('OSB', [(2500, 1250)])\nbox('panel', (2000, {width}, 18), material = 'OSB', grounded = True)"
            )
        };
        let longest = json!({"value": 6500.0, "unit": "mm", "required": {"comparison": "<=", "value": 6000.0}});
        for (source, part, measured) in [
            (bar(6500), "stud", longest),
            (board(1300), "panel", Value::Null),
        ] {
            let (evaluated, mut report) = evaluate(&source);
            let failed = summary(&report, &evaluated.model, Some(&exact));
            assert_eq!(failed["state"], "failed", "{failed:#}");
            assert_eq!(report.exit_code(), 1, "{source}");
            let cutting = &failed["cutting"];
            assert_eq!(cutting["state"], "failed", "{failed:#}");
            assert_eq!(cutting["unplaced_count"], 1);
            assert_eq!(cutting["unplaced"][0]["part"], part);
            assert_eq!(cutting["unplaced"][0]["measured"], measured);
            // A list cut short does not hide it.
            let short = summary(&report.first(0, 0), &evaluated.model, Some(&exact));
            assert_eq!(short["state"], "failed", "{short:#}");
            assert_eq!(short["cutting"], *cutting);
            // Left out for the number of pieces alone, it is not known to miss.
            report.bom.cutting[0].unplaced[0].past_limit = true;
            let open = summary(&report, &evaluated.model, Some(&exact));
            assert_eq!(open["state"], "incomplete", "{open:#}");
            assert_eq!(report.exit_code(), 3);
            assert_eq!(open["cutting"]["unplaced_count"], 0);
            assert_eq!(open["cutting"]["not_tried_count"], 1);
        }
        let unstocked = "box('stud', (6500, 60, 120), material = 'KVH', grounded = True)";
        for (source, state) in [
            (bar(6000), json!("passed")),
            (board(1250), json!("passed")),
            (unstocked.to_owned(), Value::Null),
        ] {
            let (evaluated, report) = evaluate(&source);
            let passed = summary(&report, &evaluated.model, Some(&exact));
            assert_eq!(passed["state"], "passed", "{passed:#}");
            assert_eq!(passed["cutting"]["state"], state, "{passed:#}");
            assert_eq!(report.exit_code(), 0);
        }
    }

    /// Review run 1730: a thin wall that is meant kept the program failed for
    /// good, unless the limit was given up for every part.
    #[test]
    fn an_accepted_limit_passes_and_hides_no_other() {
        let exact = json!({"state":"verified", "distance_measurements_state":"complete"});
        let window = |part: &str, depth: f64| {
            format!(
                "pocket({part}, 'z+', rect = (50, 30, 110, 70), depth = {depth}, id = 'window')\n"
            )
        };
        let accept = "accept_limit(panel, 'window', kind = 'wall_too_thin', side = 'under', value = 2, reason = 'light shines through')\n";
        let summarized = |machining: &str| {
            let source = format!(
                "workshop(drills = [(5, 40)], cutters = [(8, 20)], corner_radius = 4, min_wall = 4)\npanel = box('panel', (200, 100, 18), material = 'MDF', grounded = True)\nother = box('other', (200, 100, 18), at = (0, 500, 0), material = 'MDF', grounded = True)\n{machining}"
            );
            let (evaluated, report) =
                ketchup_program::run("meant.star", &source, &BTreeMap::new()).unwrap();
            assert_eq!(report.errors, 0, "{:?}", report.issues);
            let kinds = (report.issues.iter())
                .map(|issue| issue.kind)
                .collect::<Vec<_>>();
            (summary(&report, &evaluated.model, Some(&exact)), kinds)
        };
        let meant = window("panel", 16.0);
        assert_eq!(summarized(&meant).0["state"], "failed");

        let (passed, kinds) = summarized(&format!("{meant}{accept}"));
        assert_eq!(kinds, Vec::<&str>::new());
        assert_eq!(passed["state"], "passed", "{passed:#}");
        let tools = &passed["workshop_tools"];
        assert_eq!(tools["state"], "checked");
        assert_eq!(
            tools["limits_accepted"],
            json!({"count": 1, "accepted": [{
                "part": "panel", "operations": ["window"], "kind": "wall_too_thin",
                "side": "under", "value_mm": 2.0, "reason": "light shines through",
                "measured_mm": 2.0, "wall_to": "z-", "limit_mm": 4.0,
            }]})
        );

        // Nor is a second wall beside a pocket with the first (review run 1803).
        let beside = |right: f64| {
            format!(
                "pocket(panel, 'z+', rect = (1, 30, {right}, 70), depth = 10, id = 'window')\n{}",
                accept
                    .replace("'under'", "'beside'")
                    .replace("value = 2", "value = 1")
            )
        };
        assert_eq!(summarized(&beside(180.0)).0["state"], "passed");
        let (failed, kinds) = summarized(&beside(198.5));
        assert_eq!(kinds, ["wall_too_thin"]);
        assert_eq!(failed["state"], "failed", "{failed:#}");
        let tools = &failed["workshop_tools"];
        assert_eq!(tools["limits_missed"]["parts"], json!(["panel"]));
        assert_eq!(tools["limits_accepted"]["accepted"][0]["wall_to"], "x-");

        // The same floor in the other part was not accepted.
        let (failed, _) = summarized(&format!("{meant}{accept}{}", window("other", 16.0)));
        assert_eq!(failed["state"], "failed", "{failed:#}");
        let tools = &failed["workshop_tools"];
        assert_eq!(tools["limits_missed"]["parts"], json!(["other"]));
        assert_eq!(tools["limits_accepted"]["count"], 1);
        // Nor is a thinner one in this part.
        let (failed, _) = summarized(&format!("{}{accept}", window("panel", 16.5)));
        assert_eq!(failed["state"], "failed", "{failed:#}");
        assert_eq!(failed["workshop_tools"]["limits_accepted"], Value::Null);
        // One that accepts nothing any more is told.
        let (kept, kinds) = summarized(&format!("{}{accept}", window("panel", 10.0)));
        assert_eq!(kinds, ["accepted_limit_unused"]);
        assert_eq!(kept["state"], "passed", "{kept:#}");
    }

    /// Review run 1731: once a cutter's reach was accepted, sharp corners that
    /// were never checked gave a passed summary.
    #[test]
    fn an_accepted_reach_does_not_pass_the_corners() {
        let exact = json!({"state":"verified", "distance_measurements_state":"complete"});
        let summarized = |reach: u32, accept: &str| {
            let source = format!(
                "workshop(drills = [(5, 40)], cutters = [(8, {reach})], corner_radius = 1, min_wall = 4)\npanel = box('panel', (200, 100, 18), material = 'MDF', grounded = True)\npocket(panel, 'z+', rect = (50, 30, 110, 70), depth = 12, id = 'window')\n{accept}"
            );
            let (evaluated, report) =
                ketchup_program::run("reach.star", &source, &BTreeMap::new()).unwrap();
            assert_eq!(report.errors, 0, "{:?}", report.issues);
            summary(&report, &evaluated.model, Some(&exact))
        };
        let reach = "accept_limit(panel, 'window', kind = 'tool_too_short', value = 12, reason = 'long cutter borrowed')\n";
        let corners = "accept_limit(panel, 'window', kind = 'inner_corner_too_tight', value = 4, reason = 'insert is rounded')\n";
        for failed in [summarized(12, ""), summarized(10, reach)] {
            assert_eq!(failed["state"], "failed", "{failed:#}");
            assert_eq!(
                failed["workshop_tools"]["limits_missed"]["issues"],
                json!({"inner_corner_too_tight": 1})
            );
        }
        let passed = summarized(10, &format!("{reach}{corners}"));
        assert_eq!(passed["state"], "passed", "{passed:#}");
        let accepted = &passed["workshop_tools"]["limits_accepted"];
        assert_eq!(accepted["count"], 2);
        assert_eq!(
            accepted["accepted"][0]["assumes"],
            "a d8 cutter that reaches 12 mm"
        );
    }

    /// Review run 1728: 1 mm left between a face bore and an edge dowel gave no
    /// warning and a passed summary.
    #[test]
    fn a_thin_wall_between_holes_at_an_angle_fails_the_summary() {
        let exact = json!({"state":"verified", "distance_measurements_state":"complete"});
        let summarized = |across: f64| {
            let source = format!(
                "workshop(drills = [(5, 40), (8, 80)], cutters = [(8, 20)], corner_radius = 4, min_wall = 4)\np = box('plate', (200, 100, 18), grounded = True)\nhole(p, 'z+', at = (50, 50), diameter = 5, depth = 10, id = 'bore')\nhole(p, 'x-', at = ({across}, 9), diameter = 8, depth = 60, id = 'dowel')"
            );
            let (evaluated, report) =
                ketchup_program::run("angle.star", &source, &BTreeMap::new()).unwrap();
            assert_eq!(report.errors, 0, "{:?}", report.issues);
            let thin = (report.issues.iter())
                .filter(|issue| issue.kind == ketchup_program::workshop::WALL_TOO_THIN)
                .map(|issue| issue.message.clone())
                .collect::<Vec<_>>();
            (summary(&report, &evaluated.model, Some(&exact)), thin)
        };
        let (control, thin) = summarized(65.0);
        assert_eq!(thin, Vec::<String>::new());
        assert_eq!(control["state"], "passed", "{control:#}");
        let (failed, thin) = summarized(57.5);
        assert_eq!(failed["state"], "failed", "{thin:?} {failed:#}");
        assert_eq!(failed["workshop_tools"]["state"], "failed", "{failed:#}");
        assert_eq!(thin.len(), 1, "{thin:?}");
        assert!(
            thin[0].contains("bore and dowel in plate: 1 mm") && thin[0].contains("at least 4 mm"),
            "{thin:?}"
        );
    }

    /// Review run 1785: a `thermal_check()` without the outdoor temperature is
    /// not verified, and the summary passed without a word of it.
    #[test]
    fn an_open_thermal_check_is_no_pass_and_says_what_is_missing() {
        let exact = json!({"state":"verified", "distance_measurements_state":"complete"});
        let evaluate = |wool: u32, climate: &str| {
            let source = format!(
                "site('SK')
box('block', (100, 100, 100), grounded = True)
thermal_check('wall S', element = 'wall', layers = [
    {{'name': 'plaster', 'thickness': 15, 'lambda': 0.75, 'mu': 10}},
    {{'name': 'masonry', 'thickness': 240, 'lambda': 0.30, 'mu': 10}},
    {{'name': 'wool', 'thickness': {wool}, 'lambda': 0.04, 'mu': 1}},
], theta_i = 20, phi_i = 50, phi_e = 84{climate})"
            );
            ketchup_program::run("wall.star", &source, &BTreeMap::new()).unwrap()
        };
        let outside = ", theta_e = -15";
        for (wool, climate, state) in [
            (160, "", "incomplete"),
            (160, outside, "passed"),
            (20, outside, "failed"),
        ] {
            let (evaluated, report) = evaluate(wool, climate);
            let said = summary(&report, &evaluated.model, Some(&exact));
            assert_eq!(said["state"], state, "{said:#}");
            let thermal = &said["thermal"];
            assert_eq!(thermal["state"], state, "{said:#}");
            assert_eq!(thermal["buildup_count"], 1);
            if state == "incomplete" {
                assert_eq!(thermal["not_verified"][0]["name"], "wall S");
                let missing = thermal["not_verified"][0]["missing"].to_string();
                assert!(missing.contains("theta_e"), "{missing}");
            } else {
                assert_eq!(thermal["not_verified"], json!([]));
            }
            // A list cut short does not hide it.
            let short = summary(&report.first(0, 0), &evaluated.model, Some(&exact));
            assert_eq!(short["thermal"], *thermal);
        }

        // Checks that stopped computed no build-up, and passed none.
        let (evaluated, _) = evaluate(160, outside);
        let stopped = ketchup_program::ProgramError {
            code: "check_deadline",
            message: "out of time".to_owned(),
            location: None,
        };
        let report = ketchup_program::Report::unfinished(&evaluated, &stopped);
        let said = summary(&report, &evaluated.model, Some(&exact));
        assert_eq!(said["thermal"]["state"], "incomplete", "{said:#}");
        assert_eq!(said["thermal"]["not_verified"][0]["name"], "wall S");

        // Not asked for.
        let (evaluated, report) =
            ketchup_program::run("box.star", "box('a', (10, 10, 10))", &BTreeMap::new()).unwrap();
        let said = summary(&report, &evaluated.model, Some(&exact));
        assert_eq!(said["thermal"], Value::Null);
        assert_eq!(said["state"], "passed", "{said:#}");
    }

    /// A tongue that breaks fails the summary, one printed in an unknown
    /// direction leaves it open, and only one that holds passes.
    #[test]
    fn a_snap_fit_tongue_passes_only_when_it_was_evaluated_and_holds() {
        let exact = json!({"state":"verified", "distance_measurements_state":"complete"});
        let evaluate = |plastic: &str, layers: &str| {
            let source = format!(
                "clip = extrude('clip', profile = [(-20, -10), (20, -10), (20, 0), (1, 0), (1, 10.6), (0, 10.6), (0, 0), (-20, 0)], distance = 8, material = '{plastic}', grounded = True)
snap_fit('lid', clip, root = (0, 0, 4), tip = (0, 9.6, 4), bend = (1, 0, 0), deflection = 0.7, repeated = False{layers})"
            );
            ketchup_program::run("clip.star", &source, &BTreeMap::new()).unwrap()
        };
        let across = ", layers = (0, 1, 0)";
        for (plastic, layers, state) in [
            ("PC-FR", "", "incomplete"),
            ("PLA", across, "incomplete"),
            ("PC-FR", across, "failed"),
            ("PETG HF", across, "passed"),
        ] {
            let (evaluated, report) = evaluate(plastic, layers);
            let said = summary(&report, &evaluated.model, Some(&exact));
            assert_eq!(said["state"], state, "{said:#}");
            let tongues = &said["snap_fit"];
            assert_eq!(tongues["state"], state, "{said:#}");
            assert_eq!(tongues["tongue_count"], 1);
            if state == "failed" {
                assert_eq!(tongues["failed"][0]["name"], "lid");
                assert_eq!(
                    tongues["failed"][0]["passes_in"],
                    json!(["ASA", "PETG HF"]),
                    "{said:#}"
                );
            }
            if state == "incomplete" {
                let missing = tongues["not_evaluated"][0]["missing"].to_string();
                let named = if plastic == "PLA" { "PLA" } else { "layers=" };
                assert!(missing.contains(named), "{missing}");
            }
            // A list cut short does not hide it.
            let short = summary(&report.first(0, 0), &evaluated.model, Some(&exact));
            assert_eq!(short["snap_fit"], *tongues);
        }

        // Checks that stopped bent no tongue, and passed none.
        let (evaluated, _) = evaluate("PETG HF", across);
        let stopped = ketchup_program::ProgramError {
            code: "check_deadline",
            message: "out of time".to_owned(),
            location: None,
        };
        let report = ketchup_program::Report::unfinished(&evaluated, &stopped);
        let said = summary(&report, &evaluated.model, Some(&exact));
        assert_eq!(said["snap_fit"]["state"], "incomplete", "{said:#}");
        assert_eq!(said["snap_fit"]["not_evaluated"][0]["name"], "lid");

        // Not asked for.
        let (evaluated, report) =
            ketchup_program::run("box.star", "box('a', (10, 10, 10))", &BTreeMap::new()).unwrap();
        let said = summary(&report, &evaluated.model, Some(&exact));
        assert_eq!(said["snap_fit"], Value::Null);
        assert_eq!(said["state"], "passed", "{said:#}");
    }

    /// Open checks whose kind does not end in `_unverified`.
    #[test]
    fn a_warning_that_a_check_is_open_is_no_pass_whatever_its_name() {
        let exact = json!({"state":"verified", "distance_measurements_state":"complete"});
        let (evaluated, mut report) =
            ketchup_program::run("box.star", "box('a', (10, 10, 10))", &BTreeMap::new()).unwrap();
        let mut state = |kind, severity| {
            report.set_issues(vec![ketchup_program::Issue {
                measured: None,
                severity,
                kind,
                parts: vec!["a".to_owned()],
                message: String::new(),
                where_mm: None,
                hint: String::new(),
                source_lines: Vec::new(),
                subject: None,
            }]);
            summary(&report, &evaluated.model, Some(&exact))["state"].clone()
        };
        use ketchup_program::Severity::{Error, Warning};
        assert_eq!(state("import_unread", Warning), "incomplete");
        assert_eq!(state("member_not_carried", Warning), "incomplete");
        assert_eq!(state("member_not_carried", Error), "failed");
        assert_eq!(state("floating_part", Warning), "incomplete");
    }

    /// Review run 1869: a gap of 0.4 mm left the summary incomplete while it was
    /// only suspected, and passed it, unnamed, once it was measured.
    #[test]
    fn a_measured_near_gap_is_no_pass_until_it_is_closed_or_stated() {
        let exact = json!({"state":"verified", "distance_measurements_state":"complete"});
        let summarized = |x: f64, rest: &str| {
            let source = format!(
                "post = box('post', (50, 50, 500), grounded = True)
shelf = box('shelf', (100, 50, 20), at = ({x}, 0, 100), grounded = True)
{rest}"
            );
            let (evaluated, report) =
                ketchup_program::run("gap.star", &source, &BTreeMap::new()).unwrap();
            assert_eq!(report.errors, 0, "{:?}", report.issues);
            let kinds = (report.issues.iter())
                .map(|issue| issue.kind)
                .collect::<Vec<_>>();
            (summary(&report, &evaluated.model, Some(&exact)), kinds)
        };
        let (measured, kinds) = summarized(50.5, "");
        assert_eq!(kinds, ["near_gap"]);
        assert_eq!(measured["state"], "incomplete", "{measured:#}");
        let gaps = &measured["near_gaps"];
        assert_eq!(gaps["count"], 1, "{measured:#}");
        assert_eq!(gaps["pairs"][0]["parts"], json!(["post", "shelf"]));
        let found = gaps["pairs"][0]["found"].as_str().unwrap();
        assert!(found.contains("0.5 mm apart, under 1 mm"), "{measured:#}");
        assert_eq!(
            gaps["pairs"][0]["measured"],
            json!({"value": 0.5, "unit": "mm", "required": {"comparison": ">=", "value": 1.0}})
        );
        assert_eq!(
            gaps["pairs"][0]["where_mm"],
            json!([[50.0, 0.0, 100.0], [50.5, 50.0, 120.0]])
        );

        // Not measured yet: open as before, and no gap is claimed.
        let bored = "hole(shelf, 'z+', at = (50, 25), diameter = 8, depth = 10)";
        let (suspected, kinds) = summarized(50.5, bored);
        assert_eq!(kinds, ["near_gap_unverified"]);
        assert_eq!(suspected["state"], "incomplete", "{suspected:#}");
        assert_eq!(suspected["near_gaps"], Value::Null);

        // Stated as meant, or closed.
        for (x, rest) in [
            (50.5, "expect_gap(post, shelf, 0.5)"),
            (50.5, "joint(post, shelf, kind = 'glue', max_gap = 0.5)"),
            (50.0, ""),
        ] {
            let (passed, kinds) = summarized(x, rest);
            assert_eq!(kinds, Vec::<&str>::new(), "{rest}");
            assert_eq!(passed["state"], "passed", "{rest}{passed:#}");
            assert_eq!(passed["near_gaps"], Value::Null);
        }

        // More pairs than are listed: the first are named and the rest told.
        let row = "for i in range(120):
    a = box('a%d' % i, (10, 10, 10), at = (1000 + i * 100, 0, 0), grounded = True)
    b = box('b%d' % i, (10, 10, 10), at = (1010.4 + i * 100, 0, 0), grounded = True)";
        let (many, _) = summarized(50.0, row);
        assert_eq!(many["state"], "incomplete");
        assert_eq!(many["near_gaps"]["count"], 100);
        assert_eq!(many["near_gaps"]["more_left_out"], true);
        assert_eq!(many["near_gaps"]["pairs"].as_array().unwrap().len(), 8);
    }

    /// Review run 2042: a shelf 0.5 mm off its only support left the summary
    /// incomplete, and one 5 mm off passed it, unnamed.
    #[test]
    fn a_part_that_hangs_in_the_air_is_no_pass_however_far_its_support_is() {
        let exact = json!({"state":"verified", "distance_measurements_state":"complete"});
        let summarized = |x: f64, rest: &str| {
            let source = format!(
                "post = box('post', (50, 50, 500), grounded = True)
shelf = box('shelf', (100, 50, 20), at = ({x}, 0, 100){rest}"
            );
            let (evaluated, report) =
                ketchup_program::run("shelf.star", &source, &BTreeMap::new()).unwrap();
            assert_eq!(report.errors, 0, "{:?}", report.issues);
            let kinds = (report.issues.iter())
                .map(|issue| issue.kind)
                .collect::<Vec<_>>();
            (summary(&report, &evaluated.model, Some(&exact)), kinds)
        };
        let states = [50.5, 55.0, 500.0].map(|x| summarized(x, ")").0["state"].clone());
        assert_eq!(states, ["incomplete"; 3]);
        for (x, near, gap) in [
            (50.5, true, json!(0.5)),
            (55.0, false, json!(5.0)),
            (500.0, false, Value::Null),
        ] {
            let (open, kinds) = summarized(x, ")");
            assert!(kinds.contains(&"floating_part"), "{x}: {kinds:?}");
            assert_eq!(kinds.contains(&"near_gap"), near, "{x}: {kinds:?}");
            assert_eq!(open["state"], "incomplete", "{x}: {open:#}");
            let floating = &open["floating_parts"];
            assert_eq!(floating["count"], 1, "{x}: {open:#}");
            assert_eq!(floating["parts"][0]["part"], "shelf");
            assert_eq!(floating["parts"][0]["nearest"]["gap_mm"], gap, "{open:#}");
        }
        // Resting against it, joined to it or stated as held.
        for (x, rest) in [
            (50.0, ")"),
            (55.0, ")\njoint(post, shelf, kind = 'screw', max_gap = 5)"),
            (55.0, ", grounded = True)"),
        ] {
            let (passed, kinds) = summarized(x, rest);
            assert_eq!(kinds, Vec::<&str>::new(), "{rest}");
            assert_eq!(passed["state"], "passed", "{rest}{passed:#}");
            assert_eq!(passed["floating_parts"], Value::Null);
        }
    }

    /// Review run 2043: raised 1 mm off the floor, the post held nothing any more,
    /// and the summary passed without a word that nothing looked for what floats.
    #[test]
    fn a_program_where_nothing_stands_says_that_floating_parts_were_not_looked_for() {
        let exact = json!({"state":"verified", "distance_measurements_state":"complete"});
        let summarized = |source: &str| {
            let (evaluated, report) =
                ketchup_program::run("shelf.star", source, &BTreeMap::new()).unwrap();
            assert_eq!(report.errors, 0, "{:?}", report.issues);
            let floating = (report.issues.iter())
                .filter(|issue| issue.kind == "floating_part")
                .count();
            let said = summary(&report, &evaluated.model, Some(&exact));
            let left = said["not_assessed"].as_array().unwrap();
            let named = left.iter().any(|name| name == "floating_parts");
            (said, floating, named)
        };
        let shelf = |z: f64, rest: &str| {
            format!(
                "post = box('post', (50, 50, 500), at = (0, 0, {z}))
shelf = box('shelf', (100, 50, 20), at = (55, 0, 100))
{rest}"
            )
        };
        for (source, floating) in [(shelf(0.0, ""), 1), (shelf(1.0, "floor(0)"), 2)] {
            let (open, found, named) = summarized(&source);
            assert_eq!((found, named), (floating, false), "{open:#}");
            assert_eq!(open["state"], "incomplete", "{open:#}");
            assert_eq!(open["floating_parts"]["count"], floating, "{open:#}");
        }
        // Nothing to look from: said, and no verdict of its own.
        for source in [
            shelf(1.0, ""),
            "box('lone', (50, 50, 50), at = (0, 0, 120))".to_owned(),
        ] {
            let (unlooked, found, named) = summarized(&source);
            assert_eq!((found, named), (0, true), "{unlooked:#}");
            assert_eq!(unlooked["state"], "passed", "{unlooked:#}");
            let floating = &unlooked["floating_parts"];
            assert_eq!(floating["state"], "not_assessed", "{unlooked:#}");
            let missing = floating["missing"].as_str().unwrap();
            assert!(missing.contains("floor(z)") && missing.contains("grounded=True"));
        }
        // Looked for, and all held.
        for source in [
            "box('lone', (50, 50, 50))",
            "box('lone', (50, 50, 50), at = (0, 0, 120), grounded = True)",
            "box('lone', (50, 50, 50), at = (0, 0, 120))\nfloor(120)",
        ] {
            let (held, found, named) = summarized(source);
            assert_eq!((found, named), (0, false), "{held:#}");
            assert_eq!(held["state"], "passed", "{held:#}");
            assert_eq!(held["floating_parts"], Value::Null);
        }
    }

    /// Review run 2045: a group whose contact was not measured left the summary
    /// incomplete, and one measured to be in two pieces passed it, unnamed.
    #[test]
    fn a_group_in_separate_pieces_is_no_pass_unless_that_is_stated() {
        let exact = json!({"state":"verified", "distance_measurements_state":"complete"});
        let evaluate = |source: &str| {
            let (evaluated, report) =
                ketchup_program::run("group.star", source, &BTreeMap::new()).unwrap();
            assert_eq!(report.errors, 0, "{source}\n{:?}", report.issues);
            (evaluated, report)
        };
        let told = |report: &Report| {
            (report.issues.iter()).any(|issue| issue.kind == "disconnected_group")
        };
        let summarized = |source: &str| {
            let (evaluated, report) = evaluate(source);
            let said = summary(&report, &evaluated.model, Some(&exact));
            (said, told(&report))
        };
        let pair = |x: f64, rest: &str| {
            format!(
                "a = box('a', (50, 50, 500))\nb = box('b', (50, 50, 500), at = ({x}, 0, 0))\n{rest}"
            )
        };
        let states = [50.5, 52.0, 55.0, 500.0]
            .map(|x| summarized(&pair(x, "group('g', [a, b])")).0["state"].clone());
        assert_eq!(states, ["incomplete"; 4]);
        for rest in ["group('g', [a, b])", "component('g', [a, b])"] {
            let (open, _) = summarized(&pair(55.0, rest));
            let groups = &open["disconnected_groups"];
            assert_eq!(groups["count"], 1, "{open:#}");
            let group = &groups["groups"][0];
            assert_eq!(group["sets"], json!([["a"], ["b"]]), "{open:#}");
            assert_eq!(
                group["where_mm"],
                json!([[0.0, 0.0, 0.0], [105.0, 50.0, 500.0]])
            );
            assert!(group["found"].as_str().unwrap().contains("group g has 2"));
        }

        // In contact, held across the gap, stated, or grouped only to be found.
        let copied = "expect_gap(a, b, 5)\nk = component('k', [a, b])\ninstance('copy', k, at = (0, 500, 0))";
        for (x, rest, apart) in [
            (50.0, "group('g', [a, b])", false),
            (55.0, "group('g', [a, b], kind = 'logical')", false),
            (
                55.0,
                "joint(a, b, kind = 'screw', max_gap = 5)\ngroup('g', [a, b])",
                true,
            ),
            (55.0, "expect_gap(a, b, 5)\ngroup('g', [a, b])", true),
            (55.0, copied, true),
        ] {
            let (passed, found) = summarized(&pair(x, rest));
            assert_eq!(found, apart, "{rest}");
            assert_eq!(passed["state"], "passed", "{rest}{passed:#}");
            assert_eq!(passed["disconnected_groups"], Value::Null, "{rest}");
        }
        // Stated of two parts, it says nothing of a third.
        let third = "c = box('c', (50, 50, 500), at = (200, 0, 0))\nexpect_gap(a, b, 5)\ngroup('g', [a, b, c])";
        let (open, _) = summarized(&pair(55.0, third));
        assert_eq!(open["state"], "incomplete", "{open:#}");
        assert_eq!(
            open["disconnected_groups"]["groups"][0]["sets"],
            json!([["a", "b"], ["c"]])
        );
        // The lines of a drawing are no assembly.
        let lines = "component('sketch', [profile_part('l%d' % i, points = [(i * 1000, 0), (i * 1000, 500)], closed = False) for i in range(3)])\nbox('a', (50, 50, 500))";
        let (passed, found) = summarized(lines);
        assert!(found);
        assert_eq!(passed["state"], "passed", "{passed:#}");

        // Open while it is not measured, and no pass once it is.
        let (evaluated, mut report) = evaluate(
            "a = extrude('triangle', profile = [(0, 0), (100, 0), (0, 100)], distance = 20)
b = box('corner', (20, 20, 20), at = (70, 70, 0))
group('g', [a, b])",
        );
        for (distance_mm, contact_area_mm2, state, apart) in [
            (None, 0.0, "incomplete", false),
            (Some(28.284), 0.0, "incomplete", true),
            (Some(0.0), 400.0, "passed", false),
        ] {
            if distance_mm.is_some() {
                let mut shapes = ketchup_program::ExactShapes::default();
                let measured = ketchup_program::ExactPair {
                    distance_mm,
                    contact_area_mm2,
                    ..Default::default()
                };
                shapes.insert("triangle", "corner", measured);
                report.apply_refined(ketchup_program::refine(&evaluated.model, &shapes));
            }
            let said = summary(&report, &evaluated.model, Some(&exact));
            assert_eq!(said["state"], state, "{distance_mm:?} {said:#}");
            assert_eq!(told(&report), apart, "{distance_mm:?}");
            assert_eq!(said["disconnected_groups"].is_null(), !apart, "{said:#}");
        }
    }

    /// Review run 2047: 0.5 mm left behind a hole was measured against the 3 mm
    /// kept without a workshop and told, and the summary passed, unnamed.
    #[test]
    fn a_thin_wall_at_a_hole_is_no_pass_without_a_workshop() {
        let exact = json!({"state":"verified", "distance_measurements_state":"complete"});
        let summarized = |shop: &str, machining: &str| {
            let source = format!(
                "{shop}\np = box('plate', (200, 100, 18), material = 'MDF', grounded = True)\n{machining}"
            );
            let (evaluated, report) =
                ketchup_program::run("thin.star", &source, &BTreeMap::new()).unwrap();
            assert_eq!(report.errors, 0, "{:?}", report.issues);
            let kinds = (report.issues.iter())
                .map(|issue| issue.kind)
                .collect::<Vec<_>>();
            let short = summary(&report.first(0, 0), &evaluated.model, Some(&exact));
            assert!(
                kinds.is_empty() || short["state"] != "passed",
                "{kinds:?} {short:#}"
            );
            (summary(&report, &evaluated.model, Some(&exact)), kinds)
        };
        let bore = |depth: f64| {
            format!("hole(p, 'z+', at = (50, 50), diameter = 5, depth = {depth}, id = 'a')\n")
        };
        let facing = format!(
            "{}hole(p, 'z-', at = (50, 50), diameter = 5, depth = 8.5, id = 'b')\n",
            bore(8.5)
        );
        let behind = "hole_wall_too_thin";
        let between = "opposing_holes_wall_too_thin";
        for (machining, kind, left) in [(bore(17.5), behind, 0.5), (facing.clone(), between, 1.0)] {
            let (open, kinds) = summarized("", &machining);
            assert_eq!(kinds, [kind]);
            assert_eq!(open["state"], "incomplete", "{open:#}");
            let walls = &open["thin_walls"];
            assert_eq!(walls["count"], 1, "{open:#}");
            let wall = &walls["walls"][0];
            assert_eq!(wall["part"], "plate");
            assert_eq!(
                wall["measured"],
                json!({"value": left, "unit": "mm", "required": {"comparison": ">=", "value": 3.0}})
            );
            assert!(wall["where_mm"].is_array(), "{open:#}");
        }

        // Thick enough, or stated as meant.
        let accept = |holes: &str, kind: &str, value: f64| {
            format!(
                "accept_limit(p, {holes}, kind = '{kind}', value = {value}, reason = 'covered')\n"
            )
        };
        for machining in [
            bore(12.0),
            bore(15.0),
            bore(17.5) + &accept("'a'", behind, 0.5),
            facing + &accept("['a', 'b']", between, 1.0),
        ] {
            let (passed, kinds) = summarized("", &machining);
            assert_eq!(kinds, Vec::<&str>::new(), "{machining}");
            assert_eq!(passed["state"], "passed", "{machining}{passed:#}");
            assert_eq!(passed["thin_walls"], Value::Null);
        }
        // Accepted down to 1 mm, half of one is not.
        let (open, kinds) = summarized("", &(bore(17.5) + &accept("'a'", behind, 1.0)));
        assert_eq!(kinds, [behind]);
        assert_eq!(open["state"], "incomplete", "{open:#}");

        // A declared limit of the part decides, one for another material does not.
        let shop = |rest: &str| format!("workshop(drills = [(5, 40)], min_wall = {rest})");
        for (shop, state, count) in [
            (shop("2"), "passed", Value::Null),
            (shop("4"), "failed", Value::Null),
            (shop("2, materials = 'steel'"), "incomplete", json!(1)),
        ] {
            let (said, kinds) = summarized(&shop, &bore(15.5));
            assert_eq!(kinds, [behind], "{shop}");
            assert_eq!(said["state"], state, "{shop}{said:#}");
            assert_eq!(said["thin_walls"]["count"], count, "{shop}{said:#}");
        }
    }

    /// Review run 2049: a beam shown in two ways was laid out twice in the cutting
    /// plan and told, and both the cutting and the summary passed, unnamed.
    #[test]
    fn a_thing_made_in_two_representations_is_no_pass() {
        let exact = json!({"state":"verified", "distance_measurements_state":"complete"});
        let summarized = |source: &str| {
            let (evaluated, report) =
                ketchup_program::run("twice.star", source, &BTreeMap::new()).unwrap();
            assert_eq!(report.errors, 0, "{:?}", report.issues);
            let said = summary(&report, &evaluated.model, Some(&exact));
            // A list cut short does not hide it.
            let short = summary(&report.first(0, 0), &evaluated.model, Some(&exact));
            assert_eq!(short["production"], said["production"]);
            assert_eq!(short["cutting"], said["cutting"]);
            let planned = (report.bom.cutting.iter())
                .flat_map(|plan| &plan.layouts)
                .map(|layout| layout.pieces.len())
                .sum::<usize>();
            (said, report.exit_code(), planned)
        };
        let beam = |tags: &str, material: &str| {
            let y = if tags == "detailed" { 500 } else { 0 };
            format!(
                "box('beam {tags}', (2000, 100, 200), at = (0, {y}, 0), material = '{material}', tags = '{tags}'.split(' '))\n"
            )
        };
        let stock = "bar_stock('KVH', [6000], kerf = 4)\n";
        let alternatives = "alternatives(['simple', 'detailed'])\n";
        let both = beam("simple", "KVH") + &beam("detailed", "KVH") + alternatives;
        let detailed = "production(tags = ['detailed'])\n";
        let names = json!(["beam detailed", "beam simple"]);

        let (open, code, planned) = summarized(&format!("{stock}{both}"));
        assert_eq!((code, planned), (3, 2), "{open:#}");
        assert_eq!(open["state"], "incomplete", "{open:#}");
        assert_eq!(open["cutting"]["state"], "incomplete", "{open:#}");
        assert_eq!(open["cutting"]["counted_twice"], names);
        assert_eq!(open["cutting"]["unplaced_count"], 0);
        let twice = &open["production"]["counted_twice"][0];
        assert_eq!(open["production"]["state"], "incomplete");
        assert_eq!(twice["parts"], json!(["beam simple", "beam detailed"]));
        let hint = twice["hint"].as_str().unwrap();
        assert!(hint.contains("production(tags = [\"detailed\"])"), "{hint}");

        // One of them made, or a part both have.
        let shared = beam("simple detailed", "KVH") + &beam("detailed", "KVH") + alternatives;
        for (source, pieces) in [
            (format!("{stock}{both}{detailed}"), 1),
            (stock.to_owned() + &shared, 2),
        ] {
            let (passed, code, planned) = summarized(&source);
            assert_eq!((code, planned), (0, pieces), "{source}{passed:#}");
            assert_eq!(passed["state"], "passed", "{source}{passed:#}");
            assert_eq!(passed["cutting"]["state"], "passed");
            assert_eq!(passed["production"], Value::Null);
        }
        // Without stock, or with stock for one of them alone, no plan counts it twice.
        let sketched = beam("simple", "sketch") + &beam("detailed", "KVH") + alternatives;
        for (source, cutting) in [
            (both.clone(), Value::Null),
            (format!("{stock}{sketched}"), json!("passed")),
        ] {
            let (open, code, _) = summarized(&source);
            assert_eq!(open["state"], "incomplete", "{source}{open:#}");
            assert_eq!(open["production"]["state"], "incomplete");
            assert_eq!((&open["cutting"]["state"], code), (&cutting, 0), "{open:#}");
        }
        // A piece that fits no stock fails it all the same.
        let long = both.replace("2000", "6500");
        let (failed, code, _) = summarized(&format!("{stock}{long}"));
        assert_eq!((&failed["cutting"]["state"], code), (&json!("failed"), 1));
        assert_eq!(failed["cutting"]["counted_twice_count"], 2);
    }

    /// A tag of `production()` no part carries leaves unknown whether something is
    /// missing from what is made; ordered parts left out may be meant.
    #[test]
    fn a_production_tag_no_part_carries_is_no_pass() {
        let exact = json!({"state":"verified", "distance_measurements_state":"complete"});
        let summarized = |tags: &str| {
            let source = format!(
                "box('post', (100, 100, 2000), tags = ['frame'])
box('handle', (20, 20, 100), at = (0, 500, 0), attributes = {{'designation': 'H1'}}, tags = ['hardware'])
production(tags = [{tags}])"
            );
            let (evaluated, report) =
                ketchup_program::run("made.star", &source, &BTreeMap::new()).unwrap();
            assert_eq!(report.errors, 0, "{:?}", report.issues);
            summary(&report, &evaluated.model, Some(&exact))
        };
        let open = summarized("'frame', 'hardwear'");
        assert_eq!(open["state"], "incomplete", "{open:#}");
        assert_eq!(open["production"]["state"], "incomplete");
        let found = open["production"]["unused_tags"][0]["found"].as_str();
        assert!(found.unwrap().contains("hardwear"), "{open:#}");

        let named = summarized("'frame'");
        assert_eq!(named["state"], "passed", "{named:#}");
        assert_eq!(named["production"]["state"], "not_assessed");
        assert_eq!(
            named["production"]["not_ordered"][0]["parts"],
            json!(["handle"])
        );

        let passed = summarized("'frame', 'hardware'");
        assert_eq!(passed["state"], "passed", "{passed:#}");
        assert_eq!(passed["production"], Value::Null);
    }

    /// The README says that a loop that overwrites a variable is reported instead
    /// of passed; the summary passed it.
    #[test]
    fn a_variable_a_loop_overwrites_is_no_pass() {
        let exact = json!({"state":"verified", "distance_measurements_state":"complete"});
        let summarized = |name: &str| {
            let source = format!(
                "y = 60
for x in (0, 30):
    {name} = 81
    box('led%d' % x, (2, 2, 5), at = (x, {name}, 0))
box('rail', (200, 10, 5), at = (0, y - 30, 0))"
            );
            let (evaluated, report) =
                ketchup_program::run("loop.star", &source, &BTreeMap::new()).unwrap();
            assert_eq!(report.errors, 0, "{:?}", report.issues);
            summary(&report, &evaluated.model, Some(&exact))
        };
        let open = summarized("y");
        assert_eq!(open["overwritten_variables"]["count"], 1, "{open:#}");
        assert_eq!(open["overwritten_variables"]["state"], "incomplete");
        assert_eq!(open["state"], "incomplete", "{open:#}");
        let passed = summarized("led_y");
        assert_eq!(passed["overwritten_variables"], Value::Null);
        assert_eq!(passed["state"], "passed", "{passed:#}");
    }

    /// Review run 2057: a value given under a name the program has no parameter of
    /// was not used, and the model built with the default passed.
    #[test]
    fn a_value_no_parameter_takes_is_no_pass_and_is_named() {
        let exact = json!({"state":"verified", "distance_measurements_state":"complete"});
        let summarized = |source: &str, given: &[&str]| {
            let overrides = (given.iter().map(|name| ((*name).to_owned(), 500.0))).collect();
            let (evaluated, report) =
                ketchup_program::run("seat.star", source, &overrides).unwrap();
            let said = summary(&report, &evaluated.model, Some(&exact));
            // A list cut short does not hide it.
            let short = summary(&report.first(0, 0), &evaluated.model, Some(&exact));
            assert_eq!(short["unused_overrides"], said["unused_overrides"]);
            (said, report.exit_code())
        };
        let seat = "W = param('width', 300, min = 100, max = 600)
box('seat', (W, 100, 20), grounded = True)";
        let (open, code) = summarized(seat, &["widht"]);
        assert_eq!(
            (&open["state"], code),
            (&json!("incomplete"), 2),
            "{open:#}"
        );
        let unused = &open["unused_overrides"];
        assert_eq!(unused["state"], "incomplete");
        assert_eq!(unused["count"], 1);
        assert_eq!(
            unused["values"],
            json!([{"name": "widht", "found": "the program has no parameter widht; did you mean width?"}])
        );
        assert!(
            unused["hint"].as_str().unwrap().contains("overrides"),
            "{unused:#}"
        );

        for given in [&["width"][..], &[]] {
            let (passed, code) = summarized(seat, given);
            assert_eq!(
                (&passed["state"], code),
                (&json!("passed"), 0),
                "{passed:#}"
            );
            assert_eq!(passed["unused_overrides"], Value::Null);
        }

        // More than are listed: the first are named and all are counted.
        let many = (0..12).map(|i| format!("q{i}")).collect::<Vec<_>>();
        let many = many.iter().map(String::as_str).collect::<Vec<_>>();
        let (many, _) = summarized("box('seat', (300, 100, 20), grounded = True)", &many);
        assert_eq!(many["unused_overrides"]["count"], 12);
        let listed = many["unused_overrides"]["values"].as_array().unwrap();
        assert_eq!(listed.len(), 8);
        assert_eq!(
            listed[0]["found"],
            "the program has no parameter q0; it has none"
        );

        // What fails all the same fails.
        let (failed, _) = summarized(
            &format!("{seat}\nbox('leg', (50, 50, 20), grounded = True)"),
            &["widht"],
        );
        assert_eq!(failed["state"], "failed", "{failed:#}");
        assert_eq!(failed["unused_overrides"]["count"], 1);
    }

    /// Review run 2053: a design problem `check()` or a library helper warned of was
    /// in the list of issues, and the summary passed without a word of it.
    #[test]
    fn a_warning_the_program_gives_is_no_pass_until_it_is_put_right() {
        let exact = json!({"state":"verified", "distance_measurements_state":"complete"});
        let summarized = |source: &str| {
            let (evaluated, report) =
                ketchup_program::run("warned.star", source, &BTreeMap::new()).unwrap();
            assert_eq!(report.errors, 0, "{source}{:?}", report.issues);
            let said = summary(&report, &evaluated.model, Some(&exact));
            // A list cut short does not hide it.
            let short = summary(&report.first(0, 0), &evaluated.model, Some(&exact));
            assert_eq!(short["program_warnings"], said["program_warnings"]);
            said
        };
        let stated = |holds: &str| {
            format!(
                "p = box('plate', (200, 100, 18), grounded = True)
check({holds}, 'joint has nothing under it', parts = [p], hint = 'add a noggin', severity = 'warning')"
            )
        };
        let wall = |header: &str| {
            format!(
                "buildup('wall', (0, 200, 0), (1, 0, 0), (0, 0, 1), 3800, [
    {{'name': 'frame', 'thickness': 140, 'material': 'C24', 'spacing': 625{header}}},
], height = 2600, openings = [(1000, 900, 1500, 1250)])"
            )
        };
        let floor = |boards: &str| {
            format!(
                "buildup('floor', (0, 0, 0), (1, 0, 0), (0, 1, 0), 2500, [
    {{'name': 'frame', 'thickness': 200, 'material': 'C24', 'spacing': 625}},
    {{'name': 'osb', 'thickness': 18, 'material': 'OSB 3', 'sheet': {boards}}},
], height = 3000)"
            )
        };
        let hung = |rest: &str| {
            format!(
                "header = box('header', (120, 2000, 240), grounded = True)
joist = box('joist', (3000, 60, 200), at = (120, 500, 40))
arunda(joist, header, '50 B'{rest})"
            )
        };
        for (source, found, part, hint) in [
            (
                stated("False"),
                "joint has nothing under it",
                "plate",
                "add a noggin",
            ),
            (
                wall(""),
                "gives no header depth",
                "wall/frame/header 1",
                "\"header\"",
            ),
            (
                floor("(1250, 2500)"),
                "nothing under the joints of the sheets",
                "floor/frame/stud 1",
                "\"tongue_and_groove\"",
            ),
            (
                hung(""),
                "dovetail is not cut",
                "joist",
                "routed_by_hand=True",
            ),
        ] {
            let open = summarized(&source);
            assert_eq!(open["state"], "incomplete", "{source}{open:#}");
            let warned = &open["program_warnings"];
            assert_eq!(warned["state"], "incomplete", "{source}{open:#}");
            assert_eq!(warned["count"], 1, "{source}{open:#}");
            let told = &warned["warnings"][0];
            assert!(told["found"].as_str().unwrap().contains(found), "{told:#}");
            assert_eq!(told["parts"][0], part, "{told:#}");
            assert!(told["hint"].as_str().unwrap().contains(hint), "{told:#}");
        }
        for source in [
            stated("True"),
            wall(", 'header': 200"),
            floor("(1250, 3000)"),
            floor("(1250, 2500), 'tongue_and_groove': True"),
        ] {
            let passed = summarized(&source);
            assert_eq!(passed["program_warnings"], Value::Null, "{source}");
            assert_eq!(passed["state"], "passed", "{source}{passed:#}");
        }
        // Routed by hand, only the load of the joint is still open.
        let routed = summarized(&hung(", routed_by_hand = True"));
        assert_eq!(routed["program_warnings"], Value::Null, "{routed:#}");
        assert_eq!(routed["load_capacity"]["state"], "incomplete");

        // More than are listed: the first are named and all are counted.
        let many = summarized(
            "for i in range(12):
    p = box('p%d' % i, (10, 10, 10), at = (i * 100, 0, 0), grounded = True)
    check(False, 'slip %d' % i, parts = [p], hint = 'mend it', severity = 'warning')",
        );
        assert_eq!(many["program_warnings"]["count"], 12);
        let listed = many["program_warnings"]["warnings"].as_array().unwrap();
        assert_eq!(listed.len(), 8);
    }

    #[test]
    fn an_overloaded_member_fails_the_whole_summary() {
        let source = "load_path(only = ['frame'], carriers = ['deck'])
area_load('live', kind = 'imposed', kn_m2 = 2.0, on = ['deck'], source = 'test')
timber_design({'C24': 'C24'})
box('post a', (100, 60, 2000), material = 'C24', grounded = True)
box('post b', (100, 60, 2000), at = (3900, 0, 0), material = 'C24', grounded = True)
box('beam', (4000, 60, 100), at = (0, 0, 2000), material = 'C24', tags = ['frame'])
box('deck', (4000, 600, 20), at = (0, -270, 2100), material = 'OSB', tags = ['deck'])";
        let (evaluated, report) =
            ketchup_program::run("weak.star", source, &BTreeMap::new()).unwrap();
        assert_eq!(report.errors, 0, "{:?}", report.issues);
        let exact = json!({"state":"verified", "distance_measurements_state":"complete"});
        let summary = summary(&report, &evaluated.model, Some(&exact));
        assert_eq!(summary["load_capacity"]["state"], "failed");
        assert_eq!(summary["state"], "failed");
    }

    /// Review run 1788: the same beam without its `load_path()` line passed, and
    /// nothing said that the declared load was used nowhere.
    #[test]
    fn a_declared_load_without_a_member_is_no_pass_and_says_what_is_missing() {
        let exact = json!({"state":"verified", "distance_measurements_state":"complete"});
        let live =
            "area_load('live', kind = 'imposed', kn_m2 = 2.0, on = ['deck'], source = 'test')\n";
        let own = "self_weight(['frame'])\n";
        let classes = "timber_design({'C24': 'C24'})\n";
        let summarized = |declared: &str| {
            let source = format!(
                "{declared}box('post a', (100, 60, 2000), material = 'C24', grounded = True)
box('post b', (100, 60, 2000), at = (3900, 0, 0), material = 'C24', grounded = True)
box('beam', (4000, 60, 100), at = (0, 0, 2000), material = 'C24', tags = ['frame'])
box('deck', (4000, 600, 20), at = (0, -270, 2100), material = 'OSB', tags = ['deck'])"
            );
            let (evaluated, mut report) =
                ketchup_program::run("weak.star", &source, &BTreeMap::new()).unwrap();
            assert_eq!(report.errors, 0, "{:?}", report.issues);
            let said = summary(&report, &evaluated.model, Some(&exact));
            // A list cut short does not hide it, nor does the exact check.
            let short = summary(&report.first(0, 0), &evaluated.model, Some(&exact));
            assert_eq!(short["load_capacity"], said["load_capacity"]);
            let issues = report.issues.clone();
            report.apply_refined(ketchup_program::refine(
                &evaluated.model,
                &ketchup_program::ExactShapes::default(),
            ));
            assert_eq!(report.issues, issues);
            let kinds = issues.iter().map(|issue| issue.kind).collect::<Vec<_>>();
            (said, report.exit_code(), kinds)
        };
        let no_path = "the program has no load_path()";
        let path = "load_path(only = ['frame'], carriers = ['deck'])\n";
        // Review run 1789: with a member, a load on no part vanished alike.
        let slip = format!("{path}{own}{}{classes}", live.replace("'deck'", "'dekc'"));
        let light = live.replace("2.0", "0.1");
        let unweighed = format!("{path}self_weight(['fraem'])\n{light}{classes}");
        let spelling = "the parts carry \"deck\", \"frame\"";
        let only = "load_path(only=[...])";
        for (declared, named, missing, hint) in [
            (
                slip,
                json!(["area_load(\"live\")"]),
                "no part carries \"dekc\"",
                spelling,
            ),
            (
                unweighed,
                json!(["self_weight()"]),
                "no part carries \"fraem\"",
                spelling,
            ),
            (
                format!("{live}{classes}"),
                json!(["area_load(\"live\")", "timber_design()"]),
                no_path,
                only,
            ),
            (own.to_owned(), json!(["self_weight()"]), no_path, only),
            (
                classes.to_owned(),
                json!(["timber_design()"]),
                no_path,
                only,
            ),
            (
                format!("load_path(only = ['fraem'])\n{own}"),
                json!(["self_weight()"]),
                "no part is a member of its load_path()",
                only,
            ),
        ] {
            let (open, code, kinds) = summarized(&declared);
            assert_eq!(open["state"], "incomplete", "{declared}{open:#}");
            assert_eq!(code, 3, "{declared}");
            let loads = &open["load_capacity"];
            assert_eq!(loads["state"], "incomplete", "{declared}{open:#}");
            let [open] = loads["uncalculated"].as_array().unwrap().as_slice() else {
                panic!("{declared}{loads:#}");
            };
            assert_eq!(
                (&open["declared"], &open["missing"]),
                (&named, &json!(missing))
            );
            assert!(open["hint"].as_str().unwrap().contains(hint), "{open:#}");
            assert!(
                kinds.contains(&ketchup_program::loads::LOADS_UNVERIFIED),
                "{declared}{kinds:?}"
            );
        }

        // Nothing declared, nothing asked for.
        let (control, code, kinds) = summarized("");
        assert_eq!(code, 0);
        assert_eq!(kinds, Vec::<&str>::new());
        assert_eq!(control["state"], "passed", "{control:#}");
        assert_eq!(control["load_capacity"], Value::Null);
        // With a member the check is made.
        let (failed, code, _) = summarized(&format!("{path}{live}{classes}"));
        assert_eq!((&failed["state"], code), (&json!("failed"), 1));
        assert_eq!(failed["load_capacity"]["uncalculated"], json!([]));
        // A load of zero is left out of nothing.
        let own = format!("{own}weight_left_out(['deck'], reason = 'light')\n");
        let none = live.replace("2.0", "0.0").replace("'deck'", "'dekc'");
        let (passed, code, _) = summarized(&format!("{path}{own}{none}{classes}"));
        assert_eq!((&passed["state"], code), (&json!("passed"), 0));
        // A load path of no part asks for a check by itself, also beside another.
        let other = "load_path(only = ['fraem'])\n";
        for declared in [
            other.to_owned(),
            format!("{path}{other}{own}{light}{classes}"),
        ] {
            let (open, code, _) = summarized(&declared);
            let loads = &open["load_capacity"];
            assert_eq!(
                (&open["state"], code),
                (&json!("incomplete"), 3),
                "{open:#}"
            );
            assert_eq!(loads["uncalculated"][0]["declared"], json!(["load_path()"]));
        }
        // One tag of two that no part carries leaves the check made, but open.
        let one = light.replace("'deck'", "'deck', 'dekc'");
        let (open, code, kinds) = summarized(&format!("{path}{own}{one}{classes}"));
        assert_eq!((&open["state"], code), (&json!("incomplete"), 3));
        assert_eq!(open["load_capacity"]["fail"], 0);
        assert_eq!(kinds, [ketchup_program::loads::LOAD_TAG_UNUSED]);
    }

    /// Review run 2051: with one of two tags misspelled, the beam under the second
    /// deck was checked without its load, or not at all, and passed overloaded.
    #[test]
    fn a_tag_no_part_carries_among_others_is_no_pass() {
        let exact = json!({"state":"verified", "distance_measurements_state":"complete"});
        let right = "load_path(only = ['frame', 'joist'], carriers = ['deck', 'terrace'])
self_weight(['frame', 'joist', 'deck', 'terrace'])
area_load('live', kind = 'imposed', kn_m2 = 2.0, on = ['deck', 'terrace'], source = 'test')
";
        let summarized = |declared: &str| {
            let source = format!(
                "{declared}timber_design({{'C24': 'C24'}})
box('a1', (100, 100, 2000), material = 'C24', grounded = True)
box('a2', (100, 100, 2000), at = (3900, 0, 0), material = 'C24', grounded = True)
box('beam a', (4000, 100, 200), at = (0, 0, 2000), material = 'C24', tags = ['frame'])
box('deck a', (4000, 600, 20), at = (0, -250, 2200), material = 'OSB 3', tags = ['deck'])
box('b1', (100, 60, 2000), at = (0, 3000, 0), material = 'C24', grounded = True)
box('b2', (100, 60, 2000), at = (3900, 3000, 0), material = 'C24', grounded = True)
box('beam b', (4000, 60, 100), at = (0, 3000, 2000), material = 'C24', tags = ['joist'])
box('deck b', (4000, 600, 20), at = (0, 2730, 2100), material = 'OSB 3', tags = ['terrace'])"
            );
            let (evaluated, mut report) =
                ketchup_program::run("bays.star", &source, &BTreeMap::new()).unwrap();
            assert_eq!(report.errors, 0, "{:?}", report.issues);
            let said = summary(&report, &evaluated.model, Some(&exact));
            // A list cut short does not hide it, nor does the exact check.
            let short = summary(&report.first(0, 0), &evaluated.model, Some(&exact));
            assert_eq!(short["load_capacity"], said["load_capacity"]);
            let issues = report.issues.clone();
            report.apply_refined(ketchup_program::refine(
                &evaluated.model,
                &ketchup_program::ExactShapes::default(),
            ));
            assert_eq!(report.issues, issues);
            (said, report.exit_code())
        };
        let (failed, code) = summarized(right);
        assert_eq!((&failed["state"], code), (&json!("failed"), 1));
        assert_eq!(failed["load_capacity"]["fail"], 1);
        assert_eq!(failed["load_capacity"]["tags_unused"], json!([]));

        let on = |tags: &str| right.replace("on = ['deck', 'terrace']", tags);
        // Nothing but the call says that beam b is a member.
        let alone = on("on = ['deck']").replace(
            "self_weight(['frame', 'joist', 'deck', 'terrace'])",
            "self_weight(['frame', 'deck'])",
        );
        for (declared, call, unused) in [
            (
                on("on = ['deck', 'terrase']"),
                "area_load(\"live\")",
                "terrase",
            ),
            (
                alone.replace("only = ['frame', 'joist']", "only = ['frame', 'jiost']"),
                "load_path()",
                "jiost",
            ),
            (
                alone.replace(
                    "only = ['frame', 'joist']",
                    "name = 'bays', only = ['frame', 'jiost']",
                ),
                "load_path(name=\"bays\")",
                "jiost",
            ),
        ] {
            let (open, code) = summarized(&declared);
            assert_eq!(
                (&open["state"], code),
                (&json!("incomplete"), 3),
                "{declared}{open:#}"
            );
            let loads = &open["load_capacity"];
            assert_eq!(loads["state"], "incomplete");
            // Nothing else says so.
            assert_eq!(
                (&loads["fail"], &loads["not_verified"]),
                (&json!(0), &json!(0))
            );
            assert_eq!(loads["uncalculated"], json!([]));
            let [lost] = loads["tags_unused"].as_array().unwrap().as_slice() else {
                panic!("{declared}{loads:#}");
            };
            assert_eq!(
                (&lost["call"], &lost["unused"]),
                (&json!(call), &json!([unused]))
            );
            assert!(
                lost["hint"].as_str().unwrap().contains("\"terrace\""),
                "{lost:#}"
            );
        }
        // What fails without the lost load fails; a load of zero is lost to nothing.
        let (failed, code) = summarized(&on("on = ['terrace', 'dekc']"));
        assert_eq!((&failed["state"], code), (&json!("failed"), 1));
        let none = on("on = ['deck', 'terrase']").replace("2.0", "0.0");
        let (passed, code) = summarized(&none);
        assert_eq!(
            (&passed["state"], code),
            (&json!("passed"), 0),
            "{passed:#}"
        );
    }

    /// Review run 2055: an area load on two pads, one of them standing on edge, was
    /// lost on that one, and the overloaded beam under it passed without it.
    #[test]
    fn an_area_load_a_part_on_edge_takes_none_of_is_no_pass() {
        let exact = json!({"state":"verified", "distance_measurements_state":"complete"});
        let summarized = |kn_m2: f64, on: &str, high: u32| {
            let source = format!(
                "load_path(only = ['frame'], carriers = ['pad', 'block'])
self_weight(['frame', 'pad', 'block'])
area_load('point', kind = 'imposed', kn_m2 = {kn_m2:?}, on = [{on}], source = 'test')
timber_design({{'C24': 'C24'}})
box('a1', (100, 100, 2000), material = 'C24', grounded = True)
box('a2', (100, 100, 2000), at = (3900, 0, 0), material = 'C24', grounded = True)
box('beam a', (4000, 100, 200), at = (0, 0, 2000), material = 'C24', tags = ['frame'])
box('pad a', (300, 100, 20), at = (1850, 0, 2200), material = 'C24', tags = ['pad'])
box('b1', (100, 60, 2000), at = (0, 3000, 0), material = 'C24', grounded = True)
box('b2', (100, 60, 2000), at = (3900, 3000, 0), material = 'C24', grounded = True)
box('beam b', (4000, 60, 100), at = (0, 3000, 2000), material = 'C24', tags = ['frame'])
box('pad b', (300, 60, {high}), at = (1850, 3000, 2100), material = 'C24', tags = ['block'])"
            );
            let (evaluated, mut report) =
                ketchup_program::run("pads.star", &source, &BTreeMap::new()).unwrap();
            assert_eq!(report.errors, 0, "{:?}", report.issues);
            let said = summary(&report, &evaluated.model, Some(&exact));
            // A list cut short does not hide it, nor does the exact check.
            let short = summary(&report.first(0, 0), &evaluated.model, Some(&exact));
            assert_eq!(short["load_capacity"], said["load_capacity"]);
            let issues = report.issues.clone();
            report.apply_refined(ketchup_program::refine(
                &evaluated.model,
                &ketchup_program::ExactShapes::default(),
            ));
            assert_eq!(report.issues, issues);
            let kinds = issues.iter().map(|issue| issue.kind).collect::<Vec<_>>();
            (said, report.exit_code(), kinds)
        };
        let both = "'pad', 'block'";
        // Lying flat, the pad passes its load on and the beam fails.
        let (failed, code, _) = summarized(200.0, both, 50);
        assert_eq!(
            (&failed["state"], code),
            (&json!("failed"), 1),
            "{failed:#}"
        );
        assert_eq!(failed["load_capacity"]["fail"], 1);
        assert_eq!(failed["load_capacity"]["edge_on"], Value::Null);

        let (open, code, kinds) = summarized(200.0, both, 80);
        assert_eq!(
            (&open["state"], code),
            (&json!("incomplete"), 3),
            "{open:#}"
        );
        let loads = &open["load_capacity"];
        assert_eq!(loads["state"], "incomplete");
        // Nothing else says so.
        assert_eq!(
            (&loads["fail"], &loads["not_verified"]),
            (&json!(0), &json!(0))
        );
        assert_eq!(kinds, [ketchup_program::loads::AREA_LOAD_EDGE_ON]);
        let lost = &loads["edge_on"];
        assert_eq!(
            (&lost["count"], &lost["parts"]),
            (
                &json!(1),
                &json!([{"part": "pad b", "area_loads": ["point"]}])
            )
        );
        assert!(lost["hint"].as_str().unwrap().contains("on=[...]"));

        // A load that is not on it is not lost, nor is one of zero.
        for (kn_m2, on) in [(200.0, "'pad'"), (0.0, both)] {
            let (passed, code, kinds) = summarized(kn_m2, on, 80);
            assert_eq!(
                (&passed["state"], code),
                (&json!("passed"), 0),
                "{on} {kn_m2} {passed:#}"
            );
            assert_eq!(kinds, Vec::<&str>::new());
        }
        // What fails without the lost load fails.
        let (failed, code, _) = summarized(2000.0, both, 80);
        assert_eq!((&failed["state"], code), (&json!("failed"), 1));
    }

    /// Review run 2059: a screw where its two parts do not touch holds nothing, as
    /// the list of issues said where there was a load path, and the program passed.
    #[test]
    fn a_fastener_that_holds_nothing_is_no_pass_and_is_named() {
        let exact = json!({"state":"verified", "distance_measurements_state":"complete"});
        let summarized = |source: &str| {
            let (evaluated, mut report) =
                ketchup_program::run("screws.star", source, &BTreeMap::new()).unwrap();
            assert_eq!(report.errors, 0, "{source} {:?}", report.issues);
            let said = summary(&report, &evaluated.model, Some(&exact));
            // A list cut short does not hide it, nor does the program worker's reply,
            // the report before the exact check or that check.
            let short = summary(&report.first(0, 0), &evaluated.model, Some(&exact));
            assert_eq!(short["stray_fasteners"], said["stray_fasteners"]);
            assert_eq!(short["load_capacity"], said["load_capacity"]);
            let sent = serde_json::to_string(&report).unwrap();
            let sent: Report = serde_json::from_str(&sent).unwrap();
            assert_eq!(sent.loads.stray_fasteners, report.loads.stray_fasteners);
            let before = ketchup_program::report_before_exact(&evaluated);
            assert_eq!(before.loads, report.loads);
            let issues = report.issues.clone();
            report.apply_refined(ketchup_program::refine(
                &evaluated.model,
                &ketchup_program::ExactShapes::default(),
            ));
            assert_eq!(report.issues, issues);
            let kinds = issues.iter().map(|issue| issue.kind).collect::<Vec<_>>();
            (said, report.exit_code(), kinds)
        };
        let passes = |source: &str| {
            let (said, code, kinds) = summarized(source);
            assert_eq!(kinds, Vec::<&str>::new(), "{source}");
            assert_eq!(
                (&said["state"], code),
                (&json!("passed"), 0),
                "{source} {said:#}"
            );
            assert_eq!(said["stray_fasteners"], Value::Null);
            assert_eq!(said["joints_and_holes"]["state"], "checked");
        };
        let beam = "load_path(only = ['frame'], carriers = ['deck'])
area_load('live', kind = 'imposed', kn_m2 = 3.0, on = ['deck'], source = 'test')
timber_design({'C24': 'C24'})
self_weight(['frame', 'deck'])
box('post a', (100, 100, 2000), material = 'C24', grounded = True)
box('post b', (100, 100, 2000), at = (3900, 0, 0), material = 'C24', grounded = True)
box('beam', (4000, 100, 200), at = (0, 0, 2000), material = 'C24', tags = ['frame'])
box('deck', (4000, 600, 20), at = (0, -250, 2200), material = 'OSB 3', tags = ['deck'])
";
        let boxes = "box('beam', (100, 100, 20), grounded = True)
box('post a', (100, 100, 20), at = (0, 0, 20), grounded = True)
";
        let joint = |kind: &str, points: &str| {
            format!("joint('beam', 'post a', kind = '{kind}', fasteners = [{points}])")
        };
        for (program, good) in [(beam, "(50, 50, 2000)"), (boxes, "(50, 50, 20)")] {
            passes(&format!("{program}{}", joint("screw", good)));
            let strays = joint("screw", &format!("{good}, (50, -5000, 0), (50, -6000, 0)"));
            let (open, code, kinds) = summarized(&format!("{program}{strays}"));
            assert_eq!(
                (&open["state"], code),
                (&json!("incomplete"), 3),
                "{open:#}"
            );
            assert_eq!(kinds, [ketchup_program::loads::FASTENER_OFF_CONTACT]);
            assert_eq!(open["joints_and_holes"]["state"], "incomplete");
            let stray = &open["stray_fasteners"];
            assert_eq!(
                (&stray["count"], &stray["joints"]),
                (
                    &json!(2),
                    &json!([{"parts": ["beam", "post a"], "count": 2,
                        "at_mm": [[50.0, -5000.0, 0.0], [50.0, -6000.0, 0.0]]}])
                )
            );
            assert!(stray["hint"].as_str().unwrap().contains("fasteners=[...]"));
        }
        // The member passes without it, which is told apart.
        let (open, ..) = summarized(&format!("{beam}{}", joint("screw", "(50, -5000, 0)")));
        assert_eq!(open["load_capacity"]["state"], "passed");

        // Beside the contact a screw misses the other part; an angle bracket does not,
        // and only in neither part does it hold nothing.
        let apart = "box('beam', (400, 100, 20), grounded = True)
box('post a', (100, 100, 20), at = (0, 0, 20), grounded = True)
";
        passes(&format!("{apart}{}", joint("bracket", "(150, 50, 20)")));
        for (kind, at) in [("screw", "(150, 50, 20)"), ("bracket", "(150, 50, 300)")] {
            let (open, code, _) = summarized(&format!("{apart}{}", joint(kind, at)));
            assert_eq!((&open["state"], code), (&json!("incomplete"), 3), "{kind}");
        }
        // So too for a pair the load path looks at (review run 2060), here under the
        // beam 50 mm beside the post, also across a gap the joint allows.
        for at in ["(50, 50, 2000)", "(150, 50, 2000)"] {
            passes(&format!("{beam}{}", joint("bracket", at)));
        }
        for (kind, at) in [("screw", "(150, 50, 2000)"), ("bracket", "(150, -5000, 0)")] {
            let (open, code, kinds) = summarized(&format!("{beam}{}", joint(kind, at)));
            assert_eq!((&open["state"], code), (&json!("incomplete"), 3), "{kind}");
            assert_eq!(kinds, [ketchup_program::loads::FASTENER_OFF_CONTACT]);
            assert_eq!(open["stray_fasteners"]["count"], 1, "{kind}");
            assert_eq!(open["load_capacity"]["state"], "passed", "{kind}");
        }
        let raised = beam
            .replace("(0, 0, 2000)", "(0, 0, 2004)")
            .replace("2200)", "2204)");
        for (kind, at, strays) in [
            ("bracket", "(150, 50, 2004)", json!(null)),
            ("screw", "(50, 50, 2002)", json!(null)),
            ("screw", "(150, 50, 2004)", json!(1)),
        ] {
            let (said, ..) = summarized(&format!(
                "{raised}joint('beam', 'post a', kind = '{kind}', max_gap = 4, bearing = True, fasteners = [{at}])
joint('beam', 'post b', kind = '{kind}', max_gap = 4, bearing = True)"
            ));
            assert_eq!(said["stray_fasteners"]["count"], strays, "{kind} {at}");
        }

        // Across a gap its joint allows, and a joint that fastens nothing.
        let gap = "box('beam', (100, 100, 20), grounded = True)
box('post a', (100, 100, 20), at = (0, 0, 24), grounded = True)
joint('beam', 'post a', kind = 'dowel', max_gap = 4, fasteners = [(50, 50, 22)])";
        passes(gap);
        passes(&format!("{boxes}{}", joint("contact", "(50, -5000, 0)")));

        // A dowel in the bores drilled for it.
        let (said, _, kinds) = summarized(
            "a = box('a', (18, 400, 600), grounded = True)
b = box('b', (500, 400, 18), at = (18, 0, 300), grounded = True)
dowels(a, b)",
        );
        assert!(
            !kinds.contains(&ketchup_program::loads::FASTENER_OFF_CONTACT),
            "{said:#}"
        );
        assert_eq!(said["stray_fasteners"], Value::Null);

        // Every hinge the library hangs, inset across a reveal and laid on the edge.
        for (x, y, width) in [(20, 0, 400), (2, -18, 400), (0, -18, 400)] {
            let hung = format!(
                "side = box('side', (18, 500, 700), grounded = True)
door = box('door', ({width}, 18, 696), at = ({x}, {y}, 2))
hinge(door, side)"
            );
            let (said, _, kinds) = summarized(&hung);
            assert!(
                !kinds.contains(&ketchup_program::loads::FASTENER_OFF_CONTACT),
                "{hung} {said:#}"
            );
            assert_eq!(said["stray_fasteners"], Value::Null);
        }
    }

    /// Review run 2059: bracing the program declares and that holds nothing was told
    /// only in the list of issues, and a beam that passes without it passed.
    #[test]
    fn declared_bracing_that_holds_nothing_is_no_pass_and_is_named() {
        let exact = json!({"state":"verified", "distance_measurements_state":"complete"});
        let summarized = |kn_m2: f64, declared: &str| {
            let source = format!(
                "load_path(only = ['frame'], carriers = ['deck'])
area_load('live', kind = 'imposed', kn_m2 = {kn_m2:?}, on = ['deck'], source = 'test')
timber_design({{'C24': 'C24'}})
self_weight(['frame', 'deck'])
box('post a', (100, 100, 2000), material = 'C24', grounded = True)
box('post b', (100, 100, 2000), at = (3900, 0, 0), material = 'C24', grounded = True)
box('beam', (4000, 100, 200), at = (0, 0, 2000), material = 'C24', tags = ['frame'])
box('deck', (4000, 600, 20), at = (0, -250, 2200), material = 'OSB 3', tags = ['deck'])
{declared}"
            );
            let (evaluated, report) =
                ketchup_program::run("braced.star", &source, &BTreeMap::new()).unwrap();
            assert_eq!(report.errors, 0, "{:?}", report.issues);
            let said = summary(&report, &evaluated.model, Some(&exact));
            let short = summary(&report.first(0, 0), &evaluated.model, Some(&exact));
            assert_eq!(short["load_capacity"], said["load_capacity"]);
            (said, report.exit_code())
        };
        for declared in [
            "brace(['beam'], by = ['post a'], edge = 'top')",
            "diaphragm(['deck'], anchored_to = ['post a'])",
        ] {
            let (open, code) = summarized(3.0, declared);
            assert_eq!(
                (&open["state"], code),
                (&json!("incomplete"), 3),
                "{declared} {open:#}"
            );
            let loads = &open["load_capacity"];
            assert_eq!(
                (&loads["state"], &loads["fail"], &loads["not_verified"]),
                (&json!("incomplete"), &json!(0), &json!(0))
            );
            let ignored = &loads["ignored_bracing"];
            assert_eq!(ignored["count"], 1, "{ignored:#}");
            let told = &ignored["declarations"][0];
            for said in ["found", "hint"] {
                assert!(!told[said].as_str().unwrap().is_empty(), "{told:#}");
            }
            assert!(!told["parts"].as_array().unwrap().is_empty());
            // What fails all the same fails.
            let (failed, code) = summarized(30.0, declared);
            assert_eq!((&failed["state"], code), (&json!("failed"), 1));
        }
        let (passed, code) = summarized(3.0, "");
        assert_eq!(
            (&passed["state"], code),
            (&json!("passed"), 0),
            "{passed:#}"
        );
        assert_eq!(passed["load_capacity"]["ignored_bracing"], Value::Null);
    }

    /// Review run 1790: a beam that its own weight takes over the limit passed
    /// without it, and nothing said so. The deck on it weighs as much, also where
    /// it is not named as a carrier (review run 1791), and so does a board on that.
    #[test]
    fn a_member_without_its_own_weight_is_no_pass_unless_that_is_meant() {
        let exact = json!({"state":"verified", "distance_measurements_state":"complete"});
        let carried = "load_path(only = ['frame'], carriers = ['deck'])";
        let bare = "load_path(only = ['frame'])";
        let summarized_by = |path: &str, kn_m2: f64, declared: &str| {
            let source = format!(
                "{path}
area_load('live', kind = 'imposed', kn_m2 = {kn_m2}, on = ['deck'], source = 'test')
timber_design({{'C24': 'C24'}})
{declared}
box('post a', (100, 100, 2000), material = 'C24', grounded = True)
box('post b', (100, 100, 2000), at = (3900, 0, 0), material = 'C24', grounded = True)
box('beam', (4000, 100, 200), at = (0, 0, 2000), material = 'C24', tags = ['frame'])
box('deck', (4000, 600, 20), at = (0, -250, 2200), material = 'OSB 3', tags = ['deck'])"
            );
            let (evaluated, mut report) =
                ketchup_program::run("own.star", &source, &BTreeMap::new()).unwrap();
            assert_eq!(report.errors, 0, "{:?}", report.issues);
            let said = summary(&report, &evaluated.model, Some(&exact));
            // A list cut short does not hide it, nor does the exact check.
            let short = summary(&report.first(0, 0), &evaluated.model, Some(&exact));
            assert_eq!(short["load_capacity"], said["load_capacity"]);
            let issues = report.issues.clone();
            report.apply_refined(ketchup_program::refine(
                &evaluated.model,
                &ketchup_program::ExactShapes::default(),
            ));
            assert_eq!(report.issues, issues);
            let kinds = issues.iter().map(|issue| issue.kind).collect::<Vec<_>>();
            assert_eq!(said["state"], said["load_capacity"]["state"], "{said:#}");
            (said["load_capacity"].clone(), report.exit_code(), kinds)
        };
        let summarized = |kn_m2: f64, declared: &str| summarized_by(carried, kn_m2, declared);
        let told = [ketchup_program::loads::OWN_WEIGHT_UNCOUNTED];
        // Without own weight the beam is used to 0.995, with it to 1.02.
        for (declared, parts) in [
            ("", json!(["beam", "deck"])),
            ("self_weight(['frame'])", json!(["deck"])),
            ("self_weight(['deck'])", json!(["beam"])),
            (
                "weight_left_out(['deck'], reason = 'in live')",
                json!(["beam"]),
            ),
        ] {
            let kn_m2 = if declared.starts_with("self") {
                3.0
            } else {
                5.25
            };
            let (loads, code, kinds) = summarized(kn_m2, declared);
            assert_eq!(
                (&loads["state"], code),
                (&json!("incomplete"), 3),
                "{declared}{loads:#}"
            );
            assert_eq!(kinds, told, "{declared}");
            let out = &loads["own_weight_uncounted"];
            assert_eq!(out["parts"], parts, "{declared}");
            assert_eq!(out["count"], parts.as_array().unwrap().len());
            assert!(
                out["hint"].as_str().unwrap().contains("self_weight([...])"),
                "{out:#}"
            );
        }
        // At 5.1 kN/m² the deck decides: 0.993 without its weight, 1.02 with it.
        let (loads, code, kinds) = summarized_by(bare, 5.1, "self_weight(['frame'])");
        assert_eq!((&loads["state"], code), (&json!("incomplete"), 3));
        assert_eq!(loads["own_weight_uncounted"]["parts"], json!(["deck"]));
        assert_eq!(kinds, told);
        let (loads, code, _) = summarized_by(bare, 5.1, "self_weight(['frame', 'deck'])");
        assert_eq!((&loads["state"], code), (&json!("failed"), 1), "{loads:#}");
        // A board on that deck loads the beam too; one on the floor does not.
        let board = |y: i32, z: i32| {
            format!(
                "self_weight(['frame', 'deck'])
box('board', (500, 300, 18), at = (1000, {y}, {z}), material = 'OSB 3')"
            )
        };
        let (loads, code, _) = summarized_by(bare, 3.0, &board(-100, 2220));
        assert_eq!((&loads["state"], code), (&json!("incomplete"), 3));
        assert_eq!(loads["own_weight_uncounted"]["parts"], json!(["board"]));
        let (loads, code, _) = summarized_by(bare, 3.0, &board(2000, 0));
        assert_eq!((&loads["state"], code), (&json!("passed"), 0), "{loads:#}");
        // The deck shown a second time in other detail weighs nothing more.
        let twice = "alternatives(['sketch', 'frame'])
production(tags = ['frame', 'deck'])
self_weight(['frame', 'deck'])
box('sketch', (500, 300, 18), at = (1000, -100, 2220), material = 'OSB 3', tags = ['sketch'])";
        let (loads, code, _) = summarized_by(bare, 3.0, twice);
        assert_eq!((&loads["state"], code), (&json!("passed"), 0), "{loads:#}");
        // What fails without it fails.
        let (loads, code, _) = summarized(6.0, "");
        assert_eq!((&loads["state"], code), (&json!("failed"), 1));
        // Counted, it decides.
        let whole = "self_weight(['frame', 'deck'])";
        for (kn_m2, state, code) in [(5.25, "failed", 1), (3.0, "passed", 0)] {
            let (loads, got, kinds) = summarized(kn_m2, whole);
            assert_eq!((&loads["state"], got), (&json!(state), code), "{loads:#}");
            assert_eq!(loads["own_weight_uncounted"], Value::Null);
            assert_eq!(loads["own_weight_left_out"], json!([]));
            assert_eq!(kinds, Vec::<&str>::new());
        }
        // Left out on purpose the check is made, and says without what.
        let (loads, code, kinds) = summarized(5.25, "weight_left_out(reason = 'by hand')");
        assert_eq!((&loads["state"], code), (&json!("passed"), 0), "{loads:#}");
        assert_eq!(kinds, Vec::<&str>::new());
        assert_eq!(
            loads["own_weight_left_out"],
            json!([{"count": 2, "parts": ["beam", "deck"], "reason": "by hand"}])
        );
    }

    #[test]
    fn a_load_that_reaches_no_member_leaves_the_load_check_incomplete() {
        // The cover lies on laths that are neither members nor carriers: its
        // load reaches nothing. Laths on the beam leave its check open too,
        // laths beside it do not.
        let on_the_beam = "load_path(only = ['frame'])
self_weight(['frame'])
area_load('live', kind = 'imposed', kn_m2 = 2.0, on = ['cover'], source = 'test')
timber_design({'C24': 'C24'})
box('post a', (100, 100, 2000), material = 'C24', grounded = True)
box('post b', (100, 100, 2000), at = (3900, 0, 0), material = 'C24', grounded = True)
box('beam', (4000, 100, 200), at = (0, 0, 2000), material = 'C24', tags = ['frame'])
box('lath 1', (50, 600, 30), at = (500, -250, 2200), material = 'C24')
box('lath 2', (50, 600, 30), at = (3400, -250, 2200), material = 'C24')
box('cover', (4000, 600, 10), at = (0, -250, 2230), material = 'OSB', tags = ['cover'])";
        let beside_it = on_the_beam.replace("-250, 22", "1000, 22");
        for (source, open) in [(on_the_beam, 1), (beside_it.as_str(), 0)] {
            let (evaluated, report) =
                ketchup_program::run("lost.star", source, &BTreeMap::new()).unwrap();
            assert_eq!(report.errors, 0, "{:?}", report.issues);
            assert_eq!(
                report.loads.unassigned.keys().collect::<Vec<_>>(),
                ["cover"]
            );
            let exact = json!({"state":"verified", "distance_measurements_state":"complete"});
            let summary = summary(&report, &evaluated.model, Some(&exact));
            assert_eq!(summary["load_capacity"]["not_verified"], open);
            assert_eq!(summary["load_capacity"]["fail"], 0);
            assert_eq!(summary["load_capacity"]["unassigned_loads"], 1);
            assert_eq!(summary["load_capacity"]["state"], "incomplete");
            assert_eq!(summary["state"], "incomplete");
        }
    }

    #[test]
    fn an_overloaded_hanger_fails_the_load_check_and_a_strong_one_passes_it() {
        // A joist on a hanger at the header and a post at its far end.
        let source = |rating_n: u32| {
            format!(
                "load_path(only = ['frame'], carriers = ['deck'])
area_load('live', kind = 'imposed', kn_m2 = 2.0, on = ['deck'], source = 'test')
timber_design({{'C24': 'C24'}})
weight_left_out(reason = 'calculated by hand without it')
header = box('header', (120, 2000, 240), material = 'C24', grounded = True)
joist = box('joist', (3000, 60, 200), at = (120, 500, 40), material = 'C24', tags = ['frame'])
box('post', (100, 60, 240), at = (3020, 500, -200), material = 'C24', grounded = True)
box('deck', (3000, 600, 20), at = (120, 230, 240), material = 'OSB', tags = ['deck'])
joint(joist, header, kind = 'hanger', bearing = True,
      rating = connector_rating(load_n = {rating_n}, basis = 'design', source = 'ETA-00/0000'))"
            )
        };
        let exact = json!({"state":"verified", "distance_measurements_state":"complete"});
        let state = |rating_n: u32| {
            let (evaluated, report) =
                ketchup_program::run("hanger.star", &source(rating_n), &BTreeMap::new()).unwrap();
            assert_eq!(report.errors, 0, "{:?}", report.issues);
            let summary = summary(&report, &evaluated.model, Some(&exact));
            (
                summary["load_capacity"]["state"].clone(),
                summary["load_capacity"]["bearing_joints_failed"].clone(),
            )
        };
        // A pass covers vertical loads only, and says so.
        let (evaluated, report) =
            ketchup_program::run("hanger.star", &source(50_000), &BTreeMap::new()).unwrap();
        let passed = summary(&report, &evaluated.model, Some(&exact));
        assert_eq!(passed["load_capacity"]["loads_considered"], "gravity_only");
        assert_eq!(
            passed["load_capacity"]["not_checked"],
            json!([
                "wind",
                "horizontal_stability",
                "bending_with_axial_force_6.23_6.24"
            ])
        );
        assert!(
            report.design.basis[0].contains("wind"),
            "{:?}",
            report.design.basis
        );
        assert_eq!(state(500), (json!("failed"), json!(1)));
        assert_eq!(state(50_000), (json!("passed"), json!(0)));
    }

    /// Review run 1787: without `load_path()` the load on a bearing joint is not
    /// computed, and the summary passed without a word of the joint.
    #[test]
    fn a_bearing_joint_without_a_load_is_no_pass_and_says_what_is_missing() {
        let exact = json!({"state":"verified", "distance_measurements_state":"complete"});
        let summarized = |joint: &str| {
            let source = format!(
                "header = box('header', (120, 2000, 240), grounded = True)
joist = box('joist', (3000, 60, 200), at = (120, 500, 40))
joint(joist, header, {joint})"
            );
            let (evaluated, report) =
                ketchup_program::run("hanger.star", &source, &BTreeMap::new()).unwrap();
            assert_eq!(report.errors, 0, "{:?}", report.issues);
            let said = summary(&report, &evaluated.model, Some(&exact));
            // A list cut short does not hide it.
            let short = summary(&report.first(0, 0), &evaluated.model, Some(&exact));
            assert_eq!(short["load_capacity"], said["load_capacity"]);
            (said, report.exit_code())
        };
        let unasked = |said: &Value| {
            let left = said["not_assessed"].as_array().unwrap();
            left.contains(&json!("load_capacity"))
        };
        let (open, code) = summarized(
            "kind = 'hanger', bearing = True, rating = connector_rating(load_n = 5000, basis = 'design', source = 'ETA-00/0000')",
        );
        assert_eq!(code, 3);
        assert_eq!(open["state"], "incomplete", "{open:#}");
        assert!(!unasked(&open), "{open:#}");
        let loads = &open["load_capacity"];
        assert_eq!(loads["state"], "incomplete", "{open:#}");
        assert_eq!(loads["members"], 0);
        assert_eq!(loads["bearing_joints_not_verified"], 1);
        let joint = &loads["joints_open"][0];
        assert_eq!(joint["parts"], json!(["joist", "header"]), "{open:#}");
        assert_eq!(
            joint["missing"],
            json!([ketchup_program::joint_check::NO_LOAD])
        );

        // A joint that bears nothing asks for no load check.
        let (control, code) = summarized("kind = 'screw'");
        assert_eq!(code, 0);
        assert_eq!(control["state"], "passed", "{control:#}");
        assert_eq!(control["load_capacity"], Value::Null);
        assert!(unasked(&control), "{control:#}");
    }
}
