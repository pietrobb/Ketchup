//! Correcting the size of the shape just drawn: a value typed right after it draws the same
//! shape again from what it was before its last point, in place of the step that drew it.
//! A chain of lines and arcs goes on from the end of the last one, so there a value corrects
//! that one only when its last point was clicked and the pointer has not left the place; else
//! it is the next one.

use crate::app::flat_face::ShapePlane;
use crate::gesture::{ShapeCorrection, SketchGesture};
use crate::*;

impl KetchupApp {
    /// Runs `complete`, which places the last point of the shape in progress or takes its
    /// typed size, and offers the shape it draws to the next typed value. `last` is the
    /// point clicked, none when a size was typed.
    pub(crate) fn finish_shape(
        &mut self,
        last: Option<Vec3>,
        complete: impl FnOnce(&mut Self) -> bool,
    ) -> bool {
        let mut drawn = self.gesture.sketch.clone();
        drawn.cursor = last.or(drawn.cursor);
        drawn.replaces_last = false;
        if self.uses_drawing_plane() && drawn.start.is_some() {
            // Corrected in the plane it is drawn in, whichever is pinned by then.
            drawn.plane = Some(ShapePlane {
                frame: self.drawing_frame(drawn.start),
                on_face: drawn.plane.is_some_and(|plane| plane.on_face),
            });
        }
        let revision = self.document_revision();
        if !complete(self) {
            return false;
        }
        if self.document_revision() == revision {
            // The shape takes one more point, and the one before it is done.
            self.end_transform_correction();
            return true;
        }
        let chained = self.gesture.sketch.start.is_some();
        let clicked_in_chain = chained && last.is_some();
        let corrects = self.gesture.underlay_draw.is_none()
            && match self.active_tool {
                // A line that closed its outline ended the chain.
                ActiveTool::Line => clicked_in_chain,
                ActiveTool::Spline => false,
                _ => self.draws_shape() && (!chained || clicked_in_chain),
            };
        if corrects {
            let selection = CorrectionSelection {
                objects: self.selected_objects(),
                primary_occurrence_id: None,
            };
            self.record_transform_correction(
                selection,
                CorrectionOperation::Shape(Box::new(ShapeCorrection {
                    drawn,
                    resting: None,
                })),
            );
        } else {
            self.end_transform_correction();
            if matches!(self.active_tool, ActiveTool::Line | ActiveTool::Arc) {
                // It asks for the next edge now.
                self.value_box.input.clear();
            }
        }
        true
    }

    /// The shape just drawn, while a typed value still corrects it: nothing was edited,
    /// selected or begun since.
    pub(crate) fn shape_on_offer(&self) -> Option<&ShapeCorrection> {
        let session = self.transform_tool.correction.as_ref()?;
        let CorrectionOperation::Shape(shape) = &session.operation else {
            return None;
        };
        (self.draws_shape()
            && self.gesture.underlay_draw.is_none()
            && self.correction_session_is_current(session))
        .then_some(shape)
    }

    /// The shape a typed value is for: the one just drawn, or the one in progress.
    pub(crate) fn sketch_for_value(&self) -> &SketchGesture {
        self.shape_on_offer()
            .map_or(&self.gesture.sketch, |shape| &shape.drawn)
    }

    /// Applies the typed size to the shape in progress, or to the one just drawn.
    pub(crate) fn apply_typed_drawing(&mut self) -> bool {
        if let Some(drawn) = self.shape_on_offer().map(|shape| shape.drawn.clone()) {
            return self.correct_last_shape(drawn);
        }
        if self.gesture.sketch.start.is_none() {
            // Polygon armed: the value is the next polygon's corner count.
            return self.set_polygon_sides_from_value_box();
        }
        self.complete_typed_shape()
    }

    fn complete_typed_shape(&mut self) -> bool {
        self.finish_shape(None, |app| match app.active_tool {
            ActiveTool::Line => app.complete_exact_line(),
            ActiveTool::Circle => app.complete_exact_circle(),
            ActiveTool::Arc => app.complete_exact_arc(),
            ActiveTool::Polygon => app.complete_exact_polygon(),
            ActiveTool::Ellipse => app.complete_exact_ellipse(),
            ActiveTool::Spline => app.complete_exact_spline(),
            _ => app.complete_exact_rectangle(),
        })
    }

    /// Draws the shape again from `drawn` with the typed size. A refused size leaves the
    /// shape as it is and still open to another one.
    fn correct_last_shape(&mut self, drawn: SketchGesture) -> bool {
        let before = std::mem::replace(&mut self.gesture.sketch, drawn);
        self.gesture.sketch.replaces_last = true;
        self.mark_sketch_source();
        let corrected = self.complete_typed_shape();
        if corrected {
            self.gesture.sketch.replaces_last = false;
        } else {
            self.gesture.sketch = before;
        }
        corrected
    }

    /// The document the shape in progress is added to: without the shape it replaces.
    pub(crate) fn drawing_base(&self) -> Snapshot {
        if self.gesture.sketch.replaces_last
            && let Ok(parent) = self.document.tip_replacement_parent()
        {
            return parent.snapshot().clone();
        }
        // Without a last step to replace, the edit itself says why.
        self.document.current()
    }

    /// A value typed from now on starts a step of its own. The size of a shape it would
    /// have corrected leaves the value box; Polygon asks for its corners again.
    pub(crate) fn end_transform_correction(&mut self) {
        let shape = matches!(
            self.transform_tool.correction,
            Some(CorrectionSession {
                operation: CorrectionOperation::Shape(_),
                ..
            })
        );
        self.transform_tool.end_correction();
        if shape {
            self.value_box.input = if self.active_tool == ActiveTool::Polygon {
                self.gesture.sketch.polygon_sides().to_string()
            } else {
                String::new()
            };
        }
    }

    /// Follows the pointer with the shape in progress and shows its size in the value box.
    pub(crate) fn follow_drawing_pointer(&mut self, ui: &egui::Ui, response: &egui::Response) {
        if !self.draws_shape() || self.gesture.sketch.start.is_none() || !response.hovered() {
            return;
        }
        let Some(pointer) = ui.input(|input| input.pointer.hover_pos()) else {
            return;
        };
        self.gesture.sketch.cursor = self.sketch_point_at_screen(pointer, response.rect);
        // Once the user starts typing, the value box owns the value: the
        // focus request only takes effect next frame, so the freshly typed
        // text would otherwise be overwritten by the hovered dimensions.
        if ui.ctx().wants_keyboard_input()
            || self.value_box.focus
            || self.pointer_rests_at_drawn_edge(pointer)
        {
            return;
        }
        let (Some(start), Some(cursor)) = (self.gesture.sketch.start, self.gesture.sketch.cursor)
        else {
            return;
        };
        // As with Move and Rotate, a still pointer has nothing new to
        // show, so a refused typed value stays until the pointer moves.
        let shown = (start, self.sketch_reading(start, cursor));
        if self.gesture.sketch.shown_reading.as_ref() != Some(&shown) {
            self.value_box.input.clone_from(&shown.1);
            self.gesture.sketch.shown_reading = Some(shown);
        }
    }

    /// Whether a value still corrects the line or arc just clicked: the pointer is where it
    /// was after the click.
    pub(crate) fn rests_at_drawn_edge(&self, pointer: Pos2) -> bool {
        self.shape_on_offer().is_some_and(|line| {
            (line.resting)
                .is_none_or(|at| at.distance(pointer) <= drawing_plane::DRAWING_SNAP_PIXELS)
        })
    }

    /// [`Self::rests_at_drawn_edge`]; once the pointer goes farther than it catches a point,
    /// the value is the next one, also when it comes back.
    fn pointer_rests_at_drawn_edge(&mut self, pointer: Pos2) -> bool {
        if self.shape_on_offer().is_none() {
            return false;
        }
        if !self.rests_at_drawn_edge(pointer) {
            self.end_transform_correction();
            return false;
        }
        if let Some(CorrectionSession {
            operation: CorrectionOperation::Shape(line),
            ..
        }) = self.transform_tool.correction.as_mut()
        {
            line.resting.get_or_insert(pointer);
        }
        true
    }

    /// The size of the shape begun at `start` with the pointer at `cursor`, as it is typed.
    fn sketch_reading(&self, start: Vec3, cursor: Vec3) -> String {
        let sketch = &self.gesture.sketch;
        match (self.active_tool, sketch.end) {
            (ActiveTool::Spline, _) => (sketch.chain_points.last())
                .map_or_else(String::new, |last| format_height(length(cursor - *last))),
            (ActiveTool::Ellipse, Some(end)) => self
                .ellipse_axes(start, end, cursor)
                .map_or_else(String::new, |(_, radius_y, _)| format_height(radius_y)),
            (ActiveTool::Arc, Some(end)) => {
                format_height(self.drawing_bulge(start, end, cursor).abs())
            }
            (ActiveTool::Rectangle, _) => {
                let frame = self.drawing_frame(Some(start));
                [frame.x_axis, frame.y_axis]
                    .map(|axis| format_height(dot(cursor - start, Vec3::from(axis)).abs()))
                    .join(";")
            }
            _ => format_height(length(cursor - start)),
        }
    }
}
