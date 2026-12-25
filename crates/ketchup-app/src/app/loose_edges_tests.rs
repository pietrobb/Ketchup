//! Which outline a line or an arc closes with the loose ones (R1223og-DR-G3).

use super::*;
use std::f64::consts::PI;

fn at(x: f64, y: f64) -> Vec3 {
    Vec3::new(x, y, 0.0)
}

fn line(start: Vec3, end: Vec3) -> EdgeCurve {
    EdgeCurve::line([start, end])
}

fn arc(start: Vec3, middle: Vec3, end: Vec3) -> EdgeCurve {
    EdgeCurve {
        ends: [start, end],
        middle: Some(middle),
    }
}

/// The curve stood on a slope, far from the origin.
fn sloped(curve: EdgeCurve) -> EdgeCurve {
    let (sin, cos) = 0.6_f64.sin_cos();
    let (turn_sin, turn_cos) = 0.3_f64.sin_cos();
    let place = |point: Vec3| {
        let (x, y, z) = (point.x, point.y * cos, point.y * sin);
        let turned = Vec3::new(x * turn_cos - y * turn_sin, x * turn_sin + y * turn_cos, z);
        turned + Vec3::new(8_300.0, -2_150.0, 640.0)
    };
    EdgeCurve {
        ends: curve.ends.map(place),
        middle: curve.middle.map(place),
    }
}

/// The area of the outline `new` closes with `edges`, and how many of them it takes.
#[track_caller]
fn closed(edges: &[EdgeCurve], new: EdgeCurve) -> (f64, usize) {
    match close_with(edges, &new, None) {
        Closing::Outline(outline) => {
            assert_eq!(outline.segments.len(), outline.used.len() + 1);
            for (index, segment) in outline.segments.iter().enumerate() {
                let next = &outline.segments[(index + 1) % outline.segments.len()];
                assert_eq!(segment.end_mm(), next.start_mm(), "one point per corner");
            }
            (area(&outline.segments), outline.used.len())
        }
        Closing::Open => panic!("stays open"),
        Closing::NoFace(refusal) => panic!("{refusal:?}"),
    }
}

fn area(segments: &[ProfileSegment]) -> f64 {
    let points = (segments.iter())
        .flat_map(|segment| {
            let mut points = profile_segment_polyline(segment, 4096).unwrap();
            points.pop();
            points
        })
        .collect::<Vec<_>>();
    (points.iter().zip(points.iter().cycle().skip(1)))
        .map(|(a, b)| (a[0] * b[1] - a[1] * b[0]) / 2.0)
        .sum::<f64>()
        .abs()
}

#[track_caller]
fn refused(edges: &[EdgeCurve], new: EdgeCurve) -> ShapeRefusal {
    match close_with(edges, &new, None) {
        Closing::NoFace(refusal) => refusal,
        Closing::Open => panic!("stays open"),
        Closing::Outline(_) => panic!("closes"),
    }
}

/// A 40 x 30 rectangle with its corners rounded by 10, as eight edges.
fn rounded() -> Vec<EdgeCurve> {
    let r = 10.0 * (1.0 - std::f64::consts::FRAC_1_SQRT_2);
    vec![
        line(at(10.0, 0.0), at(30.0, 0.0)),
        arc(at(30.0, 0.0), at(40.0 - r, r), at(40.0, 10.0)),
        line(at(40.0, 20.0), at(40.0, 10.0)),
        arc(at(40.0, 20.0), at(40.0 - r, 30.0 - r), at(30.0, 30.0)),
        line(at(30.0, 30.0), at(10.0, 30.0)),
        arc(at(0.0, 20.0), at(r, 30.0 - r), at(10.0, 30.0)),
        line(at(0.0, 20.0), at(0.0, 10.0)),
        arc(at(0.0, 10.0), at(r, r), at(10.0, 0.0)),
    ]
}

#[test]
fn lines_and_arcs_close_in_any_order_and_direction_on_any_plane() {
    let expected = 1200.0 - 400.0 + PI * 100.0;
    for place in [|curve| curve, sloped] {
        let edges = rounded().into_iter().map(place).collect::<Vec<_>>();
        for last in 0..edges.len() {
            let mut others = edges.clone();
            let new = others.remove(last);
            // Beside them, one that leads nowhere and one out of the plane.
            others.insert(2, place(line(at(30.0, 30.0), at(60.0, 45.0))));
            others.push(line(new.ends[0], new.ends[0] + Vec3::new(1.0, 2.0, 50.0)));
            for new in [new, new.reversed()] {
                let (area, used) = closed(&others, new);
                assert!((area - expected).abs() < 1.0e-3, "{area}");
                assert_eq!(used, 7);
            }
        }
    }
}

#[test]
fn an_arc_and_a_line_or_two_arcs_are_enough() {
    let upper = arc(at(-10.0, 0.0), at(0.0, 10.0), at(10.0, 0.0));
    let lower = arc(at(10.0, 0.0), at(0.0, -10.0), at(-10.0, 0.0));
    let chord = line(at(-10.0, 0.0), at(10.0, 0.0));
    for (edges, new, expected) in [
        ([upper], chord, PI * 50.0),
        ([chord], upper, PI * 50.0),
        ([lower], upper, PI * 100.0),
    ] {
        for place in [|curve| curve, sloped] {
            let (area, used) = closed(&edges.map(place), place(new));
            assert!((area - expected).abs() < 1.0e-3, "{area}");
            assert_eq!(used, 1);
        }
    }
}

/// A side made of three pieces, the middle one drawn last.
#[test]
fn a_line_between_two_others_on_its_own_line_closes() {
    let edges = [
        line(at(0.0, 0.0), at(10.0, 0.0)),
        line(at(20.0, 0.0), at(30.0, 0.0)),
        line(at(30.0, 0.0), at(30.0, 20.0)),
        line(at(30.0, 20.0), at(0.0, 0.0)),
    ];
    for place in [|curve| curve, sloped] {
        let new = place(line(at(10.0, 0.0), at(20.0, 0.0)));
        let (area, used) = closed(&edges.map(place), new);
        assert!((area - 300.0).abs() < 1.0e-6, "{area}");
        assert_eq!(used, 4);
    }
}

/// The last edge of a wire box closes the side in the plane it is drawn in.
#[test]
fn of_two_faces_the_one_in_the_plane_drawn_in_is_made() {
    let up = |point: Vec3| point + Vec3::new(0.0, 0.0, 15.0);
    let [a, b, c, d] = [at(0.0, 0.0), at(20.0, 0.0), at(20.0, 10.0), at(0.0, 10.0)];
    let edges = [
        line(b, c),
        line(c, d),
        line(d, a),
        line(b, up(b)),
        line(up(b), up(a)),
        line(up(a), a),
    ];
    for (plane, area_there) in [(PrincipalPlane::Xy, 200.0), (PrincipalPlane::Xz, 300.0)] {
        let plane = ShapePlane {
            frame: WorkplaneFrame::principal(plane),
            on_face: false,
        };
        let Closing::Outline(outline) = close_with(&edges, &line(a, b), Some(plane)) else {
            panic!("closes")
        };
        assert!((area(&outline.segments) - area_there).abs() < 1.0e-9);
    }
}

#[test]
fn edges_that_cross_or_leave_their_plane_make_no_face() {
    let [a, b, c, d] = [at(0.0, 0.0), at(20.0, 20.0), at(20.0, 0.0), at(0.0, 20.0)];
    let bow_tie = [line(a, b), line(b, c), line(c, d)];
    assert_eq!(refused(&bow_tie, line(d, a)), ShapeRefusal::Crosses);
    // The arc bulges past the line across it.
    let through = [
        line(at(0.0, 0.0), at(20.0, 0.0)),
        line(at(20.0, 0.0), at(10.0, 5.0)),
        line(at(10.0, 5.0), at(0.0, 5.0)),
    ];
    let bulging = arc(at(0.0, 5.0), at(2.0, 2.5), at(0.0, 0.0));
    assert_eq!(closed(&through, bulging).1, 3);
    let bulging = arc(at(0.0, 5.0), at(14.0, 2.5), at(0.0, 0.0));
    assert_eq!(refused(&through, bulging), ShapeRefusal::Crosses);
    let raised = Vec3::new(0.0, 20.0, 9.0);
    let bent = [line(a, c), line(c, b), line(b, raised)];
    assert_eq!(refused(&bent, line(raised, a)), ShapeRefusal::NotFlat);
}

#[test]
fn edges_on_one_line_and_edges_that_lead_nowhere_close_nothing() {
    let [a, b, c] = [at(0.0, 0.0), at(10.0, 0.0), at(25.0, 0.0)];
    assert_eq!(
        refused(&[line(a, b), line(b, c)], line(c, a)),
        ShapeRefusal::NoArea
    );
    let open = |edges: &[EdgeCurve], new| {
        assert!(matches!(close_with(edges, &new, None), Closing::Open));
    };
    open(&[], line(a, b));
    open(&[line(a, b)], line(b, at(10.0, 10.0)));
    // An end that is almost there is not there.
    let edges = [line(a, b), line(b, at(10.0, 10.0))];
    open(&edges, line(at(10.0, 10.0), at(0.0, 0.02)));
    assert_eq!(closed(&edges, line(at(10.0, 10.0), at(0.0, 0.005))).1, 2);
}

#[test]
fn an_edge_runs_as_another_with_the_same_ends_and_the_same_bulge() {
    let [a, b] = [at(0.0, 0.0), at(10.0, 0.0)];
    let bulging = |height: f64| arc(a, at(5.0, height), b);
    assert!(line(a, b).runs_as(&line(b, a)));
    assert!(bulging(3.0).runs_as(&bulging(3.0).reversed()));
    assert!(!bulging(3.0).runs_as(&bulging(-3.0)));
    assert!(!bulging(3.0).runs_as(&line(a, b)));
    assert!(!line(a, b).runs_as(&line(a, at(10.0, 1.0))));
}
