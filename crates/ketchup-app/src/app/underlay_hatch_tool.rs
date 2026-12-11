//! Tools > Hatch into drawing (Peťo 2026-12-08, bod 11): a click inside a closed area of
//! the drawing being drawn into hatches it, holes and all, on the layer drawn on, in the
//! pattern, scale and angle last applied on a Hatch card (ANSI31 until one is), one Undo
//! step.

use super::underlay_draw::UnderlayDrawTarget;
use super::underlay_edit::{FindRegions, UnderlayEditError};
use super::underlay_hatch_card::HatchStyle;
use crate::live_bridge::underlay_program::underlay_area_outline;
use crate::*;
use ketchup_model::underlay::hatch_pattern::standard_patterns;
use ketchup_model::underlay::rehatch::{Hatch, plan_underlay_hatch_drawing};

impl KetchupApp {
    /// The Hatch tool taken up: it hatches the drawing being drawn into, or starts drawing
    /// into the selected one, and has its closed areas found off the UI thread meanwhile.
    pub(crate) fn begin_underlay_hatch(&mut self) {
        if self.underlay_draw_target().is_none() && !self.start_underlay_draw() {
            self.active_tool = ActiveTool::Select;
            self.status_key = "status-ready";
            return;
        }
        self.search_underlay_regions_ahead();
        self.status_key = "status-underlay-hatch";
    }

    /// What the Hatch tool draws in now.
    pub(crate) fn underlay_hatch_style(&self) -> HatchStyle {
        self.window
            .styles
            .hatch_style
            .clone()
            .unwrap_or_else(|| HatchStyle {
                pattern: standard_patterns().into_iter().next(),
                scale: 1.0,
                angle_deg: 0.0,
            })
    }

    /// A click of the Hatch tool at `pointer`.
    pub(crate) fn click_underlay_hatch_at(&mut self, pointer: Pos2, rect: Rect) {
        let Some(target) = self.underlay_draw_target() else {
            return;
        };
        let height = (self.document.current().underlay(target.underlay))
            .and_then(|underlay| underlay.plan_height());
        if let Some(point) = height.and_then(|height| self.screen_to_plane(pointer, rect, height)) {
            let missed = !self.click_underlay_hatch([point.x, point.y])
                && self.digest == self.catalog.text("digest-underlay-hatch-no-area");
            // Peťo 2026-12-11, bod 11: a shape drawn in the model is not an area of the drawing.
            if missed && self.pick_result_at_screen(pointer, rect, 4.0).is_some() {
                self.digest = self.catalog.text("digest-underlay-hatch-model-shape");
            }
        }
    }

    /// Hatches the closed area of the drawing drawn into around the document point
    /// `point_mm`; says what was drawn or why not.
    pub(crate) fn click_underlay_hatch(&mut self, point_mm: [f64; 2]) -> bool {
        let Some(target) = self.underlay_draw_target() else {
            return false;
        };
        if !self.underlay_regions_ready() {
            self.digest = self.catalog.text("digest-underlay-hatch-searching");
            return false;
        }
        let outline = match underlay_area_outline(self, target.underlay, Some(point_mm), None) {
            Ok(Some((outline, holes, _))) => std::iter::once(outline).chain(holes),
            Ok(None) => {
                self.digest = self.catalog.text("digest-underlay-hatch-no-area");
                return false;
            }
            Err(code) => {
                let refusal = super::underlay_extrude::AreaRefusal::taken(code);
                self.digest = self.catalog.format(
                    "digest-underlay-edit-failed",
                    &BTreeMap::from([("reason", refusal.to_string())]),
                );
                return false;
            }
        };
        let snapshot = self.document.current();
        let Some(underlay) = snapshot.underlay(target.underlay) else {
            return false;
        };
        let rings_mm = outline
            .map(|ring| ring.into_iter().map(|p| underlay.to_local(p)).collect())
            .collect();
        let style = self.underlay_hatch_style();
        let hatch = Hatch {
            rings_mm,
            pattern: style.pattern,
            scale: style.scale,
            angle_deg: style.angle_deg,
            origin_mm: [0.0; 2],
        };
        self.draw_underlay_hatch(target, hatch)
    }

    fn draw_underlay_hatch(&mut self, target: UnderlayDrawTarget, hatch: Hatch) -> bool {
        let given = hatch.clone();
        let layer = target.layer.clone();
        let result = self.edit_underlay_drawing(
            target.underlay,
            FindRegions::OffUiThread,
            |snapshot, lines| {
                plan_underlay_hatch_drawing(snapshot, target.underlay, lines, &layer, given)
            },
        );
        match result {
            Err(UnderlayEditError::FindingRegions(batch)) => {
                self.await_followed_regions(batch, move |app| {
                    app.draw_underlay_hatch(target, hatch);
                });
                true
            }
            Ok(changes) => {
                self.digest = self.catalog.format(
                    "digest-underlay-drawn",
                    &BTreeMap::from([
                        ("kind", "HATCH".to_owned()),
                        ("layer", target.layer.clone()),
                    ]),
                ) + &self.followed_note(&changes);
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
