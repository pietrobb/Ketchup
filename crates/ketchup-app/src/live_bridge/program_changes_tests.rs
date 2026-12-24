use super::program_edit::exact_assemblies::settled_exact_check;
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
    settled_exact_check(&mut wire, &first);
    let second = wire
        .call_within(apply(&source(60), false), Duration::from_secs(60))
        .result
        .unwrap();
    settled_exact_check(&mut wire, &second);
    let request = page(wire.app.live_bridge_stamp(), 0);
    let paged = wire
        .answer_within(request, Duration::from_secs(60))
        .result
        .unwrap();
    let row = (paged["rows"].as_array().unwrap().iter())
        .find(|row| row["about"] == "relation")
        .unwrap_or_else(|| panic!("{paged:#}"));
    assert_eq!(row["change"], "changed", "{paged:#}");
    assert_eq!(row["before"]["gap_mm"], 28.3, "{paged:#}");
    assert_eq!(row["after"]["gap_mm"], 14.1, "{paged:#}");
}
