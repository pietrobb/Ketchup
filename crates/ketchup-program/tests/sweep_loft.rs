//! `sweep()` along smooth paths and `loft()` through stacked sections.
use ketchup_program::model::{Part, ProgramPartBody, ProgramPathSegment};
use ketchup_program::path::{PolylineError, polyline};
use ketchup_program::run;
use std::collections::BTreeMap;

const RAIL: &str = "sweep(\"rail\", profile = [(-15, 0), (15, 0), (15, 20), (-15, 20)], \
                    path = [(0, 0, 0), (600, 0, 0), (600, 400, 0)], bend = 100)\n";

fn part(source: &str, name: &str) -> Part {
    let (model, _) = run("sweep.star", source, &BTreeMap::new()).unwrap();
    model.model.part(name).unwrap().clone()
}

fn error(source: &str) -> String {
    run("sweep.star", source, &BTreeMap::new())
        .unwrap_err()
        .message
}

fn path(part: &Part) -> &[ProgramPathSegment] {
    match &part.body {
        ProgramPartBody::Sweep { path, .. } => path,
        _ => panic!("not a sweep"),
    }
}

fn close(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|axis| (a[axis] - b[axis]).abs() < 1e-9)
}

#[test]
fn bend_rounds_a_path_corner_with_a_tangent_arc() {
    let rail = part(RAIL, "rail");
    let path = path(&rail);
    assert_eq!(path.len(), 3);
    assert!(close(path[0].end_mm, [500.0, 0.0, 0.0]), "{path:?}");
    let arc = path[1].arc.expect("the corner is an arc");
    assert!(close(arc.center_mm, [500.0, 100.0, 0.0]), "{arc:?}");
    assert!(close(arc.normal, [0.0, 0.0, 1.0]), "{arc:?}");
    assert!(close(path[2].start_mm, [600.0, 100.0, 0.0]), "{path:?}");
    assert!(close(path[2].end_mm, [600.0, 400.0, 0.0]), "{path:?}");
}

#[test]
fn the_swept_body_reaches_exactly_as_far_as_its_section_goes() {
    // Going +x the profile's u is -y and v is +z; after the quarter turn u is +x.
    let rail = part(RAIL, "rail");
    let (min, max) = rail.local_bounds();
    assert!(close(min, [0.0, -15.0, 0.0]), "{min:?}");
    assert!(close(max, [615.0, 400.0, 20.0]), "{max:?}");
    // Diagonally the outer edge of the bend (radius 115 about (500, 100)) leads.
    let diagonal = [
        std::f64::consts::FRAC_1_SQRT_2,
        -std::f64::consts::FRAC_1_SQRT_2,
        0.0,
    ];
    let expected = 400.0 * std::f64::consts::FRAC_1_SQRT_2 + 115.0;
    assert!(
        (rail.reach(diagonal) - expected).abs() < 1e-6,
        "{}",
        rail.reach(diagonal)
    );
}

#[test]
fn a_path_rising_vertically_stands_the_profile_in_the_floor_plane() {
    // Along +z the profile's u is -x and v is +y.
    let post = part(
        "sweep(\"post\", profile = [(0, 0), (30, 0), (30, 10), (0, 10)], \
         path = [(0, 0, 0), (0, 0, 500)])",
        "post",
    );
    let (min, max) = post.local_bounds();
    assert!(close(min, [-30.0, 0.0, 0.0]), "{min:?}");
    assert!(close(max, [0.0, 10.0, 500.0]), "{max:?}");
}

#[test]
fn explicit_segments_join_a_tangent_arc_through_a_point() {
    let s = (0.5_f64).sqrt();
    let hook = part(
        &format!(
            "sweep(\"hook\", profile = [(-5, -5), (5, -5), (5, 5), (-5, 5)], path = [\
             [(0, 0, 0), (100, 0, 0)], \
             [(100, 0, 0), (200, 100, 0), {{\"through\": ({}, {}, 0)}}]])",
            100.0 + 100.0 * s,
            100.0 - 100.0 * s
        ),
        "hook",
    );
    let arc = path(&hook)[1].arc.unwrap();
    assert!(close(arc.center_mm, [100.0, 100.0, 0.0]), "{arc:?}");
    let (_, max) = hook.local_bounds();
    assert!((max[0] - 205.0).abs() < 1e-6, "{max:?}");
}

#[test]
fn a_path_corner_or_a_kinked_arc_is_refused_with_the_fix() {
    let corner = error(
        "sweep(\"r\", profile = [(0, 0), (10, 0), (10, 10)], \
         path = [(0, 0, 0), (100, 0, 0), (100, 100, 0)])",
    );
    assert!(corner.contains("bend=<radius>"), "{corner}");
    let kink = error(
        "sweep(\"r\", profile = [(0, 0), (10, 0), (10, 10)], path = [\
         [(0, 0, 0), (100, 0, 0)], \
         [(100, 0, 0), (200, 0, 0), {\"through\": (150, 30, 0)}]])",
    );
    assert!(kink.contains("corner") && kink.contains("smooth"), "{kink}");
    let tight = error(
        "sweep(\"r\", profile = [(0, 0), (10, 0), (10, 10)], \
         path = [(0, 0, 0), (100, 0, 0), (100, 100, 0)], bend = 150)",
    );
    assert!(tight.contains("does not fit"), "{tight}");
}

#[test]
fn a_loft_tapers_between_its_sections_and_orders_them_upwards() {
    let leg = part(
        "loft(\"leg\", sections = [([(0, 0), (40, 0), (40, 40), (0, 40)], 0), \
         ([(8, 8), (32, 8), (32, 32), (8, 32)], 700)], at = (100, 0, 0))",
        "leg",
    );
    assert_eq!(leg.size_mm, [40.0, 40.0, 700.0]);
    let (min, max) = leg.world_bounds();
    assert!(close(min, [100.0, 0.0, 0.0]) && close(max, [140.0, 40.0, 700.0]));
    let unordered = error(
        "loft(\"leg\", sections = [([(0, 0), (40, 0), (40, 40)], 10), \
         ([(0, 0), (40, 0), (40, 40)], 10)])",
    );
    assert!(unordered.contains("above the previous"), "{unordered}");
    let cut = error(
        "leg = loft(\"leg\", sections = [([(0, 0), (40, 0), (40, 40)], 0), \
         ([(0, 0), (40, 0), (40, 40)], 50)])\n\
         cut(leg, profile = [(0, 0), (5, 0), (5, 5)], depth = 2, name = \"c\")",
    );
    assert!(cut.contains("subtract()"), "{cut}");
}

/// Měchenice MECH-7: a lofted membrane is hollowed open at its end sections;
/// a swept part still has no end faces to open.
#[test]
fn a_loft_shells_open_at_its_start_and_end_sections() {
    const SKIN: &str = "skin = loft(\"skin\", sections = [([(0, 0), (40, 0), (40, 40), (0, 40)], 0), \
                        ([(8, 8), (32, 8), (32, 32), (8, 32)], 300)])\n";
    let skin = part(
        &format!("{SKIN}shell(skin, thickness = 3, open = [\"start\", \"end\"])"),
        "skin",
    );
    assert_eq!(
        skin.exact_face_label("skin shell.start").unwrap(),
        "skin shell.start"
    );
    let side = error(&format!(
        "{SKIN}shell(skin, thickness = 3, open = [\"side\"])"
    ));
    assert!(side.contains("start") && side.contains("end"), "{side}");
    // Review 2026-11-04 (P3): the thickness was checked against the whole
    // part's 40 mm, not its smallest section's 24 mm, so 15 mm walls were
    // accepted and failed only in the exact kernel.
    let thick = error(&format!(
        "{SKIN}shell(skin, thickness = 15, open = [\"start\", \"end\"])"
    ));
    assert!(thick.contains("thinnest size 24 mm"), "{thick}");
    let swept = error(&format!(
        "{RAIL}shell(\"rail\", thickness = 2, open = [\"start\"])"
    ));
    assert!(swept.contains("swept"), "{swept}");
}

#[test]
fn a_point_path_refusal_names_its_kind_and_the_offending_point() {
    let flat = [[0.0, 0.0, 0.0], [100.0, 0.0, 0.0], [100.0, 100.0, 0.0]];
    assert_eq!(
        polyline(&flat[..1], None, false),
        Err(PolylineError::TooFewPoints)
    );
    assert_eq!(
        polyline(&flat, None, false),
        Err(PolylineError::SharpCorners { corners: 1 })
    );
    let back = [[0.0, 0.0, 0.0], [100.0, 0.0, 0.0], [50.0, 0.0, 0.0]];
    assert!(matches!(
        polyline(&back, Some(10.0), false),
        Err(PolylineError::Reverses { point: 2, at }) if at == [100.0, 0.0, 0.0]
    ));
    let Err(PolylineError::BendDoesNotFit {
        from_point: 1,
        needed_mm,
        side_mm,
        ..
    }) = polyline(&flat, Some(200.0), false)
    else {
        panic!("a 200 mm bend cannot fit a 100 mm side");
    };
    assert!(needed_mm > side_mm, "{needed_mm} <= {side_mm}");
}

/// A strip 20 wide and 15 high standing outside of a rectangle 400 x 300, and the way back.
fn moulding(at: f64, path: &str, more: &str) -> String {
    format!(
        "sweep(\"moulding\", profile = [({at}, 0), ({}, 0), ({}, 15), ({at}, 15)], \
         path = [{path}], {more})",
        at + 20.0,
        at + 20.0
    )
}

#[test]
fn a_flat_path_with_up_keeps_its_sharp_corners_and_is_mitred() {
    let ring = "(0, 0, 0), (400, 0, 0), (400, 300, 0), (0, 300, 0), (0, 0, 0)";
    let bounds = |at: f64, path: &str| {
        part(&moulding(at, path, "up = (0, 0, 2)"), "moulding").local_bounds()
    };
    let (min, max) = bounds(0.0, ring);
    assert!(
        close(min, [-20.0, -20.0, 0.0]) && close(max, [420.0, 320.0, 15.0]),
        "{min:?} {max:?}"
    );
    // Farther in, no point of the profile gets as far as the path.
    let (min, max) = bounds(-50.0, ring);
    assert!(
        close(min, [30.0, 30.0, 0.0]) && close(max, [370.0, 270.0, 15.0]),
        "{min:?} {max:?}"
    );
    // An open path ends square to its last side.
    let (min, max) = bounds(0.0, "(0, 0, 0), (400, 0, 0), (400, 300, 0)");
    assert!(
        close(min, [0.0, -20.0, 0.0]) && close(max, [420.0, 300.0, 15.0]),
        "{min:?} {max:?}"
    );
    let segments = "[(0, 0, 0), (400, 0, 0)], [(400, 0, 0), (400, 300, 0)]";
    assert_eq!(bounds(0.0, segments), (min, max));
}

#[test]
fn a_ring_of_points_has_its_closing_corner_rounded_like_the_others() {
    let ring = "(0, 0, 0), (400, 0, 0), (400, 300, 0), (0, 300, 0), (0, 0, 0)";
    let ring = part(&moulding(0.0, ring, "bend = 50"), "moulding");
    let pieces = path(&ring);
    assert_eq!(pieces.iter().filter(|piece| piece.arc.is_some()).count(), 4);
    assert_eq!(pieces[0].start_mm, pieces[pieces.len() - 1].end_mm);
    let along = pieces.iter().map(ProgramPathSegment::length).sum::<f64>();
    let expected = 1400.0 - 400.0 + 100.0 * std::f64::consts::PI;
    assert!((along - expected).abs() < 1e-9, "{along}");
}

#[test]
fn a_ring_typed_a_hair_open_is_closed_where_it_stays_a_path() {
    let last_of = |path_text: &str, more: &str| {
        let ring = part(&moulding(-20.0, path_text, more), "moulding");
        path(&ring).last().unwrap().clone()
    };
    let stadium = |end: &str, curve: &str| {
        let ring = format!(
            "[(0, 0, 0), (100, 0, 0)], \
             [(100, 0, 0), (100, 100, 0), {{\"center\": (100, 50, 0), \"normal\": (0, 0, 1)}}], \
             [(100, 100, 0), (0, 100, 0)], [(0, 100, 0), {end}, {curve}]"
        );
        last_of(&ring, "")
    };
    // Along the arc its end moves to the start of the ring; across it, it is no arc about
    // the centre given any more, and the ring stays as it was typed, as does one whose arc
    // would come in at an angle.
    let centre = "{\"center\": (0, 50, 0), \"normal\": (0, 0, 1)}";
    assert_eq!(stadium("(0.000005, 0, 0)", centre).end_mm, [0.0; 3]);
    let off = stadium(
        "(0, 0.005, 0)",
        "{\"center\": (0, 50.0025, 0), \"normal\": (0, 0, 1)}",
    );
    assert_eq!(off.end_mm, [0.0, 0.005, 0.0]);
    let through = stadium("(0, 0.005, 0)", "{\"through\": (-49.9975, 50.0025, 0)}");
    assert_eq!(through.end_mm, [0.0, 0.005, 0.0]);
    // Where the ring may turn sharply it is closed, and the arc is one through its new end.
    let segment = "[(0, 0, 0), (100, 0, 0)], [(100, 0, 0), (100, 60, 0)], \
                   [(100, 60, 0), (0, 60, 0)], [(0, 60, 0), (0.005, 0, 0)]";
    assert_eq!(last_of(segment, "up = (0, 0, 1)").end_mm, [0.0; 3]);
}

/// A kernel would build it and count twice what lies in itself.
#[test]
fn a_profile_too_wide_for_a_bend_says_how_much_too_wide() {
    // The strip lies to the right of a path that turns left, then with it to the left.
    let bent = |at: f64| moulding(at, "(0, 0, 0), (100, 0, 0), (100, 100, 0)", "bend = 12");
    let (min, max) = part(&bent(0.0), "moulding").local_bounds();
    assert!(close(min, [0.0, -20.0, 0.0]) && close(max, [120.0, 100.0, 15.0]));
    let refused = error(&bent(-20.0));
    assert!(
        refused.contains("segment 2 of the path bends with a radius of 12")
            && refused.contains("reaches 20")
            && refused.contains("larger bends"),
        "{refused}"
    );
}

/// An arc that ends a ring is an arc through the point the ring begins at.
#[test]
fn the_last_arc_of_a_ring_is_made_for_its_closed_end() {
    let half =
        |from: &str, to: &str, by: f64| format!("[{from}, {to}, {{\"through\": (50, {by}, 0)}}]");
    let circle = format!(
        "{}, {}",
        half("(0, 0, 0)", "(100, 0, 0)", -50.0),
        half("(100, 0, 0)", "(0.000005, 0, 0)", 50.0)
    );
    let ring = part(&moulding(-10.0, &circle, ""), "moulding");
    let last = &path(&ring)[1];
    let radius = |from: [f64; 3]| {
        let centre = last.arc.unwrap().center_mm;
        (from[0] - centre[0]).hypot(from[1] - centre[1])
    };
    assert_eq!(last.end_mm, [0.0; 3]);
    assert!((radius(last.start_mm) - radius(last.end_mm)).abs() < 1e-9);
}

#[test]
fn a_corner_that_cannot_be_mitred_says_what_to_change() {
    let refused = |at: f64, path: &str, more: &str| error(&moulding(at, path, more));
    let bent = "[(0, 0, 0), (100, 0, 0)], [(100, 0, 0), (100, 100, 0)]";
    let without_up = refused(0.0, bent, "");
    assert!(without_up.contains("up=[0.0, 0.0, 1.0]"), "{without_up}");
    let leaning = refused(0.0, bent, "up = (0, 1, 2)");
    assert!(
        leaning.contains("only in a flat path: pass up= square to it"),
        "{leaning}"
    );
    let back = refused(0.0, "(0, 0, 0), (100, 0, 0), (0, 10, 0)", "up = (0, 0, 1)");
    assert!(back.contains("up to 150°"), "{back}");
    let round = "[(0, 0, 0), (100, 0, 0)], [(100, 0, 0), (0, 0, 0), {\"through\": (50, 50, 0)}]";
    let round = refused(0.0, round, "up = (0, 0, 1)");
    assert!(round.contains("beside an arc"), "{round}");
    let step = "(0, 0, 0), (100, 0, 0), (100, 39, 0), (0, 39, 0)";
    let short = refused(-20.0, step, "up = (0, 0, 1)");
    assert!(
        short.contains("39.000 mm long") && short.contains("take 40.010 mm"),
        "{short}"
    );
}

/// The message names the segment as it was typed, though an arc of half a turn is two for the
/// kernel.
#[test]
fn a_path_that_is_none_says_where_and_why() {
    let hook = "[(0, 0, 0), (100, 0, 0)], \
                [(100, 0, 0), (100, 60, 0), {\"center\": (100, 30, 0), \"normal\": (0, 0, 1)}]";
    let cornered = error(&moulding(
        0.0,
        &format!("{hook}, [(100, 60, 0), (100, 200, 0)]"),
        "",
    ));
    assert!(
        cornered.contains("at [100.0, 60.0, 0.0]") && cornered.contains("90.0"),
        "{cornered}"
    );
    let tight = error(&moulding(-40.0, hook, ""));
    assert!(tight.contains("segment 2 of the path bends"), "{tight}");
    // The curve sets off along the line and comes back past its end on its way or at its end.
    let curve = |second: &str, end: &str| {
        let path = format!(
            "[(0, 0, 0), (100, 0, 0)], \
             [(100, 0, 0), {end}, {{\"controls\": [(110, 0, 0), {second}]}}]"
        );
        error(&moulding(0.0, &path, ""))
    };
    let turned = curve("(200, 300, 0)", "(50, 300, 0)");
    assert!(
        turned.contains("curve of path segment 2 turns back"),
        "{turned}"
    );
    let back = curve("(90, 300, 0)", "(120, 400, 0)");
    assert!(
        back.contains("doubles back at [100.0, 0.0, 0.0] after segment 1")
            && back.contains("shorter segments"),
        "{back}"
    );
}

/// Without `up` a square wire turns on its way round, so the corners of one turn run into the
/// next.
#[test]
fn a_square_spring_that_runs_into_itself_is_told_to_stand_upright() {
    let spring = |more: &str| {
        format!(
            "sweep(\"spring\", profile = [(-2.5, -2.5), (2.5, -2.5), (2.5, 2.5), (-2.5, 2.5)], \
             path = helix(radius = 20, pitch = 5, turns = 3){more})\n"
        )
    };
    let refused = error(&spring(""));
    assert!(
        refused.contains("runs into itself") && refused.contains("up=<its axis>"),
        "{refused}"
    );
    part(&spring(", up = (0, 0, 1)"), "spring");
}

const SPRING: &str = "sweep(\"spring\", profile = [(-1, -1), (1, -1), (1, 1), (-1, 1)], \
                      path = helix(radius = 20, pitch = 10, turns = 1))\n";

#[test]
fn helix_is_a_path_of_tangent_cubic_quarter_turns() {
    let spring = part(SPRING, "spring");
    let path = path(&spring);
    assert_eq!(path.len(), 4);
    assert!(
        path.iter()
            .all(|segment| segment.bezier.is_some() && segment.arc.is_none())
    );
    assert!(close(path[0].start_mm, [20.0, 0.0, 0.0]), "{path:?}");
    assert!(close(path[1].start_mm, [0.0, 20.0, 2.5]), "{path:?}");
    assert!(close(path[3].end_mm, [20.0, 0.0, 10.0]), "{path:?}");
    for pair in path.windows(2) {
        assert_eq!(pair[0].end_mm, pair[1].start_mm);
    }
    // One turn of a 20 mm helix rising 10 mm is sqrt((2 pi 20)^2 + 10^2) long.
    let expected = (std::f64::consts::TAU * 20.0).hypot(10.0);
    let total: f64 = path.iter().map(ProgramPathSegment::length).sum();
    assert!((total - expected).abs() < 0.1, "{total} vs {expected}");
}

#[test]
fn a_profile_swept_along_a_helix_reaches_just_past_its_turns() {
    // The 2 mm square stays within its half diagonal of the helix.
    let (min, max) = part(SPRING, "spring").local_bounds();
    for (value, low, high) in [
        (max[0], 21.0, 21.5),
        (max[1], 21.0, 21.5),
        (min[0], -21.5, -21.0),
        (min[1], -21.5, -21.0),
        (min[2], -1.5, -0.9),
        (max[2], 10.9, 11.5),
    ] {
        assert!((low..=high).contains(&value), "{min:?} {max:?}");
    }
}

#[test]
fn helix_refuses_more_quarter_turns_than_a_path_holds() {
    let message = error("p = helix(radius = 5, pitch = 1, turns = 17)\n");
    assert!(message.contains("68 quarter turns"), "{message}");
    assert!(error("p = helix(radius = 0, pitch = 1, turns = 1)\n").contains("must be positive"));
}

#[test]
fn a_thread_swept_with_up_reaches_its_tip_radius_and_end_caps() {
    // With up the tooth stays in the axial section: tip 0.8 mm outside the
    // 4.2 mm path on every turn, base corners 0.65 mm above and below its ends.
    let thread = part(
        "sweep(\"thread\", profile = v_thread(depth = 0.8, width = 1.3), \
         path = helix(radius = 4.2, pitch = 1.5, turns = 12), up = (0, 0, 1))\n",
        "thread",
    );
    let (min, max) = thread.local_bounds();
    for (value, expected) in [
        (max[0], 5.0),
        (min[0], -5.0),
        (max[1], 5.0),
        (min[1], -5.0),
        (min[2], -0.65),
        (max[2], 18.65),
    ] {
        assert!((value - expected).abs() < 3e-3, "{min:?} {max:?}");
    }
    let ProgramPartBody::Sweep { up, .. } = thread.body else {
        panic!("not a sweep");
    };
    assert_eq!(up, Some([0.0, 0.0, 1.0]));
}

#[test]
fn up_must_be_a_direction_off_the_path() {
    let profile = "profile = [(-1, -1), (1, -1), (1, 1), (-1, 1)]";
    let message = error(&format!(
        "sweep(\"s\", {profile}, path = [(0, 0, 0), (0, 0, 9)], up = (0, 0, 0))\n"
    ));
    assert!(message.contains("non-zero direction"), "{message}");
    let message = error(&format!(
        "sweep(\"s\", {profile}, path = [(0, 0, 0), (9, 0, 0)], up = (2, 0, 0))\n"
    ));
    assert!(
        message.contains("path segment 1 runs along up"),
        "{message}"
    );
}
