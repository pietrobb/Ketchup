//! The box points lie in, the corners of a box, the normal of a triangle and the face of
//! a box a normal points out of (any normal, or one long enough to tell), and a model's
//! point moved into the world.

use crate::{Axis, ElementId, ExactBodyPackage, ROUNDING, Side, Transform, Vec3};

/// `point` of a model moved by `transform` into the world.
pub(crate) fn transform_model_point(transform: Transform, point: Vec3) -> Vec3 {
    let matrix = transform.matrix();
    Vec3::new(
        matrix[0] * point.x + matrix[1] * point.y + matrix[2] * point.z + matrix[3],
        matrix[4] * point.x + matrix[5] * point.y + matrix[6] * point.z + matrix[7],
        matrix[8] * point.x + matrix[9] * point.y + matrix[10] * point.z + matrix[11],
    )
}

/// The normal of the triangle, as long as twice its area; counterclockwise seen from it.
pub(crate) fn triangle_normal([first, second, third]: [Vec3; 3]) -> Vec3 {
    let first_edge = second - first;
    let second_edge = third - first;
    Vec3::new(
        first_edge.y * second_edge.z - first_edge.z * second_edge.y,
        first_edge.z * second_edge.x - first_edge.x * second_edge.z,
        first_edge.x * second_edge.y - first_edge.y * second_edge.x,
    )
}

/// The least and greatest corner of the axis-aligned box of `points`; none of none.
pub(crate) fn bounds_of(points: impl Iterator<Item = Vec3>) -> Option<[Vec3; 2]> {
    points.fold(None, |bounds, point| {
        Some(
            bounds.map_or([point, point], |[minimum, maximum]: [Vec3; 2]| {
                [
                    Vec3::new(
                        minimum.x.min(point.x),
                        minimum.y.min(point.y),
                        minimum.z.min(point.z),
                    ),
                    Vec3::new(
                        maximum.x.max(point.x),
                        maximum.y.max(point.y),
                        maximum.z.max(point.z),
                    ),
                ]
            }),
        )
    })
}

/// The eight corners of the box from the origin `width` along X, `depth` along Y and
/// `height` along Z.
pub(crate) fn box_corners(width: f64, depth: f64, height: f64) -> [Vec3; 8] {
    [
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(width, 0.0, 0.0),
        Vec3::new(0.0, depth, 0.0),
        Vec3::new(width, depth, 0.0),
        Vec3::new(0.0, 0.0, height),
        Vec3::new(width, 0.0, height),
        Vec3::new(0.0, depth, height),
        Vec3::new(width, depth, height),
    ]
}

/// The face of a box `normal` points most nearly out of.
pub(crate) fn face_element_from_normal(normal: Vec3) -> ElementId {
    let (axis, direction) = if normal.x.abs() >= normal.y.abs() && normal.x.abs() >= normal.z.abs()
    {
        (Axis::X, normal.x)
    } else if normal.y.abs() >= normal.z.abs() {
        (Axis::Y, normal.y)
    } else {
        (Axis::Z, normal.z)
    };
    ElementId::Face {
        axis,
        side: if direction < 0.0 {
            Side::Minimum
        } else {
            Side::Maximum
        },
    }
}

/// The face of a box `normal` points most nearly out of; none for a normal of no length.
pub(crate) fn exact_surface_element(normal: Vec3) -> Option<ElementId> {
    let components = [normal.x.abs(), normal.y.abs(), normal.z.abs()];
    let (axis_index, magnitude) = components
        .into_iter()
        .enumerate()
        .max_by(|left, right| left.1.total_cmp(&right.1))?;
    if magnitude <= ROUNDING {
        return None;
    }
    let (axis, signed_component) = match axis_index {
        0 => (Axis::X, normal.x),
        1 => (Axis::Y, normal.y),
        _ => (Axis::Z, normal.z),
    };
    Some(ElementId::Face {
        axis,
        side: if signed_component >= 0.0 {
            Side::Maximum
        } else {
            Side::Minimum
        },
    })
}

/// The volume the exact worker measured of a body.
pub(crate) fn body_volume_mm3(package: &ExactBodyPackage) -> f64 {
    match package {
        ExactBodyPackage::Graph(graph) => graph.volume_mm3,
        ExactBodyPackage::Imported(imported) => imported.volume_mm3,
    }
}
