//! The Elevation mark tool on a drawing (Peťo 2026-12-08, bod 9): a click on a point of
//! the ±0,000 level of a section or elevation, then a click on each level to mark draws its
//! triangle there with its height over ±0,000 in metres, `+3,150` or `-0,450`, on the layer
//! drawn into, in the style of the Dimension style window, one Undo step each.

use crate::app::underlay_draw::UnderlayDrawTarget;
use crate::app::underlay_edit::{FindRegions, UnderlayEditError};
use crate::gesture::ElevationDatum;
use crate::*;
use ketchup_model::underlay::UnderlayId;
use ketchup_model::underlay::elevation_mark::{ElevationMark, plan_underlay_elevation_mark};

impl KetchupApp {
    /// One click of the Elevation mark tool at `pointer`: the first gives the ±0,000
    /// level, each next one draws the mark of the level it is on.
    pub(crate) fn click_underlay_elevation_mark(&mut self, pointer: Pos2, rect: Rect) {
        let Some(point) = self.viewport_point_at_screen(pointer, rect, 0.0) else {
            return;
        };
        if self.gesture.underlay_elevation_datum.is_none() {
            let Some(target) = self.underlay_draw_target() else {
                return;
            };
            let snapshot = self.document.current();
            let Some(underlay) = snapshot.underlay(target.underlay) else {
                return;
            };
            self.gesture.underlay_elevation_datum = Some(ElevationDatum {
                underlay: target.underlay,
                at: underlay.to_local([point.x, point.y]),
                undo_steps: self.undo_step_count(),
            });
            self.status_key = "status-underlay-elevation-point";
            return;
        }
        if let Some((target, mark)) = self.underlay_elevation_mark_at(point) {
            self.draw_underlay_elevation_mark(target.underlay, target.layer, mark);
        }
    }

    /// The mark of the level through `point` from the ±0,000 level clicked, in the drawing
    /// drawn into; none before that is clicked.
    fn underlay_elevation_mark_at(
        &self,
        point: Vec3,
    ) -> Option<(UnderlayDrawTarget, ElevationMark)> {
        let datum = self.gesture.underlay_elevation_datum?;
        let target = self.underlay_draw_target()?;
        let snapshot = self.document.current();
        let underlay = snapshot.underlay(target.underlay)?;
        let style = self.window.dimension.style(underlay.scale());
        let at = underlay.to_local([point.x, point.y]);
        let mark = ElevationMark::beside(at, datum.at, 0.0, style);
        mark.is_valid().then_some((target, mark))
    }

    fn draw_underlay_elevation_mark(
        &mut self,
        underlay: UnderlayId,
        layer: String,
        mark: ElevationMark,
    ) -> bool {
        let value = mark.text();
        let drawn = {
            let (layer, mark) = (layer.clone(), mark.clone());
            self.edit_underlay_drawing(underlay, FindRegions::OffUiThread, move |snapshot, _| {
                plan_underlay_elevation_mark(snapshot, underlay, &layer, mark)
            })
        };
        match drawn {
            Err(UnderlayEditError::FindingRegions(batch)) => {
                self.await_followed_regions(batch, move |app| {
                    app.draw_underlay_elevation_mark(underlay, layer, mark);
                });
                true
            }
            Ok(changes) => {
                let note = self.hidden_layer_note(underlay, &layer);
                self.digest = self.catalog.format(
                    "digest-underlay-dimension-drawn",
                    &BTreeMap::from([("value", value), ("layer", layer)]),
                ) + &note
                    + &self.followed_note(&changes);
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

    /// Once the ±0,000 level is clicked, the mark the next click at `pointer` would draw,
    /// in green.
    pub(crate) fn paint_underlay_elevation_mark_preview(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        pointer: Pos2,
    ) {
        let Some(cursor) = self.viewport_point_at_screen(pointer, rect, 0.0) else {
            return;
        };
        if let Some((target, mark)) = self.underlay_elevation_mark_at(cursor) {
            let painter = painter.with_clip_rect(rect);
            self.paint_dimension_drawing(&painter, rect, target.underlay, &mark.drawing());
        }
    }
}
