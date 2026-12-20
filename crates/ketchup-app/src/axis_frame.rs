//! The unit direction of a world axis and the frame of the plane turned about it.

use crate::{Axis, Vec3};

pub(crate) const fn axis_direction(axis: Axis) -> Vec3 {
    match axis {
        Axis::X => Vec3 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        },
        Axis::Y => Vec3 {
            x: 0.0,
            y: 1.0,
            z: 0.0,
        },
        Axis::Z => Vec3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
    }
}

/// The two in-plane unit vectors of the rotation plane, ordered so that turning
/// from the first towards the second is the positive direction about `axis`.
pub(crate) const fn axis_plane_frame(axis: Axis) -> (Vec3, Vec3) {
    match axis {
        Axis::X => (axis_direction(Axis::Y), axis_direction(Axis::Z)),
        Axis::Y => (axis_direction(Axis::Z), axis_direction(Axis::X)),
        Axis::Z => (axis_direction(Axis::X), axis_direction(Axis::Y)),
    }
}
