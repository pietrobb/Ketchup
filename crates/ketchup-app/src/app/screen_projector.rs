//! Screen projection with the camera worked out once per frame, and the
//! vertices of one exact body moved and projected once for the CPU overlay.

use crate::*;

/// [`KetchupApp::project`] for one camera and viewport rectangle.
#[derive(Clone, Copy)]
pub(crate) struct ScreenProjector {
    right: Vec3,
    up: Vec3,
    forward: Vec3,
    target: Vec3,
    distance: f64,
    /// Pixels per millimetre (parallel) or the focal length in pixels (perspective).
    scale: f64,
    perspective: bool,
    origin: [f64; 2],
}

impl ScreenProjector {
    pub(crate) fn project(&self, point: Vec3) -> Pos2 {
        let centered = point - self.target;
        let view_x = dot(centered, self.right);
        let view_y = dot(centered, self.up);
        let scale = if self.perspective {
            // Depth measured from the eye. Points at or behind the eye have
            // no on-screen position, so they are clamped to a sliver in
            // front of it rather than folded through the origin.
            self.scale / (self.distance + dot(centered, self.forward)).max(PERSPECTIVE_NEAR_MM)
        } else {
            self.scale
        };
        // Summed in double precision: far from the origin the pan and the projected point
        // are both large and cancel.
        Pos2::new(
            (self.origin[0] + view_x * scale) as f32,
            (self.origin[1] - view_y * scale) as f32,
        )
    }

    /// Projects a point where this projects it moved by `offset`, within
    /// rounding, without adding the offset to every point.
    pub(crate) fn moved(&self, offset: Option<Vec3>) -> Self {
        Self {
            target: offset.map_or(self.target, |offset| self.target - offset),
            ..*self
        }
    }

    /// Every number the projection is made of, bit for bit.
    pub(crate) fn bits(&self) -> [u64; 17] {
        let [right, up, forward, target] =
            [self.right, self.up, self.forward, self.target].map(|v| [v.x, v.y, v.z]);
        let mut bits = [0; 17];
        for (bit, value) in bits.iter_mut().zip(
            right
                .into_iter()
                .chain(up)
                .chain(forward)
                .chain(target)
                .chain([self.distance, self.scale])
                .chain(self.origin),
        ) {
            *bit = value.to_bits();
        }
        bits[16] = u64::from(self.perspective);
        bits
    }

    /// Screen bounds that contain the projection of the convex hull of
    /// `points`, or `None` when part of it lies at or behind the eye (where the
    /// projection is clamped and no longer convex).
    pub(crate) fn hull_bounds(&self, points: &[Vec3]) -> Option<Rect> {
        if self.perspective
            && points.iter().any(|point| {
                self.distance + dot(*point - self.target, self.forward) <= PERSPECTIVE_NEAR_MM
            })
        {
            return None;
        }
        let mut bounds = Rect::NOTHING;
        for point in points {
            bounds.extend_with(self.project(*point));
        }
        Some(bounds)
    }
}

/// A mesh's `u32` vertex or triangle index as a slice index.
pub(crate) fn mesh_index(index: u32) -> usize {
    usize::try_from(index).unwrap_or(usize::MAX)
}

/// One exact body's vertices for this frame's overlay. A large imported part
/// has ~100k of them, each shared by several edges and triangles.
pub(crate) struct OverlayVertices {
    pub(crate) world_mm: Vec<Vec3>,
    /// Screen positions, only while no section is open: a section clips each
    /// edge and triangle in the world first, and the clipped points are projected.
    pub(crate) screen: Option<Vec<Pos2>>,
}

impl OverlayVertices {
    /// `package`'s vertices placed by `transform`, and projected by
    /// `projector` when given.
    pub(crate) fn new(
        package: &ExactBodyPackage,
        transform: Transform,
        projector: Option<&ScreenProjector>,
    ) -> Self {
        Self::from_points(
            package.vertices().iter().map(|vertex| vertex.position_mm),
            transform,
            projector,
        )
    }

    /// `points` placed by `transform`, and projected by `projector` when given.
    pub(crate) fn from_points(
        points: impl Iterator<Item = [f64; 3]>,
        transform: Transform,
        projector: Option<&ScreenProjector>,
    ) -> Self {
        let world_mm = points
            .map(|[x, y, z]| transform_model_point(transform, Vec3::new(x, y, z)))
            .collect::<Vec<_>>();
        let screen = projector.map(|projector| {
            world_mm
                .iter()
                .map(|point| projector.project(*point))
                .collect()
        });
        Self { world_mm, screen }
    }
}

impl KetchupApp {
    pub(crate) fn screen_projector(&self, rect: Rect) -> ScreenProjector {
        let (right, up, forward) = self.camera_basis();
        let perspective = self.camera.projection_mode == ProjectionMode::Perspective;
        ScreenProjector {
            right,
            up,
            forward,
            target: self.camera_target(),
            distance: self.camera_distance(),
            scale: if perspective {
                self.camera_focal(rect)
            } else {
                self.view_scale(rect)
            },
            perspective,
            origin: [
                f64::from(rect.center().x) + f64::from(self.camera.pan.x),
                f64::from(rect.center().y) + f64::from(self.camera.pan.y),
            ],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_moved_projector_projects_like_moving_the_point() {
        let offset = Vec3::new(120_000.0, -35_000.5, 2_400.25);
        for perspective in [false, true] {
            let projector = ScreenProjector {
                right: Vec3::new(1.0, 0.0, 0.0),
                up: Vec3::new(0.0, 0.6, 0.8),
                forward: Vec3::new(0.0, 0.8, -0.6),
                target: Vec3::new(118_000.0, -34_000.0, 2_000.0),
                distance: 5_000.0,
                scale: if perspective { 900.0 } else { 0.4 },
                perspective,
                origin: [640.0, 360.0],
            };
            let moved = projector.moved(Some(offset));
            let points = [
                Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(-1_500.0, 800.0, 300.0),
                Vec3::new(2_200.0, -400.0, -900.0),
            ];
            for point in points {
                let expected = projector.project(point + offset);
                assert!((moved.project(point) - expected).length() < 1e-3);
            }
            let bounds = moved.hull_bounds(&points).expect("in front of the eye");
            let moved_points = points.map(|point| point + offset);
            let expected = projector
                .hull_bounds(&moved_points)
                .expect("in front of the eye");
            assert!((bounds.min - expected.min).length() < 1e-3);
            assert!((bounds.max - expected.max).length() < 1e-3);
            assert_eq!(projector.moved(None).bits(), projector.bits());
        }
    }
}
