use super::*;
use crate::helix::Helix;
use std::f64::consts::{FRAC_PI_2, TAU};

const UP: Option<Point> = Some([0.0, 0.0, 1.0]);

/// Turns about z, `pitch_mm` apart.
fn coil(radius_mm: f64, pitch_mm: f64, turns: f64) -> Vec<MitrePiece> {
    let coil = Helix {
        origin_mm: [0.0; 3],
        axis: [0.0, 0.0, 1.0],
        radius_mm,
        pitch_mm,
        turns,
        start_angle_degrees: 0.0,
        left_handed: false,
    };
    (coil.cubic_beziers().unwrap().into_iter())
        .map(|curve| MitrePiece {
            straight: false,
            length_mm: radius_mm * FRAC_PI_2,
            directions: [0.0, 1.0].map(|t| normalize(curve.derivative(t)).unwrap()),
            spans: curve.points.to_vec(),
            axis: None,
        })
        .collect()
}

fn circle(radius: f64) -> Vec<SectionPiece> {
    [[radius, -radius], [-radius, radius]]
        .map(|[start, end]| SectionPiece::Arc {
            start: [start, 0.0],
            end: [end, 0.0],
            center: [0.0, 0.0],
            clockwise: false,
        })
        .to_vec()
}

fn polygon(corners: &[[f64; 2]]) -> Vec<SectionPiece> {
    (corners.iter().zip(corners.iter().cycle().skip(1)))
        .map(|(start, end)| SectionPiece::Line([*start, *end]))
        .collect()
}

fn rectangle([u0, v0]: [f64; 2], [u1, v1]: [f64; 2]) -> Vec<SectionPiece> {
    polygon(&[[u0, v0], [u1, v0], [u1, v1], [u0, v1]])
}

/// Lines through `points`, their corners rounded with `bend`.
fn rounded(points: &[Point], bend: f64) -> Vec<MitrePiece> {
    let way = |from: Point, to: Point| normalize(sub(to, from)).unwrap();
    let mut pieces = Vec::new();
    let mut from = points[0];
    for (index, corner) in points.iter().enumerate().skip(1) {
        let along = way(points[index - 1], *corner);
        let next = points.get(index + 1).map(|next| way(*corner, *next));
        let turn = next.map_or(0.0, |next| dot(along, next).acos());
        let cut = bend * (turn / 2.0).tan();
        let to = sub(*corner, scale(along, cut));
        pieces.push(MitrePiece {
            straight: true,
            length_mm: distance(from, to),
            directions: [along; 2],
            spans: vec![from, to],
            axis: None,
        });
        if let Some(next) = next {
            let inward = normalize(sub(next, scale(along, dot(along, next)))).unwrap();
            from = add(*corner, scale(next, cut));
            pieces.push(MitrePiece {
                straight: false,
                length_mm: bend * turn,
                directions: [along, next],
                spans: vec![to, add(to, scale(inward, bend)), from],
                axis: normalize(cross(along, next)),
            });
        }
    }
    pieces
}

/// The pieces that lie in each other.
fn legs(path: &[MitrePiece], up: Option<Point>, section: &[SectionPiece]) -> [usize; 2] {
    match self_overlap(path, up, section) {
        Some(SelfOverlap::Legs { pieces, .. }) => pieces,
        other => panic!("pieces of the path lie in each other: {other:?}"),
    }
}

#[test]
fn a_coil_may_be_wound_close_but_not_through_itself() {
    let wire = circle(2.5);
    for up in [UP, None] {
        assert_eq!(self_overlap(&coil(20.0, 5.0, 3.0), up, &wire), None);
        let Some(SelfOverlap::Legs { pieces, at_mm }) =
            self_overlap(&coil(20.0, 4.9, 3.0), up, &wire)
        else {
            panic!("the turns lie in each other");
        };
        assert_eq!(pieces, [0, 4]);
        assert!((at_mm[0].hypot(at_mm[1]) - 20.0).abs() < 1.0, "{at_mm:?}");
    }
}

/// A wire square to its helix is slanted to the next turn and a few micrometres in it.
#[test]
fn a_tight_spring_may_be_wound_as_close_as_its_wire_is_thick() {
    for (radius, wire) in [(3.0, 1.0), (4.0, 2.0), (5.0, 2.0), (10.0, 2.0)] {
        let path = coil(radius, wire, 3.0);
        assert_eq!(self_overlap(&path, None, &circle(wire / 2.0)), None);
        let path = coil(radius, 0.97 * wire, 3.0);
        assert_eq!(legs(&path, None, &circle(wire / 2.0)), [0, 4]);
    }
    // A square wire turns on its way round without `up`, so its corners do run into the next
    // turn.
    let square = rectangle([-2.5; 2], [2.5; 2]);
    let path = coil(20.0, 5.0, 3.0);
    assert_eq!(self_overlap(&path, UP, &square), None);
    assert_eq!(legs(&path, None, &square), [0, 4]);
}

/// A rail 50 wide and 80 high that rises less over a leg than it is high.
#[test]
fn a_sloped_rail_kept_upright_runs_round_a_bend() {
    let rail = rectangle([-25.0, -40.0], [25.0, 40.0]);
    for heading in 0..8 {
        let (sine, cosine) = (f64::from(heading) * TAU / 8.0 + 0.1).sin_cos();
        let at = |x: f64, y: f64, z: f64| [x * cosine - y * sine, x * sine + y * cosine, z];
        for fall in [-10.0, 5.0, 20.0, 100.0] {
            let path = rounded(
                &[
                    at(0.0, 0.0, 0.0),
                    at(1000.0, 0.0, fall),
                    at(1000.0, 800.0, 1.8 * fall),
                ],
                100.0,
            );
            assert_eq!(self_overlap(&path, UP, &rail), None, "{heading} {fall}");
        }
    }
    // A ramp that crosses its own first leg above it, and one that runs into that.
    let ramp = |height: f64| {
        let corners = [
            [0.0, 0.0, 0.0],
            [2000.0, 0.0, 100.0],
            [2000.0, 1000.0, 150.0],
            [1000.0, 1000.0, 200.0],
            [1000.0, -1000.0, height],
        ];
        rounded(&corners, 100.0)
    };
    // The first leg is at 50 where the last one crosses it halfway down.
    assert_eq!(self_overlap(&ramp(100.0), UP, &rail), None);
    assert_eq!(legs(&ramp(30.0), UP, &rail), [0, 6]);
}

/// The section is looked at every 2.5 mm where the legs are near each other, not every 30.
#[test]
fn long_legs_that_cross_are_found_wherever_they_do() {
    let section = rectangle([-5.0; 2], [5.0; 2]);
    let crossing = |long: f64, share: f64, height: f64| {
        let corners = [
            [0.0, 0.0, 0.0],
            [long, 0.0, 0.0],
            [long, 2000.0, 0.0],
            [long * share, 2000.0, height],
            [long * share, -2000.0, height],
        ];
        rounded(&corners, 100.0)
    };
    for long in [10_000.0, 30_000.0, 300_000.0] {
        for share in [0.123, 0.41037, 0.5003, 0.7123] {
            let path = crossing(long, share, 8.0);
            assert_eq!(legs(&path, None, &section), [0, 6], "{long} {share}");
            assert_eq!(
                self_overlap(&crossing(long, share, 10.0), None, &section),
                None
            );
        }
    }
}

/// A section wholly beyond the middle of an arc goes round it as one before it does.
#[test]
fn a_section_beyond_the_middle_of_a_bend_does_not_run_into_itself() {
    let quarter = rounded(
        &[[-10.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 20.0, 0.0]],
        10.0,
    );
    let [before, bend, _] = &quarter[..] else {
        panic!("a line, an arc and a line");
    };
    let beyond = rectangle([-30.0, -5.0], [-20.0, 5.0]);
    let bend = std::slice::from_ref(bend);
    assert_eq!(self_overlap(bend, None, &beyond), None);
    let touching = rectangle([-30.0, -5.0], [-10.0, 5.0]);
    assert_eq!(self_overlap(bend, None, &touching), None);
    let across = rectangle([-30.0, -5.0], [-9.0, 5.0]);
    assert!(matches!(
        self_overlap(bend, None, &across),
        Some(SelfOverlap::TightBend { piece: 0, .. })
    ));
    // It goes back round the bend, into what the line before it makes.
    let path = [before.clone(), bend[0].clone()];
    assert_eq!(legs(&path, None, &beyond), [0, 1]);
}

/// The calculation of a program waits for this, twice for each solid.
#[test]
#[ignore = "perf: release timing budget, runs nightly"]
fn perf_a_long_spring_is_looked_through_at_once() {
    let mut rounded_square = Vec::new();
    for turn in 0..4 {
        let turned = |[u, v]: [f64; 2]| (0..turn).fold([u, v], |[u, v], _| [-v, u]);
        rounded_square.push(SectionPiece::Line([[1.0, -0.7], [1.0, 0.7]].map(turned)));
        rounded_square.push(SectionPiece::Arc {
            start: turned([1.0, 0.7]),
            end: turned([0.7, 1.0]),
            center: turned([0.7, 0.7]),
            clockwise: false,
        });
    }
    let toothed = polygon(
        &(0..256_u32)
            .map(|step| {
                let (sine, cosine) = (f64::from(step) * TAU / 256.0).sin_cos();
                let radius = if step % 2 == 0 { 1.0 } else { 0.9 };
                [radius * cosine, radius * sine]
            })
            .collect::<Vec<_>>(),
    );
    for section in [circle(1.0), rounded_square, toothed] {
        for (radius, pitch) in [(10.0, 3.0), (100.0, 3.0), (500.0, 10.0)] {
            let path = coil(radius, pitch, 16.0);
            let started = std::time::Instant::now();
            assert_eq!(self_overlap(&path, UP, &section), None);
            let took = started.elapsed();
            assert!(took.as_secs_f64() < 1.5, "{radius} {pitch}: {took:?}");
        }
    }
}
