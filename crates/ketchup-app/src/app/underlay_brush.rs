//! The brush (Štetec, Peťo 2026-12-08, bod 16): the right-click menu's Match properties
//! takes the object picked in a drawing (the first of a group) as the source; each object
//! clicked after, with its group, or those a selection window catches, take its layer,
//! color, linetype and lineweight, one Undo step each. A right click, Esc or a click
//! beside the drawing ends it. Started with nothing picked, it first takes the object
//! clicked next as the source.

use super::underlay_edit::{FindRegions, UnderlayEditError};
use crate::*;
use ketchup_model::underlay::UnderlayId;
use ketchup_model::underlay::matching::plan_underlay_match;

impl KetchupApp {
    /// Takes the object picked in a drawing as the brush's source.
    pub(crate) fn start_underlay_brush(&mut self) -> bool {
        let Some((_, picked)) = self.picked_underlay_objects() else {
            return false;
        };
        self.selection.set_underlay_brush(picked.first().copied());
        self.digest = self.catalog.text("digest-brush-started");
        true
    }

    /// The brush button and command: ends the brush when it is on, else starts it; with
    /// nothing picked, the next object clicked becomes its source (Peťo #16414 k44413).
    pub(crate) fn toggle_underlay_brush(&mut self) {
        if !self.end_underlay_brush() && !self.start_underlay_brush() {
            self.gesture.brush_awaits_source = true;
            self.digest = self.catalog.text("digest-brush-pick-source");
        }
    }

    /// Ends the brush, or the wait for its source; `false` when neither was on.
    pub(crate) fn end_underlay_brush(&mut self) -> bool {
        let awaited = std::mem::take(&mut self.gesture.brush_awaits_source);
        if self.selection.underlay_brush().is_none() && !awaited {
            return false;
        }
        self.selection.set_underlay_brush(None);
        self.digest = self.catalog.text("digest-brush-ended");
        true
    }

    /// Whether the viewport was right-clicked to pick what is under the pointer: a right
    /// click ends the brush instead, as in AutoCAD, rather than give its properties.
    pub(crate) fn right_click_picks(&mut self, response: &egui::Response) -> bool {
        response.secondary_clicked() && !self.end_underlay_brush()
    }

    /// When the brush is on in `underlay`, gives `objects` and their groups the source's
    /// properties, one Undo step, and answers `true`: they are not picked.
    /// While the brush waits for its source, `objects` are picked and become it.
    pub(crate) fn brush_underlay_objects(&mut self, underlay: UnderlayId, objects: &[u32]) -> bool {
        if std::mem::take(&mut self.gesture.brush_awaits_source) {
            self.pick_underlay_objects(underlay, objects, false);
            self.start_underlay_brush();
            return true;
        }
        if self.selected_underlay() != Some(underlay) {
            return false;
        }
        let Some(source) = self.selection.underlay_brush() else {
            return false;
        };
        let targets = self.with_underlay_groups(underlay, objects);
        let known = self.offered_hatch_patterns();
        let brushed = self.edit_underlay_drawing(underlay, FindRegions::OffUiThread, |s, lines| {
            plan_underlay_match(s, underlay, lines, source, &targets, &known)
        });
        match brushed {
            Err(UnderlayEditError::FindingRegions(batch)) => {
                let objects = objects.to_vec();
                self.await_followed_regions(batch, move |app| {
                    app.brush_underlay_objects(underlay, &objects);
                });
            }
            Ok(_) => {
                let count = targets.iter().filter(|target| **target != source).count();
                self.digest = self.catalog.format(
                    "digest-brush-applied",
                    &BTreeMap::from([("count", count.to_string())]),
                );
            }
            Err(error) => {
                self.digest = self.catalog.format(
                    "digest-underlay-edit-failed",
                    &BTreeMap::from([("reason", error.to_string())]),
                );
            }
        }
        true
    }
}
