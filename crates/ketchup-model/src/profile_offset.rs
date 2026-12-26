//! A drawn closed outline moved out or in by a distance, as new outlines: every point of
//! them is that far from the nearest point of the drawn one (review R1223og-PP-9). Lines
//! and arcs stay exact; the offset of a cubic is no cubic and is fitted with several.
mod side;

use crate::cam_offset::{
    LOOP_TOLERANCE_MM, Point, Segment, distance, right_of, same_curve, self_intersects, signed_area,
};
use crate::document::ProfileSegment;
use crate::tolerance::{
    CURVE_OFFSET_APPROXIMATION_MM, DEFAULT_LINEAR_TOLERANCE_MM, NEGLIGIBLE, limits,
};
use ketchup_geometry::linalg::{cross2 as cross, dot2 as dot};
use side::{Moved, Place, Side};

/// Why an outline has no offset at a distance.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProfileOffsetRefusal {
    /// Open, without an area, or stored as one spline.
    NotAnOutline,
    /// No point is that far from the outline.
    Collapses,
    /// More than [`limits::PLANAR_PROFILE_SEGMENTS`] sides, before or after.
    TooManySides,
}

/// The outlines `distance_mm` outside the closed outline `segments`, or inside it for a
/// negative distance, the largest first: several where it falls apart, or where a gap it
/// closes leaves a hole inside. Corners the offset opens are rounded, corners it closes stay
/// sharp, and what has no point that far from all the rest is left out. They run round the
/// same way as `segments`.
pub fn offset_profile(
    segments: &[ProfileSegment],
    distance_mm: f64,
) -> Result<Vec<Vec<ProfileSegment>>, ProfileOffsetRefusal> {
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
    let area = double_area(&sides);
    if !joined || area.abs() <= LOOP_TOLERANCE_MM {
        return Err(ProfileOffsetRefusal::NotAnOutline);
    }
    // To the right of the way round is outside when it runs counter-clockwise.
    let mut run = sides;
    if (area > 0.0) != (distance_mm > 0.0) {
        run = turned(&run);
    }
    let mut outlines = offset_right(&run, distance_mm.abs())?;
    if outlines.is_empty() {
        return Err(ProfileOffsetRefusal::Collapses);
    }
    if (outlines.iter()).any(|outline| outline.len() > limits::PLANAR_PROFILE_SEGMENTS) {
        return Err(ProfileOffsetRefusal::TooManySides);
    }
    let size = |outline: &Vec<Side>| double_area(outline).abs();
    outlines.sort_by(|a, b| size(b).total_cmp(&size(a)));
    Ok((outlines.into_iter())
        .map(|outline| {
            let same_way = (double_area(&outline) > 0.0) == (area > 0.0);
            let outline = if same_way { outline } else { turned(&outline) };
            outline.iter().map(Side::profile_segment).collect()
        })
        .collect())
}

/// Twice the area `sides` enclose, positive when they run counter-clockwise.
fn double_area(sides: &[Side]) -> f64 {
    signed_area(&sides.iter().flat_map(Side::traced).collect::<Vec<_>>())
}

/// `sides` the other way round.
fn turned(sides: &[Side]) -> Vec<Side> {
    sides.iter().rev().map(Side::reversed).collect()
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
fn corner_arc(vertex: Point, arriving: Point, leaving: Point, distance_mm: f64) -> Option<Side> {
    let [start, end] = [arriving, leaving].map(|way| right_of(vertex, way, distance_mm));
    let turn = cross(arriving, leaving);
    // Straight back on itself is the tip of a sliver, which the offset goes round.
    let opens = turn > NEGLIGIBLE || (turn > -NEGLIGIBLE && dot(arriving, leaving) < 0.0);
    (opens && distance(start, end) > LOOP_TOLERANCE_MM).then_some(Side::Exact(Segment::Arc {
        start,
        end,
        center: vertex,
        ccw: true,
    }))
}

/// A stretch of the side with the number `side` that belongs to the offset.
#[derive(Clone, Copy)]
struct Piece {
    side: usize,
    from: Place,
    to: Place,
}

fn meets(a: Point, b: Point) -> bool {
    distance(a, b) <= 2.0 * LOOP_TOLERANCE_MM
}

/// How far a fitted side and the one it lies on may be off together, with some to spare.
const FIT_MM: f64 = 3.0 * CURVE_OFFSET_APPROXIMATION_MM;

/// Offsets a loop to the right of its way round. Every point at the distance lies on a
/// side moved by it or on an arc about an opened corner; of these, cut where they meet, the
/// pieces with nothing of the loop nearer are the result.
fn offset_right(sides: &[Side], distance_mm: f64) -> Result<Vec<Vec<Side>>, ProfileOffsetRefusal> {
    let sides = (sides.iter().copied())
        .filter(|side| side.length() > LOOP_TOLERANCE_MM)
        .collect::<Vec<_>>();
    let mut moved = Vec::with_capacity(sides.len() * 2);
    for (index, side) in sides.iter().enumerate() {
        moved.extend(
            side.moved(distance_mm)
                .ok_or(ProfileOffsetRefusal::TooManySides)?,
        );
        let [_, arriving] = side.directions();
        let [leaving, _] = sides[(index + 1) % sides.len()].directions();
        moved.extend(corner_arc(side.end(), arriving, leaving, distance_mm).map(Moved::from));
    }
    let mut cuts: Vec<Vec<Place>> = vec![Vec::new(); moved.len()];
    for (first, left) in moved.iter().enumerate() {
        for (second, right) in moved.iter().enumerate().skip(first + 1) {
            for (along_left, along_right, point) in left.side.meetings(&right.side) {
                cuts[first].push((along_left, point));
                cuts[second].push((along_right, point));
            }
        }
    }
    // Beside a fitted side a gap narrower than the fit is off is no gap: its two sides would
    // cross each other at random. One about as narrow as is left out may be so along a part
    // of it alone, and is then taken as it is, or left out whole.
    let fits: &[f64] = if moved.iter().any(Moved::is_fitted) {
        &[FIT_MM, 0.0, 2.0 * FIT_MM]
    } else {
        &[0.0]
    };
    let (mut best, mut least_mm) = (Vec::new(), f64::INFINITY);
    for fit_mm in fits {
        let pieces = free_pieces(&sides, &moved, &cuts, distance_mm, *fit_mm);
        // Where a gap is left out, the sides at its two ends are as far apart as it was wide.
        let gap_mm = 2.0 * (LOOP_TOLERANCE_MM + fit_mm);
        let (pieces, loose_mm) = connected(&moved, pieces, gap_mm);
        let (loops, open_mm) = loops(&moved, pieces, gap_mm);
        let lost_mm = loose_mm + open_mm;
        if lost_mm < least_mm {
            (best, least_mm) = (loops, lost_mm);
        }
        if lost_mm <= gap_mm {
            break;
        }
    }
    Ok(best)
}

/// The pieces of `moved`, cut at `cuts`, with nothing of `sides` nearer than `distance_mm`; of
/// a fitted one those beside which there is `fit_mm` more to go.
fn free_pieces(
    sides: &[Side],
    moved: &[Moved],
    cuts: &[Vec<Place>],
    distance_mm: f64,
    fit_mm: f64,
) -> Vec<Piece> {
    let mut pieces = Vec::new();
    for (index, (moved, cuts)) in moved.iter().zip(cuts).enumerate() {
        let mut cuts = cuts.clone();
        let side = moved.side;
        let ends = [side.start(), side.end()];
        cuts.retain(|(_, point)| {
            (ends.iter()).all(|end| distance(*end, *point) > LOOP_TOLERANCE_MM)
        });
        cuts.sort_by(|(a, _), (b, _)| a.total_cmp(b));
        cuts.push((1.0, ends[1]));
        let mut from = (0.0, ends[0]);
        for to in cuts {
            if to.0 <= from.0 || (to.0 < 1.0 && distance(from.1, to.1) <= LOOP_TOLERANCE_MM) {
                continue;
            }
            let wider = (moved.is_fitted() && fit_mm > 0.0).then_some(distance_mm + fit_mm);
            let reaches = [Some(distance_mm), wider];
            let free = reaches.into_iter().flatten().all(|reach_mm| {
                let middle = moved.exact((from.0 + to.0) / 2.0, reach_mm);
                (sides.iter()).all(|other| other.clears(middle, reach_mm - LOOP_TOLERANCE_MM))
            });
            if free {
                pieces.push(Piece {
                    side: index,
                    from,
                    to,
                });
            }
            from = to;
        }
    }
    pieces
}

/// `pieces` without those that enclose nothing: two that run back on each other, where a gap
/// just closes, and loose ends, with how long those are.
fn connected(moved: &[Moved], mut pieces: Vec<Piece>, gap_mm: f64) -> (Vec<Piece>, f64) {
    let middle = |piece: &Piece| moved[piece.side].side.at((piece.from.0 + piece.to.0) / 2.0);
    let mut index = 0;
    while index < pieces.len() {
        let piece = pieces[index];
        let slack = 2.0 * moved[piece.side].inaccuracy_mm();
        let back = (index + 1..pieces.len()).find(|other| {
            let other = pieces[*other];
            meets(piece.from.1, other.to.1)
                && meets(piece.to.1, other.from.1)
                && distance(middle(&piece), middle(&other)) <= slack
        });
        match back {
            Some(back) => {
                pieces.remove(back);
                pieces.remove(index);
            }
            None => index += 1,
        }
    }
    let length = |pieces: &[Piece]| {
        (pieces.iter())
            .map(|piece| moved[piece.side].side.part(piece.from, piece.to).length())
            .sum::<f64>()
    };
    let mut loose_mm = 0.0;
    loop {
        let kept = (pieces.iter().copied())
            .filter(|piece| {
                (pieces.iter()).any(|next| distance(next.from.1, piece.to.1) <= gap_mm)
                    && (pieces.iter()).any(|last| distance(last.to.1, piece.from.1) <= gap_mm)
            })
            .collect::<Vec<_>>();
        if kept.len() == pieces.len() {
            return (kept, loose_mm);
        }
        loose_mm += length(&pieces) - length(&kept);
        pieces = kept;
    }
}

/// The loops the pieces make in the direction they run, from the end of one to the start of
/// the next no farther than `gap_mm`, and how long the sides that make none are.
fn loops(moved: &[Moved], pieces: Vec<Piece>, gap_mm: f64) -> (Vec<Vec<Side>>, f64) {
    let mut pieces = (pieces.into_iter())
        .map(|piece| (piece, moved[piece.side].side.part(piece.from, piece.to)))
        .collect::<Vec<_>>();
    // Where a side is within a rounding of the distance, pieces too thin to matter are left
    // beside the outline. The longest piece is none of them.
    pieces.sort_by(|(_, a), (_, b)| b.length().total_cmp(&a.length()));
    let (mut loops, mut open_mm) = (Vec::new(), 0.0);
    while !pieces.is_empty() {
        let (first, side) = pieces.remove(0);
        let mut chain = vec![first];
        let mut length_mm = side.length();
        let [_, mut way] = side.directions();
        let mut end = first.to.1;
        while !meets(end, first.from.1) {
            // What is free of the drawn outline lies to the right: the sharpest turn that
            // way stays beside it.
            let turn = |(_, side): &(Piece, Side)| {
                let [leaving, _] = side.directions();
                cross(way, leaving).atan2(dot(way, leaving))
            };
            let next = (pieces.iter().enumerate())
                .filter(|(_, (piece, _))| meets(piece.from.1, end))
                .min_by(|(_, a), (_, b)| turn(a).total_cmp(&turn(b)))
                .map(|(index, _)| index);
            let away = |(piece, _): &(Piece, Side)| distance(piece.from.1, end);
            let near = || {
                (pieces.iter().enumerate())
                    .filter(|(_, next)| away(next) <= gap_mm)
                    .min_by(|(_, a), (_, b)| away(a).total_cmp(&away(b)))
                    .map(|(index, _)| index)
            };
            let Some(next) = next.or_else(near) else {
                break;
            };
            let (piece, side) = pieces.remove(next);
            [_, way] = side.directions();
            end = piece.to.1;
            length_mm += side.length();
            // A side cut only where another touches it goes on as one.
            match chain.last_mut() {
                Some(last) if last.side == piece.side && last.to.0 == piece.from.0 => {
                    last.to = piece.to;
                }
                _ => chain.push(piece),
            }
        }
        if distance(end, first.from.1) > gap_mm {
            open_mm += length_mm;
            continue;
        }
        let count = chain.len();
        let sides = (0..count)
            .map(|index| {
                let Piece { side, from, to } = chain[index];
                let before = chain[(index + count - 1) % count].to.1;
                moved[side].side.part((from.0, before), to)
            })
            .collect::<Vec<_>>();
        let around = sides.iter().map(Side::length).sum::<f64>();
        // No wider than the gaps left out, it is a part of one.
        if double_area(&sides).abs() > gap_mm * around.max(1.0) {
            loops.push(sides);
        }
    }
    (loops, open_mm)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::{ellipse_segments, polygon_segments};
    use ketchup_geometry::linalg::CubicBezier;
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

    /// The one outline at the distance.
    #[track_caller]
    fn only(segments: &[ProfileSegment], distance_mm: f64) -> Vec<ProfileSegment> {
        let mut outlines = offset_profile(segments, distance_mm).unwrap();
        assert_eq!(outlines.len(), 1);
        outlines.remove(0)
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
            let offset = only(&segments, distance_mm);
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
        let rounded = only(&rectangle(40.0, 30.0), 5.0);
        offsets_to(&rounded, -5.0, 1200.0);
        offsets_to(&rounded, -8.0, 34.0 * 24.0);
    }

    #[test]
    fn an_ellipse_grows_and_shrinks_with_few_cubics() {
        // The perimeter of a 20 x 10 ellipse is 96.884482.
        let ellipse = ellipse_segments([0.0, 0.0], 20.0, 10.0, 0.3);
        let own = area(&ellipse);
        let grown = only(&ellipse, 5.0);
        assert!(grown.len() <= 32, "{} cubics", grown.len());
        for distance in [5.0, -4.0] {
            let expected = own + 96.884 * distance + PI * distance * distance;
            // The drawn cubics are 0.03 % off the ellipse the perimeter is of.
            let offset = area(&only(&ellipse, distance));
            assert!((offset - expected).abs() < 0.2, "{offset} {expected}");
        }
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
        let area_of = |distance_mm| area(&only(&arch, distance_mm));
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
    fn an_offset_that_leaves_nothing_is_refused() {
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
        assert_eq!(
            refused(&rectangle(40.0, 30.0)[..3], 5.0),
            ProfileOffsetRefusal::NotAnOutline
        );
    }

    /// The areas of the outlines at the distance.
    fn areas(segments: &[ProfileSegment], distance_mm: f64) -> Vec<f64> {
        let outlines = offset_profile(segments, distance_mm)
            .unwrap_or_else(|refusal| panic!("{refusal:?} at {distance_mm}"));
        outlines.iter().map(|outline| area(outline)).collect()
    }

    #[track_caller]
    fn assert_areas(found: &[f64], expected: &[f64], precision: f64) {
        let near = |(a, b): (&f64, &f64)| (a - b).abs() <= precision;
        assert!(
            found.len() == expected.len() && found.iter().zip(expected).all(near),
            "{found:?} {expected:?}"
        );
    }

    #[test]
    fn an_outline_that_falls_apart_is_every_piece_of_it() {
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
        // Each reaches a little into the passage, round its two corners.
        let mouth = 12.0 - 2.0 * 5.0_f64.sqrt() - 9.0 * (2.0_f64 / 3.0).asin();
        assert_areas(&areas(&rooms, -3.0), &[196.0 + mouth; 2], 1.0e-6);
        // The passage has no width left: the rooms are apart already.
        assert_areas(&areas(&rooms, -2.0), &[256.0 + 8.0 - 2.0 * PI; 2], 1.0e-6);
    }

    /// A pocket whose mouth the offset closes: the outline round it all and the pocket.
    #[test]
    fn a_gap_that_closes_leaves_the_outline_round_it_and_the_hole_inside() {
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
        let found = areas(&keyhole, 3.0);
        // The mouth, 4 wide, dips where the two corners' circles meet.
        let whole = 3600.0 + 240.0 * 3.0 + PI * 9.0;
        let [grown, hole] = found[..] else {
            panic!("{found:?}")
        };
        assert!(grown < whole && grown > whole - 4.0, "{grown} {whole}");
        // The pocket is 30 x 25; its mouth bulges a little into the 24 x 19 left of it.
        assert!(hole > 456.0 && hole < 457.0, "{hole}");
        // The walls of the mouth lie on each other: a round dip is left at either end.
        let dip = 8.0 - 2.0 * PI;
        let expected = [3600.0 + 480.0 + PI * 4.0 - dip, 26.0 * 21.0 + dip];
        assert_areas(&areas(&keyhole, 2.0), &expected, 1.0e-6);
    }

    /// How far the points of `outlines` are from the drawn outline: exactly the distance.
    #[track_caller]
    fn assert_at(segments: &[ProfileSegment], distance_mm: f64) -> Vec<f64> {
        const STEPS: u32 = 2000;
        let drawn = (segments.iter())
            .flat_map(|segment| {
                let side = Side::of(segment).unwrap();
                (0..=STEPS).map(move |step| side.at(f64::from(step) / f64::from(STEPS)))
            })
            .collect::<Vec<_>>();
        let areas = areas(segments, distance_mm);
        for outline in offset_profile(segments, distance_mm).unwrap() {
            for segment in &outline {
                let side = Side::of(segment).unwrap();
                for share in [0.0, 0.2, 0.5, 0.7] {
                    let point = side.at(share);
                    let nearest = (drawn.iter())
                        .map(|on| distance(*on, point))
                        .fold(f64::INFINITY, f64::min);
                    assert!(
                        (nearest - distance_mm.abs()).abs() < 3.0e-3,
                        "{nearest} from {point:?} at {distance_mm}"
                    );
                }
            }
        }
        areas
    }

    /// An ellipse shrunk by more than its tightest bend, 5, gets a corner at either end.
    #[test]
    fn a_curve_shrunk_by_more_than_its_tightest_bend_gets_a_corner() {
        for turn in [0.0, 0.3] {
            let ellipse = ellipse_segments([2.0, 1.0], 20.0, 10.0, turn);
            let mut last = area(&ellipse);
            for distance_mm in [-4.9, -5.0, -5.001, -5.1, -6.0, -8.0, -9.9] {
                let [left] = assert_at(&ellipse, distance_mm)[..] else {
                    panic!("one outline at {distance_mm}")
                };
                assert!(left > 0.0 && left < last, "{left} {last} at {distance_mm}");
                last = left;
            }
            assert!(last < 3.0, "a sliver: {last}");
            assert_eq!(
                offset_profile(&ellipse, -10.1),
                Err(ProfileOffsetRefusal::Collapses)
            );
        }
    }

    /// Half an ellipse closed by a line or an arc: the corners between the curve and the
    /// next side are cut where the two offsets meet.
    #[test]
    fn a_curve_that_meets_a_side_in_a_corner_shrinks_to_a_corner() {
        let half = ellipse_segments([0.0, 0.0], 20.0, 15.0, 0.0)[..2].to_vec();
        let closing = [
            ProfileSegment::Line {
                start_mm: [-20.0, 0.0],
                end_mm: [20.0, 0.0],
            },
            ProfileSegment::CircularArc {
                start_mm: [-20.0, 0.0],
                end_mm: [20.0, 0.0],
                center_mm: [0.0, -30.0],
                clockwise: true,
            },
        ];
        for side in closing {
            let outline = [half.clone(), vec![side]].concat();
            let mut last = area(&outline);
            for distance_mm in [-0.5, -2.0, -3.0] {
                let [left] = assert_at(&outline, distance_mm)[..] else {
                    panic!("one outline at {distance_mm}")
                };
                assert!(left > 0.0 && left < last, "{left} {last} at {distance_mm}");
                last = left;
            }
            assert_at(&outline, 4.0);
        }
    }

    /// A curve with a control point on its end stands still there.
    #[test]
    fn a_curve_that_starts_without_a_handle_is_offset() {
        let cubic = |a, b, c, d| ProfileSegment::CubicBezier {
            start_mm: a,
            control_1_mm: b,
            control_2_mm: c,
            end_mm: d,
        };
        let outline = [
            cubic([0.0, 0.0], [0.0, 0.0], [40.0, 0.0], [40.0, 0.0]),
            cubic([40.0, 0.0], [40.0, 0.0], [40.0, 20.0], [20.0, 30.0]),
            cubic([20.0, 30.0], [0.0, 40.0], [0.0, 0.0], [0.0, 0.0]),
        ];
        for distance_mm in [3.0, -3.0] {
            assert_eq!(assert_at(&outline, distance_mm).len(), 1);
        }
    }

    /// Two wide rooms of curves joined by a waist, the way a figure of eight is drawn.
    #[test]
    fn a_waist_of_curves_falls_apart_and_a_mouth_of_curves_closes() {
        let cubic = |a, b, c, d| ProfileSegment::CubicBezier {
            start_mm: a,
            control_1_mm: b,
            control_2_mm: c,
            end_mm: d,
        };
        let waist = [
            cubic([-30.0, 0.0], [-30.0, -30.0], [-10.0, -3.0], [0.0, -3.0]),
            cubic([0.0, -3.0], [10.0, -3.0], [30.0, -30.0], [30.0, 0.0]),
            cubic([30.0, 0.0], [30.0, 30.0], [10.0, 3.0], [0.0, 3.0]),
            cubic([0.0, 3.0], [-10.0, 3.0], [-30.0, 30.0], [-30.0, 0.0]),
        ];
        let [left, right] = assert_at(&waist, -4.0)[..] else {
            panic!("two rooms")
        };
        assert!(
            (left - right).abs() < 1.0e-3 && left > 50.0,
            "{left} {right}"
        );
        // A ring open on one side by a mouth 4 wide.
        let ring = [
            cubic([20.0, 2.0], [20.0, 28.0], [-20.0, 28.0], [-20.0, 0.0]),
            cubic([-20.0, 0.0], [-20.0, -28.0], [20.0, -28.0], [20.0, -2.0]),
            ProfileSegment::Line {
                start_mm: [20.0, -2.0],
                end_mm: [14.0, -2.0],
            },
            cubic([14.0, -2.0], [14.0, -20.0], [-14.0, -20.0], [-14.0, 0.0]),
            cubic([-14.0, 0.0], [-14.0, 20.0], [14.0, 20.0], [14.0, 2.0]),
            ProfileSegment::Line {
                start_mm: [14.0, 2.0],
                end_mm: [20.0, 2.0],
            },
        ];
        assert_eq!(assert_at(&ring, 1.0).len(), 1);
        let [outer, inner] = assert_at(&ring, 3.0)[..] else {
            panic!("an outline and the hole in it")
        };
        assert!(
            outer > 1500.0 && inner > 200.0 && inner < outer,
            "{outer} {inner}"
        );
    }

    /// Curves through corners, with every second side a line, shrunk step by step: no step
    /// loses the outline or leaves more than the one before.
    #[test]
    fn an_outline_of_curves_and_lines_shrinks_steadily_to_nothing() {
        let corners = [
            [30.0, 14.0],
            [6.0, 38.0],
            [-41.0, 9.0],
            [-22.0, -31.0],
            [17.0, -24.0],
        ];
        let count = corners.len();
        for lines in [false, true] {
            let outline = (0..count)
                .map(|index| {
                    let [before, start, end, after] =
                        [count - 1, 0, 1, 2].map(|step| corners[(index + step) % count]);
                    let handle = |from: Point, along: [Point; 2], share: f64| {
                        [0, 1].map(|axis| from[axis] + (along[1][axis] - along[0][axis]) * share)
                    };
                    if lines && index % 2 == 1 {
                        return ProfileSegment::Line {
                            start_mm: start,
                            end_mm: end,
                        };
                    }
                    ProfileSegment::CubicBezier {
                        start_mm: start,
                        control_1_mm: handle(start, [before, end], 1.0 / 6.0),
                        control_2_mm: handle(end, [start, after], -1.0 / 6.0),
                        end_mm: end,
                    }
                })
                .collect::<Vec<_>>();
            let mut last = area(&outline);
            for step in 1..=60_u32 {
                let distance_mm = -0.45 * f64::from(step);
                let left = area(&only(&outline, distance_mm));
                assert!(left < last, "{left} after {last} at {distance_mm}");
                assert!(last - left < 0.45 * 240.0, "{left} {last} at {distance_mm}");
                last = left;
            }
            assert!(last < 200.0, "{last}");
            assert_eq!(
                offset_profile(&outline, -40.0),
                Err(ProfileOffsetRefusal::Collapses)
            );
        }
    }

    /// A block with a curved channel `2 * half` wide from its edge to a round-cornered
    /// pocket, its walls beside one curve and drawn with `parts` cubics each.
    fn channelled(half: f64, parts: [u32; 2]) -> Vec<ProfileSegment> {
        let middle = CubicBezier::new([[50.0, 0.0], [50.0, 12.0], [38.0, 8.0], [40.0, 30.0]]);
        let wall = |side: f64, parts: u32| {
            (0..parts)
                .flat_map(|part| {
                    let [from, to] = [part, part + 1].map(|at| f64::from(at) / f64::from(parts));
                    Side::Cubic(middle)
                        .part((from, middle.eval(from)), (to, middle.eval(to)))
                        .moved(side)
                        .unwrap()
                })
                .map(|moved| moved.side)
                .collect::<Vec<_>>()
        };
        let line = |start_mm: Point, end_mm: Point| ProfileSegment::Line { start_mm, end_mm };
        let up = wall(-half, parts[0]);
        let down = turned(&wall(half, parts[1]));
        let [a, b, c, d] = [
            up[0].start(),
            up[up.len() - 1].end(),
            down[0].start(),
            down[down.len() - 1].end(),
        ];
        let mut outline = vec![line([0.0, 0.0], a)];
        outline.extend(up.iter().map(Side::profile_segment));
        for corners in [
            [b, [20.0, 30.0]],
            [[20.0, 30.0], [20.0, 60.0]],
            [[20.0, 60.0], [70.0, 60.0]],
            [[70.0, 60.0], [70.0, 30.0]],
            [[70.0, 30.0], c],
        ] {
            outline.push(line(corners[0], corners[1]));
        }
        outline.extend(down.iter().map(Side::profile_segment));
        for corners in [
            [d, [100.0, 0.0]],
            [[100.0, 0.0], [100.0, 80.0]],
            [[100.0, 80.0], [0.0, 80.0]],
            [[0.0, 80.0], [0.0, 0.0]],
        ] {
            outline.push(line(corners[0], corners[1]));
        }
        outline
    }

    /// Offset by half its width, give or take less than its walls are fitted to, the channel
    /// is open or closed: no wall is lost and no sliver of it is left as an outline.
    #[test]
    fn a_curved_channel_closes_at_exactly_its_own_width() {
        for parts in [[1, 1], [2, 3]] {
            for off in [
                -0.05, -0.02, -7.0e-3, -5.0e-3, -4.0e-3, -3.0e-3, -2.0e-3, -1.0e-3, -5.0e-4,
                -1.0e-4, -1.0e-5, 0.0, 1.0e-5, 1.0e-4, 5.0e-4, 1.0e-3, 0.01,
            ] {
                let found = areas(&channelled(2.0, parts), 2.0 + off);
                // Open, the outline runs through the channel and round the pocket.
                let net = match found[..] {
                    [net] if off < 0.0 => net,
                    [outer, pocket] => outer - pocket,
                    _ => panic!("{found:?} at {off}"),
                };
                assert!(
                    (net - (7532.25 + 590.0 * off)).abs() < 1.0,
                    "{net} at {off}"
                );
            }
        }
    }
}
