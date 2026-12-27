//! Grips of a picked object of a drawing (Peťo 2026-12-08, bod 5): a straight line picked
//! alone shows green points at its ends and middle. Dragging an end grip takes that end
//! where it is let go, the other end staying; dragging the middle grip moves the whole
//! line. An arc shows its ends, each turning about its centre, its middle, which gives it
//! the radius to where it is let go, and its centre, which moves it. A circle shows its centre, which moves it, and its four quadrant points, which
//! give it the radius to where they are let go. A polyline drawn in Kečup, or one of the
//! drawing of straight sides (an LWPOLYLINE, a rectangle), shows its corners, each moving
//! that corner, and the middles of its sides, each moving that side. A dimension shows its
//! six grips (bod 9), an angular one its vertex, arm points and arc point, a radius or
//! diameter one its centre, point of the circle and text (drawn in Kečup or read from the
//! drawing), an elevation mark its tip and text, and each is drawn anew with its value. A
//! leader shows its tip and bends, the last taking its text along. A hatch shows the corners of its
//! boundary (bod 11), each moving that corner, the hatch drawn anew in its pattern. Each is
//! one Undo step; the point let go on snaps as a click does.

use super::underlay_arc_grips::{along_circle, arc_grips, on_circle};
use crate::app::new_outline::ShapeRefusal;
use crate::app::underlay_edit::{FindRegions, UnderlayEditError};
use crate::length_input::{TypedOffset, parse_offset};
use crate::*;
use ketchup_geometry::linalg::circumcenter;
use ketchup_model::underlay::angular_dimension::{
    AngularGrip, plan_underlay_angular_dimension_edit,
};
use ketchup_model::underlay::dimension::{DimensionGrip, plan_underlay_dimension_edit};
use ketchup_model::underlay::drawn::{AddedObject, DrawnShape, similarity};
use ketchup_model::underlay::edits::UnderlayObjectError;
use ketchup_model::underlay::elevation_mark::{ElevationGrip, plan_underlay_elevation_mark_edit};
use ketchup_model::underlay::leader::plan_underlay_leader_edit;
use ketchup_model::underlay::line_edit::LineEdit;
use ketchup_model::underlay::object_query::ObjectIndex;
use ketchup_model::underlay::objects::ObjectDetail;
use ketchup_model::underlay::radial_dimension::{RadialGrip, plan_underlay_radial_dimension_edit};
use ketchup_model::underlay::rehatch::{Hatch, is_hatch};
use ketchup_model::underlay::{Underlay, UnderlayId};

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
    /// An end of an arc whose centre is `center`: it turns about it (R1223og-UL-12).
    ArcEnd {
        at: [f64; 2],
        center: [f64; 2],
    },
    /// Corner `index` of a polyline: it moves that corner.
    Corner {
        at: [f64; 2],
        index: usize,
    },
    /// The middle of side `index` of a polyline, from corner `index` to the next: it moves
    /// that side.
    Side {
        at: [f64; 2],
        index: usize,
    },
    /// One of the six grips of a dimension (bod 9), each moving as Peťo drew it.
    Dimension {
        at: [f64; 2],
        grip: DimensionGrip,
    },
    /// One of the four grips of an angular dimension drawn in Kečup (bod 9): vertex, arm
    /// points and arc point, each moving freely.
    Angular {
        at: [f64; 2],
        grip: AngularGrip,
    },
    /// One of the three grips of a radius or diameter dimension drawn in Kečup (bod 9):
    /// the centre and the point of the circle, each moving freely, and the text, which
    /// turns the dimension line toward it.
    Radial {
        at: [f64; 2],
        grip: RadialGrip,
    },
    /// One of the two grips of an elevation mark drawn in Kečup (bod 9): its tip, which
    /// moves to the level it marks, and its text, which slides along its baseline.
    Elevation {
        at: [f64; 2],
        grip: ElevationGrip,
    },
    /// Point `index` of a leader drawn in Kečup (K4): its tip, 0, or a bend, the last
    /// taking its text along.
    Leader {
        at: [f64; 2],
        index: usize,
    },
    /// Corner `index` of ring `ring` of a hatch's boundary (bod 11): it moves that corner,
    /// the hatch keeping its pattern.
    HatchCorner {
        at: [f64; 2],
        ring: usize,
        index: usize,
    },
    /// The middle of side `index`, from corner `index` to the next, of ring `ring` of a
    /// hatch's boundary (Peťo 2026-12-11, bod 11): it moves that side.
    HatchSide {
        at: [f64; 2],
        ring: usize,
        index: usize,
    },
}

impl UnderlayGrip {
    /// It is a point of a circle, which only a distance can place.
    const fn follows_circle(self) -> bool {
        matches!(self, Self::Radius { .. } | Self::ArcEnd { .. })
    }

    pub(crate) const fn at(self) -> [f64; 2] {
        match self {
            Self::End(at)
            | Self::Middle(at)
            | Self::Radius { at, .. }
            | Self::ArcEnd { at, .. }
            | Self::Corner { at, .. }
            | Self::Side { at, .. }
            | Self::Dimension { at, .. }
            | Self::Angular { at, .. }
            | Self::Radial { at, .. }
            | Self::Elevation { at, .. }
            | Self::Leader { at, .. }
            | Self::HatchCorner { at, .. }
            | Self::HatchSide { at, .. } => at,
        }
    }
}

/// Where a distance typed for `grip` is measured from: a point on a circle from its
/// centre, any other from where the grip is.
fn grip_origin(grip: UnderlayGrip) -> [f64; 2] {
    match grip {
        UnderlayGrip::Radius { center, .. } => center,
        grip => grip.at(),
    }
}

/// The corners and the middles of the sides of every ring of the boundary of `hatch`.
fn hatch_grips(hatch: &Hatch) -> Vec<UnderlayGrip> {
    let corners = (hatch.rings_mm.iter().enumerate()).flat_map(|(ring, points)| {
        (points.iter().enumerate()).map(move |(index, at)| UnderlayGrip::HatchCorner {
            at: *at,
            ring,
            index,
        })
    });
    let sides = (hatch.rings_mm.iter().enumerate()).flat_map(|(ring, points)| {
        (0..points.len()).map(move |index| {
            let [a, b] = [points[index], points[(index + 1) % points.len()]];
            UnderlayGrip::HatchSide {
                at: [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0],
                ring,
                index,
            }
        })
    });
    corners.chain(sides).collect()
}

/// The corners and the middles of the sides of the polyline through `points`, as drawn in
/// Kečup; `closed` joins the last corner back to the first.
fn polyline_grips(points: &[[f64; 2]], closed: bool) -> Vec<UnderlayGrip> {
    let count = points.len();
    let corners = (0..count).map(|index| UnderlayGrip::Corner {
        at: points[index],
        index,
    });
    let sides = (0..if closed { count } else { count - 1 }).map(|index| {
        let [a, b] = [points[index], points[(index + 1) % count]];
        UnderlayGrip::Side {
            at: [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0],
            index,
        }
    });
    corners.chain(sides).collect()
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

/// The corners of the polyline drawn in Kečup by edit `added_by` of `underlay`, and
/// whether it is closed; `None` for any other object.
fn drawn_polyline(underlay: &Underlay, added_by: Option<u32>) -> Option<(&[[f64; 2]], bool)> {
    let added_by = usize::try_from(added_by?).unwrap_or(usize::MAX);
    match underlay.edits.added.get(added_by)? {
        AddedObject::Drawn {
            shape: DrawnShape::Polyline { points_mm, closed },
            ..
        } => Some((points_mm, *closed)),
        _ => None,
    }
}

/// A grip being dragged, with where the pointer is now.
#[derive(Clone, Copy)]
pub(crate) struct UnderlayGripDrag {
    pub(crate) underlay: UnderlayId,
    pub(crate) object: u32,
    pub(crate) grip: UnderlayGrip,
    pub(crate) start: Pos2,
    pub(crate) cursor: Pos2,
    /// Taken up by a click rather than held: it follows the pointer until the next click
    /// puts it down (Peťo #16414 bod 5).
    pub(crate) taken: bool,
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
        let found = index.object(object)?;
        if found.kind.name() == "DIMENSION" {
            if let Some(angular) = lines.angular_dimension(&underlay.edits, object) {
                let grips = AngularGrip::ALL.map(|grip| UnderlayGrip::Angular {
                    at: angular.grip(grip),
                    grip,
                });
                return Some((id, object, grips.to_vec()));
            }
            if let Some(radial) = lines.radial_dimension(&underlay.edits, object) {
                let grips = RadialGrip::ALL.map(|grip| UnderlayGrip::Radial {
                    at: radial.grip(grip),
                    grip,
                });
                return Some((id, object, grips.to_vec()));
            }
            if let Some(mark) = lines.elevation_mark(&underlay.edits, object, underlay.scale()) {
                let grips = ElevationGrip::ALL.map(|grip| UnderlayGrip::Elevation {
                    at: mark.grip(grip),
                    grip,
                });
                return Some((id, object, grips.to_vec()));
            }
            let dimension = lines.linear_dimension(&underlay.edits, object)?;
            let grips = DimensionGrip::ALL.map(|grip| UnderlayGrip::Dimension {
                at: dimension.grip(grip),
                grip,
            });
            return Some((id, object, grips.to_vec()));
        }
        if found.kind.name() == "LEADER" {
            let leader = lines.leader(&underlay.edits, object)?;
            let grips = (leader.points_mm.iter().enumerate())
                .map(|(index, at)| UnderlayGrip::Leader { at: *at, index })
                .collect();
            return Some((id, object, grips));
        }
        if is_hatch(found) {
            // A pattern of the drawing Kečup cannot draw anew would be lost by a moved
            // corner: no grips until the Hatch card gives it one.
            let (_, _, hatch, read_name) = self.picked_underlay_hatch()?;
            return (read_name.is_none() || hatch.pattern.is_some())
                .then(|| (id, object, hatch_grips(&hatch)));
        }
        if let Some((points, closed)) = drawn_polyline(underlay, found.added_by)
            && (closed || points.len() > 2)
        {
            return Some((id, object, polyline_grips(points, closed)));
        }
        let runs = index.outlines(object, shown, crate::renderer::underlay::text::cells);
        let [run] = &runs[..] else {
            return None;
        };
        // A polyline of the drawing whose points are its corners: closed, it draws its
        // first corner again at its end.
        if found.detail == ObjectDetail::Corners && run.len() > 2 {
            let closed = run.len() >= 4 && run.first() == run.last();
            let corners = &run[..run.len() - usize::from(closed)];
            return Some((id, object, polyline_grips(corners, closed)));
        }
        if let Some(arc) = lines.arc(&underlay.edits, object) {
            return Some((id, object, arc_grips(&arc)));
        }
        let kind = found.kind.name();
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
    pub(super) fn underlay_point_on_screen(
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
                taken: false,
            })
    }

    /// Whether a grip was taken up by a click and waits for the click that puts it down.
    pub(crate) fn underlay_grip_taken(&self) -> bool {
        (self.gesture.drag.get::<UnderlayGripDrag>()).is_some_and(|drag| drag.taken)
    }

    /// A grip taken up by a click follows the pointer, no button held.
    pub(crate) fn follow_taken_underlay_grip(&mut self, pointer: Pos2) {
        if self.underlay_grip_taken() {
            self.follow_select_drag(pointer);
        }
    }

    /// How far, in millimetres of the document, the dragged grip has gone from where it
    /// was, a point on a circle from its centre: what a distance typed then gives it.
    pub(crate) fn underlay_grip_travel_mm(&self) -> Option<f64> {
        let drag = self.gesture.drag.get::<UnderlayGripDrag>()?;
        let (found, pointer) = self.underlay_grip_target(drag, self.camera.viewport_rect?)?;
        let from = found.to_document(grip_origin(drag.grip));
        Some((pointer[0] - from[0]).hypot(pointer[1] - from[1]))
    }

    /// Takes up the grip `grip` a press of Select was on, unless the press picked the whole
    /// drawing, as the second click of a double click does. A press that picked another
    /// object of the drawing lying under the grip, as a line through that corner, gives
    /// way to the grip drawn over it.
    pub(crate) fn press_underlay_grip(&mut self, grip: Option<UnderlayGripDrag>) {
        let Some(grip) = grip else {
            return;
        };
        let own = self.underlay_grips().is_some_and(|(underlay, object, _)| {
            underlay == grip.underlay && object == grip.object
        });
        let other_picked = self
            .picked_underlay_objects()
            .is_some_and(|(underlay, picked)| underlay == grip.underlay && !picked.is_empty());
        if !own && other_picked {
            self.select_underlay(grip.underlay);
            self.selection.pick_underlay_object(grip.object, true);
        }
        if own || other_picked {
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
        let revision = self.document_revision();
        if let Some(drag) = self.gesture.drag.get_mut::<SelectionWindowDrag>() {
            drag.cursor = pointer;
            let drawn = drag.is_drawn();
            if let Some(pressed) = &mut drag.pressed
                && pressed.window_drawn != drawn
                && pressed.revision == revision
            {
                pressed.window_drawn = drawn;
                std::mem::swap(&mut self.selection, &mut pressed.other);
                // Nor is a guide it began on picked.
                self.picked_mark = None;
            }
        } else if let Some(drag) = self.gesture.drag.get_mut::<UnderlayGripDrag>() {
            drag.cursor = pointer;
        }
    }

    /// Lets go of the selection window or the grip Select drags.
    pub(crate) fn finish_select_drag(&mut self, rect: Rect) {
        if let Some(drag) = self.gesture.drag.remove::<SelectionWindowDrag>() {
            self.complete_selection_window(drag, rect);
        } else if let Some(drag) = self.gesture.drag.get::<UnderlayGripDrag>().copied() {
            // Where the preview shows it: only a dragged grip snaps to guides.
            let target = self.underlay_grip_target(&drag, rect);
            self.gesture.drag.remove::<UnderlayGripDrag>();
            self.finish_underlay_grip_drag(drag, target);
        }
    }

    /// Lets go of a dragged grip: the end goes, or the line moves, to `target`.
    fn finish_underlay_grip_drag(
        &mut self,
        mut drag: UnderlayGripDrag,
        target: Option<(Underlay, [f64; 2])>,
    ) {
        // A click on a grip, not a drag, takes it up; a click where it was taken puts it
        // back unchanged (Peťo #16414 bod 5).
        if drag.start.distance(drag.cursor) < GRIP_HALF_SIDE {
            if !drag.taken {
                drag.taken = true;
                self.gesture.drag.open(drag);
                self.digest = self.catalog.text("digest-underlay-grip-taken");
            }
            return;
        }
        if let Some((found, point)) = target {
            self.apply_underlay_grip(drag, &found, point);
        }
    }

    /// The drawing of a dragged grip and the point of the document under the pointer, as a
    /// click snaps it.
    pub(super) fn underlay_grip_target(
        &self,
        drag: &UnderlayGripDrag,
        rect: Rect,
    ) -> Option<(Underlay, [f64; 2])> {
        let found = self.document.current().underlay(drag.underlay).cloned()?;
        let height_mm = found.plan_height().unwrap_or(0.0);
        let point = self.measurement_point_at_screen(drag.cursor, rect, height_mm)?;
        let pointer = [point.x, point.y];
        let point = match drag.grip {
            // It goes round its circle, so Ortho, straight along an axis, is not for it.
            UnderlayGrip::ArcEnd { at, center } => {
                found.to_document(on_circle(at, center, found.to_local(pointer)))
            }
            grip => self.ortho_grip_point(found.to_document(grip.at()), pointer),
        };
        Some((found, point))
    }

    /// Where on the screen the grip of `drag` would be let go: at the point it snaps to, with
    /// Ortho on straight from where it was (R1223og-UL-6), or round its circle.
    pub(crate) fn underlay_grip_goes_to(&self, drag: &UnderlayGripDrag, rect: Rect) -> Pos2 {
        self.underlay_grip_target(drag, rect)
            .and_then(|(found, point)| {
                self.underlay_point_on_screen(drag.underlay, found.to_local(point), rect)
            })
            .unwrap_or(drag.cursor)
    }

    /// A value typed while a grip is dragged: a distance takes the grip that far from where
    /// it was, the way the pointer has taken it, an offset by that much along the document's
    /// axes; a point on a circle takes only a distance, the circle's new radius or how far
    /// round it. One Undo step, as a drag let go.
    pub(crate) fn apply_typed_underlay_grip(&mut self) -> bool {
        let Some(drag) = self.gesture.drag.get::<UnderlayGripDrag>().copied() else {
            return false;
        };
        let round = drag.grip.follows_circle();
        let typed = parse_offset(&self.value_box.input, self.window.decimal)
            .filter(|typed| !round || matches!(typed, TypedOffset::Distance(_)));
        let distance_mm = match typed {
            Some(TypedOffset::Distance(distance_mm)) => distance_mm,
            Some(TypedOffset::InPlane([x, y]) | TypedOffset::InSpace([x, y, 0.0])) => {
                return self.offset_underlay_grip(drag, [x, y]);
            }
            Some(TypedOffset::InSpace(_)) | None => {
                self.digest = self.catalog.text(if round {
                    "digest-sketch-invalid-length"
                } else {
                    "digest-offset-invalid"
                });
                return false;
            }
        };
        let target = self
            .camera
            .viewport_rect
            .and_then(|rect| self.underlay_grip_target(&drag, rect));
        let placed = target.and_then(|(found, pointer)| {
            let from = found.to_document(grip_origin(drag.grip));
            let way = [pointer[0] - from[0], pointer[1] - from[1]];
            let shown = way[0].hypot(way[1]);
            (shown >= 0.01 && distance_mm.abs() >= 0.01).then(|| {
                let reach = distance_mm / shown;
                let point = [from[0] + way[0] * reach, from[1] + way[1] * reach];
                (found, pointer, point)
            })
        });
        let Some((found, pointer, mut point)) = placed else {
            self.digest = self.catalog.text("digest-move-direction-missing");
            return false;
        };
        if let UnderlayGrip::ArcEnd { at, center } = drag.grip {
            let way = found.to_local(pointer);
            let Some(end) = along_circle(at, center, way, distance_mm / found.scale()) else {
                self.digest = self.catalog.text("digest-underlay-arc-end-too-far");
                return false;
            };
            point = found.to_document(end);
        }
        self.gesture.drag.remove::<UnderlayGripDrag>();
        self.apply_underlay_grip(drag, &found, point);
        true
    }

    /// Takes the grip of `drag` by `offset` along the document's axes from where it was.
    fn offset_underlay_grip(&mut self, drag: UnderlayGripDrag, offset: [f64; 2]) -> bool {
        let Some(found) = self.document.current().underlay(drag.underlay).cloned() else {
            return false;
        };
        if offset[0].hypot(offset[1]) <= limits::MIN_LENGTH_MM {
            return self.refuse_shape(ShapeRefusal::TooSmall);
        }
        let from = found.to_document(grip_origin(drag.grip));
        self.gesture.drag.remove::<UnderlayGripDrag>();
        let point = [from[0] + offset[0], from[1] + offset[1]];
        self.apply_underlay_grip(drag, &found, point);
        true
    }

    /// The grip of `drag` taken to `point` of the document, in the drawing `found`.
    fn apply_underlay_grip(&mut self, drag: UnderlayGripDrag, found: &Underlay, point: [f64; 2]) {
        match drag.grip {
            UnderlayGrip::End(end_mm) => {
                let to_mm = found.to_local(point);
                self.apply_underlay_line_edit(
                    drag.underlay,
                    drag.object,
                    LineEdit::MoveEnd { end_mm, to_mm },
                    "digest-underlay-line-end-moved",
                );
                self.keep_object_picked(drag.underlay, drag.object);
            }
            UnderlayGrip::ArcEnd { at, .. } => {
                self.move_underlay_arc_end(drag.underlay, drag.object, at, found.to_local(point));
            }
            UnderlayGrip::Middle(at) => {
                let from = found.to_document(at);
                let edit =
                    Transform::from_translation(point[0] - from[0], point[1] - from[1], 0.0).ok();
                self.commit_underlay_objects_edit(drag.underlay, &[drag.object], edit, false);
            }
            UnderlayGrip::Radius { at, center } => {
                let to = found.to_local(point);
                let distance = |p: [f64; 2]| (p[0] - center[0]).hypot(p[1] - center[1]);
                let scale = distance(to) / distance(at);
                let map = (scale.is_finite() && scale > 0.0)
                    .then(|| similarity([0.0, 0.0], 0.0, scale, center, None));
                self.commit_underlay_objects_map(drag.underlay, &[drag.object], map, None);
            }
            UnderlayGrip::Corner { at, .. } | UnderlayGrip::Side { at, .. } => {
                let to = found.to_local(point);
                let (edit, done) = match drag.grip {
                    UnderlayGrip::Corner { .. } => (
                        LineEdit::MoveCorner {
                            corner_mm: at,
                            to_mm: to,
                        },
                        "digest-underlay-corner-moved",
                    ),
                    _ => (
                        LineEdit::MoveSide {
                            side_mm: at,
                            by_mm: [to[0] - at[0], to[1] - at[1]],
                        },
                        "digest-underlay-side-moved",
                    ),
                };
                self.apply_underlay_line_edit(drag.underlay, drag.object, edit, done);
                self.keep_object_picked(drag.underlay, drag.object);
            }
            UnderlayGrip::Dimension { .. }
            | UnderlayGrip::Angular { .. }
            | UnderlayGrip::Radial { .. }
            | UnderlayGrip::Elevation { .. }
            | UnderlayGrip::Leader { .. } => {
                let to_mm = found.to_local(point);
                self.apply_dimension_grip(drag.underlay, drag.object, drag.grip, to_mm);
            }
            UnderlayGrip::HatchCorner { ring, index, at } => {
                let to = found.to_local(point);
                self.move_hatch_corners(drag, ring, &[index], [to[0] - at[0], to[1] - at[1]]);
            }
            UnderlayGrip::HatchSide { ring, index, at } => {
                let to = found.to_local(point);
                let by = [to[0] - at[0], to[1] - at[1]];
                self.move_hatch_corners(drag, ring, &[index, index + 1], by);
            }
        }
    }

    /// Corners `indices` of ring `ring` of the hatch of `drag`, the last one past its end
    /// being its first, moved by `by_mm`, of its lines: the hatch drawn anew in its pattern,
    /// one Undo step. It stays picked; the status line keeps what was done or the reason.
    fn move_hatch_corners(
        &mut self,
        drag: UnderlayGripDrag,
        ring: usize,
        indices: &[usize],
        by_mm: [f64; 2],
    ) {
        let picked = self
            .picked_underlay_hatch()
            .filter(|(underlay, object, hatch, read)| {
                *underlay == drag.underlay
                    && *object == drag.object
                    && (read.is_none() || hatch.pattern.is_some())
            });
        if let Some((_, _, mut hatch, _)) = picked
            && let Some(points) = hatch.rings_mm.get_mut(ring)
        {
            let count = points.len();
            for index in indices {
                let corner = &mut points[index % count];
                *corner = [corner[0] + by_mm[0], corner[1] + by_mm[1]];
            }
            self.rehatch_underlay_object(drag.underlay, drag.object, hatch);
        }
        self.keep_object_picked(drag.underlay, drag.object);
    }

    /// The object `object` of the drawing of `underlay` stays picked after one of its grips
    /// was taken somewhere; the status line keeps what was done or why it was refused
    /// (R1223og-AN-10).
    pub(super) fn keep_object_picked(&mut self, underlay: UnderlayId, object: u32) {
        let digest = std::mem::take(&mut self.digest);
        self.select_underlay(underlay);
        self.selection.pick_underlay_object(object, true);
        self.digest = digest;
    }

    /// The dimension `object` of the drawing of `underlay` drawn anew with `grip` taken to
    /// `to_mm`, of its lines, as far as that grip may go: one Undo step, its new value in
    /// the status line. It stays picked.
    fn apply_dimension_grip(
        &mut self,
        underlay: UnderlayId,
        object: u32,
        grip: UnderlayGrip,
        to_mm: [f64; 2],
    ) {
        let mut value = String::new();
        let mut now = object;
        let edited =
            self.edit_underlay_drawing(underlay, FindRegions::OffUiThread, |snapshot, lines| {
                let found = (snapshot.underlay(underlay))
                    .ok_or(UnderlayObjectError::NotADimension(object))?;
                let edits = &found.edits;
                let not_one = || UnderlayObjectError::NotADimension(object);
                match grip {
                    UnderlayGrip::Angular { grip, .. } => {
                        let dimension = (lines.angular_dimension(edits, object))
                            .ok_or_else(not_one)?
                            .with_grip_at(grip, to_mm);
                        value = dimension.text();
                        plan_underlay_angular_dimension_edit(
                            snapshot, underlay, lines, object, dimension,
                        )
                    }
                    UnderlayGrip::Radial { grip, .. } => {
                        let dimension = (lines.radial_dimension(edits, object))
                            .ok_or_else(not_one)?
                            .with_grip_at(grip, to_mm);
                        value = dimension.text();
                        plan_underlay_radial_dimension_edit(
                            snapshot, underlay, lines, object, dimension,
                        )
                    }
                    UnderlayGrip::Elevation { grip, .. } => {
                        let mark = (lines.elevation_mark(edits, object, found.scale()))
                            .ok_or_else(not_one)?
                            .with_grip_at(grip, to_mm);
                        value = mark.text();
                        plan_underlay_elevation_mark_edit(snapshot, underlay, lines, object, mark)
                    }
                    UnderlayGrip::Leader { index, .. } => {
                        let leader = (lines.leader(edits, object))
                            .ok_or(UnderlayObjectError::NotALeader(object))?
                            .with_grip_at(index, to_mm);
                        value = super::underlay_leader_tool::first_line(&leader.text);
                        plan_underlay_leader_edit(snapshot, underlay, lines, object, leader)
                    }
                    UnderlayGrip::Dimension { grip, .. } => {
                        let dimension = (lines.linear_dimension(edits, object))
                            .ok_or_else(not_one)?
                            .with_grip_at(grip, to_mm);
                        value = dimension.text();
                        plan_underlay_dimension_edit(snapshot, underlay, lines, object, dimension)
                    }
                    _ => Err(not_one()),
                }
            });
        match edited {
            Err(UnderlayEditError::FindingRegions(batch)) => {
                self.await_followed_regions(batch, move |app| {
                    app.apply_dimension_grip(underlay, object, grip, to_mm);
                });
            }
            Ok(changes) => {
                now = changes.now(object);
                let done = if matches!(grip, UnderlayGrip::Leader { .. }) {
                    "digest-underlay-leader-edited"
                } else {
                    "digest-underlay-dimension-edited"
                };
                self.digest = self
                    .catalog
                    .format(done, &BTreeMap::from([("value", value)]))
                    + &self.followed_note(&changes);
            }
            Err(error) => {
                self.digest = self.catalog.format(
                    "digest-underlay-edit-failed",
                    &BTreeMap::from([("reason", error.to_string())]),
                );
            }
        }
        self.keep_object_picked(underlay, now);
    }

    /// While the whole object is moved by its middle grip (Peťo #16414 bod 5): where it was,
    /// faded to a ghost, and where it goes, in `stroke`.
    fn paint_moved_object_ghost(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        (underlay, object): (UnderlayId, u32),
        shift: Vec2,
        stroke: Stroke,
    ) {
        let snapshot = self.document.current();
        let Some(found) = snapshot.underlay(underlay) else {
            return;
        };
        let Some(lines) = self.cached_underlay_lines(found) else {
            return;
        };
        let backdrop = self.palette().viewport_inner;
        let fade = Stroke::new(
            4.0_f32,
            Color32::from_rgba_unmultiplied(backdrop.r(), backdrop.g(), backdrop.b(), 170),
        );
        for polyline in ObjectIndex::new(&lines).own_polylines(object) {
            let on_screen = (polyline.iter())
                .filter_map(|at| self.underlay_point_on_screen(underlay, *at, rect))
                .collect::<Vec<_>>();
            painter.add(egui::Shape::line(on_screen.clone(), fade));
            let moved = on_screen.into_iter().map(|at| at + shift).collect();
            painter.add(egui::Shape::line(moved, stroke));
        }
    }

    /// Draws the grips of the picked object as green squares, and the line a dragged grip
    /// would leave.
    pub(crate) fn paint_underlay_grips(&self, painter: &egui::Painter, rect: Rect) {
        let Some((underlay, object, grips)) = self.underlay_grips() else {
            return;
        };
        let painter = painter.with_clip_rect(rect);
        let green = Color32::from_rgb(40, 190, 70);
        if let Some(drag) = self.gesture.drag.get::<UnderlayGripDrag>() {
            let stroke = Stroke::new(1.5_f32, green);
            let goes_to = self.underlay_grip_goes_to(drag, rect);
            let shift = self
                .underlay_point_on_screen(underlay, drag.grip.at(), rect)
                .map_or(goes_to - drag.start, |from| goes_to - from);
            if matches!(drag.grip, UnderlayGrip::Middle(_)) {
                self.paint_moved_object_ghost(&painter, rect, (underlay, object), shift, stroke);
            }
            match drag.grip {
                UnderlayGrip::ArcEnd { .. } | UnderlayGrip::Radius { .. }
                    if self.paint_dragged_arc(&painter, rect, drag, stroke) => {}
                UnderlayGrip::End(end) => {
                    for other in grips.iter().filter_map(|grip| match grip {
                        UnderlayGrip::End(at) if *at != end => Some(*at),
                        _ => None,
                    }) {
                        if let Some(from) = self.underlay_point_on_screen(underlay, other, rect) {
                            painter.line_segment([from, goes_to], stroke);
                        }
                    }
                }
                UnderlayGrip::Middle(at)
                | UnderlayGrip::ArcEnd { at, .. }
                | UnderlayGrip::Dimension { at, .. }
                | UnderlayGrip::Angular { at, .. }
                | UnderlayGrip::Radial { at, .. }
                | UnderlayGrip::Elevation { at, .. }
                | UnderlayGrip::Leader { at, .. } => {
                    if let Some(from) = self.underlay_point_on_screen(underlay, at, rect) {
                        painter.line_segment([from, goes_to], stroke);
                    }
                }
                UnderlayGrip::Radius { center, .. } => {
                    if let Some(center) = self.underlay_point_on_screen(underlay, center, rect) {
                        painter.circle_stroke(center, center.distance(goes_to), stroke);
                    }
                }
                UnderlayGrip::Corner { index, .. } | UnderlayGrip::Side { index, .. } => {
                    // The corners are the corner grips, in order; a closed polyline has as
                    // many sides as corners.
                    let mut corners = grips
                        .iter()
                        .filter_map(|grip| match grip {
                            UnderlayGrip::Corner { at, .. } => {
                                self.underlay_point_on_screen(underlay, *at, rect)
                            }
                            _ => None,
                        })
                        .collect::<Vec<_>>();
                    let count = corners.len();
                    let sides = grips
                        .iter()
                        .filter(|grip| matches!(grip, UnderlayGrip::Side { .. }))
                        .count();
                    let moved = match drag.grip {
                        UnderlayGrip::Corner { .. } => vec![index],
                        _ => vec![index, (index + 1) % count.max(1)],
                    };
                    for corner in moved {
                        if let Some(point) = corners.get_mut(corner) {
                            *point += shift;
                        }
                    }
                    if sides == count
                        && let Some(&first) = corners.first()
                    {
                        corners.push(first);
                    }
                    painter.add(egui::Shape::line(corners, stroke));
                }
                UnderlayGrip::HatchCorner { ring, index, .. }
                | UnderlayGrip::HatchSide { ring, index, .. } => {
                    // The ring the grip is of, closed, with the corners it moves where they
                    // go.
                    let mut corners = grips
                        .iter()
                        .filter_map(|grip| match *grip {
                            UnderlayGrip::HatchCorner { at, ring: of, .. } if of == ring => {
                                self.underlay_point_on_screen(underlay, at, rect)
                            }
                            _ => None,
                        })
                        .collect::<Vec<_>>();
                    let count = corners.len().max(1);
                    let moved = match drag.grip {
                        UnderlayGrip::HatchSide { .. } => vec![index, (index + 1) % count],
                        _ => vec![index],
                    };
                    for corner in moved {
                        if let Some(point) = corners.get_mut(corner) {
                            *point += shift;
                        }
                    }
                    if let Some(&first) = corners.first() {
                        corners.push(first);
                    }
                    painter.add(egui::Shape::line(corners, stroke));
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
