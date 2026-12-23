//! What Offset and Revolve take: a drawn closed outline in its own plane, flat
//! or upright, and why a selected one is not taken (review R1223og-PP-13).
use super::profile_extrusion::placed_direction;
use crate::*;

/// Whether a definition is a sketch on its workplane and nothing more, as older
/// versions stored an upright rectangle.
fn bare_sketch(snapshot: &Snapshot, definition_id: DefinitionId) -> bool {
    let Some([workplane, sketch]) = snapshot
        .definition(definition_id)
        .map(|definition| definition.feature_ids())
    else {
        return false;
    };
    let kind = |id| snapshot.feature(id).map(|feature| feature.kind());
    matches!(kind(*workplane), Some(FeatureKind::Workplane(_)))
        && matches!(kind(*sketch), Some(FeatureKind::Sketch(_)))
}

/// The parts Push/Pull works on; `None` is every part.
pub(crate) struct PushPullReach(Option<BTreeSet<InstancePath>>);

impl PushPullReach {
    pub(crate) fn holds(&self, path: &InstancePath) -> bool {
        self.0.as_ref().is_none_or(|paths| paths.contains(path))
    }
}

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
    /// The one selected part and its definition, picked in the view or in the
    /// outliner.
    fn selected_part(&self) -> Option<(InstancePath, DefinitionId)> {
        if let Some(selection) = &self.selection.primary {
            return Some((selection.instance_path.clone(), selection.definition_id));
        }
        let paths = self.selected_instance_paths();
        let path = paths.first().filter(|_| paths.len() == 1)?;
        self.active_scene_query()
            .into_iter()
            .find(|occurrence| occurrence.instance_path == *path)
            .map(|occurrence| (occurrence.instance_path, occurrence.definition_id))
    }

    fn selected_definition(&self) -> Option<DefinitionId> {
        self.selected_part().map(|(_, definition_id)| definition_id)
    }

    /// The front of the outline drawn as `definition_id` at `instance_path`.
    pub(crate) fn drawn_profile_face(
        &self,
        definition_id: DefinitionId,
        instance_path: InstancePath,
    ) -> SelectionId {
        let mut face = SelectionId {
            definition_id,
            instance_path,
            element: ElementId::Face {
                axis: Axis::Z,
                side: Side::Maximum,
            },
        };
        if let Some(profile) = self.drawn_profile(&self.document.current(), &face) {
            face.element = face_element_from_normal(profile.normal);
        }
        face
    }

    /// The face Offset and Revolve work on: the one picked in the view, or that
    /// of the one outline selected otherwise, as the outliner does.
    pub(crate) fn selected_outline_face(&self) -> Option<SelectionId> {
        if self.push_pull_face_selected() {
            return self.selection.primary.clone();
        }
        let (path, definition_id) = self.selected_part()?;
        drawn_outline(&self.document.current(), definition_id)?;
        Some(self.drawn_profile_face(definition_id, path))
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

    /// The parts a drawn outline is pushed into: all of them, those anywhere in the opened
    /// group, its subgroups and components included, or those of the opened component.
    pub(crate) fn push_pull_reach(&self, snapshot: &Snapshot) -> PushPullReach {
        let items = match self.selection.edit_context.last() {
            None => return PushPullReach(None),
            Some(EditContext::Group(group)) => {
                let mut items = snapshot.scene_query();
                items.retain(|item| {
                    let root = item.instance_path.root_occurrence();
                    Self::group_contains_occurrence(snapshot, *group, root)
                });
                items
            }
            Some(EditContext::Definition { .. }) => self.active_scene_query_for_snapshot(snapshot),
        };
        PushPullReach(Some(
            items.into_iter().map(|item| item.instance_path).collect(),
        ))
    }

    /// Refuses a selected part or outline Push/Pull cannot work on and says why: it is
    /// used up, hidden, or outside the opened group or component.
    pub(crate) fn refuse_push_pull_out_of_reach(&mut self, path: &InstancePath) -> bool {
        // A typed correction plans from the document before the step it corrects, which
        // may have used the outline up.
        let snapshot = self.push_pull_planning_snapshot();
        let named = |item: &SceneOccurrence| item.instance_path == *path;
        if self
            .active_scene_query_for_snapshot(&snapshot)
            .iter()
            .any(named)
        {
            return false;
        }
        self.status_key = match snapshot.scene_query().into_iter().find(named) {
            Some(item) if !item.visible => "error-push-pull-hidden",
            Some(_) if !self.selection.edit_context.is_empty() => "error-push-pull-outside-context",
            Some(_) => "error-push-pull-inside-component",
            // Used up.
            None => "error-push-pull-selection-required",
        };
        self.digest = self.catalog.text(self.status_key);
        true
    }

    /// Why Offset or Revolve does not take the selection, which is not one
    /// closed outline or a kind of outline it cannot work on; `None` when
    /// nothing is selected or the outline is fine.
    pub(crate) fn profile_unavailable_key(&self, command: AppCommand) -> Option<&'static str> {
        let snapshot = self.document.current();
        let definition_id = self.selected_definition()?;
        let Some((segments, closed)) = drawn_outline(&snapshot, definition_id) else {
            return Some(if bare_sketch(&snapshot, definition_id) {
                "command-unavailable-sketch-outline"
            } else {
                "command-unavailable-not-an-outline"
            });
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
