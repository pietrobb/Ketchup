//! A way is a direction through the point a line, the ends of an arc, a move or a measurement
//! start from: an axis, or parallel or square to the edge pointed at last. Near a way the
//! next point lies exactly on it (R1223og-SN-G1, MV-G4), and stops level with the corner
//! pointed at last. Shift holds the way shown, an arrow key pins an axis. With no way a point
//! drawn stops level with that corner along the plane.
//!
//! The way is found once in a frame, before a press is handled, so a click takes the point
//! that was shown.
use super::loose_edges::EdgeCurve;
use super::underlay_snapping::underlay_of;
use crate::*;

/// How near a way, in points, the pointer takes it, and how far it keeps the one shown.
const REACH: f32 = 8.0;
const KEEP: f32 = 12.0;
/// So near the start, in points, no way is shown.
const AT_START: f32 = 12.0;
/// So far from the start, in points, the way Shift holds is settled when it was down already
/// at the start: nearer it still follows the pointer.
const SETTLED: f32 = 36.0;
/// Ways this near each other on screen, in points, are told apart by the plane drawn in.
const SAME_PLACE: f32 = 1.0;
/// A pointer moved less than this, in points, rests.
const RESTS: f32 = 2.0;
/// The cosine of the angle to the line of sight from which on a way points into the view.
const END_ON: f64 = 0.995;

/// The straight edge pointed at last, or the one the chain goes on from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct KnownEdge {
    pub(crate) ends: [Vec3; 2],
    /// It stands for the end of an arc and touches it there.
    of_arc: bool,
}

/// What a way runs along.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum WayName {
    Axis(Axis),
    /// An axis of the sloped plane drawn in.
    Plane,
    Parallel(KnownEdge),
    Square(KnownEdge),
}

impl WayName {
    pub(crate) fn edge(&self) -> Option<KnownEdge> {
        match self {
            Self::Parallel(edge) | Self::Square(edge) => Some(*edge),
            Self::Axis(_) | Self::Plane => None,
        }
    }

    pub(crate) fn text_key(&self) -> &'static str {
        match self {
            Self::Axis(axis) => axis_name_key(*axis),
            Self::Plane => "way-plane",
            Self::Parallel(edge) if edge.of_arc => "way-on-from-arc",
            Self::Parallel(_) => "way-parallel",
            Self::Square(_) => "way-square",
        }
    }
}

/// The ways found and held for the point being placed.
#[derive(Default)]
pub(crate) struct Directions {
    shown: Option<Shown>,
    held: Option<Held>,
    /// Shift is down since before there was a way to hold.
    unsettled: bool,
    edge: Option<KnownEdge>,
    /// The corner, middle or centre pointed at last, and what it is of.
    corner: Option<(Vec3, SelectionId)>,
    /// Where the point is level with `corner`, for the pointer there.
    level: Option<(Pos2, Vec3)>,
    /// Where `edge` and `corner` were pointed at: with which tool and in which document. They
    /// count there until the shape, the move or the measurement ends.
    seen: Option<(ActiveTool, (DocumentId, u64))>,
    started: bool,
    /// Where the pointer was when a click ended a line on a way, and that end.
    clicked: Option<(Pos2, Vec3)>,
}

/// The way the pointer is near, and where the point goes on it.
#[derive(Clone, Copy)]
struct Shown {
    way: Way,
    point: Vec3,
    pointer: Pos2,
}

/// What Shift holds from `start` on.
#[derive(Clone, Copy)]
struct Held {
    start: Vec3,
    /// What was shown when Shift went down; without a way, straight along the nearest axis.
    shown: Option<Shown>,
    /// Where the pointer was then, until it moves: a character typed there needed Shift.
    pressed_at: Option<Pos2>,
    /// Where the pointer was when Shift was let go: the way stays until it moves, for a
    /// length to be typed.
    released_at: Option<Pos2>,
}

impl Held {
    fn way(&self) -> Option<Way> {
        self.shown.map(|shown| shown.way)
    }
}

impl Directions {
    /// Nothing is found while the view turns.
    pub(crate) fn hide(&mut self) {
        self.shown = None;
        self.level = None;
    }

    /// The chain goes on from the end of `edge`, whose ways count until another edge is
    /// pointed at; `document` is the one with the edge in it.
    pub(crate) fn go_on_from(&mut self, edge: EdgeCurve, document: (DocumentId, u64)) {
        self.clicked = (self.shown)
            .filter(|shown| shown.point == edge.ends[1])
            .map(|shown| (shown.pointer, shown.point));
        self.edge = edge
            .last_way()
            .map(|(ends, of_arc)| KnownEdge { ends, of_arc });
        self.seen = self.seen.map(|(tool, _)| (tool, document));
    }

    /// The chain goes on with `tool`.
    pub(crate) fn go_on_with(&mut self, tool: ActiveTool) {
        self.seen = self.seen.map(|(_, document)| (tool, document));
    }

    fn held_from(&self, start: Vec3) -> Option<Held> {
        self.held.filter(|held| held.start == start)
    }

    /// Whether Shift went down with no way shown from `start`.
    pub(crate) fn straight_from(&self, start: Vec3) -> bool {
        self.held_from(start)
            .is_some_and(|held| held.shown.is_none())
    }

    #[cfg(test)]
    pub(crate) fn go_straight_from(&mut self, start: Vec3) {
        self.held = Some(Held {
            start,
            shown: None,
            pressed_at: None,
            released_at: None,
        });
    }
}

/// What the pointer points at.
struct Aim {
    pointer: Pos2,
    rect: Rect,
    ray: Ray,
    /// The straight edge the marked point lies on.
    known: Option<KnownEdge>,
    /// The same with the edge itself marked, not its middle.
    edge: Option<MarkedEdge>,
    /// The face there, for Measure, which reads faces.
    face: Option<FacePointedAt>,
}

enum FacePointedAt {
    Flat { point: Vec3, normal: Vec3 },
    Curved,
}

struct MarkedEdge {
    ends: [Vec3; 2],
    point: Vec3,
    /// From the pointer, in points.
    away: f32,
}

/// The plane a point is placed in, and whether it cannot leave it.
struct PlaneOfWays {
    frame: WorkplaneFrame,
    bound: bool,
}

/// The line through `start` in the direction `unit`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Way {
    pub(crate) start: Vec3,
    pub(crate) unit: Vec3,
    pub(crate) name: WayName,
}

impl Way {
    pub(crate) fn along(start: Vec3, axis: Axis) -> Self {
        Self {
            start,
            unit: axis_direction(axis),
            name: WayName::Axis(axis),
        }
    }

    pub(crate) fn at(&self, travel: f64) -> Vec3 {
        self.start + self.unit * travel
    }

    /// How far along the way `point` lies.
    pub(crate) fn travel(&self, point: Vec3) -> f64 {
        dot(point - self.start, self.unit)
    }

    /// Where `point` falls on the way.
    pub(crate) fn foot(&self, point: Vec3) -> Vec3 {
        self.at(self.travel(point))
    }

    /// Where the way meets the straight edge between `ends`.
    fn meets(&self, ends: [Vec3; 2]) -> Option<Vec3> {
        let along = Ray {
            origin: ends[0],
            direction: (ends[1] - ends[0]).normalized()?,
        };
        self.under(&along).filter(|point| is_on_edge(ends, *point))
    }

    /// Where the way crosses `other`.
    fn crosses(&self, other: &Self) -> Option<Vec3> {
        let other_ray = Ray {
            origin: other.start,
            direction: other.unit,
        };
        self.under(&other_ray)
            .filter(|point| other.runs_through(*point))
    }

    pub(crate) fn runs_through(&self, point: Vec3) -> bool {
        length(point - self.foot(point)) <= DEFAULT_LINEAR_TOLERANCE_MM
    }

    /// Where the pointer is on the way, `None` when it points into the view.
    pub(crate) fn under(&self, ray: &Ray) -> Option<Vec3> {
        travel_along(ray, self.start, self.unit).map(|travel| self.at(travel))
    }
}

impl KetchupApp {
    /// The start of what a way can be found for.
    pub(crate) fn way_start(&self) -> Option<Vec3> {
        let sketch = &self.gesture.sketch;
        match self.active_tool {
            ActiveTool::Line => sketch.start,
            // The ends of an arc; its bulge has no direction.
            ActiveTool::Arc => sketch.start.filter(|_| sketch.end.is_none()),
            ActiveTool::Measure => self.measure_anchor(),
            ActiveTool::Move => self
                .move_session()
                .map(|(drag, _)| drag.pointer_start_world),
            _ => None,
        }
    }

    /// The axis an arrow key pinned, through the start of the line, the first point measured
    /// or the point grabbed.
    fn pinned_way(&self) -> Option<Way> {
        let (start, axis) = match self.active_tool {
            ActiveTool::Line => {
                let sketch = &self.gesture.sketch;
                sketch.start.zip(sketch.axis_lock)
            }
            ActiveTool::Measure => self.measure_anchor().zip(self.measure_axis_lock()),
            ActiveTool::Move => self
                .move_session()
                .and_then(|(drag, _)| Some((drag.pointer_start_world, drag.axis?))),
            _ => None,
        }?;
        Some(Way::along(start, axis))
    }

    /// The way the point being placed is held to: a pinned axis, or the way Shift holds.
    pub(crate) fn locked_way(&self) -> Option<Way> {
        self.pinned_way().or_else(|| {
            let start = self.way_start()?;
            self.gesture.directions.held_from(start)?.way()
        })
    }

    /// Whether Shift keeps the point straight along the axis nearest to the pointer: it went
    /// down with no way shown.
    pub(crate) fn goes_straight(&self) -> bool {
        self.pinned_way().is_none()
            && (self.way_start()).is_some_and(|start| self.gesture.directions.straight_from(start))
    }

    /// Takes and lets go the way with Shift. Digits that need Shift do not count: they never
    /// change the way of the value typed.
    pub(crate) fn hold_way(&mut self, ui: &egui::Ui) {
        let (shift, pointer) = ui.input(|input| (input.modifiers.shift, input.pointer.hover_pos()));
        let typing = self.value_box_is_being_typed_into(ui.ctx());
        let snapshot = self.document.current();
        let seen = (
            self.active_tool,
            (snapshot.document_id(), snapshot.revision_id()),
        );
        let started = self.way_start().or(self.gesture.sketch.start).is_some();
        let directions = &mut self.gesture.directions;
        if directions.seen != Some(seen) || (directions.started && !started) {
            directions.edge = None;
            directions.corner = None;
        }
        directions.seen = Some(seen);
        directions.started = started;
        let start = self.way_start().filter(|_| self.pinned_way().is_none());
        let at_start = start.is_some_and(|start| self.is_at_start(start, pointer));
        let directions = &mut self.gesture.directions;
        directions.unsettled &= shift && !typing;
        let Some(start) = start else {
            directions.held = None;
            return;
        };
        directions.held = directions.held_from(start);
        let moved = |from: Pos2| pointer.is_some_and(|to| to.distance(from) >= RESTS);
        if let Some(held) = &mut directions.held {
            // A hand that rests is not quite still: straight along an axis is meant only when
            // the pointer went on with Shift down.
            let went_on = |from: Pos2| {
                let reach = if held.shown.is_some() {
                    RESTS
                } else {
                    AT_START
                };
                pointer.is_some_and(|to| to.distance(from) >= reach)
            };
            if typing && shift && held.pressed_at.is_some() {
                // The way shown is kept as if Shift had not gone down.
                directions.shown = held.shown;
                directions.held = None;
            } else if !typing && !shift && held.released_at.is_some_and(moved) {
                directions.held = None;
            } else {
                held.pressed_at = held.pressed_at.filter(|from| !went_on(*from));
                if shift {
                    held.released_at = None;
                } else {
                    held.released_at = held.released_at.or(pointer);
                }
            }
        } else if shift && !typing {
            let shown = directions.shown.filter(|shown| shown.way.start == start);
            if shown.is_none() && at_start {
                // Nothing is shown there: what to hold is found on the way out.
                directions.unsettled = true;
                return;
            }
            directions.held = Some(Held {
                start,
                shown,
                pressed_at: pointer,
                released_at: None,
            });
        }
    }

    /// Whether the pointer is so near `start` that no way is shown.
    fn is_at_start(&self, start: Vec3, pointer: Option<Pos2>) -> bool {
        (pointer.zip(self.camera.viewport_rect))
            .is_some_and(|(at, rect)| self.project(start, rect).distance(at) < AT_START)
    }

    /// Finds the way the pointer is near; the last thing the hover of a frame does.
    pub(crate) fn infer_way(&mut self, pointer: Option<Pos2>, rect: Rect) {
        let last = self.gesture.directions.shown.take();
        self.gesture.directions.level = None;
        let takes_ways = matches!(
            self.active_tool,
            ActiveTool::Line | ActiveTool::Arc | ActiveTool::Move | ActiveTool::Measure
        );
        let used = (takes_ways || self.draws_shape()) && self.face_workflow.snaps_enabled();
        let Some(aim) = (pointer.filter(|_| used)).and_then(|pointer| self.aim(pointer, rect))
        else {
            return;
        };
        if let Some(snap) = &self.hover.snap
            && matches!(
                snap.kind,
                SnapKind::Endpoint | SnapKind::Intersection | SnapKind::Midpoint | SnapKind::Center
            )
        {
            self.gesture.directions.corner = Some((snap.position_mm, snap.reference.clone()));
        }
        if takes_ways {
            if self.gesture.directions.unsettled {
                self.settle_way(&aim, last);
            } else {
                self.take_way(&aim, last);
            }
        }
        if self.draws_shape() {
            let level = self.level_with_corner(&aim);
            self.gesture.directions.level = level.map(|point| (aim.pointer, point));
        }
    }

    /// [`Self::take_way`] with Shift down since the start: the way found is held from then
    /// on, or with none the nearest axis, but until the pointer is well off the start another
    /// one is taken as soon as the pointer is near it.
    fn settle_way(&mut self, aim: &Aim, last: Option<Shown>) {
        let Some(start) = self.way_start().filter(|_| self.pinned_way().is_none()) else {
            return;
        };
        self.gesture.directions.held = None;
        self.take_way(aim, last);
        let away = self.project(start, aim.rect).distance(aim.pointer);
        if away < AT_START {
            return;
        }
        let directions = &mut self.gesture.directions;
        directions.unsettled = away < SETTLED;
        directions.held = Some(Held {
            start,
            shown: directions.shown,
            pressed_at: None,
            released_at: None,
        });
    }

    fn take_way(&mut self, aim: &Aim, last: Option<Shown>) {
        let last = last.map(|shown| shown.way);
        let mut shown = self.way_at(aim, last);
        // Going along or square to one edge, another one crossed there does not count.
        let by_edge = shown.is_some_and(|shown| shown.way.name.edge().is_some());
        if !by_edge && aim.known.is_some() && aim.known != self.gesture.directions.edge {
            self.gesture.directions.edge = aim.known;
            shown = self.way_at(aim, last);
        }
        self.gesture.directions.shown = shown;
        // The mark of an edge shows the point taken: where the way crosses the edge, or none.
        if let Some(shown) = shown
            && let Some(snap) = &mut self.hover.snap
            && snap.kind == SnapKind::Edge
        {
            let on_edge = |edge: &MarkedEdge| is_on_edge(edge.ends, shown.point);
            if aim.edge.as_ref().is_some_and(on_edge) {
                snap.position_mm = shown.point;
            } else {
                self.hover.snap = None;
            }
        }
    }

    /// The way the pointer is near, unless the point being placed is held to another one.
    fn way_at(&self, aim: &Aim, last: Option<Way>) -> Option<Shown> {
        let start = self.way_start()?;
        // Ortho squares nothing else.
        let ortho =
            self.window.ortho && matches!(self.active_tool, ActiveTool::Line | ActiveTool::Move);
        if ortho
            || self.pinned_way().is_some()
            || self.gesture.directions.held_from(start).is_some()
            || self.project(start, aim.rect).distance(aim.pointer) < AT_START
            // There a typed length still corrects the line before.
            || self.rests_at_drawn_edge(aim.pointer)
        {
            return None;
        }
        self.nearest_way(start, aim, last)
    }

    fn aim(&self, pointer: Pos2, rect: Rect) -> Option<Aim> {
        let snap = self.hover.snap.as_ref();
        let known = snap.and_then(|snap| {
            Some(KnownEdge {
                ends: self.segment_at(snap, rect)?,
                of_arc: false,
            })
        });
        let edge = (snap.filter(|snap| snap.kind == SnapKind::Edge)).and_then(|snap| {
            Some(MarkedEdge {
                ends: known?.ends,
                point: snap.position_mm,
                away: self.project(snap.position_mm, rect).distance(pointer),
            })
        });
        Some(Aim {
            pointer,
            rect,
            ray: self.view_ray(pointer, rect)?,
            known,
            edge,
            face: (self.active_tool == ActiveTool::Measure)
                .then(|| self.face_hit_at_screen(pointer, rect))
                .flatten()
                .map(|hit| match self.flat_face_of(&hit) {
                    Some(_) => FacePointedAt::Flat {
                        point: hit.point,
                        normal: hit.normal,
                    },
                    None => FacePointedAt::Curved,
                }),
        })
    }

    fn plane_of_ways(&self, start: Vec3, aim: &Aim) -> PlaneOfWays {
        if self.underlay_draw_target().is_some() {
            return PlaneOfWays {
                frame: WorkplaneFrame::principal(PrincipalPlane::Xy),
                bound: true,
            };
        }
        if self.draws_shape() {
            let frame = self.drawing_frame(Some(start));
            return PlaneOfWays {
                frame,
                bound: self.active_tool == ActiveTool::Arc || self.draws_on_face(frame, aim),
            };
        }
        // A drawing cannot leave its plane, and an opening stays in the face it is in.
        let own_axes = self.move_session().and_then(|(drag, _)| {
            if let Some(hole) = &drag.profile_target {
                let axes = [hole.world_x_axis, hole.world_y_axis].map(Vec3::normalized);
                return axes[0].zip(axes[1]);
            }
            let snapshot = self.document.current();
            let drawing = snapshot.underlay(underlay_of(&drag.selection)?)?;
            let (x, y, _) = drawing.view.plane.axes();
            Some((Vec3::from(x), Vec3::from(y)))
        });
        match own_axes {
            Some((x, y)) => PlaneOfWays {
                frame: WorkplaneFrame {
                    origin_mm: start.to_array(),
                    x_axis: x.to_array(),
                    y_axis: y.to_array(),
                    normal: cross(x, y).to_array(),
                },
                bound: true,
            },
            None => PlaneOfWays {
                frame: self.plane_beside_parts(),
                bound: false,
            },
        }
    }

    /// Whether the line was begun freely on a face and the pointer is still over it: it is
    /// drawn on the face then, though an axis out of the face may lie as near on screen.
    fn draws_on_face(&self, frame: WorkplaneFrame, aim: &Aim) -> bool {
        let sketch = &self.gesture.sketch;
        !sketch.start_on_edge
            && sketch.plane.is_some_and(|plane| plane.on_face)
            && (self.face_hit_at_screen(aim.pointer, aim.rect))
                .is_some_and(|hit| drawing_plane::point_in_frame(hit.point, frame))
    }

    /// The corner pointed at last, unless it is one of what is being moved: that is not where
    /// it was any more.
    fn known_corner(&self) -> Option<Vec3> {
        let (corner, of) = self.gesture.directions.corner.as_ref()?;
        let goes_along = self.move_session().is_some_and(|(drag, _)| {
            !drag.copy
                && drag.profile_target.is_none()
                && match underlay_of(of) {
                    Some(drawing) => underlay_of(&drag.selection) == Some(drawing),
                    None => self.move_drag_applies_to_path(drag, &of.instance_path),
                }
        });
        (!goes_along).then_some(*corner)
    }

    /// The ways through `start` the pointer may take.
    fn ways_from(&self, start: Vec3, plane: &PlaneOfWays) -> Vec<Way> {
        let mut ways = [Axis::X, Axis::Y, Axis::Z]
            .map(|axis| Way::along(start, axis))
            .to_vec();
        let mut add = |unit: Vec3, name: WayName| {
            if ways.iter().all(|way| !same_line(way.unit, unit)) {
                ways.push(Way { start, unit, name });
            }
        };
        if is_sloped(plane.frame) {
            add(plane.frame.x_axis.into(), WayName::Plane);
            add(plane.frame.y_axis.into(), WayName::Plane);
        }
        if let Some(edge) = self.gesture.directions.edge
            && let Some(along) = (edge.ends[1] - edge.ends[0]).normalized()
        {
            add(along, WayName::Parallel(edge));
            let normal = Vec3::from(plane.frame.normal);
            if let Some(square) = cross(normal, along).normalized() {
                add(square, WayName::Square(edge));
            }
        }
        if plane.bound || self.draws_shape() {
            let normal = Vec3::from(plane.frame.normal);
            for way in (ways.iter_mut()).filter(|way| lies_in(way.unit, plane.frame)) {
                // Not a hair out of the plane, which far along the way is too much for it.
                if let Some(unit) = (way.unit - normal * dot(way.unit, normal)).normalized() {
                    way.unit = unit;
                }
            }
        }
        ways.retain(|way| !plane.bound || lies_in(way.unit, plane.frame));
        ways
    }

    /// The way nearest to the pointer within reach; of ways in one place on screen the one
    /// in the plane drawn in, then an axis.
    fn nearest_way(&self, start: Vec3, aim: &Aim, last: Option<Way>) -> Option<Shown> {
        let plane = self.plane_of_ways(start, aim);
        let near = (self.ways_from(start, &plane).into_iter())
            .filter(|way| dot(way.unit, aim.ray.direction).abs() <= END_ON)
            .filter_map(|way| {
                let on_way = way.under(&aim.ray)?;
                let away = self.project(on_way, aim.rect).distance(aim.pointer);
                let reach = if last == Some(way) { KEEP } else { REACH };
                let seen = dot(on_way - aim.ray.origin, aim.ray.direction) > 0.0;
                if !seen || away > reach {
                    return None;
                }
                let point = self.way_point(&way, on_way, away, aim)?;
                (way.travel(point).abs() > limits::MIN_LENGTH_MM).then_some((away, way, point))
            })
            .collect::<Vec<_>>();
        let nearest = (near.iter().map(|(away, ..)| *away)).min_by(f32::total_cmp)?;
        (near.into_iter())
            .filter(|(away, ..)| *away <= nearest + SAME_PLACE)
            .min_by(|(a_away, a, _), (b_away, b, _)| {
                let rank = |way: &Way| {
                    let axis = matches!(way.name, WayName::Axis(_));
                    (!lies_in(way.unit, plane.frame), !axis)
                };
                (rank(a).cmp(&rank(b))).then_with(|| a_away.total_cmp(b_away))
            })
            .map(|(_, way, point)| Shown {
                way,
                point,
                pointer: aim.pointer,
            })
    }

    /// Where the pointer puts the point on `way`: level with the corner pointed at last, where
    /// the way crosses the marked edge, an axis of the model or the face pointed at, else
    /// `on_way`, `away` from the pointer. `None` nearer to an edge the way does not meet, and
    /// in front of a face, which is what is pointed at.
    fn way_point(&self, way: &Way, on_way: Vec3, away: f32, aim: &Aim) -> Option<Vec3> {
        let near = |point: &Vec3| self.project(*point, aim.rect).distance(aim.pointer) <= REACH;
        let on_face = |point: Vec3| match aim.face {
            None => true,
            Some(FacePointedAt::Curved) => false,
            Some(FacePointedAt::Flat { point: at, normal }) => {
                dot(point - at, normal).abs() <= DEFAULT_LINEAR_TOLERANCE_MM
            }
        };
        let goes_on = |point: &Vec3| way.travel(*point).abs() > limits::MIN_LENGTH_MM;
        if let Some(foot) = (self.known_corner().map(|corner| way.foot(corner)))
            .filter(|foot| goes_on(foot) && near(foot) && on_face(*foot))
        {
            return Some(foot);
        }
        if let Some(edge) = &aim.edge {
            if let Some(point) = way.meets(edge.ends).filter(near) {
                return Some(point);
            }
            if edge.away < away && !way.runs_through(edge.point) {
                return None;
            }
        }
        // Measure has no use for the axes.
        if self.active_tool != ActiveTool::Measure
            && let Some(point) = [Axis::X, Axis::Y, Axis::Z]
                .into_iter()
                .filter_map(|axis| way.crosses(&Way::along(Vec3::ZERO, axis)))
                .filter(|point| goes_on(point) && near(point))
                .find(|point| !self.hidden_from_drawing(*point, aim.pointer, aim.rect))
        {
            return Some(point);
        }
        match aim.face {
            None => Some(on_way),
            Some(FacePointedAt::Curved) => None,
            Some(FacePointedAt::Flat { point, normal }) => {
                let (off, steep) = (dot(way.start - point, normal), dot(way.unit, normal));
                if steep.abs() <= APPROXIMATION {
                    (off.abs() <= DEFAULT_LINEAR_TOLERANCE_MM).then_some(on_way)
                } else {
                    Some(way.at(-off / steep)).filter(near)
                }
            }
        }
    }

    /// The way shown or held that a line from `start` to `end` runs along.
    pub(crate) fn way_of_line(&self, start: Vec3, end: Vec3) -> Option<Way> {
        let directions = &self.gesture.directions;
        (directions.shown.map(|shown| shown.way))
            .or_else(|| directions.held?.way())
            .filter(|way| way.start == start && way.runs_through(end))
    }

    /// Where a point drawn is level with the corner pointed at last, along an axis of the
    /// plane it is drawn in; `None` where something else gives the point.
    fn level_with_corner(&self, aim: &Aim) -> Option<Vec3> {
        let corner = self.known_corner()?;
        let start = self.gesture.sketch.start;
        let marked = (self.hover.snap.as_ref()).is_some_and(|snap| snap.kind != SnapKind::Face);
        if marked
            || self.gesture.directions.shown.is_some()
            || self.locked_way().is_some()
            || self.goes_straight()
            || (self.window.ortho && self.active_tool == ActiveTool::Line && start.is_some())
            || self.rests_at_drawn_edge(aim.pointer)
        {
            return None;
        }
        let frame = (self.underlay_draw_frame())
            .unwrap_or_else(|| self.drawing_input_frame(aim.pointer, aim.rect));
        if !drawing_plane::point_in_frame(corner, frame)
            || (self.seen_datum_snap_at_screen(aim.pointer, aim.rect, self.snapping_frame()))
                .is_some()
        {
            return None;
        }
        [frame.x_axis, frame.y_axis]
            .into_iter()
            .map(|unit| Way {
                start: corner,
                unit: unit.into(),
                name: WayName::Plane,
            })
            // Level with its own first point a shape has no width.
            .filter(|line| start.is_none_or(|start| !line.runs_through(start)))
            .filter_map(|line| {
                let point = line.under(&aim.ray)?;
                let away = self.project(point, aim.rect).distance(aim.pointer);
                (away <= REACH).then_some((away, point))
            })
            .min_by(|(a, _), (b, _)| a.total_cmp(b))
            .map(|(_, point)| point)
    }

    /// The point level with the corner pointed at last, shown at `pointer`.
    pub(crate) fn level_point(&self, pointer: Pos2) -> Option<Vec3> {
        (self.gesture.directions.level)
            .filter(|(shown_at, _)| shown_at.distance(pointer) < RESTS)
            .map(|(_, point)| point)
    }

    /// The corner that says where the point being placed is, and that point.
    pub(crate) fn corner_and_point(&self) -> Option<[Vec3; 2]> {
        if let Some(ends) = (self.locked_way())
            .zip(self.marked_point())
            .map(|(way, marked)| [marked, way.foot(marked)])
        {
            return Some(ends);
        }
        let directions = &self.gesture.directions;
        let corner = self.known_corner()?;
        let sketch = &self.gesture.sketch;
        if let Some((_, point)) = directions.level
            && (sketch.start.is_none() || sketch.cursor == Some(point))
        {
            return Some([corner, point]);
        }
        let point = match self.active_tool {
            ActiveTool::Measure => self.gesture.measure.cursor,
            ActiveTool::Move => {
                (self.move_session()).map(|(drag, _)| drag.pointer_start_world + drag.delta_mm)
            }
            _ => sketch.cursor,
        }?;
        let foot = self.way_of_line(self.way_start()?, point)?.foot(corner);
        (length(foot - point) <= DEFAULT_LINEAR_TOLERANCE_MM).then_some([corner, point])
    }

    /// The point the way shown from `start` gives at `pointer`.
    pub(crate) fn shown_point(&self, start: Vec3, pointer: Pos2, rect: Rect) -> Option<Vec3> {
        let shown = (self.gesture.directions.shown).filter(|shown| shown.way.start == start)?;
        if shown.pointer.distance(pointer) < RESTS {
            return Some(shown.point);
        }
        // Pressed where the pointer was between two frames.
        let on_way = shown.way.under(&self.view_ray(pointer, rect)?)?;
        (self.project(on_way, rect).distance(pointer) <= KEEP).then_some(on_way)
    }

    /// The end `start` of the last line while the pointer still is where it was clicked, beside
    /// it: a second click there draws nothing.
    fn clicked_end(&self, start: Vec3, pointer: Pos2, rect: Rect) -> Option<Vec3> {
        let (at, end) = self.gesture.directions.clicked?;
        (end == start
            && at.distance(pointer) <= REACH
            && self.project(end, rect).distance(pointer) <= KEEP)
            .then_some(end)
    }

    /// The point placed at `pointer` with `snap` found there: a marked point, then the way
    /// shown, then a marked edge.
    pub(crate) fn snapped_or_on_way(
        &self,
        snap: Option<SnapResult>,
        start: Option<Vec3>,
        pointer: Pos2,
        rect: Rect,
    ) -> Option<Vec3> {
        let edge = snap
            .as_ref()
            .is_some_and(|snap| snap.kind == SnapKind::Edge);
        let marked = snap.map(|snap| snap.position_mm);
        let on_way = || {
            self.clicked_end(start?, pointer, rect)
                .or_else(|| self.shown_point(start?, pointer, rect))
        };
        if edge {
            on_way().or(marked)
        } else {
            marked.or_else(on_way)
        }
    }

    /// The point on the locked way: level with `marked`, on a way Shift holds also with the
    /// corner pointed at last, else under the pointer.
    pub(crate) fn on_locked_way(
        &self,
        way: Way,
        marked: Option<Vec3>,
        pointer: Pos2,
        rect: Rect,
    ) -> Option<Vec3> {
        if let Some(marked) = marked {
            return Some(way.foot(marked));
        }
        let point = way.under(&self.view_ray(pointer, rect)?)?;
        let held = self.gesture.directions.held_from(way.start);
        let level = held.and(self.known_corner()).map(|corner| way.foot(corner));
        let near = |foot: &Vec3| {
            way.travel(*foot).abs() > limits::MIN_LENGTH_MM
                && self
                    .project(*foot, rect)
                    .distance(self.project(point, rect))
                    <= REACH
        };
        Some(level.filter(near).unwrap_or(point))
    }

    /// Re-reads a move with no axis pinned: along the way Shift holds, to a marked point,
    /// along the way shown, or across the plane it started on, there along one of the axes of
    /// the plane when `axial`.
    pub(crate) fn track_free_move(
        &self,
        drag: &mut MoveDrag,
        pointer: Pos2,
        rect: Rect,
        axial: bool,
    ) {
        let start = drag.pointer_start_world;
        let target = self.move_target(drag).cloned();
        if let Some(way) = (self.gesture.directions.held_from(start)).and_then(|held| held.way()) {
            let marked = target.map(|snap| snap.position_mm);
            if let Some(point) = self.on_locked_way(way, marked, pointer, rect) {
                drag.delta_mm = point - start;
            }
            return;
        }
        if let Some(point) = self.snapped_or_on_way(target, Some(start), pointer, rect) {
            drag.delta_mm = point - start;
            return;
        }
        let across = underlay_of(&drag.selection)
            .and_then(|id| {
                // A drawing is dragged in its own plane, upright for a view, and takes
                // only the datum points on that plane as targets (UO-69).
                let (x_axis, y_axis, _) = self.document.current().underlay(id)?.view.plane.axes();
                let world = self.screen_to_underlay_plane(id, pointer, rect, Some(start))?;
                let frame = WorkplaneFrame {
                    origin_mm: start.to_array(),
                    x_axis,
                    y_axis,
                    normal: cross(x_axis, y_axis),
                };
                Some((world, [Vec3::from(x_axis), Vec3::from(y_axis)], Some(frame)))
            })
            .or_else(|| self.upright_move_target(drag, pointer, rect))
            .or_else(|| {
                let world = self.screen_to_plane(pointer, rect, drag.plane_z)?;
                Some((world, [Vec3::X, Vec3::Y], None))
            });
        if let Some((world, axes, frame)) = across {
            let delta = continuous_move_delta(start, world, axial, axes);
            drag.delta_mm = if axial {
                delta
            } else {
                self.move_inference_target_at_screen(pointer, rect, frame, start + delta)
                    .map_or(delta, |target| target - start)
            };
        }
    }

    /// The point a shape being drawn takes under the pointer: for a line, or the ends of an
    /// arc, on the locked way, or straight along an axis with Shift, for a line with Ortho too.
    pub(crate) fn sketch_point_at_screen(&self, pointer: Pos2, rect: Rect) -> Option<Vec3> {
        let start = self.way_start();
        if let Some(way) = self.locked_way().filter(|_| start.is_some()) {
            let frame = self.uses_drawing_plane().then(|| self.drawing_frame(start));
            let marked = self.scene_snap_at_screen(pointer, rect, REACH, frame);
            let marked = marked.map(|snap| snap.position_mm);
            return self.on_locked_way(way, marked, pointer, rect);
        }
        let point = self.drawing_input_point(pointer, rect)?;
        let ortho = self.window.ortho && self.active_tool == ActiveTool::Line;
        Some(match start {
            Some(start) if ortho || self.goes_straight() => self.squared_from(start, point),
            _ => point,
        })
    }
}

/// Whether `point` is on the straight edge between `ends`.
pub(crate) fn is_on_edge([from, to]: [Vec3; 2], point: Vec3) -> bool {
    let slack = DEFAULT_LINEAR_TOLERANCE_MM;
    (to - from).normalized().is_some_and(|along| {
        length(cross(point - from, along)) <= slack
            && (-slack..=length(to - from) + slack).contains(&dot(point - from, along))
    })
}

/// Whether two unit directions run along one line.
fn same_line(a: Vec3, b: Vec3) -> bool {
    length(cross(a, b)) <= APPROXIMATION
}

fn lies_in(unit: Vec3, frame: WorkplaneFrame) -> bool {
    dot(unit, frame.normal.into()).abs() <= APPROXIMATION
}

/// Whether the plane has directions of its own: it is square to no axis.
pub(crate) fn is_sloped(frame: WorkplaneFrame) -> bool {
    (frame.normal.iter()).all(|value| value.abs() < 1.0 - ROUNDING)
}
