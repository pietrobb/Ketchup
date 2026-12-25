//! One side of an outline, a line, an arc or a cubic, by the share `0..=1` of the way
//! along it: its points, its distance from a point and where two of them meet.
use crate::cam_offset::{
    LOOP_TOLERANCE_MM, Point, Segment, distance, intersections, right_of, shift_right,
};
use crate::document::ProfileSegment;
use crate::tolerance::{CURVE_OFFSET_APPROXIMATION_MM, NEGLIGIBLE, limits};
use ketchup_geometry::linalg::{CubicBezier, cross2 as cross, dot2 as dot, sub2 as sub};

/// Where along a cubic its chords begin and end and a fit of it is checked.
const CHECKED: [f64; 5] = [0.0, 0.25, 0.5, 0.75, 1.0];
/// Two pieces of a cubic this short that run across each other meet once at most.
const CROSSING_SPAN: f64 = 1.0 / 16.0;
/// How many of them make the cubic.
const CROSSING_SPANS: u8 = 16;
/// Pieces whose directions differ by less than about this, in radians, run along each
/// other: they may meet more than once and are looked at in shorter ones.
const ACROSS: f64 = 0.1;
/// The offset of a cubic turns back on itself where the cubic bends as tightly as the
/// distance. The place is found to this share of the cubic.
const TURNING_SPAN: f64 = 1.0 / 4096.0;
/// A stretch where the offset runs the right way is looked for in spans this short.
const LOOKED_AT_SPAN: f64 = 1.0 / 16.0;
/// Halvings after which a share of a span is exact.
const HALVINGS: usize = 48;

#[derive(Clone, Copy, Debug)]
pub(super) enum Side {
    Exact(Segment),
    Cubic(CubicBezier<2>),
}

/// A point of a side and how far along it lies.
pub(super) type Place = (f64, Point);

fn direction(vector: Point) -> Option<Point> {
    let length = vector[0].hypot(vector[1]);
    (length > NEGLIGIBLE).then(|| vector.map(|value| value / length))
}

/// The way `curve` runs at `share`. A curve with a control point on its end stands still
/// there and runs toward the next one.
fn way(curve: &CubicBezier<2>, share: f64) -> Point {
    let [a, b, c, d] = curve.points;
    let toward = if share < 0.5 {
        [sub(c, a), sub(d, a)]
    } else {
        [sub(d, b), sub(d, a)]
    };
    std::iter::once(curve.derivative(share))
        .chain(toward)
        .find_map(direction)
        .unwrap_or([1.0, 0.0])
}

/// `curve` from the share `from` to `to`.
fn cut(curve: &CubicBezier<2>, from: f64, to: f64) -> CubicBezier<2> {
    let third = (to - from) / 3.0;
    let [start, end] = [from, to].map(|share| curve.eval(share));
    let [leaving, arriving] = [from, to].map(|share| curve.derivative(share));
    CubicBezier::new([
        start,
        [0, 1].map(|axis| start[axis] + leaving[axis] * third),
        [0, 1].map(|axis| end[axis] - arriving[axis] * third),
        end,
    ])
}

fn apart(left: [Point; 2], right: [Point; 2], reach_mm: f64) -> bool {
    (0..2).any(|axis| {
        left[0][axis] > right[1][axis] + reach_mm || right[0][axis] > left[1][axis] + reach_mm
    })
}

impl Side {
    /// `None` for a side stored as one spline.
    pub(super) fn of(segment: &ProfileSegment) -> Option<Self> {
        Some(match segment {
            ProfileSegment::Line { start_mm, end_mm } => Self::Exact(Segment::Line {
                start: *start_mm,
                end: *end_mm,
            }),
            ProfileSegment::CircularArc {
                start_mm,
                end_mm,
                center_mm,
                clockwise,
            } => Self::Exact(Segment::Arc {
                start: *start_mm,
                end: *end_mm,
                center: *center_mm,
                ccw: !clockwise,
            }),
            ProfileSegment::CubicBezier {
                start_mm,
                control_1_mm,
                control_2_mm,
                end_mm,
            } => Self::Cubic(CubicBezier::new([
                *start_mm,
                *control_1_mm,
                *control_2_mm,
                *end_mm,
            ])),
            ProfileSegment::Spline { .. } => return None,
        })
    }

    pub(super) fn profile_segment(&self) -> ProfileSegment {
        match *self {
            Self::Exact(Segment::Line { start, end }) => ProfileSegment::Line {
                start_mm: start,
                end_mm: end,
            },
            Self::Exact(Segment::Arc {
                start,
                end,
                center,
                ccw,
            }) => ProfileSegment::CircularArc {
                start_mm: start,
                end_mm: end,
                center_mm: center,
                clockwise: !ccw,
            },
            Self::Cubic(curve) => {
                let [start_mm, control_1_mm, control_2_mm, end_mm] = curve.points;
                ProfileSegment::CubicBezier {
                    start_mm,
                    control_1_mm,
                    control_2_mm,
                    end_mm,
                }
            }
        }
    }

    pub(super) fn reversed(&self) -> Self {
        match self {
            Self::Exact(segment) => Self::Exact(segment.reversed()),
            Self::Cubic(curve) => {
                let [a, b, c, d] = curve.points;
                Self::Cubic(CubicBezier::new([d, c, b, a]))
            }
        }
    }

    pub(super) fn start(&self) -> Point {
        match self {
            Self::Exact(segment) => segment.start(),
            Self::Cubic(curve) => curve.points[0],
        }
    }

    pub(super) fn end(&self) -> Point {
        match self {
            Self::Exact(segment) => segment.end(),
            Self::Cubic(curve) => curve.points[3],
        }
    }

    /// Its length, for a cubic at most as much as its control points are apart.
    pub(super) fn length(&self) -> f64 {
        match self {
            Self::Exact(segment) => segment.length(),
            Self::Cubic(curve) => (curve.points.windows(2))
                .map(|pair| distance(pair[0], pair[1]))
                .sum(),
        }
    }

    pub(super) fn at(&self, share: f64) -> Point {
        match self {
            Self::Exact(Segment::Line { start, end }) => {
                [0, 1].map(|axis| start[axis] + (end[axis] - start[axis]) * share)
            }
            Self::Exact(
                arc @ Segment::Arc {
                    start, center, ccw, ..
                },
            ) => {
                let turned = arc.sweep() * share;
                let (sin, cos) = (if *ccw { turned } else { -turned }).sin_cos();
                let [x, y] = sub(*start, *center);
                [center[0] + cos * x - sin * y, center[1] + sin * x + cos * y]
            }
            Self::Cubic(curve) => curve.eval(share),
        }
    }

    /// How the point moves as the share grows.
    fn speed(&self, share: f64) -> Point {
        match self {
            Self::Exact(segment) => {
                let length = segment.length();
                (segment.tangent_at(self.at(share))).map(|value| value * length)
            }
            Self::Cubic(curve) => curve.derivative(share),
        }
    }

    /// The directions it leaves its start and reaches its end in.
    pub(super) fn directions(&self) -> [Point; 2] {
        match self {
            Self::Exact(segment) => {
                [segment.start(), segment.end()].map(|end| segment.tangent_at(end))
            }
            Self::Cubic(curve) => [0.0, 1.0].map(|share| way(curve, share)),
        }
    }

    /// The part of it between two places on it; the points given are its ends.
    pub(super) fn part(&self, (from, start): Place, (to, end): Place) -> Self {
        match self {
            Self::Exact(segment) => Self::Exact(segment.with_ends(start, end)),
            Self::Cubic(curve) => {
                let [a, b, c, d] = cut(curve, from, to).points;
                let moved = |control: Point, from: Point, to: Point| {
                    [0, 1].map(|axis| control[axis] + to[axis] - from[axis])
                };
                Self::Cubic(CubicBezier::new([
                    start,
                    moved(b, a, start),
                    moved(c, d, end),
                    end,
                ]))
            }
        }
    }

    /// Lines and arcs that run as this side does, to tell the way round.
    pub(super) fn traced(&self) -> Vec<Segment> {
        match self {
            Self::Exact(segment) => vec![*segment],
            Self::Cubic(curve) => (CHECKED.windows(2))
                .map(|ends| Segment::Line {
                    start: curve.eval(ends[0]),
                    end: curve.eval(ends[1]),
                })
                .collect(),
        }
    }

    /// A box that holds it.
    pub(super) fn bounds(&self) -> [Point; 2] {
        match self {
            Self::Exact(segment) => segment.bounds(),
            Self::Cubic(curve) => {
                let of = |pick: fn(f64, f64) -> f64| {
                    [0, 1].map(|axis| {
                        (curve.points.iter())
                            .map(|point| point[axis])
                            .fold(curve.points[0][axis], pick)
                    })
                };
                [of(f64::min), of(f64::max)]
            }
        }
    }

    /// Whether every point of it is at least `distance_mm` from `point`.
    pub(super) fn clears(&self, point: Point, distance_mm: f64) -> bool {
        if apart(self.bounds(), [point; 2], distance_mm) {
            return true;
        }
        match self {
            Self::Exact(segment) => segment.distance_to(point) >= distance_mm,
            Self::Cubic(curve) => {
                // The distance falls before the nearest point and grows after it.
                let grows =
                    |share: f64| dot(sub(curve.eval(share), point), curve.derivative(share)) > 0.0;
                let far = |share: f64| distance(curve.eval(share), point) >= distance_mm;
                far(0.0)
                    && far(1.0)
                    && (0..CROSSING_SPANS).all(|step| {
                        let mut from = f64::from(step) * CROSSING_SPAN;
                        let mut to = from + CROSSING_SPAN;
                        if grows(from) || !grows(to) {
                            return far(to);
                        }
                        for _ in 0..HALVINGS {
                            let middle = (from + to) / 2.0;
                            if grows(middle) {
                                to = middle;
                            } else {
                                from = middle;
                            }
                        }
                        far(from)
                    })
            }
        }
    }

    /// Where it meets `other`: how far along each, and the point.
    pub(super) fn meetings(&self, other: &Self) -> Vec<(f64, f64, Point)> {
        if apart(self.bounds(), other.bounds(), LOOP_TOLERANCE_MM) {
            return Vec::new();
        }
        if let (Self::Exact(left), Self::Exact(right)) = (self, other) {
            let share = |segment: &Segment, point: Point| {
                segment.with_ends(segment.start(), point).length() / segment.length()
            };
            return (intersections(left, right).into_iter())
                .map(|point| (share(left, point), share(right, point), point))
                .collect();
        }
        let mut meetings: Vec<(f64, f64, Point)> = Vec::new();
        let mut spans = vec![([0.0, 1.0], [0.0, 1.0])];
        while let Some((left, right)) = spans.pop() {
            let bounds = [self.span_bounds(left), other.span_bounds(right)];
            if apart(bounds[0], bounds[1], LOOP_TOLERANCE_MM) {
                continue;
            }
            // A line that is crossed is looked at whole.
            let width = |side: &Self, [from, to]: [f64; 2]| match side {
                Self::Exact(Segment::Line { .. }) => 0.0,
                _ => to - from,
            };
            let widest = width(self, left).max(width(other, right));
            let close = widest <= CROSSING_SPAN
                && (widest <= TURNING_SPAN || self.crosses(other, left, right));
            let halves = |side: &Self, [low, high]: [Point; 2], [from, to]: [f64; 2]| {
                let middle = (from + to) / 2.0;
                let long = to - from > TURNING_SPAN
                    && distance(low, high) > 2.0 * LOOP_TOLERANCE_MM
                    && (widest <= CROSSING_SPAN || width(side, [from, to]) > CROSSING_SPAN);
                (!close && long).then_some([[from, middle], [middle, to]])
            };
            match (
                halves(self, bounds[0], left),
                halves(other, bounds[1], right),
            ) {
                (None, None) => {
                    let meeting = self.meeting_near(other, left, right);
                    meetings.extend(meeting.filter(|(.., point)| {
                        (meetings.iter())
                            .all(|(.., met)| distance(*met, *point) > LOOP_TOLERANCE_MM)
                    }));
                }
                (lefts, rights) => {
                    let rights = rights.map_or_else(|| vec![right], Vec::from);
                    for left in lefts.map_or_else(|| vec![left], Vec::from) {
                        spans.extend(rights.iter().map(|right| (left, *right)));
                    }
                }
            }
        }
        meetings
    }

    /// Whether the spans `left` of this side and `right` of `other` run across each other
    /// rather than along.
    fn crosses(&self, other: &Self, left: [f64; 2], right: [f64; 2]) -> bool {
        let [along, across] = [(self, left), (other, right)]
            .map(|(side, [from, to])| direction(side.speed((from + to) / 2.0)));
        matches!((along, across), (Some(along), Some(across)) if cross(along, across).abs() > ACROSS)
    }

    fn span_bounds(&self, [from, to]: [f64; 2]) -> [Point; 2] {
        match self {
            Self::Exact(segment) => segment.with_ends(self.at(from), self.at(to)).bounds(),
            Self::Cubic(curve) => Self::Cubic(cut(curve, from, to)).bounds(),
        }
    }

    /// The one place the spans `left` of this side and `right` of `other` meet, by Newton's
    /// method.
    fn meeting_near(
        &self,
        other: &Self,
        left: [f64; 2],
        right: [f64; 2],
    ) -> Option<(f64, f64, Point)> {
        const STEPS: usize = 24;
        let [mut a, mut b] = [left, right].map(|[from, to]| (from + to) / 2.0);
        // Never far out of the spans, where the curves run on somewhere else.
        let kept = |share: f64, [from, to]: [f64; 2]| {
            share.clamp((2.0 * from - to).max(0.0), (2.0 * to - from).min(1.0))
        };
        // Curves that run beside each other within a rounding do not meet: the search has to
        // come to rest, at an end of a side at the latest.
        let mut rests = false;
        for _ in 0..STEPS {
            let gap = sub(other.at(b), self.at(a));
            let [along, across] = [self.speed(a), other.speed(b)];
            let turn = cross(along, across);
            let speeds = [along, across].map(|speed| speed[0].hypot(speed[1]));
            if turn.abs() <= NEGLIGIBLE * speeds[0] * speeds[1] {
                return None;
            }
            let next = [a + cross(gap, across) / turn, b + cross(gap, along) / turn];
            rests = [(next[0], a, speeds[0]), (next[1], b, speeds[1])]
                .iter()
                .all(|(next, last, speed)| {
                    (next.clamp(0.0, 1.0) - last).abs() * speed <= LOOP_TOLERANCE_MM
                });
            a = kept(next[0], left);
            b = kept(next[1], right);
        }
        let point = self.at(a);
        (rests && distance(point, other.at(b)) <= LOOP_TOLERANCE_MM).then_some((a, b, point))
    }

    /// The sides that lie `distance_mm` to the right of this one, `None` when they are too
    /// many. The stretches where it bends tighter than that are left out: every point
    /// there has another one of this side nearer.
    pub(super) fn moved(&self, distance_mm: f64) -> Option<Vec<Moved>> {
        match self {
            Self::Exact(segment) => {
                let moved = shift_right(*segment, distance_mm);
                Some(
                    (moved.map(Self::Exact).map(Moved::from))
                        .into_iter()
                        .collect(),
                )
            }
            Self::Cubic(curve) => fitted_cubics(curve, distance_mm),
        }
    }
}

/// A side of the offset and, for a fitted one, the cubic it follows from one share of it to
/// another.
#[derive(Clone, Copy, Debug)]
pub(super) struct Moved {
    pub(super) side: Side,
    source: Option<(CubicBezier<2>, [f64; 2])>,
}

impl From<Side> for Moved {
    fn from(side: Side) -> Self {
        Self { side, source: None }
    }
}

impl Moved {
    /// The point of the offset itself at `share` of the side.
    pub(super) fn exact(&self, share: f64, distance_mm: f64) -> Point {
        let Some((curve, [from, to])) = &self.source else {
            return self.side.at(share);
        };
        let share = from + (to - from) * share;
        right_of(curve.eval(share), way(curve, share), distance_mm)
    }

    pub(super) const fn is_fitted(&self) -> bool {
        self.source.is_some()
    }

    /// How far the side may be off the offset itself.
    pub(super) const fn inaccuracy_mm(&self) -> f64 {
        match self.source {
            None => LOOP_TOLERANCE_MM,
            Some(_) => LOOP_TOLERANCE_MM + CURVE_OFFSET_APPROXIMATION_MM,
        }
    }
}

/// The cubics through the offset of `curve` to the right of its way, each with the ends and
/// the end directions of the exact offset; see [`Side::moved`].
fn fitted_cubics(curve: &CubicBezier<2>, distance_mm: f64) -> Option<Vec<Moved>> {
    let bend = |axis: usize, share: f64| {
        let [_, _, square, cube] = curve.power_coefficients(axis);
        2.0 * square + 6.0 * cube * share
    };
    // The point of the offset, how it moves as the share grows, how much faster than the
    // curve, and the way across.
    let offset_at = |share: f64| {
        let speed = curve.derivative(share);
        let way = way(curve, share);
        // Where the curve stands still it bends as it does right beside.
        let moving = if dot(speed, speed) > NEGLIGIBLE {
            share
        } else {
            share
                + if share < 0.5 {
                    TURNING_SPAN
                } else {
                    -TURNING_SPAN
                }
        };
        let beside = curve.derivative(moving);
        let curvature = cross(beside, [0, 1].map(|axis| bend(axis, moving)))
            / dot(beside, beside).max(NEGLIGIBLE).powf(1.5);
        let stretch = 1.0 + distance_mm * curvature;
        (
            right_of(curve.eval(share), way, distance_mm),
            speed.map(|value| value * stretch),
            stretch,
            right_of([0.0; 2], way, 1.0),
        )
    };
    let mut fitted = Vec::new();
    // Spans still to fit, the next one last; one that is not close is halved.
    let mut spans = vec![[0.0, 1.0]];
    while let Some([from, to]) = spans.pop() {
        let checked = CHECKED.map(|share| offset_at(from + (to - from) * share));
        let forward = (checked.iter()).filter(|(_, _, stretch, _)| *stretch > 0.0);
        let shortest = match forward.count() {
            0 => LOOKED_AT_SPAN,
            count if count == checked.len() => 0.0,
            _ => TURNING_SPAN,
        };
        if to - from <= shortest {
            continue;
        }
        let third = (to - from) / 3.0;
        let [(start, leaving, ..), .., (end, arriving, ..)] = checked;
        let piece = CubicBezier::new([
            start,
            [0, 1].map(|axis| start[axis] + leaving[axis] * third),
            [0, 1].map(|axis| end[axis] - arriving[axis] * third),
            end,
        ]);
        let close = shortest == 0.0
            && (CHECKED.iter().zip(&checked)).all(|(share, (exact, _, _, across))| {
                dot(sub(piece.eval(*share), *exact), *across).abs() <= CURVE_OFFSET_APPROXIMATION_MM
            });
        if close {
            fitted.push(Moved {
                side: Side::Cubic(piece),
                source: Some((*curve, [from, to])),
            });
        } else if fitted.len() + spans.len() < limits::PLANAR_PROFILE_SEGMENTS {
            let middle = (from + to) / 2.0;
            spans.extend([[middle, to], [from, middle]]);
        } else {
            return None;
        }
    }
    Some(fitted)
}
