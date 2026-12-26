//! The viewport's right-click menu, the display switches it shares with the View menu, and
//! the column every menu is drawn in.

use crate::*;

/// The display switches, in the order the menus list them.
const DISPLAY: [AppCommand; 26] = [
    AppCommand::View(ViewFlag::Grid),
    AppCommand::View(ViewFlag::Axes),
    AppCommand::View(ViewFlag::Guides),
    AppCommand::View(ViewFlag::WhiteBackground),
    AppCommand::View(ViewFlag::Shadows),
    AppCommand::View(ViewFlag::Fog),
    AppCommand::View(ViewFlag::HiddenObjects),
    AppCommand::View(ViewFlag::Xray),
    AppCommand::ViewShaded,
    AppCommand::View(ViewFlag::Wireframe),
    AppCommand::View(ViewFlag::Monochrome),
    AppCommand::View(ViewFlag::HiddenLine),
    AppCommand::View(ViewFlag::Edges),
    AppCommand::View(ViewFlag::Profiles),
    AppCommand::View(ViewFlag::DepthCue),
    AppCommand::View(ViewFlag::FadeDistantEdges),
    AppCommand::View(ViewFlag::HighContrastEdges),
    AppCommand::View(ViewFlag::SelectionHalo),
    AppCommand::View(ViewFlag::Endpoints),
    AppCommand::View(ViewFlag::Midpoints),
    AppCommand::View(ViewFlag::Extensions),
    AppCommand::View(ViewFlag::Jitter),
    AppCommand::View(ViewFlag::Dashes),
    AppCommand::View(ViewFlag::ColorByAxis),
    AppCommand::View(ViewFlag::Halos),
    AppCommand::View(ViewFlag::DraftAnalysis),
];

/// The items of a menu that starts below `top`, in a column that scrolls when it is longer
/// than the window is there, so its last item can be reached on a low screen.
fn menu_column<R>(ui: &mut egui::Ui, top: f32, items: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let frame = egui::Frame::menu(ui.style()).total_margin().sum().y;
    let height = ui.ctx().screen_rect().bottom() - top - frame - 2.0 * MENU_GAP;
    let height = height.max(ui.spacing().interact_size.y);
    egui::ScrollArea::vertical()
        .max_height(height)
        // A popup offers the height it had before, at first a part of the window.
        .min_scrolled_height(height)
        .show(ui, items)
        .inner
}

/// What stays free above and below the longest menu.
const MENU_GAP: f32 = 4.0;

/// A menu of the menu bar.
pub(crate) fn bar_menu<R>(
    ui: &mut egui::Ui,
    title: String,
    items: impl FnOnce(&mut egui::Ui) -> R,
) {
    let button = ui.button(title);
    egui::Popup::menu(&button).show(|ui| menu_column(ui, button.rect.bottom(), items));
}

/// A menu inside another one.
pub(crate) fn submenu<R>(ui: &mut egui::Ui, title: String, items: impl FnOnce(&mut egui::Ui) -> R) {
    ui.menu_button(title, |ui| menu_column(ui, 0.0, items));
}

impl KetchupApp {
    /// The switches of what the view shows; the ones that are on are marked.
    pub(super) fn display_submenu(&mut self, ui: &mut egui::Ui) {
        submenu(ui, self.catalog.text("menu-display"), |ui| {
            for command in DISPLAY {
                self.menu_command(ui, command);
            }
        });
    }

    /// The viewport's right-click menu.
    ///
    /// Ordered the way SketchUp orders it: what the click landed on, then the
    /// edits that apply to it, then the commands that only move the camera.
    /// A right-click first selects whatever is under the pointer, so the menu
    /// always acts on the thing the user pointed at.
    pub(super) fn show_viewport_context_menu(&mut self, ui: &mut egui::Ui) {
        menu_column(ui, 0.0, |ui| self.viewport_context_menu_rows(ui));
    }

    fn viewport_context_menu_rows(&mut self, ui: &mut egui::Ui) {
        if self.selection_count() > 0 {
            ui.label(
                egui::RichText::new(self.catalog.format(
                    "status-selected",
                    &BTreeMap::from([("count", self.selection_count().to_string())]),
                ))
                .color(self.palette().faint)
                .size(SHELL_SMALL_SIZE),
            );
            ui.separator();
            if ui.button(self.catalog.text("context-edit")).clicked() {
                self.edit_selected_object();
                ui.close();
            }
            self.menu_command(ui, AppCommand::Delete);
            self.menu_command(ui, AppCommand::Hide);
            self.menu_command(ui, AppCommand::HideOthers);
            ui.separator();
            self.menu_command(ui, AppCommand::Fillet);
            self.menu_command(ui, AppCommand::Chamfer);
            ui.separator();
            self.menu_command_as(ui, AppCommand::Group, "context-create-group");
            self.menu_command(ui, AppCommand::Ungroup);
            self.menu_command(ui, AppCommand::MakeComponent);
            self.menu_command(ui, AppCommand::MakeUnique);
            self.menu_command(ui, AppCommand::ReplaceComponent);
            self.menu_command(ui, AppCommand::SelectAllInstances);
            self.menu_command(ui, AppCommand::AssignTag);
            self.menu_command(ui, AppCommand::AlignOccurrences);
            self.menu_command(ui, AppCommand::DistributeOccurrences);
            self.menu_command(ui, AppCommand::LinearPattern);
            self.menu_command(ui, AppCommand::RectangularPattern);
            self.menu_command(ui, AppCommand::CircularPattern);
            self.menu_command(ui, AppCommand::GroundOccurrence);
            self.menu_command(ui, AppCommand::UngroundOccurrence);
            ui.separator();
            self.menu_command(ui, AppCommand::Copy);
            self.menu_command(ui, AppCommand::Cut);
            self.menu_command(ui, AppCommand::Duplicate);
        }
        self.annotation_menu_rows(ui);
        self.menu_command(ui, AppCommand::Paste);
        self.menu_command(ui, AppCommand::SelectAll);
        self.menu_command(ui, AppCommand::InvertSelection);
        self.menu_command(ui, AppCommand::Deselect);
        self.menu_command(ui, AppCommand::Unhide);
        self.menu_command(ui, AppCommand::UnhideAll);
        if self.edit_context_depth() > 0 {
            ui.separator();
            if ui
                .button(self.catalog.text("context-close-context"))
                .clicked()
            {
                self.exit_edit_context();
                ui.close();
            }
        }
        self.context_menu_object_rows(ui);
        self.display_submenu(ui);
        for command in [
            AppCommand::PreviousView,
            AppCommand::HomeView,
            AppCommand::ZoomFit,
            AppCommand::ZoomSelection,
            AppCommand::CenterSelection,
            AppCommand::ZoomWindow,
            AppCommand::ZoomIn,
            AppCommand::ZoomOut,
            AppCommand::ViewProjection,
        ] {
            self.menu_command(ui, command);
        }
    }
}
