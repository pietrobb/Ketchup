use super::*;
use ketchup_model::tolerance::DEFAULT_LINEAR_TOLERANCE_MM;

/// How near on screen, in points, the pointer catches a point to draw from.
pub(crate) const DRAWING_SNAP_PIXELS: f32 = 8.0;

pub(super) fn point_in_frame(point: Vec3, frame: WorkplaneFrame) -> bool {
    let origin = Vec3::new(frame.origin_mm[0], frame.origin_mm[1], frame.origin_mm[2]);
    let normal = Vec3::new(frame.normal[0], frame.normal[1], frame.normal[2]);
    dot(point - origin, normal).abs() <= DEFAULT_LINEAR_TOLERANCE_MM
}

pub(super) fn local_point(frame: WorkplaneFrame, point: Vec3) -> Vec3 {
    let delta = point - Vec3::new(frame.origin_mm[0], frame.origin_mm[1], frame.origin_mm[2]);
    let component = |axis: [f64; 3]| dot(delta, Vec3::new(axis[0], axis[1], axis[2]));
    Vec3::new(
        component(frame.x_axis),
        component(frame.y_axis),
        component(frame.normal),
    )
}

pub(super) fn world_point(frame: WorkplaneFrame, point: Vec3) -> Vec3 {
    let vector = |v: [f64; 3]| Vec3::new(v[0], v[1], v[2]);
    vector(frame.origin_mm)
        + vector(frame.x_axis) * point.x
        + vector(frame.y_axis) * point.y
        + vector(frame.normal) * point.z
}

/// Where a shape drawn in the axes of `frame` about `origin` stands in the model.
pub(super) fn placement_of(
    frame: WorkplaneFrame,
    origin: Vec3,
) -> Result<Transform, CanonicalError> {
    let (x, y, n) = (frame.x_axis, frame.y_axis, frame.normal);
    Transform::from_matrix([
        x[0], y[0], n[0], origin.x, x[1], y[1], n[1], origin.y, x[2], y[2], n[2], origin.z, 0.0,
        0.0, 0.0, 1.0,
    ])
}

impl KetchupApp {
    pub(super) fn uses_drawing_plane(&self) -> bool {
        matches!(
            self.active_tool,
            ActiveTool::Rectangle
                | ActiveTool::Circle
                | ActiveTool::Arc
                | ActiveTool::Polygon
                | ActiveTool::Ellipse
                | ActiveTool::Spline
        )
    }

    /// The tool chosen draws a shape from the points clicked, as long as it is chosen.
    pub(crate) fn draws_shape(&self) -> bool {
        self.uses_drawing_plane() || self.active_tool == ActiveTool::Line
    }

    /// The plane the shape in progress is drawn in, or the pinned one, through `point`.
    pub(crate) fn drawing_frame(&self, point: Option<Vec3>) -> WorkplaneFrame {
        let sketch = &self.gesture.sketch;
        let plane = sketch.plane.filter(|_| sketch.start.is_some());
        let frame = plane
            .map(|plane| plane.frame)
            .unwrap_or_else(|| WorkplaneFrame::principal(self.face_workflow_datum()));
        point.map_or(frame, |point| app::flat_face::frame_through(frame, point))
    }

    /// The plane the point under the pointer is taken in. The first point locates it; only
    /// later points are constrained by it.
    pub(super) fn drawing_input_frame(&self, pointer: Pos2, rect: Rect) -> WorkplaneFrame {
        if self.gesture.sketch.start.is_some() {
            return self.drawing_frame(self.gesture.sketch.start);
        }
        let frame = self.plane_to_draw_in(pointer, rect).frame;
        let point = self
            .scene_snap_at_screen(pointer, rect, 8.0, None)
            .map(|snap| snap.position_mm)
            .or_else(|| {
                self.seen_datum_snap_at_screen(pointer, rect, None)
                    .map(|(p, _)| p)
            })
            .or_else(|| self.surface_point_at_screen(pointer, rect))
            // Beside every part an upright plane stands on the ground pointed at
            // (R1223og-DR-7).
            .or_else(|| {
                let ground = self.plane_facing_view().is_none();
                ground.then(|| self.screen_to_plane(pointer, rect, 0.0))?
            })
            .unwrap_or(Vec3::ZERO);
        app::flat_face::frame_through(frame, point)
    }

    /// The plane later points of the shape in progress snap in; a line goes anywhere.
    pub(crate) fn snapping_frame(&self) -> Option<WorkplaneFrame> {
        let start = self
            .gesture
            .sketch
            .start
            .filter(|_| self.uses_drawing_plane());
        start.map(|start| self.drawing_frame(Some(start)))
    }

    pub(super) fn drawing_origin_snap(&self, pointer: Pos2, rect: Rect) -> Option<Vec3> {
        self.seen_datum_snap_at_screen(pointer, rect, self.snapping_frame())
            .filter(|(_, axis)| axis.is_none())
            .map(|(point, _)| point)
    }

    /// The first point of the spline being drawn while the pointer is over it
    /// and the spline has enough points, so a click there closes the spline.
    fn spline_first_point_at_screen(&self, pointer: Pos2, rect: Rect) -> Option<Vec3> {
        let points = &self.gesture.sketch.chain_points;
        (self.active_tool == ActiveTool::Spline && points.len() >= SPLINE_MIN_POINTS)
            .then(|| points.first().copied())
            .flatten()
            .filter(|first| self.project(*first, rect).distance(pointer) <= DRAWING_SNAP_PIXELS)
    }

    pub(super) fn drawing_snap_at_screen(&self, pointer: Pos2, rect: Rect) -> Option<SnapResult> {
        if self.drawing_origin_snap(pointer, rect).is_some() {
            return None;
        }
        self.scene_snap_at_screen(pointer, rect, DRAWING_SNAP_PIXELS, self.snapping_frame())
    }

    pub(super) fn drawing_input_point(&self, pointer: Pos2, rect: Rect) -> Option<Vec3> {
        if let Some(point) = self.underlay_draw_point_at_screen(pointer, rect) {
            return point;
        }
        let frame = self.drawing_input_frame(pointer, rect);
        self.spline_first_point_at_screen(pointer, rect)
            .or_else(|| self.drawing_origin_snap(pointer, rect))
            .or_else(|| {
                let snap = self.drawing_snap_at_screen(pointer, rect);
                self.snapped_or_on_way(snap, self.way_start(), pointer, rect)
            })
            .or_else(|| {
                self.seen_datum_snap_at_screen(pointer, rect, self.snapping_frame())
                    .map(|(point, _)| point)
            })
            .or_else(|| self.level_point(pointer))
            .or_else(|| self.screen_to_workplane(pointer, rect, frame))
    }

    pub(super) fn drawing_transform(&self, origin: Vec3) -> Transform {
        placement_of(self.drawing_frame(Some(origin)), origin).expect("a drawing frame is rigid")
    }

    /// Where something drawn at `world` belongs: the opened group, or none, and
    /// its placement there.
    pub(crate) fn placed_in_open_group(
        &self,
        world: Transform,
    ) -> Option<(Option<GroupId>, Transform)> {
        let Some(EditContext::Group(group)) = self.selection.edit_context.last() else {
            return Some((None, world));
        };
        let placed = self.document.current().world_transform_for_group(*group)?;
        Some((Some(*group), placed.inverse()?.compose(world)))
    }

    pub(super) fn drawing_local_delta(&self, start: Vec3, point: Vec3) -> Vec3 {
        let frame = self.drawing_frame(Some(start));
        local_point(frame, point) - local_point(frame, start)
    }

    pub(super) fn drawing_world_delta(&self, start: Vec3, local: Vec3) -> Vec3 {
        let frame = self.drawing_frame(Some(start));
        start + world_point(frame, local) - world_point(frame, Vec3::ZERO)
    }

    pub(super) fn drawing_bulge(&self, start: Vec3, end: Vec3, point: Vec3) -> f64 {
        point_line_signed_distance(
            self.drawing_local_delta(start, point),
            Vec3::ZERO,
            self.drawing_local_delta(start, end),
        )
    }

    pub(super) fn drawing_arc(&self, start: Vec3, end: Vec3, point: Vec3) -> Option<ArcGeometry> {
        arc_geometry(
            Vec3::ZERO,
            self.drawing_local_delta(start, end),
            self.drawing_local_delta(start, point),
        )
    }

    pub(super) fn drawing_rectangle_corners(&self, start: Vec3, end: Vec3) -> [Vec3; 4] {
        let local = self.drawing_local_delta(start, end);
        [
            start,
            self.drawing_world_delta(start, Vec3::new(local.x, 0.0, 0.0)),
            end,
            self.drawing_world_delta(start, Vec3::new(0.0, local.y, 0.0)),
        ]
    }

    /// Pins the plane the drawing tools draw in, or lets it follow the face pointed at and
    /// the view again. A shape in progress turns into it about its first point.
    pub(super) fn pin_drawing_plane(&mut self, plane: Option<PrincipalPlane>) {
        if plane.is_some() || self.pinned_drawing_plane().is_some() {
            let start = self.gesture.sketch.start.unwrap_or(Vec3::ZERO);
            let local = |app: &Self, point: Option<Vec3>| {
                point.map(|point| app.drawing_local_delta(start, point))
            };
            let end = local(self, self.gesture.sketch.end);
            let cursor = local(self, self.gesture.sketch.cursor);
            self.face_workflow.set_datum(plane);
            self.gesture.sketch.plane = self.plane_of_next_arc(start);
            self.gesture.sketch.end = end.map(|p| self.drawing_world_delta(start, p));
            self.gesture.sketch.cursor = cursor.map(|p| self.drawing_world_delta(start, p));
            self.hover.snap = None;
        }
        self.digest = self.catalog.format(
            "digest-face-workflow-datum",
            &BTreeMap::from([("datum", self.catalog.text(self.drawing_plane_label()))]),
        );
    }
}

pub(crate) fn arc_geometry(start: Vec3, end: Vec3, bulge: Vec3) -> Option<ArcGeometry> {
    if (start.z - end.z).abs() > APPROXIMATION || (start.z - bulge.z).abs() > APPROXIMATION {
        return None;
    }
    if 2.0 * length(cross(end - start, bulge - start)) <= ROUNDING {
        return None;
    }
    let center = Vec3 {
        z: start.z,
        ..circumcenter(start, end, bulge)?
    };
    let radius = length(center - start);
    let end_radius = length(center - end);
    if !radius.is_finite()
        || radius <= 0.01
        || (radius - end_radius).abs() > ACCUMULATED_ROUNDING * radius.max(end_radius).max(1.0)
    {
        return None;
    }
    let cross = (end.x - start.x) * (bulge.y - start.y) - (end.y - start.y) * (bulge.x - start.x);
    Some(ArcGeometry {
        start,
        end,
        center,
        clockwise: cross > 0.0,
    })
}

fn point_line_signed_distance(point: Vec3, start: Vec3, end: Vec3) -> f64 {
    let chord = end - start;
    let length = chord.x.hypot(chord.y);
    if length <= ROUNDING {
        0.0
    } else {
        (chord.x * (point.y - start.y) - chord.y * (point.x - start.x)) / length
    }
}
