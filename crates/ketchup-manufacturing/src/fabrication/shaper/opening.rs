//! The narrowest opening of an inside cut or a pocket. Origin cuts one only
//! with a bit narrower than it, and the export does not know which bit Origin
//! holds, so the report names the narrowest opening of each part (review
//! R1202ac §4: openings narrower than the bit went unreported).

use super::GeneralMachiningSegment as Segment;
use super::clip::Arc;
use super::clip_outline::point_along;
use ketchup_geometry::linalg::{cross2, dot2, sub2};
use ketchup_model::tolerance::{DEFAULT_LINEAR_TOLERANCE_MM, ROUNDING};

/// Points along each element where the width across the opening is measured.
const SAMPLES: u32 = 16;
/// Pieces each arc is taken as when telling which side of it is inside.
const ARC_PIECES: u32 = 64;
/// A hit nearer than this to where a ray starts is the element it starts on.
const START_MM: f64 = DEFAULT_LINEAR_TOLERANCE_MM;
/// How far past its sweep a hit still lies on an arc, in radians.
const ARC_SLACK: f64 = ROUNDING;

/// The narrowest width across `segments`, closed loops in plan (a loop inside
/// another is an island): from points along each element, how far its normal
/// runs through the opening to the next element. None when no width is found.
pub(super) fn narrowest_opening(segments: &[Segment]) -> Option<f64> {
    let edges = edges(segments);
    segments
        .iter()
        .flat_map(|segment| {
            (0..SAMPLES).filter_map(move |sample| {
                along(segment, (f64::from(sample) + 0.5) / f64::from(SAMPLES))
            })
        })
        .filter_map(|(point, normal)| {
            [normal, [-normal[0], -normal[1]]]
                .into_iter()
                .filter_map(|direction| {
                    let reach = first_hit(segments, point, direction)?;
                    inside(&edges, point_along(point, direction, reach / 2.0)).then_some(reach)
                })
                .reduce(f64::min)
        })
        .reduce(f64::min)
}

/// The point `fraction` along `segment` and its unit normal there.
fn along(segment: &Segment, fraction: f64) -> Option<([f64; 2], [f64; 2])> {
    match *segment {
        Segment::Line { start_mm, end_mm } => {
            let direction = sub2(end_mm, start_mm);
            let length = direction[0].hypot(direction[1]);
            (length > START_MM).then(|| {
                (
                    point_along(start_mm, direction, fraction),
                    [-direction[1] / length, direction[0] / length],
                )
            })
        }
        Segment::CircularArc {
            start_mm,
            end_mm,
            center_mm,
            clockwise,
        } => {
            let arc = Arc::of(start_mm, end_mm, center_mm, clockwise);
            let point = arc.at(fraction);
            (arc.radius > START_MM).then(|| {
                let outward = sub2(point, center_mm);
                (point, [outward[0] / arc.radius, outward[1] / arc.radius])
            })
        }
    }
}

/// How far from `point` along the unit `direction` the ray first meets an
/// element of `segments`, past the element it starts on.
fn first_hit(segments: &[Segment], point: [f64; 2], direction: [f64; 2]) -> Option<f64> {
    segments
        .iter()
        .flat_map(|segment| hits(segment, point, direction))
        .filter(|reach| *reach > START_MM)
        .reduce(f64::min)
}

/// Where the ray from `point` along the unit `direction` meets `segment`.
fn hits(segment: &Segment, point: [f64; 2], direction: [f64; 2]) -> Vec<f64> {
    match *segment {
        Segment::Line { start_mm, end_mm } => {
            let along = sub2(end_mm, start_mm);
            let denominator = cross2(direction, along);
            if denominator.abs() <= f64::EPSILON {
                return Vec::new();
            }
            let from = sub2(start_mm, point);
            let reach = cross2(from, along) / denominator;
            let share = cross2(from, direction) / denominator;
            if (0.0..=1.0).contains(&share) {
                vec![reach]
            } else {
                Vec::new()
            }
        }
        Segment::CircularArc {
            start_mm,
            end_mm,
            center_mm,
            clockwise,
        } => {
            let arc = Arc::of(start_mm, end_mm, center_mm, clockwise);
            let from_center = sub2(point, center_mm);
            let half = dot2(direction, from_center);
            let discriminant =
                half * half - (dot2(from_center, from_center) - arc.radius * arc.radius);
            if discriminant < 0.0 {
                return Vec::new();
            }
            let root = discriminant.sqrt();
            [-half - root, -half + root]
                .into_iter()
                .filter(|reach| {
                    arc.offset_of(point_along(point, direction, *reach)) <= arc.sweep + ARC_SLACK
                })
                .collect()
        }
    }
}

/// `segments` as straight edges, each arc in [`ARC_PIECES`] chords.
fn edges(segments: &[Segment]) -> Vec<([f64; 2], [f64; 2])> {
    segments
        .iter()
        .flat_map(|segment| match *segment {
            Segment::Line { start_mm, end_mm } => vec![(start_mm, end_mm)],
            Segment::CircularArc {
                start_mm,
                end_mm,
                center_mm,
                clockwise,
            } => {
                let arc = Arc::of(start_mm, end_mm, center_mm, clockwise);
                let corner = |piece: u32| arc.at(f64::from(piece) / f64::from(ARC_PIECES));
                (0..ARC_PIECES)
                    .map(|piece| (corner(piece), corner(piece + 1)))
                    .collect()
            }
        })
        .collect()
}

/// Whether `point` is inside the loops `edges` close, an island's inside not
/// counted (a ray from it crosses them an odd number of times).
fn inside(edges: &[([f64; 2], [f64; 2])], point: [f64; 2]) -> bool {
    edges
        .iter()
        .filter(|(low, high)| {
            (low[1] > point[1]) != (high[1] > point[1])
                && point[0] < low[0] + (point[1] - low[1]) / (high[1] - low[1]) * (high[0] - low[0])
        })
        .count()
        % 2
        == 1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(start_mm: [f64; 2], end_mm: [f64; 2]) -> Segment {
        Segment::Line { start_mm, end_mm }
    }

    fn polygon(corners: &[[f64; 2]]) -> Vec<Segment> {
        corners
            .iter()
            .zip(corners.iter().cycle().skip(1))
            .map(|(start, end)| line(*start, *end))
            .collect()
    }

    fn assert_width(segments: &[Segment], width: f64) {
        let found = narrowest_opening(segments).unwrap();
        assert!((found - width).abs() < 1e-6, "{found} for {width}");
    }

    #[test]
    fn a_slot_is_as_narrow_as_it_is_wide() {
        assert_width(
            &polygon(&[[0.0, 0.0], [2.5, 0.0], [2.5, 50.0], [0.0, 50.0]]),
            2.5,
        );
        // Drawn the other way round.
        assert_width(
            &polygon(&[[0.0, 0.0], [0.0, 50.0], [2.5, 50.0], [2.5, 0.0]]),
            2.5,
        );
    }

    #[test]
    fn an_l_is_as_narrow_as_its_narrower_arm() {
        assert_width(
            &polygon(&[
                [0.0, 0.0],
                [100.0, 0.0],
                [100.0, 10.0],
                [20.0, 10.0],
                [20.0, 100.0],
                [0.0, 100.0],
            ]),
            10.0,
        );
    }

    #[test]
    fn a_hole_is_as_narrow_as_its_diameter() {
        assert_width(&super::super::clip::circle([5.0, 5.0], 10.0), 20.0);
    }

    #[test]
    fn rounded_corners_do_not_narrow_a_pocket() {
        let arc = |start_mm, end_mm, center_mm| Segment::CircularArc {
            start_mm,
            end_mm,
            center_mm,
            clockwise: false,
        };
        assert_width(
            &[
                line([1.0, 0.0], [39.0, 0.0]),
                arc([39.0, 0.0], [40.0, 1.0], [39.0, 1.0]),
                line([40.0, 1.0], [40.0, 29.0]),
                arc([40.0, 29.0], [39.0, 30.0], [39.0, 29.0]),
                line([39.0, 30.0], [1.0, 30.0]),
                arc([1.0, 30.0], [0.0, 29.0], [1.0, 29.0]),
                line([0.0, 29.0], [0.0, 1.0]),
                arc([0.0, 1.0], [1.0, 0.0], [1.0, 1.0]),
            ],
            30.0,
        );
    }

    #[test]
    fn a_pocket_round_an_island_is_as_narrow_as_the_gap() {
        let mut segments = polygon(&[[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]]);
        segments.extend(polygon(&[
            [4.0, 5.0],
            [95.0, 5.0],
            [95.0, 95.0],
            [4.0, 95.0],
        ]));
        assert_width(&segments, 4.0);
    }
}
