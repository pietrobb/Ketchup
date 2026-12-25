//! The grips of an arc of a drawing (R1223og-UL-12): its ends turn about its centre, its
//! middle gives it another radius, its centre moves it.

use super::underlay_grips::{UnderlayGrip, UnderlayGripDrag};
use crate::app::underlay_edit::{FindRegions, UnderlayEditError};
use crate::*;
use ketchup_model::underlay::UnderlayId;
use ketchup_model::underlay::arc_edit::ArcShape;
use ketchup_model::underlay::line_edit::LineEdit;

/// How many straight pieces a dragged arc is shown by.
const SHOWN_STEPS: u32 = 120;

pub(super) fn arc_grips(arc: &ArcShape) -> Vec<UnderlayGrip> {
    let center = arc.center_mm;
    let end = |share| UnderlayGrip::ArcEnd {
        at: arc.point_at(share),
        center,
    };
    vec![
        end(0.0),
        end(1.0),
        UnderlayGrip::Radius {
            at: arc.point_at(0.5),
            center,
        },
        UnderlayGrip::Middle(center),
    ]
}

/// The point of the circle about `center` through `at` toward `to`; `at` itself for `to` at
/// the centre.
pub(super) fn on_circle(at: [f64; 2], center: [f64; 2], to: [f64; 2]) -> [f64; 2] {
    let way = [to[0] - center[0], to[1] - center[1]];
    let length = way[0].hypot(way[1]);
    if length == 0.0 {
        return at;
    }
    let reach = (at[0] - center[0]).hypot(at[1] - center[1]) / length;
    [center[0] + way[0] * reach, center[1] + way[1] * reach]
}

/// The point of the circle about `center` through `at` that lies `distance` from `at`, on the
/// side of `to`, on the other for a distance below zero; `None` for one past the circle.
pub(super) fn along_circle(
    at: [f64; 2],
    center: [f64; 2],
    to: [f64; 2],
    distance: f64,
) -> Option<[f64; 2]> {
    let from = [at[0] - center[0], at[1] - center[1]];
    let way = [to[0] - center[0], to[1] - center[1]];
    let half = distance / (2.0 * from[0].hypot(from[1]));
    let side = (from[0] * way[1] - from[1] * way[0]).signum();
    (half.abs() <= 1.0).then(|| {
        let (sin, cos) = (2.0 * half.asin() * side).sin_cos();
        [
            center[0] + from[0] * cos - from[1] * sin,
            center[1] + from[0] * sin + from[1] * cos,
        ]
    })
}

impl KetchupApp {
    /// The end at `end_mm` of the arc `object` of `underlay` turned about its centre toward
    /// `to_mm`, of its lines: one Undo step. An arc of the drawing is drawn anew, as its last
    /// object; the arc stays picked.
    pub(super) fn move_underlay_arc_end(
        &mut self,
        underlay: UnderlayId,
        object: u32,
        end_mm: [f64; 2],
        to_mm: [f64; 2],
    ) {
        let next = self.underlay_object_count(underlay);
        let edit = LineEdit::MoveEnd { end_mm, to_mm };
        match self.edit_underlay_line(underlay, object, edit, FindRegions::OffUiThread) {
            Err(UnderlayEditError::FindingRegions(batch)) => {
                self.await_followed_regions(batch, move |app| {
                    app.move_underlay_arc_end(underlay, object, end_mm, to_mm);
                });
                return;
            }
            Ok(changes) => {
                self.digest = self.catalog.text("digest-underlay-arc-end-moved")
                    + &self.followed_note(&changes);
            }
            Err(error) => {
                self.digest = self.catalog.format(
                    "digest-underlay-edit-failed",
                    &BTreeMap::from([("reason", error.to_string())]),
                );
            }
        }
        let anew = self.underlay_object_count(underlay) > next;
        self.keep_object_picked(underlay, if anew { next } else { object });
    }

    /// Draws the arc `drag` would leave, in `stroke`; whether it drags a grip of one.
    pub(super) fn paint_dragged_arc(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        drag: &UnderlayGripDrag,
        stroke: Stroke,
    ) -> bool {
        let snapshot = self.document.current();
        let arc = snapshot.underlay(drag.underlay).and_then(|found| {
            let lines = self.cached_underlay_lines(found)?;
            lines.arc(&found.edits, drag.object)
        });
        let Some(arc) = arc else {
            return false;
        };
        let Some((found, point)) = self.underlay_grip_target(drag, rect) else {
            return true;
        };
        let to = found.to_local(point);
        let shown = match drag.grip {
            UnderlayGrip::ArcEnd { at, .. } => arc.with_end_toward(at, to),
            _ => Some(ArcShape {
                radius_mm: (to[0] - arc.center_mm[0]).hypot(to[1] - arc.center_mm[1]),
                ..arc
            }),
        };
        if let Some(shown) = shown {
            let points = (0..=SHOWN_STEPS)
                .map(|step| f64::from(step) / f64::from(SHOWN_STEPS))
                .filter_map(|share| {
                    self.underlay_point_on_screen(drag.underlay, shown.point_at(share), rect)
                })
                .collect();
            painter.add(egui::Shape::line(points, stroke));
        }
        true
    }
}
