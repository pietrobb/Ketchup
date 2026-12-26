//! The Angular dimension tool on a drawing (Peťo 2026-12-08, bod 9), as AutoCAD's
//! DIMANGULAR: a click on a line of the drawing and one on a second line, or else a click
//! on the vertex and one on each arm, then a click where the arc goes draws the angle
//! there, of the two lines or arms the one the arc lies in, on the layer drawn into, in
//! the style of the Dimension style window, one Undo step.

use crate::app::underlay_draw::UnderlayDrawTarget;
use crate::app::underlay_edit::{FindRegions, UnderlayEditError};
use crate::*;
use ketchup_model::underlay::UnderlayId;
use ketchup_model::underlay::angular_dimension::{
    AngularDimension, plan_underlay_angular_dimension,
};

impl KetchupApp {
    /// The straight piece of a shown drawing nearest `pointer`, in the millimetres of its
    /// lines.
    fn underlay_piece_at_screen(
        &self,
        pointer: Pos2,
        rect: Rect,
    ) -> Option<(UnderlayId, [[f64; 2]; 2])> {
        let (underlay, segment) = self
            .underlay_snaps_at_screen(pointer, rect, 8.0)
            .into_iter()
            .filter_map(|(reference, _, point)| match reference.element {
                ElementId::Underlay { underlay, segment } => Some((
                    self.project(point, rect).distance(pointer),
                    underlay,
                    segment,
                )),
                _ => None,
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, underlay, segment)| (underlay, segment))?;
        let snapshot = self.document.current();
        let lines = self.cached_underlay_lines(snapshot.underlay(underlay)?)?;
        // A segment number past usize is no segment of the lines.
        let segment = usize::try_from(segment).unwrap_or(usize::MAX);
        let (layer, point) = lines.segment_start(segment)?;
        let points = lines.layers().get(layer)?.points_mm();
        Some((underlay, [*points.get(point)?, *points.get(point + 1)?]))
    }

    /// One click of the Angular dimension tool at `pointer`: the first two on lines of the
    /// drawing drawn into pick them, else the clicks give the vertex and the arms; the last
    /// places the arc and draws the dimension.
    pub(crate) fn click_underlay_angular_dimension(&mut self, pointer: Pos2, rect: Rect) {
        let lines = self.gesture.underlay_angle_lines.len();
        if self.gesture.underlay_dimension.is_empty() && lines < 2 {
            let target = self.underlay_draw_target().map(|target| target.underlay);
            match self.underlay_piece_at_screen(pointer, rect) {
                Some((underlay, piece)) if Some(underlay) == target => {
                    self.gesture.underlay_angle_lines.push(piece);
                    self.status_key = if lines == 0 {
                        "status-underlay-angular-second-line"
                    } else {
                        "status-underlay-angular-arc"
                    };
                    return;
                }
                _ if lines == 1 => {
                    self.digest = self.catalog.text("digest-underlay-angular-line-required");
                    return;
                }
                _ => {}
            }
        }
        let plane_z = self.gesture.underlay_dimension.first().map_or(0.0, |p| p.z);
        let Some(point) = self.viewport_point_at_screen(pointer, rect, plane_z) else {
            return;
        };
        let clicked = &mut self.gesture.underlay_dimension;
        if lines < 2 && clicked.len() < 3 {
            clicked.push(point);
            self.status_key = match clicked.len() {
                1 => "status-underlay-angular-first-arm",
                2 => "status-underlay-angular-second-arm",
                _ => "status-underlay-angular-arc",
            };
            return;
        }
        let Some((target, dimension)) = self.underlay_angular_dimension_through(point) else {
            self.digest = self.catalog.text("digest-underlay-angular-none");
            return;
        };
        self.gesture.underlay_dimension.clear();
        self.gesture.underlay_angle_lines.clear();
        self.status_key = "status-underlay-angular-first";
        self.draw_underlay_angular_dimension(target.underlay, target.layer, dimension);
    }

    /// The angular dimension of the lines or the vertex and arms clicked with its arc
    /// through `point`, in the drawing drawn into; none before they are all clicked, or
    /// for parallel lines or an arm on the vertex.
    fn underlay_angular_dimension_through(
        &self,
        point: Vec3,
    ) -> Option<(UnderlayDrawTarget, AngularDimension)> {
        let target = self.underlay_draw_target()?;
        let snapshot = self.document.current();
        let underlay = snapshot.underlay(target.underlay)?;
        let local = |at: &Vec3| underlay.to_local([at.x, at.y]);
        let style = self.new_dimension_style(underlay, true);
        let dimension = match (
            &self.gesture.underlay_angle_lines[..],
            &self.gesture.underlay_dimension[..],
        ) {
            ([first, second], _) => {
                AngularDimension::of_lines(*first, *second, local(&point), style)?
            }
            (_, [vertex, first, second]) => AngularDimension::new(
                local(vertex),
                local(first),
                local(second),
                local(&point),
                style,
            ),
            _ => return None,
        };
        dimension.is_valid().then_some((target, dimension))
    }

    fn draw_underlay_angular_dimension(
        &mut self,
        underlay: UnderlayId,
        layer: String,
        dimension: AngularDimension,
    ) -> bool {
        let value = dimension.text();
        let drawn = {
            let (layer, dimension) = (layer.clone(), dimension.clone());
            self.edit_underlay_drawing(underlay, FindRegions::OffUiThread, move |snapshot, _| {
                plan_underlay_angular_dimension(snapshot, underlay, &layer, dimension)
            })
        };
        match drawn {
            Err(UnderlayEditError::FindingRegions(batch)) => {
                self.await_followed_regions(batch, move |app| {
                    app.draw_underlay_angular_dimension(underlay, layer, dimension);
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

    /// While the Angular dimension tool has its lines or vertex and arms, the dimension
    /// the next click would draw, in green; before, a line from the vertex to `pointer`.
    pub(crate) fn paint_underlay_angular_dimension_preview(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        pointer: Pos2,
    ) {
        let plane_z = self.gesture.underlay_dimension.first().map_or(0.0, |p| p.z);
        let Some(cursor) = self.viewport_point_at_screen(pointer, rect, plane_z) else {
            return;
        };
        if let Some((target, dimension)) = self.underlay_angular_dimension_through(cursor) {
            let painter = painter.with_clip_rect(rect);
            self.paint_dimension_drawing(&painter, rect, target.underlay, &dimension.drawing());
        } else if let Some(vertex) = self.gesture.underlay_dimension.first() {
            let stroke = Stroke::new(1.5_f32, Color32::from_rgb(40, 190, 70));
            painter
                .with_clip_rect(rect)
                .line_segment([self.project(*vertex, rect), pointer], stroke);
        }
    }
}
