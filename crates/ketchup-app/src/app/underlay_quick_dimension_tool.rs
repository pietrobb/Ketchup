//! The Quick dimension tool on a drawing (Peťo 2026-12-08, bod 9), as AutoCAD's QDIM: taken
//! up with objects of a drawing picked, one click where the dimension line goes draws a
//! chain of dimensions of their corners, ends and centres along X (the click above or below
//! them) or Y (beside them), on the layer drawn into, in the style of the Dimension style
//! window, all as one Undo step; then Select is back.

use crate::app::underlay_draw::UnderlayDrawTarget;
use crate::app::underlay_edit::{FindRegions, UnderlayEditError};
use crate::*;
use ketchup_model::underlay::UnderlayId;
use ketchup_model::underlay::dimension::LinearDimension;
use ketchup_model::underlay::object_query::ObjectIndex;
use ketchup_model::underlay::quick_dimension::{
    dimensioned_points, plan_underlay_dimensions, quick_dimensions,
};

impl KetchupApp {
    /// The drawing of the objects picked and the points a quick dimension measures of
    /// them, in the millimetres of its lines; none while they give fewer than two.
    pub(crate) fn quick_dimension_points(&self) -> Option<(UnderlayId, Vec<[f64; 2]>)> {
        let (id, picked) = self.picked_underlay_objects()?;
        let snapshot = self.document.current();
        let underlay = snapshot.underlay(id)?;
        let lines = self.cached_underlay_lines(underlay)?;
        let index = ObjectIndex::with_tree(&lines, self.cached_object_tree(underlay, &lines));
        let points: Vec<[f64; 2]> = (picked.iter())
            .flat_map(|object| dimensioned_points(&index, &lines, &underlay.edits, *object))
            .collect();
        (points.len() >= 2).then_some((id, points))
    }

    /// The Quick dimension tool taken up: it measures the objects picked, drawing into
    /// their drawing; with none that give two points it says so and Select stays.
    pub(crate) fn begin_underlay_quick_dimension(&mut self) {
        let Some(points) = self.quick_dimension_points() else {
            self.active_tool = ActiveTool::Select;
            self.status_key = "status-ready";
            self.digest = self.catalog.text("digest-underlay-quick-dimension-none");
            return;
        };
        if self.underlay_draw_target().is_none() && !self.start_underlay_draw() {
            self.active_tool = ActiveTool::Select;
            self.status_key = "status-ready";
            return;
        }
        self.gesture.underlay_quick_points = Some(points);
        self.status_key = "status-underlay-quick-dimension-line";
    }

    /// The click of the Quick dimension tool at `pointer`: where the line of the chain goes.
    pub(crate) fn click_underlay_quick_dimension(&mut self, pointer: Pos2, rect: Rect) {
        if let Some(point) = self.viewport_point_at_screen(pointer, rect, 0.0) {
            self.click_underlay_quick_dimension_at(point);
        }
    }

    /// Draws the chain of dimensions of the points measured with its line through `point`
    /// of the document.
    pub(crate) fn click_underlay_quick_dimension_at(&mut self, point: Vec3) -> bool {
        let Some((target, chain)) = self.underlay_quick_chain_through(point) else {
            self.digest = self.catalog.text("digest-underlay-quick-dimension-none");
            return false;
        };
        self.draw_underlay_quick_chain(target.underlay, target.layer, chain)
    }

    /// The chain the points measured give with its line through `point`, in the drawing
    /// drawn into; none when they are of another drawing or give no dimension.
    pub(crate) fn underlay_quick_chain_through(
        &self,
        point: Vec3,
    ) -> Option<(UnderlayDrawTarget, Vec<LinearDimension>)> {
        let target = self.underlay_draw_target()?;
        let (underlay, points) = self.gesture.underlay_quick_points.as_ref()?;
        if *underlay != target.underlay {
            return None;
        }
        let snapshot = self.document.current();
        let found = snapshot.underlay(target.underlay)?;
        let style = self.new_dimension_style(found, false);
        let chain = quick_dimensions(points, found.to_local([point.x, point.y]), style);
        (!chain.is_empty()).then_some((target, chain))
    }

    fn draw_underlay_quick_chain(
        &mut self,
        underlay: UnderlayId,
        layer: String,
        chain: Vec<LinearDimension>,
    ) -> bool {
        let values = chain
            .iter()
            .map(LinearDimension::text)
            .collect::<Vec<_>>()
            .join(" + ");
        let drawn = {
            let (layer, chain) = (layer.clone(), chain.clone());
            self.edit_underlay_drawing(underlay, FindRegions::OffUiThread, move |snapshot, _| {
                plan_underlay_dimensions(snapshot, underlay, &layer, chain)
            })
        };
        match drawn {
            Err(UnderlayEditError::FindingRegions(batch)) => {
                self.await_followed_regions(batch, move |app| {
                    app.draw_underlay_quick_chain(underlay, layer, chain);
                });
                true
            }
            Ok(changes) => {
                let count = chain.len().to_string();
                self.gesture.underlay_dimension_chain = chain
                    .last()
                    .and_then(|last| self.chain_from(underlay, last));
                self.gesture.underlay_quick_points = None;
                self.dispatch_command(AppCommand::Select);
                let note = self.hidden_layer_note(underlay, &layer);
                self.digest = self.catalog.format(
                    "digest-underlay-quick-dimension-drawn",
                    &BTreeMap::from([("count", count), ("values", values), ("layer", layer)]),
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

    /// The chain the click at `pointer` would draw, in green.
    pub(crate) fn paint_underlay_quick_dimension_preview(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        pointer: Pos2,
    ) {
        let Some(cursor) = self.viewport_point_at_screen(pointer, rect, 0.0) else {
            return;
        };
        if let Some((target, chain)) = self.underlay_quick_chain_through(cursor) {
            let painter = painter.with_clip_rect(rect);
            for dimension in &chain {
                self.paint_dimension_drawing(&painter, rect, target.underlay, &dimension.drawing());
            }
        }
    }
}
