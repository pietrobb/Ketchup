//! What an edit changed between two reports, with the numbers of both sides.
use ketchup_program::changes::{Change, ChangeKind, Counts, Renames, renamed_by};
use ketchup_program::{ExactPair, ExactShapes, Report, ReportChanges, refine, run};
use serde_json::json;
use std::collections::BTreeMap;

fn report(source: &str) -> Report {
    run("changes.star", source, &BTreeMap::new()).unwrap().1
}

fn between(before: &str, after: &str) -> ReportChanges {
    ReportChanges::between(&report(before), &Renames::new(), &report(after))
}

fn of<'a>(changes: &'a [Change], parts: &[&str]) -> &'a Change {
    changes
        .iter()
        .find(|change| change.parts == parts)
        .unwrap_or_else(|| panic!("no change of {parts:?} in {changes:#?}"))
}

const SHELF: &str = "left = box(\"left\", (18, 300, 700), grounded=True)
right = box(\"right\", (18, 300, 700), at=(618, 0, 0), grounded=True)
shelf = box(\"shelf\", (600, 300, 18), at=(18, 0, 300))
far = box(\"far\", (10, 10, 10), at=(2000, 0, 0), grounded=True)
near = box(\"near\", (10, 10, 10), at=(2015, 0, 0), grounded=True)
";

#[test]
fn moving_one_part_names_the_pairs_it_changed_with_both_numbers() {
    let changes = between(SHELF, &SHELF.replace("(18, 0, 300)", "(23, 0, 300)"));
    let left = of(&changes.relations, &["left", "shelf"]);
    assert_eq!(left.change, ChangeKind::Changed);
    assert_eq!(left.before.as_ref().unwrap()["kind"], "contact");
    assert_eq!(left.before.as_ref().unwrap()["area_mm2"], 5400.0);
    assert_eq!(left.after.as_ref().unwrap()["kind"], "gap");
    assert_eq!(left.after.as_ref().unwrap()["gap_mm"], 5.0);
    let right = of(&changes.relations, &["right", "shelf"]);
    assert_eq!(right.after.as_ref().unwrap()["status"], "collision");
    assert_eq!(right.after.as_ref().unwrap()["depth_mm"], 5.0);
    // The clash leads, and the pair the edit did not touch is not listed.
    assert_eq!(changes.relations[0].parts, ["right", "shelf"]);
    assert_eq!(changes.relations.len(), 2, "{:#?}", changes.relations);
    let collision = &changes.issues[0];
    assert_eq!(
        (collision.about.as_str(), collision.change),
        ("collision", ChangeKind::Added)
    );
    assert!(collision.before.is_none());

    // The way back says the opposite.
    let back = between(&SHELF.replace("(18, 0, 300)", "(23, 0, 300)"), SHELF);
    assert!(
        back.issues
            .iter()
            .any(|issue| issue.about == "collision" && issue.change == ChangeKind::Removed),
        "{:#?}",
        back.issues
    );
}

#[test]
fn a_mere_number_keeps_only_what_differs_and_a_gone_neighbour_has_no_after() {
    let narrower = between(SHELF, &SHELF.replace("(2015, 0, 0)", "(2012, 0, 0)"));
    let pair = of(&narrower.relations, &["far", "near"]);
    assert_eq!(pair.before, Some(json!({"kind": "gap", "gap_mm": 5.0})));
    assert_eq!(pair.after, Some(json!({"kind": "gap", "gap_mm": 2.0})));

    let apart = between(SHELF, &SHELF.replace("(2015, 0, 0)", "(2100, 0, 0)"));
    let pair = of(&apart.relations, &["far", "near"]);
    assert_eq!((pair.change, &pair.after), (ChangeKind::Removed, &None));
    assert_eq!(
        Counts::of(&apart.relations),
        Counts {
            removed: 1,
            ..Counts::default()
        }
    );
}

#[test]
fn the_same_model_written_in_another_order_has_no_changes() {
    let mut lines: Vec<&str> = SHELF.lines().collect();
    lines.reverse();
    assert_eq!(between(SHELF, &lines.join("\n")), ReportChanges::default());
}

#[test]
fn a_renamed_part_keeps_its_relations() {
    let renamed = SHELF.replace(
        "shelf = box(\"shelf\", (600, 300, 18), at=(18, 0, 300))",
        "shelf = continue_part(box(\"board\", (600, 300, 18), at=(18, 0, 300)), was=\"shelf\")",
    );
    let (evaluated, after) = run("changes.star", &renamed, &BTreeMap::new()).unwrap();
    let renames = renamed_by(Renames::new(), &evaluated.model);
    assert_eq!(
        renames,
        Renames::from([("shelf".to_owned(), "board".to_owned())])
    );
    let changes = ReportChanges::between(&report(SHELF), &renames, &after);
    assert_eq!(changes.relations, []);
}

/// A pair read off the boxes and then measured on the solids differs without
/// any edit: it is told apart from what the edit did.
#[test]
fn a_pair_measured_only_once_on_the_solids_is_not_a_change_of_the_edit() {
    let source =
        "t = extrude(\"t\", profile=[(0, 0), (100, 0), (0, 100)], distance=20, grounded=True)
c = box(\"c\", (20, 20, 20), at=(70, 70, 0), grounded=True)
";
    let (evaluated, boxes) = run("changes.star", source, &BTreeMap::new()).unwrap();
    let mut exact = ExactShapes::default();
    exact.insert(
        "t",
        "c",
        ExactPair {
            distance_mm: Some(28.3),
            ..ExactPair::default()
        },
    );
    let mut measured = boxes.clone();
    measured.apply_refined(refine(&evaluated.model, &exact));
    let changes = ReportChanges::between(&boxes, &Renames::new(), &measured);
    assert_eq!(
        Counts::of(&changes.relations),
        Counts {
            not_comparable: 1,
            ..Counts::default()
        },
        "{:#?}",
        changes.relations
    );
}

/// Review run 1759: relations read off the boxes in both reports hid what an
/// edit did to the solids, or gave the gap of the boxes as theirs.
#[test]
fn a_pair_neither_report_measured_is_told_with_the_least_gap_of_its_boxes() {
    let source = |top: u32, z: u32| {
        format!(
            "post = box(\"post\", (60, 60, 800), grounded=True)
trim(post, (0, 0, {top}), (0, 0, 1))
beam = box(\"beam\", (60, 60, 60), at=(0, 0, {z}), grounded=True)
other = box(\"other\", (60, 60, 60), at=(500, 0, 0), grounded=True)
"
        )
    };
    let base = source(700, 805);
    let least = |mm: f64| json!({"kind": "gap", "gap_mm": mm, "approx": true});

    let moved = between(&base, &source(700, 810));
    let pair = of(&moved.relations, &["beam", "post"]);
    assert_eq!(pair.change, ChangeKind::Changed);
    assert_eq!(pair.before, Some(least(5.0)));
    assert_eq!(pair.after, Some(least(10.0)));

    let trimmed = between(&base, &source(600, 805));
    let pair = of(&trimmed.relations, &["beam", "post"]);
    assert_eq!(pair.change, ChangeKind::NotComparable);
    for side in [&pair.before, &pair.after] {
        let side = side.as_ref().unwrap();
        assert_eq!(
            (&side["gap_mm"], &side["approx"]),
            (&json!(5.0), &json!(true))
        );
    }

    // An edit elsewhere leaves the pair alone, and so does a new name.
    let elsewhere = between(&base, &base.replace("(500, 0, 0)", "(600, 0, 0)"));
    assert_eq!(elsewhere.relations, [], "{:#?}", elsewhere.relations);
    let renamed = base.replace("\"post\"", "\"leg\"");
    let renames = Renames::from([("post".to_owned(), "leg".to_owned())]);
    let changes = ReportChanges::between(&report(&base), &renames, &report(&renamed));
    assert_eq!(changes.relations, [], "{:#?}", changes.relations);
}

const BEAM: &str = "load_path(only=[\"f\"])
self_weight([\"f\"])
timber_design({\"C24\": \"C24\"})
box(\"a\", (100, 100, 1000), grounded=True, material=\"C24\")
box(\"b\", (100, 100, 1000), at=(2900, 0, 0), grounded=True, material=\"C24\")
box(\"beam\", (3000, 100, 200), at=(0, 0, 1000), material=\"C24\", tags=[\"f\"])
";

#[test]
fn a_heavier_beam_shows_what_its_supports_carry_before_and_after() {
    let changes = between(BEAM, &BEAM.replace("(3000, 100, 200)", "(3000, 100, 400)"));
    let borne = of(&changes.statics, &["beam", "a"]);
    assert_eq!(borne.about, "carries");
    let load = |side: &Option<serde_json::Value>| {
        side.as_ref().unwrap()["loads_n"]["permanent"]
            .as_f64()
            .unwrap()
    };
    let ratio = load(&borne.after) / load(&borne.before);
    assert!((ratio - 2.0).abs() < 0.01, "{borne:#?}");
    let check = of(&changes.statics, &["beam"]);
    assert_eq!(check.about, "member");
    assert!(check.after.as_ref().unwrap()["utilization"].is_number());
}

#[test]
fn a_report_that_left_something_out_does_not_list_everything() {
    let whole = report(SHELF);
    assert!(whole.lists_everything());
    assert!(!whole.first(0, 1).lists_everything());
}

/// 103 boxes in a row, each `step` mm after the one before, and two more
/// declared last, 5 mm apart. `first` is where the row starts.
fn row(step: f64, first: f64, last: f64) -> String {
    format!(
        "for i in range(103):
    box(\"p%d\" % i, (20, 20, 20), at=({first} if i == 0 else i * {step}, 0, 0), grounded=True)
box(\"x\", (20, 20, 20), at=(0, 500, 0), grounded=True)
box(\"y\", (20, 20, 20), at=({last}, 500, 0), grounded=True)
"
    )
}

/// Past its limit a check lists only the first pairs: which those are moves
/// with an edit elsewhere, so a pair new in the list is not one the edit made.
#[test]
fn a_pair_that_only_moved_into_a_cut_list_is_not_blamed_on_the_edit() {
    let base = row(20.5, 0.0, 25.0);
    let closed = between(&base, &row(20.5, 0.5, 25.0));
    assert_eq!(closed.issues, [], "{:#?}", closed.issues);
    assert_eq!(closed.incomplete, ["near_gap", "near_gap_unverified"]);
    // The pair the edit closed is told by its relation.
    let pair = of(&closed.relations, &["p0", "p1"]);
    assert_eq!(pair.after.as_ref().unwrap()["kind"], "contact");
    assert_eq!(closed.relations.len(), 1, "{:#?}", closed.relations);

    // A new gap past the limit is in no list: the answer says so.
    let opened = between(&base, &row(20.5, 0.0, 20.5));
    assert_eq!(opened.issues, [], "{:#?}", opened.issues);
    assert_eq!(opened.incomplete, ["near_gap", "near_gap_unverified"]);
    let pair = of(&opened.relations, &["x", "y"]);
    assert_eq!(pair.after.as_ref().unwrap()["gap_mm"], 0.5);
}

/// A list only one report cut still tells what the whole one proves.
#[test]
fn a_whole_list_after_a_cut_one_tells_what_was_put_right() {
    let (cut, whole) = (row(20.5, 0.0, 25.0), row(30.0, 0.0, 20.5));
    let changes = between(&cut, &whole);
    assert_eq!(changes.incomplete, ["near_gap", "near_gap_unverified"]);
    let gone = of(&changes.issues, &["p0", "p1"]);
    assert_eq!(gone.change, ChangeKind::Removed);
    assert!(
        !changes
            .issues
            .iter()
            .any(|change| change.parts == ["x", "y"]),
        "the cut list may have left the pair out: {:#?}",
        changes.issues
    );

    let back = between(&whole, &cut);
    let new = of(&back.issues, &["p0", "p1"]);
    assert_eq!(new.change, ChangeKind::Added);
    assert!(!back.issues.iter().any(|change| change.parts == ["x", "y"]));
}

#[test]
fn a_cut_list_of_collisions_is_told_and_other_kinds_are_still_compared() {
    let base = row(15.0, 0.0, 25.0);
    let changes = between(&base, &row(15.0, -5.0, 20.5));
    assert!(
        !changes
            .issues
            .iter()
            .any(|change| change.about == "collision"),
        "{:#?}",
        changes.issues
    );
    assert_eq!(
        changes.incomplete,
        [
            "collision",
            "collision_unverified",
            "purchased_assembly_contact"
        ]
    );
    let gap = of(&changes.issues, &["x", "y"]);
    assert_eq!(
        (gap.about.as_str(), gap.change),
        ("near_gap", ChangeKind::Added)
    );
}
