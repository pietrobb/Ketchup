//! What an edit changed between two reports, with the numbers of both sides.
use super::hand_calculation::run;
use ketchup_program::changes::{Change, ChangeKind, Counts, Renames, renamed_by};
use ketchup_program::{ExactPair, ExactShapes, Report, ReportChanges, refine};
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

/// Review run 1924: a relation held only the name of the first joint of its pair,
/// so an edit of what a joint is, or of a second one, changed nothing.
#[test]
fn an_edit_of_a_joint_alone_is_told_with_what_it_was() {
    let joint = |rest: &str| format!("joint(shelf, left, {rest})\n");
    let front = joint("kind=\"screw\", name=\"front\"");
    let back = joint("kind=\"screw\", name=\"back\"");
    let screw = |name: &str| json!({"name": name, "kind": "screw"});
    let one = json!([screw("front")]);
    let both = json!([screw("back"), screw("front")]);
    let none = serde_json::Value::Null;
    for (what, before, after, was, is) in [
        (
            "the only joint gone",
            front.clone(),
            String::new(),
            one.clone(),
            none,
        ),
        (
            "fastens nothing now",
            front.clone(),
            joint("kind=\"none\", name=\"front\""),
            one.clone(),
            json!([{"name": "front", "kind": "none"}]),
        ),
        (
            "the second joint gone",
            format!("{front}{back}"),
            front.clone(),
            both.clone(),
            one.clone(),
        ),
        (
            "a second joint",
            front.clone(),
            format!("{front}{back}"),
            one.clone(),
            both,
        ),
        (
            "a wider gap",
            front.clone(),
            joint("kind=\"screw\", name=\"front\", max_gap=2"),
            one,
            json!([{"name": "front", "kind": "screw", "max_gap_mm": 2.0}]),
        ),
    ] {
        let changes = between(&format!("{SHELF}{before}"), &format!("{SHELF}{after}"));
        let pair = of(&changes.relations, &["left", "shelf"]);
        assert_eq!(pair.change, ChangeKind::Changed, "{what}");
        assert_eq!(changes.relations.len(), 1, "{what}");
        let told = |side: &Option<serde_json::Value>| side.as_ref().unwrap()["joints"].clone();
        assert_eq!((told(&pair.before), told(&pair.after)), (was, is), "{what}");
    }

    // The order two joints are declared in is no edit of them.
    assert_eq!(
        between(
            &format!("{SHELF}{front}{back}"),
            &format!("{SHELF}{back}{front}")
        ),
        ReportChanges::default()
    );
}

/// The joint of a part in a pocket and the pocket itself edited at once: the row
/// tells the joint and how much looser the part sits.
#[test]
fn an_edited_joint_does_not_hide_that_the_play_changed() {
    let source = |rect: &str, kind: &str| {
        format!(
            "p = box(\"plate\", (200, 100, 18), grounded=True)
pocket(p, \"z+\", rect=({rect}), depth=10, id=\"seat\")
b = box(\"block\", (36, 36, 30), at=(32, 32, 8))
joint(b, p, kind=\"{kind}\", name=\"hold\")
"
        )
    };
    let was = source("30, 30, 70, 70", "screw");
    let changes = between(&was, &source("20, 20, 80, 80", "none"));
    let pair = of(&changes.relations, &["block", "plate"]);
    assert_eq!(pair.change, ChangeKind::Changed, "{pair:#?}");
    let [before, after] = [&pair.before, &pair.after].map(|side| side.as_ref().unwrap());
    let sides = |state: &serde_json::Value| state["play"][0]["sides_mm"].clone();
    assert_eq!(
        (sides(before), sides(after)),
        (json!([2.0, 2.0]), json!([12.0, 12.0]))
    );
    assert_eq!(
        (&before["joints"][0]["kind"], &after["joints"][0]["kind"]),
        (&json!("screw"), &json!("none"))
    );
    // The joint alone leaves the play as it was.
    let joint = between(&was, &source("30, 30, 70, 70", "none"));
    assert_eq!(joint.relations[0].change, ChangeKind::Changed);
    assert!(joint.relations[0].after.as_ref().unwrap()["play"].is_null());
}

/// A pocket made wider beyond what is looked for reads the same before and after:
/// the row says that the play was not all measured. One edited elsewhere than in
/// its measured pocket did not change the fit.
#[test]
fn only_a_play_not_all_measured_leaves_a_fit_open() {
    let source = |right: u32, more: &str| {
        format!(
            "p = box('plate', (300, 100, 18), grounded=True)
pocket(p, 'z+', rect=(30, 30, {right}, 70), depth=10, id='seat')
box('block', (36, 36, 30), at=(32, 32, 8))\n{more}"
        )
    };
    let changes = between(&source(100, ""), &source(120, ""));
    let pair = of(&changes.relations, &["block", "plate"]);
    assert_eq!(pair.change, ChangeKind::NotComparable, "{pair:#?}");
    assert_eq!(pair.after.as_ref().unwrap()["play_unmeasured"], true);
    let hole = "hole(p, 'z+', at=(250, 50), diameter=8, depth=10)\n";
    assert_eq!(between(&source(70, ""), &source(70, hole)).relations, []);
}

/// A pair that lost a joint, or whose joint fastens nothing now, comes before
/// those that only moved, so that a short answer does not leave it out.
#[test]
fn a_lost_joint_leads_the_pairs_that_only_moved() {
    let two = "joint(shelf, right, kind=\"screw\", name=\"a\")
joint(shelf, right, kind=\"screw\", name=\"b\")
";
    let moved = SHELF.replace("(2015, 0, 0)", "(2012, 0, 0)");
    for after in [
        two.replace("kind=\"screw\", name=\"b\"", "kind=\"none\", name=\"b\""),
        two.lines().next().unwrap().to_owned(),
    ] {
        let changes = between(&format!("{SHELF}{two}"), &format!("{moved}{after}"));
        let pairs: Vec<_> = changes.relations.iter().map(|row| &row.parts).collect();
        assert_eq!(pairs, [&["right", "shelf"], &["far", "near"]], "{after}");
    }
}

/// Review run 1826: numbers rounded to 0.1 mm hid that an edit changed a fit.
#[test]
fn a_change_of_hundredths_is_told() {
    let at = |x: &str| SHELF.replace("(2015, 0, 0)", &format!("({x}, 0, 0)"));
    let numbers = |before: &str, after: &str| {
        let changes = between(&at(before), &at(after));
        let pair = of(&changes.relations, &["far", "near"]);
        assert_eq!(pair.change, ChangeKind::Changed);
        (pair.before.clone().unwrap(), pair.after.clone().unwrap())
    };
    let gap = |mm: f64| json!({"kind": "gap", "gap_mm": mm});
    assert_eq!(numbers("2012", "2012.04"), (gap(2.0), gap(2.04)));
    assert_eq!(numbers("2010.2", "2010.16"), (gap(0.2), gap(0.16)));
    assert_eq!(numbers("2010.04", "2010.02"), (gap(0.04), gap(0.02)));
    let (before, after) = numbers("2009.96", "2009.94");
    assert_eq!(
        (&before["depth_mm"], &after["depth_mm"]),
        (&json!(0.04), &json!(0.06))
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

/// Review run 1985: `continue_part()` names the shared member alone, and its
/// copies are called after it, so each read as a gap put right and a new one.
#[test]
fn a_renamed_member_keeps_what_its_copies_had() {
    let source = |shelf: &str| {
        format!(
            "a = box('side', (18, 300, 700), grounded=True)
b = {shelf}
c = component('cab', [a, b])
i = instance('copy', c, at=(2000, 0, 0))
o = component('row', [c, i])
instance('far', o, at=(0, 3000, 0))
"
        )
    };
    let was = report(&source("box('shelf', (600, 300, 18), at=(18.5, 0, 300))"));
    let after = |name: &str, x: &str| {
        let board = format!("box('{name}', (600, 300, 18), at=({x}, 0, 300))");
        let source = source(&format!("continue_part({board}, was='shelf')"));
        let (evaluated, after) = run("changes.star", &source, &BTreeMap::new()).unwrap();
        let renames = renamed_by(Renames::new(), &evaluated.model);
        (
            renames.clone(),
            ReportChanges::between(&was, &renames, &after),
        )
    };
    let copies = ["", "copy/", "far/", "far/copy/"];
    assert!(
        copies.iter().all(|copy| was.issues.iter().any(|issue| {
            issue.kind == "near_gap" && issue.parts.contains(&format!("{copy}shelf"))
        })),
        "{:#?}",
        was.issues
    );

    // Also under a name that comes after that of the side in every list.
    let (_, last) = after("top", "18.5");
    assert_eq!(last, ReportChanges::default());
    let (renames, renamed) = after("board", "18.5");
    // A later edit renames it once more: the first report still knows each copy.
    let again = source("continue_part(box('plank', (600, 300, 18)), was='board')");
    let (again, _) = run("changes.star", &again, &BTreeMap::new()).unwrap();
    let renames = renamed_by(renames, &again.model);
    for copy in copies {
        assert_eq!(renames[&format!("{copy}shelf")], format!("{copy}plank"));
    }
    assert_eq!(renamed, ReportChanges::default());

    // Renamed and moved, every copy tells its own gap once, with both numbers.
    let (_, moved) = after("board", "18.3");
    assert_eq!(
        moved.relations.len(),
        copies.len(),
        "{:#?}",
        moved.relations
    );
    for copy in copies {
        let pair = [format!("{copy}board"), format!("{copy}side")];
        let row = of(&moved.relations, &[&pair[0], &pair[1]]);
        assert_eq!(row.change, ChangeKind::Changed);
        let gap = |side: &Option<serde_json::Value>| side.as_ref().unwrap()["gap_mm"].clone();
        assert_eq!(
            (gap(&row.before), gap(&row.after)),
            (json!(0.5), json!(0.3))
        );
        let row = of(&moved.issues, &[&pair[0], &pair[1]]);
        let says = |side: &Option<serde_json::Value>, name: &str, mm: &str| {
            let text = side.as_ref().unwrap().as_str().unwrap();
            assert!(
                text.contains(name) && text.contains(&format!("{mm} mm apart")),
                "{text}"
            );
        };
        assert_eq!(
            (row.about.as_str(), row.change),
            ("near_gap", ChangeKind::Changed)
        );
        says(&row.before, &format!("{copy}shelf"), "0.5");
        says(&row.after, &format!("{copy}board"), "0.3");
    }
    assert_eq!(moved.issues.len(), copies.len(), "{:#?}", moved.issues);
}

/// Review run 1991: an issue that lists parts lists them by name, so a new name
/// moves the part in the list. Which parts are together is still told.
#[test]
fn a_renamed_part_in_a_list_of_an_issue_is_no_change() {
    let between = |before: &str, after: &str| {
        let (evaluated, is) = run("changes.star", after, &BTreeMap::new()).unwrap();
        let renames = renamed_by(Renames::new(), &evaluated.model);
        ReportChanges::between(&report(before), &renames, &is)
    };
    let beam = "load_path(only=['frame'])
box('b', (100, 100, 2000), at=(2900, 0, 0), tags=['frame'])
box('beam', (2800, 100, 200), at=(100, 0, 1800), tags=['frame'])
";
    let was = format!("{beam}box('a', (100, 100, 2000), tags=['frame'])\n");
    let post = "continue_part(box('side', (100, 100, 2000), tags=['frame']), was='a')\n";
    let told = (report(&was).issues.iter())
        .find(|issue| issue.kind == "member_not_carried")
        .unwrap()
        .message
        .clone();
    // The message has the new name in it as a word too.
    assert!(told.contains("only touches a, b from the side"), "{told}");
    assert_eq!(
        between(&was, &format!("{beam}{post}")),
        ReportChanges::default()
    );

    // A motion called after the part, whose name is that of its condition too.
    let door = |part: &str, name: &str, end: u32| {
        format!(
            "side = box('side', (10, 10, 10), grounded=True)
door = {part}
joint(door, side, kind='motion', name='swing {name}', motion=slide((1, 0, 0), 0, 100))
expect_motion('swing {name}', end={end})
"
        )
    };
    let was = door("box('door', (10, 10, 10), at=(50, 0, 0))", "door", 100);
    let leaf = "continue_part(box('leaf', (10, 10, 10), at=(50, 0, 0)), was='door')";
    assert!((report(&was).issues.iter()).any(|issue| issue.kind == "motion_unverified"));
    assert_eq!(
        between(&was, &door(leaf, "leaf", 100)),
        ReportChanges::default()
    );
    let shorter = between(&was, &door(leaf, "leaf", 90));
    let told: Vec<_> = (shorter.issues.iter())
        .map(|row| {
            (
                row.about.as_str(),
                row.before.is_some(),
                row.after.is_some(),
            )
        })
        .collect();
    assert_eq!(told, [("motion_unverified", true, true)], "{shorter:#?}");

    // Two pairs of blocks, one of which is called otherwise and changes sides.
    let blocks = |c: &str, [b, d]: [u32; 2]| {
        format!(
            "g = [box('a', (10, 10, 10)), box('b', (10, 10, 10), at=({b}, 0, 0)), {c},
    box('d', (10, 10, 10), at=({d}, 0, 0))]
group('set', g)
"
        )
    };
    let was = blocks("box('c', (10, 10, 10), at=(100, 0, 0))", [10, 110]);
    let named = "continue_part(box('z', (10, 10, 10), at=(100, 0, 0)), was='c')";
    assert_eq!(
        between(&was, &blocks(named, [10, 110])),
        ReportChanges::default()
    );
    let swapped = between(&was, &blocks(named, [110, 10]));
    let row = (swapped.issues.iter())
        .find(|issue| issue.about == "disconnected_group")
        .unwrap_or_else(|| panic!("{swapped:#?}"));
    let says = |side: &Option<serde_json::Value>, sets: &str| {
        let text = side.as_ref().unwrap().as_str().unwrap();
        assert!(text.ends_with(sets), "{text}");
    };
    says(&row.before, "[a, b]; [c, d]");
    says(&row.after, "[a, d]; [b, z]");
}

/// Review run 1995: the conditions on a part called otherwise were one row by
/// their order, so one put right and another that fails now read as one changed.
/// `continue_part()` stays in the program, so every later edit read so too.
#[test]
fn a_renamed_part_keeps_its_conditions_apart() {
    let source = |b: &str, x: u32, conditions: &str| {
        format!(
            "a = box('a', (100, 100, 100), grounded=True)
b = box('{b}', (100, 100, 100), at=({x}, 0, 0), grounded=True)
{conditions}"
        )
    };
    let between = |before: &str, after: &str| {
        let (evaluated, is) = run("changes.star", after, &BTreeMap::new()).unwrap();
        let renames = renamed_by(Renames::new(), &evaluated.model);
        ReportChanges::between(&report(before), &renames, &is)
    };
    let line = "continue_part(b, was='old')\n";
    let clearance = "expect_gap(a, b, 7, name='clearance')\n";
    let reach = "expect_gap(a, b, 5, name='reach')\n";
    let both = format!("{clearance}{reach}");
    for (x, conditions, cleared) in [
        (107, both.as_str(), ChangeKind::Removed),
        (106, reach, ChangeKind::NotComparable),
    ] {
        let plain = between(&source("b", 105, &both), &source("b", x, conditions));
        let told = |name: &str| {
            let row = (plain.issues.iter())
                .find(|row| {
                    let first = row.before.as_ref().or(row.after.as_ref()).unwrap();
                    first.as_str().unwrap().starts_with(name)
                })
                .unwrap_or_else(|| panic!("{name}: {plain:#?}"));
            (row.about.as_str(), row.change)
        };
        assert_eq!(told("clearance"), ("expectation_failed", cleared));
        assert_eq!(told("reach"), ("expectation_failed", ChangeKind::Added));
        assert_eq!(plain.issues.len(), 2, "{plain:#?}");

        let after = source("b", x, &format!("{conditions}{line}"));
        let kept = between(&source("b", 105, &format!("{both}{line}")), &after);
        assert_eq!(kept, plain, "the line of an earlier edit");
        let renamed = between(&source("old", 105, &both), &after);
        assert_eq!(renamed.issues, plain.issues, "renamed in this edit");
    }

    // Conditions called after the part are followed under its new name.
    let named = "expect_gap(b, a, 7)\nexpect_gap(b, a, 9)\n";
    let after = source("b", 107, &format!("{named}{line}"));
    let changes = between(&source("old", 105, named), &after);
    let rows: Vec<_> = (changes.issues.iter())
        .map(|row| {
            let text = |side: &Option<serde_json::Value>| {
                (side.as_ref()).map(|text| {
                    text.as_str()
                        .unwrap()
                        .split(", ")
                        .next()
                        .unwrap()
                        .to_owned()
                })
            };
            (row.change, text(&row.before), text(&row.after))
        })
        .collect();
    let said = |text: &str| Some(text.to_owned());
    assert_eq!(
        rows,
        [
            (
                ChangeKind::Changed,
                said("old is 9 mm from a: measured 5 mm"),
                said("b is 9 mm from a: measured 7 mm")
            ),
            (
                ChangeKind::Removed,
                said("old is 7 mm from a: measured 5 mm"),
                None
            ),
        ]
    );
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

/// The report of `source` once `pairs` were measured on the solids.
fn measured(source: &str, pairs: &[(&str, &str, ExactPair)]) -> Report {
    let (evaluated, mut report) = run("changes.star", source, &BTreeMap::new()).unwrap();
    let mut exact = ExactShapes::default();
    for (a, b, pair) in pairs {
        exact.insert(a, b, *pair);
    }
    report.apply_refined(refine(&evaluated.model, &exact));
    report
}

fn apart(mm: f64) -> ExactPair {
    ExactPair {
        distance_mm: Some(mm),
        ..ExactPair::default()
    }
}

/// A condition called after its part that failed on the solids, and whose check is
/// open once the part has another name, is one row: it is not put right.
#[test]
fn an_open_condition_of_a_renamed_part_is_the_one_that_failed() {
    let source = |c: &str| {
        format!(
            "t = extrude('t', profile=[(0, 0), (100, 0), (0, 100)], distance=20, grounded=True)
c = {c}
expect_gap(c, t, 5)
"
        )
    };
    let block = "(20, 20, 20), at=(70, 70, 0), grounded=True)";
    let before = measured(
        &source(&format!("box('old', {block}")),
        &[("t", "old", apart(28.3))],
    );
    let renamed = source(&format!("continue_part(box('c', {block}, was='old')"));
    let (evaluated, after) = run("changes.star", &renamed, &BTreeMap::new()).unwrap();
    let renames = renamed_by(Renames::new(), &evaluated.model);
    let changes = ReportChanges::between(&before, &renames, &after);
    let rows: Vec<_> = (changes.issues.iter())
        .filter(|row| row.about.starts_with("expectation"))
        .map(|row| {
            let sides = [&row.before, &row.after].map(|side| side.is_some());
            (row.about.as_str(), row.change, sides)
        })
        .collect();
    assert_eq!(
        rows,
        [(
            "expectation_failed",
            ChangeKind::NotComparable,
            [true, true]
        )],
        "{changes:#?}"
    );
}

/// Review run 1783: what only the measured solids tell was there before the edit
/// too, whether it is found or not.
#[test]
fn an_issue_only_one_report_could_settle_is_neither_brought_nor_cleared() {
    let overlap = ExactPair {
        common_volume_mm3: 500.0,
        common_thickness_mm: 5.0,
        distance_mm: Some(0.0),
        ..ExactPair::default()
    };
    let wedge =
        "t = extrude(\"t\", profile=[(0, 0), (100, 0), (0, 100)], distance=20, grounded=True)
c = box(\"c\", (20, 20, 20), at=(AT), grounded=True)
";
    let (corner, beside) = (
        wedge.replace("AT", "70, 70, 0"),
        wedge.replace("AT", "102, 0, 0"),
    );
    let gap = format!("{corner}expect_gap(t, c, 5)\n");
    let joint = format!("{corner}joint(t, c, kind=\"screw\")\n");
    let far = "box(\"far\", (10, 10, 10), at=(5000, 0, 0), grounded=True)\n";
    for (source, pair, about) in [
        (&corner, overlap, "collision"),
        (&corner, apart(0.5), "near_gap"),
        (&gap, apart(28.3), "expectation_failed"),
        (&joint, apart(28.3), "joint_without_contact"),
    ] {
        let edited = format!("{source}{far}");
        let pairs = [("t", "c", pair)];
        let row = |before: &Report, after: &Report| {
            let changes = ReportChanges::between(before, &Renames::new(), after);
            assert!(
                (changes.issues.iter()).all(|row| row.change == ChangeKind::NotComparable),
                "{about}: {:#?}",
                changes.issues
            );
            (changes.issues.iter())
                .find(|row| row.about == about)
                .unwrap_or_else(|| panic!("no {about} in {:#?}", changes.issues))
                .clone()
        };
        let there = row(&report(source), &measured(&edited, &pairs));
        let back = row(&measured(source, &pairs), &report(&edited));
        // Both sides say what is known there.
        assert!(
            there.before.is_some() && there.after.is_some(),
            "{there:#?}"
        );
        assert_eq!((there.before, there.after), (back.after, back.before));

        // Measured twice it is no change of an edit elsewhere, and one of the
        // edit where the pair was moved.
        let both = [measured(source, &pairs), measured(&edited, &pairs)];
        let changes = ReportChanges::between(&both[0], &Renames::new(), &both[1]);
        assert_eq!(changes.issues, [], "{about}");
        let moved = measured(&source.replace("70, 70, 0", "300, 0, 0"), &[]);
        if about != "expectation_failed" && about != "joint_without_contact" {
            let changes = ReportChanges::between(&both[0], &Renames::new(), &moved);
            assert_eq!(of(&changes.issues, &["c", "t"]).change, ChangeKind::Removed);
            let changes = ReportChanges::between(&moved, &Renames::new(), &both[0]);
            assert_eq!(of(&changes.issues, &["c", "t"]).change, ChangeKind::Added);
        }
    }

    // A pair the boxes settle is told as before, and an open one the edit
    // brought with its part came with it.
    let cleared = between(&corner, &beside);
    assert!(
        (cleared.issues.iter()).all(|row| row.about.ends_with("_unverified")),
        "{:#?}",
        cleared.issues
    );
    let (alone, _) = corner.split_once("c = ").unwrap();
    for (before, after, change) in [
        (alone, &*corner, ChangeKind::Added),
        (&*corner, alone, ChangeKind::Removed),
    ] {
        let changes = between(before, after);
        assert!(!changes.issues.is_empty());
        for row in &changes.issues {
            assert_eq!(row.change, change, "{row:#?}");
        }
    }
}

/// One condition left open says nothing of another on the same parts.
#[test]
fn an_open_condition_does_not_hide_what_the_edit_did_to_another() {
    let source = |z: u32| {
        format!(
            "t = extrude(\"t\", profile=[(0, 0), (100, 0), (0, 100)], distance=20, grounded=True)
c = box(\"c\", (20, 20, 20), at=(70, 70, {z}), grounded=True)
expect_gap(t, c, 28.3, name=\"gap\")
expect(\"level\", terms=[(1, (\"reach\", c, (0, 0, 1))), (-1, (\"reach\", t, (0, 0, 1)))])
"
        )
    };
    let before = report(&source(0));
    let after = measured(&source(5), &[("t", "c", apart(28.3))]);
    let changes = ReportChanges::between(&before, &Renames::new(), &after);
    let told: Vec<_> = (changes.issues.iter())
        .filter(|row| row.about.starts_with("expectation"))
        .map(|row| (row.about.as_str(), row.change))
        .collect();
    assert_eq!(
        told,
        [
            ("expectation_failed", ChangeKind::Added),
            ("expectation_unverified", ChangeKind::NotComparable)
        ],
        "{:#?}",
        changes.issues
    );
}

/// A round seat rests on a leg under its corner only by its box: once that is
/// measured it floats, with what stands on it.
#[test]
fn a_part_found_to_float_by_measuring_alone_is_not_blamed_on_the_edit() {
    let source = |x: u32| {
        format!(
            "seat = revolve(\"seat\", profile=[(0, 0), (150, 0), (150, 20), (0, 20)], axis=[(0, 0), (0, 1)], at=(0, 0, 400))
rotate(seat, axis=(1, 0, 0), angle=90)
box(\"leg\", (30, 30, 400), at=({x}, {x}, 0))
box(\"cup\", (20, 20, 20), at=(0, 0, 420))
"
        )
    };
    let touching = ExactPair {
        contact_area_mm2: 400.0,
        distance_mm: Some(0.0),
        ..ExactPair::default()
    };
    let solids = |x: u32, leg: ExactPair| {
        measured(
            &source(x),
            &[("seat", "leg", leg), ("seat", "cup", touching)],
        )
    };
    let (boxes, floating) = (report(&source(120)), solids(120, apart(19.7)));
    for (before, after) in [(&boxes, &floating), (&floating, &boxes)] {
        let changes = ReportChanges::between(before, &Renames::new(), after);
        for part in ["seat", "cup"] {
            let row = of(&changes.issues, &[part]);
            assert_eq!(row.about, "floating_part");
            assert_eq!(row.change, ChangeKind::NotComparable, "{row:#?}");
        }
    }
    // Measured before too, it is the edit that moved the leg away.
    let changes = ReportChanges::between(&solids(60, touching), &Renames::new(), &floating);
    for part in ["seat", "cup"] {
        assert_eq!(of(&changes.issues, &[part]).change, ChangeKind::Added);
    }
}

/// Boxes that overlap and solids that do are told apart in the relation too.
#[test]
fn an_overlap_only_one_report_measured_is_not_a_change_of_the_edit() {
    let source =
        "t = extrude(\"t\", profile=[(0, 0), (100, 0), (0, 100)], distance=20, grounded=True)
c = box(\"c\", (20, 20, 20), at=(70, 70, 0), grounded=True)
";
    let overlap = ExactPair {
        common_volume_mm3: 500.0,
        common_thickness_mm: 5.0,
        distance_mm: Some(0.0),
        ..ExactPair::default()
    };
    let solids = measured(source, &[("t", "c", overlap)]);
    let changes = ReportChanges::between(&report(source), &Renames::new(), &solids);
    let pair = of(&changes.relations, &["c", "t"]);
    assert_eq!(pair.change, ChangeKind::NotComparable, "{pair:#?}");
    assert_eq!(pair.after.as_ref().unwrap()["status"], "collision");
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

/// Review run 1763: a support whose shape is not followed was told as removed
/// by the edit, and the load it left to the other one as a plain change.
#[test]
fn a_support_that_is_only_not_verified_is_not_told_as_lost() {
    let hung = BEAM.replace(
        "(3000, 100, 200), at=(0, 0, 1000)",
        "(2800, 100, 200), at=(100, 0, 800)",
    ) + "joint(\"beam\", \"a\", kind=\"hanger\", bearing=True)\njoint(\"beam\", \"b\", kind=\"hanger\", bearing=True)\n";
    let taken = |z: u32, height: u32| {
        format!(
            "t = loft(\"t\", sections=[([(0, 0), (100, 0), (100, 100), (0, 100)], 0), ([(20, 20), (80, 20), (80, 80), (20, 80)], {height})], tool=True, at=(0, 0, {z}))\nsubtract(\"a\", t)\n"
        )
    };
    let bearing = |changes: &ReportChanges, on: &str| {
        (changes.statics.iter())
            .find(|change| change.about == "carries" && change.parts == ["beam", on])
            .cloned()
    };
    for (whole, tool, deeper, reason) in [
        (
            &*hung,
            taken(700, 400),
            taken(690, 410),
            "whether joint hanger:beam+a reaches",
        ),
        (
            BEAM,
            taken(900, 200),
            taken(890, 210),
            "whether beam rests on a",
        ),
    ] {
        let edited = format!("{whole}{tool}");
        let changes = between(whole, &edited);
        let on_a = bearing(&changes, "a").unwrap();
        assert_eq!(on_a.change, ChangeKind::NotComparable, "{on_a:#?}");
        let after = on_a.after.unwrap();
        assert_eq!(after["status"], "not_verified", "{after:#}");
        assert!(
            after["missing"][0].as_str().unwrap().starts_with(reason),
            "{after:#}"
        );
        assert!(after.get("loads_n").is_none(), "{after:#}");
        // What the other post takes is the load without the first one.
        let on_b = bearing(&changes, "b").unwrap();
        assert_eq!(on_b.change, ChangeKind::NotComparable, "{on_b:#?}");
        assert_eq!(on_b.after.unwrap()["status"], "not_verified");

        // Not verified before and after: told where the edit shaped the post,
        // not where it only calls it otherwise.
        let on_a = bearing(&between(&edited, &format!("{whole}{deeper}")), "a").unwrap();
        assert_eq!(on_a.change, ChangeKind::NotComparable, "{on_a:#?}");
        let renames = Renames::from([("a".to_owned(), "leg".to_owned())]);
        let renamed = report(&edited.replace("\"a\"", "\"leg\""));
        let changes = ReportChanges::between(&report(&edited), &renames, &renamed);
        assert_eq!(bearing(&changes, "leg"), None);

        // One that is known to be gone is, though it was not verified before.
        let gone = format!("{whole}trim(\"a\", (0, 0, 600), (0, 0, 1))\n");
        let lost = bearing(&between(whole, &gone), "a").unwrap();
        assert_eq!((lost.change, lost.after), (ChangeKind::Removed, None));
        let back = bearing(&between(&edited, whole), "a").unwrap();
        assert_eq!(back.change, ChangeKind::NotComparable, "{back:#?}");
    }
}

/// Review run 1987: a joint is called after its parts, so an edit that only
/// renamed one read as one that took a bearing joint away and made another.
#[test]
fn a_joint_called_after_a_renamed_part_is_still_that_joint() {
    let hung = |post: &str, names: [&str; 2]| {
        let [on_a, on_b] = names.map(|name| match name {
            "" => String::new(),
            name => format!(", name=\"{name}\""),
        });
        BEAM.replace(
            "(3000, 100, 200), at=(0, 0, 1000)",
            "(2800, 100, 200), at=(100, 0, 800)",
        )
        .replace(
            "box(\"a\", (100, 100, 1000), grounded=True, material=\"C24\")",
            post,
        ) + &format!(
            "joint(\"beam\", p, kind=\"hanger\", bearing=True{on_a})\njoint(\"beam\", \"b\", kind=\"hanger\", bearing=True{on_b})\n"
        )
    };
    let a = "p = box(\"a\", (100, 100, 1000), grounded=True, material=\"C24\")";
    let leg = "p = continue_part(box(\"leg\", (100, 100, 1000), grounded=True, material=\"C24\"), was=\"a\")";
    let renamed = |before: &str, after: &str| {
        let (evaluated, after) = run("changes.star", after, &BTreeMap::new()).unwrap();
        let renames = renamed_by(Renames::new(), &evaluated.model);
        let changes = ReportChanges::between(&report(before), &renames, &after);
        let joints: Vec<Change> = (changes.statics.into_iter())
            .filter(|change| change.about == "joint")
            .collect();
        (changes.relations, joints)
    };
    // Called by the program after its parts, by joint(), or by the program's author.
    for names in [["", ""], ["left", "right"], ["left", ""]] {
        let (relations, joints) = renamed(&hung(a, names), &hung(leg, names));
        assert_eq!((relations, joints), (vec![], vec![]), "{names:?}");
    }
    let (relations, joints) = renamed(
        &hung(a, ["shoe a (left)", ""]),
        &hung(leg, ["shoe leg (left)", ""]),
    );
    assert_eq!((relations, joints), (vec![], vec![]));

    // One the edit called otherwise by itself is told, under both names.
    let (relations, joints) = renamed(&hung(a, ["left", ""]), &hung(leg, ["west", ""]));
    let pair = of(&relations, &["beam", "leg"]);
    assert_eq!(pair.before.as_ref().unwrap()["joints"][0]["name"], "left");
    assert_eq!(pair.after.as_ref().unwrap()["joints"][0]["name"], "west");
    let told: Vec<_> = (joints.iter())
        .map(|change| (change.change, change.joint.as_deref()))
        .collect();
    assert_eq!(
        told,
        [
            (ChangeKind::Removed, Some("left")),
            (ChangeKind::Added, Some("west"))
        ]
    );

    // And so is one that is gone.
    let gone =
        hung(leg, ["", ""]).replace("joint(\"beam\", p, kind=\"hanger\", bearing=True)\n", "");
    let (relations, joints) = renamed(&hung(a, ["", ""]), &gone);
    let pair = of(&relations, &["beam", "leg"]);
    assert_eq!(
        pair.before.as_ref().unwrap()["joints"][0]["name"],
        "hanger:beam+a"
    );
    assert_eq!(pair.after.as_ref().unwrap().get("joints"), None);
    assert_eq!(joints.len(), 1, "{joints:#?}");
    assert_eq!(joints[0].change, ChangeKind::Removed);
    assert_eq!(joints[0].joint.as_deref(), Some("hanger:beam+a"));

    // Both parts renamed, whose names now come in the other order, in two joints and their copies.
    let boards = |first: &str, second: &str, kind: &str| {
        format!(
            "a = {first}\nb = {second}\njoint(a, b, kind='{kind}')\njoint(a, b, kind='glue', fastener='PVA')\nc = component('cab', [a, b])\ni = instance('copy', c, at=(2000, 0, 0))\no = component('row', [c, i])\ninstance('far', o, at=(0, 3000, 0))\n"
        )
    };
    let side = |name: &str| format!("box('{name}', (18, 300, 700), grounded=True)");
    let shelf = |name: &str| format!("box('{name}', (600, 300, 18), at=(18, 0, 300))");
    let before = boards(&side("side"), &shelf("shelf"), "screw");
    let moved = |name: String, was: &str| format!("continue_part({name}, was='{was}')");
    let after = |kind: &str| {
        boards(
            &moved(side("z side"), "side"),
            &moved(shelf("board"), "shelf"),
            kind,
        )
    };
    assert_eq!(renamed(&before, &after("screw")).0, []);
    let (relations, _) = renamed(&before, &after("dowel"));
    assert_eq!(relations.len(), 4, "{relations:#?}");

    // The hinges of a door are called after the door alone.
    let door = |name: &str, was: &str| {
        let door = format!("box('{name}', (400, 18, 700), at=(20, -20, 0), grounded=True)");
        let door = if was.is_empty() {
            door
        } else {
            moved(door, was)
        };
        format!(
            "side = box('side', (18, 300, 700), grounded=True)\ndoor = {door}\nhinge(door, side)\n"
        )
    };
    let before = door("door", "");
    assert_eq!(report(&before).relations[0].joints[0].name, "hinge:door");
    assert_eq!(renamed(&before, &door("front", "door")).0, []);
}

/// The post a beam may hang on takes a load that is not counted, so its own
/// check does not pass on what else it carries.
#[test]
fn a_member_that_may_carry_more_is_not_verified() {
    const FRAME: &str = "load_path(only=[\"f\"])
self_weight([\"f\"])
timber_design({\"C24\": \"C24\"})
box(\"foot\", (100, 100, 100), grounded=True, material=\"C24\")
box(\"a\", (100, 100, 900), at=(0, 0, 100), material=\"C24\", tags=[\"f\"])
box(\"b\", (100, 100, 1000), at=(2900, 0, 0), grounded=True, material=\"C24\")
box(\"beam\", (2800, 100, 200), at=(100, 0, 800), material=\"C24\", tags=[\"f\"])
joint(\"beam\", \"a\", kind=\"hanger\", bearing=True)
joint(\"beam\", \"b\", kind=\"hanger\", bearing=True)
";
    let post = |source: &str| {
        let members = report(source).design.members;
        let post = members
            .into_iter()
            .find(|member| member.part == "a")
            .unwrap();
        (post.status.to_string(), post.missing)
    };
    assert_eq!(post(FRAME), ("pass".to_owned(), Vec::new()));
    let (status, missing) = post(&format!(
        "{FRAME}t = loft(\"t\", sections=[([(0, 0), (100, 0), (100, 100), (0, 100)], 0), ([(20, 20), (80, 20), (80, 80), (20, 80)], 400)], tool=True, at=(50, 0, 800))\nsubtract(\"beam\", t)\n"
    ));
    assert_eq!(status, "not_verified");
    assert!(
        missing
            .iter()
            .any(|reason| reason.starts_with("whether joint hanger:beam+a reaches")),
        "{missing:?}"
    );
}

/// Two beams, each hung between two posts, and a board of `at` and `size`
/// screwed to both.
fn board_on_two_beams(size: &str, at: &str) -> String {
    let mut source = "load_path(only=[\"f\"])
self_weight([\"f\", \"c\"])
timber_design({\"C24\": \"C24\"})
"
    .to_owned();
    for (n, y) in [(1, 0), (2, 1000)] {
        source += &format!(
            "box(\"a{n}\", (100, 100, 1000), at=(0, {y}, 0), grounded=True, material=\"C24\")
box(\"b{n}\", (100, 100, 1000), at=(2900, {y}, 0), grounded=True, material=\"C24\")
box(\"beam{n}\", (2800, 100, 200), at=(100, {y}, 800), material=\"C24\", tags=[\"f\"])
joint(\"beam{n}\", \"a{n}\", kind=\"hanger\", bearing=True)
joint(\"beam{n}\", \"b{n}\", kind=\"hanger\", bearing=True)
"
        );
    }
    source
        + &format!(
            "box(\"board\", {size}, at={at}, material=\"C24\", tags=[\"c\"])
joint(\"board\", \"beam1\", kind=\"screw\")
joint(\"board\", \"beam2\", kind=\"screw\")
"
        )
}

/// Review run 1764: a board that may hang from a beam, or lean on its side,
/// left the beam without a word, and its load to the other beam as a plain
/// change.
#[test]
fn a_part_that_may_hang_from_or_lean_on_a_member_is_not_told_as_lost() {
    let loft = |at: &str| {
        format!(
            "t = loft(\"t\", sections=[([(0, 0), (100, 0), (100, 100), (0, 100)], 0), ([(20, 20), (80, 20), (80, 80), (20, 80)], 200)], tool=True, at={at})\nsubtract(\"beam1\", t)\n"
        )
    };
    for (whole, tool) in [
        // Under both beams.
        (
            board_on_two_beams("(2600, 1100, 100)", "(200, 0, 700)"),
            loft("(1400, 0, 700)"),
        ),
        // Between them, against their sides.
        (
            board_on_two_beams("(2600, 900, 100)", "(200, 100, 850)"),
            loft("(1400, 50, 850)"),
        ),
    ] {
        let base = report(&whole);
        // Each beam takes about half of the board besides its own weight.
        let on_post = |beam: &str| {
            let member = (base.loads.members.iter())
                .find(|member| member.part == beam)
                .unwrap();
            member.reactions[0].loads_n["permanent"]
        };
        assert!(on_post("beam1") > 300.0, "{}", on_post("beam1"));
        assert!((on_post("beam1") / on_post("beam2") - 1.0).abs() < 0.05);
        assert!(base.loads.doubtful_supports.is_empty());

        let edited = report(&format!("{whole}{tool}"));
        let doubts: Vec<_> = (edited.loads.doubtful_supports.iter())
            .map(|doubt| (doubt.part.as_str(), doubt.on.as_deref()))
            .collect();
        assert_eq!(doubts, [("board", Some("beam1"))]);
        let changes = ReportChanges::between(&base, &Renames::new(), &edited);
        for parts in [
            ["beam1", "a1"],
            ["beam1", "b1"],
            ["beam2", "a2"],
            ["beam2", "b2"],
        ] {
            let borne = of(&changes.statics, &parts);
            assert_eq!(borne.change, ChangeKind::NotComparable, "{borne:#?}");
            let after = borne.after.as_ref().unwrap();
            assert_eq!(after["status"], "not_verified", "{after:#}");
            assert!(
                after["missing"][0]
                    .as_str()
                    .unwrap()
                    .starts_with("whether board hangs from or leans on beam1 is not verified"),
                "{after:#}"
            );
        }
        for member in &edited.design.members {
            assert_eq!(member.status.to_string(), "not_verified", "{member:#?}");
        }
    }
}

/// What a doubtful contact would not hold anyway raises no doubt.
#[test]
fn a_doubtful_touch_that_would_hold_nothing_raises_no_doubt() {
    let loft = "t = loft(\"t\", sections=[([(0, 0), (100, 0), (100, 100), (0, 100)], 0), ([(20, 20), (80, 20), (80, 80), (20, 80)], 200)], tool=True, at=(1400, 0, 700))\nsubtract(\"beam1\", t)\n";
    let under = board_on_two_beams("(2600, 1100, 100)", "(200, 0, 700)");
    for whole in [
        // Not screwed to the beam the tool shaped.
        under.replace("joint(\"board\", \"beam1\", kind=\"screw\")\n", ""),
        // Rests on two blocks, so it hangs from neither beam.
        format!(
            "{under}box(\"c\", (100, 1100, 700), at=(200, 0, 0), grounded=True)
box(\"d\", (100, 1100, 700), at=(2700, 0, 0), grounded=True)
"
        ),
    ] {
        let edited = report(&format!("{whole}{loft}"));
        let doubts = &edited.loads.doubtful_supports;
        assert!(doubts.is_empty(), "{doubts:#?}");
    }
}

/// A post whose foot is not followed may still carry what is screwed to its
/// side.
#[test]
fn a_part_screwed_to_a_post_that_may_stand_on_the_floor_is_not_verified() {
    let whole = "load_path(only=[\"f\"])
self_weight([\"f\", \"c\"])
timber_design({\"C24\": \"C24\"})
box(\"post\", (100, 100, 2000), material=\"C24\")
box(\"stud\", (100, 100, 2000), at=(1100, 0, 0), material=\"C24\", tags=[\"f\"])
box(\"rail\", (1000, 100, 100), at=(100, 0, 1500), material=\"C24\", tags=[\"c\"])
joint(\"rail\", \"post\", kind=\"screw\")
joint(\"rail\", \"stud\", kind=\"screw\")
";
    assert!(report(whole).loads.doubtful_supports.is_empty());
    let edited = report(&format!(
        "{whole}t = loft(\"t\", sections=[([(0, 0), (100, 0), (100, 100), (0, 100)], 0), ([(20, 20), (80, 20), (80, 80), (20, 80)], 200)], tool=True, at=(0, 0, -100))\nsubtract(\"post\", t)\n"
    ));
    assert!(
        (edited.loads.doubtful_supports.iter())
            .any(|doubt| doubt.part == "rail" && doubt.on.as_deref() == Some("post")),
        "{:#?}",
        edited.loads.doubtful_supports
    );
    let stud = (edited.loads.members.iter())
        .find(|member| member.part == "stud")
        .unwrap();
    assert!(
        (stud.missing.iter()).any(|reason| reason.starts_with("whether post stands on the floor")),
        "{:?}",
        stud.missing
    );
}

/// Review run 1765: a load the edit left without a value read as one it took
/// away, and so did the weight of a part of a material without one.
#[test]
fn a_load_that_is_not_known_is_not_told_as_a_smaller_one() {
    const SNOW: &str =
        "area_load(\"snow\", kind=\"snow\", kn_m2=2.0, on=[\"s\"], source=\"test\")\n";
    // Snow lies on the deck: a beam on edge takes none.
    let bare = format!(
        "{BEAM}box(\"deck\", (3000, 1000, 20), at=(0, -450, 1200), material=\"C24\", tags=[\"s\"])\n"
    );
    let snowed = format!("{bare}{SNOW}");
    let crated = BEAM.replace("self_weight([\"f\"])", "self_weight([\"f\", \"c\"])")
        + "box(\"crate\", (1000, 100, 200), at=(1000, 0, 1200), material=\"C24\", tags=[\"c\"])\n";
    let weightless = crated.replace(
        "at=(1000, 0, 1200), material=\"C24\"",
        "at=(1000, 0, 1200), material=\"mystery\"",
    );
    // A crate screwed to the beam's side carries nothing once the screw is gone.
    let hung = crated.replace("at=(1000, 0, 1200)", "at=(1000, 100, 1000)")
        + "joint(\"crate\", \"beam\", kind=\"screw\")\n";
    let checked = "timber_design({\"C24\": \"C24\"})\n";
    for (base, edited, reason) in [
        (
            &snowed,
            snowed.replace("kn_m2=2.0", "kn_m2=None"),
            "snow (snow) has no value",
        ),
        (
            &crated,
            weightless,
            "the weight of material \"mystery\" is not known",
        ),
        (
            &hung,
            hung.replace("joint(\"crate\", \"beam\", kind=\"screw\")\n", ""),
            "crate touches it without a joint; its 0.08 kN is not counted",
        ),
        (
            &snowed,
            snowed
                .replace("self_weight([\"f\"])\n", "")
                .replace(SNOW, ""),
            "no load is declared (self_weight() or area_load())",
        ),
    ] {
        for design in [true, false] {
            // Without a load and a check there is no load report at all.
            if !design && reason.starts_with("no load") {
                continue;
            }
            let source = |whole: &str| match design {
                true => whole.to_owned(),
                false => whole.replace(checked, ""),
            };
            let before = report(&source(base));
            assert!(before.loads.members[0].missing.is_empty());
            let after = report(&source(&edited));
            assert_eq!(after.loads.members[0].missing, [reason]);
            let there = ReportChanges::between(&before, &Renames::new(), &after);
            let back = ReportChanges::between(&after, &Renames::new(), &before);
            for on in ["a", "b"] {
                let borne = of(&there.statics, &["beam", on]);
                assert_eq!(borne.change, ChangeKind::NotComparable, "{borne:#?}");
                let state = borne.after.as_ref().unwrap();
                assert_eq!(state["status"], "not_verified", "{state:#}");
                assert_eq!(state["missing"], json!([reason]), "{state:#}");
                assert_ne!(
                    borne.before.as_ref().unwrap()["loads_n"],
                    state["loads_n"],
                    "{borne:#?}"
                );
                let borne = of(&back.statics, &["beam", on]);
                assert_eq!(borne.change, ChangeKind::NotComparable, "{borne:#?}");
            }
        }
    }

    // A load that is taken away is known to be gone.
    let cleared = between(&snowed, &bare);
    let borne = of(&cleared.statics, &["beam", "a"]);
    assert_eq!(borne.change, ChangeKind::Changed, "{borne:#?}");
    assert!(borne.after.as_ref().unwrap().get("status").is_none());
}

/// What leaves only a check open is not told of the loads.
#[test]
fn a_load_that_is_known_stays_one_where_only_the_check_is_open() {
    let source = |kind: &str, height: u32| {
        BEAM.replace("(3000, 100, 200)", &format!("(3000, 100, {height})"))
            + &format!("joint(\"beam\", \"a\", kind=\"{kind}\")\n")
    };
    let after = report(&source("wobble", 400));
    assert!(!after.loads.members[0].missing.is_empty());
    let changes = ReportChanges::between(&report(&source("screw", 200)), &Renames::new(), &after);
    let borne = (changes.statics.iter())
        .find(|change| change.about == "carries" && change.parts == ["beam", "a"])
        .unwrap();
    assert_eq!(borne.change, ChangeKind::Changed, "{borne:#?}");
}

/// Members that carry each other in a loop pass no load on, but none of their
/// supports is known to be gone.
#[test]
fn a_support_in_a_loop_is_not_told_as_lost() {
    let base = format!(
        "{BEAM}box(\"top\", (3000, 100, 200), at=(0, 0, 1200), material=\"C24\", tags=[\"f\"])\n"
    );
    let looped = format!("{base}joint(\"beam\", \"top\", kind=\"hanger\", bearing=True)\n");
    let after = report(&looped);
    let changes = ReportChanges::between(&report(&base), &Renames::new(), &after);
    for parts in [["beam", "a"], ["beam", "b"], ["top", "beam"]] {
        let borne = (changes.statics.iter())
            .find(|change| change.about == "carries" && change.parts == parts)
            .unwrap();
        assert_eq!(borne.change, ChangeKind::NotComparable, "{borne:#?}");
        assert_eq!(
            borne.after.as_ref().unwrap()["missing"],
            json!(["the parts it carries lean on each other in a loop"])
        );
    }
}

/// Review run 1766: the reaction two posts side by side share by an estimate
/// read as a known load of each.
#[test]
fn a_reaction_split_by_an_estimate_is_told_as_one() {
    let posts = |a_at: u32, a2_at: u32, height: u32| {
        BEAM.replace("(3000, 100, 200)", &format!("(3000, 100, {height})"))
            .replace(
                "box(\"a\", (100, 100, 1000), grounded=True",
                &format!(
                    "box(\"a2\", (100, 20, 1000), at=(0, {a2_at}, 0), grounded=True, material=\"C24\")
box(\"a\", (100, 80, 1000), at=(0, {a_at}, 0), grounded=True"
                ),
            )
    };
    let split = posts(0, 80, 200);
    let bearing = |changes: &ReportChanges, on: &str| {
        (changes.statics.iter())
            .find(|change| change.about == "carries" && change.parts == ["beam", on])
            .cloned()
    };
    let marked = |side: &Option<serde_json::Value>| {
        side.as_ref().unwrap()["estimated"][0]
            .as_str()
            .is_some_and(|why| {
                why.starts_with("overlapping projections: estimated 1D reactions")
                    && why.contains("not verified on a")
            })
    };
    for design in [true, false] {
        let report = |source: &str| match design {
            true => report(source),
            false => report(&source.replace("timber_design({\"C24\": \"C24\"})\n", "")),
        };
        let between = |before: &str, after: &str| {
            ReportChanges::between(&report(before), &Renames::new(), &report(after))
        };
        assert!(report(BEAM).loads.members[0].missing.is_empty());

        // Which posts the beam rests on is known, how they share it is not.
        let changes = between(BEAM, &split);
        let on_a = bearing(&changes, "a").unwrap();
        assert_eq!(on_a.change, ChangeKind::Changed, "{on_a:#?}");
        assert!(on_a.before.as_ref().unwrap().get("estimated").is_none());
        assert!(marked(&on_a.after), "{on_a:#?}");
        let on_a2 = bearing(&changes, "a2").unwrap();
        assert_eq!(on_a2.change, ChangeKind::Added, "{on_a2:#?}");
        assert!(marked(&on_a2.after), "{on_a2:#?}");
        let back = bearing(&between(&split, BEAM), "a2").unwrap();
        assert_eq!(back.change, ChangeKind::Removed, "{back:#?}");
        assert!(marked(&back.before), "{back:#?}");

        // Estimated before and after: both numbers say so, the one of the
        // other end is known.
        let heavier = between(&split, &posts(0, 80, 400));
        for on in ["a", "a2"] {
            let borne = bearing(&heavier, on).unwrap();
            assert_eq!(borne.change, ChangeKind::Changed, "{borne:#?}");
            assert!(marked(&borne.before) && marked(&borne.after), "{borne:#?}");
        }
        let on_b = bearing(&heavier, "b").unwrap();
        assert_eq!(on_b.change, ChangeKind::Changed, "{on_b:#?}");
        for side in [&on_b.before, &on_b.after] {
            assert!(side.as_ref().unwrap().get("estimated").is_none());
        }

        // The posts change places across the beam: the estimate does not see it.
        let on_a = bearing(&between(&split, &posts(20, 0, 200)), "a").unwrap();
        assert_eq!(on_a.change, ChangeKind::NotComparable, "{on_a:#?}");
        assert_eq!(
            on_a.before.as_ref().unwrap()["loads_n"],
            on_a.after.as_ref().unwrap()["loads_n"]
        );
        assert!(marked(&on_a.before) && marked(&on_a.after), "{on_a:#?}");

        // A new name alone is no change.
        let renames = Renames::from([("a".to_owned(), "leg".to_owned())]);
        let renamed = report(&split.replace("\"a\"", "\"leg\""));
        let changes = ReportChanges::between(&report(&split), &renames, &renamed);
        assert_eq!(changes.statics, [], "{:#?}", changes.statics);
    }
}

/// What a post with an estimated load stands on takes an estimated one too.
#[test]
fn an_estimated_load_stays_one_on_its_way_down() {
    let source = |height: u32| {
        format!(
            "load_path(only=[\"f\"])
self_weight([\"f\"])
box(\"foot\", (100, 80, 100), grounded=True)
box(\"foot2\", (100, 20, 100), at=(0, 80, 0), grounded=True)
box(\"foot3\", (100, 100, 100), at=(2900, 0, 0), grounded=True)
box(\"a\", (100, 80, 900), at=(0, 0, 100), material=\"C24\", tags=[\"f\"])
box(\"a2\", (100, 20, 900), at=(0, 80, 100), material=\"C24\", tags=[\"f\"])
box(\"b\", (100, 100, 900), at=(2900, 0, 100), material=\"C24\", tags=[\"f\"])
box(\"beam\", (3000, 100, {height}), at=(0, 0, 1000), material=\"C24\", tags=[\"f\"])
"
        )
    };
    let changes = between(&source(200), &source(400));
    for (parts, estimated) in [
        (["beam", "a"], true),
        (["beam", "a2"], true),
        (["a", "foot"], true),
        (["a2", "foot2"], true),
        (["beam", "b"], false),
        (["b", "foot3"], false),
    ] {
        let borne = of(&changes.statics, &parts);
        assert_eq!(borne.change, ChangeKind::Changed, "{borne:#?}");
        for side in [&borne.before, &borne.after] {
            let mark = side.as_ref().unwrap().get("estimated");
            assert_eq!(mark.is_some(), estimated, "{borne:#?}");
        }
    }
}

/// Review run 1767: what one of the two reports does not look at read as lost,
/// or as won, though nothing moved.
#[test]
fn a_support_only_one_report_looks_at_is_neither_lost_nor_won() {
    let bearing = |changes: &ReportChanges, parts: [&str; 2]| {
        (changes.statics.iter())
            .find(|change| change.about == "carries" && change.parts == parts)
            .cloned()
    };
    // `load_path()` last: it names parts.
    let path = "load_path(only=[\"f\"])\n";
    let base = BEAM.replace(path, "") + path;
    let ignored = base.replace(path, "load_path(only=[\"f\"], ignore=[\"beam\"])\n");
    let unchecked = base.replace("timber_design({\"C24\": \"C24\"})\n", "");
    // A beam on a post that stands on a block, and on a wall.
    let on_post = "load_path(only=[\"f\"])
self_weight([\"f\"])
box(\"foot\", (100, 100, 100), grounded=True)
box(\"a\", (100, 100, 900), at=(0, 0, 100), material=\"C24\", tags=[\"f\"])
box(\"b\", (100, 100, 1000), at=(2900, 0, 0), grounded=True)
box(\"beam\", (3000, 100, 200), at=(0, 0, 1000), material=\"C24\", tags=[\"f\"])
"
    .to_owned();
    let post_tag = "at=(0, 0, 100), material=\"C24\", tags=[\"f\"]";
    for (whole, narrowed, lost, reason) in [
        (
            &base,
            ignored.clone(),
            &["a", "b"][..],
            "beam is no load_path() member: what it rests on is not looked at",
        ),
        (
            &unchecked,
            unchecked.replace("self_weight([\"f\"])\n", ""),
            &["a", "b"],
            "no loads are calculated: no load is declared (self_weight() or area_load())",
        ),
        (
            &unchecked,
            unchecked.replace(path, ""),
            &["a", "b"],
            "no loads are calculated: the program has no load_path()",
        ),
        (
            &base,
            base.replace("(0, 0, 1000), ", "(0, 0, 1000), grounded=True, "),
            &["a", "b"],
            "beam is grounded or stands on the floor: what else it rests on is not looked at",
        ),
        (
            &on_post,
            on_post.replace(post_tag, "at=(0, 0, 100), material=\"C24\""),
            &["a"],
            "a is neither a load_path() member nor a carrier, nor on the ground: what rests on it is not looked at",
        ),
    ] {
        assert_ne!(whole, &narrowed);
        let (before, after) = (report(whole), report(&narrowed));
        let there = ReportChanges::between(&before, &Renames::new(), &after);
        let back = ReportChanges::between(&after, &Renames::new(), &before);
        assert_eq!(there.relations, [], "nothing moved");
        for on in lost {
            let row = bearing(&there, ["beam", on]).unwrap();
            assert_eq!(row.change, ChangeKind::NotComparable, "{row:#?}");
            assert!(row.before.as_ref().unwrap()["loads_n"].is_object());
            let state = json!({"status": "not_verified", "missing": [reason]});
            assert_eq!(row.after, Some(state.clone()), "{row:#?}");
            let row = bearing(&back, ["beam", on]).unwrap();
            assert_eq!(row.change, ChangeKind::NotComparable, "{row:#?}");
            assert_eq!(row.before, Some(state), "{row:#?}");
        }
    }

    // What the wall takes once the post is not looked at is the load without it.
    let narrowed = on_post.replace(post_tag, "at=(0, 0, 100), material=\"C24\"");
    let on_wall = bearing(&between(&on_post, &narrowed), ["beam", "b"]).unwrap();
    assert_eq!(on_wall.change, ChangeKind::NotComparable, "{on_wall:#?}");
    assert_eq!(on_wall.after.unwrap()["status"], "not_verified");

    // So it is under a post of a beam that is not looked at, whose weight is
    // then shared out otherwise; the same load is no change.
    let narrowed = format!("{}{path}", on_post.replace(path, ""))
        .replace("only=[\"f\"]", "only=[\"f\"], ignore=[\"beam\"]");
    let on_foot = bearing(&between(&on_post, &narrowed), ["a", "foot"]);
    assert_eq!(on_foot, None);
    let wide =
        |source: &str| source.replace("(100, 100, 1000), at=(2900", "(700, 100, 1000), at=(2300");
    let on_foot = bearing(&between(&wide(&on_post), &wide(&narrowed)), ["a", "foot"]).unwrap();
    assert_eq!(on_foot.change, ChangeKind::NotComparable, "{on_foot:#?}");
    let state = on_foot.after.unwrap();
    assert_eq!(state["status"], "not_verified");
    assert!(state["loads_n"].is_object(), "{state:#}");

    // Known to be gone, whatever is looked at: the post, or their meeting.
    let post = "box(\"a\", (100, 100, 1000), grounded=True, material=\"C24\")\n";
    for gone in ["", &post.replace("1000", "900")] {
        for source in [&base, &ignored] {
            let edited = source.replace(post, gone);
            let row = bearing(&between(&base, &edited), ["beam", "a"]).unwrap();
            assert_eq!((row.change, row.after), (ChangeKind::Removed, None));
            let row = bearing(&between(&edited, &base), ["beam", "a"]).unwrap();
            assert_eq!((row.change, row.before), (ChangeKind::Added, None));
        }
    }

    // So it is when the post loses the ground, though the beam still lies on it.
    let standing = base.replacen(", grounded=True", "", 1);
    let cut = format!("{standing}trim(\"a\", (0, 0, 100), (0, 0, -1))\n");
    let row = bearing(&between(&standing, &cut), ["beam", "a"]).unwrap();
    assert_eq!((row.change, row.after), (ChangeKind::Removed, None));

    // A new name does not hide that the part is still there, nor does one it
    // had in between, which neither report knows.
    let renamed = |source: &str| report(&source.replace("\"a\"", "\"leg\""));
    for earlier in [&["a"][..], &["a", "post"]] {
        let renames: Renames = (earlier.iter())
            .map(|name| ((*name).to_owned(), "leg".to_owned()))
            .collect();
        for (before, after) in [(&base, &ignored), (&ignored, &base)] {
            let changes = ReportChanges::between(&report(before), &renames, &renamed(after));
            let row = bearing(&changes, ["beam", "leg"]).unwrap();
            assert_eq!(
                row.change,
                ChangeKind::NotComparable,
                "{earlier:?} {row:#?}"
            );
        }
    }
}

/// Review run 1768: a load on a deck that is no carrier any more vanished from
/// the beam below, which read as a smaller known load.
#[test]
fn a_load_on_a_deck_that_carries_no_more_is_not_told_as_gone() {
    let base = BEAM
        .replace("only=[\"f\"]", "only=[\"f\"], carriers=[\"c\", \"c2\"]")
        .replace(
            "self_weight([\"f\"])",
            "self_weight([\"f\", \"c\", \"c2\", \"g\"])",
        );
    // Thicker than what still counts as near the beam.
    let deck =
        "box(\"deck\", (3000, 1000, 40), at=(0, -450, 1200), material=\"C24\", tags=[\"c\"])\n";
    let halves =
        "box(\"deck\", (1500, 1000, 40), at=(0, -450, 1200), material=\"C24\", tags=[\"c\"])
box(\"deck2\", (1500, 1000, 40), at=(1500, -450, 1200), material=\"C24\", tags=[\"c2\"])
";
    let load =
        "box(\"crate\", (1000, 100, 200), at=(1000, 0, 1240), material=\"C24\", tags=[\"g\"])\n";
    let post =
        "box(\"top\", (100, 100, 1000), at=(1000, 0, 1240), material=\"C24\", tags=[\"f\"])\n";
    let unread = "deck is neither a load_path() member nor a carrier, nor on the ground: what rests on it is not looked at";
    for (decks, load, lost) in [
        (
            deck,
            load,
            "crate stands on deck, which is neither a load_path() member nor a carrier; its 0.08 kN is not counted",
        ),
        (
            deck,
            post,
            "top stands on deck, which is neither a load_path() member nor a carrier; its 0.04 kN is not counted",
        ),
        // The other half takes it all, so no load is lost, but it bends the beam
        // elsewhere.
        (
            halves,
            load,
            "crate also stands on deck, which is neither a load_path() member nor a carrier; what of its 0.08 kN goes there is not counted",
        ),
    ] {
        for design in [true, false] {
            let mut whole = format!("{base}{decks}{load}");
            if !design {
                whole = whole.replace("timber_design({\"C24\": \"C24\"})\n", "");
            }
            let edited = whole.replace("[\"c\", \"c2\"]", "[\"c2\"]");
            assert_ne!(whole, edited);
            let (before, after) = (report(&whole), report(&edited));
            assert!(before.loads.members[0].missing.is_empty());
            assert_eq!(after.loads.members[0].missing, [lost]);
            let there = ReportChanges::between(&before, &Renames::new(), &after);
            let back = ReportChanges::between(&after, &Renames::new(), &before);
            assert_eq!(there.relations, [], "nothing moved");
            for on in ["a", "b"] {
                let there = of(&there.statics, &["beam", on]);
                let back = of(&back.statics, &["beam", on]);
                for (row, known, open) in [
                    (there, &there.before, &there.after),
                    (back, &back.after, &back.before),
                ] {
                    assert_eq!(row.change, ChangeKind::NotComparable, "{row:#?}");
                    let (known, open) = (known.as_ref().unwrap(), open.as_ref().unwrap());
                    assert!(known.get("status").is_none(), "{row:#?}");
                    assert_ne!(known["loads_n"], open["loads_n"], "{row:#?}");
                    assert_eq!(open["status"], "not_verified", "{row:#?}");
                    assert_eq!(open["missing"], json!([lost, unread]), "{row:#?}");
                }
            }
            if !design {
                continue;
            }
            // Nor is the check of the beam a better one.
            let check = of(&there.statics, &["beam"]);
            let state = check.after.as_ref().unwrap();
            assert_eq!(state["status"], "not_verified", "{check:#?}");
        }
    }

    // Nor does it get lost on a pallet between them whose weight is not counted.
    let pallet = "box(\"pallet\", (1000, 100, 40), at=(1000, 0, 1240), material=\"C24\")\n";
    let raised = load.replace("1240", "1280");
    for source in [&base, &base.replace("[\"c\", \"c2\"]", "[\"c2\"]")] {
        let stacked = report(&format!("{source}{deck}{pallet}{raised}"));
        let missing = &stacked.loads.members[0].missing;
        assert!(
            (missing.iter()).any(|reason| reason.starts_with("crate stands on pallet, ")),
            "{missing:?}"
        );
    }

    // A crate that is taken away, or moved to one half, is known to be.
    let whole = format!("{base}{halves}{load}");
    for edited in [
        whole.replace(load, ""),
        whole.replace("at=(1000, 0, 1240)", "at=(1800, 0, 1240)"),
    ] {
        let changes = between(&whole, &edited);
        for parts in [&["beam", "a"][..], &["beam", "b"], &["beam"]] {
            let row = of(&changes.statics, parts);
            assert_eq!(row.change, ChangeKind::Changed, "{row:#?}");
            assert!(row.after.as_ref().unwrap().get("missing").is_none());
        }
    }
}

/// Review run 1769: a load of which the size is not known stopped at what
/// carries it no more, and the check of the beam below turned to a pass.
#[test]
fn an_unknown_load_on_what_carries_no_more_leaves_the_beam_open() {
    let base = BEAM
        .replace("only=[\"f\"]", "only=[\"f\"], carriers=[\"c\", \"c2\"]")
        .replace("self_weight([\"f\"])", "self_weight([\"f\", \"c\", \"g\"])");
    let deck =
        "box(\"deck\", (3000, 1000, 40), at=(0, -450, 1200), material=\"C24\", tags=[\"c\"])\n";
    let weight = "the weight of material \"mystery\" is not known";
    let status = |report: &Report| {
        let beam = report.design.members.iter().find(|m| m.part == "beam");
        json!(beam.unwrap().status)
    };
    for (part, load, reason) in [
        (
            "crate",
            "box(\"crate\", (1000, 100, 200), at=(1000, 0, 1240), material=\"mystery\", tags=[\"g\"])\n",
            weight,
        ),
        (
            "top",
            "box(\"top\", (100, 100, 1000), at=(1000, 0, 1240), material=\"mystery\", tags=[\"f\"])\n",
            weight,
        ),
        (
            "slab",
            "box(\"slab\", (1000, 1000, 40), at=(1000, -450, 1240), material=\"C24\", tags=[\"s\"])
area_load(\"snow\", kind=\"snow\", kn_m2=None, on=[\"s\"], source=\"test\")\n",
            "snow (snow) has no value",
        ),
    ] {
        let whole = format!("{base}{deck}{load}");
        let (before, after) = (
            report(&whole),
            report(&whole.replace("[\"c\", \"c2\"]", "[\"c2\"]")),
        );
        for report in [&before, &after] {
            let beam = report.loads.members.iter().find(|m| m.part == "beam");
            assert_eq!(beam.unwrap().missing, [reason], "{part}");
            assert_eq!(status(report), "not_verified", "{part}");
        }
        // A member that rests on nothing says so in its own check.
        assert_eq!(after.loads.unassigned.contains_key(part), part != "top");
        for (one, other) in [(&before, &after), (&after, &before)] {
            let changes = ReportChanges::between(one, &Renames::new(), other);
            let told = (changes.statics.iter()).filter(|change| change.parts[0] == "beam");
            assert_eq!(told.collect::<Vec<_>>(), Vec::<&Change>::new(), "{part}");
        }
    }

    // So it is of one that only touches the beam's side.
    let beside = "box(\"crate\", (1000, 100, 200), at=(1000, 100, 1000), material=\"mystery\", tags=[\"g\"])\n";
    let after = report(&format!("{base}{beside}"));
    assert_eq!(after.loads.members[0].missing, [weight]);

    // A crate on the decks of two beams, one of which carries no more: what
    // that one's beam took is not known to be gone.
    let second = "box(\"a2\", (100, 100, 1000), at=(0, 1000, 0), grounded=True, material=\"C24\")
box(\"b2\", (100, 100, 1000), at=(2900, 1000, 0), grounded=True, material=\"C24\")
box(\"beam2\", (3000, 100, 200), at=(0, 1000, 1000), material=\"C24\", tags=[\"f\"])
box(\"deck\", (3000, 600, 40), at=(0, -50, 1200), material=\"C24\", tags=[\"c\"])
box(\"deck2\", (3000, 550, 40), at=(0, 550, 1200), material=\"C24\", tags=[\"c2\"])
box(\"crate\", (1000, 1000, 200), at=(1000, 50, 1240), material=\"mystery\", tags=[\"g\"])
";
    let whole = format!("{base}{second}");
    let edited = whole.replace("[\"c\", \"c2\"]", "[\"c\"]");
    for source in [&whole, &edited] {
        let report = report(source);
        let beam2 = report.loads.members.iter().find(|m| m.part == "beam2");
        assert_eq!(beam2.unwrap().missing, [weight]);
        let check = report.design.members.iter().find(|m| m.part == "beam2");
        assert_eq!(json!(check.unwrap().status), "not_verified");
    }
    // It is as open as it was, with the same numbers.
    assert_eq!(between(&whole, &edited).statics, []);
    assert_eq!(between(&edited, &whole).statics, []);

    // A crate that is taken away leaves nothing open.
    let changes = between(&whole, &whole.replace("box(\"crate\"", "#"));
    assert_eq!(of(&changes.statics, &["beam2"]).change, ChangeKind::Changed);
}

/// Review run 1770: a crate on the decks of two beams, of which one carries
/// nothing, was all told to the other, and the beam below that one passed.
#[test]
fn a_load_shared_with_what_carries_nothing_leaves_the_beam_below_it_open() {
    let base = BEAM
        .replace("only=[\"f\"]", "only=[\"f\"], carriers=[\"c\", \"c2\"]")
        .replace("self_weight([\"f\"])", "self_weight([\"f\", \"g\"])")
        + "material_weight(\"heavy\", kg_m3=11340, source=\"test\")
box(\"a2\", (100, 100, 1000), at=(0, 1000, 0), grounded=True, material=\"C24\")
box(\"b2\", (100, 100, 1000), at=(2900, 1000, 0), grounded=True, material=\"C24\")
box(\"beam2\", (3000, 100, 200), at=(0, 1000, 1000), material=\"C24\", tags=[\"f\"])
";
    let decks = "box(\"deck\", (3000, 600, 40), at=(0, -50, 1200), material=\"C24\", tags=[\"c\"])
box(\"deck2\", (3000, 550, 40), at=(0, 550, 1200), material=\"C24\", tags=[\"c2\"])
";
    let crate_ = "box(\"crate\", (1000, 1000, 200), at=(1000, 50, 1240), material=\"heavy\", tags=[\"g\"])\n";
    let told = |source: &str| {
        let report = report(source);
        ["beam", "beam2"].map(|beam| {
            let load = report.loads.members.iter().find(|m| m.part == beam);
            let check = report.design.members.iter().find(|m| m.part == beam);
            (
                load.unwrap().missing.clone(),
                json!(check.unwrap().status).as_str().unwrap().to_owned(),
            )
        })
    };
    let one = |source: &str| source.replace("[\"c\", \"c2\"]", "[\"c\"]");
    let whole = format!("{base}{decks}{crate_}");
    for (missing, _) in told(&whole) {
        assert_eq!(missing, [""; 0]);
    }
    let shared = "crate also stands on deck2, which is neither a load_path() member nor a carrier; what of its 22.25 kN goes there is not counted";
    let [beam, beam2] = told(&one(&whole));
    assert_eq!(beam.0, [""; 0]);
    assert_eq!(beam2, (vec![shared.to_owned()], "not_verified".to_owned()));
    let there = between(&whole, &one(&whole));
    let back = between(&one(&whole), &whole);
    for (row, open) in [
        (of(&there.statics, &["beam2"]), true),
        (of(&back.statics, &["beam2"]), false),
    ] {
        let state = if open { &row.after } else { &row.before };
        assert_eq!(state.as_ref().unwrap()["status"], "not_verified");
    }
    for on in ["a2", "b2"] {
        let row = of(&there.statics, &["beam2", on]);
        assert_eq!(row.change, ChangeKind::NotComparable, "{row:#?}");
    }

    // So it is through a pallet, and where the beam below hangs in a joint.
    let pallet = "box(\"pallet\", (1000, 400, 40), at=(1000, 600, 1240), material=\"C24\")
box(\"foot\", (1000, 400, 40), at=(1000, 50, 1240), material=\"C24\", tags=[\"c\"])
";
    let raised = crate_.replace("1240", "1280");
    let [beam, beam2] = told(&one(&format!("{base}{decks}{pallet}{raised}")));
    assert_eq!(beam.0, [""; 0]);
    assert_eq!(beam2.0, [shared.replace("deck2", "pallet")]);
    let joint = "joint(\"beam2\", \"a2\", kind=\"screw\", bearing=True)\n";
    let jointed = report(&one(&format!("{whole}{joint}")));
    let load = jointed.loads.joints.values().next().unwrap();
    assert_eq!(load.missing, [shared]);

    // A ledger screwed to the side of the other beam carries too.
    let ledger = "box(\"ledger\", (3000, 50, 100), at=(0, 950, 1100), material=\"C24\")
joint(\"ledger\", \"beam2\", kind=\"screw\")
box(\"deck\", (3000, 1050, 40), at=(0, -50, 1200), material=\"C24\", tags=[\"c\"])
";
    let aside = crate_.replace("(1000, 1000, 200)", "(1000, 500, 200)");
    let [beam, beam2] = told(&one(&format!("{base}{ledger}{aside}")));
    assert_eq!(beam.0, [""; 0]);
    let [reason] = &beam2.0[..] else {
        panic!("{beam2:?}")
    };
    assert!(
        reason.starts_with("deck also stands on ledger, "),
        "{reason}"
    );

    // Nothing is open where the crate stands on the carrier alone, where all it
    // stands on rests on the same beam or hangs from what lies on the other, or
    // below a frame that a beam on its own posts touches.
    let infill = "box(\"infill\", (3000, 40, 40), at=(0, 60, 1200), material=\"C24\")
box(\"deck\", (3000, 110, 40), at=(0, -50, 1200), material=\"C24\", tags=[\"c\"])
";
    let on_both = crate_.replace("(1000, 1000, 200)", "(1000, 50, 200)");
    let ceiling = "box(\"ceiling\", (2800, 800, 12), at=(100, 150, 1188), material=\"C24\")
box(\"deck\", (3000, 600, 40), at=(0, -50, 1200), material=\"C24\", tags=[\"c\"])
box(\"deck3\", (3000, 550, 40), at=(0, 550, 1200), material=\"C24\", tags=[\"c\"])
joint(\"deck\", \"ceiling\", kind=\"screw\")
joint(\"deck3\", \"ceiling\", kind=\"screw\")
";
    let frame = "box(\"frame\", (2800, 100, 200), at=(100, 0, 800), material=\"C24\")
box(\"sill\", (2800, 100, 100), at=(100, 0, 700), material=\"C24\", tags=[\"f\"])
joint(\"sill\", \"a\", kind=\"screw\", bearing=True)
joint(\"sill\", \"b\", kind=\"screw\", bearing=True)
";
    for source in [
        format!("{base}{decks}{aside}"),
        format!("{base}{infill}{on_both}"),
        format!("{base}{ceiling}{aside}"),
        format!("{base}{frame}"),
    ] {
        for member in report(&one(&source)).loads.members {
            assert_eq!(member.missing, [""; 0], "{} in {source}", member.part);
        }
    }
}

/// Review run 1771: a carrier that lies on both beams hands a load only to the
/// one below it, and the other passed as if it knew what stands above it.
#[test]
fn a_load_a_shared_deck_hands_to_one_beam_leaves_the_other_open() {
    let base = BEAM
        .replace("only=[\"f\"]", "only=[\"f\"], carriers=[\"c\", \"c2\"]")
        .replace("self_weight([\"f\"])", "self_weight([\"f\", \"g\"])")
        + "material_weight(\"heavy\", kg_m3=11340, source=\"test\")
box(\"a2\", (100, 100, 1000), at=(0, 1000, 0), grounded=True, material=\"C24\")
box(\"b2\", (100, 100, 1000), at=(2900, 1000, 0), grounded=True, material=\"C24\")
box(\"beam2\", (3000, 100, 200), at=(0, 1000, 1000), material=\"C24\", tags=[\"f\"])
box(\"deck\", (3000, 1200, 40), at=(0, -50, 1200), material=\"C24\", tags=[\"c\"])
box(\"foot\", (1000, 200, 40), at=(1000, -50, 1240), material=\"C24\", tags=[\"c\"])
box(\"pallet\", (1000, 200, 40), at=(1000, 950, 1240), material=\"C24\", tags=[\"c2\"])
box(\"crate\", (1000, 1000, 200), at=(1000, 50, 1280), material=\"heavy\", tags=[\"g\"])
joint(\"deck\", \"beam2\", kind=\"screw\", bearing=True)
";
    let one = base.replace("[\"c\", \"c2\"]", "[\"c\"]");
    let told = |source: &str| {
        let report = report(source);
        let beams = ["beam", "beam2"].map(|beam| {
            let load = report.loads.members.iter().find(|m| m.part == beam);
            let check = report.design.members.iter().find(|m| m.part == beam);
            (
                load.unwrap().missing.clone(),
                json!(check.unwrap().status).as_str().unwrap().to_owned(),
            )
        });
        let joints = report.loads.joints.into_values();
        (beams, joints.flat_map(|j| j.missing).collect::<Vec<_>>())
    };
    let shared = "crate also stands on pallet, which is neither a load_path() member nor a carrier; what of its 22.25 kN goes there is not counted";
    let ([beam, beam2], joint) = told(&base);
    assert_eq!((beam.0, beam2.0, joint), (vec![], vec![], vec![]));
    let ([beam, beam2], joint) = told(&one);
    assert_eq!(beam.0, [""; 0]);
    assert_eq!(beam2, (vec![shared.to_owned()], "not_verified".to_owned()));
    // The deck knows the crate, its joint to that beam does not.
    assert_eq!(joint, [shared]);

    // Both above the same beam it knows all of the crate, but not where it stands.
    let above = one
        .replace(
            "(1000, 200, 40), at=(1000, 950,",
            "(400, 200, 40), at=(1600, -50,",
        )
        .replace("(1000, 200, 40)", "(400, 200, 40)")
        .replace(
            "(1000, 1000, 200), at=(1000, 50,",
            "(1000, 100, 200), at=(1000, 0,",
        );
    // Nor where a filling below the deck reaches the other beam, but not there.
    let (beams, _) = one.split_once("box(\"deck\"").unwrap();
    let filled = format!(
        "{beams}box(\"rim\", (3000, 100, 40), at=(0, -50, 1200), material=\"C24\", tags=[\"c\"])
box(\"rim2\", (3000, 100, 40), at=(0, 1050, 1200), material=\"C24\", tags=[\"c\"])
box(\"filling\", (3000, 1000, 20), at=(0, 50, 1200), material=\"C24\")
box(\"filling2\", (3000, 1000, 20), at=(0, 50, 1220), material=\"C24\")
box(\"deck\", (3000, 1200, 40), at=(0, -50, 1240), material=\"C24\", tags=[\"c\"])
box(\"crate\", (1000, 100, 200), at=(1000, 0, 1280), material=\"heavy\", tags=[\"g\"])
"
    );
    let ([beam, beam2], joint) = told(&above);
    assert_eq!(beam.0, [shared.replace("22.25", "2.22")]);
    assert_eq!((beam2.0, joint), (vec![], vec![]));
    let ([beam, beam2], joint) = told(&filled);
    assert_eq!((beam.0, beam2.0, joint), (vec![], vec![], vec![]));

    // A light box on the same tray, which that beam knows, does not hide it.
    let tray = one.replace("(1000, 200, 40)", "(400, 200, 40)").replace(
        "(1000, 1000, 200), at=(1000, 50, 1280)",
        "(400, 1200, 200), at=(1000, -50, 1320)",
    )
        + "box(\"foot2\", (400, 200, 40), at=(2000, 950, 1240), material=\"C24\", tags=[\"c\"])
box(\"tray\", (1400, 1200, 40), at=(1000, -50, 1280), material=\"C24\", tags=[\"c\"])
box(\"light\", (400, 200, 40), at=(2000, 950, 1320), material=\"C24\", tags=[\"g\"])
";
    let ([beam, beam2], _) = told(&tray);
    assert_eq!(beam.0, [""; 0]);
    let [reason] = &beam2.0[..] else {
        panic!("{beam2:?}")
    };
    assert!(
        reason.starts_with("tray also stands on pallet, "),
        "{reason}"
    );
}

/// Review run 1773: a beam that got a small share of a load by a narrow foot
/// passed as if it knew the half of it that stands above it on a wide pallet.
#[test]
fn a_beam_told_less_of_a_load_than_stands_on_it_is_left_open() {
    let base = BEAM
        .replace("only=[\"f\"]", "only=[\"f\"], carriers=[\"c\", \"c2\"]")
        .replace("self_weight([\"f\"])", "self_weight([\"f\", \"g\"])")
        + "material_weight(\"heavy\", kg_m3=11340, source=\"test\")
box(\"a2\", (100, 100, 1000), at=(0, 1000, 0), grounded=True, material=\"C24\")
box(\"b2\", (100, 100, 1000), at=(2900, 1000, 0), grounded=True, material=\"C24\")
box(\"beam2\", (3000, 100, 200), at=(0, 1000, 1000), material=\"C24\", tags=[\"f\"])
";
    // By beam: why it is open, its status and its utilization; and why joints are.
    let told = |source: &str| {
        let report = report(source);
        let beams = ["beam", "beam2"].map(|beam| {
            let load = report.loads.members.iter().find(|m| m.part == beam);
            let check = report.design.members.iter().find(|m| m.part == beam);
            let check = check.unwrap();
            (
                load.unwrap().missing.clone(),
                json!(check.status).as_str().unwrap().to_owned(),
                check.utilization.unwrap(),
            )
        });
        let joints = report.loads.joints.into_values();
        (beams, joints.flat_map(|j| j.missing).collect::<Vec<_>>())
    };
    let one = |source: &str| source.replace("[\"c\", \"c2\"]", "[\"c\"]");
    let shared = "tray also stands on pallet, which is neither a load_path() member nor a carrier; what of its 26.70 kN goes there is not counted";
    let crated = format!(
        "{base}box(\"deck\", (3000, 1200, 40), at=(0, -50, 1200), material=\"C24\", tags=[\"c\"])
box(\"foot\", (400, 200, 40), at=(1000, -50, 1240), material=\"C24\", tags=[\"c\"])
box(\"foot2\", (40, 200, 40), at=(1000, 950, 1240), material=\"C24\", tags=[\"c\"])
box(\"pallet\", (340, 200, 40), at=(1060, 950, 1240), material=\"C24\", tags=[\"c2\"])
box(\"tray\", (400, 1200, 40), at=(1000, -50, 1280), material=\"C24\", tags=[\"c\"])
box(\"crate\", (400, 1200, 500), at=(1000, -50, 1320), material=\"heavy\", tags=[\"g\"])
joint(\"deck\", \"beam2\", kind=\"screw\", bearing=True)
"
    );
    let ([beam, beam2], joint) = told(&crated);
    assert_eq!((beam.0, beam2.0, joint), (vec![], vec![], vec![]));
    assert!(beam2.2 > 1.5, "{}", beam2.2);
    let ([beam, beam2], joint) = told(&one(&crated));
    assert_eq!(beam.0, [""; 0]);
    assert_eq!(beam2.0, [shared]);
    // What it is told of it alone would pass.
    assert!(beam2.1 == "not_verified" && beam2.2 < 0.5, "{beam2:?}");
    assert_eq!(joint, [shared]);
    // Nor does the post below it, which stands on the ground.
    let legged = one(&crated).replace(
        "at=(0, 1000, 0), grounded=True,",
        "at=(0, 1000, 0), grounded=True, tags=[\"f\"],",
    );
    let members = report(&legged).loads.members;
    let post = members.iter().find(|m| m.part == "a2").unwrap();
    assert_eq!(post.missing, [shared]);

    // A pallet held to the side of that beam by its tag fills no space between two.
    let ledged = one(&crated)
        .replace("carriers=[\"c\"]", "carriers=[\"c\"], fixed=[\"c2\"]")
        .replace(
            "(340, 200, 40), at=(1060, 950,",
            "(340, 50, 240), at=(1060, 950,",
        )
        .replace(
            "950, 1240), material=\"C24\", tags=[\"c2\"]",
            "950, 1040), material=\"C24\", tags=[\"c2\"]",
        )
        .replace(
            "(3000, 1200, 40), at=(0, -50,",
            "(1050, 1200, 40), at=(0, -50,",
        );
    let ([_, beam2], _) = told(&ledged);
    assert_eq!(beam2.0, [shared]);

    // Told all of a load by its end, a beam does not know it bends it in the middle.
    let along = format!(
        "{base}box(\"foot\", (20, 100, 40), at=(300, 0, 1200), material=\"C24\", tags=[\"c\"])
box(\"pallet\", (200, 100, 40), at=(1400, 0, 1200), material=\"C24\", tags=[\"c2\"])
box(\"tray\", (1300, 100, 40), at=(300, 0, 1240), material=\"C24\", tags=[\"c\"])
box(\"crate\", (1300, 100, 622), at=(300, 0, 1280), material=\"heavy\", tags=[\"g\"])
"
    );
    let ([beam, _], _) = told(&along);
    assert_eq!((beam.0, beam.1.as_str()), (vec![], "fail"), "{}", beam.2);
    let ([beam, _], _) = told(&one(&along));
    assert_eq!(beam.0, [shared.replace("26.70", "9.00")]);
    assert!(beam.1 == "not_verified" && beam.2 < 1.0, "{beam:?}");
    // It knows it where both stand on it side by side.
    let beside = along.replace("(20, 100, 40)", "(200, 50, 40)").replace(
        "(200, 100, 40), at=(1400, 0,",
        "(200, 50, 40), at=(300, 50,",
    );
    let ([beam, _], _) = told(&one(&beside));
    assert_eq!(beam.0, [""; 0]);

    // Insulation held between both beams under the deck takes none of it.
    let filled = one(&base).replace("carriers=[\"c\"]", "carriers=[\"c\"], fixed=[\"i\"]")
        + "box(\"insulation\", (3000, 900, 200), at=(0, 100, 1000), material=\"C24\", tags=[\"i\"])
box(\"deck\", (3000, 1200, 40), at=(0, -50, 1200), material=\"C24\", tags=[\"c\"])
box(\"crate\", (400, 1010, 200), at=(1000, 0, 1240), material=\"heavy\", tags=[\"g\"])
";
    let ([beam, beam2], _) = told(&filled);
    assert_eq!((beam.0, beam2.0), (vec![], vec![]));
}

/// Insulation declared `fixed` beside a joist is held there, also where its edge
/// rests on a carrier: the ceiling board it touches below takes none of it to the
/// other beam. Loose, it may as well lie on that board.
#[test]
fn insulation_fixed_beside_a_beam_does_not_stand_on_the_board_below_it() {
    let fixed =
        BEAM.replace(
            "only=[\"f\"]",
            "only=[\"f\"], carriers=[\"c\"], fixed=[\"i\", \"i2\"]",
        )
        .replace(
            "self_weight([\"f\"])",
            "self_weight([\"f\", \"i\", \"i2\"])",
        ) + "box(\"a2\", (100, 100, 1000), at=(0, 1000, 0), grounded=True, material=\"C24\")
box(\"b2\", (100, 100, 1000), at=(2900, 1000, 0), grounded=True, material=\"C24\")
box(\"beam2\", (3000, 100, 200), at=(0, 1000, 1000), material=\"C24\", tags=[\"f\"])
box(\"cleat\", (2800, 50, 12), at=(100, 100, 1000), material=\"C24\", tags=[\"c\"])
box(\"board\", (2800, 800, 12), at=(100, 200, 1000), material=\"C24\", tags=[\"i\"])
box(\"insulation\", (2800, 400, 100), at=(100, 100, 1012), material=\"C24\", tags=[\"i2\"])
";
    let loose = fixed.replace("fixed=[\"i\", \"i2\"]", "fixed=[\"i\"]");
    let told = |source: &str| {
        let members = report(source).loads.members;
        ["beam", "beam2"].map(|beam| {
            let load = members.iter().find(|m| m.part == beam).unwrap();
            load.missing.clone()
        })
    };
    assert_eq!(told(&fixed), [vec![], vec![]] as [Vec<String>; 2]);
    let [beam, beam2] = told(&loose);
    assert_eq!(beam, [""; 0]);
    let [reason] = &beam2[..] else {
        panic!("{beam2:?}")
    };
    assert!(
        reason.starts_with("insulation also stands on board, "),
        "{reason}"
    );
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

/// `(change, before, after)` of the issues of one kind.
fn told(changes: &ReportChanges, kind: &str) -> Vec<(ChangeKind, String, String)> {
    let text = |side: &Option<serde_json::Value>| {
        (side.as_ref()).map_or_else(String::new, |said| said.as_str().unwrap().to_owned())
    };
    (changes.issues.iter())
        .filter(|change| change.about == kind)
        .map(|change| (change.change, text(&change.before), text(&change.after)))
        .collect()
}

/// Review run 1802: the thin walls of a part were one issue with the value of
/// the thinnest, so an edit that thinned another one changed nothing.
#[test]
fn a_milder_thin_wall_that_an_edit_changes_is_told_with_both_values() {
    let plate = |holes: &[(&str, f64)]| {
        let holes: String = (holes.iter())
            .map(|(id, x)| {
                format!("hole(p, 'z+', at=({x}, 50), diameter=8, depth=10, id='{id}')\n")
            })
            .collect();
        format!("workshop(min_wall=4)\np = box('plate', (200, 100, 18), grounded=True)\n{holes}")
    };
    let kind = "wall_too_thin";
    // 1 mm beside a; 3, 2 and 5 mm beside b.
    let [mild, worse, clear] = [193.0, 194.0, 191.0].map(|x| plate(&[("a", 5.0), ("b", x)]));
    let walls: Vec<_> = (report(&mild).issues.into_iter())
        .filter(|issue| issue.kind == kind)
        .collect();
    assert_eq!(walls.len(), 2, "{walls:#?}");
    for (wall, start, x, value) in [
        (&walls[0], "a in plate: 1 mm", [0.0, 1.0], "value=1,"),
        (&walls[1], "b in plate: 3 mm", [197.0, 200.0], "value=3,"),
    ] {
        assert!(wall.message.starts_with(start), "{wall:#?}");
        let (low, high) = wall.where_mm.unwrap();
        assert_eq!([low[0], high[0]], x);
        assert!(wall.hint.contains(value), "{wall:#?}");
    }

    for (before, after, was, is) in [
        (&mild, &worse, "3 mm", "2 mm"),
        (&worse, &mild, "2 mm", "3 mm"),
    ] {
        let changes = between(before, after);
        let rows = told(&changes, kind);
        let [(change, old, new)] = rows.as_slice() else {
            panic!("{changes:#?}");
        };
        assert_eq!(*change, ChangeKind::Changed);
        assert!(old.starts_with(&format!("b in plate: {was}")), "{old}");
        assert!(new.starts_with(&format!("b in plate: {is}")), "{new}");
        assert_eq!(changes.incomplete, Vec::<&str>::new());
    }
    let rows = told(&between(&mild, &clear), kind);
    assert_eq!(rows.len(), 1, "{rows:#?}");
    assert_eq!(rows[0].0, ChangeKind::Removed);
    assert!(rows[0].1.starts_with("b in plate: 3 mm"), "{rows:#?}");
}

/// Review run 1803: of the thin walls beside one operation only the thinnest was
/// told. An edit that left another one said nothing of it, and once the first was
/// accepted the check passed.
#[test]
fn a_second_thin_wall_beside_one_operation_is_told_and_not_accepted_with_the_first() {
    let kind = "wall_too_thin";
    let accept = |id: &str, face: &str, value: f64| {
        format!(
            "accept_limit(p, '{id}', kind='{kind}', side='beside'{face}, value={value}, reason='meant')\n"
        )
    };
    // 1 mm to the left edge all along; 20, 1.5 and 3 mm to the right one.
    let pocket = |right: f64| {
        format!(
            "workshop(cutters=[(8, 20)], corner_radius=4, min_wall=4)\n\
             p = box('plate', (200, 100, 18), grounded=True)\n\
             pocket(p, 'z+', rect=(1, 30, {right}, 70), depth=10, id='win')\n"
        )
    };
    // 1 mm to the front edge of a strip; 5, 1.5 and 3 mm to the back one.
    let hole = |width: f64| {
        format!(
            "workshop(min_wall=4)\np = box('plate', (200, {width}, 18), grounded=True)\n\
             hole(p, 'z+', at=(50, 5), diameter=8, depth=10, id='win')\n"
        )
    };
    for ([clear, thin, mild], [meant, other]) in [
        ([180.0, 198.5, 197.0].map(pocket), ["x-", "x+"]),
        ([14.0, 10.5, 12.0].map(hole), ["y-", "y+"]),
    ] {
        let named = accept("win", &format!(", face='{meant}'"), 1.0);
        for accepted in ["", &accept("win", "", 1.0), &named] {
            let source = |machining: &str| format!("{machining}{accepted}");
            let after = report(&source(&thin));
            let walls: Vec<_> = (after.issues.iter())
                .filter(|issue| issue.kind == kind)
                .collect();
            assert_eq!(walls.len(), if accepted.is_empty() { 2 } else { 1 });
            let wall = (walls.iter())
                .find(|wall| wall.message.contains(&format!("to face {other};")))
                .unwrap_or_else(|| panic!("{walls:#?}"));
            assert!(wall.message.starts_with("win in plate: 1.5 mm"), "{wall:?}");
            assert!(
                wall.hint.contains(&format!("face=\"{other}\", value=1.5")),
                "{wall:?}"
            );
            assert_eq!(after.bom.limits_missed[kind].len(), walls.len());
            if let [one] = after.bom.limits_accepted.as_slice() {
                assert_eq!(one.measured_mm, 1.0);
                let face = one.accepted.face.as_ref().or(one.wall_to.as_ref());
                assert_eq!(face.map(String::as_str), Some(meant));
            } else {
                assert!(accepted.is_empty(), "{:?}", after.bom.limits_accepted);
            }
            for (before, after, change, was, is) in [
                (&clear, &thin, ChangeKind::Added, "", "1.5 mm"),
                (&thin, &mild, ChangeKind::Changed, "1.5 mm", "3 mm"),
                (&mild, &thin, ChangeKind::Changed, "3 mm", "1.5 mm"),
                (&thin, &clear, ChangeKind::Removed, "1.5 mm", ""),
            ] {
                let changes = between(&source(before), &source(after));
                let rows = told(&changes, kind);
                let [(told, old, new)] = rows.as_slice() else {
                    panic!("{accepted}: {changes:#?}");
                };
                assert_eq!(*told, change);
                assert!(old.contains(was) && new.contains(is), "{rows:#?}");
                assert_eq!(changes.incomplete, Vec::<&str>::new());
            }
        }
        // Both are meant.
        let both = format!(
            "{thin}{named}{}",
            accept("win", &format!(", face='{other}'"), 1.5)
        );
        let bom = report(&both).bom;
        assert!(bom.limits_missed.is_empty(), "{:?}", bom.limits_missed);
        assert_eq!(bom.limits_accepted.len(), 2);
    }
}

/// Review run 1805: the thin walls between the sides of one outline or cut were
/// one issue too, and `face='itself'` accepted all of them.
#[test]
fn a_second_thin_wall_between_the_sides_of_one_profile_is_told_and_not_accepted_with_the_first() {
    let kind = "wall_too_thin";
    let shop = "workshop(drills=[(5,40)], cutters=[(8,40)], corner_radius=4, min_wall=4)\n";
    // A tongue of 2 mm at the left end and one of `wide` at the right.
    let outline = |wide: f64| {
        let (r, l) = (200.0 - wide, 190.0 - wide);
        format!(
            "{shop}p = extrude('plate', profile=[(0,0),(200,0),(200,100),({r},100),({r},20),({l},20),\
             ({l},100),(12,100),(12,20),(2,20),(2,100),(0,100)], distance=18, grounded=True)\n"
        )
    };
    // The same between the sides of a cut.
    let cut = |wide: f64| {
        let r = 100.0 + wide;
        format!(
            "{shop}p = box('plate', (200, 100, 18), grounded=True)\n\
             cut(p, profile=[(20,20),(140,20),(140,80),({r},80),({r},30),(100,30),(100,80),(50,80),\
             (50,30),(48,30),(48,80),(20,80)], depth=9, name='u')\n"
        )
    };
    for ([clear, mild, thin], name, meant, other, x) in [
        (
            [10.0, 3.0, 2.5].map(outline),
            "own outline",
            "segment10 and segment12",
            "segment2 and segment4",
            [197.0, 200.0],
        ),
        (
            [10.0, 3.0, 2.5].map(cut),
            "u",
            "segment8 and segment10",
            "segment4 and segment6",
            [100.0, 103.0],
        ),
    ] {
        let accept = |face: &str, value: f64| {
            format!(
                "accept_limit(p, '{name}', kind='{kind}', side='beside'{face}, value={value}, reason='meant')\n"
            )
        };
        let named = accept(&format!(", face='{meant}'"), 2.0);
        for accepted in ["", &accept("", 2.0), &named] {
            let source = |shape: &str| format!("{shape}{accepted}");
            let after = report(&source(&mild));
            let walls: Vec<_> = (after.issues.iter())
                .filter(|issue| issue.kind == kind)
                .collect();
            assert_eq!(
                walls.len(),
                if accepted.is_empty() { 2 } else { 1 },
                "{walls:#?}"
            );
            let wall = (walls.iter())
                .find(|wall| wall.message.contains(&format!("its sides {other};")))
                .unwrap_or_else(|| panic!("{walls:#?}"));
            let start = format!("{name} in plate: 3 mm");
            assert!(wall.message.starts_with(&start), "{wall:?}");
            let (low, high) = wall.where_mm.unwrap();
            assert_eq!([low[0], high[0]], x);
            assert!(
                wall.hint.contains(&format!("face=\"{other}\", value=3")),
                "{wall:?}"
            );
            assert_eq!(after.bom.limits_missed[kind].len(), walls.len());
            if let [one] = after.bom.limits_accepted.as_slice() {
                assert_eq!(one.measured_mm, 2.0);
                let face = one.accepted.face.as_ref().or(one.wall_to.as_ref());
                assert_eq!(face.map(String::as_str), Some(meant));
            } else {
                assert!(accepted.is_empty(), "{:?}", after.bom.limits_accepted);
            }
            for (before, after, change, was, is) in [
                (&clear, &mild, ChangeKind::Added, "", "3 mm"),
                (&mild, &thin, ChangeKind::Changed, "3 mm", "2.5 mm"),
                (&thin, &mild, ChangeKind::Changed, "2.5 mm", "3 mm"),
                (&mild, &clear, ChangeKind::Removed, "3 mm", ""),
            ] {
                let changes = between(&source(before), &source(after));
                let rows = told(&changes, kind);
                let [(told, old, new)] = rows.as_slice() else {
                    panic!("{accepted}: {changes:#?}");
                };
                assert_eq!(*told, change);
                assert!(old.contains(was) && new.contains(is), "{rows:#?}");
                assert_eq!(changes.incomplete, Vec::<&str>::new());
            }
        }
        // Both are meant.
        let both = format!("{mild}{named}{}", accept(&format!(", face='{other}'"), 3.0));
        let bom = report(&both).bom;
        assert!(bom.limits_missed.is_empty(), "{:?}", bom.limits_missed);
        assert_eq!(bom.limits_accepted.len(), 2);
    }
}

/// Review run 1807: so were the thin walls between the same two operations: a
/// cut and a pocket or a hole between its legs, or a pocket and the two edges of
/// one chamfer.
#[test]
fn a_second_thin_wall_between_two_operations_is_told_and_not_accepted_with_the_first() {
    let kind = "wall_too_thin";
    let plate = "workshop(cutters=[(8,40)], corner_radius=4, min_wall=4)\n\
                 p = box('plate', (200, 100, 18), grounded=True)\n";
    let legs = format!(
        "{plate}cut(p, profile=[(20,20),(100,20),(100,80),(80,80),(80,40),(40,40),(40,80),(20,80)], \
         depth=9, name='u')\n"
    );
    // 2 mm to the left leg all along; 10, 3 and 2.5 mm to the right one.
    let pocket = |wide: f64| {
        let right = 80.0 - wide;
        format!("{legs}pocket(p, 'z+', rect=(42, 50, {right}, 80), depth=9, id='b')\n")
    };
    // The same from the back, 1 mm deeper than the cut's floor.
    let behind = |wide: f64| {
        pocket(wide)
            .replace("'z+'", "'z-'")
            .replace("depth=9, id", "depth=10, id")
    };
    // To the bevels at both ends.
    let bevel = |wide: f64| {
        let right = 197.0 - wide;
        format!(
            "{plate}chamfer(p, edges=[['z+','x-'],['z+','x+']], distance=3, name='ends')\n\
             pocket(p, 'z+', rect=(5, 30, {right}, 70), depth=9, id='b')\n"
        )
    };
    let walls = [10.0, 3.0, 2.5];
    let [left, right] = ["b.u_min and u.segment6", "b.u_max and u.segment4"];
    for ([clear, mild, thin], other, [meant, second], x) in [
        (walls.map(pocket), "u", [left, right], [77.0, 80.0]),
        (walls.map(behind), "u", [left, right], [77.0, 80.0]),
        (
            walls.map(bevel),
            "ends",
            ["b.u_min and ends.z+/x-", "b.u_max and ends.z+/x+"],
            [194.0, 197.0],
        ),
    ] {
        let accept = |face: &str, value: f64| {
            format!(
                "accept_limit(p, ['b', '{other}'], kind='{kind}'{face}, value={value}, reason='meant')\n"
            )
        };
        let named = accept(&format!(", face='{meant}'"), 2.0);
        for accepted in ["", &accept("", 2.0), &named] {
            let source = |shape: &str| format!("{shape}{accepted}");
            let after = report(&source(&mild));
            let walls: Vec<_> = (after.issues.iter())
                .filter(|issue| issue.kind == kind)
                .collect();
            assert_eq!(
                walls.len(),
                if accepted.is_empty() { 2 } else { 1 },
                "{walls:#?}"
            );
            let wall = (walls.iter())
                .find(|wall| wall.message.contains(&format!("at {second};")))
                .unwrap_or_else(|| panic!("{walls:#?}"));
            let start = format!("b and {other} in plate: 3 mm");
            assert!(wall.message.starts_with(&start), "{wall:?}");
            let (low, high) = wall.where_mm.unwrap();
            assert_eq!([low[0], high[0]], x);
            assert!(
                wall.hint.contains(&format!("face=\"{second}\", value=3")),
                "{wall:?}"
            );
            assert_eq!(after.bom.limits_missed[kind].len(), walls.len());
            if let [one] = after.bom.limits_accepted.as_slice() {
                assert_eq!(one.measured_mm, 2.0);
                let face = one.accepted.face.as_ref().or(one.wall_to.as_ref());
                assert_eq!(face.map(String::as_str), Some(meant));
            } else {
                assert!(accepted.is_empty(), "{:?}", after.bom.limits_accepted);
            }
            for (before, after, change, was, is) in [
                (&clear, &mild, ChangeKind::Added, "", "3 mm"),
                (&mild, &thin, ChangeKind::Changed, "3 mm", "2.5 mm"),
                (&thin, &mild, ChangeKind::Changed, "2.5 mm", "3 mm"),
                (&mild, &clear, ChangeKind::Removed, "3 mm", ""),
            ] {
                let changes = between(&source(before), &source(after));
                let rows = told(&changes, kind);
                let [(told, old, new)] = rows.as_slice() else {
                    panic!("{accepted}: {changes:#?}");
                };
                assert_eq!(*told, change);
                assert!(old.contains(was) && new.contains(is), "{rows:#?}");
                assert_eq!(changes.incomplete, Vec::<&str>::new());
            }
        }
        // Both are meant.
        let both = format!(
            "{mild}{named}{}",
            accept(&format!(", face='{second}'"), 3.0)
        );
        let bom = report(&both).bom;
        assert!(bom.limits_missed.is_empty(), "{:?}", bom.limits_missed);
        assert_eq!(bom.limits_accepted.len(), 2);
    }
}

/// Review run 1808: a wall an edit thinned to the thickness of the one round the
/// corner was told as put right, and accepted with that one.
#[test]
fn a_wall_as_thin_as_the_one_round_the_corner_is_told_and_not_accepted_with_it() {
    let kind = "wall_too_thin";
    let shop = "workshop(cutters=[(8,40)], corner_radius=4, min_wall=4)\n";
    let plate = format!("{shop}p = box('plate', (200, 100, 18), grounded=True)\n");
    let legs = format!(
        "{plate}cut(p, profile=[(20,20),(100,20),(100,80),(80,80),(80,40),(40,40),(40,80),(20,80)], \
         depth=9, name='u')\n"
    );
    let pocket =
        |on: &str, rect: &str| format!("{on}pocket(p, 'z+', rect=({rect}), depth=9, id='b')\n");
    let hole =
        |y: u32| format!("{legs}hole(p, 'z+', at=(47, {y}), diameter=10, depth=9, id='h')\n");
    let channel = |under: u32| {
        format!(
            "{shop}p = extrude('plate', profile=[(0,0),(60,0),(60,60),(40,60),(40,{under}),(2,{under}),\
             (2,60),(0,60)], distance=18, grounded=True)\n"
        )
    };
    // Round a rounded corner, and across one cut off at 45 degrees.
    let corner = |outline: &str, recess: &str| {
        format!(
            "{shop}p = extrude('plate', profile={outline}, distance=18, grounded=True)\n\
             cut(p, profile={recess}, depth=9, name='b')\n"
        )
    };
    let round = |y: u32| {
        corner(
            "round_corners([(0,0),(200,0),(200,100),(0,100)], 6)",
            &format!("round_corners([(2,{y}),(60,{y}),(60,60),(2,60)], 4)"),
        )
    };
    let slanted = |y: u32| {
        corner(
            "[(12,0),(200,0),(200,100),(0,100),(0,12)]",
            &format!("[(13,{y}),(60,{y}),(60,60),(2,60),(2,13)]"),
        )
    };
    let bevel = |y: u32| {
        format!(
            "{plate}chamfer(p, edges=[['z+','x-'],['z+','y-']], distance=3, name='ends')\n{}",
            pocket("", &format!("5, {y}, 100, 70"))
        )
    };
    // `<thickness> <where>` of a wall as its warning says it.
    let brief = |message: &str| {
        let Some((_, said)) = message.split_once(": ") else {
            return String::new();
        };
        let (wall, rest) = said.split_once(" mm of material is left ").unwrap();
        let place = rest.split_once(';').unwrap().0;
        let place = ["them, at ", "to face ", "its sides "]
            .iter()
            .find_map(|before| place.split_once(before))
            .unwrap()
            .1;
        format!("{wall} {place}")
    };
    let mut failed = Vec::new();
    for (before, after, operations, meant, others) in [
        (
            pocket(&legs, "42, 43, 77.5, 80"),
            pocket(&legs, "42, 42, 78, 80"),
            "['b', 'u']",
            "b.u_min and u.segment6",
            vec![
                ("2.5", "2", "b.u_max and u.segment4"),
                ("3", "2", "b.v_min and u.segment5"),
            ],
        ),
        (
            hole(48),
            hole(47),
            "['h', 'u']",
            "u.segment6",
            vec![("3", "2", "u.segment5")],
        ),
        (
            channel(3),
            channel(2),
            "'own outline', side='beside'",
            "segment6 and segment8",
            vec![("3", "2", "segment1 and segment5")],
        ),
        (
            pocket(&plate, "2, 3, 60, 60"),
            pocket(&plate, "2, 2, 60, 60"),
            "'b', side='beside'",
            "x-",
            vec![("3", "2", "y-")],
        ),
        (
            bevel(6),
            bevel(5),
            "['b', 'ends']",
            "b.u_min and ends.z+/x-",
            vec![("3", "2", "b.v_min and ends.z+/y-")],
        ),
        (
            round(3),
            round(2),
            "'b', side='beside'",
            "segment4",
            vec![("3", "2", "segment1")],
        ),
        (
            slanted(3),
            slanted(2),
            "'b', side='beside'",
            "segment4",
            vec![("3", "2", "segment1"), ("2.121", "2.121", "segment5")],
        ),
    ] {
        let accept = format!(
            "accept_limit(p, {operations}, kind='{kind}', face='{meant}', value=2, reason='meant')\n"
        );
        for accept in ["", &accept] {
            let [before, after] = [&before, &after].map(|source| format!("{source}{accept}"));
            let now = report(&after);
            let mut walls: Vec<String> = (now.issues.iter())
                .filter(|issue| issue.kind == kind)
                .map(|issue| brief(&issue.message))
                .collect();
            walls.sort();
            let missed = now.bom.limits_missed.get(kind).map_or(0, Vec::len);
            let rows = |from: &str, to: &str| {
                let mut rows: Vec<_> = (told(&between(from, to), kind).into_iter())
                    .map(|(change, was, is)| (format!("{change:?}"), brief(&was), brief(&is)))
                    .collect();
                rows.sort();
                rows
            };
            let observed = (walls, missed, rows(&before, &after), rows(&after, &before));
            let mut walls: Vec<String> = (others.iter())
                .map(|(_, is, place)| format!("{is} {place}"))
                .collect();
            if accept.is_empty() {
                walls.push(format!("2 {meant}"));
            }
            walls.sort();
            let changed = |back: bool| {
                let mut rows: Vec<_> = (others.iter())
                    .filter(|(was, is, _)| was != is)
                    .map(|(was, is, place)| [was, is].map(|wall| format!("{wall} {place}")))
                    .map(|[was, is]| if back { (is, was) } else { (was, is) })
                    .map(|(was, is)| ("Changed".to_owned(), was, is))
                    .collect();
                rows.sort();
                rows
            };
            let expected = (walls.clone(), walls.len(), changed(false), changed(true));
            if observed != expected {
                failed.push((accept.to_owned(), observed, expected));
            }
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}

/// What became of one hole's wall is not told as what became of another's.
#[test]
fn a_wall_put_right_is_not_paired_with_one_that_got_worse() {
    let source = |shop: &str, name: &str, holes: [(f64, f64); 2]| {
        let [a, b] = holes.map(|(x, depth)| format!("at=({x}, 50), diameter=8, depth={depth}"));
        format!("{shop}p = {name}\nhole(p, 'z+', {a}, id='a')\nhole(p, 'z+', {b}, id='b')\n")
    };
    let plate = "box('plate', (200, 100, 18), grounded=True)";
    let board = "continue_part(box('board', (200, 100, 18), grounded=True), was='plate')";
    let shop = "workshop(min_wall=4)\n";
    let drills = "workshop(drills=[(8, 12)])\n";
    for (kind, shop, before, after) in [
        (
            "wall_too_thin",
            shop,
            [(5.0, 10.0), (193.0, 10.0)],
            [(20.0, 10.0), (194.0, 10.0)],
        ),
        (
            "hole_wall_too_thin",
            "",
            [(50.0, 16.0), (90.0, 15.5)],
            [(50.0, 10.0), (90.0, 16.5)],
        ),
        // Like holes are one warning, these two are not alike.
        (
            "tool_too_short",
            drills,
            [(50.0, 14.0), (90.0, 13.0)],
            [(50.0, 10.0), (90.0, 15.0)],
        ),
    ] {
        for name in [plate, board] {
            let (evaluated, after) =
                run("changes.star", &source(shop, name, after), &BTreeMap::new()).unwrap();
            let renames = renamed_by(Renames::new(), &evaluated.model);
            let before = report(&source(shop, plate, before));
            let changes = ReportChanges::between(&before, &renames, &after);
            let rows = told(&changes, kind);
            assert_eq!(rows.len(), 2, "{rows:#?}");
            for (change, old, new) in &rows {
                let about = |text: &str, id: &str| {
                    text.starts_with(&format!("{id} in "))
                        || text.starts_with(&format!("hole {id} "))
                };
                match change {
                    ChangeKind::Changed => assert!(about(old, "b") && about(new, "b"), "{rows:#?}"),
                    ChangeKind::Removed => assert!(about(old, "a"), "{rows:#?}"),
                    _ => panic!("{rows:#?}"),
                }
            }
        }
    }
}

/// The open check of a part's holes names no single one, and stands for each.
#[test]
fn a_thin_wall_behind_a_hole_the_other_report_left_open_is_not_blamed_on_the_edit() {
    let source = |shaped: &str| {
        format!(
            "p = box('plate', (200, 100, 18), grounded=True)\npocket(p, 'z-', rect=(30, 30, 70, 70), depth=4)\n{shaped}hole(p, 'z+', at=(50, 50), diameter=8, depth=12, id='a')\n"
        )
    };
    let (open, settled) = (source("shell(p, thickness=5, open=['z-'])\n"), source(""));
    for (before, after) in [(&open, &settled), (&settled, &open)] {
        let changes = between(before, after);
        let rows = told(&changes, "hole_wall_too_thin");
        assert_eq!(rows.len(), 1, "{changes:#?}");
        assert_eq!(rows[0].0, ChangeKind::NotComparable, "{rows:#?}");
        assert!(!rows[0].1.is_empty() && !rows[0].2.is_empty(), "{rows:#?}");
        assert_eq!(told(&changes, "hole_unverified"), []);
    }
}

/// Review run 1912: a finding of the workshop's checks read as put right by an
/// edit after which the check could not be made, and as brought by the way back.
#[test]
fn a_workshop_finding_only_one_report_could_check_is_neither_repaired_nor_spoiled() {
    use ChangeKind::{Added, NotComparable, Removed};
    const PLATE: &str = "p = box('plate', (200, 100, 18), grounded=True)\n";
    const SEAT: &str =
        "subtract(p, box('t', (20, 20, 10), at=(160, 40, 9), tool=True), name='seat')\n";
    let program = |shop: &str, machining: &str| format!("{shop}\n{PLATE}{machining}\n");
    let pocket = |rect: &str| format!("pocket(p, 'z+', rect=({rect}), depth=10, id='win')\n");
    let hole = |diameter: u32, depth: u32| {
        format!("hole(p, 'z+', at=(50, 50), diameter={diameter}, depth={depth}, id='h')\n")
    };
    let seated = |machining: &str| format!("{machining}{SEAT}");
    let walls = "workshop(cutters=[(8, 20)], corner_radius=4, min_wall=4)";
    let unlimited = "workshop(cutters=[(8, 20)], corner_radius=4)";
    let corners = "workshop(cutters=[(20, 20)], corner_radius=1)";
    let short = "workshop(cutters=[(8, 5)], corner_radius=4)";
    let drills = "workshop(drills=[(8, 12)])";
    let (thin, clear, slot) = (
        pocket("1, 30, 110, 70"),
        pocket("20, 30, 110, 70"),
        pocket("20, 30, 110, 36"),
    );
    let through = "hole(p, 'z+', at=(50, 50), diameter=8, depth=18, through=True, id='h')\n";
    let mut failed = Vec::new();
    for (what, kind, before, after, change) in [
        (
            "wall, seat",
            "wall_too_thin",
            program(walls, &thin),
            program(walls, &seated(&thin)),
            NotComparable,
        ),
        (
            "wall, no limit",
            "wall_too_thin",
            program(walls, &thin),
            program(unlimited, &thin),
            NotComparable,
        ),
        (
            "wall, no workshop",
            "wall_too_thin",
            program(walls, &thin),
            program("", &thin),
            NotComparable,
        ),
        (
            "wall, moved",
            "wall_too_thin",
            program(walls, &thin),
            program(walls, &clear),
            Removed,
        ),
        (
            "wall, no pocket",
            "wall_too_thin",
            program(walls, &thin),
            program(walls, ""),
            Removed,
        ),
        (
            "corner, seat",
            "inner_corner_too_tight",
            program(corners, &clear),
            program(corners, &seated(&clear)),
            NotComparable,
        ),
        (
            "corner, cutter",
            "inner_corner_too_tight",
            program(corners, &clear),
            program("workshop(cutters=[(2, 20)], corner_radius=1)", &clear),
            Removed,
        ),
        (
            "slot, seat",
            "cutter_too_wide",
            program(unlimited, &slot),
            program(unlimited, &seated(&slot)),
            NotComparable,
        ),
        (
            "slot, no cutters",
            "cutter_too_wide",
            program(unlimited, &slot),
            program(drills, &slot),
            NotComparable,
        ),
        (
            "slot, wider",
            "cutter_too_wide",
            program(unlimited, &slot),
            program(unlimited, &clear),
            Removed,
        ),
        (
            "reach, seat",
            "tool_too_short",
            program(short, &clear),
            program(short, &seated(&clear)),
            NotComparable,
        ),
        (
            "reach, longer",
            "tool_too_short",
            program(short, &clear),
            program(unlimited, &clear),
            Removed,
        ),
        (
            "drill, seat and diameter",
            "drill_missing",
            program(drills, &hole(7, 10)),
            program(drills, &seated(&hole(8, 10))),
            Removed,
        ),
        (
            "drill, no drills",
            "drill_missing",
            program(drills, &hole(7, 10)),
            program(unlimited, &hole(7, 10)),
            NotComparable,
        ),
        (
            "bore, shell",
            "tool_too_short",
            program(drills, through),
            program(
                drills,
                &format!("{through}shell(p, thickness=5, open=['z-'])\n"),
            ),
            NotComparable,
        ),
        (
            "bore, seat and depth",
            "tool_too_short",
            program(drills, &hole(8, 15)),
            program(drills, &seated(&hole(8, 10))),
            Removed,
        ),
    ] {
        let back = if change == Removed { Added } else { change };
        for (way, from, to, change) in [
            ("on", &before, &after, change),
            ("back", &after, &before, back),
        ] {
            let rows = told(&between(from, to), kind);
            let right = matches!(rows.as_slice(), [(told, was, is)]
                if *told == change && (change != NotComparable
                    || was.starts_with("not checked: ") != is.starts_with("not checked: ")));
            if !right {
                failed.push((what, way, rows));
            }
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");

    // Of a part the edit also renamed.
    let after = program(walls, &seated(&thin)).replace(
        "box('plate', (200, 100, 18), grounded=True)",
        "continue_part(box('board', (200, 100, 18), grounded=True), was='plate')",
    );
    let (evaluated, after) = run("changes.star", &after, &BTreeMap::new()).unwrap();
    let renames = renamed_by(Renames::new(), &evaluated.model);
    let before = report(&program(walls, &thin));
    let rows = told(
        &ReportChanges::between(&before, &renames, &after),
        "wall_too_thin",
    );
    assert_eq!(rows.len(), 1, "{rows:#?}");
    assert_eq!(rows[0].0, NotComparable, "{rows:#?}");
    assert!(rows[0].2.contains("a boolean"), "{rows:#?}");
}

/// Review run 1914: a corner no cutter reaches along, one whose finish is not
/// worked out and one of a pocket no cutter gets into are not judged either.
#[test]
fn an_inner_corner_only_one_report_judged_is_neither_repaired_nor_spoiled() {
    use ChangeKind::{Added, Changed, NotComparable, Removed};
    const KIND: &str = "inner_corner_too_tight";
    const PLATE: &str = "p = box('plate', (200, 100, 18), grounded=True)\n";
    let shop = "workshop(drills=[(5, 40)], cutters=[(8, 40)], min_wall=4)\n";
    let body = |profile: &str, length: u32| {
        format!("p = extrude('plate', profile=[{profile}], distance={length}, grounded=True)\n")
    };
    let ell = |length: u32| {
        let drawn = body(
            "['a',(0,0),(200,0)],['b',(200,0),(200,40)],['c',(200,40),(60,40)],['d',(60,40),(60,100)],['e',(60,100),(0,100)],['f',(0,100),(0,0)]",
            length,
        );
        format!("{shop}{drawn}")
    };
    let fillet = |edge: &str| format!("fillet(p, edges=[[{edge}]], radius=4, name='inner')\n");
    let finished = |edge: &str| format!("{}{}", ell(18), fillet(edge));
    // Two inner corners, then only the one whose finish is not worked out.
    let right = "['a',(0,0),(200,0)],['b',(200,0),(200,40)],['c',(200,40),(140,40)],['d',(140,40),(140,100)]";
    let tee = format!(
        "{right},['e',(140,100),(60,100)],['f',(60,100),(60,40)],['g',(60,40),(0,40)],['h',(0,40),(0,0)]"
    );
    let half = format!("{right},['e',(140,100),(0,100)],['h',(0,100),(0,0)]");
    let [tee, half] =
        [tee, half].map(|profile| format!("{shop}{}{}", body(&profile, 18), fillet("'c#1','d'")));
    let window = format!(
        "{PLATE}cut(p, profile=[['a',(50,20),(110,20)],['b',(110,20),(110,60)],['c',(110,60),(50,60)],['d',(50,60),(50,20)]], through=True, name='win')\n"
    );
    let pocket = |cutter: &str, rect: &str, depth: u32| {
        format!(
            "workshop(cutters=[{cutter}], corner_radius=1)\n{PLATE}pocket(p, 'z+', rect=({rect}), depth={depth}, id='win')\n"
        )
    };
    let (wide, narrow) = ("20, 30, 110, 70", "20, 30, 110, 40");
    let mut failed = Vec::new();
    for (what, before, after, change) in [
        ("too long", ell(18), ell(900), NotComparable),
        ("longer", ell(18), ell(30), Changed),
        ("piece", ell(18), finished("'c#1','d'"), NotComparable),
        ("rounded", ell(18), finished("'c','d'"), Removed),
        ("same piece", tee, half, Removed),
        (
            "piece of a cut",
            format!("{shop}{window}"),
            format!("{shop}{window}{}", fillet("'win.a#1','win.b'")),
            NotComparable,
        ),
        (
            "one of a cut",
            format!("{shop}{window}"),
            format!("{shop}{window}{}", fillet("'win.a','win.b'")),
            Changed,
        ),
        (
            "too narrow",
            pocket("(20, 20)", wide, 10),
            pocket("(20, 20)", narrow, 10),
            NotComparable,
        ),
        (
            "too deep",
            pocket("(20, 12)", wide, 10),
            pocket("(20, 12)", wide, 15),
            NotComparable,
        ),
    ] {
        let back = if change == Removed { Added } else { change };
        for (way, from, to, change) in [
            ("on", &before, &after, change),
            ("back", &after, &before, back),
        ] {
            let rows = told(&between(from, to), KIND);
            let right = matches!(rows.as_slice(), [(told, was, is)]
                if *told == change && (change != NotComparable
                    || was.contains("not checked: ") != is.contains("not checked: ")));
            if !right {
                failed.push((what, way, rows));
            }
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}

/// Review run 1932: a limit eased below what is there, or a miss of it stated as
/// meant, read as machining put right.
#[test]
fn an_eased_or_accepted_limit_does_not_read_as_machining_put_right() {
    use ChangeKind::{Added, NotComparable, Removed};
    const CLIP: &str = "clip = extrude('clip', profile=[(-20, -10), (20, -10), (20, 0), (1, 0), (1, 10.6), (0, 10.6), (0, 0), (-20, 0)], distance=8, material='PC-FR', grounded=True)\n";
    let plate = |shop: &str, machining: &str| {
        format!("workshop({shop})\np = box('plate', (200, 100, 18), grounded=True)\n{machining}\n")
    };
    let shop = |radius: &str, wall: &str| {
        format!("cutters=[(8, 20)], corner_radius={radius}, min_wall={wall}")
    };
    let pocket =
        |left: u32| format!("pocket(p, 'z+', rect=({left}, 30, 110, 70), depth=10, id='win')");
    let blind =
        |depth: f64| format!("hole(p, 'z+', at=(50, 50), diameter=8, depth={depth}, id='h')");
    let opposed = "hole(p, 'z+', at=(50, 50), diameter=8, depth=7, id='a')\nhole(p, 'z-', at=(50, 50), diameter=8, depth=7.5, id='b')";
    let window = "cut(p, profile=[['a',(50,20),(110,20)],['b',(110,20),(110,60)],['c',(110,60),(50,60)],['d',(50,60),(50,20)]], through=True, name='win')";
    let accepted = |machining: &str, of: &str| {
        format!("{machining}\naccept_limit(p, {of}, reason='meant so')")
    };
    let tongue = |deflection: f64, repeated: &str| {
        format!(
            "{CLIP}snap_fit('lid', clip, root=(0, 0, 4), tip=(0, 9.6, 4), bend=(1, 0, 0), deflection={deflection}, layers=(0, 1, 0), repeated={repeated})\n"
        )
    };
    let (thin, clear) = (pocket(1), pocket(20));
    let kept = plate(&shop("4", "4"), &thin);
    let mut failed = Vec::new();
    for (what, kind, before, after, change, says) in [
        (
            "wall, eased",
            "wall_too_thin",
            kept.clone(),
            plate(&shop("4", "0.5"), &thin),
            NotComparable,
            &["0.5 mm, not 4 mm"][..],
        ),
        (
            "wall, accepted",
            "wall_too_thin",
            kept.clone(),
            plate(
                &shop("4", "4"),
                &accepted(&thin, "'win', kind='wall_too_thin', side='beside', value=1"),
            ),
            NotComparable,
            &["accept_limit()", "1 mm", "4 mm", "meant so"],
        ),
        (
            "wall, moved",
            "wall_too_thin",
            kept.clone(),
            plate(&shop("4", "4"), &clear),
            Removed,
            &[],
        ),
        (
            "wall, moved and asked for more",
            "wall_too_thin",
            kept,
            plate(&shop("4", "5"), &clear),
            Removed,
            &[],
        ),
        (
            "behind a hole, eased",
            "hole_wall_too_thin",
            plate("min_wall=4", &blind(14.5)),
            plate("min_wall=3", &blind(14.5)),
            NotComparable,
            &["3 mm, not 4 mm"],
        ),
        (
            "behind a hole, no limit",
            "hole_wall_too_thin",
            plate("min_wall=4", &blind(14.5)),
            plate("drills=[(8, 40)]", &blind(14.5)),
            NotComparable,
            &["3 mm, not 4 mm"],
        ),
        (
            "behind a hole, accepted",
            "hole_wall_too_thin",
            plate("min_wall=4", &blind(14.5)),
            plate(
                "min_wall=4",
                &accepted(&blind(14.5), "'h', kind='hole_wall_too_thin', value=3.5"),
            ),
            NotComparable,
            &["accept_limit()", "3.5 mm", "4 mm"],
        ),
        (
            "behind a hole, shallower",
            "hole_wall_too_thin",
            plate("min_wall=4", &blind(14.5)),
            plate("min_wall=4", &blind(10.0)),
            Removed,
            &[],
        ),
        (
            "opposed holes, eased",
            "opposing_holes_wall_too_thin",
            plate("min_wall=4", opposed),
            plate("min_wall=3", opposed),
            NotComparable,
            &["3 mm, not 4 mm"],
        ),
        (
            "corner, eased",
            "inner_corner_too_tight",
            plate(&shop("1", "4"), &clear),
            plate(&shop("4", "4"), &clear),
            NotComparable,
            &["4 mm", "not 1 mm"],
        ),
        // Whether the fillet rounds the corner is not worked out, nor does it matter.
        (
            "corner, eased beside a finish",
            "inner_corner_too_tight",
            plate("cutters=[(8, 40)]", window),
            plate(
                "cutters=[(8, 40)], corner_radius=4",
                &format!(
                    "{window}\nfillet(p, edges=[['win.a#1', 'win.b']], radius=4, name='inner')"
                ),
            ),
            NotComparable,
            &["4 mm", "not 0 mm"],
        ),
        (
            "corner, accepted",
            "inner_corner_too_tight",
            plate(&shop("1", "4"), &clear),
            plate(
                &shop("1", "4"),
                &accepted(&clear, "'win', kind='inner_corner_too_tight', value=4"),
            ),
            NotComparable,
            &["accept_limit()", "4 mm", "1 mm"],
        ),
        (
            "corner, narrower cutter",
            "inner_corner_too_tight",
            plate(&shop("1", "4"), &clear),
            plate("cutters=[(2, 20)], corner_radius=1, min_wall=4", &clear),
            Removed,
            &[],
        ),
        (
            "drill, accepted",
            "drill_missing",
            plate("drills=[(5, 40)]", &blind(10.0)),
            plate(
                "drills=[(5, 40)]",
                &accepted(&blind(10.0), "'h', kind='drill_missing', value=8"),
            ),
            NotComparable,
            &["accept_limit()", "8 mm"],
        ),
        (
            "drill, declared",
            "drill_missing",
            plate("drills=[(5, 40)]", &blind(10.0)),
            plate("drills=[(5, 40), (8, 40)]", &blind(10.0)),
            Removed,
            &[],
        ),
        (
            "tongue, for one use",
            "snap_fit_failed",
            tongue(0.3, "True"),
            tongue(0.3, "False"),
            NotComparable,
            &["repeated"],
        ),
        (
            "tongue, bent less",
            "snap_fit_failed",
            tongue(0.3, "True"),
            tongue(0.1, "True"),
            Removed,
            &[],
        ),
    ] {
        // The way back asks for more, and brings what then fails.
        for (way, from, to, change, says) in [
            ("on", &before, &after, change, says),
            ("back", &after, &before, Added, &[][..]),
        ] {
            let rows = told(&between(from, to), kind);
            let right = matches!(rows.as_slice(), [(told, was, is)]
                if *told == change
                    && was.is_empty() == (change == Added)
                    && is.is_empty() == (change == Removed)
                    && says.iter().all(|says| is.contains(says)));
            if !right {
                failed.push((what, way, rows));
            }
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}

/// Review run 1918: how deep a tool reaches is not judged where none fits.
#[test]
fn a_reach_only_one_report_judged_is_neither_repaired_nor_spoiled() {
    use ChangeKind::{Added, NotComparable, Removed};
    let plate = |machining: &str| {
        format!(
            "workshop(drills=[(8, 12)], cutters=[(20, 12)], corner_radius=10)\np = box('plate', (200, 100, 18), grounded=True)\n{machining}\n"
        )
    };
    let pocket = |rect: &str, depth: u32| {
        plate(&format!(
            "pocket(p, 'z+', rect=({rect}), depth={depth}, id='win')"
        ))
    };
    let hole = |diameter: u32, depth: u32| {
        plate(&format!(
            "hole(p, 'z+', at=(50, 50), diameter={diameter}, depth={depth}, id='h')"
        ))
    };
    let (wide, narrow) = ("20, 30, 110, 70", "20, 30, 110, 40");
    let mut failed = Vec::new();
    for (what, before, after, change) in [
        (
            "narrowed",
            pocket(wide, 15),
            pocket(narrow, 15),
            NotComparable,
        ),
        ("shallower", pocket(wide, 15), pocket(wide, 10), Removed),
        ("no drill", hole(8, 15), hole(7, 15), NotComparable),
        ("drilled shallower", hole(8, 15), hole(8, 10), Removed),
    ] {
        let back = if change == Removed { Added } else { change };
        for (way, from, to, change) in [
            ("on", &before, &after, change),
            ("back", &after, &before, back),
        ] {
            let rows = told(&between(from, to), "tool_too_short");
            let right = matches!(rows.as_slice(), [(told, was, is)]
                if *told == change && (change != NotComparable
                    || was.starts_with("not checked: ") != is.starts_with("not checked: ")));
            if !right {
                failed.push((what, way, rows));
            }
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}

/// Review run 1859: a tongue that failed and lost its layers read as repaired,
/// and one that was too weak all along as spoiled by the edit that gave them.
#[test]
fn a_tongue_only_one_report_could_evaluate_is_neither_repaired_nor_spoiled() {
    const LAYERS: &str = ", layers=(0, 1, 0)";
    let clip = |part: &str, material: &str| {
        format!(
            "clip = {part}, profile=[(-20, -10), (20, -10), (20, 0), (1, 0), (1, 10.6), (0, 10.6), (0, 0), (-20, 0)], distance=8, material=\"{material}\", grounded=True)\n"
        )
    };
    let tongue = |name: &str, deflection: f64, layers: &str| {
        format!(
            "snap_fit(\"{name}\", clip, root=(0, 0, 4), tip=(0, 9.6, 4), bend=(1, 0, 0), deflection={deflection}{layers})\n"
        )
    };
    let whole = clip("extrude(\"clip\"", "PC-FR");
    let weak = format!("{whole}{}", tongue("lid", 0.7, LAYERS));
    let sound = format!("{whole}{}", tongue("lid", 0.2, LAYERS));
    let unlayered = format!("{whole}{}", tongue("lid", 0.7, ""));
    let unknown = weak.replace("PC-FR", "PLA");
    let (failed, open) = ("snap_fit_failed", "snap_fit_not_evaluated");

    for unread in [&unlayered, &unknown] {
        for (before, after) in [(&weak, unread), (unread, &weak)] {
            let changes = between(before, after);
            let rows = told(&changes, failed);
            assert_eq!(rows.len(), 1, "{changes:#?}");
            assert_eq!(rows[0].0, ChangeKind::NotComparable, "{rows:#?}");
            let sides = [&rows[0].1, &rows[0].2];
            for (side, source) in sides.into_iter().zip([before, after]) {
                let says = if source == unread {
                    "not evaluated"
                } else {
                    "strains it too far"
                };
                assert!(side.contains(says), "{rows:#?}");
            }
            assert_eq!(told(&changes, open), []);
        }
        // That it holds is not known to have come or gone with the edit either.
        for (before, after) in [(&sound, unread), (unread, &sound)] {
            let changes = between(before, after);
            assert_eq!(told(&changes, failed), []);
            let rows = told(&changes, open);
            assert_eq!(rows.len(), 1, "{changes:#?}");
            assert_eq!(rows[0].0, ChangeKind::NotComparable, "{rows:#?}");
        }
    }

    // Evaluated both times, it is the edit that repaired or spoiled it.
    for (before, after, change) in [
        (&weak, &sound, ChangeKind::Removed),
        (&sound, &weak, ChangeKind::Added),
    ] {
        let rows = told(&between(before, after), failed);
        assert_eq!(rows.len(), 1, "{rows:#?}");
        assert_eq!(rows[0].0, change, "{rows:#?}");
    }

    // Two tongues of a part the edit also renamed stay two.
    let before = format!("{weak}{}", tongue("hook", 0.2, LAYERS));
    let after = format!(
        "{}{}{}",
        clip("continue_part(extrude(\"cover\"", "PC-FR")
            .replace("grounded=True)", "grounded=True), was=\"clip\")"),
        tongue("lid", 0.7, ""),
        tongue("hook", 0.7, LAYERS)
    );
    let (evaluated, after) = run("changes.star", &after, &BTreeMap::new()).unwrap();
    let renames = renamed_by(Renames::new(), &evaluated.model);
    let changes = ReportChanges::between(&report(&before), &renames, &after);
    let mut rows = told(&changes, failed);
    rows.sort_by_key(|(_, before, _)| before.is_empty());
    assert_eq!(rows.len(), 2, "{changes:#?}");
    assert_eq!(rows[0].0, ChangeKind::NotComparable, "{rows:#?}");
    assert!(rows[0].1.contains("lid") && rows[0].2.contains("lid"));
    assert_eq!(rows[1].0, ChangeKind::Added, "{rows:#?}");
    assert!(rows[1].2.contains("hook"), "{rows:#?}");
}

/// Review run 1865: a wall too weak that lost a lambda read as repaired, and
/// one too weak all along as spoiled by the edit that gave it.
#[test]
fn a_build_up_is_told_as_repaired_or_spoiled_only_by_what_both_reports_checked() {
    use ChangeKind::{Added, Changed, NotComparable, Removed};
    const LAMBDA: &str = "'lambda': 0.04, ";
    const AIR: &str = "phi_i=50, phi_e=84, ";
    let wall = |name: &str, wool: f64, inside: &str, lambda: &str, air: &str| {
        format!(
            "thermal_check('{name}', element='wall', layers=[{{'name': 'plaster', 'thickness': 15, 'lambda': 0.75, 'mu': 10}}, {inside}{{'name': 'masonry', 'thickness': 240, 'lambda': 0.30, 'mu': 10}}, {{'name': 'wool', 'thickness': {wool}, {lambda}'mu': 1}}], theta_i=20, {air}theta_e=-15)\n"
        )
    };
    let program =
        |walls: &str| format!("site('SK')\nbox('block', (100, 100, 100), grounded=True)\n{walls}");
    let one = |wool, lambda, air| program(&wall("S", wool, "", lambda, air));
    let (weak, sound) = (one(20.0, LAMBDA, AIR), one(200.0, LAMBDA, AIR));
    let unread = one(20.0, "", AIR);
    let (weak_dry, sound_dry) = (one(20.0, LAMBDA, ""), one(200.0, LAMBDA, ""));
    // Insulated from the inside, the masonry is cold and the vapour gets there.
    let inside = "{'name': 'inner wool', 'thickness': 200, 'lambda': 0.04, 'mu': 1}, ";
    let wet = program(&wall("S", 20.0, inside, LAMBDA, AIR));
    let none = program("");
    let two =
        |a, b| program(&[wall("A", a, "", LAMBDA, AIR), wall("B", b, "", LAMBDA, AIR)].concat());
    let (failed, open) = ("thermal_requirement_failed", "thermal_not_verified");
    let kinds = |before: &str, after: &str| {
        let changes = between(before, after);
        [failed, open].map(|kind| {
            let mut rows: Vec<_> = (told(&changes, kind).into_iter())
                .map(|(change, _, _)| change)
                .collect();
            rows.sort_by_key(|change| *change as u8);
            rows
        })
    };

    // What only one could check is one row that says so on the other side.
    for (before, after) in [(&weak, &unread), (&unread, &weak)] {
        let changes = between(before, after);
        let rows = told(&changes, failed);
        assert_eq!(rows.len(), 1, "{changes:#?}");
        assert_eq!(rows[0].0, NotComparable, "{rows:#?}");
        for (side, source) in [&rows[0].1, &rows[0].2].into_iter().zip([before, after]) {
            let says = if source == &unread {
                "not verified"
            } else {
                "U fails"
            };
            assert!(side.contains(says), "{rows:#?}");
        }
        assert_eq!(told(&changes, open), []);
    }
    for (what, before, after, expected) in [
        ("repaired", &weak, &sound, [vec![Removed], vec![]]),
        ("spoiled", &sound, &weak, [vec![Added], vec![]]),
        (
            "not read any more",
            &sound,
            &unread,
            [vec![], vec![NotComparable]],
        ),
        // U was checked both times, the humidity in neither.
        (
            "U repaired",
            &weak_dry,
            &sound_dry,
            [vec![Removed], vec![NotComparable]],
        ),
        (
            "U spoiled",
            &sound_dry,
            &weak_dry,
            [vec![Added], vec![NotComparable]],
        ),
        // Condensation is found, not left open.
        ("made wet", &sound, &wet, [vec![], vec![Added]]),
        ("dried", &wet, &sound, [vec![], vec![Removed]]),
        (
            "U repaired, made wet",
            &weak,
            &wet,
            [vec![Removed], vec![Added]],
        ),
        ("check added", &none, &unread, [vec![], vec![Added]]),
        // The wall may be as weak as it was (review run 1928).
        ("check deleted", &weak, &none, [vec![NotComparable], vec![]]),
    ] {
        assert_eq!(kinds(before, after), expected, "{what}");
    }

    // Two build-ups stay two.
    let changes = between(&two(20.0, 200.0), &two(200.0, 20.0));
    let rows = told(&changes, failed);
    assert_eq!(rows.len(), 2, "{changes:#?}");
    assert!(
        rows.iter().all(|(change, ..)| *change != Changed),
        "{rows:#?}"
    );
    for (change, was, is) in &rows {
        assert!(
            match change {
                Removed => was.contains("\"A\""),
                _ => is.contains("\"B\""),
            },
            "{rows:#?}"
        );
    }
}

/// Review run 1956: a small gap that an edit only stated as meant read as closed.
#[test]
fn a_small_gap_only_stated_as_meant_is_not_told_as_closed() {
    use ChangeKind::{Added, NotComparable, Removed};
    let with = |gap: f64, stated: &str| {
        format!(
            "a = box('a', (100, 100, 100), grounded=True)
b = box('b', (100, 100, 100), at=({}, 0, 0), grounded=True)
{stated}",
            100.0 + gap
        )
    };
    let meant = "expect_gap(a, b, 0.3, name='play')\n";
    let pin = "joint(a, b, kind='pin', max_gap=0.5, name='pin')\n";
    let slip = with(0.3, "");
    let by_play = "a and b are 0.3 mm apart; the condition \"play\" states the gap";
    for (what, before, after, change, says) in [
        ("stated", &slip, with(0.3, meant), NotComparable, by_play),
        (
            "joined across it",
            &slip,
            with(0.3, pin),
            NotComparable,
            "a and b are 0.3 mm apart; the joint \"pin\" states the gap",
        ),
        (
            "joined across it with a gap of up to 1 mm",
            &slip,
            with(0.3, "joint(a, b, kind='glue', max_gap=1, name='glue')\n"),
            NotComparable,
            "a and b are 0.3 mm apart; the joint \"glue\" states the gap",
        ),
        (
            "moved and stated",
            &slip,
            with(0.6, meant),
            NotComparable,
            "a and b are 0.6 mm apart; the condition \"play\" requires == 0.3 mm (tolerance 0.1 mm) and is not met",
        ),
        (
            "no longer stated",
            &with(0.3, meant),
            slip.clone(),
            NotComparable,
            by_play,
        ),
        ("closed", &slip, with(0.0, ""), Removed, ""),
        ("closed and stated", &slip, with(0.0, meant), Removed, ""),
        ("widened and stated", &slip, with(5.0, meant), Removed, ""),
        (
            "made, no longer stated",
            &with(5.0, meant),
            slip.clone(),
            Added,
            "",
        ),
    ] {
        let changes = between(before, &after);
        let rows = told(&changes, "near_gap");
        assert_eq!(rows.len(), 1, "{what}: {changes:#?}");
        let (told, was, is) = &rows[0];
        assert_eq!(*told, change, "{what}: {rows:#?}");
        let other = if was.contains("almost touch") {
            is
        } else {
            was
        };
        assert_eq!(other, says, "{what}: {rows:#?}");
    }

    // The part is called otherwise after the edit, or before it.
    let renamed = |source: &str| source.replace("box('b'", "box('c'");
    for (before, after) in [(&slip, with(0.3, meant)), (&with(0.3, meant), slip.clone())] {
        let renames = Renames::from([("b".to_owned(), "c".to_owned())]);
        let changes = ReportChanges::between(&report(before), &renames, &report(&renamed(&after)));
        let rows = told(&changes, "near_gap");
        assert_eq!(rows.len(), 1, "{changes:#?}");
        assert_eq!(rows[0].0, NotComparable, "{rows:#?}");
    }

    // Stated of the members of a component, it is meant in every instance.
    let unit = |stated: &str| {
        with(0.3, stated)
            + "unit = component('unit', [a, b], grounded=True)\ninstance('two', unit, at=(0, 1000, 0))\n"
    };
    let changes = between(&unit(""), &unit(meant));
    let rows = told(&changes, "near_gap");
    assert_eq!(rows.len(), 2, "{changes:#?}");
    assert!(
        rows.iter().all(|(change, ..)| *change == NotComparable),
        "{rows:#?}"
    );
    assert!(
        rows.iter()
            .any(|(.., is)| is.contains("two/a and two/b are 0.3 mm"))
    );

    // Of solids that are not their boxes, the measured gap counts.
    let corner =
        "t = extrude('t', profile=[(0, 0), (100, 0), (0, 100)], distance=20, grounded=True)
c = box('c', (20, 20, 20), at=(70, 70, 0), grounded=True)
";
    let stated = format!("{corner}expect_gap(t, c, 0.3, name='play')\n");
    let before = measured(corner, &[("t", "c", apart(0.3))]);
    for (mm, change) in [(0.3, NotComparable), (0.0, Removed), (7.0, Removed)] {
        let after = measured(&stated, &[("t", "c", apart(mm))]);
        let changes = ReportChanges::between(&before, &Renames::new(), &after);
        let rows = told(&changes, "near_gap");
        assert_eq!(rows.len(), 1, "{mm}: {changes:#?}");
        assert_eq!(rows[0].0, change, "{mm}: {rows:#?}");
    }
}

/// Review run 1989: a condition or joint that forbids the gap read as one that
/// states it as meant.
#[test]
fn a_small_gap_that_breaks_what_is_stated_is_not_told_as_meant() {
    use ChangeKind::NotComparable;
    let with = |gap: f64, stated: &str| {
        format!(
            "a = box('a', (100, 100, 100), grounded=True)
b = box('b', (100, 100, 100), at=({}, 0, 0), grounded=True)
{stated}",
            100.0 + gap
        )
    };
    let touch = "expect_contact(a, b, name='touch')\n";
    let play = "expect_gap(a, b, 0.3, name='play')\n";
    let glue = "joint(a, b, kind='glue', name='glue')\n";
    let twice = "expect('twice', terms=[(2, ('distance', a, b))], value=4, tolerance=0.2)\n";
    let no_touch = "the condition \"touch\" requires == 0 mm (tolerance 0.1 mm) and is not met";
    let no_glue = "the joint \"glue\" allows a gap of 0 mm and is not met";
    let (condition, joint) = ("expectation_failed", "joint_without_contact");
    for (gap, stated, failed, says) in [
        (0.3, touch.to_owned(), Some(condition), no_touch.to_owned()),
        (
            0.3,
            "expect_gap(a, b, 2, name='wide')\n".to_owned(),
            Some(condition),
            "the condition \"wide\" requires == 2 mm (tolerance 0.1 mm) and is not met".to_owned(),
        ),
        (0.3, glue.to_owned(), Some(joint), no_glue.to_owned()),
        // Of a sum, what is required of the gap itself.
        (
            0.3,
            twice.to_owned(),
            Some(condition),
            "the condition \"twice\" requires == 2 mm (tolerance 0.1 mm) and is not met".to_owned(),
        ),
        // One that is met does not hide those that are not.
        (
            0.3,
            format!("{play}{touch}"),
            Some(condition),
            no_touch.to_owned(),
        ),
        (
            0.3,
            format!("{play}{glue}"),
            Some(joint),
            no_glue.to_owned(),
        ),
        (
            0.3,
            format!("{glue}{play}{touch}"),
            Some(condition),
            format!("{no_touch}; {no_glue}"),
        ),
        (
            0.3,
            play.to_owned(),
            None,
            "the condition \"play\" states the gap".to_owned(),
        ),
        // At the end of the tolerance the answer says what the check says.
        (
            0.2,
            play.to_owned(),
            Some(condition),
            "the condition \"play\" requires == 0.3 mm (tolerance 0.1 mm) and is not met"
                .to_owned(),
        ),
    ] {
        let (slip, stated) = (with(gap, ""), with(gap, &stated));
        let issues = report(&stated).issues;
        let fails = |kind| issues.iter().any(|issue| issue.kind == kind);
        assert_eq!(
            fails(condition) || fails(joint),
            failed.is_some(),
            "{stated}"
        );
        assert!(failed.is_none_or(fails), "{stated}: {issues:#?}");
        let says = format!("a and b are {gap} mm apart; {says}");
        for (before, after, stated_after) in [(&slip, &stated, true), (&stated, &slip, false)] {
            let changes = between(before, after);
            let rows = told(&changes, "near_gap");
            assert_eq!(rows.len(), 1, "{stated}: {changes:#?}");
            assert_eq!(rows[0].0, NotComparable, "{stated}: {rows:#?}");
            let other = if stated_after { &rows[0].2 } else { &rows[0].1 };
            assert_eq!(other, &says, "{stated}: {rows:#?}");
        }
    }

    // What the members of a component break, every instance of it does.
    let unit = |stated: &str| {
        with(0.3, stated)
            + "unit = component('unit', [a, b], grounded=True)\ninstance('two', unit, at=(0, 1000, 0))\n"
    };
    let changes = between(&unit(""), &unit(touch));
    let rows = told(&changes, "near_gap");
    assert_eq!(rows.len(), 2, "{changes:#?}");
    assert!(
        rows.iter().all(|(.., is)| is.ends_with(no_touch)),
        "{rows:#?}"
    );

    // The condition is found under the name the parts had before the edit.
    let renames = Renames::from([("b".to_owned(), "c".to_owned())]);
    let renamed = with(0.3, "").replace("box('b'", "box('c'");
    let changes = ReportChanges::between(&report(&with(0.3, touch)), &renames, &report(&renamed));
    let rows = told(&changes, "near_gap");
    assert_eq!(rows.len(), 1, "{changes:#?}");
    assert!(rows[0].1.ends_with(no_touch), "{rows:#?}");

    // Of solids nobody measured, neither is said.
    let corner =
        "t = extrude('t', profile=[(0, 0), (100, 0), (0, 100)], distance=20, grounded=True)
c = box('c', (20, 20, 20), at=(70, 70, 0), grounded=True)
";
    let before = measured(corner, &[("t", "c", apart(0.3))]);
    let after = report(&format!("{corner}expect_gap(t, c, 0.3, name='play')\n"));
    let changes = ReportChanges::between(&before, &Renames::new(), &after);
    let rows = told(&changes, "near_gap");
    assert_eq!(rows.len(), 1, "{changes:#?}");
    assert_eq!(
        rows[0].2,
        "how far apart c and t are was not measured; the condition \"play\" requires == 0.3 mm (tolerance 0.1 mm)"
    );
}

/// Review run 1928: an edit that only took a failing condition away, or asked for
/// less, read as one that put it right.
#[test]
fn a_failing_condition_no_longer_stated_is_not_told_as_put_right() {
    use ChangeKind::{Added, Changed, NotComparable, Removed};
    const PARTS: &str = "a = box('a', (100, 100, 100), grounded=True)
b = box('b', (100, 100, 100), at=(102, 0, 0), grounded=True, tags=['shelf'])
";
    let clip = "clip = extrude('clip', profile=[(-20, -10), (20, -10), (20, 0), (1, 0), (1, 10.6), (0, 10.6), (0, 0), (-20, 0)], distance=8, material='PC-FR', grounded=True)\n";
    let with = |condition: &str| format!("{PARTS}{condition}");
    let gap = with("expect_gap(a, b, 5)\n");
    let least = "expect('apart', terms=[(1, ('distance', a, b))], op='>=', value=5, tolerance=0)\n";
    let space = "free_space('way', (50, 100, 100), (150, 0, 0)";
    let tongue = format!(
        "{clip}snap_fit('lid', clip, root=(0, 0, 4), tip=(0, 9.6, 4), bend=(1, 0, 0), deflection=0.7, layers=(0, 1, 0))\n"
    );
    let joint = |rest: &str| format!("joint(a, b, kind='glue'{rest})\n");
    let glued = with(&joint(""));
    let failed = "expectation_failed";
    let occupied = "free_space_occupied";
    let apart = "joint_without_contact";
    let carried = with("load_path(only='shelf')\n")
        .replace("at=(102, 0, 0), grounded=True", "at=(102, 0, 50)");
    let loose = "member_not_carried";
    for (what, kind, before, after, change, says) in [
        (
            "gap deleted",
            failed,
            gap.clone(),
            with(""),
            NotComparable,
            "is not stated",
        ),
        (
            "gap stated",
            failed,
            with(""),
            gap.clone(),
            NotComparable,
            "is not stated",
        ),
        (
            "gap set to what is there",
            failed,
            gap.clone(),
            with("expect_gap(a, b, 2)\n"),
            NotComparable,
            "== 2 mm",
        ),
        (
            "less asked for",
            failed,
            with(least),
            with(&least.replace("value=5", "value=1")),
            NotComparable,
            ">= 1 mm",
        ),
        (
            "more asked for",
            failed,
            with(&least.replace("value=5", "value=1")),
            with(least),
            Added,
            "",
        ),
        (
            "gap made",
            failed,
            gap.clone(),
            gap.replace("(102,", "(105,"),
            Removed,
            "",
        ),
        (
            "gap made, more asked for",
            failed,
            with(least),
            with(&least.replace("value=5", "value=6")).replace("(102,", "(107,"),
            Removed,
            "",
        ),
        (
            "gap lost",
            failed,
            gap.replace("(102,", "(105,"),
            gap.clone(),
            Added,
            "",
        ),
        (
            "named otherwise, still failing",
            failed,
            with(least),
            with(&least.replace("apart", "room")),
            NotComparable,
            "room: measured 2 mm",
        ),
        (
            "part and condition gone",
            failed,
            gap.clone(),
            PARTS.lines().next().unwrap().to_owned(),
            Removed,
            "",
        ),
        (
            "space deleted",
            occupied,
            with(&format!("{space})\n")),
            with(""),
            NotComparable,
            "is not stated",
        ),
        (
            "part ignored",
            occupied,
            with(&format!("{space})\n")),
            with(&format!("{space}, ignore=[b])\n")),
            NotComparable,
            "ignore=",
        ),
        (
            "part of no counted tag",
            occupied,
            with(&format!("{space})\n")),
            with(&format!("{space}, only=['door'])\n")),
            NotComparable,
            "door",
        ),
        (
            "space cleared",
            occupied,
            with(&format!("{space}, only=['shelf'])\n")),
            with(&format!("{space}, only=['shelf'])\n")).replace("(102,", "(300,"),
            Removed,
            "",
        ),
        (
            "tongue not marked",
            "snap_fit_failed",
            tongue.clone(),
            clip.to_owned(),
            NotComparable,
            "is not stated",
        ),
        (
            "joint deleted",
            apart,
            glued.clone(),
            with(""),
            NotComparable,
            "is not stated",
        ),
        (
            "joint stated",
            apart,
            with(""),
            glued.clone(),
            NotComparable,
            "is not stated",
        ),
        (
            "joint of a wider gap",
            apart,
            glued.clone(),
            with(&joint(", max_gap=2")),
            NotComparable,
            "allows a gap of 2 mm, not 0 mm",
        ),
        (
            "joint of a narrower gap",
            apart,
            with(&joint(", max_gap=2")),
            glued.clone(),
            Added,
            "",
        ),
        (
            "parts put together",
            apart,
            glued.clone(),
            glued.replace("(102,", "(100,"),
            Removed,
            "",
        ),
        (
            "parts put together, a wider gap",
            apart,
            glued.clone(),
            with(&joint(", max_gap=2")).replace("(102,", "(100,"),
            Removed,
            "",
        ),
        (
            "parts closer, but not as close as was asked",
            apart,
            glued.clone(),
            with(&joint(", max_gap=2")).replace("(102,", "(101,"),
            NotComparable,
            "allows a gap of 2 mm, not 0 mm",
        ),
        (
            "joint named otherwise, still failing",
            apart,
            glued.clone(),
            with(&joint(", name='edge'")),
            Changed,
            "joint edge connects",
        ),
        (
            "joint named otherwise, parts put together",
            apart,
            glued.clone(),
            with(&joint(", name='edge'")).replace("(102,", "(100,"),
            Removed,
            "",
        ),
        (
            "one of two failing joints deleted",
            apart,
            with(&format!(
                "{}{}",
                joint(", name='edge'"),
                joint(", name='face'")
            )),
            with(&joint(", name='face'")),
            NotComparable,
            "joint face connects",
        ),
        (
            "load path deleted",
            loose,
            carried.clone(),
            carried.replace("load_path(only='shelf')\n", ""),
            NotComparable,
            "b is in no load_path()",
        ),
        (
            "member ignored",
            loose,
            carried.clone(),
            carried.replace("only='shelf'", "only='shelf', ignore=[b]"),
            NotComparable,
            "b is in no load_path()",
        ),
        (
            "member put on the floor",
            loose,
            carried.clone(),
            carried.replace("0, 50)", "0, 0)"),
            Removed,
            "",
        ),
        (
            "part and joint gone",
            apart,
            glued.clone(),
            PARTS.lines().next().unwrap().to_owned(),
            Removed,
            "",
        ),
    ] {
        let changes = between(&before, &after);
        let rows = told(&changes, kind);
        assert!(!rows.is_empty(), "{what}: {changes:#?}");
        for (told, was, is) in rows {
            assert_eq!(told, change, "{what}: {was:?} {is:?}");
            assert!(
                was.contains(says) || is.contains(says),
                "{what}: {was:?} {is:?}"
            );
        }
    }

    // The name a joint is given holds those of its parts, which the edit changed.
    let renames = Renames::from([("b".to_owned(), "c".to_owned())]);
    let renamed = |source: &str| source.replace("box('b'", "box('c'");
    assert_eq!(
        ReportChanges::between(&report(&glued), &renames, &report(&renamed(&glued))),
        ReportChanges::default()
    );
    let wider = with(&joint(", max_gap=2"));
    for (after, change) in [
        (glued.replace("(102,", "(103,"), Changed),
        (glued.replace("(102,", "(100,"), Removed),
        (wider.clone(), NotComparable),
        (wider.replace("(102,", "(100,"), Removed),
        (with(""), NotComparable),
    ] {
        let after = renamed(&after);
        let changes = ReportChanges::between(&report(&glued), &renames, &report(&after));
        let rows = told(&changes, apart);
        assert_eq!(rows.len(), 1, "{after}: {changes:#?}");
        assert_eq!(rows[0].0, change, "{after}: {rows:#?}");
    }
}

/// Review run 1964: an edit that only deleted a failing `check()`, or the
/// `dowels()` that made it, read as one that put it right.
#[test]
fn a_failing_check_no_longer_made_is_not_told_as_put_right() {
    use ChangeKind::{Added, NotComparable, Removed};
    const PARTS: &str = "a = box('a', (100, 100, 100), grounded=True)
b = box('b', (100, 100, 100), at=(102, 0, 0), grounded=True)
";
    const HUNG: &str = "header = box('header', (120, 2000, 240), grounded=True)
joist = box('joist', (3000, 120, 200), at=(120, 500, 40))
";
    let with = |lines: &str| format!("{PARTS}{lines}");
    let near = |source: &str| source.replace("(102,", "(100,");
    let dowels = with("dowels(a, b, margin=20)\n");
    let shifted = near(&with("dowels(a, b, margin=20, offset=30)\n"));
    let gap = "check(reach(b, (-1, 0, 0)) <= -100 and reach(b, (-1, 0, 0)) > -101, 'b stands %s mm off' % -reach(b, (-1, 0, 0)), parts=[a, b], hint='move b')\n";
    let own = with(gap);
    let high = "check(reach(b, (0, 0, 1)) <= 100, 'b is too high', parts=[b, a], hint='lower b')\n";
    let hung = format!("{HUNG}connector(joist, header, 'SAE380')\n");
    let b_at = |x: &str| PARTS.replace("(102,", &format!("({x},"));
    let clearance = |x: &str| {
        format!(
            "{}c = -reach(b, (-1, 0, 0)) - 100\ncheck(c >= 1, 'clearance %s mm is too small' % c, parts=[a, b], hint='move b')\n",
            b_at(x)
        )
    };
    let wall = |header: &str| {
        format!(
            "buildup('wall', (0, 0, 0), (1, 0, 0), (0, 0, 1), 3800, [{{'name': 'frame', 'thickness': 140, 'material': 'C24', 'spacing': 625{header}}}], height=2600, openings=[(1000, 900, 1500, 1250)])\n"
        )
    };
    let anchored = |door: &str, anchor: &str| {
        format!(
            "box('slab', (5000, 400, 200), at=(-500, -100, -200), grounded=True)\nbuildup('wall', (0, 0, 0), (1, 0, 0), (0, 0, 1), 4000, [{{'name': 'frame', 'thickness': 140, 'material': 'C24', 'spacing': 625, 'header': 200}}], height=2600, openings=[({door}, 0, 900, 2100)]{anchor})\n"
        )
    };
    let anchor = ", anchor={'to': 'slab', 'fastener': 'M12'}";
    let hanger = ", 'hanger': 'SAE380'";
    let floor = |stud: &str, hanger: &str| {
        format!(
            "buildup('floor', (0, 0, 0), (1, 0, 0), (0, 1, 0), 3000, [{{'name': 'joists', 'thickness': 200, 'material': 'C24', 'spacing': 625, 'stud': {stud}{hanger}}}], height=3000, openings=[(1000, 1000, 900, 900)])\n"
        )
    };
    for (what, before, after, expected) in [
        (
            "dowels deleted",
            dowels.clone(),
            with(""),
            vec![(NotComparable, "dowels() is not called for these parts")],
        ),
        (
            "dowels, parts put together",
            dowels.clone(),
            near(&dowels),
            vec![(Removed, "")],
        ),
        (
            "dowels of other parts instead",
            dowels.clone(),
            with(
                "c = box('c', (100, 100, 100), at=(0, 100, 0), grounded=True)\ndowels(a, c, margin=20)\n",
            ),
            vec![(NotComparable, "dowels() is not called for these parts")],
        ),
        (
            "one of two dowels deleted",
            with("dowels(a, b, margin=20)\ndowels(a, b, margin=20)\n"),
            dowels.clone(),
            vec![(NotComparable, "called 1x for these parts, not 2x")],
        ),
        // The call makes one check less once the row fits.
        (
            "row put back",
            shifted.clone(),
            shifted.replace("offset=30", "offset=0"),
            vec![(Removed, "")],
        ),
        (
            "row deleted",
            shifted.clone(),
            near(PARTS),
            vec![(NotComparable, "dowels() is not called for these parts")],
        ),
        ("dowels added", with(""), dowels.clone(), vec![(Added, "")]),
        (
            "part and dowels gone",
            dowels.clone(),
            PARTS.lines().next().unwrap().to_owned(),
            vec![(Removed, "")],
        ),
        (
            "check deleted",
            own.clone(),
            with(""),
            vec![(NotComparable, "this check() is not made for these parts")],
        ),
        ("check held", own.clone(), near(&own), vec![(Removed, "")]),
        (
            "check deleted, another one of the parts holds",
            with(&format!("{gap}{high}")),
            with(high),
            vec![(NotComparable, "this check() is not made for these parts")],
        ),
        (
            "another check deleted, this one holds",
            with(&format!("{gap}{high}")),
            near(&own),
            vec![(Removed, "")],
        ),
        // The number in the message loses its sign once the check holds (review run 1965).
        (
            "clearance made larger",
            clearance("100.5"),
            clearance("103"),
            vec![(Removed, "")],
        ),
        (
            "overlap made a clearance",
            clearance("98"),
            clearance("103"),
            vec![(Removed, "")],
        ),
        (
            "overlap put right, its check deleted",
            clearance("98"),
            b_at("103"),
            vec![(NotComparable, "this check() is not made for these parts")],
        ),
        ("check added", with(""), own.clone(), vec![(Added, "")]),
        (
            "connector deleted",
            hung.clone(),
            HUNG.to_owned(),
            vec![(
                NotComparable,
                "connector() does not make this check for these parts",
            )],
        ),
        (
            "joist made to fit the connector",
            hung.clone(),
            hung.replace("3000, 120,", "3000, 60,"),
            vec![(Removed, "")],
        ),
        (
            "header given its depth",
            wall(""),
            wall(", 'header': 200"),
            vec![(Removed, "")],
        ),
        // The plate stays, only nothing looks at its anchors (review run 1966).
        (
            "anchor of a short plate deleted",
            anchored("200", anchor),
            anchored("200", ""),
            vec![(
                NotComparable,
                "buildup() does not make this check for these parts",
            )],
        ),
        (
            "plate made long enough for its anchors",
            anchored("200", anchor),
            anchored("600", anchor),
            vec![(Removed, "")],
        ),
        (
            "hangers of joists too wide for them deleted",
            floor("120", hanger),
            floor("120", ""),
            vec![
                (
                    NotComparable,
                    "buildup() does not make this check for these parts"
                );
                6
            ],
        ),
        // Nothing is known of what these fit, so nothing compares it (review run 1972).
        (
            "hangers of joists too wide for them called an unknown name",
            floor("120", hanger),
            floor("120", ", 'hanger': 'XYZ100'"),
            vec![
                (
                    NotComparable,
                    "buildup() does not make this check for these parts"
                );
                6
            ],
        ),
        (
            "connector of a joist too wide for it called an unknown name",
            hung.clone(),
            format!(
                "{HUNG}connector(joist, header, 'XYZ100', ratings=connector_ratings({{'XYZ100': connector_rating(load_n=5000, basis='characteristic', source='own')}}))\n"
            ),
            vec![(
                NotComparable,
                "connector() does not make this check for these parts",
            )],
        ),
        (
            "joists made to fit their hangers",
            floor("120", hanger),
            floor("60", hanger),
            vec![(Removed, ""); 6],
        ),
    ] {
        let changes = between(&before, &after);
        let rows = told(&changes, "program_condition_failed");
        assert_eq!(rows.len(), expected.len(), "{what}: {changes:#?}");
        for ((told, _, is), (change, says)) in rows.iter().zip(expected) {
            assert_eq!(*told, change, "{what}: {rows:?}");
            assert!(is.contains(says), "{what}: {rows:?}");
        }
    }

    // Called otherwise, the parts are the same ones.
    let renames = Renames::from([("b".to_owned(), "c".to_owned())]);
    for (after, change) in [(near(&dowels), Removed), (with(""), NotComparable)] {
        let after = report(&after.replace("box('b'", "box('c'"));
        let changes = ReportChanges::between(&report(&dowels), &renames, &after);
        let rows = told(&changes, "program_condition_failed");
        assert_eq!(rows.len(), 1, "{changes:#?}");
        assert_eq!(rows[0].0, change, "{rows:?}");
    }
}

/// Review run 1968: `buildup()` looks for a board too narrow, or a joint with
/// nothing under it, only in a layer with "sheet": deleting that read as one that
/// put it right.
#[test]
fn a_board_no_longer_looked_at_is_not_told_as_put_right() {
    use ChangeKind::{Added, NotComparable, Removed};
    const NARROW: &str = "narrower than 200 mm beside an opening";
    const END: &str = "ends in a board narrower than 200 mm";
    const JOINTS: &str = "nothing under the joints";
    let buildup = |name: &str, up: &str, length: &str, layers: &[&str], rest: &str| {
        let layers = layers.join(", ");
        format!("buildup('{name}', (0, 0, 0), (1, 0, 0), {up}, {length}, [{layers}]{rest})\n")
    };
    let osb =
        |sheet: &str| format!("{{'name': 'osb', 'thickness': 18, 'material': 'OSB 3'{sheet}}}");
    let framed = |spacing: &str| {
        format!("{{'name': 'frame', 'thickness': 200, 'material': 'C24', 'spacing': {spacing}}}")
    };
    let sheet = ", 'sheet': (1250, 2600)";
    let named = |name: &str, length: &str, sheet: &str, opening: &str| {
        let rest = format!(", height=2600, openings=[{opening}]");
        buildup(name, "(0, 0, 1)", length, &[&osb(sheet)], &rest)
    };
    let wall = |length: &str, sheet: &str, opening: &str| named("wall", length, sheet, opening);
    let left = "(100, 900, 900, 1000)";
    let right = "(1600, 900, 900, 1000)";
    let end = |length: &str, sheet: &str| {
        let layers = [framed("1250"), osb(sheet)];
        let layers = layers.each_ref().map(String::as_str);
        buildup("wall", "(0, 0, 1)", length, &layers, ", height=2600")
    };
    let floor = |layers: &[String]| {
        let layers: Vec<&str> = layers.iter().map(String::as_str).collect();
        buildup("floor", "(0, 1, 0)", "2500", &layers, ", height=3000")
    };
    let laid = |sheet: &str| floor(&[framed("625"), osb(sheet)]);
    let not_laid = "gives no \"sheet\", so buildup() lays no sheets there";
    for (what, before, after, says, change) in [
        (
            "the narrow board stays",
            wall("1200", sheet, left),
            wall("1200", "", left),
            NARROW,
            NotComparable,
        ),
        (
            "the opening moved",
            wall("1200", sheet, left),
            wall("1200", sheet, "(300, 900, 700, 1000)"),
            NARROW,
            Removed,
        ),
        (
            "the narrow board stays under another number",
            wall("2600", sheet, right),
            wall("2600", "", right),
            NARROW,
            NotComparable,
        ),
        (
            "\"sheet\" given",
            wall("1200", "", left),
            wall("1200", sheet, left),
            NARROW,
            Added,
        ),
        (
            "no boards laid at the end",
            end("1300", sheet),
            end("1300", ""),
            END,
            NotComparable,
        ),
        (
            "a longer wall",
            end("1300", sheet),
            end("1500", sheet),
            END,
            Removed,
        ),
        (
            "no joints laid on the joists",
            laid(", 'sheet': (1250, 2500)"),
            laid(""),
            JOINTS,
            NotComparable,
        ),
        (
            "boards as long as the floor is wide",
            laid(", 'sheet': (1250, 2500)"),
            laid(", 'sheet': (1250, 3000)"),
            JOINTS,
            Removed,
        ),
        (
            "nothing on the joists",
            laid(", 'sheet': (1250, 2500)"),
            floor(&[framed("625")]),
            JOINTS,
            Removed,
        ),
    ] {
        let changes = between(&before, &after);
        let rows: Vec<_> = told(&changes, "program_condition_failed")
            .into_iter()
            .filter(|(_, was, is)| was.contains(says) || is.contains(says))
            .collect();
        assert_eq!(rows.len(), 1, "{what}: {changes:#?}");
        assert_eq!(rows[0].0, change, "{what}: {rows:?}");
        let unlooked = rows[0].2.contains(not_laid);
        assert_eq!(unlooked, change == NotComparable, "{what}: {rows:?}");
    }

    // The build-up called otherwise, its boards are the same ones.
    let renames: Renames = (1..=4)
        .map(|k| (format!("wall/osb {k}"), format!("panel/osb {k}")))
        .collect();
    let before = report(&wall("1200", sheet, left));
    for (sheet, opening, change) in [
        ("", left, NotComparable),
        (sheet, "(300, 900, 700, 1000)", Removed),
    ] {
        let after = report(&named("panel", "1200", sheet, opening));
        let changes = ReportChanges::between(&before, &renames, &after);
        let rows = told(&changes, "program_condition_failed");
        assert_eq!(rows.len(), 1, "{changes:#?}");
        assert_eq!(rows[0].0, change, "{rows:?}");
    }
}

/// Review run 1978: only the parts of an assembly are looked at for contact, so
/// a group made logical, or deleted, read as one whose parts were put together.
#[test]
fn a_group_no_longer_checked_for_contact_is_not_told_as_put_together() {
    use ChangeKind::{Changed, NotComparable, Removed};
    const PARTS: &str = "a = box('a', (10, 10, 10), grounded=True)
b = box('b', (10, 10, 10), at=(210, 0, 0), grounded=True)
c = box('c', (10, 10, 10), at=(0, 10, 0), grounded=True)
";
    const NO_GROUP: &str = "not checked: no group() of kind=\"assembly\" holds all these parts";
    const LOGICAL: &str = "not checked: group \"g\" is kind=\"logical\"";
    let with = |lines: &str| format!("{PARTS}{lines}\n");
    let near = |source: &str| source.replace("(210,", "(10,");
    let without_c = |source: &str| source.replace(PARTS.lines().nth(2).unwrap(), "");
    let pair = with("group('g', [a, b])");
    let logical = with("group('g', [a, b], kind='logical')");
    let three = with("group('g', [a, b, c])");
    let nested = with("g = group('g', [a, b])\ngroup('all', [g, c])");
    let (ab, abc) = (&["a", "b"][..], &["a", "b", "c"][..]);
    for (what, before, after, parts, change, says) in [
        (
            "made logical",
            &pair,
            logical.clone(),
            ab,
            NotComparable,
            LOGICAL,
        ),
        ("deleted", &pair, with(""), ab, NotComparable, NO_GROUP),
        ("put together", &pair, near(&pair), ab, Removed, ""),
        (
            "put together, no longer checked",
            &pair,
            near(&logical),
            ab,
            NotComparable,
            LOGICAL,
        ),
        (
            "put in separate groups",
            &pair,
            with("group('g', [a])\ngroup('h', [b])"),
            ab,
            NotComparable,
            NO_GROUP,
        ),
        (
            "the part apart left out",
            &three,
            with("group('g', [a, c])"),
            abc,
            NotComparable,
            NO_GROUP,
        ),
        (
            "called otherwise",
            &pair,
            pair.replace("'g'", "'h'"),
            ab,
            Changed,
            "group h has",
        ),
        (
            "called otherwise, put together",
            &pair,
            near(&pair.replace("'g'", "'h'")),
            ab,
            Removed,
            "",
        ),
        (
            "joined by a part between them",
            &pair,
            with("d = box('d', (200, 10, 10), at=(10, 0, 0))\ngroup('g', [a, b, d])"),
            ab,
            Removed,
            "",
        ),
        (
            "given a part, still apart",
            &pair,
            three.clone(),
            ab,
            NotComparable,
            "group g has 2 disconnected",
        ),
        (
            "made logical in an assembly that is apart",
            &nested,
            nested.replace("[a, b]", "[a, b], kind='logical'"),
            ab,
            NotComparable,
            "group all has 2 disconnected",
        ),
        (
            "a part gone",
            &pair,
            PARTS.lines().next().unwrap().to_owned(),
            ab,
            Removed,
            "",
        ),
        // Review run 1979: the parts left are as far apart as they were.
        (
            "a part gone, made logical",
            &three,
            without_c(&logical),
            abc,
            NotComparable,
            LOGICAL,
        ),
        (
            "a part gone, deleted",
            &three,
            without_c(&with("")),
            abc,
            NotComparable,
            NO_GROUP,
        ),
        (
            "a part gone, still apart",
            &three,
            without_c(&pair),
            abc,
            NotComparable,
            "group g has 2 disconnected",
        ),
        (
            "a part gone, put together",
            &three,
            near(&without_c(&pair)),
            abc,
            Removed,
            "",
        ),
        (
            "the part apart gone, deleted",
            &three,
            with("").replace(PARTS.lines().nth(1).unwrap(), ""),
            abc,
            Removed,
            "",
        ),
    ] {
        let changes = between(before, &after);
        let rows: Vec<_> = (changes.issues.iter())
            .filter(|row| row.about == "disconnected_group" && row.parts == parts)
            .collect();
        assert_eq!(rows.len(), 1, "{what}: {changes:#?}");
        assert_eq!(rows[0].change, change, "{what}: {rows:#?}");
        let after = rows[0].after.as_ref().map(|after| after.as_str().unwrap());
        assert_eq!(after.is_none(), says.is_empty(), "{what}: {rows:#?}");
        assert!(after.unwrap_or("").contains(says), "{what}: {rows:#?}");
    }

    // Whether the parts left touch was not known, and is not looked at any more.
    let solids = "a = extrude('a', profile=[(0, 0), (100, 0), (0, 100)], distance=20)
b = box('b', (20, 20, 20), at=(70, 70, 0))
";
    let changes = between(
        &format!("{solids}c = box('c', (10, 10, 10), at=(0, 0, 20))\ngroup('g', [a, b, c])"),
        solids,
    );
    let rows = told(&changes, "group_contact_unverified");
    assert_eq!(rows.len(), 1, "{changes:#?}");
    assert_eq!(rows[0].0, NotComparable, "{rows:?}");

    // The gap was there before the edit had it looked at.
    for (before, says) in [(&logical, LOGICAL), (&with(""), NO_GROUP)] {
        let changes = between(before, &pair);
        let rows = told(&changes, "disconnected_group");
        assert_eq!(rows.len(), 1, "{changes:#?}");
        assert_eq!(rows[0].0, NotComparable, "{rows:?}");
        assert!(rows[0].1.contains(says), "{rows:?}");
    }

    // Called otherwise, the parts are the same ones.
    let renames = Renames::from([("b".to_owned(), "e".to_owned())]);
    for (after, change) in [(near(&pair), Removed), (logical.clone(), NotComparable)] {
        let after = report(&after.replace("box('b'", "box('e'"));
        let changes = ReportChanges::between(&report(&pair), &renames, &after);
        let rows = told(&changes, "disconnected_group");
        assert_eq!(rows.len(), 1, "{changes:#?}");
        assert_eq!(rows[0].0, change, "{rows:?}");
    }
}

/// Review run 1993: a part an edit only declared grounded, or an overlap it only
/// allowed, read as put right.
#[test]
fn a_problem_only_declared_as_meant_is_not_told_as_put_right() {
    use ChangeKind::{Added, NotComparable, Removed};
    let one = "a = box('a', (100, 100, 100), grounded=True)\n";
    let hung =
        |at: &str, more: &str| format!("{one}b = box('b', (100, 100, 100), at=({at}){more})\n");
    let hang = hung("500, 0, 500", "");
    let on_b = "c = box('c', (100, 100, 100), at=(500, 0, 600))\n";
    let low = hang.replace("grounded=True", "at=(0, 0, 50), grounded=True");
    let clash = |x: f64, more: &str| {
        format!(
            "{one}b = box('b', (100, 100, 100), at=({x}, 0, 0), grounded=True)
alternatives(['x', 'y'])
production(tags=['x'])
{more}"
        )
    };
    let glue = |from: f64| {
        format!("joint(a, b, kind='glue', name='glue', volume=(({from}, 0, 0), (100, 100, 100)))\n")
    };
    let tagged = |source: &str| {
        source
            .replace("100), grounded", "100), tags=['x'], grounded")
            .replace("0, 0), grounded", "0, 0), tags=['y'], grounded")
    };
    let (floating, collision) = ("floating_part", "collision");
    let held = "b touches no other part and is held only because it is declared grounded";
    let by_glue = "a and b overlap by 10 mm; the volume of the joint \"glue\" allows it";
    for (kind, what, bad, silent, says) in [
        (
            floating,
            "declared grounded",
            hang.clone(),
            hung("500, 0, 500", ", grounded=True"),
            Some(held),
        ),
        (
            floating,
            "moved in the air and declared grounded",
            hang.clone(),
            hung("700, 0, 500", ", grounded=True"),
            Some(held),
        ),
        (
            floating,
            "in a group declared grounded",
            format!("{hang}group('g', [b])\n"),
            format!("{hang}group('g', [b], grounded=True)\n"),
            Some(held),
        ),
        (
            floating,
            "over a floor declared under it",
            hang.clone(),
            format!("{hang}floor(500)\n"),
            Some(
                "b touches no other part and is held only because the floor is declared at z = 500 mm, where it stands",
            ),
        ),
        (
            floating,
            "nothing stands",
            low.clone(),
            low.replace(", grounded=True", ""),
            Some(
                "not checked: no part is grounded or stands on z = 0, so nothing looks for parts that float",
            ),
        ),
        (
            floating,
            "set on a",
            hang.clone(),
            hung("0, 0, 100", ""),
            None,
        ),
        (
            floating,
            "set on a and declared grounded",
            hang.clone(),
            hung("0, 0, 100", ", grounded=True"),
            None,
        ),
        (
            floating,
            "set on the floor and declared grounded",
            hang.clone(),
            hung("500, 0, 0", ", grounded=True"),
            None,
        ),
        (
            floating,
            "on a new part that is grounded",
            hang.clone(),
            format!("{hang}box('d', (100, 100, 100), at=(500, 0, 400), grounded=True)\n"),
            None,
        ),
        (
            collision,
            "in the volume of a joint",
            clash(90.0, ""),
            clash(90.0, &glue(90.0)),
            Some(by_glue),
        ),
        (
            collision,
            "in the wider volume of the joint",
            clash(90.0, &glue(95.0)),
            clash(90.0, &glue(90.0)),
            Some(by_glue),
        ),
        (
            collision,
            "alternatives",
            clash(90.0, ""),
            tagged(&clash(90.0, "")),
            Some("a and b overlap by 10 mm; alternatives() allows it: only one of them is made"),
        ),
        (
            collision,
            "moved into the volume of the joint",
            clash(80.0, &glue(90.0)),
            clash(90.0, &glue(90.0)),
            None,
        ),
        (
            collision,
            "moved apart, with a joint",
            clash(90.0, ""),
            clash(100.0, &glue(90.0)),
            None,
        ),
        (
            "param_out_of_range",
            "a wider range",
            format!("{one}param('x', 5, min=10)\nparam('y', 5, min=10)\n"),
            format!("{one}param('x', 5, min=1)\nparam('y', 5, min=10)\n"),
            Some("param x is 5; its range is [1, inf]"),
        ),
        (
            "param_out_of_range",
            "another value",
            format!("{one}param('x', 5, min=10)\n"),
            format!("{one}param('x', 12, min=1)\n"),
            None,
        ),
    ] {
        for (before, after, side) in [(&bad, &silent, 1), (&silent, &bad, 0)] {
            let changes = between(before, after);
            let rows = told(&changes, kind);
            assert_eq!(rows.len(), 1, "{what}: {changes:#?}");
            let (change, was, is) = &rows[0];
            let expected = match (says, side) {
                (Some(_), _) => NotComparable,
                (None, 1) => Removed,
                (None, _) => Added,
            };
            assert_eq!(*change, expected, "{what}: {rows:#?}");
            let other = if side == 1 { is } else { was };
            assert_eq!(other, says.unwrap_or_default(), "{what}: {rows:#?}");
        }
    }

    // What stands on a part only declared grounded is held by that alone.
    let changes = between(
        &format!("{hang}{on_b}"),
        &(hung("500, 0, 500", ", grounded=True") + on_b),
    );
    assert_eq!(
        of(&changes.issues, &["c"]).after,
        Some(json!("c is held only because b is declared grounded"))
    );

    // The part is called otherwise after the edit, or before it.
    let renames = Renames::from([("b".to_owned(), "z".to_owned())]);
    let renamed = |source: &str| source.replace("box('b'", "box('z'");
    let grounded = hung("500, 0, 500", ", grounded=True");
    let (crossing, glued) = (clash(90.0, ""), clash(90.0, &glue(90.0)));
    for (kind, before, after) in [
        (floating, &hang, &grounded),
        (floating, &grounded, &hang),
        (collision, &crossing, &glued),
        (collision, &glued, &crossing),
    ] {
        let changes = ReportChanges::between(&report(before), &renames, &report(&renamed(after)));
        let rows = told(&changes, kind);
        assert_eq!(rows.len(), 1, "{changes:#?}");
        assert_eq!(rows[0].0, NotComparable, "{rows:#?}");
    }

    // Of solids that are not their boxes nothing measures an overlap allowed.
    let corner =
        "t = extrude('t', profile=[(0, 0), (100, 0), (0, 100)], distance=20, grounded=True)
c = box('c', (20, 20, 20), at=(20, 20, 0), grounded=True)
";
    let through = ExactPair {
        common_volume_mm3: 8000.0,
        common_thickness_mm: 20.0,
        distance_mm: Some(0.0),
        ..ExactPair::default()
    };
    let glued = format!(
        "{corner}joint(t, c, kind='glue', name='glue', volume=((20, 20, 0), (40, 40, 20)))\n"
    );
    let [before, after] = [corner, &glued].map(|source| measured(source, &[("t", "c", through)]));
    let rows = told(
        &ReportChanges::between(&before, &Renames::new(), &after),
        collision,
    );
    assert_eq!(rows.len(), 1, "{rows:#?}");
    assert_eq!(rows[0].0, NotComparable, "{rows:#?}");
    assert_eq!(
        rows[0].2,
        "not checked: whether c and t still overlap; the volume of the joint \"glue\" allows it"
    );
}

/// The travel of a motion widened over its position does not put that right.
#[test]
fn a_position_only_its_wider_travel_takes_is_not_told_as_put_right() {
    let side = |position: f64, to: f64| {
        format!(
            "a = box('a', (100, 100, 100), grounded=True)
b = box('b', (100, 100, 100), at=(100, 0, 0))
joint(a, b, kind='motion', name='slide', motion=slide((1, 0, 0), 0, {to}), position={position})
"
        )
    };
    let rows = |before: &str, after: &str| told(&between(before, after), "joint_out_of_range");
    let widened = rows(&side(80.0, 50.0), &side(80.0, 90.0));
    assert_eq!(widened.len(), 1);
    assert_eq!(widened[0].0, ChangeKind::NotComparable, "{widened:#?}");
    assert_eq!(
        widened[0].2,
        "joint slide position is 80; its range is [0, 90]"
    );
    let moved = rows(&side(80.0, 50.0), &side(40.0, 90.0));
    assert_eq!(moved[0].0, ChangeKind::Removed, "{moved:#?}");
}

/// Review run 1997: a failing condition whose face an edit took from the part is
/// measured by nothing, and read as one put right.
#[test]
fn a_condition_that_can_no_longer_be_measured_is_not_told_as_put_right() {
    use ChangeKind::{Added, NotComparable, Removed};
    const FAILED: &str = "expectation_failed";
    const UNMEASURABLE: &str = "expectation_unmeasurable";
    let boxed = "a = box('a', (100, 100, 100), grounded=True)\n";
    let drawn = "a = extrude('a', profile=[(0, 0), (100, 0), (100, 100), (0, 100)], distance=100, grounded=True)\n";
    let with = |a: &str, x: i32, conditions: &str| {
        format!("{a}b = box('b', (100, 100, 100), at=({x}, 0, 100))\n{conditions}")
    };
    let flush = "expect_flush(b, a, 'x+', name='flush')\n";
    let other = "expect_contact(b, a)\n";
    let failing = with(boxed, 3, flush);
    let unmeasured = with(drawn, 3, flush);
    let subjects = |source: &str| -> Vec<(&'static str, Option<String>)> {
        (report(source).issues.iter())
            .filter(|issue| issue.kind.starts_with("expectation"))
            .map(|issue| (issue.kind, issue.subject.clone()))
            .collect()
    };
    let named = Some("flush".to_owned());
    assert_eq!(subjects(&failing), [(FAILED, named.clone())]);
    assert_eq!(subjects(&unmeasured), [(UNMEASURABLE, named)]);

    let no_face = "not checked: flush: a measure names a part or face the model does not have";
    let deleted = "not checked: the condition \"flush\" is not stated";
    let mut wrong = Vec::new();
    for (what, kind, before, after, change, side) in [
        (
            "face gone",
            FAILED,
            failing.clone(),
            unmeasured.clone(),
            NotComparable,
            [None, Some(no_face)],
        ),
        (
            "face gone, told as an error",
            UNMEASURABLE,
            failing.clone(),
            unmeasured.clone(),
            Added,
            [Some(""), None],
        ),
        (
            "face there again",
            FAILED,
            unmeasured.clone(),
            failing.clone(),
            NotComparable,
            [Some(no_face), None],
        ),
        (
            "face there again, no longer an error",
            UNMEASURABLE,
            unmeasured.clone(),
            failing.clone(),
            Removed,
            [None, Some("")],
        ),
        (
            "put right",
            FAILED,
            failing.clone(),
            with(boxed, 0, flush),
            Removed,
            [None, Some("")],
        ),
        (
            "another face named",
            UNMEASURABLE,
            unmeasured.clone(),
            with(drawn, 0, &flush.replace("x+", "segment2")),
            Removed,
            [None, Some("")],
        ),
        (
            "another face named, no name given",
            UNMEASURABLE,
            unmeasured.replace(", name='flush'", ""),
            with(drawn, 0, "expect_flush(b, a, 'segment2')\n"),
            Removed,
            [None, Some("")],
        ),
        (
            "deleted",
            UNMEASURABLE,
            unmeasured.clone(),
            with(drawn, 3, ""),
            NotComparable,
            [None, Some(deleted)],
        ),
        (
            "deleted, another one stays",
            UNMEASURABLE,
            with(drawn, 3, &format!("{flush}{other}")),
            with(drawn, 3, other),
            NotComparable,
            [None, Some(deleted)],
        ),
        (
            "stated",
            UNMEASURABLE,
            with(drawn, 3, ""),
            unmeasured.clone(),
            Added,
            [Some(""), None],
        ),
    ] {
        let changes = between(&before, &after);
        let rows = told(&changes, kind);
        let as_told = matches!(&rows[..], [(told, was, is)] if *told == change
            && side[0].is_none_or(|side| was == side) && side[1].is_none_or(|side| is == side));
        if !as_told {
            wrong.push((what, rows));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");

    // The name such a condition is given holds those of its parts.
    let renames = Renames::from([("b".to_owned(), "c".to_owned())]);
    let unnamed = |source: &str| source.replace(", name='flush'", "");
    let after = unnamed(&unmeasured).replace("box('b'", "box('c'");
    let changes = ReportChanges::between(&report(&unnamed(&failing)), &renames, &report(&after));
    let rows = told(&changes, FAILED);
    assert_eq!(rows.len(), 1, "{changes:#?}");
    assert_eq!(rows[0].0, NotComparable, "{rows:#?}");
    assert!(
        rows[0].2.contains("face the model does not have"),
        "{rows:#?}"
    );
}

/// Review run 1999: a piece that fitted no stock read as put right by an edit that
/// only deleted the `stock()`.
#[test]
fn a_piece_no_longer_laid_on_stock_is_not_told_as_put_right() {
    use ChangeKind::{Added, NotComparable, Removed};
    const KIND: &str = "cutting_unplaced";
    let bar = |stock: &str, length: i32, more: &str| {
        format!("{stock}box('b', ({length}, 60, 120), material='KVH', grounded=True{more})\n")
    };
    let kvh = "bar_stock('KVH', [6000], kerf=4)\n";
    let long = bar(kvh, 6500, "");
    let sheet = |stock: &str, attributes: &str| {
        format!("{stock}box('b', (2300, 1200, 15), material='OSB', grounded=True{attributes})\n")
    };
    let (grained, plain) = (
        "sheet_stock('OSB', [(2500, 1250)], grain=True)\n",
        "sheet_stock('OSB', [(2500, 1250)])\n",
    );
    let across = ", attributes={'grain': 'y'}";
    let laid = sheet(grained, across);
    let no_stock =
        "not checked: no stock() is declared for \"KVH\", so no cutting plan lays it out";
    let not_made = "not checked: the part is bought or left out of production(), so no cutting plan lays it out";
    let turns =
        "not checked: whether b fits with its grain along the sheet; nothing holds it that way";
    let made = "production(tags=['made'])\nbox('x', (10, 10, 10), at=(0, 900, 0), grounded=True, tags=['made'])\n";
    let mut wrong = Vec::new();
    for (what, before, after, says) in [
        ("stock deleted", &long, bar("", 6500, ""), Some(no_stock)),
        (
            "stock deleted, and shorter",
            &long,
            bar("", 5500, ""),
            Some(no_stock),
        ),
        (
            "of a material without stock",
            &long,
            long.replace("material='KVH'", "material='C24'"),
            Some("not checked: no stock() is declared for \"C24\", so no cutting plan lays it out"),
        ),
        (
            "of no material",
            &long,
            long.replace("material='KVH', ", ""),
            Some("not checked: the part has no material, so no cutting plan lays it out"),
        ),
        (
            "left out of production",
            &long,
            format!("{made}{long}"),
            Some(not_made),
        ),
        (
            "bought",
            &long,
            bar(kvh, 6500, ", attributes={'designation': 'beam'}"),
            Some(not_made),
        ),
        (
            "longer stock",
            &long,
            bar(&kvh.replace("6000", "7000"), 6500, ""),
            None,
        ),
        ("shorter", &long, bar(kvh, 5500, ""), None),
        ("grain not kept", &laid, sheet(plain, across), Some(turns)),
        ("no grain", &laid, sheet(grained, ""), Some(turns)),
        (
            "grain the other way",
            &laid,
            sheet(grained, ", attributes={'grain': 'x'}"),
            None,
        ),
        (
            "larger sheets",
            &laid,
            sheet(&grained.replace("1250", "2400"), across),
            None,
        ),
    ] {
        // Asked to keep the grain, a piece fails by the edit; put on stock at last,
        // it may have been too long before.
        let back = says.filter(|says| *says != turns);
        for (from, to, says, side) in [(before, &after, says, 1), (&after, before, back, 0)] {
            let rows = told(&between(from, to), KIND);
            let expected = match (says, side) {
                (Some(_), _) => NotComparable,
                (None, 1) => Removed,
                (None, _) => Added,
            };
            let right = matches!(&rows[..], [(change, was, is)] if *change == expected
                && if side == 1 { is } else { was } == says.unwrap_or_default());
            if !right {
                wrong.push((what, side, rows));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");

    // The part is called otherwise after the edit, or before it.
    let renames = Renames::from([("b".to_owned(), "c".to_owned())]);
    let called = |source: &str| report(&source.replace("box('b'", "box('c'"));
    for (before, after) in [
        (&long, bar("", 6500, "")),
        (&bar("", 6500, ""), long.clone()),
    ] {
        let changes = ReportChanges::between(&report(before), &renames, &called(&after));
        let rows = told(&changes, KIND);
        assert_eq!(rows.len(), 1, "{changes:#?}");
        assert_eq!(rows[0].0, NotComparable, "{rows:#?}");
    }
    // A part that is gone is cut from nothing.
    let other = "box('x', (10, 10, 10), at=(0, 900, 0), grounded=True)\n";
    let gone = told(&between(&format!("{long}{other}"), other), KIND);
    assert_eq!(gone.len(), 1, "{gone:#?}");
    assert_eq!(gone[0].0, Removed, "{gone:#?}");
}

/// Review run 1999: so did a problem of the loads by an edit that only deleted
/// what declared them.
#[test]
fn a_load_no_longer_declared_is_not_told_as_put_right() {
    use ChangeKind::{Added, NotComparable, Removed};
    let path = "load_path(only=['frame'], carriers=['pad'])\n";
    let weight = "self_weight(['frame', 'steel'])\n";
    let point = "area_load('point', kind='imposed', kn_m2=2, on=['pad'], source='test')\n";
    let beam = "material_weight('steel', kg_m3=7850, source='test')
timber_design({'C24': 'C24'})
box('post a', (100, 100, 2000), material='C24', grounded=True)
box('post b', (100, 100, 2000), at=(3900, 0, 0), material='C24', grounded=True)
box('beam', (4000, 100, 160), at=(0, 0, 2000), material='C24', tags=['frame'])
";
    let block =
        "box('block', (100, 637, 1000), at=(1950, 0, 1000), material='steel', tags=['steel'])\n";
    let hung = format!("{path}{weight}{beam}{block}");
    let edge = "box('pad', (300, 40, 50), at=(1800, 20, 2160), material='C24', tags=['pad'])\n";
    let on_edge = format!("{path}{weight}{point}{beam}{edge}");
    // Braced by a batten from a block smaller than it is deep.
    let small = format!(
        "{path}{point}timber_design({{'GL24h': 'GL24h'}})
box('post a', (100, 80, 2000), material='GL24h', grounded=True)
box('post b', (100, 80, 2000), at=(5800, 0, 0), material='GL24h', grounded=True)
box('beam', (5900, 80, 400), at=(0, 0, 2000), material='GL24h', tags=['frame'])
box('pad', (300, 80, 50), at=(2800, 0, 2400), material='GL24h', tags=['pad'])
box('wall', (50, 10, 10), at=(500, 1000, 2390), material='GL24h', grounded=True)
box('batten', (50, 1100, 50), at=(500, 0, 2400), material='GL24h')
joint('batten', 'wall', kind='screw')
joint('batten', 'beam', kind='screw')
box('stand', (5900, 600, 2390), at=(0, 800, 0), material='GL24h', grounded=True)
joint('wall', 'stand', kind='screw')
"
    );
    let no_path = "not checked: no load_path() is declared, so no loads are calculated";
    let mut wrong = Vec::new();
    for (what, kind, before, after, says, back) in [
        (
            "path deleted",
            "load_unassigned",
            &hung,
            hung.replace(path, ""),
            Some(no_path),
            Some(no_path),
        ),
        (
            "weight of the block deleted",
            "load_unassigned",
            &hung,
            hung.replace(", 'steel'])\nm", "])\nm"),
            Some("not checked: no self_weight() or area_load() loads block"),
            None,
        ),
        (
            "all weight deleted",
            "load_unassigned",
            &hung,
            hung.replace(weight, ""),
            Some("not checked: no self_weight() or area_load() loads block"),
            None,
        ),
        (
            "joined",
            "load_unassigned",
            &hung,
            format!("{hung}joint('block', 'beam', kind='screw')\n"),
            None,
            None,
        ),
        (
            "area load deleted",
            "area_load_edge_on",
            &on_edge,
            on_edge.replace(point, ""),
            Some("not checked: the area load \"point\" is not stated"),
            None,
        ),
        (
            "path of the pad deleted",
            "area_load_edge_on",
            &on_edge,
            on_edge.replace(path, ""),
            Some(no_path),
            Some(no_path),
        ),
        (
            "laid flat",
            "area_load_edge_on",
            &on_edge,
            on_edge.replace("(300, 40, 50)", "(300, 80, 50)"),
            None,
            None,
        ),
        (
            "load put on a flat board",
            "area_load_edge_on",
            &on_edge,
            on_edge.replace("on=['pad']", "on=['slab']")
                + "box('slab', (300, 100, 20), at=(500, 0, 2160), material='C24', tags=['slab'])\n",
            None,
            None,
        ),
        (
            "beam no member",
            "anchorage_small",
            &small,
            small.replace("only=['frame']", "only=['pad']"),
            Some("not checked: beam is in no load_path()"),
            None,
        ),
        (
            "a larger anchorage",
            "anchorage_small",
            &small,
            small
                .replace(
                    "(50, 10, 10), at=(500, 1000, 2390)",
                    "(50, 10, 800), at=(500, 1000, 1600)",
                )
                .replace("(5900, 600, 2390)", "(5900, 600, 1600)"),
            None,
            None,
        ),
    ] {
        for (from, to, says, side) in [(before, &after, says, 1), (&after, before, back, 0)] {
            let rows = told(&between(from, to), kind);
            let expected = match (says, side) {
                (Some(_), _) => NotComparable,
                (None, 1) => Removed,
                (None, _) => Added,
            };
            let right = matches!(&rows[..], [(change, was, is)] if *change == expected
                && if side == 1 { is } else { was } == says.unwrap_or_default());
            if !right {
                wrong.push((what, side, rows));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");

    // The part is called otherwise after the edit.
    let renames = Renames::from([("block".to_owned(), "crate".to_owned())]);
    let called = |source: &str| report(&source.replace("box('block'", "box('crate'"));
    let unloaded = hung.replace(weight, "self_weight(['frame'])\n");
    let joined = format!("{hung}joint('crate', 'beam', kind='screw')\n");
    for (after, change) in [(&unloaded, NotComparable), (&joined, Removed)] {
        let changes = ReportChanges::between(&report(&hung), &renames, &called(after));
        let rows = told(&changes, "load_unassigned");
        assert_eq!(rows.len(), 1, "{changes:#?}");
        assert_eq!(rows[0].0, change, "{rows:#?}");
    }

    // `run` of these tests leaves out every weight not counted.
    let light = format!(
        "{path}{point}{beam}box('pad', (300, 100, 50), at=(1800, 0, 2160), material='C24', tags=['pad'])\n"
    );
    let direct = |source: &str| {
        ketchup_program::run("changes.star", source, &BTreeMap::new())
            .unwrap()
            .1
    };
    let left_out = "not checked: weight_left_out() leaves out the own weight of beam";
    for (after, change, says) in [
        (
            format!("{light}weight_left_out(['frame', 'pad'], reason='test')\n"),
            NotComparable,
            left_out,
        ),
        (
            format!("{light}self_weight(['frame', 'pad'])\n"),
            Removed,
            "",
        ),
        (light.replace(path, ""), NotComparable, no_path),
    ] {
        let changes = ReportChanges::between(&direct(&light), &Renames::new(), &direct(&after));
        let rows = told(&changes, "own_weight_uncounted");
        assert_eq!(rows.len(), 1, "{changes:#?}");
        assert_eq!((rows[0].0, rows[0].2.as_str()), (change, says), "{rows:#?}");
    }
}
