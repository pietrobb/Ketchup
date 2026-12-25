//! A way is a direction through the point a line or the ends of an arc start from. Near an
//! axis the next point lies exactly on it (R1223og-SN-G1, MV-G4). Shift holds the way shown,
//! an arrow key pins an axis.
//!
//! The way is found once in a frame, before a press is handled, so a click takes the point
//! that was shown.
use crate::*;

/// How near a way, in points, the pointer takes it, and how far it keeps the one shown.
const REACH: f32 = 8.0;
const KEEP: f32 = 12.0;
/// So near the start, in points, no way is shown.
const AT_START: f32 = 12.0;
/// Ways this near each other on screen, in points, are told apart by the plane drawn in.
const SAME_PLACE: f32 = 1.0;
/// A pointer moved less than this, in points, rests.
const RESTS: f32 = 2.0;
/// The cosine of the angle to the line of sight from which on a way points into the view.
const END_ON: f64 = 0.995;

/// What a way runs along.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum WayName {
    Axis(Axis),
    /// An axis of the sloped plane drawn in.
    Plane,
}

/// The ways found and held for the point being placed.
#[derive(Default)]
pub(crate) struct Directions {
    shown: Option<Shown>,
    held: Option<Held>,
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
    /// The way shown when Shift went down; without one, straight along the nearest axis.
    way: Option<Way>,
    /// Where the pointer was then, until it moves.
    pressed_at: Option<Pos2>,
    /// Where the pointer was when Shift was let go: the way stays until it moves, for a
    /// length to be typed.
    released_at: Option<Pos2>,
}

impl Directions {
    /// Nothing is found while the view turns.
    pub(crate) fn hide(&mut self) {
        self.shown = None;
    }

    fn held_from(&self, start: Vec3) -> Option<Held> {
        self.held.filter(|held| held.start == start)
    }
}

/// What the pointer points at.
struct Aim {
    pointer: Pos2,
    rect: Rect,
    ray: Ray,
    /// The marked edge, when it is straight.
    edge: Option<MarkedEdge>,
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
        let along = Ray::new(ends[0], ends[1] - ends[0]).ok()?;
        self.under(&along).filter(|point| is_on_edge(ends, *point))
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
    fn way_start(&self) -> Option<Vec3> {
        let sketch = &self.gesture.sketch;
        match self.active_tool {
            ActiveTool::Line => sketch.start,
            // The ends of an arc; its bulge has no direction.
            ActiveTool::Arc => sketch.start.filter(|_| sketch.end.is_none()),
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
            self.gesture.directions.held_from(start)?.way
        })
    }

    /// Whether Shift keeps the point straight along the axis nearest to the pointer: it went
    /// down with no way shown.
    pub(crate) fn goes_straight(&self) -> bool {
        self.pinned_way().is_none()
            && (self.way_start())
                .and_then(|start| self.gesture.directions.held_from(start))
                .is_some_and(|held| held.way.is_none())
    }

    /// Takes and lets go the way with Shift. Digits that need Shift do not count: they never
    /// change the way of the value typed.
    pub(crate) fn hold_way(&mut self, ui: &egui::Ui) {
        let (shift, pointer) = ui.input(|input| (input.modifiers.shift, input.pointer.hover_pos()));
        let typing = self.value_box_is_being_typed_into(ui.ctx());
        let start = self.way_start().filter(|_| self.pinned_way().is_none());
        let directions = &mut self.gesture.directions;
        let Some(start) = start else {
            directions.held = None;
            return;
        };
        directions.held = directions.held_from(start);
        let moved = |from: Pos2| pointer.is_some_and(|to| to.distance(from) >= RESTS);
        if let Some(held) = &mut directions.held {
            let typed_with_shift = typing && shift && held.pressed_at.is_some();
            if typed_with_shift || (!typing && !shift && held.released_at.is_some_and(moved)) {
                directions.held = None;
            } else {
                held.pressed_at = held.pressed_at.filter(|from| !moved(*from));
                if shift {
                    held.released_at = None;
                } else {
                    held.released_at = held.released_at.or(pointer);
                }
            }
        } else if shift && !typing {
            let shown = directions.shown.filter(|shown| shown.way.start == start);
            directions.held = Some(Held {
                start,
                way: shown.map(|shown| shown.way),
                pressed_at: pointer,
                released_at: None,
            });
        }
    }

    /// Finds the way the pointer is near; the last thing the hover of a frame does.
    pub(crate) fn infer_way(&mut self, pointer: Option<Pos2>, rect: Rect) {
        let last = self.gesture.directions.shown.take();
        let aim = pointer.and_then(|pointer| self.aim(pointer, rect));
        let (Some(start), Some(aim)) = (self.way_start(), aim) else {
            return;
        };
        if self.window.ortho
            || !self.face_workflow.snaps_enabled()
            || self.pinned_way().is_some()
            || self.gesture.directions.held_from(start).is_some()
            || self.project(start, rect).distance(aim.pointer) < AT_START
            // There a typed length still corrects the line before.
            || self.rests_at_drawn_edge(aim.pointer)
        {
            return;
        }
        let shown = self.nearest_way(start, &aim, last.map(|shown| shown.way));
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

    fn aim(&self, pointer: Pos2, rect: Rect) -> Option<Aim> {
        let snap = (self.hover.snap.as_ref()).filter(|snap| snap.kind == SnapKind::Edge);
        let edge = snap.and_then(|snap| {
            Some(MarkedEdge {
                ends: self.segment_at(snap, rect)?,
                point: snap.position_mm,
                away: self.project(snap.position_mm, rect).distance(pointer),
            })
        });
        Some(Aim {
            pointer,
            rect,
            ray: self.view_ray(pointer, rect)?,
            edge,
        })
    }

    fn plane_of_ways(&self, start: Vec3) -> PlaneOfWays {
        if self.underlay_draw_target().is_some() {
            return PlaneOfWays {
                frame: WorkplaneFrame::principal(PrincipalPlane::Xy),
                bound: true,
            };
        }
        PlaneOfWays {
            frame: self.drawing_frame(Some(start)),
            bound: self.active_tool == ActiveTool::Arc,
        }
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
        ways.retain(|way| !plane.bound || lies_in(way.unit, plane.frame));
        ways
    }

    /// The way nearest to the pointer within reach; of ways in one place on screen the one
    /// in the plane drawn in, then an axis.
    fn nearest_way(&self, start: Vec3, aim: &Aim, last: Option<Way>) -> Option<Shown> {
        let plane = self.plane_of_ways(start);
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

    /// Where the pointer puts the point on `way`: where the way crosses the marked edge, else
    /// `on_way`, `away` from the pointer. `None` nearer to an edge the way does not meet.
    fn way_point(&self, way: &Way, on_way: Vec3, away: f32, aim: &Aim) -> Option<Vec3> {
        if let Some(edge) = &aim.edge {
            let near = |point: &Vec3| self.project(*point, aim.rect).distance(aim.pointer) <= REACH;
            if let Some(point) = way.meets(edge.ends).filter(near) {
                return Some(point);
            }
            if edge.away < away && !way.runs_through(edge.point) {
                return None;
            }
        }
        Some(on_way)
    }

    /// The way shown or held that a line from `start` to `end` runs along.
    pub(crate) fn way_of_line(&self, start: Vec3, end: Vec3) -> Option<Way> {
        let directions = &self.gesture.directions;
        (directions.shown.map(|shown| shown.way))
            .or_else(|| directions.held?.way)
            .filter(|way| way.start == start && way.runs_through(end))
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

    /// The point placed at `pointer` with `snap` found there: a marked point, then the way
    /// shown, then a marked edge.
    pub(crate) fn snapped_or_on_way(
        &self,
        snap: Option<SnapResult>,
        pointer: Pos2,
        rect: Rect,
    ) -> Option<Vec3> {
        let edge = snap
            .as_ref()
            .is_some_and(|snap| snap.kind == SnapKind::Edge);
        let marked = snap.map(|snap| snap.position_mm);
        let on_way = || self.shown_point(self.way_start()?, pointer, rect);
        if edge {
            on_way().or(marked)
        } else {
            marked.or_else(on_way)
        }
    }

    /// The point on the locked way: level with `marked`, else under the pointer.
    pub(crate) fn on_locked_way(
        &self,
        way: Way,
        marked: Option<Vec3>,
        pointer: Pos2,
        rect: Rect,
    ) -> Option<Vec3> {
        (marked.map(|point| way.foot(point))).or_else(|| way.under(&self.view_ray(pointer, rect)?))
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
