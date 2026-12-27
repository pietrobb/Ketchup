//! Drawing into an underlay's drawing with the Line, Rectangle, Circle and Arc tools: while
//! Draw into drawing is on, what they finish becomes a LINE, LWPOLYLINE, CIRCLE or ARC on a
//! layer of the drawing, one Undo step each, instead of a profile of the model; the Text
//! into drawing tool puts a TEXT there.

use crate::app::underlay_edit::{FindRegions, UnderlayEditError};
use crate::drawing_plane::DRAWING_SNAP_PIXELS;
use crate::*;
use ketchup_model::tolerance::ROUNDING;
use ketchup_model::underlay::drawn::{DrawnShape, inverse};
use ketchup_model::underlay::objects::apply;
use ketchup_model::underlay::{Underlay, UnderlayId};

/// The drawing and the layer of it the drawing tools draw into.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct UnderlayDrawTarget {
    pub(crate) underlay: UnderlayId,
    pub(crate) layer: String,
}

impl KetchupApp {
    /// Turns drawing into the selected drawing on, on the layer of the object picked first
    /// in it (else layer "0", else its first layer) with the Line tool unless a drawing tool
    /// is on; or turns it off.
    pub(crate) fn toggle_underlay_draw(&mut self) {
        self.gesture.dimension_began_drawing = false;
        if self.gesture.underlay_draw.take().is_some() {
            self.gesture.underlay_draw_declined = true;
            self.digest = self.catalog.text("digest-underlay-draw-off");
            return;
        }
        self.gesture.underlay_draw_declined = false;
        if self.drawing_to_draw_into().is_none() && self.has_drawing_to_draw_into() {
            return;
        }
        if !matches!(
            self.active_tool,
            ActiveTool::Line
                | ActiveTool::Rectangle
                | ActiveTool::Circle
                | ActiveTool::Arc
                | ActiveTool::UnderlayText
                | ActiveTool::UnderlayDimension
                | ActiveTool::UnderlayAlignedDimension
                | ActiveTool::UnderlayContinuedDimension
                | ActiveTool::UnderlayBaselineDimension
                | ActiveTool::UnderlayAngularDimension
                | ActiveTool::UnderlayRadiusDimension
                | ActiveTool::UnderlayDiameterDimension
                | ActiveTool::UnderlayElevationMark
                | ActiveTool::UnderlayQuickDimension
                | ActiveTool::UnderlayLeader
                | ActiveTool::UnderlayHatch
        ) {
            self.dispatch_command(AppCommand::Line);
        }
        self.start_underlay_draw();
    }

    /// Peťo #16428 k44459, body 5 a 11: in a document that is a drawing (one lying flat to
    /// draw into, no body in the model) the Line, Rectangle, Circle, Arc and Polygon tools
    /// draw into it, so what he draws has grips, is picked by a window and hatched as the
    /// drawing's own objects are; a model face drawn there had none of that. Draw into
    /// drawing turned off stays off. Whether drawing into it started.
    pub(crate) fn draw_into_drawing_document(&mut self, tool: ActiveTool) -> bool {
        let draws = matches!(
            tool,
            ActiveTool::Line
                | ActiveTool::Rectangle
                | ActiveTool::Circle
                | ActiveTool::Arc
                | ActiveTool::Polygon
        );
        if !draws || self.gesture.underlay_draw.is_some() || self.gesture.underlay_draw_declined {
            return false;
        }
        let snapshot = self.document.current();
        let flat = (self.drawing_to_draw_into())
            .and_then(|underlay| snapshot.underlay(underlay))
            .is_some_and(Underlay::lies_flat);
        flat && !has_placed_body(&snapshot) && self.start_underlay_draw()
    }

    /// The drawing the drawing tools draw into when started: the selected one, else the
    /// only drawing of the document (Peťo 2026-12-11, bod 11: with one drawing open, the
    /// tools stayed grey until it was clicked).
    pub(crate) fn drawing_to_draw_into(&self) -> Option<UnderlayId> {
        self.selected_underlay().or_else(|| {
            let snapshot = self.document.current();
            let mut drawings = (snapshot.underlays()).filter(|found| !found.layers.is_empty());
            match (drawings.next(), drawings.next()) {
                (Some(only), None) => Some(only.id),
                _ => None,
            }
        })
    }

    /// Drawing into the drawing to draw into on, on the layer it starts on, or, in a
    /// document with no drawing to draw into, into an empty one made for it; says so.
    pub(super) fn start_underlay_draw(&mut self) -> bool {
        let mut made = None;
        let underlay = match self.drawing_to_draw_into() {
            Some(underlay) => underlay,
            None if !self.has_drawing_to_draw_into() => match self.add_blank_drawing() {
                Ok(underlay) => {
                    made = Some(self.catalog.text("digest-blank-drawing-added"));
                    underlay
                }
                Err(error) => {
                    self.digest = error.to_string();
                    return false;
                }
            },
            None => {
                self.digest = self.catalog.text("digest-underlay-draw-select");
                return false;
            }
        };
        if !self.start_drawing_into(underlay) {
            return false;
        }
        if let Some(made) = made {
            self.digest = format!("{made} {}", self.digest);
        }
        true
    }

    /// Drawing into `underlay` on, on the layer it starts on; says so, or why not.
    pub(super) fn start_drawing_into(&mut self, underlay: UnderlayId) -> bool {
        let snapshot = self.document.current();
        if snapshot
            .underlay(underlay)
            .is_some_and(|found| !found.lies_flat())
        {
            self.digest = self.catalog.text("digest-underlay-draw-not-plan");
            return false;
        }
        let Some(layer) = self.underlay_draw_layer(underlay) else {
            return false;
        };
        self.digest = self.catalog.format(
            "digest-underlay-draw-on",
            &BTreeMap::from([("layer", layer.clone())]),
        ) + &self.hidden_layer_note(underlay, &layer);
        self.gesture.underlay_draw = Some(UnderlayDrawTarget { underlay, layer });
        true
    }

    /// The Text into drawing tool taken up: it draws into the drawing being drawn into, or
    /// starts drawing into the selected one.
    pub(crate) fn begin_underlay_text(&mut self) {
        self.gesture.underlay_text = None;
        if self.underlay_draw_target().is_none() && !self.start_underlay_draw() {
            self.active_tool = ActiveTool::Select;
            self.status_key = "status-ready";
            return;
        }
        self.status_key = "status-underlay-text-start";
    }

    /// One click of the Text into drawing tool: the first places the start of the text's
    /// baseline, taking the text typed; the second the top of its letters, unless a
    /// height was typed since.
    pub(crate) fn click_underlay_text(&mut self, point: Vec3) -> bool {
        let typed = self.value_box.input.trim().to_owned();
        let Some((anchor, text)) = self.gesture.underlay_text.take() else {
            if typed.is_empty() {
                self.digest = self.catalog.text("digest-underlay-text-required");
                return false;
            }
            self.gesture.underlay_text = Some((point, typed));
            self.value_box.input.clear();
            self.status_key = "status-underlay-text-height";
            return false;
        };
        let height_mm = if typed.is_empty() {
            length(point - anchor)
        } else if let Some(height_mm) = parse_distance_mm(&typed, self.window.decimal) {
            height_mm
        } else {
            self.gesture.underlay_text = Some((anchor, text));
            self.digest = self.catalog.text("digest-sketch-invalid-length");
            return false;
        };
        let Some(scale) = self
            .underlay_draw_target()
            .and_then(|target| {
                self.document
                    .current()
                    .underlay(target.underlay)
                    .map(|u| u.scale())
            })
            .filter(|scale| scale.is_finite() && *scale > 0.0)
        else {
            return false;
        };
        if height_mm <= limits::MIN_LENGTH_MM {
            self.gesture.underlay_text = Some((anchor, text));
            self.digest = self.catalog.text("digest-sketch-invalid-length");
            return false;
        }
        let drawn = self.draw_underlay_shapes(&[anchor], |points| {
            vec![DrawnShape::Text {
                anchor_mm: points[0],
                height_mm: height_mm / scale,
                rotation_deg: 0.0,
                text,
            }]
        });
        if drawn {
            self.value_box.input.clear();
            self.status_key = "status-underlay-text-start";
        }
        drawn
    }

    /// Enter in the Text into drawing tool: with the start placed, the height typed
    /// places the text; before, the text waits for its start.
    pub(crate) fn confirm_underlay_text(&mut self) -> bool {
        match self.gesture.underlay_text.as_ref() {
            Some(&(anchor, _)) => self.click_underlay_text(anchor),
            None => {
                self.status_key = "status-underlay-text-start";
                false
            }
        }
    }

    /// The layer drawing into `underlay` starts on: that of the object picked first, else a
    /// shown one, layer "0" before any other, else a hidden one.
    pub(super) fn underlay_draw_layer(&self, underlay: UnderlayId) -> Option<String> {
        let snapshot = self.document.current();
        let found = snapshot.underlay(underlay)?;
        let picked = (self.selected_underlay() == Some(underlay))
            .then(|| self.selection.underlay_objects().first().copied())
            .flatten();
        let picked_layer = picked.and_then(|id| {
            let lines = self.cached_underlay_lines(found)?;
            let object = lines.objects().objects.get(usize::try_from(id).ok()?)?;
            Some(lines.objects().layer_name(object).to_owned())
        });
        picked_layer.or_else(|| {
            (found.layers.iter().enumerate())
                .min_by_key(|(index, layer)| {
                    let hidden = !Self::underlay_layer_shown(&snapshot, found, *index);
                    (hidden, layer.name != "0")
                })
                .map(|(_, layer)| layer.name.clone())
        })
    }

    /// What the status line adds of a shape drawn on layer `layer` of `underlay` that is not
    /// seen, as the tag of the layer or of the drawing is hidden; empty when it is seen
    /// (R1223og-UL-13).
    pub(super) fn hidden_layer_note(&self, underlay: UnderlayId, layer: &str) -> String {
        let snapshot = self.document.current();
        let hidden = snapshot.underlay(underlay).and_then(|found| {
            let own = (found.layers.iter()).find(|own| own.name == layer)?.tag;
            ([found.tag, own].into_iter())
                .filter_map(|tag| snapshot.tag(tag))
                .find(|tag| !tag.visible())
        });
        hidden.map_or_else(String::new, |tag| {
            let note = self.catalog.format(
                "digest-underlay-layer-hidden",
                &BTreeMap::from([("tag", tag.name().to_owned())]),
            );
            format!(". {note}")
        })
    }

    /// Where the drawing tools draw, while the drawing is still in the document and lies
    /// flat as a plan, on the ground or raised off it: one standing as a view is drawn into
    /// no more (review 2026-10-29 UI-64).
    pub(crate) fn underlay_draw_target(&self) -> Option<UnderlayDrawTarget> {
        let target = self.gesture.underlay_draw.as_ref()?;
        self.document
            .current()
            .underlay(target.underlay)
            .is_some_and(Underlay::lies_flat)
            .then(|| target.clone())
    }

    /// The plane of the plan the tools draw into; none while they draw into the model.
    pub(crate) fn underlay_draw_frame(&self) -> Option<WorkplaneFrame> {
        let target = self.underlay_draw_target()?;
        let height = self
            .document
            .current()
            .underlay(target.underlay)?
            .plan_height()?;
        Some(WorkplaneFrame::principal(PrincipalPlane::Xy).offset(height))
    }

    /// While drawing into a plan, the point the pointer gives in the plan's own plane: a
    /// snap lying in it, else where the pointer meets it, so a plan raised off the ground
    /// (a floor above the first) is drawn into where it lies (review 2026-10-31 UI-80).
    /// None while the tools draw into the model.
    pub(crate) fn underlay_draw_point_at_screen(
        &self,
        pointer: Pos2,
        rect: Rect,
    ) -> Option<Option<Vec3>> {
        let frame = self.underlay_draw_frame()?;
        let height = frame.origin_mm[2];
        let snap = self.scene_snap_at_screen(pointer, rect, DRAWING_SNAP_PIXELS, Some(frame));
        let origin = self.datum_snap_at_screen(pointer, rect, Some(frame));
        Some(
            (origin.filter(|(_, axis)| axis.is_none()))
                .map(|(point, _)| point)
                .or_else(|| self.snapped_or_on_way(snap, self.way_start(), pointer, rect))
                .or_else(|| {
                    self.datum_snap_at_screen(pointer, rect, Some(frame))
                        .map(|(point, _)| point)
                })
                .or_else(|| self.level_point(pointer))
                .or_else(|| self.screen_to_plane(pointer, rect, height)),
        )
    }

    /// A shape finished with Draw into drawing on goes into the drawing by `draw`; none
    /// while the tools draw into the model. Drawing into a drawing the AI or Undo stood up
    /// as a view or took away meanwhile ends here, said, and the shape goes nowhere rather
    /// than into the model unasked (review 2026-10-31 UI-80).
    pub(crate) fn finish_into_underlay(
        &mut self,
        draw: impl FnOnce(&mut Self) -> bool,
    ) -> Option<bool> {
        self.gesture.underlay_draw.as_ref()?;
        if self.underlay_draw_target().is_some() {
            return Some(draw(self));
        }
        self.gesture.underlay_draw = None;
        self.rearm_sketch();
        self.digest = self.catalog.text("digest-underlay-draw-ended");
        Some(false)
    }

    /// The finished line from `start` to `end`, drawn into the drawing as a LINE; the
    /// chain goes on from `end`, and ends with a line back to where it began.
    pub(crate) fn draw_underlay_line(&mut self, start: Vec3, end: Vec3) -> bool {
        let closes = self
            .gesture
            .sketch
            .chain_origin
            .is_some_and(|origin| length(end - origin) <= 0.1);
        if !self.draw_underlay_shapes(&[start, end], |points| {
            vec![DrawnShape::Polyline {
                points_mm: points.to_vec(),
                closed: false,
            }]
        }) {
            return false;
        }
        if closes {
            self.rearm_sketch();
        } else {
            let sketch = &mut self.gesture.sketch;
            sketch.chain_points.push(end);
            sketch.start = Some(end);
            sketch.cursor = Some(end);
            self.mark_sketch_source();
            self.ways_go_on_from(super::loose_edges::EdgeCurve::line([start, end]));
            self.status_key = "status-line-end";
            self.value_box.input.clear();
        }
        true
    }

    /// The drawing tool ready for the first point of the next shape.
    fn rearm_sketch(&mut self) {
        self.cancel_rectangle_sketch();
        self.value_box.input.clear();
    }

    /// The rectangle with the corners `start` and `end` across, its sides along the
    /// document's axes, drawn into the drawing as a closed LWPOLYLINE.
    pub(crate) fn draw_underlay_rectangle(&mut self, start: Vec3, end: Vec3) -> bool {
        let corners = [
            start,
            Vec3::new(end.x, start.y, start.z),
            end,
            Vec3::new(start.x, end.y, start.z),
        ];
        self.draw_underlay_shapes(&corners, |points| {
            vec![DrawnShape::Polyline {
                points_mm: points.to_vec(),
                closed: true,
            }]
        })
    }

    /// The polygon through `corners`, drawn into the drawing as a closed LWPOLYLINE.
    pub(crate) fn draw_underlay_polygon(&mut self, corners: &[Vec3]) -> bool {
        self.draw_underlay_shapes(corners, |points| {
            vec![DrawnShape::Polyline {
                points_mm: points.to_vec(),
                closed: true,
            }]
        })
    }

    /// The circle about `center` of radius `radius_mm`, drawn into the drawing.
    pub(crate) fn draw_underlay_circle(&mut self, center: Vec3, radius_mm: f64) -> bool {
        let Some(target) = self.underlay_draw_target() else {
            return false;
        };
        let Some(scale) = self
            .document
            .current()
            .underlay(target.underlay)
            .map(|underlay| underlay.scale())
            .filter(|scale| scale.is_finite() && *scale > 0.0)
        else {
            return false;
        };
        self.draw_underlay_shapes(&[center], |points| {
            vec![DrawnShape::Circle {
                center_mm: points[0],
                radius_mm: radius_mm / scale,
            }]
        })
    }

    /// The arc from `start` through `bulge_point` to `end`, drawn into the drawing.
    pub(crate) fn draw_underlay_arc(&mut self, start: Vec3, end: Vec3, bulge_point: Vec3) -> bool {
        self.draw_underlay_shapes(&[start, bulge_point, end], |points| {
            arc_through(points[0], points[1], points[2])
                .into_iter()
                .collect()
        })
    }

    /// Draws into the drawing the shapes `shape` makes of `points`, taken into the
    /// millimetres of its lines; says what was drawn or why not.
    fn draw_underlay_shapes(
        &mut self,
        points: &[Vec3],
        shape: impl FnOnce(&[[f64; 2]]) -> Vec<DrawnShape>,
    ) -> bool {
        let Some(target) = self.underlay_draw_target() else {
            return false;
        };
        let Some(to_lines) = self
            .document
            .current()
            .underlay(target.underlay)
            .and_then(|underlay| inverse(&underlay.plane_map()))
        else {
            return false;
        };
        let in_lines = points
            .iter()
            .map(|point| apply(&to_lines, [point.x, point.y]))
            .collect::<Vec<_>>();
        let shapes = shape(&in_lines);
        let Some(kind) = shapes.first().map(DrawnShape::kind) else {
            return false;
        };
        self.draw_shapes_in_window(target, kind, shapes)
    }

    pub(super) fn draw_shapes_in_window(
        &mut self,
        target: UnderlayDrawTarget,
        kind: &'static str,
        shapes: Vec<DrawnShape>,
    ) -> bool {
        match self.draw_into_underlay(
            target.underlay,
            &target.layer,
            shapes.clone(),
            FindRegions::OffUiThread,
        ) {
            Err(UnderlayEditError::FindingRegions(batch)) => {
                self.await_followed_regions(batch, move |app| {
                    app.draw_shapes_in_window(target, kind, shapes);
                });
                true
            }
            Ok(changes) => {
                // A line goes on from its end; other shapes are done.
                if matches!(
                    self.active_tool,
                    ActiveTool::Rectangle
                        | ActiveTool::Circle
                        | ActiveTool::Arc
                        | ActiveTool::Polygon
                ) {
                    self.rearm_sketch();
                }
                let note = self.hidden_layer_note(target.underlay, &target.layer);
                self.digest = self.catalog.format(
                    "digest-underlay-drawn",
                    &BTreeMap::from([("kind", kind.to_owned()), ("layer", target.layer)]),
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
}

/// Whether a part in the model has a body: a definition no part is of any more, as after a
/// deleted part, counts for nothing (R1223og-UL-14).
fn has_placed_body(snapshot: &Snapshot) -> bool {
    let placed: BTreeSet<_> = (snapshot.scene_query().into_iter())
        .map(|occurrence| occurrence.definition_id)
        .collect();
    (placed.into_iter().filter_map(|id| snapshot.definition(id)))
        .flat_map(|definition| definition.feature_ids())
        .filter_map(|id| snapshot.feature(*id))
        .any(|feature| feature.kind().produces_body())
}

/// The ARC from `start` through `through` to `end`, counterclockwise as a drawing keeps
/// it; none when the three points lie on one line.
fn arc_through(start: [f64; 2], through: [f64; 2], end: [f64; 2]) -> Option<DrawnShape> {
    let [ax, ay] = start;
    let [bx, by] = through;
    let [cx, cy] = end;
    let twice_area = (bx - ax) * (cy - ay) - (by - ay) * (cx - ax);
    let size = (bx - ax).hypot(by - ay).max((cx - ax).hypot(cy - ay));
    if !twice_area.is_finite() || twice_area.abs() <= ROUNDING * size * size {
        return None;
    }
    let d = 2.0 * (ax * (by - cy) + bx * (cy - ay) + cx * (ay - by));
    let a2 = ax * ax + ay * ay;
    let b2 = bx * bx + by * by;
    let c2 = cx * cx + cy * cy;
    let center = [
        (a2 * (by - cy) + b2 * (cy - ay) + c2 * (ay - by)) / d,
        (a2 * (cx - bx) + b2 * (ax - cx) + c2 * (bx - ax)) / d,
    ];
    let angle = |[x, y]: [f64; 2]| (y - center[1]).atan2(x - center[0]).to_degrees();
    // Start, through, end turning left run counterclockwise from start to end.
    let (from, to) = if twice_area > 0.0 {
        (angle(start), angle(end))
    } else {
        (angle(end), angle(start))
    };
    Some(DrawnShape::Arc {
        center_mm: center,
        radius_mm: (ax - center[0]).hypot(ay - center[1]),
        start_deg: from,
        end_deg: to,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arc_parts(shape: Option<DrawnShape>) -> ([f64; 2], f64, f64, f64) {
        match shape {
            Some(DrawnShape::Arc {
                center_mm,
                radius_mm,
                start_deg,
                end_deg,
            }) => (center_mm, radius_mm, start_deg, end_deg),
            other => panic!("not an arc: {other:?}"),
        }
    }

    #[test]
    fn an_arc_through_three_points_runs_counterclockwise_whichever_way_it_was_drawn() {
        let (center, radius, start, end) =
            arc_parts(arc_through([10.0, 0.0], [0.0, 10.0], [-10.0, 0.0]));
        assert!(center[0].abs() < 1e-9 && center[1].abs() < 1e-9);
        assert!((radius - 10.0).abs() < 1e-9);
        assert!(start.abs() < 1e-9 && (end - 180.0).abs() < 1e-9);
        // The same arc drawn from its other end.
        let (_, _, start, end) = arc_parts(arc_through([-10.0, 0.0], [0.0, 10.0], [10.0, 0.0]));
        assert!(start.abs() < 1e-9 && (end - 180.0).abs() < 1e-9);
        // Through the bottom instead: from 180° on round to 360°.
        let (_, _, start, end) = arc_parts(arc_through([10.0, 0.0], [0.0, -10.0], [-10.0, 0.0]));
        assert!((start - 180.0).abs() < 1e-9 && end.abs() < 1e-9);
    }

    #[test]
    fn three_points_on_one_line_make_no_arc() {
        assert_eq!(arc_through([0.0, 0.0], [1.0, 1.0], [2.0, 2.0]), None);
    }
}
