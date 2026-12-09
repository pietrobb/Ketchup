//! Grips of a picked object of a drawing (Peťo 2026-12-08, bod 5): a straight line picked
//! alone shows green points at its ends and middle. Dragging an end grip takes that end
//! where it is let go, the other end staying; dragging the middle grip moves the whole
//! line. A circle shows its centre, which moves it, and its four quadrant points, which
//! give it the radius to where they are let go. Each is one Undo step; the point let go on
//! snaps as a click does.

use crate::*;
use ketchup_geometry::linalg::circumcenter;
use ketchup_model::underlay::UnderlayId;
use ketchup_model::underlay::drawn::similarity;
use ketchup_model::underlay::line_edit::LineEdit;
use ketchup_model::underlay::object_query::ObjectIndex;

/// How near a grip, in screen points, a press takes it.
const GRIP_REACH: f32 = 7.0;
/// Half the side of a grip's square, in screen points.
const GRIP_HALF_SIDE: f32 = 4.0;

/// A grip, at its point in the millimetres of the drawing's lines.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum UnderlayGrip {
    End([f64; 2]),
    /// The middle of a line or the centre of a circle: it moves the whole object.
    Middle([f64; 2]),
    /// A point on a circle, whose centre is `center`.
    Radius {
        at: [f64; 2],
        center: [f64; 2],
    },
}

impl UnderlayGrip {
    pub(crate) const fn at(self) -> [f64; 2] {
        match self {
            Self::End(at) | Self::Middle(at) | Self::Radius { at, .. } => at,
        }
    }
}

/// The centre and the quadrant points of the circle through the points `run`, as drawn.
fn circle_grips(run: &[[f64; 2]]) -> Option<Vec<UnderlayGrip>> {
    let count = run.len();
    let [a, b, c] = [run[0], run[count / 3], run[2 * count / 3]];
    // Taken from `a`, so coordinates far from the origin keep their digits.
    let local = |p: [f64; 2]| [p[0] - a[0], p[1] - a[1], 0.0];
    let [x, y, _] = circumcenter(local(a), local(b), local(c))?;
    let center = [a[0] + x, a[1] + y];
    let radius = x.hypot(y);
    let quadrants = [[radius, 0.0], [0.0, radius], [-radius, 0.0], [0.0, -radius]];
    Some(
        std::iter::once(UnderlayGrip::Middle(center))
            .chain(quadrants.map(|[dx, dy]| UnderlayGrip::Radius {
                at: [center[0] + dx, center[1] + dy],
                center,
            }))
            .collect(),
    )
}

/// A grip being dragged, with where the pointer is now.
#[derive(Clone, Copy)]
pub(crate) struct UnderlayGripDrag {
    pub(crate) underlay: UnderlayId,
    pub(crate) object: u32,
    pub(crate) grip: UnderlayGrip,
    pub(crate) start: Pos2,
    pub(crate) cursor: Pos2,
}

impl KetchupApp {
    /// The grips of the object picked alone in a drawing while Select is on: the ends and
    /// the middle of a straight line, the centre and quadrant points of a circle.
    pub(crate) fn underlay_grips(&self) -> Option<(UnderlayId, u32, Vec<UnderlayGrip>)> {
        if self.active_tool != ActiveTool::Select {
            return None;
        }
        let (id, picked) = self.picked_underlay_objects()?;
        let [object] = picked[..] else {
            return None;
        };
        let snapshot = self.document.current();
        let underlay = snapshot.underlay(id)?;
        let lines = self.cached_underlay_lines(underlay)?;
        let index = ObjectIndex::with_tree(&lines, self.cached_object_tree(underlay, &lines));
        let shown = |layer| Self::underlay_layer_shown(&snapshot, underlay, layer);
        let runs = index.outlines(object, shown, crate::renderer::underlay::text::cells);
        let [run] = &runs[..] else {
            return None;
        };
        let kind = index.object(object)?.kind.name();
        let grips = match run[..] {
            [a, b] => vec![
                UnderlayGrip::End(a),
                UnderlayGrip::End(b),
                UnderlayGrip::Middle([(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]),
            ],
            _ if kind == "CIRCLE" && run.len() >= 4 => circle_grips(run)?,
            _ => return None,
        };
        Some((id, object, grips))
    }

    /// Where the point `at` of the lines of `underlay` is on the screen.
    fn underlay_point_on_screen(
        &self,
        underlay: UnderlayId,
        at: [f64; 2],
        rect: Rect,
    ) -> Option<Pos2> {
        let snapshot = self.document.current();
        let placement = snapshot.underlay(underlay)?.world_transform();
        let world = transform_model_point(placement, Vec3::new(at[0], at[1], 0.0));
        Some(self.project(world, rect))
    }

    /// The grip a press at `pointer` takes: the nearest within reach.
    pub(crate) fn underlay_grip_at_screen(
        &self,
        pointer: Pos2,
        rect: Rect,
    ) -> Option<UnderlayGripDrag> {
        let (underlay, object, grips) = self.underlay_grips()?;
        grips
            .into_iter()
            .filter_map(|grip| {
                let screen = self.underlay_point_on_screen(underlay, grip.at(), rect)?;
                let distance = screen.distance(pointer);
                (distance <= GRIP_REACH).then_some((distance, grip))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, grip)| UnderlayGripDrag {
                underlay,
                object,
                grip,
                start: pointer,
                cursor: pointer,
            })
    }

    /// Takes up the grip `grip` a press of Select was on, unless the press picked otherwise,
    /// as the second click of a double click.
    pub(crate) fn press_underlay_grip(&mut self, grip: Option<UnderlayGripDrag>) {
        if let Some(grip) = grip
            && self.underlay_grips().is_some_and(|(underlay, object, _)| {
                underlay == grip.underlay && object == grip.object
            })
        {
            self.gesture.drag.open(grip);
        }
    }

    /// Whether Select is dragging a selection window or a grip.
    pub(crate) fn select_drag_under_way(&self) -> bool {
        self.gesture.drag.get::<SelectionWindowDrag>().is_some()
            || self.gesture.drag.get::<UnderlayGripDrag>().is_some()
    }

    /// Takes the selection window or the grip Select drags along to `pointer`.
    pub(crate) fn follow_select_drag(&mut self, pointer: Pos2) {
        if let Some(drag) = self.gesture.drag.get_mut::<SelectionWindowDrag>() {
            drag.cursor = pointer;
        } else if let Some(drag) = self.gesture.drag.get_mut::<UnderlayGripDrag>() {
            drag.cursor = pointer;
        }
    }

    /// Lets go of the selection window or the grip Select drags.
    pub(crate) fn finish_select_drag(&mut self, rect: Rect) {
        if let Some(drag) = self.gesture.drag.remove::<SelectionWindowDrag>() {
            self.complete_selection_window(drag, rect);
        } else if let Some(drag) = self.gesture.drag.remove::<UnderlayGripDrag>() {
            self.finish_underlay_grip_drag(drag, rect);
        }
    }

    /// Lets go of a dragged grip: the end goes, or the line moves, to the point under the
    /// pointer.
    fn finish_underlay_grip_drag(&mut self, drag: UnderlayGripDrag, rect: Rect) {
        // A click on a grip, not a drag, changes nothing.
        if drag.start.distance(drag.cursor) < GRIP_HALF_SIDE {
            return;
        }
        let Some(found) = self.document.current().underlay(drag.underlay).cloned() else {
            return;
        };
        let height_mm = found.plan_height().unwrap_or(0.0);
        let Some(point) = self.measurement_point_at_screen(drag.cursor, rect, height_mm) else {
            return;
        };
        match drag.grip {
            UnderlayGrip::End(end_mm) => {
                let to_mm = found.to_local([point.x, point.y]);
                if self.apply_underlay_line_edit(
                    drag.underlay,
                    drag.object,
                    LineEdit::MoveEnd { end_mm, to_mm },
                    "digest-underlay-line-end-moved",
                ) {
                    self.select_underlay(drag.underlay);
                    self.selection.pick_underlay_object(drag.object, true);
                }
            }
            UnderlayGrip::Middle(at) => {
                let from = found.to_document(at);
                let edit =
                    Transform::from_translation(point.x - from[0], point.y - from[1], 0.0).ok();
                self.commit_underlay_objects_edit(drag.underlay, &[drag.object], edit, false);
            }
            UnderlayGrip::Radius { at, center } => {
                let to = found.to_local([point.x, point.y]);
                let distance = |p: [f64; 2]| (p[0] - center[0]).hypot(p[1] - center[1]);
                let scale = distance(to) / distance(at);
                let map = (scale.is_finite() && scale > 0.0)
                    .then(|| similarity([0.0, 0.0], 0.0, scale, center, None));
                self.commit_underlay_objects_map(drag.underlay, &[drag.object], map, false);
            }
        }
    }

    /// Draws the grips of the picked object as green squares, and the line a dragged grip
    /// would leave.
    pub(crate) fn paint_underlay_grips(&self, painter: &egui::Painter, rect: Rect) {
        let Some((underlay, _, grips)) = self.underlay_grips() else {
            return;
        };
        let painter = painter.with_clip_rect(rect);
        let green = Color32::from_rgb(40, 190, 70);
        if let Some(drag) = self.gesture.drag.get::<UnderlayGripDrag>() {
            let stroke = Stroke::new(1.5_f32, green);
            match drag.grip {
                UnderlayGrip::End(end) => {
                    for other in grips.iter().filter_map(|grip| match grip {
                        UnderlayGrip::End(at) if *at != end => Some(*at),
                        _ => None,
                    }) {
                        if let Some(from) = self.underlay_point_on_screen(underlay, other, rect) {
                            painter.line_segment([from, drag.cursor], stroke);
                        }
                    }
                }
                UnderlayGrip::Middle(at) => {
                    if let Some(from) = self.underlay_point_on_screen(underlay, at, rect) {
                        painter.line_segment([from, drag.cursor], stroke);
                    }
                }
                UnderlayGrip::Radius { center, .. } => {
                    if let Some(center) = self.underlay_point_on_screen(underlay, center, rect) {
                        painter.circle_stroke(center, center.distance(drag.cursor), stroke);
                    }
                }
            }
        }
        for grip in grips {
            if let Some(at) = self.underlay_point_on_screen(underlay, grip.at(), rect) {
                let square = Rect::from_center_size(at, Vec2::splat(2.0 * GRIP_HALF_SIDE));
                painter.rect_filled(square, 0.0, green);
            }
        }
    }
}
