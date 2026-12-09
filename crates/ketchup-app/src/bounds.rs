//! The box points lie in.

use crate::Vec3;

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
