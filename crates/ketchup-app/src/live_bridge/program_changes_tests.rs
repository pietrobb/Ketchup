use super::program_edit::exact_assemblies::settled;
use super::*;
use crate::live_bridge::program_changes::SHOWN_CHANGES;

const SHELF: &str = "left = box(\"left\", (18, 300, 700), grounded=True)
right = box(\"right\", (18, 300, 700), at=(618, 0, 0), grounded=True)
shelf = box(\"shelf\", (600, 300, 18), at=(18, 0, 300))
";
const PLACE: &str = "at=(18, 0, 300)";
const MOVED: &str = "at=(23, 0, 300)";

fn apply(source: &str, replace_document: bool) -> Request {
    Request::ApplyProgram {
        source_folder: None,
        expected: None,
        source: source.into(),
        overrides: None,
        file_name: Some("changes.star".into()),
        replace_document,
    }
}

fn move_shelf(expected: Stamp) -> Request {
    Request::PatchProgram {
        expected,
        edits: vec![SourceEdit {
            old: PLACE.into(),
            new: MOVED.into(),
        }],
    }
}

fn page(expected: Stamp, offset: usize) -> Request {
    Request::ProgramReport {
        expected,
        section: ReportSection::Changes,
        offset,
        limit: 7,
    }
}

fn assert_shelf_moved(changes: &Value) {
    assert_eq!(changes["state"], "compared", "{changes:#}");
    let relations = changes["relations"].as_array().unwrap();
    let left = (relations.iter())
        .find(|row| row["parts"] == json!(["left", "shelf"]))
        .unwrap_or_else(|| panic!("{changes:#}"));
    assert_eq!(left["before"]["kind"], "contact");
    assert_eq!(left["after"], json!({"kind": "gap", "gap_mm": 5.0}));
    assert_eq!(relations[0]["after"]["status"], "collision", "{changes:#}");
    assert_eq!(changes["issues"][0]["about"], "collision");
}

#[test]
fn moving_one_part_answers_with_the_changed_relations_and_both_numbers() {
    let (mut app, mut bridge) = setup();
    let created = bridge.execute(&mut app, apply(SHELF, true), false).unwrap();
    assert_eq!(created["changes"]["state"], "unknown", "{created:#}");
    assert!(created["report"]["relations"].is_array());

    let before = app.live_bridge_stamp();
    let checked = bridge
        .execute(
            &mut app,
            Request::CheckProgram {
                expected: None,
                source: Some(SHELF.replace(PLACE, MOVED)),
                edits: None,
                overrides: None,
                file_name: None,
                source_folder: None,
            },
            false,
        )
        .unwrap();
    assert_shelf_moved(&checked["changes"]);
    assert_eq!(app.live_bridge_stamp(), before);

    let moved = bridge
        .execute(&mut app, move_shelf(before.clone()), false)
        .unwrap();
    assert_shelf_moved(&moved["changes"]);
    assert_eq!(moved["changes"]["since"], json!(before));
    assert_eq!(moved["changes"]["truncated"], false);
    assert_eq!(moved["changes"], checked["changes"]);
    assert!(moved["changes"].get("incomplete").is_none());
    // The preview of the model's first relations says nothing of the edit.
    assert!(moved["report"].get("relations").is_none());
    let after = app.live_bridge_stamp();
    let paged = bridge.execute(&mut app, page(after, 0), false).unwrap();
    assert_eq!(paged["counts"], moved["changes"]["counts"]);

    // An undone state has no report at hand: its edit makes one beside its
    // plan, and until then nothing is claimed of it.
    bridge
        .execute(&mut app, Request::Undo { expected: None }, false)
        .unwrap();
    let undone = app.live_bridge_stamp();
    let nothing = bridge
        .execute(&mut app, page(undone.clone(), 0), false)
        .unwrap();
    assert_eq!(nothing["state"], "unknown", "{nothing:#}");
    assert_eq!(nothing["total"], 0);
    let again = bridge
        .execute(&mut app, move_shelf(undone.clone()), false)
        .unwrap();
    assert_shelf_moved(&again["changes"]);
    assert_eq!(again["changes"]["since"], json!(undone));
}

/// Review run 2012: the wall left and the limit stood only in sentences. They are
/// read by key here.
#[test]
fn an_edit_of_a_thin_wall_is_answered_with_its_numbers_and_the_limit() {
    let numbers = |wall: f64| {
        json!({"value": wall, "unit": "mm",
            "required": {"comparison": ">=", "value": 4.0}})
    };
    let (mut app, mut bridge) = setup();
    let source = "workshop(drills=[(5, 40)], cutters=[(8, 20)], corner_radius=4, min_wall=4)
p = box(\"plate\", (200, 100, 18), grounded=True)
pocket(p, \"z+\", rect=(50, 30, 110, 70), depth=17.5, id=\"seat\")
";
    bridge
        .execute(&mut app, apply(source, true), false)
        .unwrap();
    let edit = Request::PatchProgram {
        expected: app.live_bridge_stamp(),
        edits: vec![SourceEdit {
            old: "depth=17.5".into(),
            new: "depth=16".into(),
        }],
    };
    let edited = bridge.execute(&mut app, edit, false).unwrap();
    let row = &edited["changes"]["issues"][0];
    assert_eq!(row["about"], "wall_too_thin", "{edited:#}");
    assert_eq!(row["measured_before"], numbers(0.5), "{row:#}");
    assert_eq!(row["measured_after"], numbers(2.0), "{row:#}");
    for (section, field) in [
        (ReportSection::Issues, "measured"),
        (ReportSection::Changes, "measured_after"),
    ] {
        let request = Request::ProgramReport {
            expected: app.live_bridge_stamp(),
            section,
            offset: 0,
            limit: 7,
        };
        let paged = bridge.execute(&mut app, request, false).unwrap();
        assert_eq!(paged["rows"][0][field], numbers(2.0), "{paged:#}");
    }
}

/// Review run 2014: U and its limit stood only in sentences, and the summary sent
/// the reader to a report no answer held. They are read by key here.
#[test]
fn an_edit_of_a_cold_wall_is_answered_with_u_and_its_limit() {
    let numbers = |u: f64| {
        json!({"value": u, "unit": "W/(m²K)",
            "required": {"comparison": "<=", "value": 0.22}})
    };
    let (mut app, mut bridge) = setup();
    let source = "site('SK')
box('block', (100, 100, 100), grounded=True)
thermal_check('wall S', element='wall', layers=[
    {'name': 'plaster', 'thickness': 15, 'lambda': 0.75, 'mu': 10},
    {'name': 'masonry', 'thickness': 240, 'lambda': 0.30, 'mu': 10},
    {'name': 'wool', 'thickness': 20, 'lambda': 0.04, 'mu': 1},
], theta_i=20, phi_i=50, phi_e=84, theta_e=-15)
";
    bridge
        .execute(&mut app, apply(source, true), false)
        .unwrap();
    let edit = Request::PatchProgram {
        expected: app.live_bridge_stamp(),
        edits: vec![SourceEdit {
            old: "'thickness': 20,".into(),
            new: "'thickness': 40,".into(),
        }],
    };
    let edited = bridge.execute(&mut app, edit, false).unwrap();
    let row = &edited["changes"]["issues"][0];
    assert_eq!(row["about"], "thermal_requirement_failed", "{edited:#}");
    assert_eq!(row["measured_before"], numbers(0.671), "{row:#}");
    assert_eq!(row["measured_after"], numbers(0.503), "{row:#}");
    let thermal = &edited["validation"]["thermal"];
    assert_eq!(thermal["state"], "failed", "{edited:#}");
    let details = thermal["details"].as_str().unwrap();
    assert!(details.contains("section=thermal"), "{details}");

    // Asked for by the name the summary gives.
    let request = Request::ProgramReport {
        expected: app.live_bridge_stamp(),
        section: serde_json::from_value(json!("thermal")).unwrap(),
        offset: 0,
        limit: 7,
    };
    let paged = bridge.execute(&mut app, request, false).unwrap();
    assert_eq!(paged["total"], 1, "{paged:#}");
    let wall = &paged["rows"][0];
    assert_eq!(wall["name"], "wall S");
    assert!((wall["u_w_m2k"].as_f64().unwrap() - 1.0 / 1.99).abs() < 1e-9);
    assert_eq!(
        wall["limit"],
        json!({"quantity": "U", "comparison": "<=", "value": 0.22, "unit": "W/(m²K)"})
    );
    assert_eq!(wall["transmittance"], "fail");
    assert_eq!(wall["surface"], "pass");
    assert!(paged["thermal_basis"].to_string().contains("EN ISO 6946"));
}

/// Review run 1924: a screw turned into kind="none" was answered as no change.
#[test]
fn an_edit_of_a_joint_alone_is_answered_with_what_it_was() {
    let (mut app, mut bridge) = setup();
    let screwed = format!("{SHELF}joint(shelf, left, kind=\"screw\", name=\"fix\")\n");
    bridge
        .execute(&mut app, apply(&screwed, true), false)
        .unwrap();
    let edit = Request::PatchProgram {
        expected: app.live_bridge_stamp(),
        edits: vec![SourceEdit {
            old: "kind=\"screw\"".into(),
            new: "kind=\"none\"".into(),
        }],
    };
    let loosened = bridge.execute(&mut app, edit, false).unwrap();
    let changes = &loosened["changes"];
    assert_eq!(changes["state"], "compared", "{changes:#}");
    assert_eq!(changes["counts"]["relations"]["changed"], 1, "{changes:#}");
    let row = &changes["relations"][0];
    assert_eq!(row["parts"], json!(["left", "shelf"]));
    let kinds = ["before", "after"].map(|side| row[side]["joints"][0]["kind"].clone());
    assert_eq!(kinds, [json!("screw"), json!("none")]);
}

#[test]
fn an_edit_of_many_parts_admits_what_its_answer_leaves_out_and_pages_it() {
    let (mut app, mut bridge) = setup();
    let row = |gap: u32| {
        format!(
            "for i in range(40):\n    box(\"p%d\" % i, (20, 20, 20), at=(i * (20 + {gap}), 0, 0), grounded=True)\n"
        )
    };
    bridge
        .execute(&mut app, apply(&row(5), true), false)
        .unwrap();
    let wider = bridge
        .execute(&mut app, apply(&row(7), false), false)
        .unwrap();
    let changes = &wider["changes"];
    assert_eq!(changes["counts"]["relations"]["changed"], 39, "{changes:#}");
    assert_eq!(
        changes["relations"].as_array().unwrap().len(),
        SHOWN_CHANGES
    );
    assert_eq!(changes["truncated"], true);

    let stamp = app.live_bridge_stamp();
    let (mut rows, mut offset) = (Vec::new(), 0);
    loop {
        let paged = bridge
            .execute(&mut app, page(stamp.clone(), offset), false)
            .unwrap();
        rows.extend(paged["rows"].as_array().unwrap().iter().cloned());
        match paged["next_offset"].as_u64() {
            Some(next) => offset = next as usize,
            None => break,
        }
    }
    let gaps: Vec<_> = rows
        .iter()
        .filter(|row| row["about"] == "relation")
        .collect();
    assert_eq!(gaps.len(), 39);
    for row in gaps {
        assert_eq!(
            (&row["before"]["gap_mm"], &row["after"]["gap_mm"]),
            (&json!(5.0), &json!(7.0))
        );
    }
}

/// Industruino's box, 2026-12-27: a loop took over the axis of the rail. The AI is told so
/// with the edit that brings it, also once the solids are measured, and the edit stands.
#[test]
fn an_edit_whose_loop_overwrites_a_variable_is_applied_and_says_so() {
    let source = |name: &str| {
        format!(
            "LY = 60\nbase = box(\"base\", (200, 2 * LY, 5), grounded=True)\ncut(base, profile=[(5, 5), (9, 5), (5, 9)], through=True, name=\"notch\")\nfor x in (20, 30):\n    {name} = 81\n    box(\"led%d\" % x, (2, 2, 5), at=(x, {name}, 5))\nbox(\"rail\", (200, 27, 1), at=(0, LY - 13.5, 5))\n"
        )
    };
    let told = |answer: &Value| {
        (answer["report"]["issues"].as_array().unwrap().iter())
            .filter(|issue| issue["kind"] == "loop_overwrites_variable")
            .map(|issue| issue["message"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    let (mut app, mut bridge) = setup();
    let own = bridge
        .execute(&mut app, apply(&source("LEDY"), true), false)
        .unwrap();
    assert_eq!(told(&own), Vec::<String>::new());
    let edited = bridge
        .execute(&mut app, apply(&source("LY"), false), false)
        .unwrap();
    assert_eq!(
        told(&edited),
        [
            "LY is set at line 1, but the loop at line 4 gives it another value at line 5, and line 7 uses what the loop left in it"
        ]
    );
    let brought = (edited["changes"]["issues"].as_array().unwrap().iter())
        .find(|row| row["about"] == "loop_overwrites_variable")
        .unwrap_or_else(|| panic!("{:#}", edited["changes"]));
    assert_eq!(brought["change"], "added");
}

/// Past its limit the near-gap check lists only the first pairs: an edit that
/// closes one of them moves another into the list.
#[test]
fn an_edit_names_the_issue_kinds_its_reports_list_only_in_part() {
    let (mut app, mut bridge) = setup();
    let row = |first: f64| {
        format!(
            "for i in range(103):\n    box(\"p%d\" % i, (20, 20, 20), at=({first} if i == 0 else i * 20.5, 0, 0), grounded=True)\n"
        )
    };
    let created = bridge
        .execute(&mut app, apply(&row(0.0), true), false)
        .unwrap();
    assert!(created["changes"].get("incomplete").is_none());
    let closed = bridge
        .execute(&mut app, apply(&row(0.5), false), false)
        .unwrap();
    let changes = &closed["changes"];
    assert_eq!(changes["state"], "compared", "{changes:#}");
    assert_eq!(changes["issues"], json!([]), "{changes:#}");
    assert_eq!(
        changes["incomplete"]["issues"],
        json!(["near_gap", "near_gap_unverified"])
    );
    assert_eq!(changes["relations"][0]["parts"], json!(["p0", "p1"]));
    assert_eq!(changes["relations"][0]["after"]["kind"], "contact");
    let stamp = app.live_bridge_stamp();
    let paged = bridge.execute(&mut app, page(stamp, 0), false).unwrap();
    assert_eq!(paged["incomplete"], changes["incomplete"], "{paged:#}");
}

/// The exact check may end after the answer: the page then compares what it
/// measured on the solids, before and after.
#[test]
fn the_page_of_changes_follows_the_exact_solids() {
    let source = |at: u32| {
        format!(
            "t = extrude(\"t\", profile=[(0, 0), (100, 0), (0, 100)], distance=20, grounded=True)\nc = box(\"c\", (20, 20, 20), at=({at}, {at}, 0), grounded=True)\n"
        )
    };
    let mut wire = Wire::new();
    let first = wire
        .call_within(apply(&source(70), true), Duration::from_secs(60))
        .result
        .unwrap();
    settled(&mut wire, first.clone());
    let second = wire
        .call_within(apply(&source(60), false), Duration::from_secs(60))
        .result
        .unwrap();
    settled(&mut wire, second.clone());
    let request = page(wire.app.live_bridge_stamp(), 0);
    let paged = wire
        .answer_within(request, Duration::from_secs(60))
        .result
        .unwrap();
    let row = (paged["rows"].as_array().unwrap().iter())
        .find(|row| row["about"] == "relation")
        .unwrap_or_else(|| panic!("{paged:#}"));
    assert_eq!(row["change"], "changed", "{paged:#}");
    assert_eq!(row["before"]["gap_mm"], 28.284, "{paged:#}");
    assert_eq!(row["after"]["gap_mm"], 14.142, "{paged:#}");
}

/// Review run 1826: a pin made thicker in its bore showed no change. A fit is
/// no near gap, so its relation is where the clearance is read.
#[test]
fn a_changed_clearance_of_a_pin_in_its_bore_is_told() {
    let source = |radius: f64| {
        let (low, high) = (50.0 - radius, 50.0 + radius);
        format!(
            "board = box(\"board\", (100, 100, 18), grounded=True)
hole(board, \"z+\", at=(50, 50), diameter=8, depth=18, through=True)
pin = extrude(\"pin\", profile=[[\"a\", [{high}, 50], [{low}, 50], {{\"through\": (50, {high})}}], [\"b\", [{low}, 50], [{high}, 50], {{\"through\": (50, {low})}}]], distance=30, at=(0, 0, -5), grounded=True)
"
        )
    };
    let mut wire = Wire::new();
    for (radius, new) in [(3.8, true), (3.84, false)] {
        let applied = wire
            .call_within(apply(&source(radius), new), Duration::from_secs(60))
            .result
            .unwrap();
        settled(&mut wire, applied);
    }
    let request = page(wire.app.live_bridge_stamp(), 0);
    let paged = wire
        .answer_within(request, Duration::from_secs(60))
        .result
        .unwrap();
    assert_eq!(paged["state"], "compared", "{paged:#}");
    let mut rows = paged["rows"].clone();
    // The round outlines are followed by chords, so the play is a hair off.
    for (side, gap) in [("before", 0.2), ("after", 0.16)] {
        let state = rows[0][side].as_object_mut().unwrap();
        let play = state.remove("play").unwrap();
        let sides: Vec<_> = (play.as_array().unwrap().iter())
            .flat_map(|play| play["sides_mm"].as_array().unwrap())
            .map(|mm| mm.as_f64().unwrap())
            .collect();
        assert_eq!(sides.len(), 4, "{play}");
        let near = |mm: &f64| (mm - gap).abs() < 0.002;
        assert!(sides.iter().all(near), "{side}: {play}");
    }
    assert_eq!(
        rows,
        json!([{"change": "changed", "about": "relation", "parts": ["board", "pin"],
            "before": {"kind": "gap", "gap_mm": 0.2},
            "after": {"kind": "gap", "gap_mm": 0.16}}])
    );
}

/// Review run 1904: a pocket made wider or deeper under a part that still touches
/// it read the same before and after, as if nothing had changed between the two.
/// Review run 1906: so did one in a recess of an outline or a cut, which is a plain
/// contact or gap of the solids. Review run 1942: and by how much it changed. Review
/// run 1946: also where only a part of a wall did, and review run 1948: only its corners.
#[test]
fn a_changed_fit_of_a_part_in_its_pocket_is_told() {
    const FAR: &str = "box(\"far\", (10, 10, 10), at=(900, 0, 0), grounded=True)\n";
    let seat = |cut: &str| {
        format!(
            "board = box(\"board\", (200, 100, 18), grounded=True)\n{cut}\nbox(\"peg\", (20, 60, 40), at=(50, 20, 6))\n"
        )
    };
    let pocket = |rect: &str, depth: u32| {
        seat(&format!(
            "pocket(board, \"z+\", rect=({rect}), depth={depth}, id=\"seat\")"
        ))
    };
    let tool = |wide: u32| {
        seat(&format!(
            "subtract(board, box(\"t\", ({wide}, 60, 12), at=(50, 20, 6), tool=True))"
        ))
    };
    let cut = |(x0, y0, x1, y1): (u32, u32, u32, u32)| {
        seat(&format!(
            "cut(board, profile=[({x0}, {y0}), ({x1}, {y0}), ({x1}, {y1}), ({x0}, {y1})], depth=12, name=\"seat\")"
        ))
    };
    let channel = |(left, right): (u32, u32), y: i32| {
        format!(
            "extrude(\"board\", profile=[(0, 0), (60, 0), (60, 30), ({right}, 30), ({right}, 10), ({left}, 10), ({left}, 30), (0, 30)], distance=100, grounded=True)\nbox(\"peg\", (20, 20, 100), at=(20, {y}, 0), grounded=True)\n"
        )
    };
    let snug = pocket("50, 20, 70, 80", 12);
    let mut wire = Wire::new();
    let mut found = Vec::new();
    for (name, from, to) in [
        ("wider", snug.clone(), pocket("50, 20, 80, 80", 12)),
        ("deeper", snug.clone(), pocket("50, 20, 70, 80", 15)),
        (
            "looser all round",
            pocket("48, 18, 72, 82", 12),
            pocket("45, 15, 75, 85", 12),
        ),
        (
            "a tenth to over a millimetre",
            seat("pocket(board, \"z+\", rect=(49.9, 19.9, 70.1, 80.1), depth=12, id=\"seat\")"),
            seat("pocket(board, \"z+\", rect=(48.9, 18.9, 71.1, 81.1), depth=12, id=\"seat\")"),
        ),
        ("wider tool", tool(20), tool(30)),
        ("edited elsewhere", snug.clone(), format!("{snug}{FAR}")),
        ("looser cut", cut((48, 18, 72, 82)), cut((45, 15, 75, 85))),
        (
            "a rib on a part of its wall",
            cut((48, 18, 72, 82)),
            seat(
                "cut(board, profile=[(48, 18), (72, 18), (72, 82), (48, 82), (48, 37), (49.5, 37), (49.5, 33), (48, 33)], depth=12, name=\"seat\")",
            ),
        ),
        (
            "its corners rounded to the cutter",
            cut((48, 18, 72, 82)),
            format!(
                "{}fillet(board, edges=[[\"seat.segment1\", \"seat.segment2\"], [\"seat.segment2\", \"seat.segment3\"], [\"seat.segment3\", \"seat.segment4\"], [\"seat.segment4\", \"seat.segment1\"]], radius=6)\n",
                cut((48, 18, 72, 82))
            ),
        ),
        (
            "looser channel",
            channel((15, 45), 10),
            channel((12, 48), 10),
        ),
        (
            "channel wider on one side, off its floor",
            channel((15, 45), 12),
            channel((15, 48), 12),
        ),
        (
            "channel, edited elsewhere",
            channel((15, 45), 10),
            format!("{}{FAR}", channel((15, 45), 10)),
        ),
        (
            "under the channel",
            channel((15, 45), -20),
            channel((12, 48), -20),
        ),
    ] {
        for (source, new) in [(from, true), (to, false)] {
            let applied = wire
                .call_within(apply(&source, new), Duration::from_secs(60))
                .result
                .unwrap();
            settled(&mut wire, applied);
        }
        let paged = wire
            .answer_within(
                page(wire.app.live_bridge_stamp(), 0),
                Duration::from_secs(60),
            )
            .result
            .unwrap();
        assert_eq!(paged["state"], "compared", "{name}: {paged:#}");
        let row = (paged["rows"].as_array().unwrap().iter())
            .find(|row| row["about"] == "relation" && row["parts"] == json!(["board", "peg"]))
            .map(|row| {
                let area = |side: &str| row[side]["area_mm2"].as_f64();
                let play = |side: &str| -> Vec<_> {
                    (row[side]["play"].as_array().into_iter().flatten())
                        .map(|play| play["sides_mm"].clone())
                        .collect()
                };
                (
                    row["change"].as_str().unwrap().to_owned(),
                    [area("before"), area("after")],
                    json!([play("before"), play("after")]),
                )
            });
        found.push((name, row));
    }
    let row = |areas: [Option<f64>; 2], play: Value| Some(("changed".to_owned(), areas, play));
    // It rests on the floor as before: the play alone tells the edit.
    let same = [None, None];
    assert_eq!(
        found,
        [
            (
                "wider",
                row(
                    [Some(3120.0), Some(2400.0)],
                    json!([
                        [[0.0, 0.0], [0.0, 0.0], [0.0, null]],
                        [[0.0, 10.0], [0.0, 0.0], [0.0, null]]
                    ])
                )
            ),
            (
                "deeper",
                row(
                    [Some(3120.0), Some(1920.0)],
                    json!([
                        [[0.0, 0.0], [0.0, 0.0], [0.0, null]],
                        [[0.0, 0.0], [0.0, 0.0], [3.0, null]]
                    ])
                )
            ),
            (
                "looser all round",
                row(
                    same,
                    json!([
                        [[2.0, 2.0], [2.0, 2.0], [0.0, null]],
                        [[5.0, 5.0], [5.0, 5.0], [0.0, null]]
                    ])
                )
            ),
            (
                "a tenth to over a millimetre",
                row(
                    same,
                    json!([
                        [[0.1, 0.1], [0.1, 0.1], [0.0, null]],
                        [[1.1, 1.1], [1.1, 1.1], [0.0, null]]
                    ])
                )
            ),
            (
                "wider tool",
                row(
                    [Some(3120.0), Some(2400.0)],
                    json!([
                        [[0.0, 0.0], [0.0, 0.0], [0.0, null]],
                        [[0.0, 10.0], [0.0, 0.0], [0.0, null]]
                    ])
                )
            ),
            ("edited elsewhere", None),
            (
                "looser cut",
                row(
                    same,
                    json!([
                        [[2.0, 2.0], [2.0, 2.0], [0.0, null]],
                        [[5.0, 5.0], [5.0, 5.0], [0.0, null]]
                    ])
                )
            ),
            (
                "a rib on a part of its wall",
                row(
                    same,
                    json!([
                        [[2.0, 2.0], [2.0, 2.0], [0.0, null]],
                        [[0.5, 2.0], [2.0, 2.0], [0.0, null]]
                    ])
                )
            ),
            (
                "its corners rounded to the cutter",
                row(
                    same,
                    json!([
                        [[2.0, 2.0], [2.0, 2.0], [0.0, null]],
                        [[0.489, 0.489], [0.489, 0.489], [0.0, null]]
                    ])
                )
            ),
            (
                "looser channel",
                row(
                    same,
                    json!([[[5.0, 5.0], [0.0, null]], [[8.0, 8.0], [0.0, null]]])
                )
            ),
            // The gap is the least one: 2 mm to the floor in both.
            (
                "channel wider on one side, off its floor",
                row(
                    same,
                    json!([[[5.0, 5.0], [2.0, null]], [[5.0, 8.0], [2.0, null]]])
                )
            ),
            ("channel, edited elsewhere", None),
            // Their boxes only meet: there is no recess to be loose in.
            ("under the channel", None),
        ]
    );
}

/// Review run 1759: a trim leaves the box of its part, so the gap of the boxes
/// hid that an edit changed the gap of the solids, or was given in its place.
#[test]
fn the_changes_of_a_trimmed_part_are_those_of_its_solid() {
    const TRIM: &str = "trim(post, (0, 0, TOP), (0, 0, 1))\n";
    const COMMON: &str = "intersect(post, box(\"t\", (60, 60, TOP), tool=True))\n";
    const STATED: &str = "expect_gap(post, beam, 105)\n";
    let source = |cut: &str, (top, z): (u32, u32), stated: &str| {
        format!(
            "post = box(\"post\", (60, 60, 800), grounded=True)\n{}beam = box(\"beam\", (60, 60, 60), at=(0, 0, {z}), grounded=True)\n{stated}",
            cut.replace("TOP", &top.to_string())
        )
    };
    let mut wire = Wire::new();
    let mut found = Vec::new();
    for (name, from, to, cut, stated) in [
        ("deeper trim", (700, 805), (600, 805), TRIM, ""),
        ("beam moved", (700, 805), (700, 810), TRIM, ""),
        ("boxes overlap", (700, 790), (600, 790), TRIM, ""),
        ("intersected", (700, 805), (600, 805), COMMON, ""),
        (
            "intersected, boxes overlap",
            (700, 790),
            (600, 790),
            COMMON,
            "",
        ),
        ("stated", (700, 805), (600, 805), TRIM, STATED),
    ] {
        for (state, new) in [(from, true), (to, false)] {
            let applied = wire
                .call_within(
                    apply(&source(cut, state, stated), new),
                    Duration::from_secs(60),
                )
                .result
                .unwrap();
            if !applied["exact_collisions"].is_null() {
                settled(&mut wire, applied.clone());
            }
        }
        let request = page(wire.app.live_bridge_stamp(), 0);
        let paged = wire
            .answer_within(request, Duration::from_secs(60))
            .result
            .unwrap();
        assert_eq!(paged["state"], "compared", "{name}: {paged:#}");
        let row = (paged["rows"].as_array().unwrap().iter())
            .find(|row| row["about"] == "relation")
            .cloned();
        found.push((name, row));
    }
    let gaps = |before: f64, after: f64| {
        Some(
            json!({"change": "changed", "about": "relation", "parts": ["beam", "post"],
            "before": {"kind": "gap", "gap_mm": before}, "after": {"kind": "gap", "gap_mm": after}}),
        )
    };
    assert_eq!(
        found,
        [
            ("deeper trim", gaps(105.0, 205.0)),
            ("beam moved", gaps(105.0, 110.0)),
            ("boxes overlap", gaps(90.0, 190.0)),
            ("intersected", gaps(105.0, 205.0)),
            ("intersected, boxes overlap", gaps(90.0, 190.0)),
            ("stated", gaps(105.0, 205.0)),
        ]
    );
}

/// Review run 1760: a post shortened by intersect() showed a gap to its beam and
/// went on carrying it. The statics say what a trim there says.
#[test]
fn a_support_an_edit_cut_away_is_told_as_lost() {
    const BEAM: &str = "load_path(only=[\"f\"])
self_weight([\"f\"])
a = box(\"a\", (100, 100, 1000), grounded=True, material=\"C24\")
box(\"b\", (100, 100, 1000), at=(2900, 0, 0), grounded=True, material=\"C24\")
box(\"beam\", (3000, 100, 200), at=(0, 0, 1000), material=\"C24\", tags=[\"f\"])
";
    // Review run 1761: so did a post on the floor whose foot was cut away.
    let standing = BEAM.replacen(", grounded=True", "", 1);
    let foot = "cut(a, profile=[(-1, -1), (101, -1), (101, 101), (-1, 101)], depth=100, name=\"c\")\nmirror(a, axis=\"z\")\n";
    // Review run 1762: and a post under a bearing joint 100 mm away.
    let hung = BEAM.replace(
        "(3000, 100, 200), at=(0, 0, 1000)",
        "(2800, 100, 200), at=(100, 0, 800)",
    ) + "joint(\"beam\", \"a\", kind=\"hanger\", bearing=True)\njoint(\"beam\", \"b\", kind=\"hanger\", bearing=True)\n";
    // Review run 1763: a tool that is not followed leaves the support open.
    let taken = "t = loft(\"t\", sections=[([(0, 0), (100, 0), (100, 100), (0, 100)], 0), ([(20, 20), (80, 20), (80, 80), (20, 80)], 400)], tool=True, at=(0, 0, 700))\nsubtract(a, t)\n";
    let mut wire = Wire::new();
    for (beam, cut) in [
        (&*hung, taken),
        (&*hung, "trim(a, (0, 0, 700), (0, 0, 1))\n"),
        (BEAM, "trim(a, (0, 0, 900), (0, 0, 1))\n"),
        (
            BEAM,
            "intersect(a, box(\"t\", (100, 100, 900), tool=True))\n",
        ),
        (
            BEAM,
            "cut(a, profile=[(-1, -1), (101, -1), (101, 101), (-1, 101)], depth=100, name=\"c\")\n",
        ),
        (&standing, "trim(a, (0, 0, 100), (0, 0, -1))\n"),
        (
            &standing,
            "intersect(a, box(\"t\", (100, 100, 900), at=(0, 0, 100), tool=True))\n",
        ),
        (&standing, foot),
    ] {
        for (source, new) in [(beam.to_owned(), true), (format!("{beam}{cut}"), false)] {
            let applied = wire
                .call_within(apply(&source, new), Duration::from_secs(60))
                .result
                .unwrap();
            if !applied["exact_collisions"].is_null() {
                settled(&mut wire, applied.clone());
            }
        }
        let mut request = page(wire.app.live_bridge_stamp(), 0);
        if let Request::ProgramReport { limit, .. } = &mut request {
            *limit = 50;
        }
        let paged = wire
            .answer_within(request, Duration::from_secs(60))
            .result
            .unwrap();
        let row = |about: &str, parts: Value| {
            (paged["rows"].as_array().unwrap().iter())
                .find(|row| row["about"] == about && row["parts"] == parts)
                .unwrap_or_else(|| panic!("{cut}: no {about} of {parts} in {paged:#}"))
        };
        if cut == taken {
            // Once measured the parts meet, so nothing says it is not carried.
            let rows = paged["rows"].as_array().unwrap();
            assert!(
                !(rows.iter()).any(|row| row["about"] == "member_not_carried"),
                "{paged:#}"
            );
            for on in ["a", "b"] {
                let carries = row("carries", json!(["beam", on]));
                assert_eq!(carries["change"], "not_comparable", "{carries:#}");
                assert_eq!(carries["after"]["status"], "not_verified", "{carries:#}");
                let why = carries["after"]["missing"][0].as_str().unwrap();
                assert!(why.starts_with("whether joint hanger:beam+a reaches"));
            }
            continue;
        }
        // The floor is no part: only the statics tell of a lost foot.
        if beam != standing {
            let relation = row("relation", json!(["a", "beam"]));
            assert_eq!(relation["after"]["kind"], "gap", "{cut}: {relation:#}");
            assert_eq!(relation["after"]["gap_mm"], 100.0, "{cut}: {relation:#}");
        }
        let carries = row("carries", json!(["beam", "a"]));
        assert_eq!(carries["change"], "removed", "{cut}: {carries:#}");
        let issue = row("member_not_carried", json!(["beam"]));
        assert_eq!(issue["change"], "added", "{cut}: {issue:#}");
    }
}

/// Review run 1764: a board screwed under two beams left the one a tool that is
/// not followed had shaped, and its load to the other, as plain changes.
#[test]
fn a_board_that_may_hang_from_a_beam_is_not_told_as_moved_to_the_other() {
    let mut source = "load_path(only=[\"f\"])
self_weight([\"f\", \"c\"])
timber_design({\"C24\": \"C24\"})
box(\"board\", (2600, 1100, 100), at=(200, 0, 700), material=\"C24\", tags=[\"c\"])
"
    .to_owned();
    for (n, y) in [(1, 0), (2, 1000)] {
        source += &format!(
            "box(\"a{n}\", (100, 100, 1000), at=(0, {y}, 0), grounded=True, material=\"C24\")
box(\"b{n}\", (100, 100, 1000), at=(2900, {y}, 0), grounded=True, material=\"C24\")
box(\"beam{n}\", (2800, 100, 200), at=(100, {y}, 800), material=\"C24\", tags=[\"f\"])
joint(\"beam{n}\", \"a{n}\", kind=\"hanger\", bearing=True)
joint(\"beam{n}\", \"b{n}\", kind=\"hanger\", bearing=True)
joint(\"board\", \"beam{n}\", kind=\"screw\")
"
        );
    }
    let edited = format!(
        "{source}t = loft(\"t\", sections=[([(0, 0), (100, 0), (100, 100), (0, 100)], 0), ([(20, 20), (80, 20), (80, 80), (20, 80)], 200)], tool=True, at=(1400, 0, 700))\nsubtract(\"beam1\", t)\n"
    );
    let mut wire = Wire::new();
    for (source, new) in [(&source, true), (&edited, false)] {
        let applied = wire
            .call_within(apply(source, new), Duration::from_secs(60))
            .result
            .unwrap();
        if !applied["exact_collisions"].is_null() {
            settled(&mut wire, applied.clone());
        }
    }
    let mut request = page(wire.app.live_bridge_stamp(), 0);
    if let Request::ProgramReport { limit, .. } = &mut request {
        *limit = 50;
    }
    let paged = wire
        .answer_within(request, Duration::from_secs(60))
        .result
        .unwrap();
    let carries: Vec<&Value> = (paged["rows"].as_array().unwrap().iter())
        .filter(|row| row["about"] == "carries")
        .collect();
    assert_eq!(carries.len(), 4, "{paged:#}");
    for row in carries {
        assert_eq!(row["change"], "not_comparable", "{row:#}");
        assert_eq!(row["after"]["status"], "not_verified", "{row:#}");
        let why = row["after"]["missing"][0].as_str().unwrap();
        assert!(why.starts_with("whether board hangs from or leans on beam1"));
    }
}

/// Review run 1765: snow the edit left without a value read as snow it took off.
#[test]
fn a_load_an_edit_left_without_a_value_is_told_with_what_it_carries() {
    let source = "load_path(only=[\"f\"])
self_weight([\"f\"])
weight_left_out([\"s\"], reason=\"light\")
box(\"a\", (100, 100, 1000), grounded=True, material=\"C24\")
box(\"b\", (100, 100, 1000), at=(2900, 0, 0), grounded=True, material=\"C24\")
box(\"beam\", (3000, 100, 200), at=(0, 0, 1000), material=\"C24\", tags=[\"f\"])
box(\"deck\", (3000, 1000, 20), at=(0, -450, 1200), material=\"C24\", tags=[\"s\"])
area_load(\"snow\", kind=\"snow\", kn_m2=2.0, on=[\"s\"], source=\"test\")
";
    let edited = source.replace("kn_m2=2.0", "kn_m2=None");
    let mut wire = Wire::new();
    for (source, new) in [(source, true), (&edited, false)] {
        let applied = wire
            .call_within(apply(source, new), Duration::from_secs(60))
            .result
            .unwrap();
        if !applied["exact_collisions"].is_null() {
            settled(&mut wire, applied.clone());
        }
    }
    let paged = wire
        .answer_within(
            page(wire.app.live_bridge_stamp(), 0),
            Duration::from_secs(60),
        )
        .result
        .unwrap();
    let carries: Vec<&Value> = (paged["rows"].as_array().unwrap().iter())
        .filter(|row| row["about"] == "carries")
        .collect();
    assert_eq!(carries.len(), 2, "{paged:#}");
    for row in carries {
        assert_eq!(row["change"], "not_comparable", "{row:#}");
        assert_eq!(row["before"]["loads_n"]["snow"], 3000.0, "{row:#}");
        assert_eq!(row["after"]["status"], "not_verified", "{row:#}");
        assert_eq!(
            row["after"]["missing"],
            json!(["snow (snow) has no value"]),
            "{row:#}"
        );
    }
}

/// Review run 1767: a beam the edit only left out of `load_path()` read as one
/// whose posts were taken away.
#[test]
fn a_member_an_edit_left_out_of_the_load_path_keeps_its_supports() {
    let source = "self_weight([\"f\"])
box(\"a\", (100, 100, 1000), grounded=True, material=\"C24\")
box(\"b\", (100, 100, 1000), at=(2900, 0, 0), grounded=True, material=\"C24\")
box(\"beam\", (3000, 100, 200), at=(0, 0, 1000), material=\"C24\", tags=[\"f\"])
load_path(only=[\"f\"])
";
    let ignored = source.replace("only=[\"f\"]", "only=[\"f\"], ignore=[\"beam\"]");
    let unloaded = source.replace("self_weight([\"f\"])\n", "");
    let mut wire = Wire::new();
    let mut new = true;
    // There and back: each side of a row is once the one that does not look.
    for (source, side) in [
        (source, None),
        (&*ignored, Some(("after", "beam is no load_path() member"))),
        (source, Some(("before", "beam is no load_path() member"))),
        (
            &*unloaded,
            Some(("after", "no loads are calculated: no load")),
        ),
        (source, Some(("before", "no loads are calculated: no load"))),
    ] {
        let applied = wire
            .call_within(apply(source, new), Duration::from_secs(60))
            .result
            .unwrap();
        new = false;
        if !applied["exact_collisions"].is_null() {
            settled(&mut wire, applied.clone());
        }
        let Some((side, reason)) = side else { continue };
        let paged = wire
            .answer_within(
                page(wire.app.live_bridge_stamp(), 0),
                Duration::from_secs(60),
            )
            .result
            .unwrap();
        let rows = paged["rows"].as_array().unwrap();
        assert!(!rows.iter().any(|row| row["about"] == "relation"));
        let carries: Vec<&Value> = (rows.iter())
            .filter(|row| row["about"] == "carries")
            .collect();
        assert_eq!(carries.len(), 2, "{paged:#}");
        for row in carries {
            assert_eq!(row["change"], "not_comparable", "{row:#}");
            assert_eq!(row[side]["status"], "not_verified", "{row:#}");
            let why = row[side]["missing"][0].as_str().unwrap();
            assert!(why.starts_with(reason), "{row:#}");
        }
    }
}

/// Review run 1768: a load on a deck that is no carrier any more vanished from
/// the beam below, or went to its other end, as if that were known.
#[test]
fn a_load_on_a_deck_that_carries_no_more_is_not_told_as_known() {
    let source = "load_path(only=[\"f\"], carriers=[\"c\", \"c2\"])
self_weight([\"f\", \"c\", \"c2\", \"g\"])
timber_design({\"C24\": \"C24\"})
box(\"a\", (100, 100, 1000), grounded=True, material=\"C24\")
box(\"b\", (100, 100, 1000), at=(2900, 0, 0), grounded=True, material=\"C24\")
box(\"beam\", (3000, 100, 200), at=(0, 0, 1000), material=\"C24\", tags=[\"f\"])
box(\"deck\", (1500, 1000, 40), at=(0, -450, 1200), material=\"C24\", tags=[\"c\"])
box(\"deck2\", (1500, 1000, 40), at=(1500, -450, 1200), material=\"C24\", tags=[\"c2\"])
box(\"crate\", (1000, 100, 200), at=(1000, 0, 1240), material=\"C24\", tags=[\"g\"])
";
    let half = source.replace("[\"c\", \"c2\"]", "[\"c2\"]");
    let none = source.replace(", carriers=[\"c\", \"c2\"]", "");
    let mut wire = Wire::new();
    let mut new = true;
    for (source, side) in [
        (source, None),
        (&*half, Some("after")),
        (source, Some("before")),
        (&*none, Some("after")),
        (source, Some("before")),
    ] {
        let applied = wire
            .call_within(apply(source, new), Duration::from_secs(60))
            .result
            .unwrap();
        new = false;
        if !applied["exact_collisions"].is_null() {
            settled(&mut wire, applied.clone());
        }
        let Some(side) = side else { continue };
        let paged = wire
            .answer_within(
                page(wire.app.live_bridge_stamp(), 0),
                Duration::from_secs(60),
            )
            .result
            .unwrap();
        let rows = paged["rows"].as_array().unwrap();
        assert!(!rows.iter().any(|row| row["about"] == "relation"));
        for on in ["a", "b"] {
            let row = (rows.iter())
                .find(|row| row["about"] == "carries" && row["parts"] == json!(["beam", on]))
                .unwrap_or_else(|| panic!("{paged:#}"));
            assert_eq!(row["change"], "not_comparable", "{row:#}");
            assert_eq!(row[side]["status"], "not_verified", "{row:#}");
            assert_ne!(row["before"]["loads_n"], row["after"]["loads_n"], "{row:#}");
            let why = row[side]["missing"].to_string();
            assert!(
                why.contains("deck is neither a load_path() member"),
                "{row:#}"
            );
        }
        let check = (rows.iter())
            .find(|row| row["about"] == "member" && row["parts"] == json!(["beam"]))
            .unwrap_or_else(|| panic!("{paged:#}"));
        assert!(
            check["change"] == "not_comparable" || check[side]["status"] == "not_verified",
            "{check:#}"
        );
    }
}

/// Review run 1769: a crate of no known weight on a deck that is no carrier any
/// more left the beam below it with a pass.
#[test]
fn an_unknown_load_on_a_deck_that_carries_no_more_is_no_pass() {
    let source = "load_path(only=[\"f\"], carriers=[\"c\"])
self_weight([\"f\", \"c\", \"g\"])
timber_design({\"C24\": \"C24\"})
box(\"a\", (100, 100, 1000), grounded=True, material=\"C24\")
box(\"b\", (100, 100, 1000), at=(2900, 0, 0), grounded=True, material=\"C24\")
box(\"beam\", (3000, 100, 200), at=(0, 0, 1000), material=\"C24\", tags=[\"f\"])
box(\"deck\", (3000, 1000, 40), at=(0, -450, 1200), material=\"C24\", tags=[\"c\"])
box(\"crate\", (1000, 100, 200), at=(1000, 0, 1240), material=\"mystery\", tags=[\"g\"])
";
    let edited = source.replace(", carriers=[\"c\"]", "");
    let mut wire = Wire::new();
    for (source, new) in [(source, true), (&edited, false)] {
        let applied = wire
            .call_within(apply(source, new), Duration::from_secs(60))
            .result
            .unwrap();
        let checked = &applied["validation"]["load_capacity"];
        assert_eq!(checked["not_verified"], 1, "{checked:#}");
        assert_eq!(checked["state"], "incomplete", "{checked:#}");
        assert_eq!(checked["unassigned_loads"], u8::from(!new), "{checked:#}");
        if !applied["exact_collisions"].is_null() {
            settled(&mut wire, applied.clone());
        }
    }
    let paged = wire
        .answer_within(
            page(wire.app.live_bridge_stamp(), 0),
            Duration::from_secs(60),
        )
        .result
        .unwrap();
    let rows = paged["rows"].as_array().unwrap();
    assert!(
        (rows.iter()).any(|row| row["about"] == "load_unassigned"),
        "{paged:#}"
    );
    assert!(
        !(rows.iter()).any(|row| row["about"] == "member"),
        "{paged:#}"
    );
}

/// Review run 1770: a crate on the decks of two beams, of which one carries
/// nothing: the beam below that one passed, with nothing to compare it with.
#[test]
fn a_load_shared_with_a_deck_that_carries_nothing_is_no_pass() {
    let source = "load_path(only=[\"f\"], carriers=[\"c\"])
self_weight([\"f\", \"g\"])
weight_left_out([\"c\"], reason=\"light\")
weight_left_out([\"c2\"], reason=\"light\")
timber_design({\"C24\": \"C24\"})
box(\"a\", (100, 100, 1000), grounded=True, material=\"C24\")
box(\"b\", (100, 100, 1000), at=(2900, 0, 0), grounded=True, material=\"C24\")
box(\"beam\", (3000, 100, 200), at=(0, 0, 1000), material=\"C24\", tags=[\"f\"])
box(\"a2\", (100, 100, 1000), at=(0, 1000, 0), grounded=True, material=\"C24\")
box(\"b2\", (100, 100, 1000), at=(2900, 1000, 0), grounded=True, material=\"C24\")
box(\"beam2\", (3000, 100, 200), at=(0, 1000, 1000), material=\"C24\", tags=[\"f\"])
box(\"deck\", (3000, 600, 40), at=(0, -50, 1200), material=\"C24\", tags=[\"c\"])
box(\"deck2\", (3000, 550, 40), at=(0, 550, 1200), material=\"C24\", tags=[\"c2\"])
box(\"crate\", (1000, 1000, 200), at=(1000, 50, 1240), material=\"C24\", tags=[\"g\"])
";
    let both = source.replace("[\"c\"])", "[\"c\", \"c2\"])");
    let mut wire = Wire::new();
    for (source, new) in [(source, true), (&both, false)] {
        let applied = wire
            .call_within(apply(source, new), Duration::from_secs(60))
            .result
            .unwrap();
        let checked = &applied["validation"]["load_capacity"];
        let open = checked["not_verified"].as_u64().unwrap_or(0);
        assert_eq!(open, u64::from(new), "{checked:#}");
        assert_eq!(checked["state"] == "incomplete", new, "{checked:#}");
        if !applied["exact_collisions"].is_null() {
            settled(&mut wire, applied.clone());
        }
    }
}

/// Review run 1766: how two posts side by side share the end of a beam is an
/// estimate, told as such with the load of each.
#[test]
fn a_load_two_posts_share_by_an_estimate_is_told_as_one() {
    let source = "load_path(only=[\"f\"])
self_weight([\"f\"])
box(\"a\", (100, 100, 1000), grounded=True, material=\"C24\")
box(\"b\", (100, 100, 1000), at=(2900, 0, 0), grounded=True, material=\"C24\")
box(\"beam\", (3000, 100, 200), at=(0, 0, 1000), material=\"C24\", tags=[\"f\"])
";
    let edited = source
        .replace("box(\"a\", (100, 100, 1000)", "box(\"a\", (100, 80, 1000)")
        .replace("(3000, 100, 200)", "(3000, 100, 400)")
        + "box(\"a2\", (100, 20, 1000), at=(0, 80, 0), grounded=True, material=\"C24\")\n";
    let mut wire = Wire::new();
    for (source, new) in [(source, true), (&edited, false)] {
        let applied = wire
            .call_within(apply(source, new), Duration::from_secs(60))
            .result
            .unwrap();
        if !applied["exact_collisions"].is_null() {
            settled(&mut wire, applied.clone());
        }
    }
    let paged = wire
        .answer_within(
            page(wire.app.live_bridge_stamp(), 0),
            Duration::from_secs(60),
        )
        .result
        .unwrap();
    for (on, change, estimated) in [
        ("a", "changed", true),
        ("a2", "added", true),
        ("b", "changed", false),
    ] {
        let row = (paged["rows"].as_array().unwrap().iter())
            .find(|row| row["about"] == "carries" && row["parts"] == json!(["beam", on]))
            .unwrap_or_else(|| panic!("no row of {on}: {paged:#}"));
        assert_eq!(row["change"], change, "{row:#}");
        assert!(row["after"]["loads_n"]["permanent"].is_number(), "{row:#}");
        let why = row["after"]["estimated"][0].as_str();
        assert_eq!(
            why.is_some_and(|why| why.starts_with("overlapping projections")),
            estimated,
            "{row:#}"
        );
    }
}

/// Review run 1783: a state just undone is reported without the exact solids, so
/// what they had found in it read as the doing of an edit elsewhere.
#[test]
fn what_only_the_solids_tell_is_not_blamed_on_an_edit_elsewhere() {
    const DOOR: &str = "a=box('side',(18,500,700),grounded=True)
d=box('door',(600,18,700),at=(0,-20,0))
joint(a,d,kind='motion',name='swing',motion=rotate_motion((0,0,1),-110,0,pivot=(0,-20,0)))
expect_motion('swing',clearance=2)
extrude('t',profile=[(0,0),(100,0),(0,100)],distance=20,at=(3000,0,0),grounded=True)
box('c',(60,60,20),at=(3030,30,0),grounded=True)
";
    const POST: &str = "box('post',(50,50,700),at=(300,-420,0),grounded=True)\n";
    const FAR: &str = "box('far',(10,10,10),at=(5000,0,0),grounded=True)\n";
    fn edit(wire: &mut Wire, source: &str, new: bool) -> Vec<Value> {
        let applied = wire
            .call_within(apply(source, new), Duration::from_secs(60))
            .result
            .unwrap();
        settled(wire, applied.clone());
        let mut request = page(wire.app.live_bridge_stamp(), 0);
        if let Request::ProgramReport { limit, .. } = &mut request {
            *limit = 50;
        }
        let paged = wire
            .answer_within(request, Duration::from_secs(60))
            .result
            .unwrap();
        assert_eq!(paged["state"] == "compared", !new, "{paged:#}");
        paged["rows"].as_array().unwrap().clone()
    }
    let row = |rows: &[Value], about: &str| {
        (rows.iter())
            .find(|row| row["about"] == about)
            .cloned()
            .unwrap_or_else(|| panic!("no {about} in {rows:#?}"))
    };
    let blocked = format!("{DOOR}{POST}");
    let elsewhere = format!("{blocked}{FAR}");
    let mut wire = Wire::new();

    // Both states measured: an edit elsewhere changes nothing, and what one
    // clears or blocks is told as its doing.
    edit(&mut wire, &blocked, true);
    assert_eq!(edit(&mut wire, &elsewhere, false), [json!(null); 0]);
    let cleared = edit(&mut wire, &format!("{DOOR}{FAR}"), false);
    assert_eq!(row(&cleared, "motion_blocked")["change"], "removed");
    let back = edit(&mut wire, &elsewhere, false);
    assert_eq!(row(&back, "motion_blocked")["change"], "added");

    // Just undone, the state before is known by its boxes only.
    let source = elsewhere.replace("at=(5000,", "at=(5100,");
    assert!(wire.call(Request::Undo { expected: None }).ok);
    assert!(wire.call(Request::Undo { expected: None }).ok);
    let rows = edit(&mut wire, &source, false);
    for (about, before) in [
        ("motion_blocked", "is not verified"),
        ("collision", "needs the exact shapes"),
    ] {
        let row = row(&rows, about);
        assert_eq!(row["change"], "not_comparable", "{row:#}");
        assert!(row["before"].as_str().unwrap().contains(before), "{row:#}");
        assert!(row["after"].is_string(), "{row:#}");
    }
    for row in &rows {
        assert_eq!(row["change"], "not_comparable", "{row:#}");
    }

    // So it is where the edit did clear the way: that it was blocked is not known.
    assert!(wire.call(Request::Undo { expected: None }).ok);
    let rows = edit(&mut wire, &format!("{DOOR}{FAR}"), false);
    let open = row(&rows, "motion_unverified");
    assert_eq!(open["change"], "not_comparable", "{open:#}");
    assert_eq!(open["after"], json!(null), "{open:#}");

    // Taking away what looked at it clears nothing (review run 1928).
    edit(&mut wire, &blocked, false);
    let unstated = blocked.replace("expect_motion('swing',clearance=2)\n", "");
    let rows = edit(&mut wire, &unstated, false);
    let gone = row(&rows, "motion_blocked");
    assert_eq!(gone["change"], "not_comparable", "{gone:#}");
    let after = gone["after"].as_str().unwrap();
    assert!(after.contains("no expect_motion() covers"), "{gone:#}");
}
