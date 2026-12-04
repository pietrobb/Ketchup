//! A cut's outline clipped to the part: a tool that runs past the part's edge
//! (a worktop connector pocket drawn across the joint, half in each worktop)
//! is cut only where the part is, so Origin does not route into the air.

use super::{GeneralMachiningSegment as Segment, distance};
use ketchup_model::tolerance::DEFAULT_LINEAR_TOLERANCE_MM as TOLERANCE;
use std::f64::consts::TAU;

/// `segments`, one or more closed loops in plan, clipped to the rectangle
/// `[low, high]`. A loop left with no area is dropped.
pub(super) fn clip_to_rectangle(segments: &[Segment], [low, high]: [[f64; 2]; 2]) -> Vec<Segment> {
    loops(segments)
        .into_iter()
        .map(|ring| {
            [
                (0, low[0], true),
                (0, high[0], false),
                (1, low[1], true),
                (1, high[1], false),
            ]
            .into_iter()
            .fold(ring, |ring, (axis, bound, keep_above)| {
                clip_half(&ring, axis, bound, keep_above)
            })
        })
        .filter(|ring| has_area(ring))
        .flatten()
        .collect()
}

/// A full circle of `radius` about `center` as two half arcs, so it can be
/// clipped like any other outline.
pub(super) fn circle(center: [f64; 2], radius: f64) -> Vec<Segment> {
    let east = [center[0] + radius, center[1]];
    let west = [center[0] - radius, center[1]];
    [(east, west), (west, east)]
        .into_iter()
        .map(|(start_mm, end_mm)| Segment::CircularArc {
            start_mm,
            end_mm,
            center_mm: center,
            clockwise: false,
        })
        .collect()
}

pub(super) fn ends(segment: &Segment) -> ([f64; 2], [f64; 2]) {
    match *segment {
        Segment::Line { start_mm, end_mm }
        | Segment::CircularArc {
            start_mm, end_mm, ..
        } => (start_mm, end_mm),
    }
}

pub(super) fn loops(segments: &[Segment]) -> Vec<Vec<Segment>> {
    let mut rings: Vec<Vec<Segment>> = Vec::new();
    for segment in segments {
        let continues = rings
            .last()
            .and_then(|ring| ring.last())
            .is_some_and(|last| distance(ends(last).1, ends(segment).0) <= TOLERANCE);
        match rings.last_mut() {
            Some(ring) if continues => ring.push(*segment),
            _ => rings.push(vec![*segment]),
        }
    }
    rings
}

/// The pieces of `ring` on the kept side of the line `axis = bound`, closed
/// again along that line where the ring crossed it.
fn clip_half(ring: &[Segment], axis: usize, bound: f64, keep_above: bool) -> Vec<Segment> {
    let inside = |point: [f64; 2]| {
        if keep_above {
            point[axis] >= bound - TOLERANCE
        } else {
            point[axis] <= bound + TOLERANCE
        }
    };
    let pieces: Vec<Segment> = ring
        .iter()
        .flat_map(|segment| split(segment, axis, bound))
        .filter(|piece| inside(midpoint(piece)))
        .collect();
    let mut clipped = Vec::with_capacity(pieces.len() * 2);
    for (index, piece) in pieces.iter().enumerate() {
        clipped.push(*piece);
        let end = ends(piece).1;
        let next = ends(&pieces[(index + 1) % pieces.len()]).0;
        if distance(end, next) > TOLERANCE {
            clipped.push(Segment::Line {
                start_mm: end,
                end_mm: next,
            });
        }
    }
    clipped
}

/// `segment` cut where it crosses the line `axis = bound`.
fn split(segment: &Segment, axis: usize, bound: f64) -> Vec<Segment> {
    match *segment {
        Segment::Line { start_mm, end_mm } => {
            let (from, to) = (start_mm[axis] - bound, end_mm[axis] - bound);
            if from.abs() <= TOLERANCE || to.abs() <= TOLERANCE || from * to > 0.0 {
                return vec![*segment];
            }
            let along = from / (from - to);
            let at = std::array::from_fn(|i| start_mm[i] + (end_mm[i] - start_mm[i]) * along);
            vec![
                Segment::Line {
                    start_mm,
                    end_mm: at,
                },
                Segment::Line {
                    start_mm: at,
                    end_mm,
                },
            ]
        }
        Segment::CircularArc {
            start_mm,
            end_mm,
            center_mm,
            clockwise,
        } => {
            let arc = Arc::of(start_mm, end_mm, center_mm, clockwise);
            let offset = bound - center_mm[axis];
            if offset.abs() >= arc.radius {
                return vec![*segment];
            }
            let half_chord = (arc.radius * arc.radius - offset * offset).sqrt();
            let mut crossings: Vec<(f64, [f64; 2])> = [half_chord, -half_chord]
                .into_iter()
                .map(|across| {
                    let mut point = center_mm;
                    point[axis] = bound;
                    point[1 - axis] += across;
                    (arc.offset_of(point), point)
                })
                .filter(|(turn, _)| {
                    turn * arc.radius > TOLERANCE && (arc.sweep - turn) * arc.radius > TOLERANCE
                })
                .collect();
            crossings.sort_by(|left, right| left.0.total_cmp(&right.0));
            let mut points = vec![start_mm];
            points.extend(crossings.into_iter().map(|(_, point)| point));
            points.push(end_mm);
            points
                .windows(2)
                .map(|pair| Segment::CircularArc {
                    start_mm: pair[0],
                    end_mm: pair[1],
                    center_mm,
                    clockwise,
                })
                .collect()
        }
    }
}

pub(super) fn midpoint(segment: &Segment) -> [f64; 2] {
    match *segment {
        Segment::Line { start_mm, end_mm } => {
            std::array::from_fn(|i| (start_mm[i] + end_mm[i]) / 2.0)
        }
        Segment::CircularArc {
            start_mm,
            end_mm,
            center_mm,
            clockwise,
        } => Arc::of(start_mm, end_mm, center_mm, clockwise).at(0.5),
    }
}

/// A loop still worth cutting: wider and longer than the tolerance.
pub(super) fn has_area(ring: &[Segment]) -> bool {
    let points = ring
        .iter()
        .flat_map(|segment| [ends(segment).0, midpoint(segment)]);
    let mut bounds = [[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]];
    for point in points {
        for axis in 0..2 {
            bounds[0][axis] = bounds[0][axis].min(point[axis]);
            bounds[1][axis] = bounds[1][axis].max(point[axis]);
        }
    }
    (0..2).all(|axis| bounds[1][axis] - bounds[0][axis] > TOLERANCE)
}

/// An arc in plan, measured as the turn from its start in its own sense.
pub(super) struct Arc {
    pub(super) center: [f64; 2],
    pub(super) radius: f64,
    start_angle: f64,
    sense: f64,
    pub(super) sweep: f64,
}

impl Arc {
    pub(super) fn of(start: [f64; 2], end: [f64; 2], center: [f64; 2], clockwise: bool) -> Self {
        let angle = |point: [f64; 2]| (point[1] - center[1]).atan2(point[0] - center[0]);
        let mut arc = Self {
            center,
            radius: distance(start, center),
            start_angle: angle(start),
            sense: if clockwise { -1.0 } else { 1.0 },
            sweep: TAU,
        };
        if distance(start, end) > TOLERANCE {
            arc.sweep = arc.offset_of(end);
        }
        arc
    }

    /// How far round from the start, in its sense, `point` lies (0..TAU).
    pub(super) fn offset_of(&self, point: [f64; 2]) -> f64 {
        let angle = (point[1] - self.center[1]).atan2(point[0] - self.center[0]);
        ((angle - self.start_angle) * self.sense).rem_euclid(TAU)
    }

    pub(super) fn at(&self, fraction: f64) -> [f64; 2] {
        let angle = self.start_angle + self.sense * self.sweep * fraction;
        [
            self.center[0] + self.radius * angle.cos(),
            self.center[1] + self.radius * angle.sin(),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(start_mm: [f64; 2], end_mm: [f64; 2]) -> Segment {
        Segment::Line { start_mm, end_mm }
    }

    fn bounds(segments: &[Segment]) -> [f64; 4] {
        segments
            .iter()
            .flat_map(|segment| [ends(segment).0, ends(segment).1, midpoint(segment)])
            .fold(
                [
                    f64::INFINITY,
                    f64::INFINITY,
                    f64::NEG_INFINITY,
                    f64::NEG_INFINITY,
                ],
                |[x0, y0, x1, y1], [x, y]| [x0.min(x), y0.min(y), x1.max(x), y1.max(y)],
            )
    }

    fn closed(segments: &[Segment]) -> bool {
        segments.iter().enumerate().all(|(index, segment)| {
            let next = &segments[(index + 1) % segments.len()];
            distance(ends(segment).1, ends(next).0) <= TOLERANCE
        })
    }

    const PART: [[f64; 2]; 2] = [[0.0, 0.0], [640.0, 1650.0]];

    #[test]
    fn an_outline_inside_the_part_is_kept_as_drawn() {
        let pocket = circle([100.0, 100.0], 10.0);
        assert_eq!(clip_to_rectangle(&pocket, PART), pocket);
    }

    /// The kitchen's connector pocket: a 12 mm slot ending in R10 and a 20 mm
    /// slot ending in R10, drawn across the joint 17 mm into this worktop.
    #[test]
    fn a_connector_pocket_across_the_joint_is_cut_only_inside_the_part() {
        let arc = |start_mm, end_mm, center_mm| Segment::CircularArc {
            start_mm,
            end_mm,
            center_mm,
            clockwise: true,
        };
        let (y, top) = (1633.0, 1700.0);
        let pocket = vec![
            arc([86.0, y], [74.0, y], [80.0, y - 8.0]),
            line([74.0, y], [74.0, 1667.0]),
            line([74.0, 1667.0], [70.0, 1675.0]),
            line([70.0, 1675.0], [70.0, top]),
            arc([70.0, top], [90.0, top], [80.0, top]),
            line([90.0, top], [90.0, 1675.0]),
            line([90.0, 1675.0], [86.0, 1667.0]),
            line([86.0, 1667.0], [86.0, y]),
        ];
        let clipped = clip_to_rectangle(&pocket, PART);
        assert!(closed(&clipped), "{clipped:?}");
        let [x0, y0, x1, y1] = bounds(&clipped);
        assert!(
            (x0 - 74.0).abs() < 1e-9 && (x1 - 86.0).abs() < 1e-9,
            "{clipped:?}"
        );
        assert!(
            (y0 - 1615.0).abs() < 1e-9 && (y1 - 1650.0).abs() < 1e-9,
            "{clipped:?}"
        );
        // The part's edge closes the pocket where the tool ran past it.
        assert!(
            clipped.contains(&line([74.0, 1650.0], [86.0, 1650.0])),
            "{clipped:?}"
        );
    }

    #[test]
    fn a_hole_across_a_corner_keeps_its_quarter() {
        let clipped = clip_to_rectangle(&circle([0.0, 0.0], 10.0), PART);
        assert!(closed(&clipped), "{clipped:?}");
        let [x0, y0, x1, y1] = bounds(&clipped);
        assert!(x0.abs() < 1e-9 && y0.abs() < 1e-9, "{clipped:?}");
        assert!(
            (x1 - 10.0).abs() < 1e-9 && (y1 - 10.0).abs() < 1e-9,
            "{clipped:?}"
        );
    }

    #[test]
    fn an_outline_outside_the_part_leaves_nothing() {
        assert!(clip_to_rectangle(&circle([-50.0, 100.0], 10.0), PART).is_empty());
    }
}
