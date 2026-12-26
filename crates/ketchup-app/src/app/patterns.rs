//! Linear, rectangular and circular patterns of the selected parts, components and groups.

use super::copy_selection::moved_box;
use super::dialog_keys::dialog_text_field;
use crate::length_input::DecimalSeparator;
use crate::*;
use ketchup_application::copies::{CopyRoots, CopySource};

/// What a pattern repeats, and the document and selection it was read in.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PatternSource {
    revision: u64,
    digest: String,
    roots: CopyRoots,
    /// The parts one copy makes, those of groups and hidden ones among them.
    part_count: usize,
    occurrences: BTreeSet<InstancePath>,
    groups: BTreeSet<GroupId>,
    primary: Option<SelectionId>,
    edit_context: Vec<EditContext>,
}

/// Where the copies of a pattern go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum PatternSpec {
    Linear {
        axis: Axis,
        spacing_mm: f64,
        count: usize,
    },
    Rectangular(RectangularPatternSpec),
    Circular {
        axis: Axis,
        centre_mm: Vec3,
        angle_step_degrees: f64,
        count: usize,
    },
}

/// A pattern as it is previewed and then sent.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PatternPlan {
    pub(crate) source: PatternSource,
    pub(crate) spec: PatternSpec,
    /// The typed CAD operation the window sends, as an MCP client would.
    pub(crate) operation: AssistantCadEditOperation,
}

/// The fields of the open pattern dialog. A rectangular pattern has its first direction
/// first in each pair.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum PatternForm {
    Linear {
        axis: Axis,
        spacing: String,
        count: String,
    },
    Rectangular {
        axes: [Axis; 2],
        spacings: [String; 2],
        counts: [String; 2],
    },
    Circular {
        axis: Axis,
        centre: [String; 3],
        angle: String,
        count: String,
    },
}

/// The open pattern dialog.
#[derive(Clone, Debug)]
pub(crate) struct PendingPattern {
    pub(crate) source: PatternSource,
    pub(crate) form: PatternForm,
    preview_plan: Option<PatternPlan>,
}

impl PatternSpec {
    /// How many places the pattern has, the original's among them.
    const fn places(&self) -> Option<usize> {
        match self {
            Self::Linear { count, .. } | Self::Circular { count, .. } => Some(*count),
            Self::Rectangular(spec) => spec.primary_count.checked_mul(spec.secondary_count),
        }
    }

    fn is_valid(&self) -> bool {
        let spacing = |mm: f64| mm.is_finite() && mm.abs() > f64::EPSILON;
        match *self {
            Self::Linear {
                spacing_mm, count, ..
            } => count >= 2 && spacing(spacing_mm),
            Self::Rectangular(spec) => {
                spec.primary_axis != spec.secondary_axis
                    && spec.primary_count >= 2
                    && spec.secondary_count >= 2
                    && spacing(spec.primary_spacing_mm)
                    && spacing(spec.secondary_spacing_mm)
            }
            Self::Circular {
                centre_mm,
                angle_step_degrees,
                count,
                ..
            } => {
                count >= 2
                    && centre_mm.to_array().iter().all(|value| value.is_finite())
                    && (0.01..=360.0).contains(&angle_step_degrees.abs())
            }
        }
    }

    /// The motion from the original to each copy, in the order the edit makes them.
    fn maps(&self) -> Result<Vec<Transform>, CanonicalError> {
        let moved = |by: Vec3| Transform::from_translation(by.x, by.y, by.z);
        match *self {
            Self::Linear {
                axis,
                spacing_mm,
                count,
            } => (1_u32..)
                .take(count.saturating_sub(1))
                .map(|index| moved(axis_vector(axis, spacing_mm * f64::from(index))))
                .collect(),
            Self::Rectangular(spec) => (0_u32..)
                .take(spec.primary_count)
                .flat_map(|row| {
                    let columns = (0_u32..).take(spec.secondary_count);
                    columns.map(move |column| (row, column))
                })
                .skip(1)
                .map(|(row, column)| {
                    moved(
                        axis_vector(spec.primary_axis, spec.primary_spacing_mm * f64::from(row))
                            + axis_vector(
                                spec.secondary_axis,
                                spec.secondary_spacing_mm * f64::from(column),
                            ),
                    )
                })
                .collect(),
            Self::Circular {
                axis,
                centre_mm,
                angle_step_degrees,
                count,
            } => (1_u32..)
                .take(count.saturating_sub(1))
                .map(|index| {
                    world_rotation_transform(centre_mm, axis, angle_step_degrees * f64::from(index))
                })
                .collect(),
        }
    }

    /// The edit an MCP client would send for it.
    fn operation(
        &self,
        selector: AssistantCadEntitySelector,
    ) -> Result<AssistantCadEditOperation, std::num::TryFromIntError> {
        Ok(match *self {
            Self::Linear {
                axis,
                spacing_mm,
                count,
            } => AssistantCadEditOperation::LinearPattern {
                selector,
                instances: u32::try_from(count)?,
                step_mm: axis_vector(axis, spacing_mm).to_array(),
                secondary: None,
            },
            // The dialog's first direction is the outer one, so it is the typed
            // pattern's row direction and the copies keep the dialog's order.
            Self::Rectangular(spec) => AssistantCadEditOperation::LinearPattern {
                selector,
                instances: u32::try_from(spec.secondary_count)?,
                step_mm: axis_vector(spec.secondary_axis, spec.secondary_spacing_mm).to_array(),
                secondary: Some(AssistantPatternDirection {
                    instances: u32::try_from(spec.primary_count)?,
                    step_mm: axis_vector(spec.primary_axis, spec.primary_spacing_mm).to_array(),
                }),
            },
            Self::Circular {
                axis,
                centre_mm,
                angle_step_degrees,
                count,
            } => AssistantCadEditOperation::CircularPattern {
                selector,
                instances: u32::try_from(count)?,
                axis: AssistantAxisSpec::OriginDirection {
                    origin_mm: centre_mm.to_array(),
                    direction: axis_vector(axis, 1.0).to_array(),
                },
                angle_step_degrees,
            },
        })
    }

    const fn committed_key(&self) -> &'static str {
        match self {
            Self::Linear { .. } => "digest-linear-pattern-committed",
            Self::Rectangular(_) => "digest-rectangular-pattern-committed",
            Self::Circular { .. } => "digest-circular-pattern-committed",
        }
    }

    fn live_digest(&self, catalog: &LocaleCatalog) -> String {
        let count = self.places().unwrap_or(0).to_string();
        let label = |axis| alignment_axis_label(axis).to_owned();
        match *self {
            Self::Linear {
                axis, spacing_mm, ..
            } => catalog.format(
                "digest-linear-pattern-live",
                &BTreeMap::from([
                    ("axis", label(axis)),
                    ("count", count),
                    ("spacing", format_height(spacing_mm)),
                ]),
            ),
            Self::Rectangular(spec) => catalog.format(
                "digest-rectangular-pattern-live",
                &BTreeMap::from([
                    ("count", count),
                    ("primary-axis", label(spec.primary_axis)),
                    ("primary-spacing", format_height(spec.primary_spacing_mm)),
                    ("secondary-axis", label(spec.secondary_axis)),
                    (
                        "secondary-spacing",
                        format_height(spec.secondary_spacing_mm),
                    ),
                ]),
            ),
            Self::Circular {
                axis,
                centre_mm,
                angle_step_degrees,
                ..
            } => catalog.format(
                "digest-circular-pattern-live",
                &BTreeMap::from([
                    ("angle", format_angle(angle_step_degrees)),
                    ("axis", label(axis)),
                    ("count", count),
                    ("centre", centre_mm.to_array().map(format_height).join(", ")),
                ]),
            ),
        }
    }
}

impl PatternForm {
    /// The start of the text keys of this dialog.
    const fn key(&self) -> &'static str {
        match self {
            Self::Linear { .. } => "dialog-linear-pattern",
            Self::Rectangular { .. } => "dialog-rectangular-pattern",
            Self::Circular { .. } => "dialog-circular-pattern",
        }
    }

    /// The typed places, the original's among them, when they are numbers at all.
    fn places(&self, decimal: DecimalSeparator) -> Option<usize> {
        let whole = |text: &str| crate::length_input::read_whole::<usize>(text, decimal).ok();
        match self {
            Self::Linear { count, .. } | Self::Circular { count, .. } => whole(count),
            Self::Rectangular { counts, .. } => {
                Some(whole(&counts[0])?.saturating_mul(whole(&counts[1])?))
            }
        }
    }

    /// What the fields say; `None` while one of them cannot be read or makes no pattern.
    fn spec(&self, decimal: DecimalSeparator) -> Option<PatternSpec> {
        let length = |text: &str| parse_distance_mm(text, decimal);
        let whole = |text: &str| crate::length_input::read_whole::<usize>(text, decimal).ok();
        let spec = match self {
            Self::Linear {
                axis,
                spacing,
                count,
            } => PatternSpec::Linear {
                axis: *axis,
                spacing_mm: length(spacing)?,
                count: whole(count)?,
            },
            Self::Rectangular {
                axes,
                spacings,
                counts,
            } => PatternSpec::Rectangular(RectangularPatternSpec {
                primary_axis: axes[0],
                primary_spacing_mm: length(&spacings[0])?,
                primary_count: whole(&counts[0])?,
                secondary_axis: axes[1],
                secondary_spacing_mm: length(&spacings[1])?,
                secondary_count: whole(&counts[1])?,
            }),
            Self::Circular {
                axis,
                centre: [x, y, z],
                angle,
                count,
            } => PatternSpec::Circular {
                axis: *axis,
                centre_mm: Vec3::new(length(x)?, length(y)?, length(z)?),
                angle_step_degrees: crate::length_input::parse_angle_degrees(angle, decimal)?,
                count: whole(count)?,
            },
        };
        spec.is_valid().then_some(spec)
    }

    /// The fields of the pattern, the first number taking the keyboard; whether Enter was
    /// pressed in one of them. It `closes` the dialog once the copies are shown.
    fn show(
        &mut self,
        ui: &mut egui::Ui,
        catalog: &LocaleCatalog,
        decimal: DecimalSeparator,
        closes: bool,
    ) -> bool {
        let key = self.key();
        let axis_row = |ui: &mut egui::Ui, axis: &mut Axis, name: &str| {
            ui.label(catalog.text(&format!("{key}-{name}")));
            ui.horizontal(|ui| {
                for (candidate, letter) in [(Axis::X, "x"), (Axis::Y, "y"), (Axis::Z, "z")] {
                    let label = catalog.text(&format!("{key}-axis-{letter}"));
                    ui.selectable_value(axis, candidate, label);
                }
            });
        };
        let (mut first, mut entered) = (true, false);
        let mut value = |ui: &mut egui::Ui, text: &mut String, name: &str| {
            let label = catalog.text(&format!("{key}-{name}"));
            let first = std::mem::take(&mut first);
            entered |= dialog_text_field(ui, &label, text, first, |_| closes);
            show_value_refusal(ui, catalog, text, decimal);
        };
        match self {
            Self::Linear {
                axis,
                spacing,
                count,
            } => {
                axis_row(ui, axis, "axis");
                value(ui, spacing, "spacing");
                value(ui, count, "count");
            }
            Self::Rectangular {
                axes: [first, second],
                spacings: [first_spacing, second_spacing],
                counts: [first_count, second_count],
            } => {
                axis_row(ui, first, "primary-axis");
                axis_row(ui, second, "secondary-axis");
                value(ui, first_spacing, "primary-spacing");
                value(ui, first_count, "primary-count");
                value(ui, second_spacing, "secondary-spacing");
                value(ui, second_count, "secondary-count");
            }
            Self::Circular {
                axis,
                centre: [x, y, z],
                angle,
                count,
            } => {
                axis_row(ui, axis, "axis");
                value(ui, x, "centre-x");
                value(ui, y, "centre-y");
                value(ui, z, "centre-z");
                value(ui, angle, "angle");
                value(ui, count, "count");
            }
        }
        entered
    }
}

#[cfg(test)]
thread_local! {
    /// How many times this thread compared a whole selection with the source of a pattern.
    pub(crate) static SOURCES_COMPARED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl KetchupApp {
    /// The selected parts, components and groups as a pattern repeats them.
    pub(crate) fn pattern_source(&self) -> Result<PatternSource, Rejection> {
        Ok(self.pattern_source_of(&self.selected_copy_source()?))
    }

    fn pattern_source_of(&self, source: &CopySource) -> PatternSource {
        PatternSource {
            revision: source.snapshot().revision_id(),
            digest: source.snapshot().canonical_digest(),
            roots: source.roots().clone(),
            part_count: source.part_count(),
            occurrences: self.selection.occurrences.clone(),
            groups: self.selection.groups.clone(),
            primary: self.selection.primary.clone(),
            edit_context: self.selection.edit_context.clone(),
        }
    }

    /// Whether the document and the selection are still those `source` was read in.
    pub(crate) fn pattern_source_is_current(&self, source: &PatternSource) -> bool {
        #[cfg(test)]
        SOURCES_COMPARED.with(|compared| compared.set(compared.get() + 1));
        let snapshot = self.document.current();
        source.revision == snapshot.revision_id()
            && source.primary == self.selection.primary
            && source.groups == self.selection.groups
            && source.edit_context == self.selection.edit_context
            && source.occurrences == self.selection.occurrences
            && source.digest == snapshot.canonical_digest()
    }

    pub(crate) fn pattern_plan(
        &self,
        source: &PatternSource,
        spec: PatternSpec,
    ) -> Result<PatternPlan, Rejection> {
        if !self.pattern_source_is_current(source) {
            return Err(self.catalog.refusal("error-preview-stale"));
        }
        let copies = spec.places().unwrap_or(usize::MAX).saturating_sub(1);
        self.check_copy_limit(source.part_count, copies)?;
        if !spec.is_valid() {
            return Err(self.catalog.refusal("digest-nothing-to-apply"));
        }
        let operation = spec
            .operation(self.copy_selector(&source.roots)?)
            .map_err(|error| failed("pattern.count", error))?;
        Ok(PatternPlan {
            source: source.clone(),
            spec,
            operation,
        })
    }

    fn begin_pattern(&mut self, form: PatternForm) {
        let source = self.pattern_source();
        let Some(source) = self.refused(source) else {
            return;
        };
        self.tool_preview.close::<OccurrenceOperationPreview>();
        self.modal.open(PendingPattern {
            source,
            form,
            preview_plan: None,
        });
    }

    pub(crate) fn begin_linear_pattern(&mut self) {
        self.begin_pattern(PatternForm::Linear {
            axis: Axis::X,
            spacing: "100".to_owned(),
            count: "2".to_owned(),
        });
    }

    pub(crate) fn begin_rectangular_pattern(&mut self) {
        self.begin_pattern(PatternForm::Rectangular {
            axes: [Axis::X, Axis::Y],
            spacings: ["100".to_owned(), "100".to_owned()],
            counts: ["2".to_owned(), "2".to_owned()],
        });
    }

    pub(crate) fn begin_circular_pattern(&mut self) {
        self.begin_pattern(PatternForm::Circular {
            axis: Axis::Z,
            centre: ["0".to_owned(), "0".to_owned(), "0".to_owned()],
            angle: "90".to_owned(),
            count: "4".to_owned(),
        });
    }

    fn pattern_form(&self) -> Option<&PatternForm> {
        self.modal.get::<PendingPattern>().map(|open| &open.form)
    }

    #[must_use]
    pub fn linear_pattern_visible(&self) -> bool {
        matches!(self.pattern_form(), Some(PatternForm::Linear { .. }))
    }

    #[must_use]
    pub fn linear_pattern_inputs(&self) -> Option<(Axis, &str, &str)> {
        match self.pattern_form()? {
            PatternForm::Linear {
                axis,
                spacing,
                count,
            } => Some((*axis, spacing, count)),
            _ => None,
        }
    }

    #[must_use]
    pub fn rectangular_pattern_visible(&self) -> bool {
        matches!(self.pattern_form(), Some(PatternForm::Rectangular { .. }))
    }

    #[must_use]
    pub fn rectangular_pattern_inputs(&self) -> Option<(Axis, &str, &str, Axis, &str, &str)> {
        match self.pattern_form()? {
            PatternForm::Rectangular {
                axes,
                spacings,
                counts,
            } => Some((
                axes[0],
                &spacings[0],
                &counts[0],
                axes[1],
                &spacings[1],
                &counts[1],
            )),
            _ => None,
        }
    }

    #[must_use]
    pub fn circular_pattern_visible(&self) -> bool {
        matches!(self.pattern_form(), Some(PatternForm::Circular { .. }))
    }

    #[must_use]
    pub fn circular_pattern_inputs(&self) -> Option<(Axis, &str, &str, &str, &str, &str)> {
        match self.pattern_form()? {
            PatternForm::Circular {
                axis,
                centre: [x, y, z],
                angle,
                count,
            } => Some((*axis, x, y, z, angle, count)),
            _ => None,
        }
    }

    /// Whether the preview shows what the open pattern dialog says now.
    #[must_use]
    pub fn pattern_preview_is_current(&self) -> bool {
        self.modal.get::<PendingPattern>().is_some_and(|open| {
            open.preview_plan.as_ref().is_some_and(|plan| {
                open.form.spec(self.window.decimal) == Some(plan.spec)
                    && self.previews_pattern(plan)
            })
        })
    }

    pub fn preview_pending_pattern(&mut self) -> bool {
        let Some(open) = self.modal.get::<PendingPattern>() else {
            return false;
        };
        let Some(spec) = open.form.spec(self.window.decimal) else {
            return false;
        };
        let plan = self.pattern_plan(&open.source, spec);
        let Some(plan) = self.refused(plan) else {
            return false;
        };
        let shown = self.preview_pattern_plan(plan.clone());
        if let Some(open) = self.modal.get_mut::<PendingPattern>() {
            open.preview_plan = shown.then_some(plan);
        }
        shown
    }

    pub fn confirm_pattern(&mut self) -> bool {
        let plan = self
            .modal
            .get::<PendingPattern>()
            .and_then(|open| open.preview_plan.clone());
        let Some(plan) = plan.filter(|_| self.pattern_preview_is_current()) else {
            return false;
        };
        let sent = self.apply_pattern_plan(&plan);
        if sent {
            self.modal.close::<PendingPattern>();
        }
        sent
    }

    /// Previews `spec` of the part or component `source_id`, or of the open dialog's.
    fn preview_pattern(&mut self, source_id: OccurrenceId, spec: PatternSpec) -> bool {
        let roots = CopyRoots {
            parts: BTreeSet::from([source_id]),
            groups: BTreeSet::new(),
        };
        let source = match self.modal.get::<PendingPattern>() {
            Some(open) if open.source.roots == roots => Ok(open.source.clone()),
            Some(_) => return false,
            None => self
                .copy_source_of(&ObjectSet::loose(BTreeSet::from([InstancePath::root(
                    source_id,
                )])))
                .map(|source| self.pattern_source_of(&source)),
        };
        let plan = source.and_then(|source| self.pattern_plan(&source, spec));
        self.refused(plan)
            .is_some_and(|plan| self.preview_pattern_plan(plan))
    }

    pub fn preview_linear_pattern(
        &mut self,
        source_id: OccurrenceId,
        axis: Axis,
        spacing_mm: f64,
        count: usize,
    ) -> bool {
        self.preview_pattern(
            source_id,
            PatternSpec::Linear {
                axis,
                spacing_mm,
                count,
            },
        )
    }

    pub fn preview_rectangular_pattern(
        &mut self,
        source_id: OccurrenceId,
        spec: RectangularPatternSpec,
    ) -> bool {
        self.preview_pattern(source_id, PatternSpec::Rectangular(spec))
    }

    pub fn preview_circular_pattern(
        &mut self,
        source_id: OccurrenceId,
        axis: Axis,
        centre_mm: Vec3,
        angle_step_degrees: f64,
        count: usize,
    ) -> bool {
        self.preview_pattern(
            source_id,
            PatternSpec::Circular {
                axis,
                centre_mm,
                angle_step_degrees,
                count,
            },
        )
    }

    /// A box for every visible part of every copy, at the path the part will have.
    fn pattern_preview_boxes(
        &self,
        plan: &PatternPlan,
    ) -> Result<BTreeMap<InstancePath, RenderBox>, Rejection> {
        let snapshot = self.document.current();
        let source = CopySource::new(&snapshot, plan.source.roots.clone())
            .map_err(|refusal| self.copy_refusal(&snapshot, refusal))?;
        let maps = plan
            .spec
            .maps()
            .map_err(|error| failed("pattern.places", error))?;
        let made = self.planned_copies(&source, &maps)?;
        let mut shown = BTreeMap::<_, Vec<_>>::new();
        for item in self.active_boxes() {
            let root = item.instance_path.root_occurrence();
            shown.entry(root).or_default().push(item);
        }
        let originals = maps
            .iter()
            .flat_map(|map| source.members().map(move |id| (*map, id)));
        let copies = made.commands.iter().filter_map(|command| match command {
            CanonicalCommand::CreateOccurrence { id, .. } => Some(*id),
            _ => None,
        });
        Ok(originals
            .zip(copies)
            .flat_map(|((map, original), copy)| {
                shown.get(&original).into_iter().flatten().map(move |item| {
                    let steps = item.instance_path.steps().iter();
                    let path =
                        steps.fold(InstancePath::root(copy), |path, step| path.with_step(*step));
                    let mut item = moved_box(item, map);
                    item.instance_path = path.clone();
                    (path, item)
                })
            })
            .collect())
    }

    /// The parts the pattern in preview copies, and the motion to each of its copies.
    pub(crate) fn previewed_pattern(&self) -> Option<(BTreeSet<OccurrenceId>, Vec<Transform>)> {
        let Some(OccurrenceCanonicalPreviewPlan::Pattern(plan)) =
            &self.operation_preview()?.canonical_plan
        else {
            return None;
        };
        let source = CopySource::new(&self.document.current(), plan.source.roots.clone());
        // One that cannot be made shows no copies; its dialog says why.
        let (Ok(source), Ok(motions)) = (source, plan.spec.maps()) else {
            return None;
        };
        Some((source.members().collect(), motions))
    }

    pub(crate) fn preview_pattern_plan(&mut self, plan: PatternPlan) -> bool {
        let planned = self.pattern_plan(&plan.source, plan.spec);
        if !planned.is_ok_and(|planned| planned == plan) {
            return false;
        }
        let boxes = self.pattern_preview_boxes(&plan);
        let Some(boxes) = self.refused(boxes) else {
            return false;
        };
        let batch = CommandBatch::new(Vec::new());
        self.status_key = "status-preview";
        self.digest = plan.spec.live_digest(&self.catalog);
        self.tool_preview.open(OccurrenceOperationPreview {
            source_revision: plan.source.revision,
            command_digest: batch.digest(),
            batch,
            boxes,
            hidden_occurrences: BTreeSet::new(),
            selection_after: None,
            committed_digest_key: plan.spec.committed_key(),
            canonical_plan: Some(OccurrenceCanonicalPreviewPlan::Pattern(Box::new(plan))),
            solid_tool_plan: None,
        });
        true
    }

    pub(crate) fn apply_pattern_plan(&mut self, plan: &PatternPlan) -> bool {
        self.previews_pattern(plan) && self.confirm_occurrence_operation_preview()
    }

    /// Whether the open preview is current and shows exactly `plan`.
    fn previews_pattern(&self, plan: &PatternPlan) -> bool {
        let preview = self.tool_preview.get::<OccurrenceOperationPreview>();
        let shown = preview.and_then(|preview| preview.canonical_plan.as_ref());
        matches!(shown, Some(OccurrenceCanonicalPreviewPlan::Pattern(shown)) if **shown == *plan)
            && self.has_occurrence_operation_preview()
    }

    pub(crate) fn show_pattern_window(&mut self, context: &egui::Context) {
        let Some(open) = self.modal.get::<PendingPattern>() else {
            return;
        };
        let (key, decimal) = (open.form.key(), self.window.decimal);
        let part_count = open.source.part_count;
        let binding_is_current = self.pattern_source_is_current(&open.source);
        let preview_is_current = self.pattern_preview_is_current();
        let mut form = open.form.clone();
        let mut stays = true;
        let [mut preview, mut confirm, mut cancel] = [false; 3];
        egui::Window::new(self.catalog.text(&format!("{key}-title")))
            .id(egui::Id::new(key))
            .open(&mut stays)
            .collapsible(false)
            .resizable(false)
            .show(context, |ui| {
                let entered = form.show(ui, &self.catalog, decimal, preview_is_current);
                let fits = self.show_pattern_copy_limit(ui, form.places(decimal), part_count);
                let ready = binding_is_current && fits && form.spec(decimal).is_some();
                ui.separator();
                ui.horizontal(|ui| {
                    let mut button = |enabled, name: &str| {
                        let label = self.catalog.text(&format!("{key}-{name}"));
                        ui.add_enabled(enabled, egui::Button::new(label)).clicked()
                    };
                    preview = button(ready, "preview");
                    confirm = button(preview_is_current, "confirm");
                    cancel = button(true, "cancel");
                });
                // Enter shows the copies, and Enter again makes the ones shown.
                let shown = preview_is_current && form == open.form;
                confirm |= entered && shown;
                preview |= entered && !shown && ready;
            });
        if let Some(open) = self.modal.get_mut::<PendingPattern>()
            && open.form != form
        {
            open.form = form;
            open.preview_plan = None;
            self.tool_preview.close::<OccurrenceOperationPreview>();
        }
        if cancel || !stays {
            self.modal.close::<PendingPattern>();
            self.tool_preview.close::<OccurrenceOperationPreview>();
            self.digest = self.catalog.text("digest-cancelled");
        } else if preview {
            self.in_turn(Self::preview_pending_pattern);
        } else if confirm {
            self.in_turn(Self::confirm_pattern);
        }
    }

    /// The copy limit under a pattern dialog's counts, and whether the typed `places` keep
    /// it; it says so in the error colour once they would make more parts than that.
    fn show_pattern_copy_limit(
        &self,
        ui: &mut egui::Ui,
        places: Option<usize>,
        part_count: usize,
    ) -> bool {
        let made = places.map_or(0, |places| {
            places.saturating_sub(1).saturating_mul(part_count)
        });
        let fits = made <= MAX_CAD_GENERATED_OCCURRENCES;
        let limit = ("limit", MAX_CAD_GENERATED_OCCURRENCES.to_string());
        if fits {
            let arguments = BTreeMap::from([limit]);
            ui.label(self.catalog.format("dialog-pattern-copy-limit", &arguments));
        } else {
            let text = self.catalog.format(
                "dialog-pattern-copy-limit-exceeded",
                &BTreeMap::from([("copies", made.to_string()), limit]),
            );
            ui.colored_label(ui.visuals().error_fg_color, text);
        }
        fits
    }
}

impl OccurrenceCanonicalPreviewPlan {
    /// The typed CAD operation a confirmed pattern sends to the bridge; the
    /// other previews still publish their own commands.
    pub(crate) fn window_operation(&self) -> Option<AssistantCadEditOperation> {
        match self {
            Self::Pattern(plan) => Some(plan.operation.clone()),
            Self::Alignment(_) | Self::Distribution(_) => None,
        }
    }
}
