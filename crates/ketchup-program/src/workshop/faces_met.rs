//! The faces of a part the walls beside and under its machining end at. One
//! operation can leave a thin wall at each of several faces. Told as one, the
//! thinnest stood for all of them, and accepting it hid the others (review run
//! 1803).

use super::walls::{CARRIES_ON, Gap};
use super::{PROBE_MM, outline_corners, side_names};
use crate::faces::profile_outline;
use crate::model::{Part, ProgramPartBody};
use ketchup_geometry::linalg::{cross2, dot, dot2, point_segment_distance2, scale, sub, sub2};
use ketchup_model::tolerance::CONTACT_FIT_MM;
use std::collections::BTreeMap;

type Point = [f64; 2];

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
    /// wall there, when that has its thickness or its direction: round a corner
    /// it is another wall. `off` is how far the machining is from a corner of the
    /// outline.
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
        let mut order: Vec<usize> = walls.keys().copied().collect();
        order.sort_by(|a, b| walls[a].0.total_cmp(&walls[b].0));
        let gap = |index: usize| &walls[&order[index]];
        let own = of_their_own(
            order.len(),
            |index| gap(index).0,
            |a, b| dot(direction(gap(a)), direction(gap(b))) > CARRIES_ON,
            |wall, other| {
                (joints.iter()).any(|(ends, off)| {
                    ends.contains(&order[wall])
                        && ends.contains(&order[other])
                        && gap(wall).0 >= off - CONTACT_FIT_MM
                })
            },
        );
        (order.iter().zip(own))
            .filter(|(_, own)| *own)
            .map(|(face, _)| (*face, walls[face]))
            .collect()
    }
}

/// Which of `count` walls, the thinnest one first, are walls of their own: not
/// one that carries another on, in about its direction or as thick as it.
pub(super) fn of_their_own(
    count: usize,
    thickness: impl Fn(usize) -> f64,
    alike: impl Fn(usize, usize) -> bool,
    carries_on: impl Fn(usize, usize) -> bool,
) -> Vec<bool> {
    let as_thick = |a: usize, b: usize| (thickness(a) - thickness(b)).abs() <= CONTACT_FIT_MM;
    // The first wall of those each one is a part of.
    let mut part_of: Vec<usize> = Vec::new();
    for wall in 0..count {
        let mut firsts: Vec<usize> = (0..wall)
            .filter(|other| carries_on(wall, *other))
            .map(|other| part_of[other])
            .filter(|first| as_thick(wall, *first) || alike(wall, *first))
            .collect();
        firsts.sort_unstable();
        let first = firsts.first().copied().unwrap_or(wall);
        part_of.push(first);
        // As thick as both, it makes one of two walls read before it.
        if as_thick(wall, first) {
            firsts.retain(|other| as_thick(wall, *other));
            for of in &mut part_of {
                if firsts.contains(of) {
                    *of = first;
                }
            }
        }
    }
    (0..count).map(|wall| part_of[wall] == wall).collect()
}

/// Keeps `gap` as the wall to `key` when it is the thinnest one there.
pub(super) fn keep<K: Ord>(thinnest: &mut BTreeMap<K, Gap>, key: K, gap: Gap) {
    let kept = thinnest.entry(key).or_insert(gap);
    if gap.0 < kept.0 {
        *kept = gap;
    }
}
