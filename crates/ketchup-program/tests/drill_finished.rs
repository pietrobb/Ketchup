//! Review run 1754: the hole checks measure the finished part. A 30 mm board
//! trimmed to 18 mm was drilled as if it were still 30 mm thick, so a 20 mm
//! blind hole passed and a right 18 mm through hole was an error.
use ketchup_program::model::ProgramOperation;
use ketchup_program::run;
use std::collections::BTreeMap;

/// The issues on holes as (kind, message).
fn holes(source: &str) -> Vec<(&'static str, String)> {
    let (_, report) = run("test.star", source, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}\n{source}"));
    (report.issues.into_iter())
        .filter(|issue| issue.kind.contains("hole"))
        .map(|issue| (issue.kind, issue.message))
        .collect()
}

fn kinds(source: &str) -> Vec<&'static str> {
    holes(source).into_iter().map(|(kind, _)| kind).collect()
}

const BLIND_20: &str = "hole(p, 'z+', at = (100, 50), diameter = 8, depth = 20)\n";
const BLIND_16: &str = "hole(p, 'z+', at = (100, 50), diameter = 8, depth = 16)\n";
const BLIND_12: &str = "hole(p, 'z+', at = (100, 50), diameter = 8, depth = 12)\n";
const THROUGH_18: &str =
    "hole(p, 'z+', at = (100, 50), diameter = 8, depth = 18, through = True)\n";
const THROUGH_16: &str =
    "hole(p, 'z+', at = (100, 50), diameter = 8, depth = 16, through = True)\n";

/// Boards 18 mm thick from z = 12 to 30, however they came to be so.
#[test]
fn a_board_cut_to_18_mm_is_drilled_as_one_of_18_mm() {
    let thick = "p = box('p', (200, 100, 30), grounded = True)\n";
    let control = "p = box('p', (200, 100, 18), at = (0, 0, 12), grounded = True)\n";
    let boards = [
        control.to_owned(),
        format!("{thick}trim(p, (0, 0, 12), (0, 0, -1))\n"),
        format!("{thick}p = split(p, (0, 0, 12), (0, 0, 1))\n"),
        format!("{thick}pocket(p, 'z-', rect = (0, 0, 200, 100), depth = 12)\n"),
        format!(
            "{thick}subtract(p, box('t', (300, 200, 62), at = (-50, -50, -50), tool = True))\n"
        ),
        format!(
            "{thick}intersect(p, box('t', (300, 200, 62), at = (-50, -50, 12), tool = True))\n"
        ),
        format!(
            "{control}union(p, box('t', (20, 20, 40), at = (0, 0, -10), tool = True))\ntrim(p, (0, 0, 12), (0, 0, -1))\n"
        ),
    ];
    for board in boards {
        let said = |hole: &str| holes(&format!("{board}{hole}"));
        let blind = said(BLIND_20);
        assert_eq!(blind.len(), 1, "{board}{blind:?}");
        assert_eq!(blind[0].0, "hole_breaks_through", "{board}{blind:?}");
        assert!(blind[0].1.contains("only 18 mm thick"), "{board}{blind:?}");
        let thin = said(BLIND_16);
        assert_eq!(thin.len(), 1, "{board}{thin:?}");
        assert_eq!(thin[0].0, "hole_wall_too_thin", "{board}{thin:?}");
        assert!(thin[0].1.contains("leaving 2 mm"), "{board}{thin:?}");
        assert_eq!(said(BLIND_12), [], "{board}");
        assert_eq!(said(THROUGH_18), [], "{board}");
        let shallow = said(THROUGH_16);
        assert_eq!(shallow.len(), 1, "{board}{shallow:?}");
        assert_eq!(shallow[0].0, "through_hole_too_shallow", "{board}");
        assert!(shallow[0].1.contains("spans 18 mm"), "{board}{shallow:?}");
    }
}

/// The hole may come before the trim, and the trim may take the face it was
/// drilled from.
#[test]
fn the_order_of_hole_and_trim_and_a_trimmed_entry_do_not_matter() {
    let thick = "p = box('p', (200, 100, 30), grounded = True)\n";
    let trim = "trim(p, (0, 0, 12), (0, 0, -1))\n";
    assert_eq!(
        kinds(&format!("{thick}{BLIND_20}{trim}")),
        ["hole_breaks_through"]
    );
    assert_eq!(kinds(&format!("{thick}{THROUGH_18}{trim}")), [""; 0]);
    // 12 mm off the entry side: a 20 mm hole goes 8 mm into the 18 left.
    let top = "trim(p, (0, 0, 18), (0, 0, 1))\n";
    assert_eq!(kinds(&format!("{thick}{BLIND_20}{top}")), [""; 0]);
    let turned =
        "mirror(p, axis = 'z')\nrotate(p, axis = (1, 2, 3), angle = 31, pivot = (0, 0, 0))\n";
    assert_eq!(
        kinds(&format!("{thick}{BLIND_20}{trim}{turned}")),
        ["hole_breaks_through"]
    );
    assert_eq!(
        kinds(&format!("{thick}{THROUGH_18}{trim}{turned}")),
        [""; 0]
    );
}

/// A slanted trim leaves another thickness at each hole: 30 mm at x = 0 down
/// to 10 mm at x = 200.
#[test]
fn a_slanted_trim_is_measured_where_the_hole_is() {
    let wedge = "p = box('p', (200, 100, 30), grounded = True)\n\
                 trim(p, (0, 0, 0), (1, 0, -10))\n";
    let hole = |x: f64, depth: f64, through: &str| {
        kinds(&format!(
            "{wedge}hole(p, 'z+', at = ({x}, 50), diameter = 8, depth = {depth}, through = {through})\n"
        ))
    };
    assert_eq!(hole(150.0, 17.0, "False"), ["hole_breaks_through"]);
    assert_eq!(hole(50.0, 17.0, "False"), [""; 0]);
    // 15 mm on the axis, 15.4 mm on the rim's thicker side.
    assert_eq!(hole(150.0, 15.0, "True"), ["through_hole_too_shallow"]);
    assert_eq!(hole(150.0, 16.0, "True"), [""; 0]);
}

/// A recess made by a boolean is one as pocket() makes it (owner 2026-11-23):
/// a blind hole may end in it, but not leave the part.
#[test]
fn a_blind_hole_may_end_in_a_recess_a_tool_made() {
    let board = "p = box('p', (200, 100, 30), grounded = True)\n";
    for tool in [
        "box('t', (20, 200, 60), at = (90, -50, -50), tool = True)",
        "place(extrude('t', profile = [['a', (10, 0), (-10, 0), {'center': (0, 0)}], ['b', (-10, 0), (10, 0), {'center': (0, 0)}]], distance = 300, tool = True), origin = (100, 200, 0), z = (0, -1, 0), x = (1, 0, 0))",
    ] {
        let source = format!("{board}subtract(p, {tool})\n");
        assert_eq!(kinds(&format!("{source}{BLIND_20}")), [""; 0], "{tool}");
        assert_eq!(
            kinds(&format!(
                "{source}hole(p, 'z+', at = (100, 50), diameter = 8, depth = 30)\n"
            )),
            ["hole_breaks_through"],
            "{tool}"
        );
    }
}

/// What is not followed is said to be, unless the hole is right or wrong
/// whatever the shape: past the whole body, or too near its far side.
#[test]
fn a_thickness_not_known_is_unverified_not_a_pass() {
    let board = "p = box('p', (200, 100, 30), grounded = True)\n";
    let hollow = format!("{board}shell(p, thickness = 5, open = ['z-'])\n");
    let said = holes(&format!("{hollow}{BLIND_12}{BLIND_20}{THROUGH_18}"));
    assert_eq!(said.len(), 1, "{said:?}");
    assert_eq!(said[0].0, "hole_unverified");
    assert!(said[0].1.contains("h1, h2, h3"), "{said:?}");
    let sure = |depth: f64, through: &str| {
        kinds(&format!(
            "{hollow}hole(p, 'z+', at = (100, 50), diameter = 8, depth = {depth}, through = {through})\n"
        ))
    };
    assert_eq!(sure(30.0, "True"), [""; 0]);
    assert_eq!(sure(30.0, "False"), ["hole_breaks_through"]);
    assert_eq!(sure(28.0, "False"), ["hole_wall_too_thin"]);
    // A swept groove leaves a hole beside it known.
    let groove = format!(
        "{board}subtract(p, sweep('t', profile = [(-5, -5), (5, -5), (5, 5), (-5, 5)], \
         path = [(-10, 50, 0), (150, 50, 0), (210, 60, 0)], bend = 50, tool = True))\n"
    );
    assert_eq!(kinds(&format!("{groove}{BLIND_20}")), [""; 0]);
    assert_eq!(
        kinds(&format!(
            "{groove}hole(p, 'z+', at = (100, 50), diameter = 8, depth = 26)\n"
        )),
        ["hole_unverified"]
    );
    assert_eq!(
        kinds(&format!(
            "{groove}hole(p, 'z+', at = (100, 20), diameter = 8, depth = 26)\n"
        )),
        [""; 0]
    );
}

/// A through hole crosses the leg it is drilled in, not all the profile.
#[test]
fn a_through_hole_spans_the_material_on_its_line() {
    let l = "p = extrude('p', profile = [(0, 0), (100, 0), (100, 18), (18, 18), (18, 100), (0, 100)], distance = 600, grounded = True)\n";
    let hole = |depth: f64| {
        kinds(&format!(
            "{l}hole(p, 'segment1', world = (60, 0, 300), diameter = 8, depth = {depth}, through = True)\n"
        ))
    };
    assert_eq!(hole(18.0), [""; 0]);
    assert_eq!(hole(16.0), ["through_hole_too_shallow"]);
}

/// A hole on a round side goes as deep as its axis does: the rim of a wide
/// shallow one meets the side below its end.
#[test]
fn a_shallow_hole_in_a_round_bar_is_no_break_through() {
    for bar in [
        "p = extrude('p', profile = [['a', (20, 0), (-20, 0), {'center': (0, 0)}], ['b', (-20, 0), (20, 0), {'center': (0, 0)}]], distance = 300, grounded = True)\n",
        "p = revolve('p', profile = [(0, 0), (20, 0), (20, 300), (0, 300)], axis = [(0, 0), (0, 1)], grounded = True)\n",
    ] {
        let (evaluated, _) = run("test.star", bar, &BTreeMap::new()).unwrap();
        let faces = evaluated.model.parts[0].face_frames();
        let side = (faces.iter())
            .find(|face| face.kind != ketchup_program::faces::FaceKind::Planar)
            .unwrap();
        let [u, v] = [0, 1].map(|i| (side.min[i] + side.max[i]) / 2.0);
        for (depth, expected) in [
            (5.0, vec![]),
            (30.0, vec![]),
            (40.0, vec!["hole_breaks_through"]),
        ] {
            let source = format!(
                "{bar}hole(p, '{}', at = ({u}, {v}), diameter = 30, depth = {depth})\n",
                side.name
            );
            assert_eq!(kinds(&source), expected, "{source}");
        }
    }
}

/// The library drills by the same measure, so its own holes keep to it.
#[test]
fn dowels_into_a_trimmed_board_leave_its_rest() {
    let source = "\
b = box('b', (600, 100, 30), at = (0, 0, 0), grounded = True)
trim(b, (0, 0, 12), (0, 0, -1))
s = box('s', (600, 18, 300), at = (0, 40, 30))
dowels(b, s, dowel = '8x35')
";
    let (evaluated, _) = run("test.star", source, &BTreeMap::new()).unwrap();
    let depths: Vec<f64> = (evaluated.model.part("b").unwrap().operations.iter())
        .filter_map(|operation| match operation {
            ProgramOperation::Hole(hole) => Some(hole.depth_mm),
            _ => None,
        })
        .collect();
    assert!(!depths.is_empty());
    assert!(depths.iter().all(|depth| *depth <= 12.0), "{depths:?}");
    assert_eq!(holes(source), []);
}

/// A drill need not reach through what the trim took away.
#[test]
fn a_drill_reaches_through_what_is_left() {
    let source = |reach: f64| {
        format!(
            "workshop(drills = [(8, {reach})])\n\
             p = box('p', (200, 100, 60), grounded = True)\n\
             trim(p, (0, 0, 42), (0, 0, -1))\n\
             hole(p, 'z+', at = (100, 50), diameter = 8, depth = 60, through = True)\n"
        )
    };
    let short = |reach: f64| {
        let (_, report) = run("test.star", &source(reach), &BTreeMap::new()).unwrap();
        (report.issues.into_iter())
            .filter(|issue| issue.kind == "tool_too_short")
            .map(|issue| issue.message)
            .collect::<Vec<_>>()
    };
    assert_eq!(short(20.0), Vec::<String>::new());
    let said = short(15.0);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("18 mm deep"), "{said:?}");
}
