//! A solid that lies in itself has no volume to speak of: what the pipe makes of a bend
//! tighter than its section, or of legs that lie in each other, is refused. Legs that only
//! touch are not.
use crate::mitred_sweep::{Point, UP, arc, flat, lines, outline, sweep};
use ketchup_exact::{ExactOpOutput, PlanarProfileSegment, SpatialProfileSegment};
use ketchup_geometry::helix::Helix;
use std::f64::consts::PI;

fn circle([u, v]: [f64; 2], radius: f64) -> Vec<PlanarProfileSegment> {
    let ends = [[u + radius, v], [u - radius, v]];
    [ends, [ends[1], ends[0]]]
        .map(|[start_mm, end_mm]| PlanarProfileSegment::CircularArc {
            start_mm,
            end_mm,
            center_mm: [u, v],
            clockwise: false,
        })
        .to_vec()
}

fn rectangle(width: f64, height: f64) -> Vec<PlanarProfileSegment> {
    let (u, v) = (width / 2.0, height / 2.0);
    outline(&[[-u, -v], [u, -v], [u, v], [-u, v]])
}

/// Out along x, a quarter turn of `radius` to the left, on along y.
fn bend(radius: f64) -> Vec<SpatialProfileSegment> {
    let mut path = flat(&[[0.0, 0.0], [100.0, 0.0]]);
    path.push(arc([100.0, 0.0], [100.0 + radius, radius], [100.0, radius]));
    path.extend(flat(&[
        [100.0 + radius, radius],
        [100.0 + radius, 100.0 + radius],
    ]));
    path
}

/// 200 mm out, round with radius 30 and back `apart` beside the first leg.
fn hook(apart: f64) -> Vec<SpatialProfileSegment> {
    let mut path = flat(&[[0.0, 0.0], [200.0, 0.0]]);
    // Half a turn to 60 mm away, then an S down to `apart`.
    path.push(arc([200.0, 0.0], [230.0, 30.0], [200.0, 30.0]));
    path.push(arc([230.0, 30.0], [200.0, 60.0], [200.0, 30.0]));
    let drop = 60.0 - apart;
    let along = (120.0 * drop - drop * drop).sqrt();
    let middle = [200.0 - along / 2.0, 60.0 - drop / 2.0];
    let end = [200.0 - along, apart];
    path.push(arc([200.0, 60.0], middle, [200.0, 30.0]));
    path.push(SpatialProfileSegment::CircularArc {
        start_mm: [middle[0], middle[1], 0.0],
        end_mm: [end[0], end[1], 0.0],
        center_mm: [end[0], apart + 30.0, 0.0],
        normal: [0.0, 0.0, 1.0],
        clockwise: true,
    });
    path.extend(flat(&[end, [20.0, apart]]));
    path
}

/// A circle in four quarters.
fn ring(radius: f64) -> Vec<SpatialProfileSegment> {
    let corners = [[radius, 0.0], [0.0, radius], [-radius, 0.0], [0.0, -radius]];
    (0..4)
        .map(|quarter| arc(corners[quarter], corners[(quarter + 1) % 4], [0.0, 0.0]))
        .collect()
}

fn refusal(
    section: &[PlanarProfileSegment],
    path: &[SpatialProfileSegment],
    up: Option<Point>,
) -> String {
    match sweep(section, path, up) {
        Ok(output) => panic!(
            "a solid of {} mm3 that lies in itself",
            output.body.topology.volume_mm3
        ),
        Err(refusal) => refusal.diagnostic,
    }
}

fn assert_volume(output: &ExactOpOutput, expected: f64) {
    let volume = output.body.topology.volume_mm3;
    assert!(
        (volume - expected).abs() <= 1.0e-5 * expected,
        "{volume} instead of {expected}"
    );
}

#[test]
fn a_bend_tighter_than_the_section_is_refused_with_both_sizes() {
    let round = circle([0.0, 0.0], 10.0);
    for up in [UP, None] {
        let said = refusal(&round, &bend(5.0), up);
        assert!(
            said.contains("radius of 5 mm") && said.contains("10 mm"),
            "{said}"
        );
        refusal(&round, &ring(5.0), up);
        refusal(&rectangle(20.0, 20.0), &bend(5.0), up);
        let output = sweep(&round, &bend(10.5), up).unwrap();
        assert_volume(&output, 100.0 * PI * (200.0 + 10.5 * PI / 2.0));
        let output = sweep(&round, &ring(10.5), up).unwrap();
        assert_volume(&output, 100.0 * PI * 21.0 * PI);
    }
    // What counts is how far the section reaches towards the middle of the bend: this one is
    // on its left.
    let outside = circle([20.0, 0.0], 10.0);
    let output = sweep(&outside, &bend(5.0), UP).unwrap();
    assert_volume(&output, 100.0 * PI * (200.0 + 25.0 * PI / 2.0));
    refusal(&circle([-20.0, 0.0], 10.0), &bend(25.0), UP);
    // The bend after a sharp corner.
    let mut mitred = flat(&[[0.0, -80.0], [0.0, 0.0]]);
    mitred.extend(bend(5.0));
    let said = refusal(&round, &mitred, UP);
    assert!(said.contains("radius of 5 mm"), "{said}");
}

#[test]
fn a_bend_is_measured_where_the_section_was_carried_to() {
    // Up out of the plane it began in, then to the side: without `up` the section turns with
    // each bend. It reaches 20 mm to one side only.
    let section = outline(&[[0.0, -2.0], [20.0, -2.0], [20.0, 2.0], [0.0, 2.0]]);
    let path = |side: f64| {
        let mut path = lines(&[[0.0; 3], [50.0, 0.0, 0.0]]);
        path.push(SpatialProfileSegment::CircularArc {
            start_mm: [50.0, 0.0, 0.0],
            end_mm: [80.0, 0.0, 30.0],
            center_mm: [50.0, 0.0, 30.0],
            normal: [0.0, -1.0, 0.0],
            clockwise: false,
        });
        path.push(SpatialProfileSegment::CircularArc {
            start_mm: [80.0, 0.0, 30.0],
            end_mm: [80.0, side * 10.0, 40.0],
            center_mm: [80.0, side * 10.0, 30.0],
            normal: [-side, 0.0, 0.0],
            clockwise: false,
        });
        path
    };
    // The section reaches to the right of the path, against y.
    sweep(&section, &path(1.0), None).unwrap();
    let said = refusal(&section, &path(-1.0), None);
    assert!(said.contains("radius of 10 mm"), "{said}");
}

#[test]
fn legs_that_lie_in_each_other_are_refused_and_legs_that_touch_are_not() {
    let section = rectangle(20.0, 40.0);
    for up in [UP, None] {
        let said = refusal(&section, &hook(15.0), up);
        assert!(said.contains("runs into itself"), "{said}");
        refusal(&circle([0.0, 0.0], 10.0), &hook(15.0), up);
        for apart in [20.0, 25.0] {
            for section in [section.clone(), circle([0.0, 0.0], 10.0)] {
                sweep(&section, &hook(apart), up).unwrap();
            }
        }
    }
    // Inside the first leg from end to end.
    refusal(&circle([0.0, 0.0], 10.0), &hook(1.0), UP);
    let mut mitred = flat(&[[0.0, -90.0], [0.0, 0.0]]);
    mitred.extend(hook(15.0));
    refusal(&section, &mitred, UP);
}

fn coil(pitch_mm: f64, turns: f64) -> (Vec<SpatialProfileSegment>, Option<Point>) {
    let coil = Helix {
        origin_mm: [0.0; 3],
        axis: [0.0, 0.0, 1.0],
        radius_mm: 20.0,
        pitch_mm,
        turns,
        start_angle_degrees: 0.0,
        left_handed: false,
    };
    let pieces = (coil.cubic_beziers().unwrap().into_iter())
        .map(|curve| {
            let [start_mm, control_1_mm, control_2_mm, end_mm] = curve.points;
            SpatialProfileSegment::CubicBezier {
                start_mm,
                control_1_mm,
                control_2_mm,
                end_mm,
            }
        })
        .collect();
    (pieces, coil.sweep_up())
}

#[test]
fn a_coil_may_be_wound_close_but_not_through_itself() {
    let tooth = outline(&[[0.0, -2.5], [4.0, 0.0], [0.0, 2.5]]);
    for section in [circle([0.0, 0.0], 2.5), tooth] {
        for pitch in [6.0, 5.0] {
            let (path, up) = coil(pitch, 4.0);
            sweep(&section, &path, up).unwrap();
        }
        let (path, up) = coil(4.0, 4.0);
        let said = refusal(&section, &path, up);
        assert!(said.contains("runs into itself"), "{said}");
    }
}
