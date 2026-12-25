//! Arrow keys pin a direction to a coloured axis: → red X, ← green Y, ↑ blue Z,
//! ↓ or the held arrow again frees it. For the Line tool the line follows the
//! axis; for the Measure tool the second point does, through the first, so the
//! reading is the distance along that axis alone, to a snapped point too. The
//! measured line takes the axis colour and names the axis.

use crate::*;

/// The colour of what runs along an axis, a line as well as its name.
pub(crate) const fn axis_color(axis: Axis) -> Color32 {
    match axis {
        Axis::X => Color32::from_rgb(230, 80, 80),
        Axis::Y => Color32::from_rgb(80, 205, 120),
        Axis::Z => Color32::from_rgb(80, 145, 255),
    }
}

const MEASURE_COLOR: Color32 = Color32::from_rgb(120, 205, 255);

impl KetchupApp {
    pub(crate) fn set_line_axis_lock(&mut self, axis: Option<Axis>) {
        // The direction chosen is that of the next line, and so is the length typed.
        self.end_transform_correction();
        self.gesture.sketch.axis_lock = axis;
        self.digest = self.catalog.format(
            "digest-line-axis-locked",
            &BTreeMap::from([(
                "axis",
                self.catalog
                    .text(axis.map_or("axis-name-plane", axis_name_key)),
            )]),
        );
    }

    pub(crate) fn set_measure_axis_lock(&mut self, axis: Option<Axis>) {
        self.gesture.measure.axis_lock = axis;
        self.digest = match axis {
            Some(axis) => self.catalog.format(
                "digest-measure-axis-locked",
                &BTreeMap::from([("axis", self.catalog.text(axis_name_key(axis)))]),
            ),
            None => self.catalog.text("digest-measure-axis-free"),
        };
    }

    /// The axis the Measure tool pins its second point to, if any.
    #[must_use]
    pub const fn measure_axis_lock(&self) -> Option<Axis> {
        self.gesture.measure.axis_lock
    }

    /// The point a click at `pointer` measures to: a snap, else for the Measure tool the
    /// surface there and for the others the point on the plane at `plane_z`, else the other
    /// one.
    pub fn measurement_point_at_screen(
        &self,
        pointer: Pos2,
        rect: Rect,
        plane_z: f64,
    ) -> Option<Vec3> {
        let snap = self.scene_snap_at_screen(pointer, rect, 8.0, None);
        if self.active_tool != ActiveTool::Measure {
            return (snap.map(|snap| snap.position_mm))
                .or_else(|| self.viewport_point_at_screen(pointer, rect, plane_z))
                .or_else(|| self.surface_point_at_screen(pointer, rect));
        }
        let start = self.measure_anchor();
        let surface = || self.face_hit_at_screen(pointer, rect);
        if let Some(way) = self.locked_way() {
            // A face square to the way, pointed at beside it or where it meets the way,
            // counts as a snap.
            let square = || {
                surface()
                    .filter(|hit| {
                        dot(hit.normal, way.unit).abs() >= 1.0 - APPROXIMATION
                            && way.travel(hit.point).abs() > limits::MIN_LENGTH_MM
                            && self.gives_level(pointer, rect, way, hit.point)
                    })
                    .map(|hit| hit.point)
            };
            let marked = snap.map(|snap| snap.position_mm).or_else(square);
            return self.on_locked_way(way, marked, pointer, rect);
        }
        let point = self
            .snapped_or_on_way(snap, start, pointer, rect)
            .or_else(|| surface().map(|hit| hit.point))
            .or_else(|| {
                let through = start.unwrap_or(Vec3::ZERO);
                let upright = flat_face::frame_through(self.plane_facing_view()?, through);
                self.origin_snap_at_screen(pointer, rect, plane_z)
                    .or_else(|| self.screen_to_workplane(pointer, rect, upright))
            })
            .or_else(|| self.viewport_point_at_screen(pointer, rect, plane_z))
            .or_else(|| self.surface_point_at_screen(pointer, rect))?;
        Some(match start {
            Some(start) if self.goes_straight() => start + ortho::square(point - start),
            _ => point,
        })
    }

    /// The measured segment with its length; in the colour of the axis it runs along, the
    /// axis named before the length.
    pub(crate) fn paint_measure_span(&self, painter: &egui::Painter, rect: Rect) {
        let Some((start, end)) = self.measure_span() else {
            return;
        };
        let color = self.paint_named_line(painter, rect, [start, end], MEASURE_COLOR);
        for point in [start, end] {
            painter.circle_filled(self.project(point, rect), 3.5, color);
        }
    }
}
