//! The line being drawn, measured or moved along, in the colour of the axis it runs exactly
//! along, with the name of the axis and its length.
use super::directions::{KnownEdge, Way, WayName};
use super::measure_axis::axis_color;
use crate::*;

/// The dashes of the guide from a point to where it falls on the way, in points.
const GUIDE_DASH: f32 = 5.0;
const GUIDE_GAP: f32 = 4.0;

/// The colour of what runs along an edge or a sloped face, not along an axis.
const WAY_COLOR: Color32 = Color32::from_rgb(190, 130, 255);

/// The colour of a line that runs along an axis or another way, and what it runs along.
pub(crate) struct LineLook {
    pub(crate) color: Color32,
    pub(crate) name: String,
    /// The edge it runs parallel or square to.
    edge: Option<KnownEdge>,
}

impl KetchupApp {
    /// How a line from `start` to `end` shows what it runs exactly along, whatever put it
    /// there; `None` for any other line.
    pub(crate) fn line_look(&self, start: Vec3, end: Vec3) -> Option<LineLook> {
        if length(end - start) <= limits::MIN_LENGTH_MM {
            return None;
        }
        let axis = [Axis::X, Axis::Y, Axis::Z]
            .into_iter()
            .find(|axis| Way::along(start, *axis).runs_through(end))
            .map(WayName::Axis);
        let name = axis.or_else(|| Some(self.way_of_line(start, end)?.name))?;
        Some(LineLook {
            color: match name {
                WayName::Axis(axis) => axis_color(axis),
                WayName::Plane | WayName::Parallel(_) | WayName::Square(_) => WAY_COLOR,
            },
            name: self.catalog.text(name.text_key()),
            edge: name.edge(),
        })
    }

    /// Paints the line in its look, or in `color`, with its name and length at the middle.
    /// Returns the colour.
    pub(crate) fn paint_named_line(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        [start, end]: [Vec3; 2],
        color: Color32,
    ) -> Color32 {
        let look = self.line_look(start, end);
        let color = look.as_ref().map_or(color, |look| look.color);
        if let Some(edge) = look.as_ref().and_then(|look| look.edge)
            && let Some(ends) = self.seen_segment(&self.screen_projector(rect), rect, edge.ends)
        {
            painter.line_segment(ends, Stroke::new(2.0_f32, color));
        }
        let [from, to] = [start, end].map(|point| self.project(point, rect));
        painter.line_segment([from, to], Stroke::new(2.5_f32, color));
        let distance = format_height(length(end - start));
        painter.text(
            from.lerp(to, 0.5) - Vec2::new(0.0, 14.0),
            egui::Align2::CENTER_CENTER,
            match look {
                Some(look) => format!("{} · {distance} mm", look.name),
                None => format!("{distance} mm"),
            },
            egui::FontId::proportional(14.0),
            Color32::WHITE,
        );
        color
    }

    /// The way between the ends of the arc being drawn; until the second one is placed, as
    /// the line there when it runs along something.
    pub(crate) fn paint_chord(&self, painter: &egui::Painter, rect: Rect, from: Vec3, to: Vec3) {
        let color = Color32::from_rgb(160, 160, 170);
        let end = self.gesture.sketch.end;
        if end.is_none() && self.line_look(from, to).is_some() {
            self.paint_named_line(painter, rect, [from, to], color);
            return;
        }
        let ends = [from, end.unwrap_or(to)].map(|point| self.project(point, rect));
        painter.line_segment(ends, Stroke::new(1.0_f32, color));
    }

    /// While a move goes along an axis or a way, the line from the point grabbed.
    pub(crate) fn paint_move_line(&self, painter: &egui::Painter, rect: Rect) {
        let Some((drag, _)) = self.move_session() else {
            return;
        };
        let start = drag.pointer_start_world;
        let ends = [start, start + drag.delta_mm];
        if self.line_look(ends[0], ends[1]).is_some() {
            self.paint_named_line(painter, rect, ends, Color32::WHITE);
        }
    }

    /// The dashed line from a corner beside it to the point it says the place of, and that
    /// point while nothing is drawn from it yet.
    pub(crate) fn paint_level_guide(&self, painter: &egui::Painter, rect: Rect) {
        let Some([corner, point]) = self.corner_and_point() else {
            return;
        };
        let ends = [corner, point].map(|end| self.project(end, rect));
        if ends[0].distance(ends[1]) < 1.0 {
            return;
        }
        let start = self.way_start().unwrap_or(corner);
        let color = (self.line_look(start, point)).map_or(WAY_COLOR, |look| look.color);
        painter.extend(egui::Shape::dashed_line(
            &ends,
            Stroke::new(1.0_f32, color),
            GUIDE_DASH,
            GUIDE_GAP,
        ));
        if self.way_start().or(self.gesture.sketch.start).is_none() {
            painter.circle_filled(ends[1], 3.5, color);
        }
    }
}
