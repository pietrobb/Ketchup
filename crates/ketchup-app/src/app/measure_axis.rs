//! Arrow keys pin a direction to a coloured axis: → red X, ← green Y, ↑ blue Z,
//! ↓ or the held arrow again frees it. For the Line tool the line follows the
//! axis; for the Measure tool the second point does, through the first, so the
//! reading is the distance along that axis alone, to a snapped point too. The
//! measured line takes the axis colour and names the axis. Dragged from an edge or a corner,
//! Measure leaves a guide (`guide_tool`).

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
        // The direction chosen is that of the next measurement.
        self.gesture.measure.placed = None;
        self.digest = match axis {
            Some(axis) => self.catalog.format(
                "digest-measure-axis-locked",
                &BTreeMap::from([("axis", self.catalog.text(axis_name_key(axis)))]),
            ),
            None => self.catalog.text("digest-measure-axis-free"),
        };
    }

    /// The first measured point while a measurement is being taken.
    pub(crate) const fn measure_anchor(&self) -> Option<Vec3> {
        match (self.gesture.measure.start, self.gesture.measure.end) {
            (start, None) => start,
            _ => None,
        }
    }

    /// The measured segment, either finished or following the pointer; while a guide is
    /// drawn from an edge, from the edge square to it.
    pub(crate) fn measure_span(&self) -> Option<(Vec3, Vec3)> {
        let measure = &self.gesture.measure;
        let start = measure.start?;
        let end = measure.end.or(measure.cursor)?;
        let from = (measure.from)
            .filter(|_| measure.end.is_none() && (measure.dragging || measure.typing));
        Some((from.map_or(start, |from| from.foot(start, end)), end))
    }

    /// Records a measured point; two clicks never change the document.
    pub(crate) fn add_measured_point(&mut self, point: Vec3) {
        if let Some(start) = self.measure_anchor() {
            self.gesture.measure.end = Some(point);
            self.gesture.measure.cursor = Some(point);
            self.status_key = "status-ready";
            self.digest = self.measurement_text(start, point, "digest-measured");
        } else {
            self.gesture.measure.start = Some(point);
            self.gesture.measure.cursor = Some(point);
            self.gesture.measure.end = None;
            self.value_box.input.clear();
            self.gesture.measure.reading.clear();
            self.status_key = "status-measure-second-point";
        }
    }

    pub(crate) fn measurement_text(&self, start: Vec3, end: Vec3, key: &str) -> String {
        let delta = end - start;
        self.catalog.format(
            key,
            &BTreeMap::from([
                ("distance", format_height(length(delta))),
                ("vector", format_vector_mm(delta)),
            ]),
        )
    }

    pub(crate) fn clear_measurement(&mut self) {
        self.gesture.measure = crate::gesture::MeasureGesture::default();
    }

    /// The length in millimetres of the edge read with Ctrl held, if any.
    #[must_use]
    pub fn measured_edge_length_mm(&self) -> Option<f64> {
        self.gesture
            .measure
            .edge
            .as_ref()
            .map(|(_, length)| *length)
    }

    /// Both measured points, once they are placed.
    #[must_use]
    pub fn measured_points(&self) -> Option<(Vec3, Vec3)> {
        Some((self.gesture.measure.start?, self.gesture.measure.end?))
    }

    /// The measured distance in millimetres, once both points are placed.
    #[must_use]
    pub fn measured_distance_mm(&self) -> Option<f64> {
        let (start, end) = self.measured_points()?;
        Some(length(end - start))
    }

    /// A press of the Measure tool: the first point, or the second one. A press on an edge
    /// or a corner may be the start of a drag that leaves a guide; with Ctrl held, which
    /// reads the edge, it is not.
    pub(crate) fn press_with_measure(&mut self, ui: &egui::Ui, pointer: Pos2, rect: Rect) {
        let anchor = self.measure_anchor();
        let plane_z = anchor.map_or_else(|| self.rectangle_plane_z(pointer, rect), |start| start.z);
        let Some(point) = self.measurement_point_at_screen(pointer, rect, plane_z) else {
            return;
        };
        let from = (anchor.is_none() && !ui.input(|input| input.modifiers.command))
            .then(|| self.guide_from(pointer, rect))
            .flatten();
        self.add_measured_point(point);
        if anchor.is_none() {
            self.gesture.measure.from = from;
            self.gesture.measure.dragging = true;
            self.gesture.measure.placed = None;
        }
    }

    /// The measurement follows the pointer, says what it reads and shows it in the value box,
    /// unless a value is being typed there; the button let go of leaves the guide dragged out.
    pub(crate) fn follow_measuring_pointer(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        let_go: bool,
    ) {
        let read_edge = self.gesture.measure.edge.take().is_some();
        if self.active_tool != ActiveTool::Measure {
            return;
        }
        let hovered = (response.hovered())
            .then(|| ui.input(|input| input.pointer.hover_pos()))
            .flatten();
        // The value box may have the keyboard and nothing typed over the reading yet.
        let was_typing = self.gesture.measure.typing;
        let typing = self.value_box_has_the_keyboard(ui.ctx())
            && (was_typing || self.value_box.input != self.gesture.measure.reading);
        self.gesture.measure.typing = typing;
        let before = self.measure_span();
        if let Some(start) = self.measure_anchor()
            && let Some(pointer) = hovered
            && let Some(cursor) = self.measurement_point_at_screen(pointer, response.rect, start.z)
        {
            self.gesture.measure.cursor = Some(cursor);
            // Over a still pointer the reason a guide was refused stays readable.
            if let Some((from, to)) = self.measure_span()
                && (before != Some((from, to)) || read_edge || typing && !was_typing)
            {
                self.digest = self.measurement_text(from, to, "digest-measure-live");
            }
        }
        if ui.input(|input| input.modifiers.command) {
            self.gesture.measure.edge =
                hovered.and_then(|pointer| self.edge_at_screen(pointer, response.rect, 8.0));
        }
        if let Some((_, edge_length)) = &self.gesture.measure.edge {
            self.digest = self.catalog.format(
                "digest-measure-edge",
                &BTreeMap::from([("length", format_height(*edge_length))]),
            );
        }
        if let Some((start, end)) = self.measure_span()
            && !typing
        {
            self.value_box.input = format_height(length(end - start));
            (self.gesture.measure.reading).clone_from(&self.value_box.input);
        }
        if let_go && std::mem::take(&mut self.gesture.measure.dragging) {
            self.let_go_of_measure(response.drag_stopped_by(egui::PointerButton::Primary));
        }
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
        self.paint_guide_being_drawn(painter, rect, MEASURE_COLOR);
        let color = self.paint_named_line(painter, rect, [start, end], MEASURE_COLOR);
        for point in [start, end] {
            painter.circle_filled(self.project(point, rect), 3.5, color);
        }
    }
}
