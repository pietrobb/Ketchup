//! Lineweights shown (Peťo 2026-12-08, bod 6): with the HRÚBKY (LWT) button of the status
//! bar on, each line of a drawing is drawn as wide as its weight, so 0.13 mm is told from
//! 0.18 mm; off, in whole pixels, thin lines all one pixel. The choice is kept for the
//! next start beside the color scheme.

use crate::*;

impl KetchupApp {
    /// Whether the lines of drawings are drawn as wide as their real weights.
    #[must_use]
    pub const fn lineweights(&self) -> bool {
        self.window.lineweights
    }

    /// Draws the lines of drawings as wide as their real weights, or in whole pixels; kept
    /// for the next start.
    pub fn set_lineweights(&mut self, on: bool) {
        self.window.lineweights = on;
        self.digest = self.catalog.text(if on {
            "digest-lineweights-on"
        } else {
            "digest-lineweights-off"
        });
        self.remember_display_settings();
    }

    /// The HRÚBKY button of the status bar: lit while real weights are shown, a click turns
    /// it over.
    pub(crate) fn lineweights_button(&mut self, ui: &mut egui::Ui) {
        let label = self.catalog.text("status-lineweights");
        let button = ui.selectable_label(
            self.window.lineweights,
            egui::RichText::new(label).monospace().size(10.5),
        );
        if button
            .on_hover_text(self.catalog.text("command-lineweights"))
            .clicked()
        {
            self.set_lineweights(!self.window.lineweights);
        }
    }
}
