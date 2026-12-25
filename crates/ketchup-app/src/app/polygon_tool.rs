//! The Polygon tool: a regular polygon about a centre, drawn into the model or, when
//! the tools draw into a drawing, into that drawing.

use super::new_outline::ShapeRefusal;
use crate::*;

impl KetchupApp {
    /// What the tool chosen waits for with no shape begun.
    pub(crate) fn first_point_status(&self) -> &'static str {
        match self.active_tool {
            ActiveTool::Line => "status-line-start",
            ActiveTool::Rectangle => "status-sketch-first-point",
            ActiveTool::Circle => "status-circle-center",
            ActiveTool::Arc => "status-arc-start",
            ActiveTool::Polygon => "status-polygon-center",
            ActiveTool::Ellipse => "status-ellipse-center",
            ActiveTool::Spline => "status-spline-start",
            _ => "status-ready",
        }
    }

    /// Starts a sketch tool just chosen: its first-point hint, the Polygon's corner count, and drawing
    /// into the drawing document when that is where it draws. Whether drawing into the
    /// drawing started.
    pub(crate) fn arm_sketch_tool(&mut self, tool: ActiveTool) -> bool {
        self.status_key = self.first_point_status();
        if tool == ActiveTool::Polygon {
            self.value_box.input = self.gesture.sketch.polygon_sides().to_string();
        }
        self.draw_into_drawing_document(tool)
    }

    pub(crate) fn complete_polygon_sketch(&mut self, center: Vec3, corner: Vec3) -> bool {
        let direction = corner - center;
        self.complete_polygon(center, length(direction), direction)
    }

    /// Corners of the polygon about `center` in the drawing plane, the first one
    /// along `direction`.
    pub(crate) fn polygon_corners(
        &self,
        center: Vec3,
        radius_mm: f64,
        direction: Vec3,
    ) -> Vec<[f64; 2]> {
        let local = self.drawing_local_delta(center, center + direction);
        let angle = if length(local) > limits::MIN_LENGTH_MM {
            local.y.atan2(local.x)
        } else {
            0.0
        };
        regular_polygon_points(self.gesture.sketch.polygon_sides(), radius_mm, angle)
    }

    pub(crate) fn complete_polygon(
        &mut self,
        center: Vec3,
        radius_mm: f64,
        direction: Vec3,
    ) -> bool {
        if !radius_mm.is_finite() || radius_mm <= limits::MIN_LENGTH_MM {
            return self.refuse_shape(ShapeRefusal::TooSmall);
        }
        let sides = self.gesture.sketch.polygon_sides();
        let corners = self.polygon_corners(center, radius_mm, direction);
        if let Some(drawn) = self.finish_into_underlay(|app| {
            let corners = (corners.iter())
                .map(|[x, y]| Vec3::new(center.x + x, center.y + y, center.z))
                .collect::<Vec<_>>();
            app.draw_underlay_polygon(&corners)
        }) {
            return drawn;
        }
        let created = self.create_segment_profile_at(
            self.drawing_transform(center),
            polygon_segments(&corners),
            true,
            "model-default-polygon",
            "model-polygon-profile",
        );
        if created {
            self.gesture.sketch.start = None;
            self.gesture.sketch.cursor = None;
            self.value_box.input = format_height(radius_mm);
            self.status_key = "status-polygon-created";
            self.digest = self.catalog.format(
                "digest-exact-polygon",
                &BTreeMap::from([
                    ("sides", sides.to_string()),
                    ("radius", format_height(radius_mm)),
                ]),
            );
        }
        created
    }
}
