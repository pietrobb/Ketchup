//! The line being drawn, measured or moved along, in the colour of the axis it runs exactly
//! along, with the name of the axis and its length.
use super::directions::Way;
use super::measure_axis::axis_color;
use crate::*;

/// The dashes of the guide from a point to where it falls on the way, in points.
const GUIDE_DASH: f32 = 5.0;
const GUIDE_GAP: f32 = 4.0;

/// The colour of a line that runs along an axis or another way, and what it runs along.
pub(crate) struct LineLook {
    pub(crate) color: Color32,
    pub(crate) name: String,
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
            .find(|axis| Way::along(start, *axis).runs_through(end))?;
        Some(LineLook {
            color: axis_color(axis),
            name: self.catalog.text(axis_name_key(axis)),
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

    /// Beside a locked way with a point marked, the dashed line from the point to where it
    /// falls on the way.
    pub(crate) fn paint_level_guide(&self, painter: &egui::Painter, rect: Rect) {
        let (Some(way), Some(point)) = (self.locked_way(), self.marked_point()) else {
            return;
        };
        let foot = way.foot(point);
        let ends = [point, foot].map(|end| self.project(end, rect));
        if ends[0].distance(ends[1]) < 1.0 {
            return;
        }
        let color = self
            .line_look(way.start, foot)
            .map_or(Color32::WHITE, |look| look.color);
        painter.extend(egui::Shape::dashed_line(
            &ends,
            Stroke::new(1.0_f32, color),
            GUIDE_DASH,
            GUIDE_GAP,
        ));
    }
}
