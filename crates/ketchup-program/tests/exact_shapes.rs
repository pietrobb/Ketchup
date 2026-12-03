//! Checks take the exact answer for pairs whose boxes misstate their solids,
//! and a face pushed outward grows the part's box.
use ketchup_program::{
    COLLISION_UNVERIFIED, ExactPair, ExactShapes, RelationKind, Report, exact_candidates, run,
};

/// A disc seat (radius 150, 20 thick) on one 30 x 30 leg whose corner is at
/// (`x`, `x`): the boxes always touch, the disc only when the leg is under it.
fn seat_on_leg(x: f64) -> String {
    format!(
        "seat = revolve(\"seat\", profile = [(0, 0), (150, 0), (150, 20), (0, 20)], \
         axis = [(0, 0), (0, 1)], at = (0, 0, 400))\n\
         rotate(seat, axis = (1, 0, 0), angle = 90)\n\
         leg = box(\"leg\", (30, 30, 400), at = ({x}, {x}, 0))\n\
         expect_contact(seat, leg)\n"
    )
}

fn checked(source: &str) -> (ketchup_program::Evaluated, Report) {
    run("test.star", source, &Default::default()).expect("the program evaluates")
}

fn kinds(report: &Report) -> Vec<&str> {
    report.issues.iter().map(|issue| issue.kind).collect()
}

#[test]
fn boxes_alone_take_a_leg_under_the_corner_of_a_round_seat_as_support() {
    let (evaluated, report) = checked(&seat_on_leg(120.0));
    assert!(kinds(&report).is_empty(), "{:#?}", report.issues);
    assert_eq!(
        exact_candidates(&evaluated.model)
            .into_iter()
            .collect::<Vec<_>>(),
        ["leg", "seat"]
    );
}

#[test]
fn a_part_checked_against_others_is_apart_from_them_without_one_answer_per_pair() {
    let mut exact = ExactShapes::default();
    exact.checked_against(
        ["seat".to_owned()],
        ["seat", "leg", "rail"].map(String::from),
    );
    let touching = ExactPair {
        distance_mm: Some(0.0),
        ..ExactPair::default()
    };
    exact.insert("rail", "seat", touching);
    assert_eq!(exact.pair("leg", "seat"), Some(ExactPair::default()));
    assert_eq!(exact.pair("seat", "rail"), Some(touching));
    // Neither was checked, or the other part was not among those checked.
    assert_eq!(exact.pair("leg", "rail"), None);
    assert_eq!(exact.pair("seat", "hidden"), None);
    let wire = serde_json::to_string(&exact).unwrap();
    assert_eq!(serde_json::from_str::<ExactShapes>(&wire).unwrap(), exact);
}

/// Review 2026-11-26 R1126ac-PG-1200: a joint allowing a gap, between parts the
/// exact check skipped as apart (no distance), is still without contact when
/// their boxes are further apart than it allows: solids are no closer.
#[test]
fn a_joint_to_a_part_the_exact_check_skipped_as_apart_is_without_contact() {
    let source = seat_on_leg(120.0).replace("expect_contact(seat, leg)\n", "")
        + "door = box(\"door\", (30, 30, 400), at = (250, 0, 0))\n\
           joint(seat, door, kind = \"hinge\", max_gap = 3)\n";
    let (evaluated, mut report) = checked(&source);
    assert!(
        kinds(&report).contains(&"joint_without_contact"),
        "{:#?}",
        report.issues
    );
    let mut exact = ExactShapes::default();
    exact.checked_against(
        ["seat".to_owned()],
        ["seat", "leg", "door"].map(String::from),
    );
    exact.insert(
        "seat",
        "leg",
        ExactPair {
            distance_mm: Some(0.0),
            ..ExactPair::default()
        },
    );
    report.apply_refined(ketchup_program::refine(&evaluated.model, &exact));
    let joint = report
        .issues
        .iter()
        .find(|issue| issue.kind == "joint_without_contact")
        .unwrap_or_else(|| panic!("{:#?}", report.issues));
    assert_eq!(joint.parts, ["seat", "door"]);
}

#[test]
fn an_exact_gap_at_the_corner_leaves_the_round_seat_floating() {
    let (evaluated, mut report) = checked(&seat_on_leg(120.0));
    let mut exact = ExactShapes::default();
    // The leg's inner corner (120, 120) is 169.7 mm from the axis.
    exact.insert(
        "seat",
        "leg",
        ExactPair {
            distance_mm: Some(19.7),
            ..ExactPair::default()
        },
    );
    report.apply_refined(ketchup_program::refine(&evaluated.model, &exact));
    assert_eq!(
        kinds(&report),
        ["expectation_failed", "floating_part"],
        "{:#?}",
        report.issues
    );
    assert!(report.issues[0].message.contains("measured 19.7"));
    assert_eq!(report.issues[1].parts, ["seat"]);
    let relation = &report.relations[0];
    assert_eq!(relation.kind, RelationKind::Gap);
    assert_eq!(relation.gap_mm, Some(19.7));
    assert!(!relation.approx);
}

/// PRG-5 (review 2026-10-15): exact solids follow the boxes' contact rule.
/// A common solid no thicker than `CONTACT_FIT_MM` is touching, not a
/// collision; a thicker one, or one of unknown thickness, is a collision.
#[test]
fn a_sliver_of_common_volume_is_contact_like_a_sliver_of_box_overlap() {
    let source = seat_on_leg(60.0).replace("(30, 30, 400)", "(30, 30, 400.5)");
    let refined = |common_volume_mm3, common_thickness_mm| {
        let (evaluated, mut report) = checked(&source);
        let mut exact = ExactShapes::default();
        exact.insert(
            "leg",
            "seat",
            ExactPair {
                common_volume_mm3,
                common_thickness_mm,
                distance_mm: Some(0.0),
                ..ExactPair::default()
            },
        );
        report.apply_refined(ketchup_program::refine(&evaluated.model, &exact));
        report
    };
    // A 30 x 30 x 0.005 slab.
    let sliver = refined(4.5, 0.005);
    assert!(kinds(&sliver).is_empty(), "{:#?}", sliver.issues);
    assert_eq!(sliver.relations[0].kind, RelationKind::Touch);
    let collision = ["collision", "expectation_failed"];
    assert_eq!(kinds(&refined(450.0, 0.5)), collision);
    assert_eq!(kinds(&refined(4.5, 0.0)), collision);
}

#[test]
fn an_exact_contact_patch_reports_its_true_area() {
    let (evaluated, mut report) = checked(&seat_on_leg(60.0));
    let mut exact = ExactShapes::default();
    exact.insert(
        "leg",
        "seat",
        ExactPair {
            contact_area_mm2: 900.0,
            distance_mm: Some(0.0),
            ..ExactPair::default()
        },
    );
    report.apply_refined(ketchup_program::refine(&evaluated.model, &exact));
    assert!(kinds(&report).is_empty(), "{:#?}", report.issues);
    let relation = &report.relations[0];
    assert_eq!(relation.kind, RelationKind::Contact);
    assert_eq!(relation.area_mm2, Some(900.0));
    assert!(!relation.approx);
}

#[test]
fn apart_by_an_unmeasured_distance_leaves_the_expectation_unverified() {
    let (evaluated, mut report) = checked(&seat_on_leg(120.0));
    let mut exact = ExactShapes::default();
    exact.insert("seat", "leg", ExactPair::default());
    report.apply_refined(ketchup_program::refine(&evaluated.model, &exact));
    assert_eq!(
        kinds(&report),
        ["floating_part", "expectation_unverified"],
        "{:#?}",
        report.issues
    );
}

fn board(push: &str) -> String {
    format!(
        "board = extrude(\"board\", distance = 18, profile = [\
         [\"bottom\", [0, 0], [100, 0]], [\"slope\", [100, 0], [0, 100]], \
         [\"left\", [0, 100], [0, 0]]])\n{push}"
    )
}

fn board_bounds(push: &str) -> ([f64; 3], [f64; 3]) {
    let (evaluated, _) = checked(&board(push));
    evaluated.model.parts[0].local_bounds()
}

#[test]
fn a_face_pushed_out_grows_the_box_where_its_neighbours_meet_it() {
    assert_eq!(board_bounds(""), ([0.0, 0.0, 0.0], [100.0, 100.0, 18.0]));
    // The bottom moves to y = -10; the slope, extended, meets it at x = 110.
    let (min, max) =
        board_bounds("push_pull(board, face = \"bottom\", distance = 10, name = \"p\")\n");
    assert_eq!(min.map(|v| (v * 1e9).round() / 1e9), [0.0, -10.0, 0.0]);
    assert_eq!(max.map(|v| (v * 1e9).round() / 1e9), [110.0, 100.0, 18.0]);
    assert_eq!(
        board_bounds("push_pull(board, face = \"end\", distance = 12, name = \"p\")\n").1,
        [100.0, 100.0, 30.0]
    );
    // Pulled in, the box shrinks with it (review 2026-10-24 WB-28).
    assert_eq!(
        board_bounds("push_pull(board, face = \"end\", distance = -6, name = \"p\")\n").1,
        [100.0, 100.0, 12.0]
    );
}

#[test]
fn a_part_grown_by_push_pull_into_a_neighbour_goes_to_the_exact_check() {
    // Before, the box ignored the raised top and never saw the cube.
    let (_, report) = checked(&board(
        "push_pull(board, face = \"end\", distance = 12, name = \"raise\")\n\
         c = box(\"c\", (10, 10, 20), at = (10, 10, 20))\n",
    ));
    assert!(
        kinds(&report).contains(&COLLISION_UNVERIFIED),
        "{:#?}",
        report.issues
    );
}

#[test]
fn machined_boxes_use_the_measured_gap_instead_of_the_uncut_box() {
    for machining in [
        "hole(p, 'z+', at=(50,50), diameter=20, depth=12)",
        "pocket(p, 'z+', rect=(40,40,60,60), depth=12)",
    ] {
        let (evaluated, mut report) = checked(&format!(
            "p=box('p',(100,100,18))\n{machining}\n\
             q=box('q',(4,4,4),at=(48,48,10))\nexpect_gap(p,q,4)\n"
        ));
        assert_eq!(
            exact_candidates(&evaluated.model)
                .into_iter()
                .collect::<Vec<_>>(),
            ["p", "q"],
            "{machining}"
        );
        let mut exact = ExactShapes::default();
        exact.insert(
            "p",
            "q",
            ExactPair {
                distance_mm: Some(4.0),
                ..ExactPair::default()
            },
        );
        report.apply_refined(ketchup_program::refine(&evaluated.model, &exact));
        assert!(
            !kinds(&report).iter().any(|kind| matches!(
                *kind,
                "expectation_failed" | "collision" | COLLISION_UNVERIFIED
            )),
            "{machining}: {:#?}",
            report.issues
        );
    }
}
