//! A section swept along a flat path with sharp corners is mitred there: the volume is the
//! area of the section times the way its centroid goes, which a mitre makes longer outside
//! of the corner and shorter inside.
use ketchup_exact::{
    ExactKernel, ExactOpOutput, GeometryError, PlanarProfileSegment, SpatialProfileSegment,
};
use std::f64::consts::PI;

pub(crate) type Point = [f64; 3];
pub(crate) const UP: Option<Point> = Some([0.0, 0.0, 1.0]);

pub(crate) fn outline(points: &[[f64; 2]]) -> Vec<PlanarProfileSegment> {
    (points.iter().zip(points.iter().cycle().skip(1)))
        .map(|(start, end)| PlanarProfileSegment::Line {
            start_mm: *start,
            end_mm: *end,
        })
        .collect()
}

/// An L 20 wide and 30 high with legs of 8, its left side at `at`, its area and how far its
/// centroid lies from the path.
fn angle(at: f64) -> (Vec<PlanarProfileSegment>, f64, f64) {
    let points = [
        [0.0, 0.0],
        [20.0, 0.0],
        [20.0, 8.0],
        [8.0, 8.0],
        [8.0, 30.0],
        [0.0, 30.0],
    ];
    let profile = outline(&points.map(|[u, v]| [u + at, v]));
    let area = 20.0 * 8.0 + 8.0 * 22.0;
    (profile, area, at + (160.0 * 10.0 + 176.0 * 4.0) / area)
}

pub(crate) fn lines(points: &[Point]) -> Vec<SpatialProfileSegment> {
    (points.windows(2))
        .map(|ends| SpatialProfileSegment::Line {
            start_mm: ends[0],
            end_mm: ends[1],
        })
        .collect()
}

pub(crate) fn flat(points: &[[f64; 2]]) -> Vec<SpatialProfileSegment> {
    lines(
        &points
            .iter()
            .map(|[x, y]| [*x, *y, 0.0])
            .collect::<Vec<_>>(),
    )
}

pub(crate) fn arc(start: [f64; 2], end: [f64; 2], center: [f64; 2]) -> SpatialProfileSegment {
    let [start_mm, end_mm, center_mm] = [start, end, center].map(|[x, y]| [x, y, 0.0]);
    SpatialProfileSegment::CircularArc {
        start_mm,
        end_mm,
        center_mm,
        normal: [0.0, 0.0, 1.0],
        clockwise: false,
    }
}

pub(crate) fn sweep(
    profile: &[PlanarProfileSegment],
    path: &[SpatialProfileSegment],
    up: Option<Point>,
) -> Result<ExactOpOutput, GeometryError> {
    ExactKernel::new().sweep_spatial_profile(profile, path, up)
}

fn assert_volume(output: &ExactOpOutput, expected: f64) {
    let topology = &output.body.topology;
    assert_eq!(topology.solid_count, 1);
    let volume = topology.volume_mm3;
    assert!(
        (volume - expected).abs() <= 1.0e-6 * expected,
        "{volume} instead of {expected}"
    );
}

#[test]
fn a_moulding_round_a_rectangle_is_mitred_at_its_four_corners() {
    let corners = [[400.0, 0.0], [400.0, 300.0], [0.0, 300.0], [0.0, 0.0]];
    let from = |start: [f64; 2], first: usize| {
        let mut points = vec![start];
        points.extend((0..4).map(|corner| corners[(first + corner) % 4]));
        if points[4] != start {
            points.push(start);
        }
        flat(&points)
    };
    // Outside, across the path and inside; from the middle of a side, close to a corner
    // and from the corner itself.
    for at in [0.0, -7.0, -20.0, -140.0] {
        let (profile, area, centroid) = angle(at);
        for path in [
            from([200.0, 0.0], 0),
            from([1.0, 0.0], 0),
            from([0.0, 0.0], 0),
        ] {
            let output = sweep(&profile, &path, UP).unwrap();
            assert_volume(&output, area * (1400.0 + 8.0 * centroid));
            let bounds = output.body.topology.bounds_mm;
            assert!((bounds.min.x + at + 20.0).abs() < 1.0e-6, "{bounds:?}");
            assert!((bounds.max.y - 320.0 - at).abs() < 1.0e-6, "{bounds:?}");
            // Four sides for each of the six edges, the level ones in one face each.
            assert_eq!(output.body.topology.face_count, 15);
        }
        // The other way round the outside is on the left.
        let back = [
            [200.0, 0.0],
            [0.0, 0.0],
            [0.0, 300.0],
            [400.0, 300.0],
            [400.0, 0.0],
            [200.0, 0.0],
        ];
        if at > -20.0 {
            let output = sweep(&profile, &flat(&back), UP).unwrap();
            assert_volume(&output, area * (1400.0 - 8.0 * centroid));
        }
    }
}

#[test]
fn an_open_path_is_mitred_at_any_turn_up_to_the_limit() {
    let (profile, area, centroid) = angle(-9.0);
    for degrees in [1.0e-5_f64, 0.01, 2.0, 60.0, 90.0, 120.0, 150.0] {
        for side in [1.0, -1.0] {
            let turn = degrees.to_radians();
            let end = [300.0 + 200.0 * turn.cos(), side * 200.0 * turn.sin()];
            let output = sweep(&profile, &flat(&[[0.0, 0.0], [300.0, 0.0], end]), UP).unwrap();
            let longer = side * 2.0 * centroid * (turn / 2.0).tan();
            assert_volume(&output, area * (500.0 + longer));
            let ends = (output.topology_history.iter())
                .filter(|record| record.output_face_ordinal.is_some())
                .count();
            assert_eq!(ends, 2, "both ends are known at {degrees} degrees");
        }
    }
    // A step shorter than the section is wide: both its corners lean the same way.
    let output = sweep(
        &profile,
        &flat(&[[0.0, 0.0], [100.0, 0.0], [100.0, 5.0], [200.0, 5.0]]),
        UP,
    )
    .unwrap();
    assert_volume(&output, area * 205.0);
}

#[test]
fn a_tilted_path_is_mitred_in_its_own_plane() {
    // The path of a gable: up is level.
    let (profile, area, centroid) = angle(0.0);
    let gable = lines(&[[-300.0, 0.0, 0.0], [0.0, 0.0, 225.0], [300.0, 0.0, 0.0]]);
    let half_turn = (225.0_f64).atan2(300.0);
    let output = sweep(&profile, &gable, Some([0.0, -1.0, 0.0])).unwrap();
    assert_volume(&output, area * (750.0 - 2.0 * centroid * half_turn.tan()));
    let output = sweep(&profile, &gable, Some([0.0, 1.0, 0.0])).unwrap();
    assert_volume(&output, area * (750.0 + 2.0 * centroid * half_turn.tan()));
}

#[test]
fn round_sections_are_mitred() {
    let ends = [[17.0, 5.0], [3.0, 5.0]];
    let circle =
        [ends, [ends[1], ends[0]]].map(|[start_mm, end_mm]| PlanarProfileSegment::CircularArc {
            start_mm,
            end_mm,
            center_mm: [10.0, 5.0],
            clockwise: false,
        });
    let ring = flat(&[
        [200.0, 0.0],
        [400.0, 0.0],
        [400.0, 300.0],
        [0.0, 300.0],
        [0.0, 0.0],
        [200.0, 0.0],
    ]);
    let output = sweep(&circle, &ring, UP).unwrap();
    assert_volume(&output, 49.0 * PI * 1480.0);

    // A moulding with a hollow of a quarter circle and one with a free curve.
    let mut hollow = outline(&[
        [0.0, 0.0],
        [20.0, 0.0],
        [20.0, 5.0],
        [5.0, 20.0],
        [0.0, 20.0],
    ]);
    let area = 20.0 * 20.0 - 225.0 * PI / 4.0;
    hollow[2] = PlanarProfileSegment::CircularArc {
        start_mm: [20.0, 5.0],
        end_mm: [5.0, 20.0],
        center_mm: [20.0, 20.0],
        clockwise: true,
    };
    let removed = 225.0 * PI / 4.0;
    let centroid = (400.0 * 10.0 - removed * (20.0 - 4.0 * 15.0 / (3.0 * PI))) / area;
    let output = sweep(&hollow, &ring, UP).unwrap();
    assert_volume(&output, area * (1400.0 + 8.0 * centroid));
    hollow[2] = PlanarProfileSegment::CubicBezier {
        start_mm: [20.0, 5.0],
        control_1_mm: [15.0, 5.0],
        control_2_mm: [5.0, 15.0],
        end_mm: [5.0, 20.0],
    };
    let straight = sweep(&hollow, &ring[..1], UP).unwrap().body.topology;
    let area = straight.volume_mm3 / 200.0;
    let centroid = -straight.mass.unwrap().centroid_mm[1];
    let output = sweep(&hollow, &ring, UP).unwrap();
    assert_volume(&output, area * (1400.0 + 8.0 * centroid));
}

#[test]
fn corners_and_round_bends_go_together_in_one_path() {
    let (profile, area, centroid) = angle(-5.0);
    // A rectangle with two sharp corners and two of radius 50.
    let mut path = flat(&[[200.0, 0.0], [400.0, 0.0], [400.0, 250.0]]);
    path.push(arc([400.0, 250.0], [350.0, 300.0], [350.0, 250.0]));
    path.extend(flat(&[[350.0, 300.0], [50.0, 300.0]]));
    path.push(arc([50.0, 300.0], [0.0, 250.0], [50.0, 250.0]));
    path.extend(flat(&[[0.0, 250.0], [0.0, 0.0], [200.0, 0.0]]));
    let along = 1400.0 - 200.0 + 50.0 * PI;
    let output = sweep(&profile, &path, UP).unwrap();
    assert_volume(&output, area * (along + centroid * (4.0 + PI)));
    // Open, with the bend at its end.
    let open = &path[..4];
    let output = sweep(&profile, open, UP).unwrap();
    let along = 200.0 + 250.0 + 25.0 * PI + 300.0;
    assert_volume(&output, area * (along + centroid * (2.0 + PI / 2.0)));
}

#[test]
fn what_cannot_be_mitred_is_refused_with_its_reason() {
    let (profile, ..) = angle(-20.0);
    let refused =
        |path: &[SpatialProfileSegment], up| sweep(&profile, path, up).unwrap_err().diagnostic;
    let corner = flat(&[[0.0, 0.0], [100.0, 0.0], [100.0, 100.0]]);
    assert!(refused(&corner, None).contains("tangent-continuous after segment 1"));
    assert!(refused(&corner, Some([1.0, 0.0, 0.0])).contains("flat path square to up"));
    let back = flat(&[[0.0, 0.0], [100.0, 0.0], [0.0, 5.0]]);
    assert!(refused(&back, UP).contains("up to 150 degrees"));
    let mut beside_a_bend = flat(&[[0.0, 0.0], [100.0, 0.0]]);
    beside_a_bend.push(arc([100.0, 0.0], [50.0, 50.0], [50.0, 0.0]));
    assert!(refused(&beside_a_bend, UP).contains("beside a curve"));
    let short = flat(&[[0.0, 0.0], [100.0, 0.0], [100.0, 39.9], [0.0, 39.9]]);
    let short = refused(&short, UP);
    assert!(short.contains("from segment 2 is 39.9 mm"), "{short}");
    // The last side comes back through the first one.
    let through = flat(&[
        [0.0, 0.0],
        [300.0, 0.0],
        [300.0, 200.0],
        [100.0, 200.0],
        [100.0, 10.0],
    ]);
    let through = refused(&through, UP);
    assert!(through.contains("runs into itself"), "{through}");
}
