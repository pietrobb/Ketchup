//! Whether a section swept along a path makes a solid that lies in itself: where a bend is
//! tighter than the section, which then runs backwards round it, or where a later part of the
//! path comes back into an earlier one. A kernel calls such a solid valid, although it counts
//! the space inside twice.
use crate::linalg::{
    CubicBezier, add, cross, distance, dot, length, level_axes, nearest_share_of_segment,
    normalize, point_segment_distance2, rotate, scale, signed_outline_distance, sub,
};
use crate::mitre::{MitrePiece, Reach, goes_on};
use ketchup_tolerance::{
    APPROXIMATION, DEFAULT_LINEAR_TOLERANCE_MM, ROUNDING, SWEPT_CONTACT_SHARE,
};
use std::cell::Cell;
use std::fmt;
use std::ops::ControlFlow;

type Point = [f64; 3];

/// One line, arc or curve of the closed outline of a section.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SectionPiece {
    Line([[f64; 2]; 2]),
    Arc {
        start: [f64; 2],
        end: [f64; 2],
        center: [f64; 2],
        clockwise: bool,
    },
    Curve(CubicBezier<2>),
}

impl SectionPiece {
    fn include_in(&self, reach: &mut Reach) {
        match self {
            Self::Line(ends) => ends.iter().for_each(|end| reach.include(*end)),
            Self::Arc {
                start,
                end,
                center,
                clockwise,
            } => reach.include_arc(*start, *end, *center, *clockwise),
            Self::Curve(curve) => reach.include_curve(curve),
        }
    }

    /// Its start and points on it on the way to its end, so many that the lines between them
    /// stay within `off` of it.
    fn points(&self, off: f64) -> Vec<[f64; 2]> {
        match self {
            Self::Line([start, _]) => vec![*start],
            Self::Arc {
                start,
                end,
                center,
                clockwise,
            } => {
                let angle = |point: &[f64; 2]| (point[1] - center[1]).atan2(point[0] - center[0]);
                let radius = (start[0] - center[0]).hypot(start[1] - center[1]);
                let from = angle(start);
                let turn = (angle(end) - from) * if *clockwise { -1.0 } else { 1.0 };
                let turn = turn.rem_euclid(std::f64::consts::TAU);
                let step = 2.0 * (1.0 - off / radius).clamp(0.0, 1.0).acos();
                let count = steps(turn, step, CURVE_DOUBLINGS);
                let turn = if *clockwise { -turn } else { turn };
                shares(count)
                    .map(|t| {
                        let (sine, cosine) = (from + turn * t).sin_cos();
                        [center[0] + radius * cosine, center[1] + radius * sine]
                    })
                    .collect()
            }
            Self::Curve(curve) => {
                let [a, b, c, d] = curve.points;
                let bend = [[a, b, c], [b, c, d]]
                    .map(|[a, b, c]| (a[0] - 2.0 * b[0] + c[0]).hypot(a[1] - 2.0 * b[1] + c[1]));
                let step = (4.0 * off / (3.0 * bend[0].max(bend[1]))).sqrt();
                shares(steps(1.0, step, CURVE_DOUBLINGS))
                    .map(|t| curve.eval(t))
                    .collect()
            }
        }
    }
}

/// How far the outline of a section reaches to the right of its path, as seen against `up`.
#[must_use]
pub fn reach_across(section: &[SectionPiece]) -> Reach {
    section_reach(section, [1.0, 0.0])
}

/// How far the outline of a section reaches in the unit direction `toward` of its plane.
fn section_reach(section: &[SectionPiece], toward: [f64; 2]) -> Reach {
    let mut reach = Reach::toward(toward);
    (section.iter()).for_each(|piece| piece.include_in(&mut reach));
    reach
}

/// Where a swept solid lies in itself. Pieces of the path count from 0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SelfOverlap {
    /// An arc with a smaller radius than the section reaches towards its middle.
    TightBend {
        piece: usize,
        radius_mm: f64,
        reach_mm: f64,
    },
    /// The section on one piece of the path is inside what another makes.
    Legs { pieces: [usize; 2], at_mm: Point },
}

impl fmt::Display for SelfOverlap {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TightBend {
                piece,
                radius_mm,
                reach_mm,
            } => write!(
                formatter,
                "segment {} of the path bends with a radius of {radius_mm} mm, but the section reaches {reach_mm} mm to the inner side of the bend; the solid runs into itself there",
                piece + 1
            ),
            Self::Legs {
                pieces: [one, other],
                at_mm: [x, y, z],
            } => write!(
                formatter,
                "the solid runs into itself near ({x:.3}, {y:.3}, {z:.3}): segments {} and {} of the path are nearer to each other than the section is wide",
                one + 1,
                other + 1
            ),
        }
    }
}

impl std::error::Error for SelfOverlap {}

/// How many points a line of a section as long as the section has.
const POINTS_PER_SIZE: f64 = 24.0;

/// How many times the section is looked at while the path goes on by its size.
const STATIONS_PER_SIZE: f64 = 4.0;

/// A line of a path is looked at in at most two to this many places, of which only those
/// near another piece are visited.
const LINE_DOUBLINGS: u32 = 20;

/// The same for an arc or a curve, of a path or of a section.
const CURVE_DOUBLINGS: u32 = 12;

/// Places a curve is followed through to its end.
const CURVE_POINTS: u32 = 32;

/// How many points and sides of sections are compared at most, about a second of work. A
/// solid that takes more is let through unseen.
const MOST_EFFORT: usize = 400_000_000;

/// Steps that find where a section stands that a point is level with.
const LEVEL_STEPS: usize = 8;

/// A section swept along a path, as [`SelfOverlap`] looks at it. It keeps its second axis on
/// `up`; without it, it turns with the path and nothing else, and its first axis starts level.
/// Where a path turns sharply it is mitred, which takes from its inner side: there only the
/// bends between the corners are looked at, as the runs are compared when they are joined.
#[must_use]
pub fn self_overlap(
    pieces: &[MitrePiece],
    up: Option<Point>,
    section: &[SectionPiece],
) -> Option<SelfOverlap> {
    let carried = carried_along(pieces, up)?;
    if comes_back_rotate(&carried, up) {
        return None;
    }
    if let Some(bend) = tight_bend(&carried, up, section) {
        return Some(bend);
    }
    let joints = pieces.iter().zip(pieces.iter().skip(1));
    let closing = (pieces.last().zip(pieces.first()))
        .filter(|(last, first)| last.spans.last() == first.spans.first());
    let smooth =
        (joints.chain(closing)).all(|(from, to)| goes_on(from.directions[1], to.directions[0]));
    let far = ([[1.0, 0.0], [0.0, 1.0], [-1.0, 0.0], [0.0, -1.0]])
        .map(|toward| section_reach(section, toward).most());
    let size = (far[0] + far[2]).max(far[1] + far[3]);
    let margin = size * SWEPT_CONTACT_SHARE;
    let outline = without_flat_corners(
        (section.iter())
            .flat_map(|piece| piece.points(margin * 0.1))
            .collect(),
        margin * 0.1,
    );
    let points = (outline.iter().zip(outline.iter().cycle().skip(1)))
        .flat_map(|(start, end)| {
            let long = (end[0] - start[0]).hypot(end[1] - start[1]);
            shares(steps(long, size / POINTS_PER_SIZE, CURVE_DOUBLINGS))
                .map(|t| [0, 1].map(|axis| start[axis] + (end[axis] - start[axis]) * t))
        })
        .collect();
    let solid = Swept {
        up,
        outline,
        points,
        far,
        size,
        margin,
        reach: far[0].max(far[2]).hypot(far[1].max(far[3])),
        effort: Cell::new(0),
    };
    if smooth {
        solid.overlap(&carried)
    } else {
        (carried.chunk_by(|one, next| !one.part.straight && !next.part.straight))
            .find_map(|bends| solid.overlap(bends))
    }
}

/// A piece of a path and the axes of the section where it begins.
struct Carried<'a> {
    piece: usize,
    part: &'a MitrePiece,
    axes: [Point; 2],
}

fn carried_along(pieces: &[MitrePiece], up: Option<Point>) -> Option<Vec<Carried<'_>>> {
    let mut axes = level_axes(pieces.first()?.directions[0])?;
    let mut before: Option<&MitrePiece> = None;
    (pieces.iter().enumerate())
        .map(|(piece, part)| {
            if let Some(before) = before.replace(part) {
                axes = frame_at(before, 1.0, axes, up)?.axes;
            }
            let axes = frame_at(part, 0.0, axes, up)?.axes;
            Some(Carried { piece, part, axes })
        })
        .collect()
}

/// Whether a closed path without `up` brings the section back turned: the kernel spreads the
/// difference over the path, and where the section stands then is not known here.
fn comes_back_rotate(path: &[Carried<'_>], up: Option<Point>) -> bool {
    let (None, Some((first, last))) = (up, path.first().zip(path.last())) else {
        return false;
    };
    let is_closed = first.part.spans.first() == last.part.spans.last();
    is_closed
        && frame_at(last.part, 1.0, last.axes, up)
            .is_none_or(|end| distance(end.axes[0], first.axes[0]) > APPROXIMATION)
}

/// The first arc whose middle is inside the section. A section that lies wholly beyond the
/// middle goes round it like one before it. One the section is slanted on is not measured
/// this way.
fn tight_bend(
    path: &[Carried<'_>],
    up: Option<Point>,
    section: &[SectionPiece],
) -> Option<SelfOverlap> {
    path.iter().find_map(|bend| {
        let (axis, [start, center, _]) = (bend.part.axis?, &bend.part.spans[..]) else {
            return None;
        };
        let inward = sub(*center, *start);
        let radius_mm = length(inward);
        let toward = scale(inward, radius_mm.recip());
        let reach = section_reach(section, bend.axes.map(|side| dot(toward, side)));
        let (least_mm, reach_mm) = (reach.least(), reach.most());
        let square = up.is_none_or(|up| length(cross(axis, up)) <= ROUNDING);
        let is_tight = least_mm < radius_mm - DEFAULT_LINEAR_TOLERANCE_MM
            && reach_mm > radius_mm + DEFAULT_LINEAR_TOLERANCE_MM;
        (square && is_tight).then_some(SelfOverlap::TightBend {
            piece: bend.piece,
            radius_mm,
            reach_mm,
        })
    })
}

/// Where a section stands on its path.
#[derive(Clone, Copy)]
struct Frame {
    /// The share of its piece it is at.
    share: f64,
    at: Point,
    axes: [Point; 2],
    /// Square to the section.
    ahead: Point,
}

impl Frame {
    fn point(&self, [u, v]: [f64; 2]) -> Point {
        add(self.at, add(scale(self.axes[0], u), scale(self.axes[1], v)))
    }

    fn before(&self, point: Point) -> f64 {
        dot(sub(point, self.at), self.ahead)
    }

    fn local(&self, point: Point) -> [f64; 2] {
        self.axes.map(|axis| dot(sub(point, self.at), axis))
    }
}

/// A piece of a path with the places on it a section is looked at.
struct Track<'a> {
    carried: &'a Carried<'a>,
    /// Those of an arc or a curve; the two ends of a line, whose others follow from them.
    frames: Vec<Frame>,
    /// How many steps go from place to place.
    count: u32,
    /// The longest of these steps.
    step_mm: f64,
    /// The farthest a point of the section moves in one of [`Self::frames`].
    moves_mm: f64,
    bounds: [Point; 2],
}

impl Track<'_> {
    fn station(&self, step: usize, up: Option<Point>) -> Option<Frame> {
        if !self.carried.part.straight {
            return self.frames.get(step).copied();
        }
        let step = u32::try_from(step)
            .ok()
            .filter(|step| *step <= self.count)?;
        let share = f64::from(step) / f64::from(self.count);
        frame_at(self.carried.part, share, self.carried.axes, up)
    }

    /// How far a box is from that of the piece.
    fn away(&self, [low, high]: [Point; 2]) -> f64 {
        length(std::array::from_fn(|axis| {
            (self.bounds[0][axis] - high[axis])
                .max(low[axis] - self.bounds[1][axis])
                .max(0.0)
        }))
    }
}

struct Swept {
    up: Option<Point>,
    /// The corners of the section, curves in steps.
    outline: Vec<[f64; 2]>,
    /// The same with points along its lines.
    points: Vec<[f64; 2]>,
    /// How far it goes along its axes and against them.
    far: [f64; 4],
    /// The larger side of the section.
    size: f64,
    /// A point no deeper than this in the solid only touches it.
    margin: f64,
    /// How far the section goes from the path.
    reach: f64,
    effort: Cell<usize>,
}

impl Swept {
    fn overlap(&self, path: &[Carried<'_>]) -> Option<SelfOverlap> {
        let tracks = (path.iter())
            .map(|piece| self.track(piece))
            .collect::<Option<Vec<_>>>()?;
        let ends = [
            *tracks.first()?.frames.first()?,
            *tracks.last()?.frames.last()?,
        ];
        let pairs = (tracks.iter()).flat_map(|one| tracks.iter().map(move |other| (one, other)));
        pairs
            .filter(|(one, other)| {
                // A line and an arc that is not too tight never meet themselves.
                let is_one = one.carried.piece == other.carried.piece;
                !(is_one && (one.carried.part.straight || one.carried.part.axis.is_some()))
                    && other.away(one.bounds) <= 2.0 * self.reach
            })
            .find_map(|(one, other)| {
                let at_mm = self.meeting(one, other, ends)?;
                let pieces = [one.carried.piece, other.carried.piece];
                Some(SelfOverlap::Legs {
                    pieces: [pieces[0].min(pieces[1]), pieces[0].max(pieces[1])],
                    at_mm,
                })
            })
    }

    /// The section at enough places of a piece to see everywhere it goes.
    fn track<'a>(&self, carried: &'a Carried<'a>) -> Option<Track<'a>> {
        let part = carried.part;
        let [ahead, arriving] = part.directions;
        let turn = match part.axis {
            Some(_) => part.length_mm / distance(part.spans[0], part.spans[1]),
            None => length(cross(ahead, arriving)).atan2(dot(ahead, arriving)),
        };
        let outside = part.length_mm + turn * self.reach;
        let spacing = self.size / STATIONS_PER_SIZE;
        let (count, places) = if part.straight {
            (steps(outside, spacing, LINE_DOUBLINGS), 1)
        } else {
            let count = steps(outside, spacing, CURVE_DOUBLINGS);
            (count, count)
        };
        let mut axes = carried.axes;
        let frames = shares(places)
            .chain([1.0])
            .map(|t| {
                let frame = if self.up.is_none() && !part.straight && part.axis.is_none() {
                    // A free curve carries the section on from place to place.
                    carried_on(part, t, axes)?
                } else {
                    frame_at(part, t, carried.axes, self.up)?
                };
                axes = frame.axes;
                Some(frame)
            })
            .collect::<Option<Vec<_>>>()?;
        let most = |far: fn(&Frame, &Frame, f64) -> f64| {
            (frames.windows(2)).fold(0.0, |most: f64, ends| {
                most.max(far(&ends[0], &ends[1], self.reach))
            })
        };
        let step_mm = most(|from, to, _| distance(from.at, to.at));
        Some(Track {
            carried,
            count,
            step_mm: if part.straight {
                part.length_mm / f64::from(count)
            } else {
                step_mm
            },
            moves_mm: most(|from, to, reach| {
                let turned = [0, 1].map(|side| distance(from.axes[side], to.axes[side]));
                distance(from.at, to.at) + reach * (turned[0] + turned[1])
            }),
            bounds: [f64::min, f64::max].map(|further| {
                (frames.iter())
                    .map(|frame| frame.at)
                    .reduce(|a, b| std::array::from_fn(|axis| further(a[axis], b[axis])))
                    .unwrap_or([0.0; 3])
            }),
            frames,
        })
    }

    /// A point of the section on its way along `one` that is well inside what `other` makes.
    fn meeting(&self, one: &Track<'_>, other: &Track<'_>, ends: [Frame; 2]) -> Option<Point> {
        let is_one = one.carried.piece == other.carried.piece;
        let mut place = 0;
        while let Some(station) = one.station(place, self.up)
            && self.effort.get() < MOST_EFFORT
        {
            let own = is_one.then_some(place);
            match self.inside_of(&station, other, own, ends) {
                ControlFlow::Break(point) => return Some(point),
                // Nothing of the other piece is that near.
                ControlFlow::Continue(clear_mm) => place += strides(clear_mm, one.step_mm),
            }
        }
        None
    }

    /// A point of the section at `station` that is well inside what `other` makes, or how far
    /// the station can move before there may be one. `own` is the number of the station if it
    /// is one of the other piece.
    fn inside_of(
        &self,
        station: &Frame,
        other: &Track<'_>,
        own: Option<usize>,
        ends: [Frame; 2],
    ) -> ControlFlow<Point, f64> {
        let mut clear_mm = other.away([station.at; 2]) - 2.0 * self.reach;
        if clear_mm > 0.0 {
            return ControlFlow::Continue(clear_mm);
        }
        clear_mm = f64::INFINITY;
        let mut step = 0;
        while let Some([from, to]) = other.frames.get(step..step + 2) {
            let nearest = lerp(
                from.at,
                to.at,
                nearest_share_of_segment(station.at, from.at, to.at),
            );
            // The curve may be as far from the line between two places as it is long.
            let bulge_mm = if other.carried.part.straight {
                0.0
            } else {
                other.step_mm
            };
            let away_mm = distance(nearest, station.at) - 2.0 * self.reach - bulge_mm;
            if away_mm > 0.0 {
                // Half of the way for the other piece, half for the station.
                clear_mm = clear_mm.min(away_mm * 0.5);
                step += strides(away_mm * 0.5, other.step_mm);
                continue;
            }
            clear_mm = 0.0;
            let is_there = own.is_some_and(|own| own == step || own == step + 1);
            if !is_there && let Some(point) = self.inside_step(station, other, [from, to], ends) {
                return ControlFlow::Break(point);
            }
            step += 1;
        }
        ControlFlow::Continue(clear_mm)
    }

    /// The same for one step of the other piece.
    fn inside_step(
        &self,
        station: &Frame,
        other: &Track<'_>,
        [from, to]: [&Frame; 2],
        ends: [Frame; 2],
    ) -> Option<Point> {
        // The section is wholly on one side of both ends of the step.
        let [low, high] = [-1.0, 1.0].map(|side| {
            [from, to].map(|frame| {
                let [u, v] = station.axes.map(|axis| dot(axis, frame.ahead));
                side * frame.before(station.at) + self.reach * u.hypot(v)
            })
        });
        if low.iter().all(|below| *below < 0.0) || high.iter().all(|above| *above < 0.0) {
            return None;
        }
        self.effort.set(self.effort.get() + self.points.len());
        let is_straight = other.carried.part.straight;
        (self.points.iter())
            .map(|corner| station.point(*corner))
            .filter(|point| {
                let sides = [from, to].map(|frame| frame.before(*point));
                sides[0] * sides[1] <= 0.0
                    && (is_straight || self.is_within(from.local(*point), other.moves_mm))
            })
            .find(|point| {
                // What only touches an end of the solid is not in it.
                let touches_end = (ends.iter()).any(|end| {
                    end.before(*point).abs() <= self.margin
                        && distance(end.at, *point) <= self.reach
                });
                !touches_end
                    && (self.level_with(*point, other.carried, [from, to]))
                        .is_some_and(|frame| self.holds(frame.local(*point)))
            })
    }

    /// Where on a step the section stands that `point` is level with.
    fn level_with(&self, point: Point, piece: &Carried<'_>, ends: [&Frame; 2]) -> Option<Frame> {
        let [mut from, mut to] = ends.map(|end| (end.share, end.before(point)));
        let mut frame = *ends[0];
        for _ in 0..LEVEL_STEPS {
            let off = frame.before(point);
            if off.abs() <= self.margin * APPROXIMATION.sqrt() {
                break;
            }
            if off * from.1 > 0.0 {
                from = (frame.share, off);
            } else {
                to = (frame.share, off);
            }
            let middle = from.0 + (to.0 - from.0) * from.1 / (from.1 - to.1);
            frame = if self.up.is_none() {
                carried_on(piece.part, middle, ends[0].axes)?
            } else {
                frame_at(piece.part, middle, piece.axes, self.up)?
            };
        }
        Some(frame)
    }

    /// Whether a point is in the box round the section, or no more than `off` from it.
    fn is_within(&self, [u, v]: [f64; 2], off: f64) -> bool {
        let [right, above, left, below] = self.far.map(|far| far + off);
        u <= right && v <= above && -u <= left && -v <= below
    }

    /// Whether a point is well inside the section.
    fn holds(&self, point: [f64; 2]) -> bool {
        self.is_within(point, -self.margin) && {
            self.effort.set(self.effort.get() + self.outline.len());
            signed_outline_distance(&self.outline, point).is_some_and(|out| out < -self.margin)
        }
    }
}

/// `outline` without the corners that lie within `off` of the line past them.
fn without_flat_corners(outline: Vec<[f64; 2]>, off: f64) -> Vec<[f64; 2]> {
    let mut kept = Vec::new();
    let mut passed = Vec::new();
    for (corner, next) in outline.iter().zip(outline.iter().cycle().skip(1)) {
        passed.push(*corner);
        let from = *kept.last().unwrap_or(corner);
        let is_flat = !kept.is_empty()
            && (passed.iter()).all(|passed| point_segment_distance2(*passed, from, *next) <= off);
        if !is_flat {
            kept.push(*corner);
            passed.clear();
        }
    }
    kept
}

/// The section at the share `t` of a piece it begins with `axes` on.
fn frame_at(piece: &MitrePiece, t: f64, axes: [Point; 2], up: Option<Point>) -> Option<Frame> {
    let Some(up) = up else {
        let ([start, center, _], Some(axis)) = (&piece.spans[..], piece.axis) else {
            let first = carried_on(piece, 0.0, axes);
            return (shares(CURVE_POINTS).chain([1.0])).try_fold(first?, |frame, step| {
                carried_on(piece, t * step, frame.axes)
            });
        };
        // An arc carries the section about its axis, however far it goes round.
        let out = sub(*start, *center);
        let angle = (piece.length_mm * t / length(out))
            .copysign(dot(cross(axis, out), piece.directions[0]));
        return Some(Frame {
            share: t,
            at: add(*center, rotate(out, axis, angle)),
            axes: axes.map(|side| rotate(side, axis, angle)),
            ahead: rotate(piece.directions[0], axis, angle),
        });
    };
    let (at, ahead) = place_on(piece, t)?;
    let level = normalize(cross(ahead, up))?;
    Some(Frame {
        share: t,
        at,
        axes: [level, up],
        ahead: cross(up, level),
    })
}

/// The section at the share `t` of a piece, turned from `axes` no more than the path has.
fn carried_on(piece: &MitrePiece, t: f64, axes: [Point; 2]) -> Option<Frame> {
    let (at, ahead) = place_on(piece, t)?;
    let before = cross(axes[1], axes[0]);
    let across = cross(before, ahead);
    let axes = match normalize(across) {
        Some(axis) => {
            let angle = length(across).atan2(dot(before, ahead));
            axes.map(|side| rotate(side, axis, angle))
        }
        None => axes,
    };
    Some(Frame {
        share: t,
        at,
        axes,
        ahead,
    })
}

/// The point and the direction at the share `t` of a piece.
fn place_on(piece: &MitrePiece, t: f64) -> Option<(Point, Point)> {
    match (&piece.spans[..], piece.axis) {
        ([start, end], None) => Some((lerp(*start, *end, t), piece.directions[0])),
        ([start, center, _], Some(axis)) => {
            let out = sub(*start, *center);
            let angle = (piece.length_mm * t / length(out))
                .copysign(dot(cross(axis, out), piece.directions[0]));
            Some((
                add(*center, rotate(out, axis, angle)),
                rotate(piece.directions[0], axis, angle),
            ))
        }
        ([start, first, second, end], None) => {
            let curve = CubicBezier::new([*start, *first, *second, *end]);
            Some((curve.eval(t), normalize(curve.derivative(t))?))
        }
        _ => None,
    }
}

fn lerp(start: Point, end: Point, t: f64) -> Point {
    add(start, scale(sub(end, start), t))
}

/// How many steps no longer than `spacing` go `along`, at most two to the power `doublings`.
fn steps(along: f64, spacing: f64, doublings: u32) -> u32 {
    (0..doublings).rev().fold(0, |count, bit| {
        let more = count + (1 << bit);
        if f64::from(more) * spacing < along {
            more
        } else {
            count
        }
    }) + 1
}

/// How many steps of a length go into `along`, one at least; no more than half of them may be
/// left out.
fn strides(along: f64, step: f64) -> usize {
    let (mut count, mut long) = (1, step);
    while count < 1 << CURVE_DOUBLINGS && 2.0 * long <= along {
        (count, long) = (2 * count, 2.0 * long);
    }
    count
}

/// The shares of a whole at which `count` equal steps begin.
fn shares(count: u32) -> impl Iterator<Item = f64> {
    (0..count).map(move |step| f64::from(step) / f64::from(count))
}

#[cfg(test)]
#[path = "self_overlap_tests.rs"]
mod tests;
