//! The walls a part's recesses leave: between two of them, between one and a
//! hole, and to the outside. An extrusion's pockets and cuts are all prisms
//! along its own z, so the wall between two is the distance of their shapes,
//! wherever they come nearest, not a reading at fixed places (review run 1721:
//! 2 mm left where two grooves cross fell between the places). A chamfered or
//! rounded edge is a shape taken away too (`finishes`).

use super::between_two::{self, Edges, Ends, ROUND, Sides, Wall};
use super::faces_met::{Faces, keep};
use super::finishes::{self, Prism, Taken};
use super::{
    Finding, PROBE_MM, RIM_LINES, Recess, Stands, WallSide, outline_corners, thin, thin_between,
};
use crate::contact::polygon::{Rings, area, boolean, contains, edges, on_boundary};
use crate::material::leaves;
use crate::model::{Hole, Part, ProgramPartBody};
use ketchup_geometry::linalg::{
    add, cross, cross2, dot, dot2, length, nearest_point_on_segment2 as nearest,
    point_segment_distance2, scale, sub, sub2,
};
use ketchup_model::tolerance::{CONTACT_FIT_MM, ROUNDING};
use std::collections::{BTreeMap, BTreeSet};

type Point = [f64; 2];

/// Where a wall that ends at the part's edge is measured first: this share of
/// its length in, past the wedge a slanted edge leaves there.
// not a tolerance: a sampling place.
const OPEN_END: f64 = 0.02;
/// Where a hole meets a recess, how far a wall beside the place may lean along
/// the recess's side and still be a wall: more, and the gap only opens out,
/// unless a rounded corner lies between.
// not a tolerance: about 6 degrees.
const LEAN: f64 = 0.1;
/// The cosine of the greatest turn over which a side carries that opening on,
/// and the lean past a rounded corner that turned no further; also of that over
/// which a wall to one face carries on along the next.
// not a tolerance: about 45 degrees, more than between the pieces of an arc.
pub(super) const CARRIES_ON: f64 = 0.7;

/// A wall's thickness and the two places it stands between.
pub(super) type Gap = (f64, [f64; 3], [f64; 3]);

/// The walls from a hole to each edge of an outline, in its order, each with
/// whether it lies past the hole's end.
type ToEdges = Vec<Vec<(Gap, bool)>>;

/// A recess inside the part: its outline across z, filled on the left of every
/// edge, and the heights it spans.
pub(super) struct Shape<'a> {
    name: &'a str,
    pub outline: Rings,
    pub sides: Sides,
    /// The curve of the recess's profile each side is a piece of, if any.
    curves: Vec<Option<usize>>,
    pub z: [f64; 2],
    down: [f64; 3],
}

impl Shape<'_> {
    /// What `side` is called, as the edges of a finish are named by it.
    fn side(&self, side: usize) -> String {
        format!("{}.{}", self.name, self.sides.names[side])
    }

    fn prism(&self) -> Prism {
        Prism {
            origin: [0.0, 0.0, self.z[0]],
            axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            height: self.z[1] - self.z[0],
            section: self.outline.clone(),
        }
    }
}

fn at(point: Point, z: f64) -> [f64; 3] {
    [point[0], point[1], z]
}

fn bounds(rings: &Rings) -> [Point; 2] {
    rings.iter().flatten().fold(
        [[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]],
        |[min, max], p| {
            [
                std::array::from_fn(|i| min[i].min(p[i])),
                std::array::from_fn(|i| max[i].max(p[i])),
            ]
        },
    )
}

/// How far apart two spans are; 0 when they meet.
fn apart(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[1]).max(b[0] - a[1]).max(0.0)
}

fn boxes_apart(a: [Point; 2], b: [Point; 2]) -> f64 {
    (0..2)
        .map(|i| apart([a[0][i], a[1][i]], [b[0][i], b[1][i]]))
        .fold(0.0, f64::max)
}

/// The heights at which `a` and `b`, one above the other, face each other.
fn facing(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    if a[0] >= b[1] {
        [a[0], b[1]]
    } else {
        [a[1], b[0]]
    }
}

/// The middles of `span` between the heights the shapes in it begin and end at.
fn levels(span: [f64; 2], shapes: &[&Shape<'_>]) -> Vec<f64> {
    let mut breaks: Vec<f64> = (shapes.iter().flat_map(|shape| shape.z))
        .filter(|z| (span[0]..=span[1]).contains(z))
        .chain(span)
        .collect();
    breaks.sort_by(f64::total_cmp);
    breaks.dedup_by(|a, b| (*a - *b).abs() <= PROBE_MM);
    if breaks.len() < 2 {
        return vec![(span[0] + span[1]) / 2.0];
    }
    (breaks.windows(2))
        .map(|pair| (pair[0] + pair[1]) / 2.0)
        .collect()
}

/// The lengths of material from one place of the wall towards the other, up to
/// `limit`; along the part's edge or on its face it is read just inside.
fn fills(
    material: &impl Fn([f64; 3]) -> bool,
    (wall, from, to): &Gap,
    limit: f64,
) -> impl Iterator<Item = f64> {
    let along = scale(sub(*to, *from), 1.0 / wall);
    let flat = along[0].hypot(along[1]);
    let sideways = if flat > ROUNDING {
        vec![[-along[1] / flat, along[0] / flat, 0.0], [0.0, 0.0, 1.0]]
    } else {
        vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]
    };
    std::iter::once([0.0; 3])
        .chain(
            sideways
                .into_iter()
                .flat_map(|axis| [scale(axis, PROBE_MM), scale(axis, -PROBE_MM)]),
        )
        .map(move |shift| leaves(material, add(*from, shift), along, 0.0, limit))
}

/// Whether material fills the wall all the way.
pub(super) fn stands(material: &impl Fn([f64; 3]) -> bool, gap: &Gap) -> bool {
    fills(material, gap, gap.0 - CONTACT_FIT_MM).any(|filled| filled > gap.0 - PROBE_MM)
}

/// Whether material fills the wall and ends with it.
fn closed(material: &impl Fn([f64; 3]) -> bool, gap: &Gap) -> bool {
    fills(material, gap, gap.0 + 1.0).any(|filled| (filled - gap.0).abs() <= PROBE_MM)
}

/// The walls from a hole to the sides of `outline`, one list for each, that are
/// left where the two meet: not those to a side the hole runs into, nor to one
/// the gap only opens out along from there. The rest of the outline can still
/// come near the hole (review run 1735).
fn past_contact(shape: &Shape<'_>, sides: ToEdges) -> Vec<(Gap, bool)> {
    let nearest: Vec<Option<Gap>> = (sides.iter())
        .map(|walls| {
            (walls.iter())
                .map(|(gap, _)| *gap)
                .min_by(|a, b| a.0.total_cmp(&b.0))
        })
        .collect();
    let runs: Vec<Point> = edges(&shape.outline)
        .map(|(start, end)| {
            let step = sub2(end, start);
            step.map(|value| value / step[0].hypot(step[1]))
        })
        .collect();
    // How far the line across the gap to one side leans along another, or itself.
    let lean = |gap: usize, side: usize| {
        nearest[gap].map_or(f64::INFINITY, |(wall, from, to)| {
            let across = sub(to, from);
            dot2([across[0], across[1]], runs[side]).abs() / wall.max(ROUNDING)
        })
    };
    let wall = |side: usize| nearest[side].map_or(0.0, |(wall, ..)| wall);
    let turn_cos = |a: usize, b: usize| dot2(runs[a], runs[b]);
    let carries_on = |a: usize, b: usize| turn_cos(a, b) > CARRIES_ON;
    let mut apart: Vec<bool> = (0..sides.len()).map(|side| wall(side) > PROBE_MM).collect();
    let met: Vec<bool> = (nearest.iter())
        .map(|gap| gap.is_some_and(|(wall, ..)| wall <= PROBE_MM))
        .collect();
    // A side the hole runs into has no gap of its own: it leans as the gap does
    // where the next side leaves it (review run 1741).
    let steeper = |a: usize, b: usize| lean(if met[a] { b } else { a }, a) > lean(b, b) + ROUNDING;
    let mut first = 0;
    for ring in &shape.outline {
        let count = ring.len();
        // Out from each side the hole runs into, both ways round.
        for (contact, turn) in (0..count).flat_map(|at| [(at, 1), (at, count - 1)]) {
            if !met[first + contact] {
                continue;
            }
            let place = |step: usize| first + (contact + step * turn) % count;
            // The curve that rounds the corner there: the first one on the way
            // that a side runs smoothly into. Past a sharp turn it is a leg.
            let mut corner = shape.curves[place(0)];
            for step in 1..count {
                let [back, side, on] = [step - 1, step, step + 1].map(place);
                if met[side] || !carries_on(back, side) || wall(side) <= wall(back) {
                    break;
                }
                let curve = shape.curves[side];
                if curve != shape.curves[back]
                    && turn_cos(back, side) >= turn_cos(side, on) - ROUNDING
                {
                    corner = corner.or(curve);
                }
                // Along that curve the gap opens ever slower, up to its end. The
                // wall is there, on the side that runs on from it, as at a sharp
                // corner (review runs 1736 and 1737). Out of a round opening
                // the gap opens ever faster.
                let rounds =
                    curve.is_some() && curve == corner && carries_on(side, on) && steeper(side, on);
                let most = if steeper(back, side) {
                    CARRIES_ON
                } else {
                    LEAN
                };
                if rounds || lean(side, side) > most {
                    apart[side] = false;
                }
            }
        }
        first += count;
    }
    (sides.into_iter().zip(apart))
        .filter(|(_, apart)| *apart)
        .flat_map(|(walls, _)| walls)
        .collect()
}

pub(super) fn first_standing(
    material: &impl Fn([f64; 3]) -> bool,
    mut gaps: Vec<Gap>,
) -> Option<Gap> {
    gaps.sort_by(|a, b| a.0.total_cmp(&b.0));
    gaps.into_iter().find(|gap| stands(material, gap))
}

/// The corners of `outline`, and the middles of its edges between the corners
/// of the shapes near them, which can open the wall at its thinnest place.
fn rim(outline: &Rings, near: &[&Shape<'_>], reach: f64) -> Vec<Point> {
    let mut points: Vec<Point> = outline.iter().flatten().copied().collect();
    if near.is_empty() {
        return points;
    }
    for (start, end) in edges(outline) {
        let along = sub2(end, start);
        let mut breaks: Vec<f64> = (near.iter())
            .flat_map(|shape| shape.outline.iter().flatten())
            .filter(|corner| {
                let foot = sub2(**corner, nearest(**corner, start, end));
                foot[0].hypot(foot[1]) <= reach
            })
            .map(|corner| dot2(sub2(*corner, start), along) / dot2(along, along))
            .filter(|t| (0.0..=1.0).contains(t))
            .chain([0.0, 1.0])
            .collect();
        breaks.sort_by(f64::total_cmp);
        points.extend(breaks.windows(2).map(|pair| {
            let t = (pair[0] + pair[1]) / 2.0;
            [start[0] + t * along[0], start[1] + t * along[1]]
        }));
    }
    points
}

/// The gaps between two recesses that are thinner than `least`.
#[derive(Default)]
struct Between {
    /// Where one lies over the other.
    over: Option<Gap>,
    /// Where they are aside of each other, from the first to the second.
    aside: Vec<Gap>,
    /// Those met straight out of a side of either, by the sides.
    met: Vec<(Ends, Gap)>,
}

/// The gaps between `a` and `b`. Two that meet are one shape and have none.
fn between(a: &Shape<'_>, b: &Shape<'_>, others: &[&Shape<'_>], least: f64) -> Between {
    let lift = apart(a.z, b.z);
    let faces = facing(a.z, b.z);
    let mut found = Between::default();
    let mut shared = boolean(&a.outline, &b.outline, false);
    let overlaps = area(&shared) > PROBE_MM * PROBE_MM;
    if overlaps {
        if lift <= PROBE_MM {
            return found;
        }
        let low = [faces[0].min(faces[1]), faces[0].max(faces[1])];
        for other in others {
            if other.z[0].max(low[0]) < other.z[1].min(low[1]) - PROBE_MM {
                shared = boolean(&shared, &other.outline, true);
            }
        }
        found.over = (shared.into_iter())
            .map(|ring| vec![ring])
            .max_by(|a, b| area(a).total_cmp(&area(b)))
            .filter(|ring| area(ring) > PROBE_MM * PROBE_MM)
            .map(|ring| {
                let [min, max] = bounds(&ring);
                (lift, at(min, low[0]), at(max, low[1]))
            });
    }
    let heights: Vec<[f64; 2]> = if lift > 0.0 {
        vec![faces]
    } else {
        levels([a.z[0].max(b.z[0]), a.z[1].min(b.z[1])], others)
            .into_iter()
            .map(|z| [z, z])
            .collect()
    };
    for (one, two, turned) in [(a, b, false), (b, a, true)] {
        for p in rim(&one.outline, others, least) {
            for (start, end) in edges(&two.outline) {
                let q = nearest(p, start, end);
                let aside = sub2(q, p);
                let aside = aside[0].hypot(aside[1]);
                let wall = aside.hypot(lift);
                if wall <= PROBE_MM {
                    return Between::default();
                }
                if wall < least - CONTACT_FIT_MM && !(overlaps && aside <= PROBE_MM) {
                    let [p, q] = if turned { [q, p] } else { [p, q] };
                    let gaps = heights.iter().map(|z| (wall, at(p, z[0]), at(q, z[1])));
                    found.aside.extend(gaps);
                }
            }
        }
    }
    found
}

/// A hole on the finished part.
pub(super) struct Bore {
    pub entry: [f64; 3],
    pub inward: [f64; 3],
    pub radius: f64,
    pub depth: f64,
}

impl Bore {
    pub fn new(part: &Part, hole: &Hole, (entry, inward): ([f64; 3], [f64; 3])) -> Self {
        let inward = scale(inward, 1.0 / length(inward));
        let world = crate::frame::apply(&part.rotation, inward);
        let span = part.reach(world) - dot(part.to_world(entry), world);
        Self {
            entry,
            inward,
            radius: hole.diameter_mm / 2.0,
            depth: hole.depth_mm.min(span),
        }
    }

    pub fn end(&self) -> [f64; 3] {
        add(self.entry, scale(self.inward, self.depth))
    }

    pub fn prism(&self) -> Prism {
        let axis = if self.inward[0].abs() < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let across = cross(self.inward, axis);
        let u = scale(across, 1.0 / length(across));
        let rim = (0..2 * RIM_LINES).map(|line| {
            let angle = std::f64::consts::PI * f64::from(line) / f64::from(RIM_LINES);
            [self.radius * angle.cos(), self.radius * angle.sin()]
        });
        Prism {
            origin: self.entry,
            axes: [u, cross(self.inward, u), self.inward],
            height: self.depth,
            section: vec![rim.collect()],
        }
    }

    /// Whether any part of the wall to `shape` can be thinner than `least`.
    fn near(&self, shape: &Shape<'_>, least: f64) -> bool {
        let (entry, end) = (self.entry, self.end());
        let around: [Point; 2] = [
            std::array::from_fn(|i| entry[i].min(end[i]) - self.radius),
            std::array::from_fn(|i| entry[i].max(end[i]) + self.radius),
        ];
        boxes_apart(around, bounds(&shape.outline)) < least
    }

    /// The walls to `shape`, each with whether it lies past the hole's end.
    /// Where the two meet they are one shape, and only what stands closed
    /// between the hole and another side of the recess is a wall.
    fn walls(
        &self,
        shape: &Shape<'_>,
        others: &[&Shape<'_>],
        material: &impl Fn([f64; 3]) -> bool,
    ) -> Vec<(Gap, bool)> {
        let (sides, inside) = if self.inward[2].abs() > 0.5 {
            self.walls_along(shape, others)
        } else {
            self.walls_across(shape)
        };
        let mut all = sides.iter().flatten().chain(&inside);
        if all.all(|((wall, ..), _)| *wall > PROBE_MM) {
            return sides.into_iter().flatten().chain(inside).collect();
        }
        let mut walls = past_contact(shape, sides);
        walls.retain(|(gap, _)| closed(material, gap));
        walls
    }

    /// Of a hole along z, which is a prism as the recess is: to each side of
    /// the recess, and to its floor when the hole is over it.
    fn walls_along(&self, shape: &Shape<'_>, others: &[&Shape<'_>]) -> (ToEdges, Vec<(Gap, bool)>) {
        let centre = [self.entry[0], self.entry[1]];
        let ends = [self.entry[2], self.end()[2]];
        let z = [ends[0].min(ends[1]), ends[0].max(ends[1])];
        let lift = apart(z, shape.z);
        let heights: Vec<[f64; 2]> = if lift > 0.0 {
            vec![facing(z, shape.z)]
        } else {
            levels([z[0].max(shape.z[0]), z[1].min(shape.z[1])], others)
                .into_iter()
                .map(|z| [z, z])
                .collect()
        };
        let wall_to = |q: Point| {
            let away = sub2(q, centre);
            let distance = away[0].hypot(away[1]);
            let wall = (distance - self.radius).max(0.0).hypot(lift);
            let share = (self.radius / distance.max(ROUNDING)).min(1.0);
            let p = [centre[0] + away[0] * share, centre[1] + away[1] * share];
            (heights.iter())
                .map(|z| ((wall, at(p, z[0]), at(q, z[1])), lift > PROBE_MM))
                .collect::<Vec<_>>()
        };
        let sides = edges(&shape.outline)
            .map(|(start, end)| wall_to(nearest(centre, start, end)))
            .collect();
        let inside = contains(&shape.outline, centre).then_some(centre);
        (sides, inside.into_iter().flat_map(wall_to).collect())
    }

    fn walls_across(&self, shape: &Shape<'_>) -> (ToEdges, Vec<(Gap, bool)>) {
        let middle = add(self.entry, scale(self.inward, self.depth / 2.0));
        let sides = self.walls_across_to(&shape.outline, shape.z, -ROUNDING);
        let inside = contains(&shape.outline, [middle[0], middle[1]])
            .then(|| self.wall_across(shape.z, [self.depth / 2.0, 0.0]));
        (sides, inside.into_iter().collect())
    }

    /// Of a hole across z to the place `a` along it and `b` beside its axis,
    /// at the nearest of the heights `z`.
    fn wall_across(&self, z: [f64; 2], [a, b]: Point) -> (Gap, bool) {
        let along = [self.inward[0], self.inward[1]];
        let side = [-along[1], along[0]];
        let height = self.entry[2];
        let level = height.clamp(z[0], z[1]);
        let place = |a: f64, b: f64| -> Point {
            std::array::from_fn(|i| self.entry[i] + a * along[i] + b * side[i])
        };
        let radial = b.hypot(level - height);
        let ahead = (a - self.depth).max(0.0);
        let wall = (radial - self.radius).max(0.0).hypot(ahead);
        let share = (self.radius / radial.max(ROUNDING)).min(1.0);
        let from = at(
            place(a.min(self.depth), b * share),
            height + (level - height) * share,
        );
        ((wall, from, at(place(a, b), level)), ahead > PROBE_MM)
    }

    /// Of a hole across z to each side of `outline` over the heights `z`, `from`
    /// a depth of the hole on: it is nearest at a corner, beside the hole's
    /// axis, where it comes past the hole's rim or end, or square to the rim of
    /// the end.
    fn walls_across_to(&self, outline: &Rings, z: [f64; 2], from: f64) -> ToEdges {
        let along = [self.inward[0], self.inward[1]];
        let side = [-along[1], along[0]];
        let entry = [self.entry[0], self.entry[1]];
        let off = self.entry[2].clamp(z[0], z[1]) - self.entry[2];
        let rim = (self.radius * self.radius - off * off).max(0.0).sqrt();
        edges(outline)
            .map(|(start, end)| {
                let [p, q] = [start, end]
                    .map(|point| sub2(point, entry))
                    .map(|from| [dot2(from, along), dot2(from, side)]);
                let step = sub2(q, p);
                let crossing = |axis: usize, value: f64| (value - p[axis]) / step[axis];
                let foot = |b: f64| dot2(sub2([self.depth, b], p), step) / dot2(step, step);
                [
                    0.0,
                    1.0,
                    crossing(0, 0.0),
                    crossing(0, self.depth),
                    crossing(1, 0.0),
                    crossing(1, rim),
                    crossing(1, -rim),
                    foot(rim),
                    foot(-rim),
                ]
                .into_iter()
                .filter(|t| (0.0..=1.0).contains(t))
                .map(|t| [p[0] + t * step[0], p[1] + t * step[1]])
                .filter(|place| place[0] >= from)
                .map(|place| self.wall_across(z, place))
                .collect()
            })
            .collect()
    }

    /// Whether `validate` reports the wall straight behind the hole, when it is
    /// blind, as thinner than `least`, and whether the hole runs into a recess
    /// before its end: `validate` then measures to the part's outer side alone,
    /// not to another recess.
    fn reported(&self, part: &Part, hole: &Hole, least: f64) -> (bool, bool) {
        if hole.through {
            return (false, false);
        }
        let depth = hole.depth_mm;
        part.behind_blind(
            self.entry,
            self.inward,
            self.radius,
            depth,
            depth + least + 1.0,
        )
        .map_or((false, false), |(material, crosses)| {
            (material - depth < least - CONTACT_FIT_MM, crosses)
        })
    }

    /// How thick the wall is to the line along z through `at` over the heights
    /// `z`; none where they meet.
    pub fn wall_to(&self, at: Point, z: [f64; 2]) -> f64 {
        let from = sub2(at, [self.entry[0], self.entry[1]]);
        if self.inward[2].abs() > 0.5 {
            let ends = [self.entry[2], self.end()[2]];
            let lift = apart([ends[0].min(ends[1]), ends[0].max(ends[1])], z);
            return (from[0].hypot(from[1]) - self.radius).max(0.0).hypot(lift);
        }
        let along = [self.inward[0], self.inward[1]];
        let side = [-along[1], along[0]];
        self.wall_across(z, [dot2(from, along), dot2(from, side)])
            .0
            .0
    }

    /// How far the hole is from a corner of the part's outline across z.
    pub fn off(&self, corner: Point) -> f64 {
        let ends = [self.entry, self.end()].map(|at| [at[0], at[1]]);
        point_segment_distance2(corner, ends[0], ends[1]) - self.radius
    }

    /// The walls past the end of the hole to the outline of the part, as to an
    /// inner corner aside of it, that are thinner than `least` where `validate`
    /// does not report one as thin straight behind the hole.
    pub fn past_end(
        &self,
        part: &Part,
        hole: &Hole,
        (outline, z): &(Rings, [f64; 2]),
        material: &impl Fn([f64; 3]) -> bool,
        least: f64,
    ) -> Vec<Gap> {
        if hole.through || self.inward[2].abs() > 0.5 {
            return Vec::new();
        }
        let sides = self.walls_across_to(outline, *z, self.depth + PROBE_MM);
        let mut walls: Vec<_> = sides.into_iter().flatten().collect();
        walls.retain(|((wall, ..), _)| *wall < least - CONTACT_FIT_MM);
        if walls.is_empty() {
            return Vec::new();
        }
        let (reported, _) = self.reported(part, hole, least);
        let mut walls = self.untold(walls, reported, least);
        walls.retain(|gap| stands(material, gap));
        walls
    }

    /// Of the walls to one thing, those thinner than `least` that the wall
    /// straight behind the hole, when it is `reported`, does not stand for: past
    /// the end of the hole only one thinner than what is left there counts.
    fn untold(&self, walls: Vec<(Gap, bool)>, reported: bool, least: f64) -> Vec<Gap> {
        let straight = (walls.iter())
            .filter(|((wall, from, to), past)| {
                *past && dot(sub(*to, *from), self.inward) > wall - PROBE_MM
            })
            .map(|((wall, ..), _)| *wall)
            .fold(least, f64::min);
        let told = if reported { straight } else { least };
        (walls.into_iter())
            .filter(|((wall, ..), past)| *wall < if *past { told } else { least } - CONTACT_FIT_MM)
            .map(|(gap, _)| gap)
            .collect()
    }
}

/// The recesses of `part` as they stand inside it.
fn shapes<'a>(recesses: &[Recess<'a>], body: &Rings, body_z: [f64; 2]) -> Vec<Shape<'a>> {
    (recesses.iter())
        .map(|recess| {
            let whole = vec![recess.outline.clone()];
            let outline = boolean(&whole, body, false);
            let curves = edges(&outline)
                .map(|(start, end)| {
                    let middle = std::array::from_fn(|i| (start[i] + end[i]) / 2.0);
                    (edges(&whole).zip(&recess.curves))
                        .find(|((a, b), _)| {
                            point_segment_distance2(middle, *a, *b) <= CONTACT_FIT_MM
                        })
                        .and_then(|(_, curve)| *curve)
                })
                .collect();
            Shape {
                name: recess.name,
                sides: recess.sides.left(&whole, &outline),
                outline,
                curves,
                z: [recess.z[0].max(body_z[0]), recess.z[1].min(body_z[1])],
                down: recess.down,
            }
        })
        .filter(|shape| !shape.outline.is_empty() && shape.z[1] - shape.z[0] > PROBE_MM)
        .collect()
}

/// The outline of an extruded part across its z, and the heights it spans.
pub(super) fn body(part: &Part) -> Option<(Rings, [f64; 2])> {
    let ProgramPartBody::Extrusion { distance_mm, .. } = &part.body else {
        return None;
    };
    let corners = outline_corners(part).into_iter();
    let outline = vec![corners.map(|at| [at[0], at[1]]).collect::<Vec<Point>>()];
    let ends =
        [0.0, *distance_mm].map(|z| part.bounds_after(0, ([0.0, 0.0, z], [0.0, 0.0, z])).0[2]);
    Some((outline, [ends[0].min(ends[1]), ends[0].max(ends[1])]))
}

/// The walls thinner than `least` from the machining of `part` to its finished
/// edges, and the finishes a wall may be left at that is not told from the gap
/// beside the place the machining meets them.
fn to_finishes<'a>(
    part: &'a Part,
    shapes: &[Shape<'_>],
    material: &impl Fn([f64; 3]) -> bool,
    least: f64,
) -> (Vec<Finding>, BTreeSet<&'a str>) {
    let (mut found, mut unsure) = (Vec::new(), BTreeSet::new());
    let taken = finishes::taken(part);
    if taken.is_empty() {
        return (found, unsure);
    }
    let mut named: Vec<(&str, Vec<&Taken<'_>>)> = Vec::new();
    for edge in &taken {
        match named.iter_mut().find(|(name, _)| *name == edge.name) {
            Some((_, edges)) => edges.push(edge),
            None => named.push((edge.name, vec![edge])),
        }
    }
    let named: Vec<_> = (named.into_iter())
        .map(|(name, taken)| (name, Edges::of(&taken), taken))
        .collect();
    let holes = (part.finished_holes()).map(|(hole, placed)| {
        (
            hole.id.as_str(),
            Bore::new(part, hole, placed).prism(),
            None,
        )
    });
    let shapes = (shapes.iter()).map(|shape| (shape.name, shape.prism(), Some(shape)));
    for (name, machined, shape) in shapes.chain(holes) {
        for (finish, edges, taken) in &named {
            // Each with the number of the piece it is to.
            let mut gaps: Vec<(usize, Gap)> = Vec::new();
            let mut first = 0;
            for taken in taken {
                let walls = taken.walls(&machined, least);
                let thin = walls.thin.iter().map(|(_, gap)| *gap).collect();
                let told = first_standing(material, thin).map_or(f64::INFINITY, |(wall, ..)| wall);
                gaps.extend((walls.thin.into_iter()).map(|(piece, gap)| (first + piece, gap)));
                first += taken.pieces.len();
                // Under a wall that is told, or accepted, only a thinner one counts.
                if first_standing(material, walls.unsure)
                    .is_some_and(|(wall, ..)| wall < told - CONTACT_FIT_MM)
                {
                    unsure.insert(*finish);
                }
            }
            let walls = between_two::sorted(
                material,
                None,
                &gaps,
                |(piece, (_, from, to))| {
                    let side = match shape {
                        Some(shape) => shape.left_at(*from, sub(*to, *from))?,
                        None => ROUND,
                    };
                    Some([side, edges.edge(*piece)])
                },
                |(piece, (_, from, _))| {
                    let side = shape.map_or(Some(ROUND), |shape| shape.nearest_side(*from))?;
                    Some([side, edges.edge(*piece)])
                },
            );
            for Wall { ends, gap } in between_two::of_finish(walls, shape, edges, &gaps) {
                let edge = format!("{finish}.{}", edges.names[ends[1]]);
                let ends = match shape {
                    Some(shape) => format!("{} and {edge}", shape.side(ends[0])),
                    None => edge,
                };
                found.push(thin_between([name, finish], Some(&ends), gap, least));
            }
        }
    }
    (found, unsure)
}

/// The finished edges of `part` that a wall thinner than `least` may be left
/// at without `find` telling it. `given` is the part before `finishes::drawn`.
pub(super) fn unsure<'a>(
    part: &Part,
    given: &'a Part,
    recesses: &[Recess<'_>],
    material: &impl Fn([f64; 3]) -> bool,
    least: f64,
) -> BTreeSet<&'a str> {
    body(part).map_or_else(BTreeSet::new, |(outline, z)| {
        to_finishes(given, &shapes(recesses, &outline, z), material, least).1
    })
}

/// The walls thinner than `least` that the recesses of `part` leave, and those
/// its holes leave to recesses and finished edges. `given` is the part before
/// `finishes::drawn`.
pub(super) fn find(
    part: &Part,
    given: &Part,
    recesses: &[Recess<'_>],
    material: &impl Fn([f64; 3]) -> bool,
    least: f64,
    found: &mut Vec<Finding>,
) {
    let (Some((body, body_z)), Some(faces)) = (body(part), Faces::of(part)) else {
        return;
    };
    let shapes = shapes(recesses, &body, body_z);
    let around: Vec<[Point; 2]> = shapes.iter().map(|shape| bounds(&shape.outline)).collect();
    let near = |index: usize| {
        let around = &around;
        (0..shapes.len())
            .filter(move |other| *other != index)
            .filter(move |other| boxes_apart(around[index], around[*other]) < least)
    };
    found.extend(to_finishes(given, &shapes, material, least).0);
    // The gaps between each two recesses, from the first to the second.
    let mut pairs: BTreeMap<[usize; 2], Between> = BTreeMap::new();
    for (index, shape) in shapes.iter().enumerate() {
        for other in near(index).filter(|other| *other > index) {
            if apart(shape.z, shapes[other].z) >= least - CONTACT_FIT_MM {
                continue;
            }
            let others: Vec<&Shape<'_>> = (near(index).chain(near(other)))
                .filter(|third| *third != index && *third != other)
                .map(|third| &shapes[third])
                .collect();
            let gaps = between(shape, &shapes[other], &others, least);
            let pair = pairs.entry([index, other]).or_default();
            (pair.over, pair.aside) = (gaps.over, gaps.aside);
        }
        let others: Vec<(usize, &Shape<'_>)> =
            near(index).map(|other| (other, &shapes[other])).collect();
        let (faced, met) = outward(shape, &others, (&body, body_z), &faces, material, least);
        for ((other, [from, to]), (wall, start, end)) in met {
            let (pair, met) = if index < other {
                ([index, other], ([from, to], (wall, start, end)))
            } else {
                ([other, index], ([to, from], (wall, end, start)))
            };
            pairs.entry(pair).or_default().met.push(met);
        }
        for ((face, under), (wall, from, to)) in faced {
            let side = if under {
                WallSide::Under
            } else {
                WallSide::Beside
            };
            let stands = Stands::Face(side, faces.name(face));
            found.push(thin(stands, &[shape.name], wall, least, [from, to]));
        }
    }
    for (pair, Between { over, aside, met }) in pairs {
        let [a, b] = pair.map(|index| &shapes[index]);
        let over = over.map(|gap| {
            let above = usize::from(a.z[0] < b.z[0]);
            Wall {
                ends: [a.sides.ends[above], b.sides.ends[1 - above]],
                gap,
            }
        });
        let gaps: Vec<(Option<Ends>, Gap)> = (aside.into_iter().map(|gap| (None, gap)))
            .chain(met.into_iter().map(|(ends, gap)| (Some(ends), gap)))
            .collect();
        let walls = between_two::sorted(
            material,
            over,
            &gaps,
            |(ends, (_, from, to))| {
                ends.or_else(|| {
                    Some([
                        a.left_at(*from, sub(*to, *from))?,
                        b.left_at(*to, sub(*from, *to))?,
                    ])
                })
            },
            |(ends, (_, from, to))| {
                ends.or_else(|| Some([a.nearest_side(*from)?, b.nearest_side(*to)?]))
            },
        );
        for Wall { ends, gap } in between_two::of_recesses(walls, [a, b], apart(a.z, b.z)) {
            let ends = format!("{} and {}", a.side(ends[0]), b.side(ends[1]));
            found.push(thin_between([a.name, b.name], Some(&ends), gap, least));
        }
    }
    for (hole, placed) in part.finished_holes() {
        let bore = Bore::new(part, hole, placed);
        let close: Vec<&Shape<'_>> = (shapes.iter())
            .filter(|shape| bore.near(shape, least))
            .collect();
        if close.is_empty() {
            continue;
        }
        let (reported, crosses) = bore.reported(part, hole, least);
        for shape in &close {
            let others: Vec<&Shape<'_>> = (close.iter())
                .filter(|other| !std::ptr::eq(**other, *shape))
                .copied()
                .collect();
            let walls = bore.walls(shape, &others, material);
            let gaps = bore.untold(walls, reported && !crosses, least);
            let walls = between_two::sorted(
                material,
                None,
                &gaps,
                |(_, from, to)| Some([ROUND, shape.left_at(*to, sub(*from, *to))?]),
                |(.., to)| Some([ROUND, shape.nearest_side(*to)?]),
            );
            for Wall { ends, gap } in between_two::of_bore(walls, &bore, shape) {
                let side = shape.side(ends[1]);
                found.push(thin_between(
                    [&hole.id, shape.name],
                    Some(&side),
                    gap,
                    least,
                ));
            }
        }
    }
}

/// The walls out of one recess: to the faces of the part, with whether it lies
/// under the recess, and to the sides of other recesses from its own.
type Outward = (BTreeMap<(usize, bool), Gap>, BTreeMap<(usize, Ends), Gap>);

/// The thinnest walls out of the sides, corners and ends of `shape`, one to
/// each thing met. A side is read at its ends and where a corner of the part
/// or of a recess stands before it, so nothing between can be thinner.
fn outward(
    shape: &Shape<'_>,
    others: &[(usize, &Shape<'_>)],
    (body, body_z): (&Rings, [f64; 2]),
    faces: &Faces,
    material: &impl Fn([f64; 3]) -> bool,
    least: f64,
) -> Outward {
    let mut to_recesses = BTreeMap::new();
    // To the faces: beside the recess, and under it.
    let mut outside = [BTreeMap::new(), BTreeMap::new()];
    let mut keep_outside = |gap: Gap| {
        let along = scale(sub(gap.2, gap.1), 1.0 / gap.0);
        if let Some(face) = faces.met(&gap) {
            let under = usize::from(dot(along, shape.down) > 0.9);
            keep(&mut outside[under], face, gap);
        }
    };
    let all: Vec<&Shape<'_>> = others.iter().map(|(_, other)| *other).collect();
    let heights = levels(shape.z, &all);
    let corners: Vec<Point> = (body.iter().chain(&shape.outline))
        .chain(all.iter().flat_map(|other| &other.outline))
        .flatten()
        .copied()
        .collect();
    for (edge, (start, end)) in edges(&shape.outline).enumerate() {
        let step = sub2(end, start);
        let size = step[0].hypot(step[1]);
        let along = [step[0] / size, step[1] / size];
        let out = [along[1], -along[0]];
        let inset = |point: Point| {
            if on_boundary(body, point, CONTACT_FIT_MM) {
                size * OPEN_END
            } else {
                PROBE_MM.min(size / 2.0)
            }
        };
        let (first, last) = (inset(start), size - inset(end));
        let places = (corners.iter())
            .map(|corner| sub2(*corner, start))
            .filter(|from| (PROBE_MM..=least + 1.0).contains(&dot2(*from, out)))
            .flat_map(|from| {
                let foot = dot2(from, along);
                [foot - PROBE_MM, foot + PROBE_MM]
            })
            .filter(|place| (first..=last).contains(place))
            .chain([first, size / 2.0, last]);
        for place in places {
            let foot = [start[0] + place * along[0], start[1] + place * along[1]];
            for z in &heights {
                let (from, out) = (at(foot, *z), at(out, 0.0));
                let wall = leaves(material, from, out, 0.0, least + 1.0);
                if wall <= PROBE_MM || wall >= least - CONTACT_FIT_MM {
                    continue;
                }
                let past = add(from, scale(out, wall + PROBE_MM));
                let met = others.iter().find(|(_, other)| {
                    (other.z[0]..=other.z[1]).contains(z)
                        && contains(&other.outline, [past[0], past[1]])
                });
                let to = add(from, scale(out, wall));
                // At a slant, material that runs out where the side ends, or
                // where two recesses meet, is an edge and no wall; `between`
                // measures recesses that do not meet.
                let faced = met.map_or(body, |(_, other)| &other.outline);
                let wedge = edges(faced)
                    .filter(|(a, b)| point_segment_distance2([to[0], to[1]], *a, *b) <= PROBE_MM)
                    .any(|(a, b)| {
                        let face = sub2(b, a);
                        let slant = cross2(face, along).abs() / face[0].hypot(face[1]);
                        slant > ROUNDING
                            && (met.is_some()
                                || [start, end].into_iter().any(|corner| {
                                    point_segment_distance2(corner, a, b) <= CONTACT_FIT_MM
                                }))
                    });
                if wedge {
                    continue;
                }
                let gap = (wall, from, to);
                if let Some((index, other)) = met {
                    let reached =
                        (other.left_at(to, scale(out, -1.0))).or_else(|| other.nearest_side(to));
                    if let Some(reached) = reached {
                        let ends = [shape.sides.edges[edge], reached];
                        keep(&mut to_recesses, (*index, ends), gap);
                    }
                } else if !contains(&shape.outline, [past[0], past[1]]) {
                    // The walls to another side of the recess are `between_sides`'.
                    keep_outside(gap);
                }
            }
        }
    }
    // A corner is nearest a slanted edge of the part askew of its own sides.
    let touched = |(a, b): &(Point, Point)| {
        (shape.outline.iter().flatten())
            .any(|corner| point_segment_distance2(*corner, *a, *b) <= CONTACT_FIT_MM)
    };
    let rims: Vec<(Point, Point)> = edges(body).filter(|edge| !touched(edge)).collect();
    for corner in shape.outline.iter().flatten() {
        if on_boundary(body, *corner, CONTACT_FIT_MM) {
            continue;
        }
        for (start, end) in &rims {
            let to = nearest(*corner, *start, *end);
            let wall = sub2(to, *corner);
            let wall = wall[0].hypot(wall[1]);
            if wall > PROBE_MM && wall < least - CONTACT_FIT_MM {
                (heights.iter())
                    .map(|z| (wall, at(*corner, *z), at(to, *z)))
                    .filter(|gap| stands(material, gap))
                    .for_each(&mut keep_outside);
            }
        }
    }
    for (end, face) in [(shape.z[0], body_z[0]), (shape.z[1], body_z[1])] {
        let wall = (face - end).abs();
        if wall <= PROBE_MM || wall >= least - CONTACT_FIT_MM {
            continue;
        }
        // Where another recess takes the material away, it is not this wall.
        let span = [end.min(face), end.max(face)];
        let left = (all.iter())
            .filter(|other| other.z[0].max(span[0]) < other.z[1].min(span[1]) - PROBE_MM)
            .fold(shape.outline.clone(), |left, other| {
                boolean(&left, &other.outline, true)
            });
        if area(&left) > PROBE_MM * PROBE_MM {
            let [min, max] = bounds(&left);
            let under = usize::from((face - end).signum() * shape.down[2] > 0.9);
            if let Some(met) = faces.met(&(wall, at(min, end), at(min, face))) {
                let gap = (wall, at(min, span[0]), at(max, span[1]));
                keep(&mut outside[under], met, gap);
            }
        }
    }
    let off = |corner: Point| {
        edges(&shape.outline)
            .map(|(start, end)| point_segment_distance2(corner, start, end))
            .fold(f64::INFINITY, f64::min)
    };
    let mut to_faces = BTreeMap::new();
    for (under, walls) in [false, true].into_iter().zip(outside) {
        let own = faces.own_walls(walls, off).into_iter();
        to_faces.extend(own.map(|(face, gap)| ((face, under), gap)));
    }
    (to_faces, to_recesses)
}
