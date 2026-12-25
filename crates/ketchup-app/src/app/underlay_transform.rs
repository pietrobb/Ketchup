//! Moving and turning a selected underlay with the Move and Rotate tools: the gesture is the
//! model's, and its edit goes into the underlay's placement as a fit's does, one Undo step.

use super::underlay_edit::{FindRegions, UnderlayEditError};
use super::underlay_snapping::{underlay_of, underlay_reference};
use crate::gesture::DrawingCopyCorrection;
use crate::transform_operation::{TransformPlan, TransformTarget};
use crate::*;
use ketchup_assistant::sidecar::MAX_CAD_GENERATED_OCCURRENCES;
use ketchup_model::underlay::UnderlayId;
use ketchup_model::underlay::drawn::in_lines;
use ketchup_model::underlay::edits::UnderlayObjectError;
use ketchup_model::underlay::objects::Affine;
use ketchup_model::underlay::placement::{UnderlayFitError, plan_underlay_edit};

impl KetchupApp {
    /// The underlay selected alone, while the document still has it.
    pub(crate) fn selected_underlay(&self) -> Option<UnderlayId> {
        let id = self.selection.underlay()?;
        (self.selection.occurrences.is_empty()
            && self.selection.primary.is_none()
            && self.selection.groups.is_empty()
            && self.document.current().underlay(id).is_some())
        .then_some(id)
    }

    /// Where the pointer meets the plane the drawing `id` lies flat or stands in, or the
    /// plane parallel to it `through` a point: a view's plane is upright, so a point on a
    /// horizontal plane is none of its points seen straight on, and a drag on one never
    /// moves it up or down (review 2026-10-29 UO-69).
    pub(crate) fn screen_to_underlay_plane(
        &self,
        id: UnderlayId,
        pointer: Pos2,
        rect: Rect,
        through: Option<Vec3>,
    ) -> Option<Vec3> {
        let underlay = self.document.current().underlay(id)?.clone();
        let (x_axis, y_axis, _) = underlay.view.plane.axes();
        let origin_mm = through.map_or_else(
            || underlay.world_transform().transform_point([0.0; 3]),
            |point| [point.x, point.y, point.z],
        );
        let frame = WorkplaneFrame {
            origin_mm,
            x_axis,
            y_axis,
            normal: cross(x_axis, y_axis),
        };
        self.screen_to_workplane(pointer, rect, frame)
    }

    /// Selects the underlay `id` alone, so Move and Rotate place it.
    pub(crate) fn select_underlay(&mut self, id: UnderlayId) {
        let Some(name) = self
            .document
            .current()
            .underlay(id)
            .map(|underlay| underlay.name.clone())
        else {
            return;
        };
        self.end_transform_correction();
        self.selection.select_underlay(id);
        self.digest = self.catalog.format(
            "digest-underlay-selected",
            &BTreeMap::from([("name", name)]),
        );
    }

    /// Selects the whole drawing of underlay `id`, no object picked in it, so Move and
    /// Rotate place the drawing.
    pub(crate) fn select_whole_underlay(&mut self, id: UnderlayId) {
        self.select_underlay(id);
        if self.selected_underlay() == Some(id) {
            self.digest = self.catalog.text("digest-underlay-whole-selected");
        }
    }

    pub(super) fn refuse_underlay_edit(&mut self, reason: String) {
        self.digest = self.catalog.format(
            "digest-underlay-edit-failed",
            &BTreeMap::from([("reason", reason)]),
        );
    }

    /// Refuses, in the status line, a move or turn of an underlay that would leave the
    /// plane it stands on.
    pub(crate) fn underlay_drag_refused(
        &mut self,
        selection: &SelectionId,
        off_plane: bool,
    ) -> bool {
        let refused = off_plane && underlay_of(selection).is_some();
        if refused {
            self.refuse_underlay_edit(UnderlayFitError::OffPlane.to_string());
        }
        refused
    }

    /// Refuses, in the status line and by its own reason, a move or turn by `edit` of the
    /// underlay `selection` names that its placement does not take, such as one past the
    /// model's range: the plan of it is none, which the commit would call a stale preview
    /// (review 2026-10-24 UI-24).
    pub(crate) fn underlay_edit_refused(
        &mut self,
        selection: &SelectionId,
        edit: Option<Transform>,
    ) -> bool {
        let (Some(id), Some(edit)) = (underlay_of(selection), edit) else {
            return false;
        };
        let Err(error) = plan_underlay_edit(&self.document.current(), id, edit) else {
            return false;
        };
        self.refuse_underlay_edit(error.to_string());
        true
    }

    /// Refuses, in the status line, a copy of an underlay: it is placed, not copied.
    pub(crate) fn underlay_copy_refused(&mut self, copy: bool) -> bool {
        if copy {
            self.refuse_underlay_edit(self.catalog.text("error-underlay-copy"));
        }
        copy
    }

    /// Starts moving the underlay `id` from the snapped point under the pointer, or from
    /// where the pointer meets the plane of a plan, else (a plan above the eye, a view)
    /// the ground plane.
    pub(crate) fn begin_underlay_move(
        &mut self,
        id: UnderlayId,
        pointer: Pos2,
        rect: Rect,
        copy: bool,
    ) -> bool {
        let copy = copy || self.gesture.transform.move_copy;
        // Picked objects of the drawing are copied; the drawing itself is only placed.
        let objects = self.picked_underlay_objects().is_some();
        if !objects && self.underlay_copy_refused(copy) {
            return false;
        }
        let start = self
            .hover
            .snap
            .as_ref()
            .filter(|snap| snap.kind != SnapKind::Face)
            .map(|snap| snap.position_mm)
            .or_else(|| self.screen_to_underlay_plane(id, pointer, rect, None))
            .or_else(|| self.screen_to_plane(pointer, rect, 0.0));
        let Some(start) = start else {
            self.digest = self.catalog.text("digest-move-start-missed");
            return false;
        };
        let axis = self.gesture.transform.move_axis_lock;
        let axis_reference =
            axis.and_then(|axis| axis_travel_along(&self.view_ray(pointer, rect)?, start, axis));
        let snapshot = self.document.current();
        self.value_box.input = "0".to_owned();
        self.set_move_session(
            ToolSessionPhase::Gesture,
            MoveDrag {
                source_document_id: snapshot.document_id(),
                source_revision: snapshot.revision_id(),
                selection: underlay_reference(id, 0),
                objects: ObjectSet::default(),
                profile_target: None,
                pointer_start_world: start,
                plane_z: start.z,
                axis,
                axis_reference,
                pinned_way: None,
                delta_mm: Vec3::ZERO,
                copy: objects && copy,
            },
        );
        true
    }

    /// The underlay a live move or turn drags, and its edit so far: the viewport draws it
    /// there before the edit is committed. With objects picked in it the drag is theirs,
    /// and the drawing stays.
    pub(crate) fn underlay_drag_edit(&self) -> Option<(UnderlayId, Transform)> {
        if self.picked_underlay_objects().is_some() {
            return None;
        }
        let plan = match self.transform_tool.session.as_ref()? {
            ToolSession::Move { drag, .. } => self.move_transform_plan(drag),
            ToolSession::Rotate { drag, .. } => self.rotate_transform_plan(drag),
            ToolSession::Scale { .. } => None,
        }?;
        match plan.target() {
            TransformTarget::Underlay(id) => Some((*id, plan.world_edit())),
            _ => None,
        }
    }

    /// Whether the move or turn `plan` of a whole drawing waits for the regions of the
    /// areas that follow the drawing, found off the UI thread; `redo` commits it planned
    /// again on the frame they are (review 2026-10-29 UO-40).
    pub(crate) fn underlay_transform_awaits(
        &mut self,
        plan: &TransformPlan,
        redo: impl FnOnce(&mut Self, TransformPlan) + 'static,
    ) -> bool {
        let TransformTarget::Underlay(id) = *plan.target() else {
            return false;
        };
        let world_edit = plan.world_edit();
        !self.followed_regions_or_await(plan.batch(), move |app| {
            if let Some(plan) = TransformPlan::underlay(&app.document.current(), id, world_edit) {
                redo(app, plan);
            }
        })
    }

    /// The edit so far of a live move or turn, or copy, of the objects picked in a
    /// drawing: the viewport draws them there before the edit is committed.
    pub(crate) fn picked_objects_drag_edit(&self) -> Option<Transform> {
        match self.transform_tool.session.as_ref()? {
            ToolSession::Move { drag, .. } => {
                self.dragged_underlay_objects(&drag.selection)?;
                self.move_world_edit(drag)
            }
            ToolSession::Rotate { drag, .. } => {
                self.dragged_underlay_objects(&drag.selection)?;
                self.rotate_world_edit(drag)
            }
            ToolSession::Scale { .. } => None,
        }
    }

    /// The objects picked in the drawing `selection` names: a move or turn of it edits
    /// them, not where the drawing lies.
    pub(crate) fn dragged_underlay_objects(
        &self,
        selection: &SelectionId,
    ) -> Option<(UnderlayId, Vec<u32>)> {
        let id = underlay_of(selection)?;
        self.picked_underlay_objects()
            .filter(|(picked, _)| *picked == id)
    }

    /// Moves or turns the objects `ids` of the drawing of `underlay` by the document edit
    /// `edit`, or adds copies of them so placed when `copy`, as one Undo step, and keeps
    /// them picked.
    pub(crate) fn commit_underlay_objects_edit(
        &mut self,
        underlay: UnderlayId,
        ids: &[u32],
        edit: Option<Transform>,
        copy: bool,
    ) -> bool {
        let map = edit.and_then(|edit| self.map_of_lines(underlay, edit));
        let copy = copy.then(|| edit.and_then(moved_alone));
        self.commit_underlay_objects_map(underlay, ids, map, copy)
    }

    /// The document edit `edit` as a map of the lines of `underlay`.
    fn map_of_lines(&self, underlay: UnderlayId, edit: Transform) -> Option<Affine> {
        let snapshot = self.document.current();
        let found = snapshot.underlay(underlay)?;
        in_lines(&plane_part(edit), &found.plane_map())
    }

    /// [`Self::commit_underlay_objects_edit`] by `map`, a map of the drawing's lines: a
    /// grip that scales a circle about its centre gives one. `copy` for copies, with the way
    /// they go when they are only moved: a typed value then makes them again.
    pub(crate) fn commit_underlay_objects_map(
        &mut self,
        underlay: UnderlayId,
        ids: &[u32],
        map: Option<Affine>,
        copy: Option<Option<Vec3>>,
    ) -> bool {
        let result = match map {
            Some(map) => self.transform_underlay_objects(
                underlay,
                ids,
                &map,
                copy.is_some(),
                FindRegions::OffUiThread,
            ),
            None => Err(UnderlayEditError::Plan(UnderlayObjectError::InvalidMap)),
        };
        match result {
            Err(UnderlayEditError::FindingRegions(batch)) => {
                let ids = ids.to_vec();
                self.await_followed_regions(batch, move |app| {
                    app.commit_underlay_objects_map(underlay, &ids, map, copy);
                });
                true
            }
            Ok(changes) => {
                self.keep_objects_picked(underlay, ids);
                if let Some(Some(delta_mm)) = copy {
                    self.transform_tool.drawing_copy = Some(DrawingCopyCorrection {
                        revision: self.document_revision(),
                        canonical_digest: self.canonical_digest(),
                        underlay,
                        ids: ids.to_vec(),
                        delta_mm,
                        array_mode: MoveCopyArrayMode::Multiply,
                        array_count: 1,
                    });
                }
                self.digest = self.catalog.format(
                    if copy.is_some() {
                        "digest-underlay-objects-copied"
                    } else {
                        "digest-underlay-objects-moved"
                    },
                    &BTreeMap::from([("count", ids.len().to_string())]),
                ) + &self.followed_note(&changes);
                true
            }
            Err(error) => {
                self.refuse_underlay_edit(error.to_string());
                false
            }
        }
    }

    fn keep_objects_picked(&mut self, underlay: UnderlayId, ids: &[u32]) {
        self.select_underlay(underlay);
        for id in ids {
            self.selection.pick_underlay_object(*id, true);
        }
        self.status_key = "status-object-moved";
    }

    /// The copy of objects of a drawing the last Move made, while they are still picked and
    /// nothing was changed since.
    pub(super) fn current_drawing_copy(&self) -> Option<DrawingCopyCorrection> {
        let copied = self.transform_tool.drawing_copy.as_ref()?;
        let current = self.document.current();
        let picked = self.picked_underlay_objects()?;
        (copied.revision == current.revision_id()
            && copied.canonical_digest == current.canonical_digest()
            && picked == (copied.underlay, copied.ids.clone()))
            .then(|| copied.clone())
    }

    /// Makes the copies of the last copying Move of objects of a drawing again as `copied`
    /// says, after a typed distance, `x3` or `/3`: in place of those it made and in the same
    /// Undo step (R1223og-UL-G9). Refused, those it made stay.
    pub(super) fn copy_drawing_objects_again(&mut self, copied: DrawingCopyCorrection) -> bool {
        let count = copied.array_count;
        let Some(counted) = u32::try_from(count)
            .ok()
            .filter(|_| count <= MAX_CAD_GENERATED_OCCURRENCES)
        else {
            self.digest = self.catalog.format(
                "digest-copy-array-invalid",
                &BTreeMap::from([("limit", MAX_CAD_GENERATED_OCCURRENCES.to_string())]),
            );
            return false;
        };
        let step = copied.delta_mm
            * match copied.array_mode {
                MoveCopyArrayMode::Multiply => 1.0,
                MoveCopyArrayMode::Divide => 1.0 / f64::from(counted),
            };
        if length(step) < 0.01 {
            self.digest = self.catalog.text("digest-move-direction-missing");
            return false;
        }
        let mut maps = Vec::with_capacity(count);
        for at in 1..=counted {
            let way = step * f64::from(at);
            let map = match Transform::from_translation(way.x, way.y, way.z) {
                Ok(edit) => self.map_of_lines(copied.underlay, edit),
                Err(refused) => {
                    self.refuse_underlay_edit(refused.to_string());
                    return false;
                }
            };
            let Some(map) = map else {
                self.refuse_underlay_edit(UnderlayObjectError::InvalidMap.to_string());
                return false;
            };
            maps.push(map);
        }
        // The step before is planned on, so the copies take the place of those made.
        if self.document.tip_replacement_parent().is_err()
            || !self.mutate_history_with_work_recovery(DocumentStore::undo)
        {
            self.digest = self.catalog.text("digest-copy-array-unavailable");
            return false;
        }
        let ids = copied.ids.iter().copied().collect();
        let made =
            self.copy_underlay_objects(copied.underlay, &ids, &maps, FindRegions::OffUiThread);
        let changes = match made {
            Ok(changes) => changes,
            Err(refused) => {
                self.mutate_history_with_work_recovery(DocumentStore::redo);
                if let UnderlayEditError::FindingRegions(batch) = refused {
                    self.await_followed_regions(batch, move |app| {
                        if app.current_drawing_copy().is_some() {
                            app.copy_drawing_objects_again(copied);
                        }
                    });
                    return true;
                }
                self.refuse_underlay_edit(refused.to_string());
                return false;
            }
        };
        let key = match copied.array_mode {
            MoveCopyArrayMode::Multiply => "digest-copy-array-multiplied",
            MoveCopyArrayMode::Divide => "digest-copy-array-divided",
        };
        self.keep_objects_picked(copied.underlay, &copied.ids);
        self.transform_tool.drawing_copy = Some(DrawingCopyCorrection {
            revision: self.document_revision(),
            canonical_digest: self.canonical_digest(),
            ..copied
        });
        self.digest = self
            .catalog
            .format(key, &BTreeMap::from([("count", count.to_string())]))
            + &self.followed_note(&changes);
        true
    }
}

/// Where a document edit moves things that it does not turn or scale.
fn moved_alone(edit: Transform) -> Option<Vec3> {
    let [x, y, z] = edit.transform_point([0.0; 3]);
    let unmoved = Transform::identity();
    let mut same = (edit.matrix().iter().zip(unmoved.matrix())).enumerate();
    same.all(|(at, (own, unit))| [3, 7, 11].contains(&at) || own == unit)
        .then(|| Vec3::new(x, y, z))
}

/// The map of the ground plane a document edit that keeps it makes.
fn plane_part(edit: Transform) -> Affine {
    let matrix = edit.matrix();
    [
        [matrix[0], matrix[1], matrix[3]],
        [matrix[4], matrix[5], matrix[7]],
    ]
}
