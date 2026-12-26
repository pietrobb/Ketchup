//! Align and Distribute: whole objects (groups, components, parts) moved by their world
//! boxes, as many as move in one Undo step. Only what is visible counts to a box.

use super::object_pick::PickedObject;
use crate::transform_operation::{MovedCopies, local_part, moved};
use crate::*;

/// What the selected objects are brought to.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Arrangement {
    /// The first of two objects moves to the second.
    Align(AlignMode),
    /// Three or more stand evenly between the outermost two.
    Distribute(DistributionMode),
}

/// The objects of the open context as the dialog was opened on them.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ArrangeSource {
    document_id: DocumentId,
    revision_id: u64,
    canonical_digest: String,
    contexts: Vec<EditContext>,
    /// For Align the one that moves, then the one that stays.
    objects: Vec<PickedObject>,
}

/// One object a plan moves.
#[derive(Clone, Debug, PartialEq)]
struct ArrangeMove {
    object: PickedObject,
    delta_mm: Vec3,
    /// [`Self::delta_mm`] as a placement.
    shift: Transform,
    /// The world box it moves to.
    bounds: [Vec3; 2],
}

/// The moves an arrangement makes, as previewed and as committed.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ArrangePlan {
    source: ArrangeSource,
    axis: Axis,
    arrangement: Arrangement,
    spacing_mm: f64,
    moves: Vec<ArrangeMove>,
    batch: CommandBatch,
    /// Where every part of the moved objects is drawn.
    overrides: BTreeMap<InstancePath, Transform>,
}

/// The open dialog of Align or Distribute.
#[derive(Clone, Debug)]
pub(crate) struct PendingArrange {
    source: ArrangeSource,
    axis: Axis,
    arrangement: Arrangement,
    /// The plan its preview shows.
    previewed: Option<ArrangePlan>,
}

/// The texts of the dialog that Align and Distribute do not share.
struct DialogTexts {
    title: &'static str,
    axis: &'static str,
    axes: [&'static str; 3],
    mode: &'static str,
    modes: &'static [(Arrangement, &'static str)],
    preview: &'static str,
    confirm: &'static str,
    cancel: &'static str,
}

const ALIGN_TEXTS: DialogTexts = DialogTexts {
    title: "dialog-align-occurrences-title",
    axis: "dialog-align-occurrences-axis",
    axes: [
        "dialog-align-occurrences-axis-x",
        "dialog-align-occurrences-axis-y",
        "dialog-align-occurrences-axis-z",
    ],
    mode: "dialog-align-occurrences-mode",
    modes: &[
        (
            Arrangement::Align(AlignMode::Minimum),
            "dialog-align-occurrences-minimum",
        ),
        (
            Arrangement::Align(AlignMode::Center),
            "dialog-align-occurrences-center",
        ),
        (
            Arrangement::Align(AlignMode::Maximum),
            "dialog-align-occurrences-maximum",
        ),
    ],
    preview: "dialog-align-occurrences-preview",
    confirm: "dialog-align-occurrences-confirm",
    cancel: "dialog-align-occurrences-cancel",
};

const DISTRIBUTE_TEXTS: DialogTexts = DialogTexts {
    title: "dialog-distribute-occurrences-title",
    axis: "dialog-distribute-occurrences-axis",
    axes: [
        "dialog-distribute-occurrences-axis-x",
        "dialog-distribute-occurrences-axis-y",
        "dialog-distribute-occurrences-axis-z",
    ],
    mode: "dialog-distribute-occurrences-mode",
    modes: &[
        (
            Arrangement::Distribute(DistributionMode::Centers),
            "dialog-distribute-occurrences-centers",
        ),
        (
            Arrangement::Distribute(DistributionMode::EqualGaps),
            "dialog-distribute-occurrences-equal-gaps",
        ),
    ],
    preview: "dialog-distribute-occurrences-preview",
    confirm: "dialog-distribute-occurrences-confirm",
    cancel: "dialog-distribute-occurrences-cancel",
};

/// What the user did in the dialog this frame.
#[derive(Default)]
struct DialogAnswer {
    swap: bool,
    preview: bool,
    confirm: bool,
    cancel: bool,
}

impl KetchupApp {
    /// The selected objects of the open context, a group as one.
    fn arrange_objects(&self) -> BTreeSet<PickedObject> {
        let selected = self.selected_objects();
        let loose = selected
            .occurrences
            .into_iter()
            .map(|path| match self.object_of(&path) {
                Some(group @ PickedObject::LocalGroup(_)) if self.object_is_selected(&group) => {
                    group
                }
                _ => PickedObject::Occurrence(path),
            });
        (selected.groups.into_iter().map(PickedObject::Group))
            .chain(loose)
            .collect()
    }

    /// Whether Align has its two objects.
    pub(crate) fn can_align(&self) -> bool {
        self.arrange_objects().len() == 2
    }

    /// Whether Distribute has its three objects.
    pub(crate) fn can_distribute(&self) -> bool {
        self.arrange_objects().len() >= 3
    }

    fn arrange_source(&self, objects: Vec<PickedObject>) -> ArrangeSource {
        let snapshot = self.document.current();
        ArrangeSource {
            document_id: snapshot.document_id(),
            revision_id: snapshot.revision_id(),
            canonical_digest: snapshot.canonical_digest(),
            contexts: self.selection.edit_context.clone(),
            objects,
        }
    }

    /// Whether the document and what is open are as `source` saw them.
    fn arrange_source_is_current(&self, source: &ArrangeSource) -> bool {
        self.arrange_source(source.objects.clone()) == *source
    }

    /// Whether the dialog still stands over the objects it was opened on.
    fn arrange_binding_is_current(&self, pending: &PendingArrange) -> bool {
        let named: BTreeSet<_> = pending.source.objects.iter().cloned().collect();
        self.arrange_source_is_current(&pending.source) && self.arrange_objects() == named
    }

    /// Two selected objects, the one that moves first: the first one clicked.
    fn align_order(&self, objects: BTreeSet<PickedObject>) -> Vec<PickedObject> {
        let of = |part: &SelectionId| {
            objects
                .iter()
                .position(|object| *object == PickedObject::Occurrence(part.instance_path.clone()))
                .or_else(|| {
                    let object = self.object_of(&part.instance_path)?;
                    objects.iter().position(|selected| *selected == object)
                })
        };
        let first = self.selection.primary.as_ref().and_then(of).or_else(|| {
            // The part clicked last names the object that stays.
            let (last, _) = self.selection.clicked.as_ref()?;
            Some(usize::from(of(last)? == 0))
        });
        let mut objects: Vec<_> = objects.into_iter().collect();
        if first == Some(1) {
            objects.reverse();
        }
        objects
    }

    /// Opens the dialog of `arrangement`, or says why the selection cannot be arranged.
    pub(crate) fn begin_arrange(&mut self, arrangement: Arrangement) {
        let fits = match arrangement {
            Arrangement::Align(_) => self.can_align(),
            Arrangement::Distribute(_) => self.can_distribute(),
        };
        if !fits || self.local_move_refused() {
            return;
        }
        if self.component_is_closed()
            && let Err(error) = self.selected_root_occurrence_ids()
        {
            let refusal = self.root_occurrence_selection_error(&error);
            refusal.reason_text().clone_into(&mut self.digest);
            return;
        }
        let objects = self.align_order(self.arrange_objects());
        self.tool_preview.close::<OccurrenceOperationPreview>();
        self.modal.open(PendingArrange {
            source: self.arrange_source(objects),
            axis: Axis::X,
            arrangement,
            previewed: None,
        });
    }

    /// The parts and groups that move with `object`.
    fn arrange_set(&self, object: &PickedObject) -> ObjectSet {
        match object {
            PickedObject::Group(id) => ObjectSet {
                groups: BTreeSet::from([*id]),
                occurrences: BTreeSet::new(),
            },
            PickedObject::Occurrence(path) => ObjectSet::loose(BTreeSet::from([path.clone()])),
            PickedObject::LocalGroup(path) => ObjectSet::loose(self.local_group_parts(path)),
        }
    }

    /// The name an object is told by: that of the part itself, not of its shape.
    pub(crate) fn arranged_name(&self, object: &PickedObject) -> String {
        let snapshot = self.document.current();
        let name = match object {
            PickedObject::Occurrence(path) if path.is_root() => {
                self.occurrence_name(path.root_occurrence())
            }
            PickedObject::Occurrence(path) => local_part(&snapshot, path)
                .and_then(|key| Some(snapshot.local_occurrence(key)?.name().to_owned())),
            _ => None,
        };
        name.unwrap_or_else(|| self.object_name(object))
    }

    /// The moves of `arrangement` along `axis`, or why nothing moves.
    fn arrange_plan(
        &self,
        source: &ArrangeSource,
        axis: Axis,
        arrangement: Arrangement,
    ) -> Result<ArrangePlan, Rejection> {
        let mut boxes = Vec::new();
        let snapshot = self.document.current();
        for object in &source.objects {
            let set = self.arrange_set(object);
            let bounds = self
                .rotation_bounds_for(&|path| set.holds(&snapshot, path))
                .ok_or_else(|| {
                    self.catalog.refusal_with(
                        "digest-group-has-no-visible-part",
                        &BTreeMap::from([("name", self.arranged_name(object))]),
                    )
                })?;
            boxes.push((object, set, bounds));
        }
        let (offsets, spacing_mm) = match arrangement {
            Arrangement::Align(mode) => {
                let at = |index: usize| {
                    (boxes.get(index)).map(|(_, _, bounds)| coordinate(bounds, axis, mode))
                };
                let offset = at(1).zip(at(0)).map(|(stays, moves)| stays - moves);
                (offset.into_iter().collect(), 0.0)
            }
            Arrangement::Distribute(mode) => {
                let bounds: Vec<_> = boxes.iter().map(|(_, _, bounds)| *bounds).collect();
                distributed(&bounds, axis, mode)
                    .ok_or_else(|| self.catalog.refusal("digest-distribute-no-room"))?
            }
        };
        let mut plan = ArrangePlan {
            source: source.clone(),
            axis,
            arrangement,
            spacing_mm,
            moves: Vec::new(),
            batch: CommandBatch::new(Vec::new()),
            overrides: BTreeMap::new(),
        };
        let mut commands = Vec::new();
        for ((object, set, [minimum, maximum]), offset_mm) in boxes.into_iter().zip(offsets) {
            if offset_mm.abs() <= ROUNDING {
                continue;
            }
            let delta_mm = axis_vector(axis, offset_mm);
            let shift = Transform::from_translation(delta_mm.x, delta_mm.y, delta_mm.z).map_err(
                |error| (self.catalog.refusal("digest-arrange-no-place")).caused_by(error),
            )?;
            let Some((placed, overrides)) = moved(&snapshot, &set, shift) else {
                return Err(self.catalog.refusal("digest-arrange-no-place"));
            };
            commands.extend(placed);
            plan.overrides.extend(overrides);
            plan.moves.push(ArrangeMove {
                object: object.clone(),
                delta_mm,
                shift,
                bounds: [minimum + delta_mm, maximum + delta_mm],
            });
        }
        if commands.is_empty() {
            return Err(self.catalog.refusal("digest-arrange-nothing-to-move"));
        }
        plan.batch = CommandBatch::new(commands);
        Ok(plan)
    }

    /// Shows `plan` moved in the view without changing the document.
    fn open_arrange_preview(&mut self, plan: ArrangePlan) {
        let axis = ("axis", alignment_axis_label(plan.axis).to_owned());
        self.digest = match plan.arrangement {
            Arrangement::Align(mode) => self.catalog.format(
                "digest-align-live",
                &BTreeMap::from([
                    axis,
                    (
                        "mode",
                        self.catalog.text(match mode {
                            AlignMode::Minimum => "dialog-align-occurrences-minimum",
                            AlignMode::Center => "dialog-align-occurrences-center",
                            AlignMode::Maximum => "dialog-align-occurrences-maximum",
                        }),
                    ),
                ]),
            ),
            Arrangement::Distribute(mode) => self.catalog.format(
                match mode {
                    DistributionMode::Centers => "digest-distribute-live",
                    DistributionMode::EqualGaps => "digest-distribute-gaps-live",
                },
                &BTreeMap::from([
                    axis,
                    ("count", plan.source.objects.len().to_string()),
                    ("spacing", format_height(plan.spacing_mm)),
                ]),
            ),
        };
        self.status_key = "status-preview";
        let committed_digest_key = plan.committed_digest_key();
        self.tool_preview.open(OccurrenceOperationPreview {
            source_revision: plan.source.revision_id,
            command_digest: plan.batch.digest(),
            batch: plan.batch.clone(),
            boxes: BTreeMap::new(),
            hidden_occurrences: BTreeSet::new(),
            selection_after: None,
            committed_digest_key,
            canonical_plan: Some(match plan.arrangement {
                Arrangement::Align(_) => OccurrenceCanonicalPreviewPlan::Alignment(Box::new(plan)),
                Arrangement::Distribute(_) => {
                    OccurrenceCanonicalPreviewPlan::Distribution(Box::new(plan))
                }
            }),
            solid_tool_plan: None,
        });
    }

    /// Whether an open preview of `plan` may still be committed.
    pub(crate) fn arrange_preview_plan_is_current(&self, plan: &ArrangePlan) -> bool {
        self.arrange_source_is_current(&plan.source)
    }

    /// The arrangement the view shows now.
    fn arrange_preview(&self) -> Option<&ArrangePlan> {
        let preview = self.tool_preview.get::<OccurrenceOperationPreview>()?;
        match preview.canonical_plan.as_ref()? {
            OccurrenceCanonicalPreviewPlan::Alignment(plan)
            | OccurrenceCanonicalPreviewPlan::Distribution(plan)
                if self.arrange_preview_plan_is_current(plan) =>
            {
                Some(plan)
            }
            _ => None,
        }
    }

    /// Where the arrangement shown draws each part it moves.
    pub(crate) fn arrange_preview_transform_overrides(&self) -> BTreeMap<InstancePath, Transform> {
        self.arrange_preview()
            .map_or_else(BTreeMap::new, |plan| plan.overrides.clone())
    }

    /// Moves `boxes` of parts drawn without an exact solid with the arrangement shown.
    pub(crate) fn shift_arranged_boxes(&self, boxes: &mut [RenderBox]) {
        let Some(plan) = self.arrange_preview() else {
            return;
        };
        let snapshot = self.document.current();
        for step in &plan.moves {
            let set = self.arrange_set(&step.object);
            for item in boxes.iter_mut() {
                if set.holds(&snapshot, &item.instance_path) {
                    item.origin_mm += step.delta_mm;
                }
            }
        }
    }

    /// The world corner and size the part or component `id` of the arrangement shown
    /// moves to.
    pub(crate) fn arranged_geometry(&self, id: OccurrenceId) -> Option<(Vec3, Vec3)> {
        let object = PickedObject::Occurrence(InstancePath::root(id));
        let plan = self.arrange_preview()?;
        let step = plan.moves.iter().find(|step| step.object == object)?;
        let [minimum, maximum] = step.bounds;
        Some((minimum, maximum - minimum))
    }

    /// Commits the arrangement shown as one Undo step, in a program document written into
    /// its program as a move is. `None` when the preview is of another operation.
    pub(crate) fn confirm_arrange_preview(&mut self) -> Option<bool> {
        let plan = self.arrange_preview()?.clone();
        self.tool_preview.close::<OccurrenceOperationPreview>();
        let moves: Vec<_> = (plan.moves.iter())
            .map(|step| (self.arrange_set(&step.object), step.shift))
            .collect();
        let committed = match self.program_moves(&moves) {
            Some(result) => self.refused(result).is_some(),
            None => self.commit_batch(&plan.batch),
        };
        if committed {
            self.status_key = "status-ready";
            self.digest = self.catalog.text(plan.committed_digest_key());
            self.note_changed_copies(MovedCopies::of(&plan.batch));
        }
        Some(committed)
    }

    /// Previews what the open dialog says, or names why nothing would move.
    pub fn preview_pending_arrange(&mut self) -> bool {
        let Some(pending) = self.modal.get::<PendingArrange>() else {
            return false;
        };
        if !self.arrange_binding_is_current(pending) {
            return false;
        }
        let plan = self.arrange_plan(&pending.source, pending.axis, pending.arrangement);
        self.tool_preview.close::<OccurrenceOperationPreview>();
        let plan = match plan {
            Ok(plan) => plan,
            Err(refusal) => {
                refusal.reason_text().clone_into(&mut self.digest);
                return false;
            }
        };
        if let Some(pending) = self.modal.get_mut::<PendingArrange>() {
            pending.previewed = Some(plan.clone());
        }
        self.open_arrange_preview(plan);
        true
    }

    /// Whether the view shows what the open dialog would commit.
    #[must_use]
    pub fn pending_arrange_preview_is_current(&self) -> bool {
        self.modal.get::<PendingArrange>().is_some_and(|pending| {
            pending.previewed.is_some()
                && self.arrange_preview() == pending.previewed.as_ref()
                && self.arrange_binding_is_current(pending)
        })
    }

    /// Commits the preview of the open dialog and closes it.
    pub fn confirm_pending_arrange(&mut self) -> bool {
        if !self.pending_arrange_preview_is_current()
            || self.confirm_arrange_preview() != Some(true)
        {
            return false;
        }
        self.modal.close::<PendingArrange>();
        true
    }

    /// The axis and the arrangement of the open dialog.
    #[must_use]
    pub fn pending_arrange(&self) -> Option<(Axis, Arrangement)> {
        let pending = self.modal.get::<PendingArrange>()?;
        Some((pending.axis, pending.arrangement))
    }

    /// The names of the objects of the open dialog; for Align the one that moves first.
    #[must_use]
    pub fn pending_arrange_names(&self) -> Vec<String> {
        let pending = self.modal.get::<PendingArrange>();
        let objects = pending.into_iter().flat_map(|item| &item.source.objects);
        objects.map(|object| self.arranged_name(object)).collect()
    }

    /// Previews `arrangement` of the parts and components `ids`, for Align the one that
    /// moves first.
    pub fn preview_arrange_occurrences(
        &mut self,
        ids: &[OccurrenceId],
        axis: Axis,
        arrangement: Arrangement,
    ) -> bool {
        let objects = ids
            .iter()
            .map(|id| PickedObject::Occurrence(InstancePath::root(*id)))
            .collect();
        self.tool_preview.close::<OccurrenceOperationPreview>();
        match self.arrange_plan(&self.arrange_source(objects), axis, arrangement) {
            Ok(plan) => {
                self.open_arrange_preview(plan);
                true
            }
            Err(refusal) => {
                refusal.reason_text().clone_into(&mut self.digest);
                false
            }
        }
    }

    /// The dialog of Align and Distribute.
    pub(crate) fn show_arrange_window(&mut self, context: &egui::Context) {
        let Some(pending) = self.modal.get::<PendingArrange>() else {
            return;
        };
        let before = (pending.axis, pending.arrangement);
        let (mut axis, mut arrangement) = before;
        let texts = match arrangement {
            Arrangement::Align(_) => &ALIGN_TEXTS,
            Arrangement::Distribute(_) => &DISTRIBUTE_TEXTS,
        };
        let binding_is_current = self.arrange_binding_is_current(pending);
        let preview_is_current = self.pending_arrange_preview_is_current();
        let mut open = true;
        let mut answer = DialogAnswer::default();
        egui::Window::new(self.catalog.text(texts.title))
            .id(egui::Id::new("arrange-objects"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(context, |ui| {
                self.show_arrange_semantics(ui, arrangement, binding_is_current, &mut answer);
                ui.label(self.catalog.text(texts.mode));
                ui.horizontal(|ui| {
                    for (candidate, key) in texts.modes {
                        let label = self.catalog.text(key);
                        ui.selectable_value(&mut arrangement, *candidate, label);
                    }
                });
                ui.label(self.catalog.text(texts.axis));
                ui.horizontal(|ui| {
                    for (candidate, key) in [Axis::X, Axis::Y, Axis::Z].into_iter().zip(texts.axes)
                    {
                        ui.selectable_value(&mut axis, candidate, self.catalog.text(key));
                    }
                });
                ui.separator();
                ui.horizontal(|ui| {
                    let mut button = |enabled: bool, key: &str| {
                        ui.add_enabled(enabled, egui::Button::new(self.catalog.text(key)))
                            .clicked()
                    };
                    answer.preview = button(binding_is_current, texts.preview);
                    answer.confirm = button(preview_is_current, texts.confirm);
                    answer.cancel = button(true, texts.cancel);
                });
            });
        let changed = answer.swap || before != (axis, arrangement);
        if let Some(pending) = self.modal.get_mut::<PendingArrange>() {
            pending.axis = axis;
            pending.arrangement = arrangement;
            if answer.swap {
                pending.source.objects.reverse();
            }
            if changed {
                pending.previewed = None;
            }
        }
        if changed {
            self.tool_preview.close::<OccurrenceOperationPreview>();
        }
        if answer.cancel || !open {
            self.modal.close::<PendingArrange>();
            self.tool_preview.close::<OccurrenceOperationPreview>();
            self.digest = self.catalog.text("digest-cancelled");
        } else if answer.preview {
            self.in_turn(Self::preview_pending_arrange);
        } else if answer.confirm {
            self.in_turn(Self::confirm_pending_arrange);
        }
    }

    /// Says what the arrangement moves and what stays; which of two moves can be swapped.
    fn show_arrange_semantics(
        &self,
        ui: &mut egui::Ui,
        arrangement: Arrangement,
        binding_is_current: bool,
        answer: &mut DialogAnswer,
    ) {
        match arrangement {
            Arrangement::Align(_) => {
                if let [moving, reference] = &self.pending_arrange_names()[..] {
                    ui.label(self.catalog.format(
                        "dialog-align-occurrences-semantics",
                        &BTreeMap::from([
                            ("moving", moving.clone()),
                            ("reference", reference.clone()),
                        ]),
                    ));
                }
                let swap = egui::Button::new(self.catalog.text("dialog-align-occurrences-swap"));
                answer.swap = ui.add_enabled(binding_is_current, swap).clicked();
            }
            Arrangement::Distribute(DistributionMode::Centers) => {
                let key = "dialog-distribute-occurrences-centers-semantics";
                ui.label(self.catalog.text(key));
            }
            Arrangement::Distribute(DistributionMode::EqualGaps) => {
                let key = "dialog-distribute-occurrences-gaps-semantics";
                ui.label(self.catalog.text(key));
            }
        }
    }
}

impl ArrangePlan {
    const fn committed_digest_key(&self) -> &'static str {
        match self.arrangement {
            Arrangement::Align(_) => "digest-align-committed",
            Arrangement::Distribute(_) => "digest-distribute-committed",
        }
    }
}

/// Where the `mode` of a world box lies along `axis`.
fn coordinate([minimum, maximum]: &[Vec3; 2], axis: Axis, mode: AlignMode) -> f64 {
    let along = axis_vector(axis, 1.0);
    let point = match mode {
        AlignMode::Minimum => *minimum,
        AlignMode::Center => (*minimum + *maximum) * 0.5,
        AlignMode::Maximum => *maximum,
    };
    dot(point, along)
}

/// How far each of `boxes` moves along `axis` to stand evenly between the outermost two,
/// which stay, and the distance between neighbours. `None` when there is no room for it.
fn distributed(boxes: &[[Vec3; 2]], axis: Axis, mode: DistributionMode) -> Option<(Vec<f64>, f64)> {
    let measured = match mode {
        DistributionMode::Centers => AlignMode::Center,
        DistributionMode::EqualGaps => AlignMode::Minimum,
    };
    let at = |index: usize| coordinate(&boxes[index], axis, measured);
    let extent = |index: usize| match mode {
        DistributionMode::Centers => 0.0,
        DistributionMode::EqualGaps => {
            coordinate(&boxes[index], axis, AlignMode::Maximum) - at(index)
        }
    };
    let mut order: Vec<_> = (0..boxes.len()).collect();
    order.sort_by(|left, right| at(*left).total_cmp(&at(*right)));
    let (first, last) = (*order.first()?, *order.last()?);
    let gaps = order.iter().skip(1).fold(0.0, |gaps, _| gaps + 1.0);
    let occupied: f64 = order.iter().map(|index| extent(*index)).sum();
    let free = at(last) + extent(last) - at(first) - occupied;
    let least = match mode {
        // Every centre in one plane: there is no order to space them in.
        DistributionMode::Centers => ROUNDING,
        DistributionMode::EqualGaps => -ROUNDING,
    };
    if !free.is_finite() || free <= least {
        return None;
    }
    let spacing_mm = free.max(0.0) / gaps;
    let mut offsets = vec![0.0; boxes.len()];
    let mut target = at(first);
    for index in &order {
        if *index != first && *index != last {
            offsets[*index] = target - at(*index);
        }
        target += extent(*index) + spacing_mm;
    }
    Some((offsets, spacing_mm))
}
