//! Lines and arcs put in order to one path: which pieces hang together, one common point
//! where two of them meet, a path gone the other way and a piece cut in two.
use crate::document::{ProfileSegment, SpatialPathSegment, Transform, spatial_segment_metrics};
use crate::edge_chain::{ChainStep, EdgeNet};
use crate::tolerance::{
    ACCUMULATED_ROUNDING, APPROXIMATION, DEFAULT_LINEAR_TOLERANCE_MM, ROUNDING, limits,
};
use ketchup_geometry::linalg::{Vec3, add, cross, distance, dot, length, normalize, scale, sub};
use std::f64::consts::PI;

/// Pieces in the order they are gone along, each beginning where the one before it ends.
#[derive(Clone, Debug, PartialEq)]
pub struct PathChain {
    pub pieces: Vec<SpatialPathSegment>,
    /// The last piece ends where the first begins.
    pub closed: bool,
}

/// Why pieces are not one path.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ChainRefusal {
    /// Some of them touch none of the others.
    Disconnected,
    /// More than two of them meet in one point.
    Branches { at_mm: [f64; 3] },
}

impl PathChain {
    #[must_use]
    pub fn length_mm(&self) -> f64 {
        self.pieces.iter().filter_map(length_of).sum()
    }

    /// The same path from its other end.
    #[must_use]
    pub fn reversed(&self) -> Self {
        Self {
            pieces: self.pieces.iter().rev().map(reversed).collect(),
            closed: self.closed,
        }
    }

    /// The path with each arc touching the lines beside it exactly. A height typed to two or
    /// three decimals leaves an arc a hair off them, which is a corner to the exact kernel.
    /// Nothing moves by more than [`limits::MIN_LENGTH_MM`]; an arc farther off stays as it is.
    #[must_use]
    pub fn smoothed(mut self) -> Self {
        let count = self.pieces.len();
        for index in 0..count {
            let beside =
                |inner: bool, step: usize| (self.closed || inner).then_some((index + step) % count);
            let before = beside(index > 0, count - 1);
            let after = beside(index + 1 < count, 1);
            let line = |piece: Option<usize>| {
                piece.filter(|piece| matches!(self.pieces[*piece], SpatialPathSegment::Line { .. }))
            };
            let (before, after) = (line(before), line(after));
            let way = |piece: Option<usize>| {
                piece.and_then(|piece| directions_of(&self.pieces[piece]).map(|[way, _]| way))
            };
            let Some(arc) = touching(&self.pieces[index], way(before), way(after)) else {
                continue;
            };
            if let Some(SpatialPathSegment::Line { end_mm, .. }) =
                before.and_then(|before| self.pieces.get_mut(before))
            {
                *end_mm = arc.start_mm();
            }
            if let Some(SpatialPathSegment::Line { start_mm, .. }) =
                after.and_then(|after| self.pieces.get_mut(after))
            {
                *start_mm = arc.end_mm();
            }
            self.pieces[index] = arc;
        }
        self
    }
}

/// `piece`, an arc, moved a hair to go on in the direction `before` and end in the direction
/// `after`; `None` for one that does so already and one farther off.
fn touching(
    piece: &SpatialPathSegment,
    before: Option<[f64; 3]>,
    after: Option<[f64; 3]>,
) -> Option<SpatialPathSegment> {
    let SpatialPathSegment::CircularArc {
        start_mm, end_mm, ..
    } = *piece
    else {
        return None;
    };
    let [sets_off, arrives] = directions_of(piece)?;
    let off = |way: Option<[f64; 3]>, own| way.is_some_and(|way| turn_between(way, own) > ROUNDING);
    if !off(before, sets_off) && !off(after, arrives) {
        return None;
    }
    let moved = match (before, after) {
        (Some(before), Some(after)) => {
            // Both ends slide along their lines by as much, until the chord makes the same
            // angle with both.
            let bend = 1.0 - dot(before, after);
            let shift = dot(sub(end_mm, start_mm), sub(before, after)) * 0.5 / bend;
            if bend <= APPROXIMATION {
                return None;
            }
            arc_setting_off(
                add(start_mm, scale(before, shift)),
                before,
                add(end_mm, scale(after, shift)),
            )?
        }
        (Some(before), None) => arc_setting_off(start_mm, before, end_mm)?,
        (None, after) => reversed(&arc_setting_off(end_mm, scale(after?, -1.0), start_mm)?),
    };
    let near = |a, b| distance(a, b) <= limits::MIN_LENGTH_MM;
    (near(moved.start_mm(), start_mm)
        && near(moved.end_mm(), end_mm)
        && near(middle_of(&moved)?, middle_of(piece)?))
    .then_some(moved)
}

/// The arc from `start` in the direction `ahead` to `end`.
fn arc_setting_off(start: [f64; 3], ahead: [f64; 3], end: [f64; 3]) -> Option<SpatialPathSegment> {
    let chord = sub(end, start);
    let aside = sub(chord, scale(ahead, dot(chord, ahead)));
    let normal = normalize(cross(ahead, aside))?;
    let center = add(
        start,
        scale(aside, dot(chord, chord) / (2.0 * dot(aside, aside))),
    );
    Some(arc_between(start, end, center, normal, false))
}

/// The angle between two directions, in radians.
#[must_use]
pub(crate) fn turn_between(from: [f64; 3], to: [f64; 3]) -> f64 {
    length(cross(from, to)).atan2(dot(from, to))
}

/// The length of a piece; `None` when it is none, such as an arc about a point its ends are
/// not equally far from.
#[must_use]
pub fn length_of(piece: &SpatialPathSegment) -> Option<f64> {
    spatial_segment_metrics(piece, DEFAULT_LINEAR_TOLERANCE_MM).map(|(length, ..)| length)
}

/// The directions a piece begins and ends in; `None` as in [`length_of`].
#[must_use]
pub fn directions_of(piece: &SpatialPathSegment) -> Option<[[f64; 3]; 2]> {
    spatial_segment_metrics(piece, DEFAULT_LINEAR_TOLERANCE_MM).map(|(_, start, end)| [start, end])
}

/// The one path all `pieces` make, given in any order and direction. Ends no farther apart
/// than `touch_mm` meet, and get one common point.
///
/// # Errors
/// When the pieces are apart or branch.
pub fn order_chain(
    pieces: &[SpatialPathSegment],
    touch_mm: f64,
) -> Result<PathChain, ChainRefusal> {
    let net = net_of(pieces, touch_mm);
    let joints = (0..pieces.len()).flat_map(|piece| net.ends_of(piece));
    if let Some(joint) = joints.clone().find(|joint| net.edges_at(*joint).len() > 2) {
        return Err(ChainRefusal::Branches {
            at_mm: net.point(joint).to_array(),
        });
    }
    let end = joints.clone().find(|joint| net.edges_at(*joint).len() == 1);
    let first = end.or_else(|| joints.clone().next());
    let first = first.ok_or(ChainRefusal::Disconnected)?;
    let steps = way_from(&net, first);
    if steps.len() < pieces.len() {
        return Err(ChainRefusal::Disconnected);
    }
    let along = |step: &ChainStep| {
        let [start, end] = net.ends_of(step.edge).map(|joint| net.point(joint));
        let piece = between(&pieces[step.edge], start.to_array(), end.to_array());
        if step.reversed {
            reversed(&piece)
        } else {
            piece
        }
    };
    Ok(PathChain {
        pieces: steps.iter().map(along).collect(),
        closed: end.is_none(),
    })
}

/// The pieces that go on from piece `from` to both sides, itself included, as far as no
/// more than two meet.
#[must_use]
pub fn unbranched_chain(pieces: &[SpatialPathSegment], from: usize, touch_mm: f64) -> Vec<usize> {
    let net = net_of(pieces, touch_mm);
    let mut chain = vec![from];
    for mut joint in net.ends_of(from) {
        let mut last = from;
        while let [one, other] = *net.edges_at(joint) {
            let next = if one == last { other } else { one };
            if chain.contains(&next) {
                break;
            }
            chain.push(next);
            let [start, end] = net.ends_of(next);
            joint = if start == joint { end } else { start };
            last = next;
        }
    }
    chain
}

/// A piece gone along from its end to its start.
#[must_use]
pub fn reversed(piece: &SpatialPathSegment) -> SpatialPathSegment {
    match *piece {
        SpatialPathSegment::Line { start_mm, end_mm } => SpatialPathSegment::Line {
            start_mm: end_mm,
            end_mm: start_mm,
        },
        SpatialPathSegment::CircularArc {
            start_mm,
            end_mm,
            center_mm,
            normal,
            clockwise,
        } => SpatialPathSegment::CircularArc {
            start_mm: end_mm,
            end_mm: start_mm,
            center_mm,
            normal,
            clockwise: !clockwise,
        },
        SpatialPathSegment::CubicBezier {
            start_mm,
            control_1_mm,
            control_2_mm,
            end_mm,
        } => SpatialPathSegment::CubicBezier {
            start_mm: end_mm,
            control_1_mm: control_2_mm,
            control_2_mm: control_1_mm,
            end_mm: start_mm,
        },
    }
}

/// A line or an arc cut in two at `point`, which lies on it; an arc is cut in the direction
/// of the point from its centre. A free curve is not cut.
#[must_use]
pub fn split_at(piece: &SpatialPathSegment, point: [f64; 3]) -> Option<[SpatialPathSegment; 2]> {
    match *piece {
        SpatialPathSegment::Line { start_mm, end_mm } => Some([
            SpatialPathSegment::Line {
                start_mm,
                end_mm: point,
            },
            SpatialPathSegment::Line {
                start_mm: point,
                end_mm,
            },
        ]),
        SpatialPathSegment::CircularArc {
            start_mm,
            end_mm,
            center_mm,
            normal,
            clockwise,
        } => {
            let away = sub(point, center_mm);
            let away = normalize(sub(away, scale(normal, dot(away, normal))))?;
            let cut = add(center_mm, scale(away, length(sub(start_mm, center_mm))));
            let part = |start_mm, end_mm| SpatialPathSegment::CircularArc {
                start_mm,
                end_mm,
                center_mm,
                normal,
                clockwise,
            };
            Some([part(start_mm, cut), part(cut, end_mm)])
        }
        SpatialPathSegment::CubicBezier { .. } => None,
    }
}

/// `pieces` with each arc of half a turn or more in two, as a path goes on ahead of where two
/// of its pieces meet, and beside them the number of the piece each one is of.
#[must_use]
pub fn without_half_turns(
    pieces: impl IntoIterator<Item = SpatialPathSegment>,
) -> (Vec<SpatialPathSegment>, Vec<usize>) {
    let halves = |piece: &SpatialPathSegment| {
        let SpatialPathSegment::CircularArc {
            start_mm,
            center_mm,
            ..
        } = *piece
        else {
            return None;
        };
        let half_turn = (PI - ACCUMULATED_ROUNDING) * distance(start_mm, center_mm);
        length_of(piece).filter(|along| *along >= half_turn)?;
        split_at(piece, middle_of(piece)?)
    };
    (pieces.into_iter().enumerate())
        .flat_map(|(index, piece)| {
            let parts = halves(&piece).map_or_else(|| vec![piece], |halves| halves.to_vec());
            parts.into_iter().map(move |part| (part, index))
        })
        .unzip()
}

/// The middle of a piece.
#[must_use]
pub fn middle_of(piece: &SpatialPathSegment) -> Option<[f64; 3]> {
    point_at(piece, 0.5)
}

/// The point after `share` of a piece, from none to all of it.
#[must_use]
pub fn point_at(piece: &SpatialPathSegment, share: f64) -> Option<[f64; 3]> {
    match *piece {
        SpatialPathSegment::Line { start_mm, end_mm } => {
            Some(add(start_mm, scale(sub(end_mm, start_mm), share)))
        }
        SpatialPathSegment::CircularArc {
            start_mm,
            center_mm,
            normal,
            clockwise,
            ..
        } => {
            let from = sub(start_mm, center_mm);
            let angle = length_of(piece)? / length(from) * share;
            let (sin, cos) = angle.sin_cos();
            let ahead = scale(cross(normal, from), if clockwise { -sin } else { sin });
            Some(add(center_mm, add(scale(from, cos), ahead)))
        }
        SpatialPathSegment::CubicBezier {
            start_mm,
            control_1_mm,
            control_2_mm,
            end_mm,
        } => {
            let rest = 1.0 - share;
            let ends = add(
                scale(start_mm, rest * rest * rest),
                scale(end_mm, share * share * share),
            );
            let controls = add(
                scale(control_1_mm, 3.0 * rest * rest * share),
                scale(control_2_mm, 3.0 * rest * share * share),
            );
            Some(add(ends, controls))
        }
    }
}

/// A piece where `placement` puts it; `None` for an arc it stretches to none.
#[must_use]
pub fn placed(piece: &SpatialPathSegment, placement: &Transform) -> Option<SpatialPathSegment> {
    let at = |point| placement.transform_point(point);
    Some(match *piece {
        SpatialPathSegment::Line { start_mm, end_mm } => SpatialPathSegment::Line {
            start_mm: at(start_mm),
            end_mm: at(end_mm),
        },
        SpatialPathSegment::CircularArc {
            start_mm,
            end_mm,
            center_mm,
            normal,
            clockwise,
        } => {
            let away = sub(start_mm, center_mm);
            let [away, ahead] =
                [away, cross(normal, away)].map(|way| placement.transform_vector(way));
            let round = length(away);
            if (length(ahead) - round).abs() > APPROXIMATION * round
                || dot(away, ahead).abs() > APPROXIMATION * round * round
            {
                return None;
            }
            // Read off the plane where it is now, it turns the same way when mirrored.
            let normal = normalize(cross(away, ahead))?;
            arc_between(at(start_mm), at(end_mm), at(center_mm), normal, clockwise)
        }
        SpatialPathSegment::CubicBezier {
            start_mm,
            control_1_mm,
            control_2_mm,
            end_mm,
        } => SpatialPathSegment::CubicBezier {
            start_mm: at(start_mm),
            control_1_mm: at(control_1_mm),
            control_2_mm: at(control_2_mm),
            end_mm: at(end_mm),
        },
    })
}

/// A piece of an outline drawn in the plane z = 0 of `placement`; `None` for a spline and for
/// an arc it stretches to none.
#[must_use]
pub fn drawn_piece(segment: &ProfileSegment, placement: &Transform) -> Option<SpatialPathSegment> {
    let flat = |[x, y]: [f64; 2]| [x, y, 0.0];
    let piece = match *segment {
        ProfileSegment::Line { start_mm, end_mm } => SpatialPathSegment::Line {
            start_mm: flat(start_mm),
            end_mm: flat(end_mm),
        },
        ProfileSegment::CircularArc {
            start_mm,
            end_mm,
            center_mm,
            clockwise,
        } => SpatialPathSegment::CircularArc {
            start_mm: flat(start_mm),
            end_mm: flat(end_mm),
            center_mm: flat(center_mm),
            normal: [0.0, 0.0, 1.0],
            clockwise,
        },
        ProfileSegment::CubicBezier {
            start_mm,
            control_1_mm,
            control_2_mm,
            end_mm,
        } => SpatialPathSegment::CubicBezier {
            start_mm: flat(start_mm),
            control_1_mm: flat(control_1_mm),
            control_2_mm: flat(control_2_mm),
            end_mm: flat(end_mm),
        },
        ProfileSegment::Spline { .. } => return None,
    };
    placed(&piece, placement)
}

/// A plane by a point of it and two directions in it, one square to the other.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlaneAxes {
    pub origin_mm: [f64; 3],
    pub x_axis: [f64; 3],
    pub y_axis: [f64; 3],
}

impl PlaneAxes {
    /// `point`, which lies in the plane, as it is drawn there.
    #[must_use]
    pub fn local(&self, point: [f64; 3]) -> [f64; 2] {
        let from = sub(point, self.origin_mm);
        [dot(from, self.x_axis), dot(from, self.y_axis)]
    }

    /// `piece`, which lies in the plane, as it is drawn there.
    #[must_use]
    pub fn flattened(&self, piece: &SpatialPathSegment) -> ProfileSegment {
        match *piece {
            SpatialPathSegment::Line { start_mm, end_mm } => ProfileSegment::Line {
                start_mm: self.local(start_mm),
                end_mm: self.local(end_mm),
            },
            SpatialPathSegment::CircularArc {
                start_mm,
                end_mm,
                center_mm,
                normal,
                clockwise,
            } => ProfileSegment::CircularArc {
                start_mm: self.local(start_mm),
                end_mm: self.local(end_mm),
                center_mm: self.local(center_mm),
                clockwise: clockwise != (dot(normal, cross(self.x_axis, self.y_axis)) < 0.0),
            },
            SpatialPathSegment::CubicBezier {
                start_mm,
                control_1_mm,
                control_2_mm,
                end_mm,
            } => ProfileSegment::CubicBezier {
                start_mm: self.local(start_mm),
                control_1_mm: self.local(control_1_mm),
                control_2_mm: self.local(control_2_mm),
                end_mm: self.local(end_mm),
            },
        }
    }
}

/// `piece` from `start` to `end`, which are where its ends are but for a hair.
fn between(piece: &SpatialPathSegment, start: [f64; 3], end: [f64; 3]) -> SpatialPathSegment {
    if piece.start_mm() == start && piece.end_mm() == end {
        return piece.clone();
    }
    match *piece {
        SpatialPathSegment::Line { .. } => SpatialPathSegment::Line {
            start_mm: start,
            end_mm: end,
        },
        SpatialPathSegment::CircularArc {
            center_mm,
            normal,
            clockwise,
            ..
        } => arc_between(start, end, center_mm, normal, clockwise),
        SpatialPathSegment::CubicBezier {
            start_mm,
            control_1_mm,
            control_2_mm,
            end_mm,
        } => SpatialPathSegment::CubicBezier {
            start_mm: start,
            control_1_mm: add(control_1_mm, sub(start, start_mm)),
            control_2_mm: add(control_2_mm, sub(end, end_mm)),
            end_mm: end,
        },
    }
}

/// The arc from `start` to `end` about the point nearest `center` that is equally far from
/// both, in the plane nearest the one square to `normal`.
#[must_use]
pub fn arc_between(
    start_mm: [f64; 3],
    end_mm: [f64; 3],
    center: [f64; 3],
    normal: [f64; 3],
    clockwise: bool,
) -> SpatialPathSegment {
    let square = || {
        let chord = normalize(sub(end_mm, start_mm))?;
        let normal = normalize(sub(normal, scale(chord, dot(normal, chord))))?;
        let to_center = sub(center, scale(add(start_mm, end_mm), 0.5));
        let off = add(
            scale(chord, dot(to_center, chord)),
            scale(normal, dot(to_center, normal)),
        );
        Some((sub(center, off), normal))
    };
    let (center_mm, normal) = square().unwrap_or((center, normal));
    SpatialPathSegment::CircularArc {
        start_mm,
        end_mm,
        center_mm,
        normal,
        clockwise,
    }
}

fn net_of(pieces: &[SpatialPathSegment], touch_mm: f64) -> EdgeNet {
    let ends = pieces
        .iter()
        .map(|piece| [piece.start_mm(), piece.end_mm()].map(Vec3::from))
        .collect::<Vec<_>>();
    EdgeNet::new(&ends, touch_mm)
}

/// The way from `joint` over every piece that goes on, each once.
fn way_from(net: &EdgeNet, mut joint: usize) -> Vec<ChainStep> {
    let mut steps = Vec::<ChainStep>::new();
    loop {
        let unused = |piece: &&usize| steps.iter().all(|step| step.edge != **piece);
        let Some(&edge) = net.edges_at(joint).iter().find(unused) else {
            return steps;
        };
        let [start, end] = net.ends_of(edge);
        let reversed = start != joint;
        joint = if reversed { start } else { end };
        steps.push(ChainStep { edge, reversed });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::is_valid_spatial_sweep_path;
    use std::f64::consts::PI;

    const TOUCH: f64 = 0.001;

    fn line(start: [f64; 2], end: [f64; 2]) -> SpatialPathSegment {
        SpatialPathSegment::Line {
            start_mm: [start[0], start[1], 0.0],
            end_mm: [end[0], end[1], 0.0],
        }
    }

    fn arc(start: [f64; 2], end: [f64; 2], center: [f64; 2]) -> SpatialPathSegment {
        SpatialPathSegment::CircularArc {
            start_mm: [start[0], start[1], 0.0],
            end_mm: [end[0], end[1], 0.0],
            center_mm: [center[0], center[1], 0.0],
            normal: [0.0, 0.0, 1.0],
            clockwise: false,
        }
    }

    /// 100 along x, a quarter turn of radius 50 to the left, 30 along y.
    fn hook() -> [SpatialPathSegment; 3] {
        [
            line([0.0, 0.0], [100.0, 0.0]),
            arc([100.0, 0.0], [150.0, 50.0], [100.0, 50.0]),
            line([150.0, 50.0], [150.0, 80.0]),
        ]
    }

    #[test]
    fn pieces_in_any_order_and_direction_make_one_path() {
        let [foot, bend, top] = hook();
        let shuffled = [reversed(&bend), top.clone(), reversed(&foot)];
        let chain = order_chain(&shuffled, TOUCH).unwrap();
        assert!(!chain.closed);
        assert!((chain.length_mm() - (130.0 + 25.0 * PI)).abs() < 1.0e-9);
        assert!(is_valid_spatial_sweep_path(
            &chain.pieces,
            DEFAULT_LINEAR_TOLERANCE_MM
        ));
        let there = [foot, bend, top];
        assert!(chain.pieces == there || chain.reversed().pieces == there);
    }

    #[test]
    fn ends_a_hair_apart_get_one_point_and_the_arc_stays_round() {
        let [foot, bend, _] = hook();
        let off = line([150.0004, 50.0003], [150.0, 80.0]);
        let chain = order_chain(&[foot, off, bend], TOUCH).unwrap();
        for pair in chain.pieces.windows(2) {
            assert_eq!(pair[0].end_mm(), pair[1].start_mm());
        }
        assert_eq!(chain.pieces.iter().filter_map(length_of).count(), 3);
        assert!((chain.length_mm() - (130.0 + 25.0 * PI)).abs() < 0.002);
    }

    #[test]
    fn an_arc_a_hair_off_the_lines_beside_it_is_made_to_touch_them() {
        let worst = |chain: &PathChain| {
            let ways = chain
                .pieces
                .iter()
                .map(|piece| directions_of(piece).unwrap());
            let ways = ways.collect::<Vec<_>>();
            ways.windows(2)
                .map(|pair| turn_between(pair[0][1], pair[1][0]))
                .fold(0.0, f64::max)
        };
        let drawn = |center: [f64; 2], pieces: usize| {
            let [foot, _, top] = hook();
            let bend = arc_between(
                [100.0, 0.0, 0.0],
                [150.0, 50.0, 0.0],
                [center[0], center[1], 0.0],
                [0.0, 0.0, 1.0],
                false,
            );
            order_chain(&[foot, bend, top][..pieces], TOUCH).unwrap()
        };
        let from_top = |chain: PathChain| chain.reversed();
        for chain in [
            drawn([100.003, 49.997], 3),
            drawn([100.003, 49.997], 2),
            from_top(drawn([100.003, 49.997], 2)),
        ] {
            assert!(worst(&chain) > 1.0e-5);
            let length = chain.length_mm();
            let smooth = chain.smoothed();
            assert!(worst(&smooth) < 1.0e-12, "{}", worst(&smooth));
            assert!((smooth.length_mm() - length).abs() < 0.01);
            assert!(is_valid_spatial_sweep_path(
                &smooth.pieces,
                DEFAULT_LINEAR_TOLERANCE_MM
            ));
        }
        let corner = drawn([103.0, 47.0], 3);
        assert_eq!(corner.clone().smoothed(), corner);
        let exact = drawn([100.0, 50.0], 3);
        assert_eq!(exact.clone().smoothed(), exact);
    }

    #[test]
    fn a_ring_is_closed_and_a_gap_or_a_branch_is_refused() {
        let ring = [
            line([0.0, 0.0], [10.0, 0.0]),
            line([0.0, 10.0], [0.0, 0.0]),
            line([10.0, 0.0], [10.0, 10.0]),
            line([10.0, 10.0], [0.0, 10.0]),
        ];
        let chain = order_chain(&ring, TOUCH).unwrap();
        assert!(chain.closed);
        assert_eq!(chain.length_mm(), 40.0);
        let apart = [ring[0].clone(), line([10.0, 0.01], [10.0, 10.0])];
        assert_eq!(order_chain(&apart, TOUCH), Err(ChainRefusal::Disconnected));
        assert_eq!(order_chain(&[], TOUCH), Err(ChainRefusal::Disconnected));
        let tee = [
            ring[0].clone(),
            ring[2].clone(),
            line([10.0, 0.0], [20.0, 0.0]),
        ];
        assert_eq!(
            order_chain(&tee, TOUCH),
            Err(ChainRefusal::Branches {
                at_mm: [10.0, 0.0, 0.0]
            })
        );
    }

    #[test]
    fn a_chain_runs_on_to_its_ends_and_stops_where_it_branches() {
        let pieces = [
            line([30.0, 0.0], [20.0, 0.0]),
            line([0.0, 0.0], [10.0, 0.0]),
            line([10.0, 0.0], [20.0, 0.0]),
            line([30.0, 0.0], [40.0, 0.0]),
            line([30.0, 0.0], [30.0, 10.0]),
            line([90.0, 0.0], [95.0, 0.0]),
        ];
        let mut chain = unbranched_chain(&pieces, 2, TOUCH);
        chain.sort_unstable();
        assert_eq!(chain, [0, 1, 2]);
        assert_eq!(unbranched_chain(&pieces, 4, TOUCH), [4]);
        assert_eq!(unbranched_chain(&pieces, 5, TOUCH), [5]);
    }

    #[test]
    fn lines_and_arcs_are_cut_in_two() {
        let [foot, bend, _] = hook();
        for piece in [foot, reversed(&bend), bend] {
            let parts = split_at(&piece, middle_of(&piece).unwrap()).unwrap();
            let [first, second] = parts.each_ref().map(|part| length_of(part).unwrap());
            assert!((first - second).abs() < 1.0e-9);
            assert!((first + second - length_of(&piece).unwrap()).abs() < 1.0e-9);
            assert_eq!(parts[0].end_mm(), parts[1].start_mm());
        }
    }
    #[test]
    fn a_drawn_arc_keeps_its_way_where_it_is_placed_and_none_is_left_when_stretched() {
        let drawn = ProfileSegment::CircularArc {
            start_mm: [10.0, 0.0],
            end_mm: [0.0, 10.0],
            center_mm: [0.0, 0.0],
            clockwise: false,
        };
        let matrix = |x: [f64; 3], y: [f64; 3], z: [f64; 3]| {
            let row = |row: usize| [x[row], y[row], z[row], 5.0];
            let rows = [row(0), row(1), row(2), [0.0, 0.0, 0.0, 1.0]];
            Transform::from_matrix(rows.concat().try_into().unwrap()).unwrap()
        };
        // Mirrored, stood upright and twice as large.
        let upright = matrix([-2.0, 0.0, 0.0], [0.0, 0.0, 2.0], [0.0, 2.0, 0.0]);
        let arc = drawn_piece(&drawn, &upright).unwrap();
        assert!((length_of(&arc).unwrap() - 10.0 * PI).abs() < 1.0e-9);
        let middle = middle_of(&arc).unwrap();
        let half = 20.0 * (PI / 4.0).sin();
        assert!(distance(middle, [5.0 - half, 5.0, 5.0 + half]) < 1.0e-9);
        let stretched = matrix([2.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]);
        assert_eq!(drawn_piece(&drawn, &stretched), None);
        let line = ProfileSegment::Line {
            start_mm: [0.0, 0.0],
            end_mm: [10.0, 0.0],
        };
        let line = drawn_piece(&line, &stretched).unwrap();
        assert_eq!(length_of(&line), Some(20.0));
    }
}
