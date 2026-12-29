//! Copies of what is selected: Duplicate, copying moves and turns, and the values typed after
//! them. Parts, components and whole groups are copied by the one planner of
//! `ketchup_application::copies`, as Paste, Mirror and the patterns are.

use crate::*;
use ketchup_application::copies::{CopiesPlan, CopyRoots, CopySource, plan_copies};
use ketchup_assistant::sidecar::MAX_CAD_SELECTOR_TARGETS;

/// What a copying Move or Rotate copied, for a typed value that makes the copies again.
#[derive(Clone)]
pub(crate) struct Copied {
    pub(crate) source: CopySource,
    /// The group that was open, which the copies stay in.
    pub(crate) open_group: Option<GroupId>,
    /// The face the copied objects were taken by.
    pub(crate) grabbed: SelectionId,
    /// How many copies there are.
    pub(crate) array: CopyArray,
}

/// The copies of one copying gesture: `x3` makes three, each as far on as the first, `/3`
/// three that share its way.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CopyArray {
    Multiply(usize),
    Divide(usize),
}

impl CopyArray {
    pub(crate) const ONE: Self = Self::Multiply(1);

    pub(crate) fn count(self) -> usize {
        match self {
            Self::Multiply(count) | Self::Divide(count) => count,
        }
    }

    /// The text that says how many copies were made.
    pub(crate) fn made_key(self) -> &'static str {
        match self {
            Self::Multiply(_) => "digest-copy-array-multiplied",
            Self::Divide(_) => "digest-copy-array-divided",
        }
    }

    /// How far each copy is on the way of the gesture.
    pub(crate) fn shares(self) -> impl Iterator<Item = f64> {
        let intervals = match self {
            Self::Multiply(_) => 1.0,
            Self::Divide(count) => u32::try_from(count).map_or(f64::INFINITY, f64::from),
        };
        (1_u32..)
            .take(self.count())
            .map(move |index| f64::from(index) / intervals)
    }
}

/// The selection a [`CopySource`] was read from.
#[derive(PartialEq)]
pub(crate) struct SelectedCopy {
    epoch: u64,
    contexts: Vec<EditContext>,
    objects: ObjectSet,
}

impl MoveCopyCorrection {
    /// The way of each copy from the original.
    fn maps(&self) -> Result<Vec<Transform>, CanonicalError> {
        (self.copied.array.shares())
            .map(|share| {
                let delta = self.delta_mm * share;
                Transform::from_translation(delta.x, delta.y, delta.z)
            })
            .collect()
    }
}

impl RotateCorrection {
    /// The angles of the copies of `array`. Of several copies those are left out that a whole
    /// turn brings back to the original or to a copy before them.
    fn angles(&self, array: CopyArray) -> Vec<f64> {
        let mut angles = Vec::<f64>::new();
        for angle in array.shares().map(|share| self.angle_degrees * share) {
            let turned_from = |other: f64| {
                let turn = (angle - other).rem_euclid(360.0);
                rotation_is_meaningful(turn.min(360.0 - turn))
            };
            if array.count() == 1 || turned_from(0.0) && angles.iter().copied().all(turned_from) {
                angles.push(angle);
            }
        }
        angles
    }
}

impl KetchupApp {
    pub(crate) fn open_group(&self) -> Option<GroupId> {
        match self.selection.edit_context.last() {
            Some(EditContext::Group(id)) => Some(*id),
            Some(EditContext::Definition { .. }) | None => None,
        }
    }

    /// What the copy commands take: the only place that reads the selection for a copy.
    /// The tool rail asks in every frame, so the last answer is kept until the document,
    /// the selection or the open context changes.
    pub(crate) fn selected_copy_source(&self) -> Result<CopySource, Rejection> {
        let of = SelectedCopy {
            epoch: self.document.mutation_epoch(),
            contexts: self.selection.edit_context.clone(),
            objects: self.selected_objects(),
        };
        let kept = &self.hover.copy_source;
        if let Some((_, source)) = kept.borrow().as_ref().filter(|(kept, _)| *kept == of) {
            return Ok(source.clone());
        }
        let source = self.copy_source_of(&of.objects)?;
        kept.replace(Some((of, source.clone())));
        Ok(source)
    }

    pub(crate) fn copy_source_of(&self, objects: &ObjectSet) -> Result<CopySource, Rejection> {
        if !self.component_is_closed() {
            return Err(self.catalog.refusal("command-unavailable-open-component"));
        }
        let snapshot = self.document.current();
        let shown = |id| snapshot.occurrence_effectively_visible(id) == Some(true);
        let mut parts = BTreeSet::new();
        for path in &objects.occurrences {
            let id = path.root_occurrence();
            if snapshot.occurrence(id).is_some() && !shown(id) {
                return Err(self.hidden_copy_refusal(&snapshot, id));
            }
            if !path.is_root() || !self.part_is_reached(path) {
                return Err(self.catalog.refusal("command-unavailable-pick-object"));
            }
            parts.insert(id);
        }
        let groups = objects.groups.clone();
        let source = CopySource::new(&snapshot, CopyRoots { parts, groups })
            .map_err(|refusal| self.copy_refusal(&snapshot, refusal))?;
        let hidden = source.members().next();
        if let Some(first) = hidden.filter(|_| !source.members().any(shown)) {
            return Err(self.hidden_copy_refusal(&snapshot, first));
        }
        Ok(source)
    }

    fn hidden_copy_refusal(&self, snapshot: &Snapshot, id: OccurrenceId) -> Rejection {
        let name = snapshot.occurrence(id).map_or("", |part| part.name());
        let arguments = BTreeMap::from([("name", name.to_owned())]);
        self.catalog
            .refusal_with("copy-refused-hidden", &arguments)
            .target(format!("occurrence:{}", id.0))
    }

    /// `refusal` of the shared planner with its reason in the user's language; `snapshot` is
    /// the model it names an object of.
    pub(crate) fn copy_refusal(&self, snapshot: &Snapshot, refusal: Rejection) -> Rejection {
        let key = match refusal.code() {
            "copy.nothing" | "copy.source_missing" => "command-unavailable-pick-object",
            "copy.group_empty" => "copy-refused-empty-group",
            "copy.shape_gone" => "copy-refused-shape-gone",
            "copy.shape_changed" => "copy-refused-shape-changed",
            "copy.parent_flat" => "copy-refused-flat-group",
            "copy.placement_invalid" => "copy-refused-placement",
            "copy.ids_exhausted" => "copy-refused-no-number",
            _ => return refusal,
        };
        let target = refusal.target_name();
        let numbered = |prefix| target.strip_prefix(prefix)?.parse::<u64>().ok();
        let part = numbered("occurrence:").and_then(|id| snapshot.occurrence(OccurrenceId(id)));
        let group = numbered("group:").and_then(|id| snapshot.group(GroupId(id)));
        let name = part
            .map(|part| part.name())
            .or(group.map(|group| group.name()))
            .unwrap_or(target)
            .to_owned();
        let reason = self.catalog.format(key, &BTreeMap::from([("name", name)]));
        refusal.reason(reason)
    }

    /// Refuses more new parts than one edit may make, which counts the parts of groups too.
    pub(crate) fn check_copy_limit(&self, parts: usize, copies: usize) -> Result<(), Rejection> {
        let made = parts.saturating_mul(copies);
        if made <= MAX_CAD_GENERATED_OCCURRENCES {
            return Ok(());
        }
        Err(self.catalog.refusal_with(
            "digest-copy-array-limit-exceeded",
            &BTreeMap::from([
                ("copies", made.to_string()),
                ("limit", MAX_CAD_GENERATED_OCCURRENCES.to_string()),
            ]),
        ))
    }

    /// `roots` as a typed edit names them.
    pub(crate) fn copy_selector(
        &self,
        roots: &CopyRoots,
    ) -> Result<AssistantCadEntitySelector, Rejection> {
        let count = roots.parts.len() + roots.groups.len();
        if count > MAX_CAD_SELECTOR_TARGETS {
            return Err(self.catalog.refusal_with(
                "copy-refused-too-many-objects",
                &BTreeMap::from([
                    ("count", count.to_string()),
                    ("limit", MAX_CAD_SELECTOR_TARGETS.to_string()),
                ]),
            ));
        }
        Ok(AssistantCadEntitySelector::Roots {
            occurrence_ids: roots.parts.iter().map(|id| id.0).collect(),
            group_ids: roots.groups.iter().map(|id| id.0).collect(),
        })
    }

    /// A copy of `source` in the document for each of `maps`, in the open group.
    pub(crate) fn planned_copies(
        &self,
        source: &CopySource,
        maps: &[Transform],
    ) -> Result<CopiesPlan, Rejection> {
        plan_copies(&self.document.current(), source, maps, self.open_group())
            .map_err(|refusal| self.copy_refusal(source.snapshot(), refusal))
    }

    fn last_copy(&self, copies: Vec<CopyRoots>) -> Result<CopyRoots, Rejection> {
        let last = copies.into_iter().next_back();
        last.ok_or_else(|| self.catalog.refusal("digest-nothing-to-apply"))
    }

    /// One copy of `source` moved by `map` into the open group, as one Undo step.
    pub(crate) fn commit_copy(
        &mut self,
        source: &CopySource,
        map: Transform,
    ) -> Result<CopyRoots, Rejection> {
        let CopiesPlan {
            commands,
            copies,
            originals,
        } = self.planned_copies(source, &[map])?;
        self.apply_batch_with_work_recovery(&CommandBatch::new(commands))
            .map_err(|error| failed("copy.commit", error))?;
        self.keep_originals_of_copies(source.snapshot(), &originals);
        self.last_copy(copies)
    }

    /// Selects `copy` of `source`. Parts on their own come with a face, the one `grabbed` names
    /// on its original, so that the next gesture starts there.
    pub(crate) fn select_copy(
        &mut self,
        source: &CopySource,
        copy: &CopyRoots,
        grabbed: Option<&SelectionId>,
    ) -> CorrectionSelection {
        let occurrences: BTreeSet<_> = copy.parts.iter().copied().map(InstancePath::root).collect();
        let groups = copy.groups.iter().copied().map(PickedObject::Group);
        let loose = occurrences.iter().cloned().map(PickedObject::Occurrence);
        self.select_objects(groups.chain(loose), false);
        // New ids rise in the order of the originals.
        let mut pairs = source.roots().parts.iter().zip(&copy.parts);
        let grabbed = grabbed.and_then(|grabbed| {
            let from = grabbed.instance_path.root_occurrence();
            let (_, to) = pairs.clone().find(|(id, _)| **id == from)?;
            Some((*to, grabbed.element.clone()))
        });
        let top = ElementId::Face {
            axis: Axis::Z,
            side: Side::Maximum,
        };
        let primary = grabbed
            .or_else(|| pairs.next().map(|(_, id)| (*id, top)))
            .filter(|_| copy.groups.is_empty());
        let snapshot = self.document.current();
        if let Some((id, element)) = &primary
            && let Some(part) = snapshot.occurrence(*id)
        {
            let face = SelectionId {
                definition_id: part.definition_id(),
                instance_path: InstancePath::root(*id),
                element: element.clone(),
            };
            self.selection.select_exact(face, false);
            self.selection
                .occurrences
                .extend(occurrences.iter().cloned());
        }
        CorrectionSelection {
            objects: ObjectSet {
                groups: copy.groups.clone(),
                occurrences,
            },
            primary_occurrence_id: primary.map(|(id, _)| id),
        }
    }

    /// Duplicate: a copy beside what is selected.
    pub(crate) fn duplicate_selection(&mut self) -> bool {
        let made = self.selected_copy_source().and_then(|source| {
            let map = self.free_place_beside(&source)?;
            let copy = self.commit_copy(&source, map)?;
            Ok((source, copy))
        });
        let Some((source, copy)) = self.refused(made) else {
            return false;
        };
        self.select_copy(&source, &copy, None);
        self.say_copied(
            "digest-duplicated-parts",
            "digest-duplicated-copies",
            &source,
        );
        true
    }

    /// The first of the places step by step beside the original where no copy of it stands.
    pub(crate) fn free_place_beside(&self, source: &CopySource) -> Result<Transform, Rejection> {
        let copied = source.snapshot();
        let first = source.members().next().and_then(|id| {
            let shape = copied.occurrence(id)?.definition_id();
            Some((shape, copied.world_transform_for_occurrence(id)?))
        });
        let Some((shape, original)) = first else {
            return step_beside(1.0);
        };
        let snapshot = self.document.current();
        let standing: Vec<_> = (snapshot.occurrences())
            .filter(|part| part.definition_id() == shape)
            .filter_map(|part| snapshot.world_transform_for_occurrence(part.id()))
            .collect();
        let mut step = 1.0;
        loop {
            let map = step_beside(step)?;
            let place = map.compose(original);
            if !standing.iter().any(|other| same_place(*other, place)) {
                return Ok(map);
            }
            step += 1.0;
        }
    }

    /// Says how many parts `source` made, with `copies` when they are several of one shape and
    /// else with `parts`, and what the copies do not have.
    pub(crate) fn say_copied(&mut self, parts: &str, copies: &str, source: &CopySource) {
        self.status_key = "status-object-copied";
        let snapshot = source.snapshot();
        let shapes: BTreeSet<_> = (source.members())
            .filter_map(|id| Some(snapshot.occurrence(id)?.definition_id()))
            .collect();
        let one_shape = shapes.len() == 1 && source.part_count() > 1;
        let key = if one_shape { copies } else { parts };
        let count = source.part_count().to_string();
        self.digest = self
            .catalog
            .format(key, &BTreeMap::from([("count", count)]))
            + &self.joints_left_note(source);
    }

    /// That joints between the copied parts stay with the original, or nothing.
    pub(crate) fn joints_left_note(&self, source: &CopySource) -> String {
        match source.joints_left_with_original() {
            0 => String::new(),
            count => {
                let count = BTreeMap::from([("count", count.to_string())]);
                format!(" · {}", self.catalog.format("copy-joints-left", &count))
            }
        }
    }

    /// [`Self::joints_left_note`] of the copies a typed value would correct now.
    pub(crate) fn corrected_copy_note(&self) -> String {
        let session = self.transform_tool.correction.as_ref();
        let copied = session.and_then(|session| match &session.operation {
            CorrectionOperation::MoveCopy(copy) => Some(&copy.copied),
            CorrectionOperation::Rotate(turn) => turn.copied.as_ref(),
            CorrectionOperation::Move(_)
            | CorrectionOperation::Scale(_)
            | CorrectionOperation::Shape(_) => None,
        });
        copied.map_or_else(String::new, |copied| self.joints_left_note(&copied.source))
    }

    fn copy_under(
        &mut self,
        objects: &ObjectSet,
        grabbed: &SelectionId,
        map: Transform,
    ) -> Result<(CorrectionSelection, Copied), Rejection> {
        let source = self.copy_source_of(objects)?;
        let copied = Copied {
            source,
            open_group: self.open_group(),
            grabbed: grabbed.clone(),
            array: CopyArray::ONE,
        };
        let copy = self.commit_copy(&copied.source, map)?;
        let selection = self.select_copy(&copied.source, &copy, Some(grabbed));
        Ok((selection, copied))
    }

    /// Leaves `objects` where they are and a copy of them, selected, `delta_mm` further.
    pub(crate) fn copy_moved(
        &mut self,
        objects: &ObjectSet,
        grabbed: &SelectionId,
        delta_mm: Vec3,
    ) -> bool {
        let distance_mm = length(delta_mm);
        if !distance_mm.is_finite() || distance_mm <= 0.0 {
            return false;
        }
        let made = Transform::from_translation(delta_mm.x, delta_mm.y, delta_mm.z)
            .map_err(|error| failed("copy.move", error))
            .and_then(|map| self.copy_under(objects, grabbed, map));
        let Some((selection, copied)) = self.refused(made) else {
            return false;
        };
        let operation = CorrectionOperation::MoveCopy(MoveCopyCorrection { copied, delta_mm });
        self.record_transform_correction(selection, operation);
        self.status_key = "status-object-copied";
        self.digest = self.catalog.format(
            "digest-copy-committed",
            &BTreeMap::from([("distance", format_height(distance_mm))]),
        ) + &self.corrected_copy_note();
        true
    }

    /// Leaves `objects` where they are and a copy of them, selected, turned about `centre_mm`.
    pub(crate) fn copy_turned(
        &mut self,
        objects: &ObjectSet,
        grabbed: &SelectionId,
        centre_mm: Vec3,
        axis: Axis,
        angle_degrees: f64,
    ) -> bool {
        if !rotation_is_meaningful(angle_degrees) {
            return false;
        }
        let made = world_rotation_transform(centre_mm, axis, angle_degrees)
            .map_err(|error| failed("copy.turn", error))
            .and_then(|map| self.copy_under(objects, grabbed, map));
        let Some((selection, copied)) = self.refused(made) else {
            return false;
        };
        self.record_rotation(
            selection,
            RotateCorrection {
                copied: Some(copied),
                centre_mm,
                axis,
                angle_degrees,
            },
        );
        true
    }

    /// Makes the copies of the last copying gesture again, one for each of `maps`, in place of
    /// those it made and in the same Undo step. The last one ends up selected.
    fn copy_again(
        &mut self,
        copied: &Copied,
        maps: Result<Vec<Transform>, CanonicalError>,
    ) -> Result<CorrectionSelection, Rejection> {
        let maps = maps.map_err(|error| failed("copy.again", error))?;
        let parent = self
            .document
            .tip_replacement_parent()
            .map_err(|error| failed("copy.again", error))?;
        let CopiesPlan {
            commands,
            copies,
            originals,
        } = plan_copies(parent.snapshot(), &copied.source, &maps, copied.open_group)
            .map_err(|refusal| self.copy_refusal(copied.source.snapshot(), refusal))?;
        self.commit_transform_correction(&parent, CommandBatch::new(commands))?;
        self.keep_originals_of_copies(copied.source.snapshot(), &originals);
        let last = self.last_copy(copies)?;
        Ok(self.select_copy(&copied.source, &last, Some(&copied.grabbed)))
    }

    /// One copy is never too many, however many parts it has.
    fn check_array_limit(&self, copied: &Copied) -> Result<(), Rejection> {
        match copied.array.count() {
            1 => Ok(()),
            count => self.check_copy_limit(copied.source.part_count(), count),
        }
    }

    /// Makes the copies of `operation` again, after a typed distance, `x3` or `/3`.
    pub(crate) fn apply_move_copy(&mut self, operation: MoveCopyCorrection) -> bool {
        let made = self
            .check_array_limit(&operation.copied)
            .and_then(|()| self.copy_again(&operation.copied, operation.maps()));
        let Some(selection) = self.refused(made) else {
            return false;
        };
        let array = operation.copied.array;
        let count = array.count().to_string();
        self.record_transform_correction(selection, CorrectionOperation::MoveCopy(operation));
        self.status_key = "status-object-copied";
        self.digest = self
            .catalog
            .format(array.made_key(), &BTreeMap::from([("count", count)]))
            + &self.corrected_copy_note();
        true
    }

    /// Makes the turned copies `copied` of `turn` again, after a typed angle, `x3` or `/3`.
    pub(crate) fn apply_rotate_copy(&mut self, copied: Copied, turn: RotateCorrection) -> bool {
        let array = copied.array;
        let made = self.check_array_limit(&copied).and_then(|()| {
            let angles = turn.angles(array);
            if angles.is_empty() {
                return Err(self.catalog.refusal("digest-turn-array-in-original"));
            }
            let maps = (angles.iter())
                .map(|angle| world_rotation_transform(turn.centre_mm, turn.axis, *angle))
                .collect();
            Ok((angles.len(), self.copy_again(&copied, maps)?))
        });
        let Some((made, selection)) = self.refused(made) else {
            return false;
        };
        let angle = format_angle(turn.angle_degrees);
        self.record_rotation(
            selection,
            RotateCorrection {
                copied: Some(copied),
                ..turn
            },
        );
        if array.count() == 1 {
            return true;
        }
        self.status_key = "status-object-copied";
        let key = match array {
            CopyArray::Multiply(_) => "digest-turn-array-multiplied",
            CopyArray::Divide(_) => "digest-turn-array-divided",
        };
        let count = array.count().to_string();
        self.digest = self
            .catalog
            .format(key, &BTreeMap::from([("count", count), ("angle", angle)]));
        let left_out = array.count() - made;
        if left_out > 0 {
            let count = BTreeMap::from([("count", left_out.to_string())]);
            let note = self.catalog.format("digest-turn-array-left-out", &count);
            self.digest += &format!(" · {note}");
        }
        self.digest += &self.corrected_copy_note();
        true
    }

    /// Whether Move and Rotate can leave a copy of `objects`; says why when they cannot, so
    /// that Ctrl never moves the original without a word.
    pub(crate) fn may_copy(&mut self, objects: &ObjectSet) -> bool {
        // Objects of a drawing are copied by their own edit.
        if objects.is_empty() {
            return true;
        }
        let source = self.copy_source_of(objects);
        self.refused(source).is_some()
    }

    /// Whether a click or release of Move and Rotate goes on. Held Ctrl turns `copy` on; false
    /// when `objects` cannot be copied, and then nothing moves.
    pub(crate) fn leaves_copy(
        &mut self,
        ui: &egui::Ui,
        objects: &ObjectSet,
        copy: &mut bool,
    ) -> bool {
        let held = ui.input(|input| input.modifiers.command);
        if TransformInputInterpreter::interpret_pointer_copy(held).is_none() {
            return true;
        }
        if !self.may_copy(objects) {
            return false;
        }
        *copy = true;
        match self.active_tool {
            ActiveTool::Rotate => self.gesture.transform.rotate_copy = true,
            _ => self.gesture.transform.move_copy = true,
        }
        true
    }

    /// What a running Move or Rotate is about to copy, and how the copy lies to it.
    pub(crate) fn copy_preview(&self) -> Option<(&ObjectSet, Transform)> {
        let moved = self.move_session().map(|(drag, _)| drag).filter(|drag| {
            drag.copy && length(drag.delta_mm) >= 0.01 && self.move_preview_is_current(drag)
        });
        if let Some(drag) = moved {
            return Some((&drag.objects, self.move_world_edit(drag)?));
        }
        let drag = self.active_rotate_gesture().filter(|drag| drag.copy)?;
        Some((&drag.objects, self.rotate_world_edit(drag)?))
    }

    /// Where the copies of a running Move or Rotate stand, by the part each is a copy of.
    pub(crate) fn copy_preview_transforms(&self) -> BTreeMap<InstancePath, Transform> {
        let Some((objects, motion)) = self.copy_preview() else {
            return BTreeMap::new();
        };
        let snapshot = self.document.current();
        let scene = snapshot.scene_query().into_iter();
        scene
            .filter(|part| part.visible && objects.holds(&snapshot, &part.instance_path))
            .map(|part| (part.instance_path, motion.compose(part.transform)))
            .collect()
    }

    /// The bounds of every part a running copy or pattern shows and has not made yet.
    #[must_use]
    pub fn copy_preview_bounds(&self) -> Vec<[Vec3; 2]> {
        let snapshot = self.document.current();
        let bounds = |item: &RenderBox| [item.origin_mm, item.origin_mm + item.size_mm];
        if let Some((objects, motion)) = self.copy_preview() {
            let shown = self.active_boxes().into_iter();
            return shown
                .filter(|item| objects.holds(&snapshot, &item.instance_path))
                .map(|item| bounds(&moved_box(&item, motion)))
                .collect();
        }
        let preview = self.tool_preview.get::<OccurrenceOperationPreview>();
        let boxes = preview.into_iter().flat_map(|preview| &preview.boxes);
        boxes
            .filter(|(path, _)| snapshot.occurrence(path.root_occurrence()).is_none())
            .map(|(_, item)| bounds(item))
            .collect()
    }
}

/// `item` where `motion` takes it, along the axes of the world.
pub(crate) fn moved_box(item: &RenderBox, motion: Transform) -> RenderBox {
    let corners = box_corners(item.size_mm.x, item.size_mm.y, item.size_mm.z)
        .map(|corner| transform_model_point(motion, corner + item.origin_mm));
    let mut item = item.clone();
    if let Some([minimum, maximum]) = bounds_of(corners.into_iter()) {
        item.origin_mm = minimum;
        item.size_mm = maximum - minimum;
    }
    item
}

/// Where Duplicate and Edit > Paste put a copy, `step` places away from the original.
fn step_beside(step: f64) -> Result<Transform, Rejection> {
    Transform::from_translation(100.0 * step, 100.0 * step, 0.0)
        .map_err(|error| failed("copy.beside", error))
}

/// Whether parts of one shape placed by `a` and `b` lie in each other.
pub(super) fn same_place(a: Transform, b: Transform) -> bool {
    let entries = a.matrix().iter().zip(b.matrix());
    entries.fold(0.0_f64, |most, (a, b)| most.max((a - b).abs())) <= DEFAULT_LINEAR_TOLERANCE_MM
}
