//! Lineweight of the objects picked in a drawing (Peťo 2026-12-08, bod 6): the viewport's
//! right-click menu offers ByLayer and Peťo's list, 0.00 to 1.00 mm; a choice gives the
//! lines, arcs, circles and polylines picked that weight, one Undo step. Texts and
//! dimensions keep theirs.

use super::underlay_edit::{FindRegions, UnderlayEditError};
use super::view_context_menu::submenu;
use crate::length_input::DecimalSeparator;
use crate::*;
use ketchup_model::underlay::weights::{BY_LAYER, OFFERED_HMM, plan_underlay_lineweight};

impl KetchupApp {
    /// The rows of the right-click menu for objects picked in a drawing, then a separator
    /// before the display rows.
    pub(super) fn context_menu_object_rows(&mut self, ui: &mut egui::Ui) {
        if self.picked_underlay_objects().is_some() {
            if self.selection.underlay_objects().len() >= 2 {
                self.menu_command_as(ui, AppCommand::Group, "context-create-group");
            }
            submenu(ui, self.catalog.text("context-lineweight"), |ui| {
                for weight in std::iter::once(BY_LAYER).chain(OFFERED_HMM) {
                    if ui.button(self.lineweight_label(weight)).clicked() {
                        self.choice_in_turn(move |app| app.weigh_picked_underlay_objects(weight));
                        ui.close();
                    }
                }
            });
            self.context_menu_linetype_rows(ui);
            if ui.button(self.catalog.text("context-properties")).clicked() {
                self.open_picked_underlay_properties();
                ui.close();
            }
            if ui
                .button(self.catalog.text("context-match-properties"))
                .clicked()
            {
                self.choice_in_turn(Self::start_underlay_brush);
                ui.close();
            }
        }
        ui.separator();
    }

    /// `weight` (group 370) as the menu names it: ByLayer, or millimetres to two decimals
    /// in the user's number format.
    pub(crate) fn lineweight_label(&self, weight: i16) -> String {
        if weight == BY_LAYER {
            return self.catalog.text("lineweight-by-layer");
        }
        let text = format!("{:.2} mm", f64::from(weight) / 100.0);
        match self.window.decimal {
            DecimalSeparator::Comma => text.replace('.', ","),
            DecimalSeparator::Point => text,
        }
    }

    /// Gives the lines picked in a drawing lineweight `weight`, one Undo step; they stay
    /// picked.
    pub(crate) fn weigh_picked_underlay_objects(&mut self, weight: i16) -> bool {
        let Some((underlay, ids)) = self.picked_underlay_objects() else {
            return false;
        };
        let weighed = self.edit_underlay_drawing(underlay, FindRegions::OffUiThread, |s, lines| {
            plan_underlay_lineweight(s, underlay, lines, &ids, weight)
        });
        match weighed {
            Err(UnderlayEditError::FindingRegions(batch)) => {
                self.await_followed_regions(batch, move |app| {
                    app.weigh_picked_underlay_objects(weight);
                });
                true
            }
            Ok(_) => {
                let snapshot = self.document.current();
                let count = snapshot.underlay(underlay).map_or(0, |found| {
                    (ids.iter())
                        .filter(|id| found.edits.weighted_objects.get(id) == Some(&weight))
                        .count()
                });
                self.digest = self.catalog.format(
                    "digest-underlay-lineweight",
                    &BTreeMap::from([
                        ("count", count.to_string()),
                        ("weight", self.lineweight_label(weight)),
                    ]),
                );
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
}
