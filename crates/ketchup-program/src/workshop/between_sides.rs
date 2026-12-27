//! The walls between two sides of one cut, or of a part's own outline. Told as
//! one for all its sides, the thinnest stood for every other, and accepting it
//! hid them (review run 1805).

use super::faces_met::of_their_own;
use super::walls::{self, CARRIES_ON};
use super::width::{self, Wall};
use super::{DOWN, Finding, PROBE_MM, Recess, Stands, thin};
use crate::model::Part;
use ketchup_geometry::linalg::{dot2, length, sub, sub2};
use ketchup_model::tolerance::CONTACT_FIT_MM;

/// The part's side of the outline of `recess`, where material is behind it at
/// one of the `shares` of its depth.
pub(super) fn outline(
    part: &Part,
    recess: &Recess<'_>,
    material: &impl Fn([f64; 3]) -> bool,
    shares: &[f64],
) -> width::Outline {
    let opening = &recess.opening;
    let outline = width::Outline::new(&opening.points, &opening.pieces);
    let outline = if recess.outside {
        outline
    } else {
        outline.outside()
    };
    recess.standing(outline.of_material(), part, material, shares)
}

/// The shares of the depth of `recess` a wall is looked for at: also between
/// the heights the other recesses begin and end at.
fn shares(recess: &Recess<'_>, all: &[Recess<'_>]) -> Vec<f64> {
    let share = |z: f64| (z - recess.opening.origin[2]) * recess.down[2] / recess.depth_mm;
    let mut breaks: Vec<f64> = (all.iter().flat_map(|other| other.z))
        .map(share)
        .filter(|share| (0.0..=1.0).contains(share))
        .chain([0.0, 1.0])
        .collect();
    breaks.sort_by(f64::total_cmp);
    (breaks.windows(2))
        .filter(|pair| (pair[1] - pair[0]) * recess.depth_mm > PROBE_MM)
        .map(|pair| (pair[0] + pair[1]) / 2.0)
        .chain(DOWN)
        .collect()
}

/// The walls thinner than `least` between two sides of `recess`.
pub(super) fn find(
    part: &Part,
    recess: &Recess<'_>,
    all: &[Recess<'_>],
    material: &impl Fn([f64; 3]) -> bool,
    least: f64,
    found: &mut Vec<Finding>,
) {
    let (opening, names) = (&recess.opening, &recess.opening.names);
    // The rectangle of a pocket turns nowhere inwards.
    if names.is_empty() {
        return;
    }
    let shares = shares(recess, all);
    let limit = least - CONTACT_FIT_MM;
    let filled = |from: [f64; 2], to: [f64; 2]| {
        let ends = [from, to].map(|at| opening.at(at));
        let wall = length(sub(ends[1], ends[0]));
        (shares.iter()).any(|share| {
            let [from, to] = ends.map(|at| recess.deep(at, *share));
            walls::stands(material, &(wall, from, to))
        })
    };
    let walls = outline(part, recess, material, &shares).walls(limit, filled);
    for Wall {
        sides: [a, b],
        thinnest,
        ..
    } in own_walls(walls, names.len())
    {
        let sides = format!("{} and {}", names[a], names[b]);
        let place = [
            opening.at(thinnest.from),
            recess.deep(opening.at(thinnest.to), 1.0),
        ];
        let stands = Stands::Between(&sides);
        found.push(thin(stands, &[recess.name], thinnest.width, least, place));
    }
}

/// Of the walls between two sides each those that are walls of their own. One
/// that only carries on where its sides run into those of a thinner one, in
/// about its direction or with its thickness, is a part of that one, as with the
/// walls to the faces (`Faces::own_walls`). The outline has `count` sides.
fn own_walls(mut walls: Vec<Wall>, count: usize) -> Vec<Wall> {
    // Those as thick as each other in the order of their sides: the chords of a
    // curve read a little off.
    walls.sort_by_key(|wall| {
        let steps = (wall.thinnest.width / CONTACT_FIT_MM).round();
        (steps.to_bits(), wall.sides)
    });
    let own = of_their_own(
        walls.len(),
        |index| walls[index].thinnest.width,
        |a, b| dot2(walls[a].thinnest.along(), walls[b].thinnest.along()).abs() > CARRIES_ON,
        |wall, other| carries_on(&walls[wall], &walls[other], count),
    );
    (walls.into_iter().zip(own))
        .filter(|(_, own)| *own)
        .map(|(wall, _)| wall)
        .collect()
}

/// Whether the sides of `wall` are those of `other` or run into them, and it is
/// no thinner than there.
fn carries_on(wall: &Wall, other: &Wall, count: usize) -> bool {
    let joined = |a: usize, b: usize| a == b || (a + 1) % count == b || (b + 1) % count == a;
    let ([a, b], [c, d]) = (wall.sides, other.sides);
    if !(joined(a, c) && joined(b, d) || joined(a, d) && joined(b, c)) {
        return false;
    }
    let off = |at: [f64; 2]| {
        (other.places.iter())
            .map(|(_, place)| sub2(*place, at))
            .map(|by| by[0].hypot(by[1]))
            .fold(f64::INFINITY, f64::min)
    };
    let nearest = (wall.places.iter())
        .map(|(width, place)| (off(*place), *width))
        .min_by(|a, b| a.0.total_cmp(&b.0));
    let least = &wall.thinnest;
    nearest.is_some_and(|(near, width)| {
        width <= least.width + CONTACT_FIT_MM || off(least.middle()) <= near + least.width
    })
}
