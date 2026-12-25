//! Editing an underlay's drawing as a 2D CAD does: a click on one of its lines, the letters
//! of a text or inside a fill picks the object that drew it (a line, polyline, arc, text, the whole insert of a block, a
//! dimension, a hatch), Shift adds or takes one away, the picked ones are drawn in the
//! accent color, and Delete takes them out of the drawing as one Undo step. The blob of
//! the drawing is not touched: the underlay carries the ids it took out
//! ([`ketchup_model::underlay::edits`]).

use super::underlay_loose_dimensions::DrawingEdited;
pub(crate) use crate::live_bridge::underlay_binding::FollowedChange;
use crate::*;
use ketchup_model::underlay::drawn::DrawnShape;
use ketchup_model::underlay::edits::{
    ObjectTransform, UnderlayObjectError, plan_underlay_drawing, plan_underlay_edit_discard,
    plan_underlay_object_copies, plan_underlay_object_removal, plan_underlay_object_transform,
};
use ketchup_model::underlay::line_edit::{LineEdit, plan_underlay_line_edit};
use ketchup_model::underlay::object_query::ObjectIndex;
use ketchup_model::underlay::objects::Affine;
use ketchup_model::underlay::paste::CopiedObjects;
use ketchup_model::underlay::{UnderlayId, UnderlayLines, UnderlayPlanError};

/// The most points the picked objects are drawn with in one frame.
const MAX_PICKED_POINTS: usize = 100_000;

/// Why objects of a drawing were not taken out.
#[derive(Debug)]
pub(crate) enum UnderlayEditError {
    /// The document holds no readable lines of the underlay.
    NoLines,
    Plan(UnderlayObjectError),
    Commit(WorkRecoveryMutationError<CanonicalError>),
    /// The regions of the areas that follow the drawing as the edit leaves it are being
    /// found off the UI thread; the edit is not made yet.
    FindingRegions(CommandBatch),
}

impl std::fmt::Display for UnderlayEditError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoLines => formatter.write_str("the document holds no lines of the underlay"),
            Self::Plan(error) => error.fmt(formatter),
            Self::Commit(error) => write!(formatter, "the change was not kept: {error}"),
            Self::FindingRegions(_) => {
                formatter.write_str("the areas that follow the drawing are still being found")
            }
        }
    }
}

impl std::error::Error for UnderlayEditError {}

/// Where a 2D edit of a drawing finds the regions of the areas that follow the drawing.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum FindRegions {
    /// On the calling thread, before the edit is made: a request that answers with it.
    Here,
    /// Off the UI thread: until they are found the edit is refused with
    /// [`UnderlayEditError::FindingRegions`] and waits ([`KetchupApp::await_followed_regions`]).
    OffUiThread,
}

/// A 2D edit of a drawing made in the window that waits for the regions of the areas that
/// follow the drawing (review 2026-10-29 UO-40).
pub(crate) struct AwaitedDrawingEdit {
    batch: CommandBatch,
    /// Makes the edit again, as the window made it.
    redo: Box<dyn FnOnce(&mut KetchupApp)>,
    /// The value typed for it, which the status line names once it is made.
    pub(crate) typed: Option<String>,
}

impl KetchupApp {
    /// Lets a 2D edit of a drawing made in the window wait for the regions of the areas
    /// that follow the drawing as `batch` leaves it, being found off the UI thread; `redo`
    /// makes it again on the frame they are found ([`Self::poll_drawing_edit`]).
    pub(crate) fn await_followed_regions(
        &mut self,
        batch: CommandBatch,
        redo: impl FnOnce(&mut Self) + 'static,
    ) {
        self.digest = self.catalog.text("digest-underlay-edit-searching");
        self.solid_tools.drawing_edit_awaits_regions = Some(AwaitedDrawingEdit {
            batch,
            redo: Box::new(redo),
            typed: None,
        });
    }

    /// Whether `batch`, a change made in the window, may be committed now: the regions of
    /// the areas that follow a drawing it moves, fits or stands up are found. When not, it
    /// waits for them as a 2D edit does ([`Self::await_followed_regions`]), so the commit
    /// does not find them on the UI thread, as after opening a document (review 2026-10-29
    /// UO-40).
    pub(crate) fn followed_regions_or_await(
        &mut self,
        batch: &CommandBatch,
        redo: impl FnOnce(&mut Self) + 'static,
    ) -> bool {
        if self.followed_regions_ready(batch) {
            return true;
        }
        self.await_followed_regions(batch.clone(), redo);
        false
    }

    /// Makes a 2D edit that waited on the frame the regions it waited for are found;
    /// whether one is still waiting.
    pub(crate) fn poll_drawing_edit(&mut self) -> bool {
        let Some(awaited) = &self.solid_tools.drawing_edit_awaits_regions else {
            return false;
        };
        if !self.followed_regions_ready(&awaited.batch) {
            return true;
        }
        if let Some(awaited) = self.solid_tools.drawing_edit_awaits_regions.take() {
            let before = self.document_revision();
            (awaited.redo)(self);
            let made = self.document_revision() != before;
            let waits_again = self.solid_tools.drawing_edit_awaits_regions.is_some();
            if let Some(typed) = awaited.typed.filter(|_| made || waits_again) {
                self.move_applied(typed);
            }
        }
        self.solid_tools.drawing_edit_awaits_regions.is_some()
    }

    /// Tools > Unlink pulled areas from the drawing: every area pulled from a drawing keeps
    /// the outline it has and no longer follows the drawing, one Undo step (review
    /// 2026-10-29 UO-64, 2026-10-26 UO-43). False when no area follows a drawing.
    pub(crate) fn unlink_pulled_areas(&mut self) -> bool {
        let Some(mut source) = self.document.current_rule_program().cloned() else {
            return false;
        };
        let Some(kept) = crate::live_bridge::underlay_binding::unlinked(&source.source) else {
            return false;
        };
        source.source = kept;
        match self.apply_program_source_with(source, false, Vec::new()) {
            Ok(_) => {
                self.digest = self.catalog.text("digest-areas-unlinked");
                true
            }
            Err(error) => {
                self.digest = self.catalog.format(
                    "digest-underlay-edit-failed",
                    &BTreeMap::from([("reason", error.to_string())]),
                );
                false
            }
        }
    }

    /// Whether an area of the window's program follows a drawing.
    pub(crate) fn has_pulled_areas(&self) -> bool {
        self.document.current_rule_program().is_some_and(|program| {
            crate::live_bridge::underlay_binding::unlinked(&program.source).is_some()
        })
    }

    /// The top-level object of `underlay` that drew its straight piece `segment`, counted
    /// as the snap index counts them.
    pub(crate) fn underlay_object_at(&self, underlay: UnderlayId, segment: u32) -> Option<u32> {
        let snapshot = self.document.current();
        let underlay = snapshot.underlay(underlay)?;
        let lines = self.cached_underlay_lines(underlay)?;
        let (layer, point) = lines.segment_start(usize::try_from(segment).ok()?)?;
        let index = ObjectIndex::with_tree(&lines, self.cached_object_tree(underlay, &lines));
        Some(index.top_level_of(index.object_drawing(layer, point)?))
    }

    /// Selects `underlay` and picks the object that drew its piece `segment`; `additive`
    /// adds it to the objects picked in the same underlay or takes it away.
    pub(crate) fn pick_underlay_object(
        &mut self,
        underlay: UnderlayId,
        segment: u32,
        additive: bool,
    ) {
        let object = self.underlay_object_at(underlay, segment);
        if let Some(object) = object
            && self.brush_underlay_objects(underlay, &[object])
        {
            return;
        }
        let keep = additive && self.selected_underlay() == Some(underlay);
        if !keep {
            self.select_underlay(underlay);
        }
        let Some(object) = object else {
            return;
        };
        self.pick_underlay_object_with_group(underlay, object, keep);
        self.digest = self.picked_underlay_objects_readout(underlay);
    }

    /// The top-level object of a shown underlay whose text, fill or hatch lies under
    /// `pointer`, of the underlay drawn last where several do. No line snap leads to a text
    /// or a hatch.
    pub(crate) fn underlay_object_at_screen(
        &self,
        pointer: Pos2,
        rect: Rect,
    ) -> Option<(UnderlayId, u32)> {
        let snapshot = self.document.current();
        let underlays = snapshot.underlays().collect::<Vec<_>>();
        underlays.into_iter().rev().find_map(|underlay| {
            let point = self.screen_to_plane(pointer, rect, underlay.plan_height()?)?;
            let lines = self.cached_underlay_lines(underlay)?;
            let index = ObjectIndex::with_tree(&lines, self.cached_object_tree(underlay, &lines));
            let local = underlay.to_local([point.x, point.y]);
            let object = index.object_with_area_at(
                local,
                |layer| Self::underlay_layer_shown(&snapshot, underlay, layer),
                crate::renderer::underlay::text::holds,
            )?;
            Some((underlay.id, index.top_level_of(object)))
        })
    }

    /// Selects `underlay` and picks its object `object`, as a click on a line of it does.
    pub(crate) fn pick_underlay_object_id(
        &mut self,
        underlay: UnderlayId,
        object: u32,
        additive: bool,
    ) {
        if self.brush_underlay_objects(underlay, &[object]) {
            return;
        }
        let keep = additive && self.selected_underlay() == Some(underlay);
        if !keep {
            self.select_underlay(underlay);
        }
        self.pick_underlay_object_with_group(underlay, object, keep);
        self.digest = self.picked_underlay_objects_readout(underlay);
    }

    /// The top-level objects of a shown underlay the selection window from `start` to
    /// `cursor` catches, of the underlay drawn last where several do: those it holds whole
    /// when drawn left to right, those it touches when drawn right to left.
    pub(crate) fn underlay_objects_in_window(
        &self,
        start: Pos2,
        cursor: Pos2,
        rect: Rect,
    ) -> Option<(UnderlayId, Vec<u32>)> {
        let window = Rect::from_two_pos(start, cursor).intersect(rect);
        let crossing = cursor.x < start.x;
        let snapshot = self.document.current();
        let underlays = snapshot.underlays().collect::<Vec<_>>();
        underlays.into_iter().rev().find_map(|underlay| {
            let height = underlay.plan_height()?;
            let corners = [
                window.left_top(),
                window.right_top(),
                window.right_bottom(),
                window.left_bottom(),
            ];
            let ring = corners
                .into_iter()
                .map(|corner| {
                    let point = self.screen_to_plane(corner, rect, height)?;
                    Some(underlay.to_local([point.x, point.y]))
                })
                .collect::<Option<Vec<_>>>()?;
            let lines = self.cached_underlay_lines(underlay)?;
            let index = ObjectIndex::with_tree(&lines, self.cached_object_tree(underlay, &lines));
            let caught = index.in_window(
                &ring,
                crossing,
                |layer| Self::underlay_layer_shown(&snapshot, underlay, layer),
                crate::renderer::underlay::text::cells,
            );
            (!caught.is_empty()).then_some((underlay.id, caught))
        })
    }

    /// A Shift window keeps the previous picks in this drawing. Only a single
    /// Shift click toggles membership.
    pub(crate) fn pick_underlay_objects(
        &mut self,
        underlay: UnderlayId,
        objects: &[u32],
        additive: bool,
    ) {
        if self.brush_underlay_objects(underlay, objects) {
            return;
        }
        let keep = additive && self.selected_underlay() == Some(underlay);
        if !keep {
            self.select_underlay(underlay);
        }
        let objects = self.with_underlay_groups(underlay, objects);
        self.selection.pick_underlay_objects(&objects, false);
        self.digest = self.picked_underlay_objects_readout(underlay);
    }

    /// What the status line says of the objects picked in `underlay`.
    fn picked_underlay_objects_readout(&self, underlay: UnderlayId) -> String {
        let picked = self.selection.underlay_objects();
        let snapshot = self.document.current();
        let lines = snapshot
            .underlay(underlay)
            .and_then(|underlay| self.cached_underlay_lines(underlay));
        let described = match (picked.len(), picked.first(), lines.as_deref()) {
            (1, Some(object), Some(lines)) => describe_object(lines, *object),
            _ => None,
        };
        match described {
            Some((kind, layer)) => self.catalog.format(
                "digest-underlay-object-picked",
                &BTreeMap::from([("kind", kind), ("layer", layer)]),
            ),
            None => self.catalog.format(
                "digest-underlay-objects-picked",
                &BTreeMap::from([("count", picked.len().to_string())]),
            ),
        }
    }

    /// The selected underlay and the objects picked in it, while there are any.
    pub(crate) fn picked_underlay_objects(&self) -> Option<(UnderlayId, Vec<u32>)> {
        let id = self.selected_underlay()?;
        let picked = self.selection.underlay_objects();
        (!picked.is_empty()).then(|| (id, picked.iter().copied().collect()))
    }

    pub(crate) fn copy_drawing_objects(&mut self, id: UnderlayId, objects: Vec<u32>) -> bool {
        let snapshot = self.document.current();
        let copied = snapshot
            .underlay(id)
            .and_then(|underlay| Some((underlay.clone(), self.cached_underlay_lines(underlay)?)));
        let Some(((underlay, lines), text)) = copied.zip(self.drawing_transfer(id, &objects))
        else {
            self.digest = self.catalog.text("digest-drawing-copy-failed");
            return false;
        };
        self.clipboard.local = None;
        self.clipboard.drawing = Some(CopiedObjects {
            underlay,
            lines,
            objects: objects.into_iter().collect(),
        });
        self.clipboard.text = text;
        self.digest = self.catalog.text("digest-drawing-copy");
        true
    }

    /// Takes the objects `ids` out of the drawing of `underlay`, as one Undo step.
    pub(crate) fn remove_underlay_objects(
        &mut self,
        underlay: UnderlayId,
        ids: &[u32],
        find: FindRegions,
    ) -> Result<DrawingEdited, UnderlayEditError> {
        self.edit_underlay_drawing(underlay, find, |snapshot, lines| {
            plan_underlay_object_removal(snapshot, underlay, lines, ids)
        })
    }

    /// Draws `shapes`, in the millimetres of its lines, on layer `layer` of the drawing of
    /// `underlay`, as one Undo step.
    pub(crate) fn draw_into_underlay(
        &mut self,
        underlay: UnderlayId,
        layer: &str,
        shapes: Vec<DrawnShape>,
        find: FindRegions,
    ) -> Result<DrawingEdited, UnderlayEditError> {
        self.edit_underlay_drawing(underlay, find, |snapshot, _| {
            plan_underlay_drawing(snapshot, underlay, layer, shapes)
        })
    }

    /// Moves the objects `ids` of the drawing of `underlay` by `map`, in the millimetres of
    /// its lines, or adds copies of them so moved when `copy`, as one Undo step.
    pub(crate) fn transform_underlay_objects(
        &mut self,
        underlay: UnderlayId,
        ids: &[u32],
        map: &Affine,
        copy: bool,
        find: FindRegions,
    ) -> Result<DrawingEdited, UnderlayEditError> {
        // Copies are measured against the drawing as read (review 2026-11-01 MD-100).
        let snapshot = self.document.current();
        let found = snapshot.underlay(underlay).ok_or(UnderlayEditError::Plan(
            UnderlayObjectError::Plan(UnderlayPlanError::NotFound(underlay)),
        ))?;
        let read = self
            .cached_decoded_underlay_lines(found)
            .ok_or(UnderlayEditError::NoLines)?;
        let known = self.offered_hatch_patterns();
        let moved = (!copy).then_some(ids);
        self.edit_underlay_objects(underlay, moved, find, |snapshot, lines| {
            let transform = if copy {
                ObjectTransform::Copy { read: &read }
            } else {
                ObjectTransform::Move { known: &known }
            };
            plan_underlay_object_transform(snapshot, underlay, lines, ids, map, transform)
        })
    }

    /// Adds a copy of the objects `ids` of the drawing of `underlay` for each of `maps`, as one
    /// Undo step.
    pub(super) fn copy_underlay_objects(
        &mut self,
        underlay: UnderlayId,
        ids: &BTreeSet<u32>,
        maps: &[Affine],
        find: FindRegions,
    ) -> Result<DrawingEdited, UnderlayEditError> {
        let snapshot = self.document.current();
        let read = (snapshot.underlay(underlay))
            .and_then(|found| self.cached_decoded_underlay_lines(found))
            .ok_or(UnderlayEditError::NoLines)?;
        self.edit_underlay_drawing(underlay, find, |snapshot, lines| {
            plan_underlay_object_copies(snapshot, underlay, (&read, lines), ids, maps)
        })
    }

    /// Trims, extends or offsets the straight line `object` of the drawing of `underlay`,
    /// in the millimetres of its lines, as one Undo step.
    pub(crate) fn edit_underlay_line(
        &mut self,
        underlay: UnderlayId,
        object: u32,
        edit: LineEdit,
        find: FindRegions,
    ) -> Result<DrawingEdited, UnderlayEditError> {
        let known = self.offered_hatch_patterns();
        self.edit_underlay_objects(underlay, Some(&[object]), find, |snapshot, lines| {
            plan_underlay_line_edit(snapshot, underlay, lines, object, edit, &known)
        })
    }

    /// Commits the batch `plan` makes of the document and the lines of `underlay` as drawn
    /// now.
    pub(crate) fn edit_underlay_drawing(
        &mut self,
        underlay: UnderlayId,
        find: FindRegions,
        plan: impl FnOnce(&Snapshot, &UnderlayLines) -> Result<CommandBatch, UnderlayObjectError>,
    ) -> Result<DrawingEdited, UnderlayEditError> {
        self.edit_underlay_objects(underlay, None, find, plan)
    }

    /// [`Self::edit_underlay_drawing`] with an edit that moves or reshapes the objects
    /// `moved`, so that the dimensions of them go along.
    pub(crate) fn edit_underlay_objects(
        &mut self,
        underlay: UnderlayId,
        moved: Option<&[u32]>,
        find: FindRegions,
        plan: impl FnOnce(&Snapshot, &UnderlayLines) -> Result<CommandBatch, UnderlayObjectError>,
    ) -> Result<DrawingEdited, UnderlayEditError> {
        let snapshot = self.document.current();
        let found = snapshot.underlay(underlay).ok_or(UnderlayEditError::Plan(
            UnderlayObjectError::Plan(UnderlayPlanError::NotFound(underlay)),
        ))?;
        let lines = self
            .cached_underlay_lines(found)
            .ok_or(UnderlayEditError::NoLines)?;
        let batch = plan(&snapshot, &lines).map_err(UnderlayEditError::Plan)?;
        if find == FindRegions::OffUiThread && !self.followed_regions_ready(&batch) {
            return Err(UnderlayEditError::FindingRegions(batch));
        }
        let before = self.dimensions_before(underlay, lines);
        let areas = (self.apply_drawing_batch_with_work_recovery(&batch))
            .map_err(UnderlayEditError::Commit)?;
        let edited = self.dimensions_edited(&before, areas, moved);
        self.pick_objects_drawn_anew(underlay, &edited);
        Ok(edited)
    }

    /// Delete on objects picked in a drawing: takes them out, one Undo step, and keeps the
    /// drawing selected.
    pub(crate) fn delete_picked_underlay_objects(&mut self) -> bool {
        let Some((underlay, ids)) = self.picked_underlay_objects() else {
            return false;
        };
        self.delete_underlay_objects_in_window(underlay, ids, "digest-underlay-objects-removed")
    }

    /// Takes the objects `ids` out of the drawing of `underlay` once the areas that follow
    /// it are found; the text `done` says how many.
    pub(super) fn delete_underlay_objects_in_window(
        &mut self,
        underlay: UnderlayId,
        ids: Vec<u32>,
        done: &'static str,
    ) -> bool {
        match self.remove_underlay_objects(underlay, &ids, FindRegions::OffUiThread) {
            Err(UnderlayEditError::FindingRegions(batch)) => {
                self.await_followed_regions(batch, move |app| {
                    app.delete_underlay_objects_in_window(underlay, ids, done);
                });
                true
            }
            Ok(changes) => {
                self.select_underlay(underlay);
                self.digest = self
                    .catalog
                    .format(done, &BTreeMap::from([("count", ids.len().to_string())]))
                    + &self.followed_note(&changes);
                true
            }
            Err(error) => {
                self.digest = self.catalog.format(
                    "digest-underlay-objects-not-removed",
                    &BTreeMap::from([("reason", error.to_string())]),
                );
                false
            }
        }
    }

    /// Discards what was done in Kečup to `objects` of the drawing of `underlay`, keeping
    /// its other edits, as one Undo step; the window's Discard offers those of them the
    /// last export refused no more.
    pub(crate) fn discard_underlay_edits(
        &mut self,
        underlay: UnderlayId,
        objects: &[u32],
        find: FindRegions,
    ) -> Result<DrawingEdited, UnderlayEditError> {
        let changes = self.edit_underlay_drawing(underlay, find, |snapshot, lines| {
            plan_underlay_edit_discard(snapshot, underlay, lines, objects)
        })?;
        let refused = &mut self.file.activity.underlay.refused_edit;
        if let Some((id, left)) = refused
            && *id == underlay
        {
            left.retain(|object| !objects.contains(object));
            if left.is_empty() {
                *refused = None;
            }
        }
        Ok(changes)
    }

    /// Discards the edit of the object the last export of a drawing refused, its entity
    /// changed in the file since, as one Undo step; the other edits stay (review
    /// 2026-11-04 r19 CD-163).
    pub(crate) fn discard_refused_underlay_edit(&mut self) {
        let Some((underlay, objects)) = self.file.activity.underlay.refused_edit.clone() else {
            return;
        };
        let discarded = self.discard_underlay_edits(underlay, &objects, FindRegions::OffUiThread);
        let object = objects
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        match discarded {
            Err(UnderlayEditError::FindingRegions(batch)) => {
                self.await_followed_regions(batch, |app| app.discard_refused_underlay_edit());
            }
            Ok(changes) => {
                self.file.activity.underlay.refused_edit = None;
                self.select_underlay(underlay);
                self.digest = self.catalog.format(
                    "digest-underlay-edit-discarded",
                    &BTreeMap::from([("object", object), ("count", objects.len().to_string())]),
                ) + &self.followed_note(&changes);
            }
            Err(error) => {
                self.file.activity.underlay.refused_edit = None;
                self.digest = self.catalog.format(
                    "digest-underlay-edit-not-discarded",
                    &BTreeMap::from([("reason", error.to_string())]),
                );
            }
        }
    }

    /// Draws the lines of the picked objects, and of all they placed, in the accent color
    /// over the model.
    pub(crate) fn paint_picked_underlay_objects(&self, painter: &egui::Painter, rect: Rect) {
        let Some((id, picked)) = self.picked_underlay_objects() else {
            return;
        };
        let snapshot = self.document.current();
        let Some(underlay) = snapshot.underlay(id) else {
            return;
        };
        let Some(lines) = self.cached_underlay_lines(underlay) else {
            return;
        };
        let index = ObjectIndex::with_tree(&lines, self.cached_object_tree(underlay, &lines));
        // A live move or turn draws them where it takes them.
        let placement = self
            .picked_objects_drag_edit()
            .map_or(underlay.world_transform(), |edit| {
                edit.compose(underlay.world_transform())
            });
        let stroke = Stroke::new(2.5_f32, self.palette().accent);
        // A text picked stays shaded behind for as long as it is picked, as the pointer
        // over it shades it (Peťo #16428 k44459, bod 10).
        let shade = self.palette().accent.gamma_multiply(0.3);
        let painter = painter.with_clip_rect(rect);
        let on_screen = |[x, y]: &[f64; 2]| {
            let world = transform_model_point(placement, Vec3::new(*x, *y, 0.0));
            self.project(world, rect)
        };
        let mut budget = MAX_PICKED_POINTS;
        let mut objects = picked;
        while let Some(object) = objects.pop() {
            objects.extend_from_slice(index.children(object));
            for backdrop in (index.own_texts(object).into_iter())
                .filter_map(crate::renderer::underlay::text::backdrop)
            {
                let points = backdrop.iter().map(on_screen).collect();
                painter.add(egui::Shape::convex_polygon(points, shade, Stroke::NONE));
            }
            for run in index.own_polylines(object) {
                if run.len() > budget {
                    return;
                }
                budget -= run.len();
                let points = run.iter().map(on_screen).collect::<Vec<_>>();
                painter.add(egui::Shape::line(points, stroke));
            }
        }
    }
}

/// The kind and layer of object `id` of `lines`.
fn describe_object(lines: &UnderlayLines, id: u32) -> Option<(String, String)> {
    let object = lines
        .objects()
        .objects
        .get(usize::try_from(id).ok()?)
        .filter(|object| !object.removed)?;
    Some((
        object.kind.name().to_owned(),
        lines.objects().layer_name(object).to_owned(),
    ))
}
