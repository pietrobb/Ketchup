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
    // Support is taken from the boxes; a stated contact is not met by them.
    assert_eq!(
        kinds(&report),
        ["expectation_unverified"],
        "{:#?}",
        report.issues
    );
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

/// Review run 1755: a joint the boxes reach across but the solids perhaps do
/// not is unverified until they are measured, and then judged by the distance.
/// The exit code says the same (review run 1851: unverified exited 0).
#[test]
fn a_joint_the_boxes_do_not_settle_is_unverified_until_it_is_measured() {
    let post = "post = box('post', (60, 60, 800), grounded = True)\n";
    let trimmed = format!("{post}trim(post, (0, 0, 700), (0, 0, 1))\n");
    let drilled = format!("{post}hole(post, 'z+', at = (30, 30), diameter = 8, depth = 20)\n");
    let joined = |post: &str, z: f64, max_gap: f64| {
        checked(&format!(
            "{post}beam = box('beam', (60, 60, 60), at = (0, 0, {z}), grounded = True)\n\
             joint(post, beam, kind = 'fixed', max_gap = {max_gap})\n"
        ))
    };
    let joint_kinds = |report: &Report| {
        let mut found = kinds(report);
        found.retain(|kind| kind.starts_with("joint_"));
        found.into_iter().map(str::to_owned).collect::<Vec<_>>()
    };
    let far = &["joint_without_contact"][..];
    let code = |said: &[&str]| match said {
        [] => 0,
        ["joint_unverified"] => 3,
        _ => 1,
    };
    for (post, z, max_gap, said, open) in [
        (&trimmed, 802.0, 3.0, &["joint_unverified"][..], true),
        (&trimmed, 800.0, 0.0, &["joint_unverified"], true),
        (&trimmed, 804.0, 3.0, far, true),
        (&drilled, 802.0, 3.0, &[], false),
        (&drilled, 800.0, 0.0, &[], false),
        (&drilled, 804.0, 3.0, far, false),
        (&post.to_owned(), 802.0, 3.0, &[], false),
        (&post.to_owned(), 804.0, 3.0, far, false),
    ] {
        let (evaluated, report) = joined(post, z, max_gap);
        let at = format!("{post} {z} {max_gap}: {:#?}", report.issues);
        assert_eq!(joint_kinds(&report), said, "{at}");
        assert_eq!(report.exit_code(), code(said), "{at}");
        // Only what the boxes leave open is asked of the exact solids.
        let asked = ketchup_program::exact::distance_pairs(&evaluated.model);
        assert_eq!(!asked.is_empty(), open, "{asked:?} {at}");
        // The gap of the boxes is only the least one of a trimmed post.
        if said == far {
            let apart = if open {
                "are at least 4 mm apart"
            } else {
                "are 4 mm apart"
            };
            assert!(
                (report.issues.iter()).any(|issue| issue.message.contains(apart)),
                "{at}"
            );
            let relation = &report.relations[0];
            assert_eq!((relation.gap_mm, relation.approx), (Some(4.0), open));
        }
    }
    let (evaluated, unmeasured) = joined(&trimmed, 802.0, 3.0);
    for (distance_mm, said) in [
        (None, &["joint_unverified"][..]),
        (Some(102.0), &["joint_without_contact"]),
        (Some(2.0), &[]),
    ] {
        let mut exact = ExactShapes::default();
        let pair = ExactPair {
            distance_mm,
            ..ExactPair::default()
        };
        exact.insert("post", "beam", pair);
        let mut report = unmeasured.clone();
        report.apply_refined(ketchup_program::refine(&evaluated.model, &exact));
        assert_eq!(joint_kinds(&report), said, "{distance_mm:?}");
        assert_eq!(report.exit_code(), code(said), "{distance_mm:?}");
    }
    let (evaluated, unmeasured) = joined(&trimmed, 804.0, 3.0);
    for (distance_mm, said, gap) in [
        (None, "are at least 4 mm apart", (Some(4.0), true)),
        (Some(104.0), "are 104 mm apart", (Some(104.0), false)),
    ] {
        let mut exact = ExactShapes::default();
        let pair = ExactPair {
            distance_mm,
            ..ExactPair::default()
        };
        exact.insert("post", "beam", pair);
        let mut report = unmeasured.clone();
        report.apply_refined(ketchup_program::refine(&evaluated.model, &exact));
        assert_eq!(joint_kinds(&report), far, "{distance_mm:?}");
        assert!(
            (report.issues.iter()).any(|issue| issue.message.contains(said)),
            "{said}: {:#?}",
            report.issues
        );
        let relation = &report.relations[0];
        assert_eq!((relation.gap_mm, relation.approx), gap);
    }
}

/// Boxes turned to each other are as far apart as their nearest edges, not as
/// the one axis that separates them: here 3 mm along x and along z.
#[test]
fn a_joint_between_turned_boxes_takes_their_distance() {
    for (max_gap, apart) in [(3.5, true), (4.3, false)] {
        let (_, report) = checked(&format!(
            "a = box('a', (100, 100, 100), grounded = True)\n\
             b = box('b', (100, 100, 100), at = (103, 50, 103), grounded = True)\n\
             rotate(b, axis = (0, 0, 1), angle = -45)\n\
             joint(a, b, kind = 'fixed', max_gap = {max_gap})\n"
        ));
        let said: Vec<_> = (report.issues.iter())
            .filter(|issue| issue.kind.starts_with("joint_"))
            .map(|issue| (issue.kind, issue.message.contains("4.243 mm apart")))
            .collect();
        let expected: &[_] = if apart {
            &[("joint_without_contact", true)]
        } else {
            &[]
        };
        assert_eq!(said, expected, "{:#?}", report.issues);
    }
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

/// Two triangles 0.5 mm apart along their slanted faces, in boxes that overlap
/// by 50 mm.
fn slanted(condition: &str) -> String {
    let corner = std::f64::consts::FRAC_1_SQRT_2;
    format!(
        "a = extrude(\"a\", distance = 50, profile = [(0, 0), (100, 0), (0, 100)])\n\
         b = extrude(\"b\", distance = 50, profile = [(100, 100), ({corner}, 100), (100, {corner})])\n\
         {condition}\n"
    )
}

/// Review run 1752: without an exact answer the overlap of the boxes was given
/// as the measured distance, with the advice to move a part by it.
#[test]
fn boxes_are_never_given_as_the_measured_distance_of_shaped_solids() {
    for condition in [
        "expect_gap(a, b, 0.5)",
        "expect_contact(a, b)",
        "expect(\"apart\", terms = [(-1, (\"distance\", a, b))], op = \"<=\", value = -0.5)",
        "expect(\"area\", terms = [(1, (\"contact_area\", a, b))], op = \">\", value = 0)",
    ] {
        let (_, report) = checked(&slanted(condition));
        let stated: Vec<_> = (report.issues.iter())
            .filter(|issue| issue.kind.starts_with("expectation"))
            .collect();
        assert_eq!(stated.len(), 1, "{condition}: {:#?}", report.issues);
        assert_eq!(stated[0].kind, "expectation_unverified", "{condition}");
        assert!(stated[0].message.contains("not measured"), "{stated:?}");
        assert!(stated[0].hint.contains("Do not move"), "{stated:?}");
        // Not a pass either (review run 1816).
        assert_eq!(report.exit_code(), 3, "{:#?}", report.issues);
    }
}

#[test]
fn boxes_settle_a_stated_distance_only_where_they_prove_it() {
    let stated = |other: &str, condition: &str| {
        let source = format!(
            "p = box(\"p\", (100, 100, 18))\n\
             hole(p, \"z+\", at = (50, 50), diameter = 20, depth = 12)\n\
             q = box(\"q\", {other})\n{condition}\n"
        );
        let (_, report) = checked(&source);
        (report.issues.into_iter())
            .filter(|issue| issue.kind.starts_with("expectation"))
            .map(|issue| (issue.kind, issue.message))
            .collect::<Vec<_>>()
    };
    let at_least = "expect(\"free\", terms = [(1, (\"distance\", p, q))], op = \">=\", value = 30)";
    let contact = "expect_contact(p, q, face = \"z-\")";
    // A peg over the hole: no nearer than the boxes, but perhaps further.
    let peg = |gap: f64| format!("(4, 4, 4), at = (48, 48, {})", 18.0 + gap);
    assert_eq!(stated(&peg(40.0), at_least), []);
    for (gap, condition, count) in [
        (20.0, at_least, 1),
        (40.0, "expect_gap(p, q, 40)", 1),
        (0.0, contact, 2),
    ] {
        let open = stated(&peg(gap), condition);
        assert_eq!(open.len(), count, "{condition}: {open:?}");
        assert!(
            open.iter().all(|issue| issue.0 == "expectation_unverified"),
            "{condition}: {open:?}"
        );
    }
    let far = stated(&peg(40.0), "expect_gap(p, q, 30)");
    assert_eq!(far[0].0, "expectation_failed");
    assert!(far[0].1.contains("at least 40 mm"), "{far:?}");
    assert_eq!(stated(&peg(40.0), contact)[0].0, "expectation_failed");
    // A board over it: one hole cannot remove the whole facing side.
    let board = |gap: f64| format!("(100, 100, 18), at = (0, 0, {})", 18.0 + gap);
    assert_eq!(stated(&board(40.0), "expect_gap(p, q, 40)"), []);
    assert_eq!(stated(&board(0.0), contact), []);
    let short = stated(&board(20.0), at_least);
    assert_eq!(short[0].0, "expectation_failed");
    assert!(short[0].1.contains("measured 20 mm"), "{short:?}");
    // Nor what these boxes share.
    let deep = stated(&board(-10.0), "expect_gap(p, q, 1)");
    assert_eq!(deep[0].0, "expectation_failed");
    assert!(deep[0].1.contains("overlap by at least"), "{deep:?}");
    assert!(!deep[0].1.contains("measured"), "{deep:?}");
}

/// The depth to which the boxes overlap is not that of the solids.
#[test]
fn a_measured_overlap_of_shaped_solids_fails_by_its_volume() {
    let (evaluated, mut report) = checked(&slanted("expect_gap(a, b, 0.5)"));
    let mut exact = ExactShapes::default();
    exact.insert(
        "a",
        "b",
        ExactPair {
            common_volume_mm3: 9900.0,
            common_thickness_mm: 1.4,
            distance_mm: Some(0.0),
            ..ExactPair::default()
        },
    );
    report.apply_refined(ketchup_program::refine(&evaluated.model, &exact));
    let failed = (report.issues.iter())
        .find(|issue| issue.kind == "expectation_failed")
        .unwrap_or_else(|| panic!("{:#?}", report.issues));
    assert!(
        failed.message.contains("overlap by 9900 mm\u{b3}"),
        "{failed:?}"
    );
    assert!(!failed.message.contains("measured"), "{failed:?}");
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
