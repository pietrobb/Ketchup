//! The faces of a part the walls beside and under its machining end at. One
//! operation can leave a thin wall at each of several faces. Told as one, the
//! thinnest stood for all of them, and accepting it hid the others (review run
//! 1803).

use super::walls::Gap;
use super::{CORNER_SINE, PROBE_MM, outline_corners, side_names};
use crate::faces::profile_outline;
use crate::model::{Part, ProgramPartBody};
use ketchup_geometry::linalg::{
    cross2, dot, dot2, length, point_segment_distance2, scale, sub, sub2,
};
use ketchup_model::tolerance::{CONTACT_FIT_MM, ROUNDING};
use std::collections::BTreeMap;

type Point = [f64; 2];

/// The cosine of the greatest turn over which a wall carries on as the same one.
// not a tolerance: about 37 degrees, less than half a right angle, so that no
// wall across a corner makes one of those on its two sides.
pub(super) const ONE_WALL: f64 = 0.8;

/// The faces of an extruded part as they stand on the finished part.
pub(super) struct Faces {
    /// The outline across z, and the face each side of it is a piece of.
    outline: Vec<Point>,
    pieces: Vec<usize>,
    /// The heights of the last two faces.
    caps: [f64; 2],
    names: Vec<String>,
}

impl Faces {
    pub fn of(part: &Part) -> Option<Self> {
        let ProgramPartBody::Extrusion {
            segments,
            distance_mm,
            caps,
        } = &part.body
        else {
            return None;
        };
        Some(Self {
            outline: (outline_corners(part).into_iter())
                .map(|at| [at[0], at[1]])
                .collect(),
            pieces: (segments.iter().enumerate())
                .flat_map(|(index, segment)| {
                    let pieces = profile_outline(std::slice::from_ref(segment)).len();
                    std::iter::repeat_n(index, pieces)
                })
                .collect(),
            caps: [0.0, *distance_mm]
                .map(|z| part.bounds_after(0, ([0.0, 0.0, z], [0.0, 0.0, z])).0[2]),
            names: (side_names(segments).into_iter())
                .chain(caps.iter().cloned())
                .collect(),
        })
    }

    pub fn name(&self, face: usize) -> &str {
        &self.names[face]
    }

    fn sides(&self) -> impl Iterator<Item = (usize, Point, Point)> + '_ {
        let ends = self.outline.iter().cycle().skip(1);
        (self.pieces.iter().zip(&self.outline).zip(ends))
            .map(|((face, start), end)| (*face, *start, *end))
    }

    /// The directions across z from `at` to the nearest place of each side of the
    /// outline within `reach`, a little in from its ends.
    pub fn towards(&self, at: Point, reach: f64) -> Vec<[f64; 3]> {
        self.sides()
            .filter_map(|(_, start, end)| {
                let side = sub2(end, start);
                let inset = (2.0 * PROBE_MM / side[0].hypot(side[1])).min(0.5);
                let foot =
                    (dot2(sub2(at, start), side) / dot2(side, side)).clamp(inset, 1.0 - inset);
                let out = [0, 1].map(|i| start[i] + foot * side[i] - at[i]);
                let far = out[0].hypot(out[1]);
                (far > PROBE_MM && far < reach).then(|| [out[0] / far, out[1] / far, 0.0])
            })
            .collect()
    }

    /// The face the wall ends at. Where several meet, the one it is squarest to.
    pub fn met(&self, (wall, from, to): &Gap) -> Option<usize> {
        let along = scale(sub(*to, *from), 1.0 / wall);
        let first_cap = self.names.len() - self.caps.len();
        let read: Vec<(usize, f64, f64)> = self
            .sides()
            .map(|(face, start, end)| {
                let side = sub2(end, start);
                let across = cross2(side, [along[0], along[1]]).abs();
                let square = across / side[0].hypot(side[1]);
                (
                    face,
                    point_segment_distance2([to[0], to[1]], start, end),
                    square,
                )
            })
            .chain((self.caps.iter().enumerate()).map(|(index, z)| {
                let off = (to[2] - z).abs();
                (first_cap + index, off, along[2].abs())
            }))
            .collect();
        let nearest = (read.iter())
            .map(|(_, off, _)| *off)
            .fold(f64::INFINITY, f64::min);
        (read.into_iter())
            .filter(|(_, off, _)| *off <= nearest + PROBE_MM)
            .max_by(|a, b| a.2.total_cmp(&b.2))
            .map(|(face, ..)| face)
    }

    /// Of the thinnest walls to each face those that are walls of their own. One
    /// no thinner than where the face runs into the next one only carries on the
    /// wall there, when that has its direction: round a corner it is another
    /// wall. `off` is how far the machining is from a corner of the outline.
    pub fn own_walls(
        &self,
        walls: BTreeMap<usize, Gap>,
        off: impl Fn(Point) -> f64,
    ) -> BTreeMap<usize, Gap> {
        let count = self.outline.len();
        let joints: Vec<([usize; 2], f64)> = (0..count)
            .map(|index| (index, (index + 1) % count))
            .map(|(index, next)| ([self.pieces[index], self.pieces[next]], next))
            .filter(|([a, b], _)| a != b && walls.contains_key(a) && walls.contains_key(b))
            .map(|(ends, corner)| (ends, off(self.outline[corner])))
            .collect();
        let direction = |(wall, from, to): &Gap| scale(sub(*to, *from), 1.0 / wall);
        let met: Vec<usize> = walls.keys().copied().collect();
        let gap = |index: usize| &walls[&met[index]];
        let read: Vec<(f64, bool)> = (met.iter())
            .map(|face| {
                let runs = (self.sides())
                    .filter(|(side, ..)| side == face)
                    .map(|(_, start, end)| flat(sub2(end, start)))
                    .collect();
                let gap = &walls[face];
                (gap.0, rounds(direction(gap), &[runs]))
            })
            .collect();
        let own = of_their_own(
            &read,
            |a, b| dot(direction(gap(a)), direction(gap(b))) > ONE_WALL,
            |wall, other| {
                (joints.iter()).any(|(ends, off)| {
                    ends.contains(&met[wall])
                        && ends.contains(&met[other])
                        && gap(wall).0 >= off - CONTACT_FIT_MM
                })
            },
        );
        (met.iter().zip(own))
            .filter(|(_, own)| *own)
            .map(|(face, _)| (*face, walls[face]))
            .collect()
    }
}

pub(super) fn flat(step: Point) -> [f64; 3] {
    [step[0], step[1], 0.0]
}

/// Whether a wall across `along` between `sides`, each by the directions its
/// pieces run in, goes round a corner: along a curve, or from corner to corner,
/// square to neither side. The end of a recess, or a hole, has no pieces.
pub(super) fn rounds(along: [f64; 3], sides: &[Vec<[f64; 3]>]) -> bool {
    let unit = |step: &[f64; 3]| scale(*step, 1.0 / length(*step));
    let bends = |side: &Vec<[f64; 3]>| {
        (side.iter()).any(|step| dot(unit(&side[0]), unit(step)) < 1.0 - ROUNDING)
    };
    let askew = |step: &[f64; 3]| dot(along, unit(step)).abs() > CORNER_SINE;
    let mut steps = sides.iter().flatten().peekable();
    sides.iter().any(bends) || steps.peek().is_some() && steps.all(askew)
}

/// Which of `walls`, each with its thickness and whether it `rounds` a corner,
/// are walls of their own: not one that carries another on in about its
/// direction. As thick as the one round the corner it is still another: an edit
/// that makes it so has not put it right (review run 1808). Round the corner, no
/// thinner than the straight wall it carries on, it is the end of that one.
pub(super) fn of_their_own(
    walls: &[(f64, bool)],
    alike: impl Fn(usize, usize) -> bool,
    carries_on: impl Fn(usize, usize) -> bool,
) -> Vec<bool> {
    let as_thick = |a: usize, b: usize| (walls[a].0 - walls[b].0).abs() <= CONTACT_FIT_MM;
    let one = |wall: usize, first: usize| walls[wall].1 && !walls[first].1 || alike(wall, first);
    // The thinnest one first, of those as thick a straight one, whose thickness
    // is not read off chords.
    let mut order: Vec<usize> = (0..walls.len()).collect();
    order.sort_by_key(|wall| {
        let (thickness, round) = walls[*wall];
        let read = thickness + if round { CONTACT_FIT_MM } else { 0.0 };
        ((read / CONTACT_FIT_MM).round().to_bits(), round)
    });
    // The first wall of those each one is a part of.
    let mut part_of: Vec<usize> = (0..walls.len()).collect();
    for (at, wall) in order.iter().copied().enumerate() {
        let mut firsts: Vec<usize> = (order[..at].iter())
            .filter(|other| carries_on(wall, **other))
            .map(|other| part_of[*other])
            .filter(|first| one(wall, *first))
            .collect();
        firsts.sort_by_key(|first| order.iter().position(|other| other == first));
        let Some(first) = firsts.first().copied() else {
            continue;
        };
        part_of[wall] = first;
        // As thick as both, it makes one of two walls read before it.
        if as_thick(wall, first) {
            firsts.retain(|other| as_thick(wall, *other) && alike(*other, first));
            for of in &mut part_of {
                if firsts.contains(of) {
                    *of = first;
                }
            }
        }
    }
    (0..walls.len()).map(|wall| part_of[wall] == wall).collect()
}

/// Keeps `gap` as the wall to `key` when it is the thinnest one there.
pub(super) fn keep<K: Ord>(thinnest: &mut BTreeMap<K, Gap>, key: K, gap: Gap) {
    let kept = thinnest.entry(key).or_insert(gap);
    if gap.0 < kept.0 {
        *kept = gap;
    }
}
