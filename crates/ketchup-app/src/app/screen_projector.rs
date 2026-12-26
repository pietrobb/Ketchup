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

    /// The part of the line between `ends` that shows in `rect`, in front of the eye. Worked
    /// out in the world, so a line kilometres long keeps its place to a fraction of a pixel.
    pub(crate) fn cut_to(&self, rect: Rect, ends: [Vec3; 2]) -> Option<[Pos2; 2]> {
        let way = ends[1] - ends[0];
        // Every bound is linear along the line: how far inside it the two ends are.
        let inside = |point: Vec3| {
            let centered = point - self.target;
            let (depth, in_front) = if self.perspective {
                let depth = self.distance + dot(centered, self.forward);
                (depth, depth - PERSPECTIVE_NEAR_MM)
            } else {
                (1.0, 1.0)
            };
            let x = self.origin[0] * depth + dot(centered, self.right) * self.scale;
            let y = self.origin[1] * depth - dot(centered, self.up) * self.scale;
            [
                x - f64::from(rect.left()) * depth,
                f64::from(rect.right()) * depth - x,
                y - f64::from(rect.top()) * depth,
                f64::from(rect.bottom()) * depth - y,
                in_front,
            ]
        };
        let [from, to] = ends.map(inside);
        let mut shown = [0.0_f64, 1.0];
        for (from, to) in from.into_iter().zip(to) {
            if from < 0.0 && to < 0.0 {
                return None;
            }
            if from < 0.0 {
                shown[0] = shown[0].max(from / (from - to));
            } else if to < 0.0 {
                shown[1] = shown[1].min(from / (from - to));
            }
        }
        (shown[0] <= shown[1]).then(|| shown.map(|share| self.project(ends[0] + way * share)))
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
    /// Camera axes in world space: screen right, screen up, and view direction.
    pub(crate) fn camera_basis(&self) -> (Vec3, Vec3, Vec3) {
        let yaw_sin = f64::from(self.camera.yaw.sin());
        let yaw_cos = f64::from(self.camera.yaw.cos());
        let pitch_sin = f64::from(self.camera.pitch.sin());
        let pitch_cos = f64::from(self.camera.pitch.cos());
        (
            Vec3::new(yaw_cos, -yaw_sin, 0.0),
            Vec3::new(yaw_sin * pitch_cos, yaw_cos * pitch_cos, -pitch_sin),
            Vec3::new(-yaw_sin * pitch_sin, -yaw_cos * pitch_sin, -pitch_cos),
        )
    }

    pub(crate) fn camera_target(&self) -> Vec3 {
        Vec3::new(BOX_WIDTH_MM * 0.5, BOX_DEPTH_MM * 0.5, self.camera.target_z)
    }

    /// Millimetres between the eye and the orbit target — the readout's `dist`.
    ///
    /// The nominal distance follows the zoom, but a converging projection is
    /// only meaningful while the eye is outside the model, so the cached value
    /// is pushed back to clear the scene. See [`Self::refresh_camera_distance`].
    pub(crate) fn camera_distance(&self) -> f64 {
        self.camera.distance_mm
    }

    /// Recompute the eye distance for the current scene. Once per frame.
    pub(crate) fn refresh_camera_distance(&mut self) {
        if self.camera.viewport_rect.is_some()
            && let Some(view) = self.camera.saved_view_pending.take()
        {
            self.set_saved_camera(&view);
        }
        let nominal = 420.0 / f64::from(self.camera.zoom);
        let target = self.camera_target();
        let radius = self
            .active_frame_bounds()
            .into_iter()
            .flat_map(|(origin, size)| {
                box_corners(size.x, size.y, size.z).map(|corner| length(origin + corner - target))
            })
            .fold(0.0_f64, f64::max);
        self.camera.distance_mm = nominal
            .max(radius * CAMERA_CLEARANCE)
            .max(PERSPECTIVE_NEAR_MM);
    }

    /// Pixels per millimetre at the orbit target.
    ///
    /// Both projections agree here by construction, so switching between them
    /// keeps the model the same size and only changes how depth is treated.
    pub(crate) fn view_scale(&self, rect: Rect) -> f64 {
        f64::from(self.camera.zoom) * f64::from(rect.width().min(rect.height())) / 420.0
    }

    /// Focal length in pixels, chosen so the target plane matches `view_scale`.
    pub(crate) fn camera_focal(&self, rect: Rect) -> f64 {
        self.view_scale(rect) * self.camera_distance()
    }

    pub fn toggle_projection_mode(&mut self) {
        self.camera.projection_mode = self.camera.projection_mode.toggled();
        self.digest = self.catalog.text(self.camera.projection_mode.label_key());
    }

    /// Current viewport projection.
    #[must_use]
    pub const fn projection_mode(&self) -> ProjectionMode {
        self.camera.projection_mode
    }

    pub(crate) fn view_ray(&self, pointer: Pos2, rect: Rect) -> Option<Ray> {
        let (right, up, forward) = self.camera_basis();
        let target = self.camera_target();
        let horizontal = f64::from(pointer.x - rect.center().x - self.camera.pan.x);
        let vertical = f64::from(rect.center().y + self.camera.pan.y - pointer.y);
        match self.camera.projection_mode {
            ProjectionMode::Parallel => {
                let scale = self.view_scale(rect);
                let view_plane_point =
                    target + right * (horizontal / scale) + up * (vertical / scale);
                Ray::new(view_plane_point - forward * self.camera_distance(), forward).ok()
            }
            ProjectionMode::Perspective => {
                let focal = self.camera_focal(rect);
                let eye = target - forward * self.camera_distance();
                let direction = right * (horizontal / focal) + up * (vertical / focal) + forward;
                Ray::new(eye, direction).ok()
            }
        }
    }

    pub(crate) fn screen_to_plane(&self, pointer: Pos2, rect: Rect, plane_z: f64) -> Option<Vec3> {
        let ray = self.view_ray(pointer, rect)?;
        if ray.direction.z.abs() <= ROUNDING {
            return None;
        }
        let distance = (plane_z - ray.origin.z) / ray.direction.z;
        (distance >= 0.0).then(|| ray.origin + ray.direction * distance)
    }

    pub(crate) fn screen_to_workplane(
        &self,
        pointer: Pos2,
        rect: Rect,
        frame: WorkplaneFrame,
    ) -> Option<Vec3> {
        let ray = self.view_ray(pointer, rect)?;
        let origin = Vec3::new(frame.origin_mm[0], frame.origin_mm[1], frame.origin_mm[2]);
        let normal = Vec3::new(frame.normal[0], frame.normal[1], frame.normal[2]);
        let denominator = dot(ray.direction, normal);
        if denominator.abs() <= ROUNDING {
            return None;
        }
        let distance = dot(origin - ray.origin, normal) / denominator;
        (distance >= 0.0).then(|| ray.origin + ray.direction * distance)
    }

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
