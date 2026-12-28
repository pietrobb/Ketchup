//! Who takes the keyboard while something lies over the model: an open menu, a dialog that
//! waits for an answer, or a window kept open beside the model (review 2026-12-23).

use crate::app::stale_ai_clients::STALE_AI_TITLES;
use crate::modal::Modal;
use crate::*;

/// The reviews and jobs a person works in beside the model: they read the selection or the
/// view, and hold typed values, results and running jobs. Their windows by id.
const REVIEWS: [&str; 7] = [
    CAM,
    FEA,
    THERMAL,
    PDM,
    PRESENTATION,
    MESH_PROGRESS,
    MESH_REVIEW,
];
/// The window that says which file is read or written.
pub(crate) const FILE_ACTIVITY: &str = "file-activity";
pub(crate) const CAM: &str = "cam-review-export";
pub(crate) const FEA: &str = "static-fea-review";
pub(crate) const THERMAL: &str = "steady-thermal-review";
pub(crate) const PDM: &str = "local-pdm-review";
pub(crate) const PRESENTATION: &str = "presentation-image";
pub(crate) const MESH_PROGRESS: &str = "mesh-conversion-progress";
pub(crate) const MESH_REVIEW: &str = "mesh-conversion-review";

fn window_under_pointer(context: &egui::Context) -> Option<egui::Id> {
    let pointer = context.input(|input| input.pointer.latest_pos())?;
    Some(context.layer_id_at(pointer)?.id)
}

/// Whether this Esc took the keyboard from a field of a window, as egui does before the
/// shortcuts are read: it was meant for the field.
fn left_a_window_field(context: &egui::Context) -> bool {
    let fields = context.viewport(|viewport| {
        let widgets = &viewport.prev_pass.widgets;
        let windows = widgets
            .layers()
            .filter(|(layer, _)| layer.order == egui::Order::Middle);
        windows
            .flat_map(|(_, widgets)| widgets.iter().map(|widget| widget.id))
            .collect::<Vec<_>>()
    });
    context.memory(|memory| {
        fields
            .iter()
            .any(|field| memory.had_focus_last_frame(*field))
    })
}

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

    /// Whether a dialog with fields is open. A linetype is given to lines picked on the
    /// canvas while its dialog stays open, so that one does not count.
    pub(crate) fn dialog_open(&self) -> bool {
        (self.modal.is_some() && !matches!(self.modal, Some(Modal::Linetype(_))))
            || self.live.plugin_menu.asks()
    }

    /// Whether a menu, a list or a question that waits for its answer lies over everything.
    fn menu_or_question_open(&self, context: &egui::Context) -> bool {
        let modal = context.memory(|memory| memory.top_modal_layer());
        // egui names the modal of the last frame, and the file it told of may be done since.
        let done = |modal: egui::LayerId| {
            modal.id == egui::Id::new(FILE_ACTIVITY) && self.file_activity_label().is_none()
        };
        egui::Popup::is_any_open(context) || modal.is_some_and(|modal| !done(modal))
    }

    /// Whether plain keys belong to what lies over the model: an open menu, a dialog wherever
    /// its focus is, or a review under the pointer. A letter typed there must not start a tool
    /// behind it.
    pub(crate) fn dialog_takes_keys(&self, context: &egui::Context) -> bool {
        self.dialog_open()
            || self.menu_or_question_open(context)
            || window_under_pointer(context)
                .is_some_and(|window| REVIEWS.iter().any(|review| window == egui::Id::new(review)))
    }

    /// Esc for what lies over the model: it closes the topmost of an open menu, a dialog
    /// and a window under the pointer, as its own Cancel does. False when there is none, so
    /// that Esc goes on to the tool and the selection.
    pub(crate) fn escape_closes_dialog(&mut self, context: &egui::Context) -> bool {
        // egui closes its menus, lists and modal windows by the same key press.
        if self.menu_or_question_open(context) {
            return true;
        }
        if !self.command_search.query.is_empty() {
            self.command_search.query.clear();
            return true;
        }
        if self.escape_part_search(context) {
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
        // Work windows beside the model wait: the status line says that Esc stops the edit.
        self.live.plugin_menu.close()
            || (!self.confirmation_running()
                && (left_a_window_field(context) || self.close_window_under_pointer(context)))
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
        false
    }

    /// Closes the review `window` and stops its job, as its Cancel does.
    fn cancel_review(&mut self, window: egui::Id) -> bool {
        let over = |review: &str| window == egui::Id::new(review);
        let closed = if over(CAM) {
            self.reviews.cam_export_dialog.take().is_some()
        } else if over(FEA) {
            self.reviews.fea_review_dialog.take().is_some()
        } else if over(THERMAL) {
            self.reviews.thermal_review_dialog.take().is_some()
        } else if over(PDM) {
            self.cancel_pdm_job();
            self.reviews.pdm_review_dialog.take().is_some()
        } else if over(PRESENTATION) {
            self.file.activity.presentation_dialog.take().is_some()
        } else if (over(MESH_PROGRESS) || over(MESH_REVIEW)) && self.mesh_conversion_waits() {
            self.cancel_mesh_conversion();
            true
        } else {
            false
        };
        if closed {
            self.digest = self.catalog.text("digest-cancelled");
        }
        closed
    }

    /// Closes the window kept open beside the model that the pointer is over; over the model
    /// Esc is the model's. A view being dragged on a sheet is dropped first.
    fn close_window_under_pointer(&mut self, context: &egui::Context) -> bool {
        let Some(under) = window_under_pointer(context) else {
            return false;
        };
        let over = |title: &str| under == egui::Id::new(self.catalog.text(title));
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
            self.cancel_review(under)
        }
    }
}

/// The text field of a dialog, under its `label`. The `first` field of a dialog just opened
/// takes the keyboard with its text selected, so a name is typed without a click; the text is
/// selected also when Tab goes to the field. Returns whether Enter was pressed in it; unless
/// that `closes` the dialog, the field keeps the keyboard.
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
    let opened = first && !ui.memory(|memory| memory.areas().visible_last_frame(&layer));
    let clicked = ui.input(|input| input.pointer.any_down() || input.pointer.any_released());
    if opened || (response.gained_focus() && !clicked) {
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
