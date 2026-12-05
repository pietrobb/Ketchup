//! A cut's outline clipped to a part that is not its plan rectangle, an
//! L-shaped part or a rounded corner: clipped to the rectangle alone, a pocket
//! drawn past the notch or round the corner ran on into the air (review
//! R1202ac §4).

use super::clip::{Arc, ends, has_area, loops, midpoint};
use super::{GeneralMachiningSegment as Segment, distance};
use ketchup_geometry::linalg::{cross2 as cross, dot2 as dot, sub2 as sub};
use ketchup_model::tolerance::DEFAULT_LINEAR_TOLERANCE_MM as TOLERANCE;
use std::f64::consts::PI;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Side {
    Inside,
    On,
    Outside,
}

/// `segments`, closed loops in plan, cut only where they lie inside `part`,
/// one closed loop of lines and arcs. A loop wholly inside stays as drawn.
/// None when a loop meets the part in a way that does not close again.
pub(super) fn clip_to_outline(segments: &[Segment], part: &[Segment]) -> Option<Vec<Segment>> {
    let part = counter_clockwise(part);
    let mut clipped = Vec::new();
    for ring in loops(segments) {
        clipped.extend(intersection(&ring, &part)?.into_iter().flatten());
    }
    Some(clipped)
}

/// The loops `ring` and `part` (anticlockwise) have in common.
fn intersection(ring: &[Segment], part: &[Segment]) -> Option<Vec<Vec<Segment>>> {
    let turned = counter_clockwise(ring);
    let mut on_ring = vec![Vec::new(); turned.len()];
    let mut on_part = vec![Vec::new(); part.len()];
    for (index, own) in turned.iter().enumerate() {
        for (other, edge) in part.iter().enumerate() {
            for point in meetings(own, edge) {
                on_ring[index].push(point);
                on_part[other].push(point);
            }
        }
    }
    let ring_pieces: Vec<Segment> = turned
        .iter()
        .zip(&on_ring)
        .flat_map(|(segment, points)| split_at(segment, points))
        .collect();
    let mut pieces = Vec::new();
    for piece in &ring_pieces {
        match side(midpoint(piece), part) {
            Side::Outside => {}
            side => pieces.push((*piece, side == Side::On)),
        }
    }
    if pieces.len() == ring_pieces.len() {
        return Some(vec![ring.to_vec()]);
    }
    pieces.extend(
        part.iter()
            .zip(&on_part)
            .flat_map(|(segment, points)| split_at(segment, points))
            .filter(|piece| side(midpoint(piece), &turned) == Side::Inside)
            .map(|piece| (piece, false)),
    );
    chain(pieces)
}

/// `pieces` joined end to start into closed loops. A run that does not close
/// is dropped when it only follows the part's edge, else the whole is refused.
fn chain(pieces: Vec<(Segment, bool)>) -> Option<Vec<Vec<Segment>>> {
    let mut unused: Vec<Option<(Segment, bool)>> = pieces.into_iter().map(Some).collect();
    let mut rings = Vec::new();
    while let Some(first) = unused.iter().position(Option::is_some) {
        let (segment, mut on_edge) = unused[first].take()?;
        let start = ends(&segment).0;
        let mut ring = vec![segment];
        let closed = loop {
            let end = ends(ring.last()?).1;
            if distance(end, start) <= TOLERANCE {
                break true;
            }
            let next = unused.iter().position(|piece| {
                piece.is_some_and(|(segment, _)| distance(ends(&segment).0, end) <= TOLERANCE)
            });
            let Some(next) = next else {
                break false;
            };
            let (segment, edge) = unused[next].take()?;
            on_edge &= edge;
            ring.push(segment);
        };
        if !closed && !on_edge {
            return None;
        }
        if closed && has_area(&ring) {
            rings.push(ring);
        }
    }
    Some(rings)
}

/// Where `own` and `other` cross or touch.
fn meetings(own: &Segment, other: &Segment) -> Vec<[f64; 2]> {
    let (own_ends, other_ends) = (ends(own), ends(other));
    crossings(own, other)
        .into_iter()
        .chain([own_ends.0, own_ends.1, other_ends.0, other_ends.1])
        .filter(|point| {
            distance_to(*point, own) <= TOLERANCE && distance_to(*point, other) <= TOLERANCE
        })
        .collect()
}

/// The points where the lines or circles of `own` and `other` cross; which
/// of them lie on both segments is left to the caller.
fn crossings(own: &Segment, other: &Segment) -> Vec<[f64; 2]> {
    match (*own, *other) {
        (
            Segment::Line { start_mm, end_mm },
            Segment::Line {
                start_mm: from,
                end_mm: to,
            },
        ) => {
            let (along, across) = (sub(end_mm, start_mm), sub(to, from));
            let denominator = cross(along, across);
            if denominator.abs() <= f64::EPSILON * dot(along, along).max(dot(across, across)) {
                return Vec::new();
            }
            let fraction = cross(sub(from, start_mm), across) / denominator;
            vec![point_along(start_mm, along, fraction)]
        }
        (
            Segment::Line { start_mm, end_mm },
            Segment::CircularArc {
                center_mm,
                start_mm: on_circle,
                ..
            },
        )
        | (
            Segment::CircularArc {
                center_mm,
                start_mm: on_circle,
                ..
            },
            Segment::Line { start_mm, end_mm },
        ) => line_circle(start_mm, end_mm, center_mm, distance(on_circle, center_mm)),
        (
            Segment::CircularArc {
                center_mm,
                start_mm,
                ..
            },
            Segment::CircularArc {
                center_mm: other_center,
                start_mm: other_start,
                ..
            },
        ) => circle_circle(
            center_mm,
            distance(start_mm, center_mm),
            other_center,
            distance(other_start, other_center),
        ),
    }
}

fn line_circle(start: [f64; 2], end: [f64; 2], center: [f64; 2], radius: f64) -> Vec<[f64; 2]> {
    let (along, from_center) = (sub(end, start), sub(start, center));
    let a = dot(along, along);
    if a <= 0.0 {
        return Vec::new();
    }
    let b = 2.0 * dot(from_center, along);
    let discriminant = b * b - 4.0 * a * (dot(from_center, from_center) - radius * radius);
    // Nearly touching, the nearest point stands for both; the caller keeps it
    // only when it lies on both segments.
    let root = discriminant.max(0.0).sqrt();
    [(-b - root) / (2.0 * a), (-b + root) / (2.0 * a)]
        .into_iter()
        .map(|fraction| point_along(start, along, fraction))
        .collect()
}

fn circle_circle(
    center: [f64; 2],
    radius: f64,
    other: [f64; 2],
    other_radius: f64,
) -> Vec<[f64; 2]> {
    let apart = distance(center, other);
    if apart <= TOLERANCE {
        return Vec::new();
    }
    let toward = sub(other, center).map(|value| value / apart);
    let along = (radius * radius - other_radius * other_radius + apart * apart) / (2.0 * apart);
    let half_chord = (radius * radius - along * along).max(0.0).sqrt();
    let foot = point_along(center, toward, along);
    let normal = [-toward[1], toward[0]];
    vec![
        point_along(foot, normal, half_chord),
        point_along(foot, normal, -half_chord),
    ]
}

/// `segment` cut at those of `points` inside it, in its own sense.
fn split_at(segment: &Segment, points: &[[f64; 2]]) -> Vec<Segment> {
    let (start, end) = ends(segment);
    let position = |point: [f64; 2]| match *segment {
        Segment::Line { .. } => {
            let along = sub(end, start);
            dot(sub(point, start), along) / dot(along, along)
        }
        Segment::CircularArc {
            center_mm,
            clockwise,
            ..
        } => Arc::of(start, end, center_mm, clockwise).offset_of(point),
    };
    let mut inner: Vec<(f64, [f64; 2])> = points
        .iter()
        .filter(|point| distance(**point, start) > TOLERANCE && distance(**point, end) > TOLERANCE)
        .map(|point| (position(*point), *point))
        .collect();
    inner.sort_by(|left, right| left.0.total_cmp(&right.0));
    let mut stops = vec![start];
    for (_, point) in inner {
        if stops
            .last()
            .is_none_or(|last| distance(*last, point) > TOLERANCE)
        {
            stops.push(point);
        }
    }
    stops.push(end);
    stops
        .windows(2)
        .map(|pair| match *segment {
            Segment::Line { .. } => Segment::Line {
                start_mm: pair[0],
                end_mm: pair[1],
            },
            Segment::CircularArc {
                center_mm,
                clockwise,
                ..
            } => Segment::CircularArc {
                start_mm: pair[0],
                end_mm: pair[1],
                center_mm,
                clockwise,
            },
        })
        .collect()
}

fn distance_to(point: [f64; 2], segment: &Segment) -> f64 {
    match *segment {
        Segment::Line { start_mm, end_mm } => {
            let along = sub(end_mm, start_mm);
            let length = dot(along, along);
            let fraction = if length > 0.0 {
                (dot(sub(point, start_mm), along) / length).clamp(0.0, 1.0)
            } else {
                0.0
            };
            distance(point, point_along(start_mm, along, fraction))
        }
        Segment::CircularArc {
            start_mm,
            end_mm,
            center_mm,
            clockwise,
        } => {
            let arc = Arc::of(start_mm, end_mm, center_mm, clockwise);
            if arc.offset_of(point) <= arc.sweep {
                (distance(point, center_mm) - arc.radius).abs()
            } else {
                distance(point, start_mm).min(distance(point, end_mm))
            }
        }
    }
}

/// Whether `point` lies inside, on or outside the closed loop `ring`: the
/// turn the loop makes about it, its arcs followed by chords nearer than half
/// the tolerance, so a point off the loop by more is placed right.
fn side(point: [f64; 2], ring: &[Segment]) -> Side {
    if ring
        .iter()
        .any(|segment| distance_to(point, segment) <= TOLERANCE)
    {
        return Side::On;
    }
    let corners = polyline(ring);
    let turn: f64 = corners
        .windows(2)
        .map(|pair| {
            let (from, to) = (sub(pair[0], point), sub(pair[1], point));
            cross(from, to).atan2(dot(from, to))
        })
        .sum();
    if turn.abs() > PI {
        Side::Inside
    } else {
        Side::Outside
    }
}

/// The corners of `ring` with its arcs as chords, the first again at the end.
fn polyline(ring: &[Segment]) -> Vec<[f64; 2]> {
    let mut corners = Vec::new();
    for segment in ring {
        let (start, end) = ends(segment);
        corners.push(start);
        if let Segment::CircularArc {
            center_mm,
            clockwise,
            ..
        } = *segment
        {
            let arc = Arc::of(start, end, center_mm, clockwise);
            let step = 2.0
                * (1.0 - TOLERANCE / (2.0 * arc.radius))
                    .clamp(-1.0, 1.0)
                    .acos();
            let chords = if step > 0.0 {
                (arc.sweep / step).ceil().clamp(1.0, 100_000.0)
            } else {
                1.0
            };
            let mut chord = 1.0;
            while chord < chords {
                corners.push(arc.at(chord / chords));
                chord += 1.0;
            }
        }
    }
    if let Some(first) = corners.first().copied() {
        corners.push(first);
    }
    corners
}

/// `ring` turned anticlockwise when it runs clockwise.
fn counter_clockwise(ring: &[Segment]) -> Vec<Segment> {
    let corners = polyline(ring);
    let area: f64 = corners.windows(2).map(|pair| cross(pair[0], pair[1])).sum();
    if area >= 0.0 {
        return ring.to_vec();
    }
    ring.iter()
        .rev()
        .map(|segment| match *segment {
            Segment::Line { start_mm, end_mm } => Segment::Line {
                start_mm: end_mm,
                end_mm: start_mm,
            },
            Segment::CircularArc {
                start_mm,
                end_mm,
                center_mm,
                clockwise,
            } => Segment::CircularArc {
                start_mm: end_mm,
                end_mm: start_mm,
                center_mm,
                clockwise: !clockwise,
            },
        })
        .collect()
}

pub(super) fn point_along(start: [f64; 2], direction: [f64; 2], fraction: f64) -> [f64; 2] {
    [
        start[0] + direction[0] * fraction,
        start[1] + direction[1] * fraction,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(start_mm: [f64; 2], end_mm: [f64; 2]) -> Segment {
        Segment::Line { start_mm, end_mm }
    }

    fn rectangle([x0, y0]: [f64; 2], [x1, y1]: [f64; 2]) -> Vec<Segment> {
        vec![
            line([x0, y0], [x1, y0]),
            line([x1, y0], [x1, y1]),
            line([x1, y1], [x0, y1]),
            line([x0, y1], [x0, y0]),
        ]
    }

    /// 600 x 400 with its top right corner rounded R50.
    fn rounded() -> Vec<Segment> {
        vec![
            line([0.0, 0.0], [600.0, 0.0]),
            line([600.0, 0.0], [600.0, 350.0]),
            Segment::CircularArc {
                start_mm: [600.0, 350.0],
                end_mm: [550.0, 400.0],
                center_mm: [550.0, 350.0],
                clockwise: false,
            },
            line([550.0, 400.0], [0.0, 400.0]),
            line([0.0, 400.0], [0.0, 0.0]),
        ]
    }

    /// 600 x 400 with a 200 x 150 notch out of its top right corner.
    fn notched() -> Vec<Segment> {
        vec![
            line([0.0, 0.0], [600.0, 0.0]),
            line([600.0, 0.0], [600.0, 250.0]),
            line([600.0, 250.0], [400.0, 250.0]),
            line([400.0, 250.0], [400.0, 400.0]),
            line([400.0, 400.0], [0.0, 400.0]),
            line([0.0, 400.0], [0.0, 0.0]),
        ]
    }

    fn closed(segments: &[Segment]) -> bool {
        segments.iter().enumerate().all(|(index, segment)| {
            let next = &segments[(index + 1) % segments.len()];
            distance(ends(segment).1, ends(next).0) <= TOLERANCE
        })
    }

    fn all_on_the_part(segments: &[Segment], part: &[Segment]) -> bool {
        segments.iter().all(|segment| {
            [ends(segment).0, ends(segment).1, midpoint(segment)]
                .into_iter()
                .all(|point| side(point, part) != Side::Outside)
        })
    }

    #[test]
    fn a_pocket_on_the_part_is_kept_as_drawn() {
        let pocket = rectangle([400.0, 50.0], [500.0, 100.0]);
        assert_eq!(clip_to_outline(&pocket, &rounded()), Some(pocket));
    }

    #[test]
    fn a_pocket_into_the_notch_ends_at_the_notch() {
        let part = notched();
        let clipped = clip_to_outline(&rectangle([350.0, 200.0], [450.0, 300.0]), &part).unwrap();
        assert!(closed(&clipped), "{clipped:?}");
        assert!(all_on_the_part(&clipped, &part), "{clipped:?}");
        // The L the pocket keeps: 100 x 50 below the notch, 50 x 50 beside it.
        let area: f64 = polyline(&clipped)
            .windows(2)
            .map(|pair| cross(pair[0], pair[1]))
            .sum::<f64>()
            / 2.0;
        assert!((area - 7_500.0).abs() < TOLERANCE, "{area} {clipped:?}");
    }

    #[test]
    fn a_pocket_round_the_rounded_corner_ends_at_the_rounding() {
        let part = rounded();
        let clipped = clip_to_outline(&rectangle([560.0, 300.0], [600.0, 400.0]), &part).unwrap();
        assert!(closed(&clipped), "{clipped:?}");
        assert!(all_on_the_part(&clipped, &part), "{clipped:?}");
        assert!(
            clipped
                .iter()
                .any(|segment| matches!(segment, Segment::CircularArc { .. })),
            "the rounding closes it: {clipped:?}"
        );
        assert_eq!(side([595.0, 395.0], &part), Side::Outside);
    }

    #[test]
    fn a_pocket_wholly_in_the_notch_leaves_nothing() {
        let clipped = clip_to_outline(&rectangle([450.0, 300.0], [550.0, 350.0]), &notched());
        assert_eq!(clipped, Some(Vec::new()));
    }
}
