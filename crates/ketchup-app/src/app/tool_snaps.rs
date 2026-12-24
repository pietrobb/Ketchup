//! The point a tool takes is the one its mark shows. With an axis locked a point beside the
//! axis counts by how far along the axis it lies, so a post is drawn as tall as another one
//! (R1223og-SN-6, MV-4); Rotate, Hole and Dimension use only the points that make sense for
//! them, and only those are marked (MV-6, PP-10, SN-9).
use super::underlay_snapping::underlay_of;
use crate::*;

/// The dashes of the guide from a point to where it falls on the locked axis, in points.
const GUIDE_DASH: f32 = 5.0;
const GUIDE_GAP: f32 = 4.0;

impl KetchupApp {
    /// The axis an arrow key pinned the point being placed to, and the point it goes
    /// through: the start of the line, the first point measured or the point grabbed.
    pub(crate) fn locked_axis(&self) -> Option<(Vec3, Axis)> {
        match self.active_tool {
            ActiveTool::Line => {
                let sketch = &self.gesture.sketch;
                sketch.start.zip(sketch.axis_lock)
            }
            ActiveTool::Measure => self.measure_anchor().zip(self.measure_axis_lock()),
            ActiveTool::Move => self
                .move_session()
                .and_then(|(drag, _)| Some((drag.pointer_start_world, drag.axis?))),
            _ => None,
        }
    }

    /// Whether the point being placed may be taken from a snap at `point`: anywhere without
    /// a locked axis. With one, off it, only from a point that says how far to go: not one
    /// level with the start, and on an edge only when all of the edge lies as far, which
    /// `level` tells for the direction of the axis.
    pub(crate) fn snap_fits_locked_axis(
        locked: Option<(Vec3, Axis)>,
        point: Vec3,
        level: impl Fn(Vec3) -> bool,
    ) -> bool {
        let Some((start, axis)) = locked else {
            return true;
        };
        let way = axis_direction(axis);
        let travel = dot(point - start, way);
        let on_axis = length(point - start - way * travel) <= DEFAULT_LINEAR_TOLERANCE_MM;
        on_axis || (travel.abs() > limits::MIN_LENGTH_MM && level(way))
    }

    /// Where `point` falls on the locked axis.
    pub(crate) fn on_locked_axis((start, axis): (Vec3, Axis), point: Vec3) -> Vec3 {
        let way = axis_direction(axis);
        start + way * dot(point - start, way)
    }

    /// The point the mark shows and the tool takes, if it shows one.
    pub(crate) fn marked_point(&self) -> Option<Vec3> {
        self.hover
            .snap
            .as_ref()
            .filter(|snap| snap.kind != SnapKind::Face)
            .map(|snap| snap.position_mm)
    }

    /// The marked point a move grabbed by `drag` goes to. An underlay's lines share one path;
    /// those of what moves are not offered as snaps at all (UI-63).
    pub(crate) fn move_target(&self, drag: &MoveDrag) -> Option<&SnapResult> {
        self.hover.snap.as_ref().filter(|snap| {
            snap.kind != SnapKind::Face
                && (matches!(snap.reference.element, ElementId::Underlay { .. })
                    || snap.reference.instance_path != drag.selection.instance_path)
        })
    }

    /// The snap under the pointer as the active tool uses it, none where it would not.
    pub(crate) fn snap_for_tool(&self, rect: Rect) -> Option<SnapResult> {
        let snap = self.hover.snap.clone();
        match self.active_tool {
            ActiveTool::Rotate => snap.filter(|snap| self.turns_to(snap)),
            ActiveTool::Hole => snap.filter(|snap| self.drills_at(snap, rect)),
            ActiveTool::UnderlayDimension | ActiveTool::UnderlayAlignedDimension => self
                .hover
                .pointer
                .and_then(|pointer| self.model_dimension_snap(pointer, rect))
                .or(snap),
            _ => snap,
        }
    }

    /// Whether an arm of the turn goes to `snap`. Along an edge the angle is the pointer's,
    /// kept to its steps; the part being turned is no target of its own turn.
    fn turns_to(&self, snap: &SnapResult) -> bool {
        let Some((drag, _)) = self.rotate_session() else {
            return true;
        };
        !matches!(snap.kind, SnapKind::Edge)
            && (drag.reference_mm.is_none()
                || !self.rotate_drag_applies_to_path(drag, &snap.reference.instance_path))
    }

    /// The arm of a turn about `centre` the pointer gives, in the plane square to `axis`,
    /// and whether it goes to a marked point.
    pub(crate) fn rotation_arm_at_screen(
        &self,
        pointer: Pos2,
        rect: Rect,
        centre: Vec3,
        axis: Axis,
    ) -> Option<(Vec3, bool)> {
        let way = axis_direction(axis);
        let in_plane = |point: Vec3| point - centre - way * dot(point - centre, way);
        let long_enough = |arm: &Vec3| length(*arm) >= ROTATION_MIN_ARM_MM;
        if let Some(arm) = self.marked_point().map(in_plane).filter(long_enough) {
            return Some((arm, true));
        }
        self.screen_to_rotation_plane(pointer, rect, centre, axis)
            .map(|point| (point - centre, false))
    }

    /// Whether a hole goes to `snap`: a point drawn on the face pointed at, or the centre of
    /// something round there. The edges and corners of the part itself would put half of
    /// the hole outside it.
    fn drills_at(&self, snap: &SnapResult, rect: Rect) -> bool {
        let own = self.hover.pick.as_ref().is_some_and(|pick| {
            pick.primary.reference.instance_path == snap.reference.instance_path
        });
        let on_face = || {
            self.hover
                .pointer
                .and_then(|pointer| self.surface_hit_at_screen(pointer, rect))
                .is_some_and(|hit| {
                    dot(snap.position_mm - hit.point, hit.normal).abs()
                        <= DEFAULT_LINEAR_TOLERANCE_MM
                })
        };
        snap.kind == SnapKind::Face || ((!own || snap.kind == SnapKind::Center) && on_face())
    }

    /// Whether what is under the pointer is a part rather than a line of a drawing; without
    /// any drawing to dimension every point is the model's. A corner of a part that stands
    /// on a point of the drawing is the part's, except seen straight from above, as a plan.
    pub(crate) fn points_at_a_part(&self) -> bool {
        if self.underlay_draw_target().is_none() && !self.has_drawing_to_draw_into() {
            return true;
        }
        if let Some(snap) = &self.hover.snap {
            let on_a_part = || {
                let (_, _, forward) = self.camera_basis();
                let near = self.hover.pointer.zip(self.camera.viewport_rect);
                forward.z > ROUNDING - 1.0
                    && near.is_some_and(|(pointer, rect)| {
                        self.scene_snaps_near(pointer, rect, 8.0)
                            .iter()
                            .any(|(_, part)| {
                                length(part.position_mm - snap.position_mm)
                                    <= DEFAULT_LINEAR_TOLERANCE_MM
                            })
                    })
            };
            return underlay_of(&snap.reference).is_none() || on_a_part();
        }
        self.hover
            .pick
            .as_ref()
            .is_some_and(|pick| underlay_of(&pick.primary.reference).is_none())
    }

    /// With an axis locked and a point beside it marked, the dashed way from the point to
    /// where it falls on the axis.
    pub(crate) fn paint_axis_guide(&self, painter: &egui::Painter, rect: Rect) {
        let (Some(locked), Some(point)) = (self.locked_axis(), self.marked_point()) else {
            return;
        };
        let ends = [point, Self::on_locked_axis(locked, point)].map(|end| self.project(end, rect));
        if ends[0].distance(ends[1]) < 1.0 {
            return;
        }
        let color = measure_axis::axis_color(Some(locked.1)).unwrap_or(Color32::WHITE);
        painter.extend(egui::Shape::dashed_line(
            &ends,
            Stroke::new(1.0_f32, color),
            GUIDE_DASH,
            GUIDE_GAP,
        ));
    }
}
