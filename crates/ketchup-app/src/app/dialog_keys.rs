//! Who takes the keyboard while something lies over the model: an open menu, a dialog that
//! waits for an answer, or a window kept open beside the model (review 2026-12-23).

use crate::app::stale_ai_clients::STALE_AI_TITLES;
use crate::modal::Modal;
use crate::*;

impl KetchupApp {
    /// Escape in a scene name field keeps the old name; the field, drawn later in the
    /// frame, would otherwise save what was typed.
    pub(crate) fn escape_scene_name(&mut self, context: &egui::Context) {
        if self.saved_views_ui.renaming.is_some()
            && context
                .input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.saved_views_ui.renaming = None;
        }
    }

    /// Whether plain keys belong to a dialog with fields, wherever its focus is: a letter
    /// typed for it must not start a tool behind it. A linetype is given to lines picked on
    /// the canvas while its dialog stays open, so the canvas keeps its keys there.
    pub(crate) fn dialog_takes_keys(&self) -> bool {
        (self.modal.is_some() && !matches!(self.modal, Some(Modal::Linetype(_))))
            || self.reviews.fea_review_dialog.is_some()
            || self.reviews.thermal_review_dialog.is_some()
            || self.reviews.pdm_review_dialog.is_some()
            || self.file.activity.presentation_dialog.is_some()
            || self.live.plugin_menu.asks()
    }

    /// Esc for what lies over the model: it closes the topmost of an open menu, a dialog
    /// and a window under the pointer, as its own Cancel does. False when there is none, so
    /// that Esc goes on to the tool and the selection.
    pub(crate) fn escape_closes_dialog(&mut self, context: &egui::Context) -> bool {
        // egui closes its menus, lists and modal windows by the same key press.
        if egui::Popup::is_any_open(context)
            || context.memory(|memory| memory.top_modal_layer().is_some())
        {
            return true;
        }
        if !self.command_search.query.is_empty() {
            self.command_search.query.clear();
            return true;
        }
        let panes = &mut self.window.panes;
        if std::mem::take(&mut panes.shortcuts_open) || std::mem::take(&mut panes.about_open) {
            return true;
        }
        if self.cancel_dialog() {
            self.digest = self.catalog.text("digest-cancelled");
            return true;
        }
        self.live.plugin_menu.close() || self.close_window_under_pointer(context)
    }

    /// Cancels the dialog that waits for an answer; false when none does.
    fn cancel_dialog(&mut self) -> bool {
        if let Some(dialog) = self.modal.take() {
            if matches!(dialog, Modal::Arrange(_) | Modal::Pattern(_)) {
                self.tool_preview.close::<OccurrenceOperationPreview>();
            }
            return true;
        }
        let drawing = &mut self.file.activity.underlay;
        if drawing.unit_choice.take().is_some() || drawing.code_page_choice.take().is_some() {
            drawing.revision_of = None;
            return true;
        }
        if self.reviews.pdm_review_dialog.take().is_some() {
            self.cancel_pdm_job();
            return true;
        }
        if self.mesh_conversion_waits() {
            self.cancel_mesh_conversion();
            return true;
        }
        self.reviews.cam_export_dialog.take().is_some()
            || self.reviews.fea_review_dialog.take().is_some()
            || self.reviews.thermal_review_dialog.take().is_some()
            || self.file.activity.presentation_dialog.take().is_some()
    }

    /// Closes the window kept open beside the model that the pointer is over; over the model
    /// Esc is the model's. A view being dragged on a sheet is dropped first.
    fn close_window_under_pointer(&mut self, context: &egui::Context) -> bool {
        let Some(under) = context
            .input(|input| input.pointer.latest_pos())
            .and_then(|pointer| context.layer_id_at(pointer))
        else {
            return false;
        };
        let over = |title: &str| under.id == egui::Id::new(self.catalog.text(title));
        if over("window-material-takeoff") {
            std::mem::take(&mut self.takeoff.open)
        } else if over("window-project-drawings") {
            std::mem::take(&mut self.drawings.open)
        } else if over("window-sheet-preview") && !self.drawings.preview.drags() {
            self.drawings.preview = Default::default();
            true
        } else if over("program-detached-title") {
            self.program_detach_notice.take().is_some()
        } else if STALE_AI_TITLES.iter().any(|title| over(title)) {
            self.dismiss_stale_ai_clients()
        } else {
            false
        }
    }
}

/// The text field of a dialog, under its `label`. The `first` field of a dialog just opened
/// takes the keyboard with its text selected, so a name is typed without a click. Returns
/// whether Enter was pressed in it; unless that `closes` the dialog, the field keeps the
/// keyboard.
pub(crate) fn dialog_text_field(
    ui: &mut egui::Ui,
    label: &str,
    text: &mut String,
    first: bool,
    closes: impl FnOnce(&str) -> bool,
) -> bool {
    ui.label(label);
    let field = egui::TextEdit::singleline(text).show(ui);
    let (response, mut state) = (field.response, field.state);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, label));
    let layer = ui.layer_id();
    if first && !ui.memory(|memory| memory.areas().visible_last_frame(&layer)) {
        response.request_focus();
        let end = egui::text::CCursor::new(text.chars().count());
        let all = egui::text::CCursorRange::two(egui::text::CCursor::default(), end);
        state.cursor.set_char_range(Some(all));
        state.store(ui.ctx(), response.id);
    }
    let entered = response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
    if entered && !closes(text) {
        response.request_focus();
    }
    entered
}
