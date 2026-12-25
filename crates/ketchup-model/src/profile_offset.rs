//! A drawn closed outline moved out or in by a distance, as a new outline: every point of
//! it is that far from the nearest point of the drawn one (review R1223og-PP-9). Lines and
//! arcs stay exact; the offset of a cubic is no cubic and is fitted with several.
use crate::cam_offset::{
    LOOP_TOLERANCE_MM, Point, Segment, curve_intersections, distance, intersections,
    keeps_direction, same_curve, self_intersects, shift_right, signed_area,
};
use crate::document::ProfileSegment;
use crate::tolerance::{
    CURVE_OFFSET_APPROXIMATION_MM, DEFAULT_LINEAR_TOLERANCE_MM, NEGLIGIBLE, limits,
};
use ketchup_geometry::linalg::{CubicBezier, cross2 as cross, dot2 as dot, sub2 as sub};

/// Where along a cubic the lines it is checked for crossings by begin and end.
const CHECKED: [f64; 5] = [0.0, 0.25, 0.5, 0.75, 1.0];

/// Why an outline has no offset at a distance.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProfileOffsetRefusal {
    /// Open, without an area, or stored as one spline.
    NotAnOutline,
    /// Nothing is left, or a curve bends tighter than the distance.
    Collapses,
    /// The outline falls apart into several.
    Splits,
    /// A curve that is no arc meets the next side in a corner the offset cuts short.
    CurvedCorner,
    /// More than [`limits::PLANAR_PROFILE_SEGMENTS`] sides, before or after.
    TooManySides,
}

/// One side of an outline.
#[derive(Clone, Copy, Debug)]
enum Side {
    Exact(Segment),
    Cubic(CubicBezier<2>),
}

impl Side {
    fn of(segment: &ProfileSegment) -> Option<Self> {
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

    fn profile_segment(&self) -> ProfileSegment {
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

    fn reversed(&self) -> Self {
        match self {
            Self::Exact(segment) => Self::Exact(segment.reversed()),
            Self::Cubic(curve) => {
                let [a, b, c, d] = curve.points;
                Self::Cubic(CubicBezier::new([d, c, b, a]))
            }
        }
    }

    fn start(&self) -> Point {
        match self {
            Self::Exact(segment) => segment.start(),
            Self::Cubic(curve) => curve.points[0],
        }
    }

    fn end(&self) -> Point {
        match self {
            Self::Exact(segment) => segment.end(),
            Self::Cubic(curve) => curve.points[3],
        }
    }

    /// This side from `start` to `end`, each at most a rounding or a trim away.
    fn between(self, start: Point, end: Point) -> Self {
        match self {
            Self::Exact(segment) => Self::Exact(segment.with_ends(start, end)),
            Self::Cubic(curve) => {
                let [a, b, c, d] = curve.points;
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

    /// The directions it leaves its start and reaches its end in; `None` for a cubic with a
    /// control point on its end.
    fn directions(&self) -> Option<[Point; 2]> {
        match self {
            Self::Exact(segment) => {
                Some([segment.start(), segment.end()].map(|end| segment.tangent_at(end)))
            }
            Self::Cubic(curve) => {
                let [Some(leaving), Some(arriving)] =
                    [0.0, 1.0].map(|t| direction(curve.derivative(t)))
                else {
                    return None;
                };
                Some([leaving, arriving])
            }
        }
    }

    /// Lines and arcs that run as this side does, to look for crossings and the way round.
    fn traced(&self) -> Vec<Segment> {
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
}

fn direction(vector: Point) -> Option<Point> {
    let length = vector[0].hypot(vector[1]);
    (length > NEGLIGIBLE).then(|| vector.map(|value| value / length))
}

/// `point` moved by `distance_mm` to the right of `direction`.
fn right_of(point: Point, direction: Point, distance_mm: f64) -> Point {
    [
        point[0] + direction[1] * distance_mm,
        point[1] - direction[0] * distance_mm,
    ]
}

/// The outline `distance_mm` outside the closed outline `segments`, or inside it for a
/// negative distance. Corners the offset opens are rounded, corners it closes stay sharp,
/// and a side with no point that far from all the others is left out. It runs round the
/// same way as `segments`.
pub fn offset_profile(
    segments: &[ProfileSegment],
    distance_mm: f64,
) -> Result<Vec<ProfileSegment>, ProfileOffsetRefusal> {
    if segments.len() > limits::PLANAR_PROFILE_SEGMENTS {
        return Err(ProfileOffsetRefusal::TooManySides);
    }
    let sides = (segments.iter().map(Side::of))
        .collect::<Option<Vec<_>>>()
        .ok_or(ProfileOffsetRefusal::NotAnOutline)?;
    let joined = (0..sides.len()).all(|index| {
        let next = sides[(index + 1) % sides.len()].start();
        distance(sides[index].end(), next) <= LOOP_TOLERANCE_MM
    });
    let traced = (sides.iter().flat_map(Side::traced)).collect::<Vec<_>>();
    let area = signed_area(&traced);
    if !joined || area.abs() <= LOOP_TOLERANCE_MM {
        return Err(ProfileOffsetRefusal::NotAnOutline);
    }
    // To the right of the way round is outside when it runs counter-clockwise.
    let turned = (area > 0.0) != (distance_mm > 0.0);
    let run = |sides: &[Side]| -> Vec<Side> {
        if turned {
            sides.iter().rev().map(Side::reversed).collect()
        } else {
            sides.to_vec()
        }
    };
    let sides = run(&sides);
    let exact = (sides.iter())
        .map(|side| match side {
            Side::Exact(segment) => Some(*segment),
            Side::Cubic(_) => None,
        })
        .collect::<Option<Vec<_>>>();
    let offset = match exact {
        Some(exact) => offset_exact(&exact, distance_mm.abs())?
            .into_iter()
            .map(Side::Exact)
            .collect(),
        None => offset_curved(&sides, distance_mm.abs())?,
    };
    if offset.len() > limits::PLANAR_PROFILE_SEGMENTS {
        return Err(ProfileOffsetRefusal::TooManySides);
    }
    Ok(run(&offset).iter().map(Side::profile_segment).collect())
}

/// The box a line or an arc of a profile fits in; `None` for any other curve.
#[must_use]
pub fn segment_bounds(segment: &ProfileSegment) -> Option<[Point; 2]> {
    match Side::of(segment)? {
        Side::Exact(segment) => Some(segment.bounds()),
        Side::Cubic(_) => None,
    }
}

/// Why lines and arcs that lead back to where they began make no outline.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OutlineFault {
    /// Two of them cross, touch or run along each other away from where they join.
    Crosses,
    /// Nothing lies between them.
    NoArea,
}

/// What is wrong with the closed outline `segments` of lines and arcs. A document may hold
/// such an outline, written before it was asked; a stored spline is not looked at.
#[must_use]
pub fn closed_outline_fault(segments: &[ProfileSegment]) -> Option<OutlineFault> {
    let sides = (segments.iter().map(Side::of)).collect::<Option<Vec<_>>>()?;
    let traced = (sides.iter().flat_map(Side::traced)).collect::<Vec<_>>();
    let round = traced.iter().map(Segment::length).sum::<f64>();
    // Twice the area of a strip is its width times the way round it.
    let empty = signed_area(&traced).abs() <= limits::MIN_LENGTH_MM * round;
    // There and back on one line or arc. Two loops of a figure of eight cancel out too.
    if empty && traced.iter().all(|side| same_curve(&traced[0], side)) {
        return Some(OutlineFault::NoArea);
    }
    if self_intersects(&traced, DEFAULT_LINEAR_TOLERANCE_MM) {
        return Some(OutlineFault::Crosses);
    }
    empty.then_some(OutlineFault::NoArea)
}

/// The arc about the corner the offset opens between two sides, or `None` where it closes
/// the corner or the sides go on smoothly.
fn corner_arc(vertex: Point, arriving: Point, leaving: Point, distance_mm: f64) -> Option<Segment> {
    let [start, end] = [arriving, leaving].map(|way| right_of(vertex, way, distance_mm));
    let turn = cross(arriving, leaving);
    // Straight back on itself is the tip of a sliver, which the offset goes round.
    let opens = turn > NEGLIGIBLE || (turn > -NEGLIGIBLE && dot(arriving, leaving) < 0.0);
    (opens && distance(start, end) > LOOP_TOLERANCE_MM).then_some(Segment::Arc {
        start,
        end,
        center: vertex,
        ccw: true,
    })
}

/// Offsets a loop of lines and arcs to the right of its way round. Every point at the
/// distance lies on a side moved by it or on an arc about an opened corner; of these, cut
/// where they meet, the pieces with nothing of the loop nearer are the result.
fn offset_exact(
    segments: &[Segment],
    distance_mm: f64,
) -> Result<Vec<Segment>, ProfileOffsetRefusal> {
    let segments = (segments.iter().copied())
        .filter(|segment| segment.length() > LOOP_TOLERANCE_MM)
        .collect::<Vec<_>>();
    let mut moved = Vec::with_capacity(segments.len() * 2);
    for (index, segment) in segments.iter().enumerate() {
        // An arc no wider than the distance has no point that far from it on this side.
        moved.extend(shift_right(*segment, distance_mm));
        let next = &segments[(index + 1) % segments.len()];
        let vertex = segment.end();
        moved.extend(corner_arc(
            vertex,
            segment.tangent_at(vertex),
            next.tangent_at(vertex),
            distance_mm,
        ));
    }
    let mut cuts = vec![Vec::new(); moved.len()];
    for (first, left) in moved.iter().enumerate() {
        for (second, right) in moved.iter().enumerate().skip(first + 1) {
            for point in intersections(left, right) {
                cuts[first].push(point);
                cuts[second].push(point);
            }
        }
    }
    let mut pieces = Vec::new();
    for (index, (segment, cuts)) in moved.iter().zip(cuts).enumerate() {
        let ends = [segment.start(), segment.end()];
        let mut points = (cuts.into_iter())
            .filter(|point| (ends.iter()).all(|end| distance(*end, *point) > LOOP_TOLERANCE_MM))
            .collect::<Vec<_>>();
        let along = |point: &Point| segment.with_ends(ends[0], *point).length();
        points.sort_by(|a, b| along(a).total_cmp(&along(b)));
        points.push(ends[1]);
        let mut from = ends[0];
        for to in points {
            if distance(from, to) <= LOOP_TOLERANCE_MM {
                continue;
            }
            let piece = segment.with_ends(from, to);
            let middle = piece.middle();
            if (segments.iter())
                .all(|side| side.distance_to(middle) >= distance_mm - LOOP_TOLERANCE_MM)
            {
                pieces.push((index, piece));
            }
            from = to;
        }
    }
    one_loop(pieces)
}

/// The one loop the pieces, each with the side it is of, make in the direction they run.
fn one_loop(mut pieces: Vec<(usize, Segment)>) -> Result<Vec<Segment>, ProfileOffsetRefusal> {
    let meets = |a: Point, b: Point| distance(a, b) <= 2.0 * LOOP_TOLERANCE_MM;
    let mut loops: Vec<Vec<Segment>> = Vec::new();
    while !pieces.is_empty() {
        let mut chain = vec![pieces.remove(0)];
        let start = chain[0].1.start();
        let mut end = chain[0].1.end();
        while !meets(end, start) {
            let Some(next) = (pieces.iter()).position(|(_, piece)| meets(piece.start(), end))
            else {
                break;
            };
            let (side, piece) = pieces.remove(next);
            end = piece.end();
            // A side cut only where another touches it goes on as one.
            match chain.last_mut() {
                Some((last_side, last)) if *last_side == side => {
                    *last = last.with_ends(last.start(), end);
                }
                _ => chain.push((side, piece)),
            }
        }
        if !meets(end, start) {
            continue;
        }
        let mut chain = chain
            .into_iter()
            .map(|(_, piece)| piece)
            .collect::<Vec<_>>();
        let count = chain.len();
        for index in 0..count {
            let before = chain[(index + count - 1) % count].end();
            chain[index] = chain[index].with_ends(before, chain[index].end());
        }
        // Pieces lying on each other enclose nothing.
        if signed_area(&chain).abs() > LOOP_TOLERANCE_MM {
            loops.push(chain);
        }
    }
    // A gap that closed leaves a hole inside, which runs the other way than the outline
    // round it, the largest.
    let largest = (loops.iter())
        .map(|chain| signed_area(chain))
        .max_by(|a, b| a.abs().total_cmp(&b.abs()))
        .ok_or(ProfileOffsetRefusal::Collapses)?;
    loops.retain(|chain| (signed_area(chain) > 0.0) == (largest > 0.0));
    match loops.pop() {
        Some(only) if loops.is_empty() => Ok(only),
        _ => Err(ProfileOffsetRefusal::Splits),
    }
}

/// The cubics through the offset of `curve` to the right of its way, each with the ends and
/// the end directions of the exact offset.
fn fitted_cubics(
    curve: &CubicBezier<2>,
    distance_mm: f64,
) -> Result<Vec<Side>, ProfileOffsetRefusal> {
    let second = |t: f64| {
        [0, 1].map(|axis| {
            let [_, _, square, cube] = curve.power_coefficients(axis);
            2.0 * square + 6.0 * cube * t
        })
    };
    // The point of the offset at `t`, how fast it moves and the way across; it stops where the curve bends
    // as tightly as the distance.
    let offset_at = |t: f64| {
        let speed = curve.derivative(t);
        let way = direction(speed).ok_or(ProfileOffsetRefusal::CurvedCorner)?;
        let stretch = 1.0 + distance_mm * cross(speed, second(t)) / dot(speed, speed).powf(1.5);
        if stretch <= LOOP_TOLERANCE_MM {
            return Err(ProfileOffsetRefusal::Collapses);
        }
        Ok((
            right_of(curve.eval(t), way, distance_mm),
            speed.map(|value| value * stretch),
            right_of([0.0; 2], way, 1.0),
        ))
    };
    let mut fitted = Vec::new();
    // Spans still to fit, the next one last; one that is not close is halved.
    let mut spans = vec![[0.0, 1.0]];
    while let Some([from, to]) = spans.pop() {
        let (start, leaving, _) = offset_at(from)?;
        let (end, arriving, _) = offset_at(to)?;
        let third = (to - from) / 3.0;
        let piece = CubicBezier::new([
            start,
            [0, 1].map(|axis| start[axis] + leaving[axis] * third),
            [0, 1].map(|axis| end[axis] - arriving[axis] * third),
            end,
        ]);
        let mut close = true;
        for share in &CHECKED[1..4] {
            let (exact, _, across) = offset_at(from + (to - from) * *share)?;
            let off = dot(sub(piece.eval(*share), exact), across).abs();
            close &= off <= CURVE_OFFSET_APPROXIMATION_MM;
        }
        if close {
            fitted.push(Side::Cubic(piece));
        } else if fitted.len() + spans.len() < limits::PLANAR_PROFILE_SEGMENTS {
            let middle = (from + to) / 2.0;
            spans.extend([[middle, to], [from, middle]]);
        } else {
            return Err(ProfileOffsetRefusal::TooManySides);
        }
    }
    Ok(fitted)
}

/// Offsets a loop that holds cubics to the right of its way round, side by side.
fn offset_curved(sides: &[Side], distance_mm: f64) -> Result<Vec<Side>, ProfileOffsetRefusal> {
    let count = sides.len();
    let mut moved = Vec::with_capacity(count);
    let mut directions = Vec::with_capacity(count);
    for side in sides {
        directions.push(
            side.directions()
                .ok_or(ProfileOffsetRefusal::CurvedCorner)?,
        );
        moved.push(match side {
            Side::Exact(segment) => {
                let shifted = shift_right(*segment, distance_mm);
                vec![Side::Exact(shifted.ok_or(ProfileOffsetRefusal::Collapses)?)]
            }
            Side::Cubic(curve) => fitted_cubics(curve, distance_mm)?,
        });
    }
    let whole = moved.clone();
    let mut offset = Vec::new();
    for index in 0..count {
        let next = (index + 1) % count;
        let vertex = sides[index].end();
        let (Some(last), Some(first)) =
            (moved[index].last().copied(), moved[next].first().copied())
        else {
            return Err(ProfileOffsetRefusal::Collapses);
        };
        let arc = corner_arc(
            vertex,
            directions[index][1],
            directions[next][0],
            distance_mm,
        );
        let meeting = match (arc, last, first) {
            (Some(_), ..) => None,
            _ if distance(last.end(), first.start()) <= LOOP_TOLERANCE_MM => Some(last.end()),
            (None, Side::Exact(left), Side::Exact(right)) => {
                let far = |point: &Point| distance(*point, vertex);
                let nearest = (curve_intersections(&left, &right).into_iter())
                    .min_by(|a, b| far(a).total_cmp(&far(b)));
                Some(nearest.ok_or(ProfileOffsetRefusal::Collapses)?)
            }
            _ => return Err(ProfileOffsetRefusal::CurvedCorner),
        };
        if let Some(meeting) = meeting {
            if let Some(last) = moved[index].last_mut() {
                *last = last.between(last.start(), meeting);
            }
            if let Some(first) = moved[next].first_mut() {
                *first = first.between(meeting, first.end());
            }
        }
        offset.push(arc);
    }
    let mut joined = Vec::new();
    for ((side, whole), arc) in moved.into_iter().zip(whole).zip(offset) {
        if let ([Side::Exact(trimmed)], [Side::Exact(whole)]) = (&side[..], &whole[..])
            && !keeps_direction(whole, trimmed)
        {
            return Err(ProfileOffsetRefusal::Collapses);
        }
        joined.extend(side);
        joined.extend(arc.map(Side::Exact));
    }
    let traced = (joined.iter().flat_map(Side::traced)).collect::<Vec<_>>();
    let before = (sides.iter().flat_map(Side::traced)).collect::<Vec<_>>();
    if (signed_area(&traced) > 0.0) != (signed_area(&before) > 0.0) || self_intersects(&traced, 0.0)
    {
        return Err(ProfileOffsetRefusal::Collapses);
    }
    Ok(joined)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::{ellipse_segments, polygon_segments};
    use std::f64::consts::PI;

    /// The area a closed outline encloses, its cubics taken as many chords.
    fn area(segments: &[ProfileSegment]) -> f64 {
        const CHORDS: u32 = 1024;
        let traced = (segments.iter())
            .flat_map(|segment| match Side::of(segment).unwrap() {
                Side::Exact(segment) => vec![segment],
                Side::Cubic(curve) => (0..CHORDS)
                    .map(|index| Segment::Line {
                        start: curve.eval(f64::from(index) / f64::from(CHORDS)),
                        end: curve.eval(f64::from(index + 1) / f64::from(CHORDS)),
                    })
                    .collect(),
            })
            .collect::<Vec<_>>();
        for pair in segments.windows(2) {
            assert_eq!(pair[0].end_mm(), pair[1].start_mm());
        }
        assert_eq!(segments.last().unwrap().end_mm(), segments[0].start_mm());
        signed_area(&traced) / 2.0
    }

    #[track_caller]
    fn offsets_to(segments: &[ProfileSegment], distance_mm: f64, expected: f64) {
        for turned in [false, true] {
            let segments = if turned {
                (segments.iter().rev())
                    .map(|segment| Side::of(segment).unwrap().reversed().profile_segment())
                    .collect()
            } else {
                segments.to_vec()
            };
            let offset = offset_profile(&segments, distance_mm).unwrap();
            let (found, before) = (area(&offset), area(&segments));
            assert_eq!(found > 0.0, before > 0.0, "it runs round the same way");
            assert!(
                (found.abs() - expected).abs() <= 1.0e-5 * expected,
                "{} instead of {expected}",
                found.abs()
            );
        }
    }

    fn circle_segments(center: [f64; 2], radius: f64) -> Vec<ProfileSegment> {
        let half = |from: f64| ProfileSegment::CircularArc {
            start_mm: [center[0] + from, center[1]],
            end_mm: [center[0] - from, center[1]],
            center_mm: center,
            clockwise: false,
        };
        vec![half(radius), half(-radius)]
    }

    fn rectangle(width: f64, height: f64) -> Vec<ProfileSegment> {
        polygon_segments(&[[0.0, 0.0], [width, 0.0], [width, height], [0.0, height]])
    }

    /// A slot: two lines and two half circles.
    fn slot(length: f64, radius: f64) -> Vec<ProfileSegment> {
        let arc = |start_mm, end_mm, center_mm| ProfileSegment::CircularArc {
            start_mm,
            end_mm,
            center_mm,
            clockwise: false,
        };
        let line = |start_mm, end_mm| ProfileSegment::Line { start_mm, end_mm };
        vec![
            line([0.0, -radius], [length, -radius]),
            arc([length, -radius], [length, radius], [length, 0.0]),
            line([length, radius], [0.0, radius]),
            arc([0.0, radius], [0.0, -radius], [0.0, 0.0]),
        ]
    }

    /// A line running into an arc it is tangent to is no crossing, whichever way the arc
    /// then goes, though a rounding makes their line and circle meet twice.
    #[test]
    fn a_closed_outline_is_faulted_only_where_it_crosses_or_holds_nothing() {
        let line = |start_mm, end_mm| ProfileSegment::Line { start_mm, end_mm };
        for turn in (0..90).map(|step| f64::from(step) * 0.071) {
            let (sin, cos) = turn.sin_cos();
            let turned = |[x, y]: [f64; 2]| [x * cos - y * sin + 912.3, x * sin + y * cos - 77.7];
            for radius in [0.37, 13.7, 9_321.7] {
                let far = 3.0 * radius;
                // Tangent on both sides: a tab, whose sides go on into its round end, and
                // what is left of a square corner outside a quarter circle.
                let quarter =
                    |clockwise, start: [f64; 2], end: [f64; 2]| ProfileSegment::CircularArc {
                        start_mm: turned(start),
                        end_mm: turned(end),
                        center_mm: turned([radius, radius]),
                        clockwise,
                    };
                let tab = [
                    quarter(false, [0.0, radius], [radius, 0.0]),
                    line(turned([radius, 0.0]), turned([far, 0.0])),
                    line(turned([far, 0.0]), turned([far, far])),
                    line(turned([far, far]), turned([0.0, far])),
                    line(turned([0.0, far]), turned([0.0, radius])),
                ];
                let corner = [
                    line(turned([0.0, radius]), turned([0.0, 0.0])),
                    line(turned([0.0, 0.0]), turned([radius, 0.0])),
                    quarter(true, [radius, 0.0], [0.0, radius]),
                ];
                assert_eq!(closed_outline_fault(&tab), None, "{turn} {radius}");
                assert_eq!(closed_outline_fault(&corner), None, "{turn} {radius}");
            }
        }
        for whole in [slot(40.0, 10.0), circle_segments([3.0, 4.0], 5.0)] {
            assert_eq!(closed_outline_fault(&whole), None);
        }
        let through_the_side = ProfileSegment::CircularArc {
            start_mm: [40.0, 0.0],
            end_mm: [0.0, 0.0],
            center_mm: [20.0, 0.0],
            clockwise: false,
        };
        let crossing: [&[ProfileSegment]; 4] = [
            &polygon_segments(&[[0.0, 0.0], [10.0, 10.0], [10.0, 0.0], [0.0, 20.0]]),
            &polygon_segments(&[[0.0, 0.0], [10.0, 10.0], [10.0, 0.0], [0.0, 10.0]]),
            // An arc 20 high over a corner 10 high.
            &[
                line([0.0, 0.0], [20.0, 10.0]),
                line([20.0, 10.0], [20.0, 30.0]),
                line([20.0, 30.0], [40.0, 0.0]),
                through_the_side.clone(),
            ],
            // Back along its own side.
            &polygon_segments(&[
                [0.0, 0.0],
                [30.0, 0.0],
                [30.0, 20.0],
                [30.0, 5.0],
                [0.0, 5.0],
            ]),
        ];
        for segments in crossing {
            assert_eq!(closed_outline_fault(segments), Some(OutlineFault::Crosses));
        }
        for segments in [
            polygon_segments(&[[0.0, 0.0], [10.0, 0.0], [30.0, 0.0]]),
            vec![
                through_the_side.clone(),
                Side::of(&through_the_side)
                    .unwrap()
                    .reversed()
                    .profile_segment(),
            ],
        ] {
            assert_eq!(closed_outline_fault(&segments), Some(OutlineFault::NoArea));
        }
    }

    #[test]
    fn a_polygon_grows_with_round_corners_and_shrinks_with_sharp_ones() {
        let l_shape = polygon_segments(&[
            [0.0, 0.0],
            [100.0, 0.0],
            [100.0, 30.0],
            [30.0, 30.0],
            [30.0, 60.0],
            [0.0, 60.0],
        ]);
        offsets_to(&rectangle(40.0, 30.0), 5.0, 1200.0 + 700.0 + PI * 25.0);
        offsets_to(&rectangle(40.0, 30.0), -5.0, 600.0);
        // Five corners round, the sixth loses a square; and the other way round.
        let quarters = 25.0 * PI * 1.25 - 25.0;
        offsets_to(&l_shape, 5.0, 3900.0 + 320.0 * 5.0 + quarters);
        offsets_to(
            &l_shape,
            -5.0,
            3900.0 - 320.0 * 5.0 + 5.0 * 25.0 - 25.0 * PI / 4.0,
        );
    }

    #[test]
    fn circles_and_arcs_stay_arcs_and_a_bend_the_offset_swallows_becomes_a_corner() {
        let circle = circle_segments([3.0, 4.0], 15.0);
        offsets_to(&circle, 5.0, PI * 400.0);
        offsets_to(&circle, -5.0, PI * 100.0);
        offsets_to(&slot(40.0, 10.0), 5.0, 40.0 * 30.0 + PI * 225.0);
        offsets_to(&slot(40.0, 10.0), -4.0, 40.0 * 12.0 + PI * 36.0);
        // The rounded rectangle an offset by 5 draws, back by more than its rounding.
        let rounded = offset_profile(&rectangle(40.0, 30.0), 5.0).unwrap();
        offsets_to(&rounded, -5.0, 1200.0);
        offsets_to(&rounded, -8.0, 34.0 * 24.0);
    }

    #[test]
    fn an_ellipse_grows_and_shrinks_with_few_cubics() {
        // The perimeter of a 20 x 10 ellipse is 96.884482.
        let ellipse = ellipse_segments([0.0, 0.0], 20.0, 10.0, 0.3);
        let own = area(&ellipse);
        let grown = offset_profile(&ellipse, 5.0).unwrap();
        assert!(grown.len() <= 32, "{} cubics", grown.len());
        for distance in [5.0, -4.0] {
            let expected = own + 96.884 * distance + PI * distance * distance;
            // The drawn cubics are 0.03 % off the ellipse the perimeter is of.
            let offset = area(&offset_profile(&ellipse, distance).unwrap());
            assert!((offset - expected).abs() < 0.2, "{offset} {expected}");
        }
        assert_eq!(
            offset_profile(&ellipse, -6.0),
            Err(ProfileOffsetRefusal::Collapses)
        );
    }

    /// Half an ellipse on a rectangle: smooth where they join, sharp at the foot.
    #[test]
    fn lines_and_curves_together_are_offset() {
        let line = |start_mm, end_mm| ProfileSegment::Line { start_mm, end_mm };
        let mut arch = ellipse_segments([20.0, 30.0], 20.0, 15.0, 0.0)[..2].to_vec();
        arch.extend([
            line([0.0, 30.0], [0.0, 0.0]),
            line([0.0, 0.0], [40.0, 0.0]),
            line([40.0, 0.0], [40.0, 30.0]),
        ]);
        let area_of = |distance_mm| area(&offset_profile(&arch, distance_mm).unwrap());
        // Simpson over the offset distance: the area grows by the length of the outline.
        let own = area(&arch);
        let grown = area_of(4.0) - own;
        let halfway = area_of(2.0) - own;
        // Length L and turn: L*d + c*d*d for every d, the corners round.
        let curve = (grown - 2.0 * halfway) / 8.0;
        assert!((curve - PI).abs() < 1.0e-3, "{curve}");
        // Inwards the two square corners at the foot are trimmed, not rounded.
        let shrunk = own - area_of(-2.0);
        let length = (halfway - PI * 4.0) / 2.0;
        let trimmed = PI / 2.0 + 2.0;
        assert!((shrunk - (length * 2.0 - trimmed * 4.0)).abs() < 1.0e-2);
    }

    #[test]
    fn an_offset_that_leaves_nothing_or_falls_apart_is_refused() {
        let refused = |segments: &[ProfileSegment], distance_mm| {
            offset_profile(segments, distance_mm).expect_err("refused")
        };
        for distance_mm in [-15.0, -16.0, -100.0] {
            assert_eq!(
                refused(&rectangle(40.0, 30.0), distance_mm),
                ProfileOffsetRefusal::Collapses
            );
        }
        assert_eq!(
            refused(&circle_segments([0.0, 0.0], 15.0), -15.0),
            ProfileOffsetRefusal::Collapses
        );
        // Two rooms joined by a passage 4 wide.
        let rooms = polygon_segments(&[
            [0.0, 0.0],
            [20.0, 0.0],
            [20.0, 8.0],
            [40.0, 8.0],
            [40.0, 0.0],
            [60.0, 0.0],
            [60.0, 20.0],
            [40.0, 20.0],
            [40.0, 12.0],
            [20.0, 12.0],
            [20.0, 20.0],
            [0.0, 20.0],
        ]);
        assert_eq!(refused(&rooms, -3.0), ProfileOffsetRefusal::Splits);
        assert_eq!(
            refused(&rectangle(40.0, 30.0)[..3], 5.0),
            ProfileOffsetRefusal::NotAnOutline
        );
    }

    /// A pocket whose mouth the offset closes: the outline round it all.
    #[test]
    fn a_gap_that_closes_leaves_the_outline_round_it() {
        let keyhole = polygon_segments(&[
            [0.0, 0.0],
            [60.0, 0.0],
            [60.0, 60.0],
            [32.0, 60.0],
            [32.0, 40.0],
            [45.0, 40.0],
            [45.0, 15.0],
            [15.0, 15.0],
            [15.0, 40.0],
            [28.0, 40.0],
            [28.0, 60.0],
            [0.0, 60.0],
        ]);
        let grown = area(&offset_profile(&keyhole, 3.0).unwrap());
        // The mouth, 4 wide, dips where the two corners' circles meet.
        let whole = 3600.0 + 240.0 * 3.0 + PI * 9.0;
        assert!(grown < whole && grown > whole - 4.0, "{grown} {whole}");
    }
}
