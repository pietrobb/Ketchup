//! Where the selection is, on its card: the lowest corner of the box around it, each
//! coordinate a field that moves everything selected there (R1223og-MV-G5).

use crate::selection_measures_ui::SelectionMeasures;
use crate::*;

const AXES: [&str; 3] = ["X", "Y", "Z"];

/// A coordinate typed over and not taken yet.
pub(crate) struct PositionDraft {
    axis: usize,
    text: String,
    /// What the field showed when the typing began.
    shown: String,
    /// What was selected then: the value is for nothing else.
    paths: BTreeSet<InstancePath>,
}

impl PositionDraft {
    /// Whether it holds another number than was there; emptied, it holds none.
    pub(crate) fn changed(&self) -> bool {
        let text = self.text.trim();
        !text.is_empty() && text != self.shown
    }
}

impl KetchupApp {
    pub(crate) fn show_selection_position(
        &mut self,
        ui: &mut egui::Ui,
        measures: &SelectionMeasures,
    ) {
        let hint = self.catalog.text("selection-position-hint");
        let dim = self.palette().dim;
        ui.add_space(4.0);
        let title = egui::RichText::new(self.catalog.text("selection-position-title"));
        ui.label(title.small().color(dim)).on_hover_text(&hint);
        let paths = self.selected_instance_paths();
        if (self.dock.position_draft.as_ref()).is_some_and(|draft| draft.paths != paths) {
            self.dock.position_draft = None;
        }
        let mut typed = None;
        // Kept until every field was asked: one further on may be left in the same frame.
        let mut typing = None;
        ui.columns(3, |columns| {
            for (axis, column) in columns.iter_mut().enumerate() {
                let shown = self.user_decimal(format_height(measures.world_min_mm[axis]));
                let label = self.catalog.format(
                    "selection-position-axis",
                    &BTreeMap::from([("axis", AXES[axis].to_owned())]),
                );
                let draft = (self.dock.position_draft.as_ref()).filter(|draft| draft.axis == axis);
                let mut text = draft.map_or_else(|| shown.clone(), |draft| draft.text.clone());
                let field = column
                    .horizontal(|ui| {
                        ui.label(egui::RichText::new(AXES[axis]).monospace().color(dim));
                        let width = ui.available_width();
                        ui.add(egui::TextEdit::singleline(&mut text).desired_width(width))
                    })
                    .inner
                    .on_hover_text(&hint);
                field.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, &label)
                });
                if field.has_focus() {
                    let shown = draft.map_or(shown, |draft| draft.shown.clone());
                    typing = Some(PositionDraft {
                        axis,
                        text,
                        shown,
                        paths: paths.clone(),
                    });
                } else if field.lost_focus() {
                    // Enter, or leaving a changed field; Esc has dropped the draft already.
                    let draft = self.dock.position_draft.take_if(|draft| draft.axis == axis);
                    typed = draft
                        .map(|draft| PositionDraft { text, ..draft })
                        .filter(PositionDraft::changed)
                        .or(typed.take());
                }
            }
        });
        ui.add_space(4.0);
        if typing.is_some() {
            self.dock.position_draft = typing;
        }
        if let Some(draft) = typed {
            self.choice_in_turn(move |app| {
                if let Some(measures) = app.selection_measures() {
                    app.move_lowest_corner(draft.axis, &draft.text, &measures);
                }
            });
        }
    }

    /// Moves everything selected so that its lowest corner has the coordinate `typed` along
    /// `axis`: one Undo step, which a value typed later does not correct.
    fn move_lowest_corner(&mut self, axis: usize, typed: &str, measures: &SelectionMeasures) {
        let value_mm = match crate::length_input::read_length(typed, self.window.decimal) {
            Ok(value_mm) => value_mm,
            Err(refusal) => {
                self.digest = self.catalog.format(
                    "digest-selection-position-invalid",
                    &BTreeMap::from([
                        ("value", typed.trim().to_owned()),
                        ("reason", self.catalog.text(refusal.message_key())),
                    ]),
                );
                return;
            }
        };
        let mut delta = [0.0; 3];
        delta[axis] = value_mm - measures.world_min_mm[axis];
        self.end_transform_correction();
        self.digest.clear();
        let moved = self.move_selected(Vec3::from(delta));
        self.end_transform_correction();
        if !moved && self.digest.is_empty() {
            self.digest = self.catalog.text("digest-nothing-to-apply");
        }
    }
}
