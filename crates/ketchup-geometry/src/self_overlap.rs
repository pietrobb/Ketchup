//! Whether a section swept along a path makes a solid that lies in itself: where a bend is
//! tighter than the section, which then runs backwards round it, or where a later part of the
//! path comes back into an earlier one. A kernel calls such a solid valid, although it counts
//! the space inside twice.
use crate::linalg::{
    CubicBezier, add, cross, distance, dot, length, normalize, scale, signed_outline_distance, sub,
};
use crate::mitre::{MitrePiece, Reach, goes_on};
use ketchup_tolerance::{APPROXIMATION, DEFAULT_LINEAR_TOLERANCE_MM, ROUNDING};
use std::fmt;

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

    /// Its start and points on it on the way to its end, `spacing` apart along a line.
    fn points(&self, spacing: f64) -> Vec<[f64; 2]> {
        match self {
            Self::Line([start, end]) => {
                let long = (end[0] - start[0]).hypot(end[1] - start[1]);
                shares(steps(long, spacing))
                    .map(|t| [0, 1].map(|axis| start[axis] + (end[axis] - start[axis]) * t))
                    .collect()
            }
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
                let turn = if *clockwise { -turn } else { turn };
                shares(CURVE_POINTS)
                    .map(|t| {
                        let (sine, cosine) = (from + turn * t).sin_cos();
                        [center[0] + radius * cosine, center[1] + radius * sine]
                    })
                    .collect()
            }
            Self::Curve(curve) => shares(CURVE_POINTS).map(|t| curve.eval(t)).collect(),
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

/// Points an arc or a curve of a section is taken as.
const CURVE_POINTS: u32 = 32;

/// How many times the section is looked at while the path goes on by its size.
const STATIONS_PER_SIZE: f64 = 4.0;

/// The most stations on one piece of a path.
const MOST_STATIONS: u32 = 1000;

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
    if comes_back_turned(&carried, up) {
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
    let solid = Swept {
        up,
        outline: (section.iter())
            .flat_map(|piece| piece.points(f64::INFINITY))
            .collect(),
        points: (section.iter())
            .flat_map(|piece| piece.points(size / POINTS_PER_SIZE))
            .collect(),
        size,
        reach: far[0].max(far[2]).hypot(far[1].max(far[3])),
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
fn comes_back_turned(path: &[Carried<'_>], up: Option<Point>) -> bool {
    let (None, Some((first, last))) = (up, path.first().zip(path.last())) else {
        return false;
    };
    let is_closed = first.part.spans.first() == last.part.spans.last();
    is_closed
        && frame_at(last.part, 1.0, last.axes, up)
            .is_none_or(|end| distance(end.axes[0], first.axes[0]) > APPROXIMATION)
}

/// The first arc that is tighter than the section. One the section is slanted on is not
/// measured this way.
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
        let reach_mm = section_reach(section, bend.axes.map(|side| dot(toward, side))).most();
        let square = up.is_none_or(|up| length(cross(axis, up)) <= ROUNDING);
        (square && reach_mm > radius_mm + DEFAULT_LINEAR_TOLERANCE_MM).then_some(
            SelfOverlap::TightBend {
                piece: bend.piece,
                radius_mm,
                reach_mm,
            },
        )
    })
}

/// Where a section stands on its path.
#[derive(Clone, Copy)]
struct Frame {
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

struct Swept {
    up: Option<Point>,
    /// The corners of the section, curves in steps.
    outline: Vec<[f64; 2]>,
    /// The same with points along its lines.
    points: Vec<[f64; 2]>,
    /// The larger side of the section.
    size: f64,
    /// How far the section goes from the path.
    reach: f64,
}

impl Swept {
    fn overlap(&self, path: &[Carried<'_>]) -> Option<SelfOverlap> {
        let stations = (path.iter())
            .map(|piece| self.stations(piece))
            .collect::<Option<Vec<_>>>()?;
        let ends = [*stations.first()?.first()?, *stations.last()?.last()?];
        let boxes = (stations.iter())
            .map(|stations| {
                (stations.iter()).fold(
                    [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]],
                    |[low, high], station| {
                        [
                            std::array::from_fn(|axis| low[axis].min(station.at[axis])),
                            std::array::from_fn(|axis| high[axis].max(station.at[axis])),
                        ]
                    },
                )
            })
            .collect::<Vec<_>>();
        for (one, others) in path.iter().zip(&stations) {
            for station in others {
                for ((other, along), [low, high]) in path.iter().zip(&stations).zip(&boxes) {
                    // A line and an arc that is not too tight never meet themselves.
                    let is_apart =
                        one.piece == other.piece && (one.part.straight || one.part.axis.is_some());
                    let is_far = (0..3).any(|axis| {
                        station.at[axis] < low[axis] - 2.0 * self.reach
                            || station.at[axis] > high[axis] + 2.0 * self.reach
                    });
                    if is_apart || is_far {
                        continue;
                    }
                    if let Some(at_mm) = self.inside_of(station, other, along, ends) {
                        return Some(SelfOverlap::Legs {
                            pieces: [one.piece.min(other.piece), one.piece.max(other.piece)],
                            at_mm,
                        });
                    }
                }
            }
        }
        None
    }

    /// The section at enough places of a piece to see everywhere it goes.
    fn stations(&self, piece: &Carried<'_>) -> Option<Vec<Frame>> {
        let [ahead, arriving] = piece.part.directions;
        let turn = match piece.part.axis {
            Some(_) => piece.part.length_mm / distance(piece.part.spans[0], piece.part.spans[1]),
            None => length(cross(ahead, arriving)).atan2(dot(ahead, arriving)),
        };
        let outside = piece.part.length_mm + turn * self.reach;
        let mut axes = piece.axes;
        let count = steps(outside, self.size / STATIONS_PER_SIZE);
        shares(count)
            .chain([1.0])
            .map(|t| {
                let frame = if self.up.is_none() && piece.part.axis.is_none() {
                    // A free curve carries the section on from place to place.
                    carried_on(piece.part, t, axes)?
                } else {
                    frame_at(piece.part, t, piece.axes, self.up)?
                };
                axes = frame.axes;
                Some(frame)
            })
            .collect()
    }

    /// A point of the section at `station` that is well inside what `piece` makes.
    fn inside_of(
        &self,
        station: &Frame,
        piece: &Carried<'_>,
        along: &[Frame],
        ends: [Frame; 2],
    ) -> Option<Point> {
        let margin = self.size * APPROXIMATION.sqrt();
        let outside = |frame: &Frame, point: Point| {
            signed_outline_distance(&self.outline, frame.local(point)).unwrap_or(f64::INFINITY)
        };
        // What only touches an end of the solid is not in it.
        let touches_end = |point: Point| {
            (ends.iter()).any(|end| {
                end.before(point).abs() <= margin && distance(end.at, point) <= self.reach
            })
        };
        // A line is all one step.
        let whole = [*along.first()?, *along.last()?];
        let steps = if piece.part.straight {
            &whole[..]
        } else {
            along
        };
        let count = f64::from(u32::try_from(steps.len() - 1).unwrap_or(u32::MAX));
        for (step, pair) in steps.windows(2).enumerate() {
            if distance(pair[0].at, station.at)
                > 2.0 * self.reach + distance(pair[0].at, pair[1].at)
            {
                continue;
            }
            for corner in &self.points {
                let point = station.point(*corner);
                let (mut behind, mut ahead) = (pair[0].before(point), pair[1].before(point));
                if behind < 0.0 || ahead > 0.0 {
                    continue;
                }
                // No point of the section moves farther than this from one place to the next.
                let moves = self.size / STATIONS_PER_SIZE;
                if !piece.part.straight && outside(&pair[0], point) > moves {
                    continue;
                }
                let first = f64::from(u32::try_from(step).unwrap_or(u32::MAX));
                let (mut from, mut to) = (first / count, (first + 1.0) / count);
                let mut frame = pair[0];
                if !piece.part.straight {
                    for _ in 0..LEVEL_STEPS {
                        if frame.before(point).abs() <= margin * APPROXIMATION.sqrt() {
                            break;
                        }
                        let middle = from + (to - from) * behind / (behind - ahead);
                        frame = if self.up.is_none() {
                            carried_on(piece.part, middle, pair[0].axes)?
                        } else {
                            frame_at(piece.part, middle, piece.axes, self.up)?
                        };
                        let off = frame.before(point);
                        if off > 0.0 {
                            (from, behind) = (middle, off);
                        } else {
                            (to, ahead) = (middle, off);
                        }
                    }
                }
                if outside(&frame, point) < -margin && !touches_end(point) {
                    return Some(point);
                }
            }
        }
        None
    }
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
            at: add(*center, turned(out, axis, angle)),
            axes: axes.map(|side| turned(side, axis, angle)),
            ahead: turned(piece.directions[0], axis, angle),
        });
    };
    let (at, ahead) = place_on(piece, t)?;
    let level = normalize(cross(ahead, up))?;
    Some(Frame {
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
            axes.map(|side| turned(side, axis, angle))
        }
        None => axes,
    };
    Some(Frame { at, axes, ahead })
}

/// The point and the direction at the share `t` of a piece.
fn place_on(piece: &MitrePiece, t: f64) -> Option<(Point, Point)> {
    match (&piece.spans[..], piece.axis) {
        ([start, end], None) => Some((
            add(*start, scale(sub(*end, *start), t)),
            piece.directions[0],
        )),
        ([start, center, _], Some(axis)) => {
            let out = sub(*start, *center);
            let angle = (piece.length_mm * t / length(out))
                .copysign(dot(cross(axis, out), piece.directions[0]));
            Some((
                add(*center, turned(out, axis, angle)),
                turned(piece.directions[0], axis, angle),
            ))
        }
        ([start, first, second, end], None) => {
            let curve = CubicBezier::new([*start, *first, *second, *end]);
            Some((curve.eval(t), normalize(curve.derivative(t))?))
        }
        _ => None,
    }
}

/// The axes of a section where a path sets off in `along` and nothing says what is up.
fn level_axes(along: Point) -> Option<[Point; 2]> {
    let level = [[0.0, 0.0, 1.0], [0.0, 1.0, 0.0]]
        .map(|reference| cross(along, reference))
        .into_iter()
        .find(|level| length(*level) > ROUNDING)?;
    let level = normalize(level)?;
    Some([level, normalize(cross(level, along))?])
}

/// `vector` turned by `angle` about the unit direction `axis`.
fn turned(vector: Point, axis: Point, angle: f64) -> Point {
    let (sine, cosine) = angle.sin_cos();
    let kept = scale(axis, dot(axis, vector) * (1.0 - cosine));
    add(
        add(scale(vector, cosine), scale(cross(axis, vector), sine)),
        kept,
    )
}

/// How many steps no longer than `spacing` go `along`.
fn steps(along: f64, spacing: f64) -> u32 {
    (1..MOST_STATIONS)
        .find(|count| f64::from(*count) * spacing >= along)
        .unwrap_or(MOST_STATIONS)
}

/// The shares of a whole at which `count` equal steps begin.
fn shares(count: u32) -> impl Iterator<Item = f64> {
    (0..count).map(move |step| f64::from(step) / f64::from(count))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::helix::Helix;

    /// Turns of radius 20 about z, `pitch_mm` apart.
    fn coil(pitch_mm: f64) -> Vec<MitrePiece> {
        let coil = Helix {
            origin_mm: [0.0; 3],
            axis: [0.0, 0.0, 1.0],
            radius_mm: 20.0,
            pitch_mm,
            turns: 3.0,
            start_angle_degrees: 0.0,
            left_handed: false,
        };
        (coil.cubic_beziers().unwrap().into_iter())
            .map(|curve| MitrePiece {
                straight: false,
                length_mm: 10.0 * std::f64::consts::PI,
                directions: [0.0, 1.0].map(|t| normalize(curve.derivative(t)).unwrap()),
                spans: curve.points.to_vec(),
                axis: None,
            })
            .collect()
    }

    fn circle(radius: f64) -> [SectionPiece; 2] {
        [[radius, -radius], [-radius, radius]].map(|[start, end]| SectionPiece::Arc {
            start: [start, 0.0],
            end: [end, 0.0],
            center: [0.0, 0.0],
            clockwise: false,
        })
    }

    #[test]
    fn a_coil_may_be_wound_close_but_not_through_itself() {
        for up in [Some([0.0, 0.0, 1.0]), None] {
            assert_eq!(self_overlap(&coil(5.0), up, &circle(2.5)), None);
            let Some(SelfOverlap::Legs { pieces, at_mm }) =
                self_overlap(&coil(4.9), up, &circle(2.5))
            else {
                panic!("the turns lie in each other");
            };
            assert_eq!(pieces, [0, 4]);
            assert!((at_mm[0].hypot(at_mm[1]) - 20.0).abs() < 1.0, "{at_mm:?}");
        }
    }
}
