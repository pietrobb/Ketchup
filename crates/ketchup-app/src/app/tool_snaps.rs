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
/// How near the locked axis, in points, the pointer goes along it: the edges and faces it
/// crosses there lie behind the axis by chance and would throw the point far off. Farther
/// away it points at them.
const ALONG_AXIS_PIXELS: f32 = 16.0;

/// The way from `centre` to `point` in the plane square to `axis`.
fn arm_in_plane(point: Vec3, centre: Vec3, axis: Axis) -> Vec3 {
    let way = axis_direction(axis);
    point - centre - way * dot(point - centre, way)
}

/// Whether the definition has no body, as a shape drawn on a face.
pub(crate) fn is_flat_shape(snapshot: &Snapshot, definition_id: DefinitionId) -> bool {
    snapshot
        .definition(definition_id)
        .is_some_and(|definition| {
            definition.feature_ids().iter().all(|feature_id| {
                snapshot
                    .feature(*feature_id)
                    .is_some_and(|feature| !feature.kind().produces_body())
            })
        })
}

/// Whether the model holds a body, on its own or inside a component. A component has no
/// features itself.
pub(crate) fn holds_a_solid(snapshot: &Snapshot) -> bool {
    let is_solid = |definition: DefinitionId| !is_flat_shape(snapshot, definition);
    let mut used: BTreeSet<_> = (snapshot.occurrences())
        .map(|part| part.definition_id())
        .collect();
    if used.iter().any(|definition| is_solid(*definition)) {
        return true;
    }
    let mut parts = BTreeMap::<_, Vec<_>>::new();
    for part in snapshot.local_occurrences() {
        let inside = parts.entry(part.key().definition_id).or_default();
        inside.push(part.definition_id());
    }
    let mut open: Vec<_> = used.iter().copied().collect();
    while let Some(component) = open.pop() {
        for definition in parts.remove(&component).unwrap_or_default() {
            if is_solid(definition) {
                return true;
            }
            if used.insert(definition) {
                open.push(definition);
            }
        }
    }
    false
}

impl KetchupApp {
    /// What a click of Select takes at `pointer`: an edge or a point where it is close enough
    /// to be meant, otherwise the face under the pointer.
    pub(crate) fn clicked_by_select(&self, pointer: Pos2, rect: Rect) -> Option<SelectionId> {
        self.hover
            .snap
            .as_ref()
            .filter(|_| self.hover.overlap_index == 0)
            .filter(|snap| {
                matches!(
                        snap.reference.element,
                        ElementId::Edge(_) | ElementId::EdgeMidpoint(_)
                    ) || (matches!(snap.reference.element, ElementId::TopologicalEdge { .. })
                        && matches!(
                            snap.kind,
                            SnapKind::Edge | SnapKind::Midpoint | SnapKind::Center
                        )
                        && self
                            .project(snap.position_mm, rect)
                            .distance(pointer)
                            <= 3.0
                        && (snap.kind != SnapKind::Center
                            || self.hover.target.as_ref().is_some_and(|hit| {
                                hit.instance_path == snap.reference.instance_path
                            })))
                        || (matches!(snap.reference.element, ElementId::Snap { .. })
                            && self.hover.target.as_ref().is_none_or(|hit| {
                                hit.instance_path != snap.reference.instance_path
                            }))
                        // A line of an underlay where no part is under the pointer.
                        || (matches!(snap.reference.element, ElementId::Underlay { .. })
                            && self.hover.target.is_none())
            })
            .map(|snap| snap.reference.clone())
            .or_else(|| self.hover.target.clone())
    }

    /// The marked point Move grabs. Where parts share it, it is that of a selected one, so
    /// the corner of a neighbour does not take the selection away (R1223og-MV-2).
    pub(crate) fn grabbed_snap(&self, pointer: Pos2, rect: Rect) -> Option<SnapResult> {
        let marked = (self.hover.snap.clone()).filter(|snap| snap.kind != SnapKind::Face)?;
        let selected = |snap: &SnapResult| self.selection.contains(&snap.reference.instance_path);
        if selected(&marked) {
            return Some(marked);
        }
        let shared = (self.scene_snaps_near(pointer, rect, 8.0).into_iter())
            .map(|(_, snap)| snap)
            .find(|snap| {
                snap.kind != SnapKind::Face
                    && selected(snap)
                    && length(snap.position_mm - marked.position_mm) <= APPROXIMATION
            });
        Some(shared.unwrap_or(marked))
    }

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

    /// The marked point a move grabbed by `drag` goes to, none of the parts it moves or
    /// copies. An underlay's lines share one path; those of what moves are not offered as
    /// snaps at all (UI-63).
    pub(crate) fn move_target(&self, drag: &MoveDrag) -> Option<&SnapResult> {
        self.hover.snap.as_ref().filter(|snap| {
            snap.kind != SnapKind::Face
                && (matches!(snap.reference.element, ElementId::Underlay { .. })
                    || !self.move_drag_applies_to_path(drag, &snap.reference.instance_path))
        })
    }

    /// The snap to mark for the active tool: the hovered one, for Fillet and Chamfer the edge
    /// they take of those that coincide, for the Dimension tool on the
    /// model the corner it takes rather than a line of a drawing hidden behind the part.
    pub(crate) fn snap_for_tool(&self, rect: Rect) -> Option<SnapResult> {
        let snap = self.hover.snap.clone();
        let dimension = matches!(
            self.active_tool,
            ActiveTool::UnderlayDimension | ActiveTool::UnderlayAlignedDimension
        );
        let Some(pointer) = self.hover.pointer else {
            return snap;
        };
        if !dimension {
            return snap.map(|snap| self.finish_edge_snap(snap, pointer, rect));
        }
        self.model_dimension_snap(pointer, rect).or_else(|| {
            snap.filter(|snap| {
                !self.dimensions_the_model() || !self.hidden_behind_a_part(snap, pointer, rect)
            })
        })
    }

    /// Whether `snap` is a point of a drawing with a part in front of it.
    fn hidden_behind_a_part(&self, snap: &SnapResult, pointer: Pos2, rect: Rect) -> bool {
        underlay_of(&snap.reference).is_some()
            && self.behind_a_part(snap.position_mm, pointer, rect)
    }

    /// Whether the face of a part under `pointer` is in front of `point`.
    pub(crate) fn behind_a_part(&self, point: Vec3, pointer: Pos2, rect: Rect) -> bool {
        let (_, _, forward) = self.camera_basis();
        self.surface_hit_at_screen(pointer, rect)
            .is_some_and(|hit| {
                dot(point - hit.point, forward) > DEFAULT_LINEAR_TOLERANCE_MM
                    && dot(point - hit.point, hit.normal) < -DEFAULT_LINEAR_TOLERANCE_MM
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
            // The faces of Shell are pointed at, not snapped to.
            ActiveTool::Shell => false,
            ActiveTool::Fillet | ActiveTool::Chamfer => {
                kind == SnapKind::Edge
                    && matches!(reference.element, ElementId::TopologicalEdge { .. })
            }
            _ => true,
        }
    }

    /// Whether what `reference` names has no body: a drawing or a flat shape. A hole on an
    /// edge or a corner of a body, the drilled part's or its neighbour's, would lie half
    /// outside the part.
    fn is_drawn_only(&self, reference: &SelectionId) -> bool {
        underlay_of(reference).is_some()
            || is_flat_shape(&self.document.current(), reference.definition_id)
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

    /// Whether the pointer is off the locked axis, so that it points at what is there.
    fn points_beside_axis(&self, pointer: Pos2, rect: Rect, (start, axis): (Vec3, Axis)) -> bool {
        self.view_ray(pointer, rect)
            .and_then(|ray| axis_travel_along(&ray, start, axis))
            // None: the axis points into the view.
            .is_none_or(|travel| {
                let on_axis = start + axis_direction(axis) * travel;
                self.project(on_axis, rect).distance(pointer) > ALONG_AXIS_PIXELS
            })
    }

    /// Whether an edge or a face at `point` says how far along the axis to go: pointed at
    /// beside the axis, or where the axis meets its level.
    pub(crate) fn gives_level(
        &self,
        pointer: Pos2,
        rect: Rect,
        locked: (Vec3, Axis),
        point: Vec3,
    ) -> bool {
        let end = self.project(Self::on_locked_axis(locked, point), rect);
        end.distance(pointer) <= ALONG_AXIS_PIXELS || self.points_beside_axis(pointer, rect, locked)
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
                        let ends = [part, snap].map(|snap| self.project(snap.position_mm, rect));
                        let both_edges = [part, snap].iter().all(|s| s.kind == SnapKind::Edge);
                        length(part.position_mm - snap.position_mm) <= DEFAULT_LINEAR_TOLERANCE_MM
                            || (both_edges && ends[0].distance(ends[1]) < 1.0)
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
