use super::{PrincipalPlane, Transform, Vec3, WorkplaneFrame, cross, dot, length, limits};
use crate::app::flat_face::ShapePlane;
use ketchup_model::tolerance::DEFAULT_LINEAR_TOLERANCE_MM;

/// The plane coplanar world points lie in, by its directions and through the first of them:
/// with the directions of `drawn_in`, the plane they were drawn in, when they lie in it.
pub(super) fn plane_through(
    points: &[Vec3],
    drawn_in: Option<ShapePlane>,
) -> Option<WorkplaneFrame> {
    let origin = *points.first()?;
    if points.len() < 2 || !points.iter().all(|point| point.is_finite()) {
        return None;
    }
    let in_plane = |normal: Vec3| {
        let off_plane = |point: &Vec3| dot(*point - origin, normal).abs();
        points
            .iter()
            .all(|point| off_plane(point) <= DEFAULT_LINEAR_TOLERANCE_MM)
    };
    let known = (drawn_in.map(|plane| plane.frame))
        .into_iter()
        .chain([WorkplaneFrame::principal(PrincipalPlane::Xy)])
        .find(|frame| in_plane(Vec3::from(frame.normal)));
    if let Some(mut frame) = known {
        frame.origin_mm = origin.to_array();
        return Some(frame);
    }
    let normal = if let Some(square) = square_to(points) {
        square
    } else {
        // All on one line, which lies in many planes.
        let far = farthest(points.iter().map(|point| *point - origin))?;
        let reference = if far.x.abs() < 0.9 * length(far) {
            Vec3::X
        } else {
            Vec3::Y
        };
        cross(far, reference)
    }
    .normalized()?;
    // The same side is out whichever way round the lines were drawn, the one the other
    // shapes have on the drawing planes: up, else -y or +x.
    let lean = if normal.z.abs() > DEFAULT_LINEAR_TOLERANCE_MM {
        normal.z
    } else {
        normal.x - normal.y
    };
    let normal = if lean < 0.0 { normal * -1.0 } else { normal };
    if !in_plane(normal) {
        return None;
    }
    // Along the first edge.
    let first = (points.iter().map(|point| *point - origin))
        .find(|way| length(*way) > limits::MIN_LENGTH_MM)?;
    let x = (first - normal * dot(first, normal)).normalized()?;
    Some(WorkplaneFrame {
        origin_mm: origin.to_array(),
        x_axis: x.to_array(),
        y_axis: cross(normal, x).to_array(),
        normal: normal.to_array(),
    })
}

fn farthest(ways: impl Iterator<Item = Vec3>) -> Option<Vec3> {
    ways.max_by(|a, b| length(*a).total_cmp(&length(*b)))
}

/// The way square to the widest triangle `points` make with the first of them, which tells
/// their plane best; `None` when all are on one line.
pub(super) fn square_to(points: &[Vec3]) -> Option<Vec3> {
    let origin = *points.first()?;
    let far = farthest(points.iter().map(|point| *point - origin))?;
    let square = farthest(points.iter().map(|point| cross(far, *point - origin)))?;
    (length(square) > DEFAULT_LINEAR_TOLERANCE_MM * length(far)).then_some(square)
}

/// Represent coplanar world points in a rigid local XY frame, without flattening them: in
/// the plane [`plane_through`] finds.
pub(super) fn planar_points(
    points: &[Vec3],
    drawn_in: Option<ShapePlane>,
) -> Option<(Transform, Vec<Vec3>)> {
    let frame = plane_through(points, drawn_in)?;
    let [o, x, y, n] = [frame.origin_mm, frame.x_axis, frame.y_axis, frame.normal];
    let transform = Transform::from_matrix([
        x[0], y[0], n[0], o[0], x[1], y[1], n[1], o[1], x[2], y[2], n[2], o[2], 0.0, 0.0, 0.0, 1.0,
    ])
    .ok()?;
    transform.rigid_inverse()?;
    let local = (points.iter())
        .map(|point| {
            let delta = *point - Vec3::from(o);
            Vec3::new(dot(delta, Vec3::from(x)), dot(delta, Vec3::from(y)), 0.0)
        })
        .collect();
    Some((transform, local))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AppCommand, FeatureKind, KetchupApp, ProfileSegment};

    fn selected_line_points(app: &KetchupApp) -> Vec<Vec3> {
        let selected = app.selected_reference().unwrap();
        let snapshot = app.document_snapshot();
        let transform = snapshot
            .world_transform_for_occurrence(selected.instance_path.root_occurrence())
            .unwrap();
        let world = |point: [f64; 2]| {
            let [x, y, z] = transform.transform_point([point[0], point[1], 0.0]);
            Vec3::new(x, y, z)
        };
        let segments = snapshot
            .features()
            .find_map(|feature| {
                if feature.definition_id() != selected.definition_id {
                    return None;
                }
                match feature.kind() {
                    FeatureKind::Profile { segments, .. } => Some(segments),
                    _ => None,
                }
            })
            .unwrap();
        segments
            .iter()
            .flat_map(|segment| match segment {
                ProfileSegment::Line { start_mm, end_mm } => [world(*start_mm), world(*end_mm)],
                _ => panic!("expected a line"),
            })
            .collect()
    }

    fn assert_point(actual: Vec3, expected: Vec3) {
        assert!(
            length(actual - expected) < 1.0e-8,
            "{actual:?} != {expected:?}"
        );
    }

    #[test]
    fn spatial_line_keeps_clicked_endpoints_and_one_undo_step() {
        for delta in [
            Vec3::new(0.0, 0.0, 30.0),
            Vec3::new(30.0, -20.0, 40.0),
            Vec3::new(-8.0, 12.0, -24.0),
        ] {
            let mut app = KetchupApp::new();
            app.dispatch_command(AppCommand::Line);
            let start = Vec3::new(13.0, -7.0, 11.0);
            let end = start + delta;
            let before = app.canonical_digest();
            let undo = app.undo_step_count();
            app.place_sketch_point(start);
            app.place_sketch_point(end);
            let after = app.canonical_digest();
            let points = selected_line_points(&app);
            assert_point(points[0], start);
            assert_point(points[1], end);
            assert_eq!(app.gesture.sketch.start, Some(end));
            assert_eq!(app.undo_step_count(), undo + 1);
            assert!(app.undo());
            assert_eq!(app.canonical_digest(), before);
            assert!(app.redo());
            assert_eq!(app.canonical_digest(), after);
        }
    }

    #[test]
    fn spatial_line_exact_length_preserves_three_dimensional_direction() {
        for delta in [Vec3::new(0.0, 0.0, -10.0), Vec3::new(3.0, 4.0, 12.0)] {
            let mut app = KetchupApp::new();
            let start = Vec3::new(2.0, 3.0, 5.0);
            app.gesture.sketch.start = Some(start);
            app.gesture.sketch.cursor = Some(start + delta);
            app.value_box.input = "26".into();
            assert!(app.complete_exact_line());
            let points = selected_line_points(&app);
            assert_point(points[0], start);
            assert_point(points[1], start + delta * (26.0 / length(delta)));
        }
    }

    #[test]
    fn spatial_line_chain_closes_on_its_actual_plane() {
        for points in [
            [
                Vec3::new(3.0, 4.0, 5.0),
                Vec3::new(3.0, 4.0, 25.0),
                Vec3::new(3.0, 24.0, 25.0),
            ],
            [
                Vec3::new(3.0, 4.0, 5.0),
                Vec3::new(13.0, 4.0, 15.0),
                Vec3::new(3.0, 24.0, 25.0),
            ],
        ] {
            let mut app = KetchupApp::new();
            app.gesture.sketch.chain_origin = Some(points[0]);
            app.gesture.sketch.chain_points.push(points[0]);
            assert!(app.complete_line_sketch(points[0], points[1]));
            assert!(app.complete_line_sketch(points[1], points[2]));
            let open = app.canonical_digest();
            assert!(app.complete_line_sketch(points[2], points[0]));
            let world = selected_line_points(&app);
            for (actual, expected) in world.into_iter().zip([
                points[0], points[1], points[1], points[2], points[2], points[0],
            ]) {
                assert_point(actual, expected);
            }
            let closed = app.canonical_digest();
            assert!(app.undo());
            assert_eq!(app.canonical_digest(), open);
            assert!(app.redo());
            assert_eq!(app.canonical_digest(), closed);
        }
    }

    #[test]
    fn nonplanar_line_chain_does_not_silently_flatten_into_a_face() {
        let mut app = KetchupApp::new();
        let points = [
            Vec3::ZERO,
            Vec3::new(20.0, 0.0, 0.0),
            Vec3::new(20.0, 20.0, 0.0),
            Vec3::new(0.0, 20.0, 10.0),
        ];
        app.gesture.sketch.chain_origin = Some(points[0]);
        app.gesture.sketch.chain_points.push(points[0]);
        for pair in points.windows(2) {
            assert!(app.complete_line_sketch(pair[0], pair[1]));
        }
        let before = (app.canonical_digest(), app.undo_step_count());
        assert!(!app.complete_line_sketch(points[3], points[0]));
        assert_eq!((app.canonical_digest(), app.undo_step_count()), before);
    }
}
