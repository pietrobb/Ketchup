//! The point a tool takes is the one its mark shows. With an axis locked a point beside the
//! axis counts by how far along the axis it lies, so a post is drawn as tall as another one
//! (R1223og-SN-6, MV-4); Rotate, Hole and Dimension use only the points that make sense for
//! them, and only those are marked (MV-6, PP-10, SN-9).
use super::flat_face::SurfaceHit;
use super::underlay_snapping::underlay_of;
use crate::*;

/// The dashes of the guide from a point to where it falls on the locked axis, in points.
const GUIDE_DASH: f32 = 5.0;
const GUIDE_GAP: f32 = 4.0;
/// How near the pointer an edge beside the locked axis must put the point, in points. The
/// edges behind the axis would else throw it far off each time the pointer crosses one.
const LEVEL_EDGE_PIXELS: f32 = 16.0;

/// The way from `centre` to `point` in the plane square to `axis`.
fn arm_in_plane(point: Vec3, centre: Vec3, axis: Axis) -> Vec3 {
    let way = axis_direction(axis);
    point - centre - way * dot(point - centre, way)
}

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

    /// The snap to mark for the active tool: the hovered one, for the Dimension tool on the
    /// model the corner it takes rather than a line of a drawing hidden behind the part.
    pub(crate) fn snap_for_tool(&self, rect: Rect) -> Option<SnapResult> {
        let snap = self.hover.snap.clone();
        let dimension = matches!(
            self.active_tool,
            ActiveTool::UnderlayDimension | ActiveTool::UnderlayAlignedDimension
        );
        let Some(pointer) = self.hover.pointer.filter(|_| dimension) else {
            return snap;
        };
        self.model_dimension_snap(pointer, rect).or_else(|| {
            snap.filter(|snap| {
                !self.dimensions_the_model() || !self.hidden_behind_a_part(snap, pointer, rect)
            })
        })
    }

    /// Whether `snap` is a point of a drawing with a part in front of it.
    fn hidden_behind_a_part(&self, snap: &SnapResult, pointer: Pos2, rect: Rect) -> bool {
        let (_, _, forward) = self.camera_basis();
        underlay_of(&snap.reference).is_some()
            && self
                .surface_hit_at_screen(pointer, rect)
                .is_some_and(|hit| {
                    dot(snap.position_mm - hit.point, forward) > DEFAULT_LINEAR_TOLERANCE_MM
                        && dot(snap.position_mm - hit.point, hit.normal)
                            < -DEFAULT_LINEAR_TOLERANCE_MM
                })
    }

    /// The face under the pointer, for the Hole tool.
    pub(crate) fn face_to_drill(&self, pointer: Pos2, rect: Rect) -> Option<SurfaceHit> {
        (self.active_tool == ActiveTool::Hole)
            .then(|| self.surface_hit_at_screen(pointer, rect))
            .flatten()
    }

    /// Whether the active tool can take a snap of this kind at `point`; `face` is
    /// [`Self::face_to_drill`].
    pub(crate) fn tool_takes_snap(
        &self,
        reference: &SelectionId,
        kind: SnapKind,
        point: Vec3,
        face: Option<&SurfaceHit>,
    ) -> bool {
        match self.active_tool {
            ActiveTool::Rotate => self.turns_to(reference, kind, point),
            ActiveTool::Hole => face.is_some_and(|hit| {
                dot(point - hit.point, hit.normal).abs() <= DEFAULT_LINEAR_TOLERANCE_MM
                    && (kind == SnapKind::Center || self.is_drawn_only(reference))
            }),
            _ => true,
        }
    }

    /// Whether what `reference` names has no body: a drawing or a flat shape. A hole on an
    /// edge or a corner of a body, the drilled part's or its neighbour's, would lie half
    /// outside the part.
    fn is_drawn_only(&self, reference: &SelectionId) -> bool {
        underlay_of(reference).is_some()
            || self
                .document
                .current()
                .definition(reference.definition_id)
                .is_some_and(|definition| {
                    let snapshot = self.document.current();
                    definition.feature_ids().iter().all(|id| {
                        snapshot.feature(*id).is_some_and(|feature| {
                            matches!(
                                feature.kind(),
                                FeatureKind::Profile { .. } | FeatureKind::Sketch(_)
                            )
                        })
                    })
                })
    }

    /// Whether an arm of the turn goes to `point`. Along an edge the angle is the pointer's,
    /// kept to its steps; the part being turned is no target of its own turn, and a point
    /// over the centre has no direction.
    fn turns_to(&self, reference: &SelectionId, kind: SnapKind, point: Vec3) -> bool {
        let Some((drag, _)) = self.rotate_session() else {
            return true;
        };
        kind != SnapKind::Edge
            && length(arm_in_plane(point, drag.centre_mm, drag.axis)) >= ROTATION_MIN_ARM_MM
            && (drag.reference_mm.is_none()
                || !self.rotate_drag_applies_to_path(drag, &reference.instance_path))
    }

    /// Whether an edge beside the locked axis puts the point near the pointer.
    pub(crate) fn level_edge_is_near(
        locked: Option<(Vec3, Axis)>,
        kind: SnapKind,
        point: Vec3,
        distance_px: impl Fn(Vec3) -> f32,
    ) -> bool {
        kind != SnapKind::Edge
            || locked.is_none_or(|locked| {
                distance_px(Self::on_locked_axis(locked, point)) <= LEVEL_EDGE_PIXELS
            })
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
        let marked = self
            .marked_point()
            .map(|point| arm_in_plane(point, centre, axis))
            .filter(|arm| length(*arm) >= ROTATION_MIN_ARM_MM);
        if let Some(arm) = marked {
            return Some((arm, true));
        }
        self.screen_to_rotation_plane(pointer, rect, centre, axis)
            .map(|point| (point - centre, false))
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
                let from_above = forward.z <= ROUNDING - 1.0;
                let near = self.hover.pointer.zip(self.camera.viewport_rect);
                near.is_some_and(|(pointer, rect)| {
                    let same_place = |part: &SnapResult| {
                        length(part.position_mm - snap.position_mm) <= DEFAULT_LINEAR_TOLERANCE_MM
                    };
                    !from_above
                        && (self.hidden_behind_a_part(snap, pointer, rect)
                            || (self.scene_snaps_near(pointer, rect, 8.0).iter())
                                .any(|(_, part)| same_place(part)))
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
