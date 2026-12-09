//! The display switches and camera commands at the foot of the viewport's
//! context menu.

use crate::*;

impl KetchupApp {
    /// Rows of display switches, then the camera commands.
    pub(super) fn context_menu_display_rows(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            self.menu_command(ui, AppCommand::View(ViewFlag::Grid));
            self.menu_command(ui, AppCommand::View(ViewFlag::Axes));
            self.menu_command(ui, AppCommand::View(ViewFlag::WhiteBackground));
            self.menu_command(ui, AppCommand::View(ViewFlag::Shadows));
            self.menu_command(ui, AppCommand::View(ViewFlag::Fog));
        });
        ui.horizontal(|ui| {
            self.menu_command(ui, AppCommand::View(ViewFlag::HiddenObjects));
            self.menu_command(ui, AppCommand::View(ViewFlag::Xray));
            self.menu_command(ui, AppCommand::ViewShaded);
            self.menu_command(ui, AppCommand::View(ViewFlag::Wireframe));
            self.menu_command(ui, AppCommand::View(ViewFlag::Monochrome));
            self.menu_command(ui, AppCommand::View(ViewFlag::HiddenLine));
            self.menu_command(ui, AppCommand::View(ViewFlag::Edges));
            self.menu_command(ui, AppCommand::View(ViewFlag::Profiles));
            self.menu_command(ui, AppCommand::View(ViewFlag::DepthCue));
        });
        ui.horizontal(|ui| {
            self.menu_command(ui, AppCommand::View(ViewFlag::FadeDistantEdges));
            self.menu_command(ui, AppCommand::View(ViewFlag::HighContrastEdges));
            self.menu_command(ui, AppCommand::View(ViewFlag::SelectionHalo));
        });
        ui.horizontal(|ui| {
            self.menu_command(ui, AppCommand::View(ViewFlag::Endpoints));
            self.menu_command(ui, AppCommand::View(ViewFlag::Midpoints));
            self.menu_command(ui, AppCommand::View(ViewFlag::Extensions));
            self.menu_command(ui, AppCommand::View(ViewFlag::Jitter));
            self.menu_command(ui, AppCommand::View(ViewFlag::Dashes));
            self.menu_command(ui, AppCommand::View(ViewFlag::ColorByAxis));
            self.menu_command(ui, AppCommand::View(ViewFlag::Halos));
            self.menu_command(ui, AppCommand::PreviousView);
            self.menu_command(ui, AppCommand::HomeView);
        });
        self.menu_command(ui, AppCommand::ZoomFit);
        self.menu_command(ui, AppCommand::ZoomSelection);
        self.menu_command(ui, AppCommand::CenterSelection);
        self.menu_command(ui, AppCommand::ZoomWindow);
        self.menu_command(ui, AppCommand::ZoomIn);
        self.menu_command(ui, AppCommand::ZoomOut);
        self.menu_command(ui, AppCommand::ViewProjection);
    }
}
