//! What Offset and Revolve take: a drawn closed outline in its own plane, flat
//! or upright, and why a selected one is not taken (review R1223og-PP-13).
use super::profile_extrusion::placed_direction;
use crate::*;

/// The segments of a definition that is one drawn outline, and whether it is closed.
fn drawn_outline(
    snapshot: &Snapshot,
    definition_id: DefinitionId,
) -> Option<(&[ProfileSegment], bool)> {
    let [feature_id] = snapshot.definition(definition_id)?.feature_ids() else {
        return None;
    };
    match snapshot.feature(*feature_id)?.kind() {
        FeatureKind::Profile { segments, closed } => Some((segments, *closed)),
        _ => None,
    }
}

pub(crate) fn holds_spline(segments: &[ProfileSegment]) -> bool {
    segments
        .iter()
        .any(|segment| matches!(segment, ProfileSegment::Spline { .. }))
}

impl KetchupApp {
    /// The definition of the one selected part, picked in the view or in the
    /// outliner.
    fn selected_definition(&self) -> Option<DefinitionId> {
        if let Some(selection) = &self.selection.primary {
            return Some(selection.definition_id);
        }
        let paths = self.selected_instance_paths();
        let path = paths.first().filter(|_| paths.len() == 1)?;
        self.active_scene_query()
            .into_iter()
            .find(|occurrence| occurrence.instance_path == *path)
            .map(|occurrence| occurrence.definition_id)
    }

    /// Asks for a face to push or pull. An outline stored as one spline, as
    /// older files have it, has none to pick and is named instead.
    pub(crate) fn refuse_push_pull_without_face(&mut self) {
        let snapshot = self.document.current();
        let spline = self
            .selected_definition()
            .and_then(|id| drawn_outline(&snapshot, id))
            .is_some_and(|(segments, _)| holds_spline(segments));
        self.status_key = "error-push-pull-selection-required";
        self.digest = self.catalog.text(if spline {
            "error-drawn-shape-spline"
        } else {
            self.status_key
        });
    }

    /// Why Offset or Revolve does not take the selection, which is not one
    /// closed outline or a kind of outline it cannot work on; `None` when
    /// nothing is selected or the outline is fine.
    pub(crate) fn profile_unavailable_key(&self, command: AppCommand) -> Option<&'static str> {
        let snapshot = self.document.current();
        let definition_id = self.selected_definition()?;
        let Some((segments, closed)) = drawn_outline(&snapshot, definition_id) else {
            return Some("command-unavailable-not-an-outline");
        };
        if !closed {
            return Some("command-unavailable-open-outline");
        }
        if holds_spline(segments) {
            return Some("command-unavailable-spline-outline");
        }
        let straight = segments
            .iter()
            .any(|segment| matches!(segment, ProfileSegment::Line { .. }));
        let offset_fits = !straight
            || ketchup_model::exact_product::exact_planar_offset_profile(
                segments,
                closed,
                snapshot.tolerance(),
            )
            .is_some();
        (command == AppCommand::PlanarOffset && !offset_fits)
            .then_some("command-unavailable-mixed-outline")
    }

    /// The point of the revolved outline's plane a click means: a snap, brought
    /// into that plane, or the plane itself under the pointer.
    pub(crate) fn revolve_axis_point_at_screen(&self, pointer: Pos2, rect: Rect) -> Option<Vec3> {
        let world = self.solid_tools.revolve.as_ref()?.source.world_transform;
        let origin = world.transform_point([0.0; 3]);
        let (x, _) = placed_direction(world, [1.0, 0.0, 0.0])?;
        let (y, _) = placed_direction(world, [0.0, 1.0, 0.0])?;
        let frame = WorkplaneFrame {
            origin_mm: origin,
            x_axis: x.into(),
            y_axis: y.into(),
            normal: cross(x, y).into(),
        };
        if frame.normal[2].abs() >= 1.0 - ROUNDING {
            return self.viewport_point_at_screen(pointer, rect, origin[2]);
        }
        self.scene_snap_at_screen(pointer, rect, drawing_plane::DRAWING_SNAP_PIXELS, None)
            .map(|snap| snap.position_mm)
            .or_else(|| {
                self.datum_snap_at_screen(pointer, rect, Some(frame))
                    .map(|(point, _)| point)
            })
            .or_else(|| self.screen_to_workplane(pointer, rect, frame))
    }
}

impl RevolveSourcePlan {
    /// A point of the model in the coordinates of the outline's own plane.
    pub(crate) fn local_point(&self, point_mm: Vec3) -> Option<[f64; 2]> {
        let local = inverse_transform_point(self.world_transform, point_mm)?;
        Some([local.x, local.y])
    }
}
