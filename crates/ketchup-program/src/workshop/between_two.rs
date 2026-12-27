//! The walls between two operations, each by the side of either it stands
//! between. A pocket between the legs of a cut leaves two; told as one, the
//! thinnest stood for the other, and accepting it hid that (review run 1807).

use super::PROBE_MM;
use super::faces_met::{ONE_WALL, flat, of_their_own, rounds};
use super::finishes::{Piece, Taken};
use super::walls::{Bore, Gap, Shape, stands};
use crate::contact::polygon::{contains, edges};
use crate::frame::closest_points;
use ketchup_geometry::linalg::{dot, dot2, length, point_segment_distance2, scale, sub, sub2};
use ketchup_model::tolerance::{CONTACT_FIT_MM, ROUNDING};

type Point = [f64; 2];

/// The side of each of the two operations a wall stands between, by its number
/// there; a hole is round and has only `ROUND`.
pub(super) type Ends = [usize; 2];
pub(super) const ROUND: usize = 0;
/// The number of an edge that is no side of the recess: the part ends there.
const NO_SIDE: usize = usize::MAX;

/// The sides of a recess as it stands in the part.
#[derive(Clone)]
pub(super) struct Sides {
    pub names: Vec<String>,
    /// The side each edge of its outline across z is a piece of.
    pub edges: Vec<usize>,
    /// Those at its lower and its upper end along z.
    pub ends: [usize; 2],
}

impl Sides {
    /// The same for the `outline` left inside the part of the `whole` one.
    pub fn left(&self, whole: &[Vec<Point>], outline: &[Vec<Point>]) -> Self {
        let edges = edges(&outline.to_vec())
            .map(|(start, end)| {
                let middle = std::array::from_fn(|i| (start[i] + end[i]) / 2.0);
                (edges(&whole.to_vec()).zip(&self.edges))
                    .find(|((a, b), _)| point_segment_distance2(middle, *a, *b) <= CONTACT_FIT_MM)
                    .map_or(NO_SIDE, |(_, side)| *side)
            })
            .collect();
        Self {
            edges,
            ..self.clone()
        }
    }
}

/// A wall between two operations at its thinnest place.
pub(super) struct Wall {
    pub ends: Ends,
    pub gap: Gap,
}

impl Wall {
    fn along(&self) -> [f64; 3] {
        let (wall, from, to) = self.gap;
        scale(sub(to, from), 1.0 / wall)
    }
}

impl Shape<'_> {
    /// The sides of the outline, each with its edge.
    fn sided(&self) -> impl Iterator<Item = (usize, (Point, Point))> + '_ {
        (self.sides.edges.iter().copied())
            .zip(edges(&self.outline))
            .filter(|(side, _)| *side != NO_SIDE)
    }

    /// The side a wall leaves from at `at` along `by`: at a corner the one
    /// squarest to it. None when it only runs along the shape.
    pub fn left_at(&self, at: [f64; 3], by: [f64; 3]) -> Option<usize> {
        let flat = by[0].hypot(by[1]);
        if flat <= PROBE_MM {
            return Some(self.sides.ends[usize::from(by[2] > 0.0)]);
        }
        self.sided()
            .filter(|(_, (a, b))| point_segment_distance2([at[0], at[1]], *a, *b) <= PROBE_MM)
            .map(|(side, (a, b))| {
                let along = sub2(b, a);
                let out = dot2([along[1], -along[0]], [by[0], by[1]]);
                (side, out / along[0].hypot(along[1]) / flat)
            })
            .filter(|(_, square)| *square > ROUNDING)
            .reduce(|best, side| {
                // Of two as square the first one.
                let ahead = side.1 - best.1;
                if ahead > ROUNDING || side.0 < best.0 && ahead > -ROUNDING {
                    side
                } else {
                    best
                }
            })
            .map(|(side, _)| side)
    }

    /// The side nearest `at`, whichever way a wall leaves there.
    pub fn nearest_side(&self, at: [f64; 3]) -> Option<usize> {
        let off =
            |(_, (a, b)): &(usize, (Point, Point))| point_segment_distance2([at[0], at[1]], *a, *b);
        self.sided()
            .min_by(|a, b| off(a).total_cmp(&off(b)))
            .map(|(side, _)| side)
    }

    /// The sides that `side` runs into, each with the corner between them.
    fn joints(&self, side: usize) -> Vec<(usize, Point)> {
        let mut joints = Vec::new();
        let mut first = 0;
        for ring in &self.outline {
            let count = ring.len();
            for index in 0..count {
                let next = (index + 1) % count;
                let ends = [index, next].map(|at| self.sides.edges[first + at]);
                if ends.contains(&NO_SIDE) || ends[0] == ends[1] || !ends.contains(&side) {
                    continue;
                }
                let other = if ends[0] == side { ends[1] } else { ends[0] };
                joints.push((other, ring[next]));
            }
            first += count;
        }
        joints
    }

    fn is_end(&self, side: usize) -> bool {
        self.sides.ends.contains(&side)
    }

    /// The directions the pieces of `side` run in.
    fn runs(&self, side: usize) -> Vec<[f64; 3]> {
        (self.sided().filter(|(of, _)| *of == side))
            .map(|(_, (start, end))| flat(sub2(end, start)))
            .collect()
    }

    /// How far `corner` is from the shape across z.
    fn off(&self, corner: Point) -> f64 {
        if contains(&self.outline, corner) {
            return 0.0;
        }
        edges(&self.outline)
            .map(|(a, b)| point_segment_distance2(corner, a, b))
            .fold(f64::INFINITY, f64::min)
    }

    /// Whether `side` comes within `reach` of the line across z from `start` to
    /// `end`.
    fn passes(&self, side: usize, (start, end): (Point, Point), reach: f64) -> bool {
        (self.sided().filter(|(of, _)| *of == side)).any(|(_, (a, b))| {
            let (p, q) = closest_points(flat(a), flat(b), flat(start), flat(end));
            length(sub(q, p)) <= reach
        })
    }
}

/// The thinnest wall between each two sides that stands, the thinnest one
/// first, after `over`, the one between an end of each.
fn thinnest(
    material: &impl Fn([f64; 3]) -> bool,
    over: Option<Wall>,
    mut gaps: Vec<(Ends, Gap)>,
) -> Vec<Wall> {
    gaps.sort_by(|(a, x), (b, y)| x.0.total_cmp(&y.0).then(a.cmp(b)));
    let mut kept: Vec<Wall> = over.into_iter().collect();
    for (ends, gap) in gaps {
        if kept.iter().all(|wall| wall.ends != ends) && stands(material, &gap) {
            kept.push(Wall { ends, gap });
        }
    }
    kept
}

/// A gap as it was read, with what is known of where.
pub(super) trait Read {
    fn gap(&self) -> Gap;
}

impl Read for Gap {
    fn gap(&self) -> Gap {
        *self
    }
}

impl<T> Read for (T, Gap) {
    fn gap(&self) -> Gap {
        self.1
    }
}

/// The walls in `gaps` by their `ends`; where those of no gap are certain, the
/// thinnest one by the sides `near` it.
pub(super) fn sorted<T: Read>(
    material: &impl Fn([f64; 3]) -> bool,
    over: Option<Wall>,
    gaps: &[T],
    ends: impl Fn(&T) -> Option<Ends>,
    near: impl Fn(&T) -> Option<Ends>,
) -> Vec<Wall> {
    let by = |ends: &dyn Fn(&T) -> Option<Ends>| -> Vec<(Ends, Gap)> {
        (gaps.iter())
            .filter_map(|read| Some((ends(read)?, read.gap())))
            .collect()
    };
    let walls = thinnest(material, over, by(&ends));
    if !walls.is_empty() {
        return walls;
    }
    let mut walls = thinnest(material, None, by(&near));
    walls.truncate(1);
    walls
}

/// Of `walls` those that are walls of their own, as with the walls to the faces
/// (`Faces::own_walls`): not one that `carries_on` another in about its
/// direction. Round the corner between a side and an end (`turns`) the
/// direction changes along one wall. `runs` are the directions of the sides.
fn own_walls(
    walls: Vec<Wall>,
    runs: impl Fn(Ends) -> [Vec<[f64; 3]>; 2],
    turns: impl Fn(&Wall, &Wall) -> bool,
    carries_on: impl Fn(&Wall, &Wall) -> bool,
) -> Vec<Wall> {
    let read: Vec<(f64, bool)> = (walls.iter())
        .map(|wall| (wall.gap.0, rounds(wall.along(), &runs(wall.ends))))
        .collect();
    let own = of_their_own(
        &read,
        |a, b| {
            let [a, b] = [a, b].map(|index| &walls[index]);
            turns(a, b) || dot(a.along(), b.along()) > ONE_WALL
        },
        |wall, other| carries_on(&walls[wall], &walls[other]),
    );
    (walls.into_iter().zip(own))
        .filter(|(_, own)| *own)
        .map(|(wall, _)| wall)
        .collect()
}

/// The sides a wall as thick as `wall` gets to from `side` without growing
/// thinner: itself, and those past a corner where no more is left.
fn ways(side: usize, joints: Vec<(usize, f64)>) -> Vec<(usize, Option<f64>)> {
    std::iter::once((side, None))
        .chain(joints.into_iter().map(|(other, off)| (other, Some(off))))
        .collect()
}

/// Whether `wall` is no thinner than at the corners, one of each operation at
/// most, that lead to the ends `to` accepts.
fn leads(wall: &Wall, [a, b]: [Vec<(usize, Option<f64>)>; 2], to: impl Fn(Ends) -> bool) -> bool {
    a.iter().any(|(a, off_a)| {
        b.iter().any(|(b, off_b)| {
            let off = match (off_a, off_b) {
                (Some(a), Some(b)) => a.min(*b),
                (off, None) | (None, off) => off.unwrap_or(0.0),
            };
            wall.gap.0 >= off - CONTACT_FIT_MM && to([*a, *b])
        })
    })
}

/// The walls of their own between the recesses `a` and `b`, `lift` apart along z.
pub(super) fn of_recesses(walls: Vec<Wall>, [a, b]: [&Shape<'_>; 2], lift: f64) -> Vec<Wall> {
    let past = |shape: &Shape<'_>, other: &Shape<'_>, side: usize| {
        let joints = (shape.joints(side).into_iter())
            .map(|(next, corner)| (next, other.off(corner).hypot(lift)))
            .collect();
        ways(side, joints)
    };
    let over = |wall: &Wall| a.is_end(wall.ends[0]) && b.is_end(wall.ends[1]);
    let cross = |[s, t]: Ends| {
        (a.sided().filter(|(side, _)| *side == s)).any(|(_, edge)| b.passes(t, edge, PROBE_MM))
    };
    own_walls(
        walls,
        |[s, t]| [a.runs(s), b.runs(t)],
        |_, first| over(first),
        |wall, other| {
            let ways = [past(a, b, wall.ends[0]), past(b, a, wall.ends[1])];
            leads(wall, ways, |ends| {
                if over(other) {
                    cross(ends)
                } else {
                    ends == other.ends
                }
            })
        },
    )
}

/// The walls of their own between a hole and the recess `shape`.
pub(super) fn of_bore(walls: Vec<Wall>, bore: &Bore, shape: &Shape<'_>) -> Vec<Wall> {
    let over = |wall: &Wall| shape.is_end(wall.ends[1]);
    let line = [bore.entry, bore.end()].map(|at| [at[0], at[1]]);
    own_walls(
        walls,
        |[_, side]| [Vec::new(), shape.runs(side)],
        |_, first| over(first),
        |wall, other| {
            let joints = (shape.joints(wall.ends[1]).into_iter())
                .map(|(next, corner)| (next, bore.wall_to(corner, shape.z)))
                .collect();
            let ways = [vec![(ROUND, None)], ways(wall.ends[1], joints)];
            leads(wall, ways, |ends| {
                if over(other) {
                    shape.passes(ends[1], (line[0], line[1]), bore.radius)
                } else {
                    ends == other.ends
                }
            })
        },
    )
}

/// The edges of one chamfer or fillet, each by its name, and where they join.
pub(super) struct Edges<'a> {
    pub names: Vec<&'a str>,
    /// The pieces of all of them, each with the number of its edge.
    pieces: Vec<(usize, &'a Piece)>,
    /// Two pieces of different edges, and whether they join at the far end of each.
    joints: Vec<[(usize, bool); 2]>,
}

impl<'a> Edges<'a> {
    pub fn of(finish: &[&'a Taken<'_>]) -> Self {
        let mut names: Vec<&str> = Vec::new();
        let mut pieces = Vec::new();
        for piece in finish.iter().flat_map(|taken| &taken.pieces) {
            let known = names.iter().position(|name| *name == piece.edge);
            let edge = known.unwrap_or_else(|| {
                names.push(&piece.edge);
                names.len() - 1
            });
            pieces.push((edge, piece));
        }
        let ends: Vec<(usize, bool)> = (0..pieces.len())
            .flat_map(|index| [(index, false), (index, true)])
            .collect();
        let place = |(index, far): (usize, bool)| pieces[index].1.prism.end(far);
        let joints = (ends.iter().enumerate())
            .flat_map(|(at, a)| ends[at + 1..].iter().map(move |b| [*a, *b]))
            .filter(|[a, b]| pieces[a.0].0 != pieces[b.0].0)
            .filter(|[a, b]| length(sub(place(*a), place(*b))) <= CONTACT_FIT_MM)
            .collect();
        Self {
            names,
            pieces,
            joints,
        }
    }

    pub fn edge(&self, piece: usize) -> usize {
        self.pieces[piece].0
    }

    /// The directions the pieces of `edge` run in.
    fn runs(&self, edge: usize) -> Vec<[f64; 3]> {
        (self.pieces.iter().filter(|(of, _)| *of == edge))
            .map(|(_, piece)| piece.prism.axes[2])
            .collect()
    }

    /// The edges that `edge` runs into, each with how thick the wall is there.
    fn past(&self, edge: usize, gaps: &[(usize, Gap)]) -> Vec<(usize, f64)> {
        (self.joints.iter())
            .filter_map(|ends| {
                let [a, b] = ends.map(|(piece, _)| self.edge(piece));
                let other = if a == edge {
                    b
                } else if b == edge {
                    a
                } else {
                    return None;
                };
                let off = (gaps.iter())
                    .filter(|(piece, (.., to))| {
                        (ends.iter()).any(|(of, far)| {
                            of == piece && self.pieces[*of].1.prism.ends_at(*to, *far)
                        })
                    })
                    .map(|(_, (wall, ..))| *wall)
                    .fold(f64::INFINITY, f64::min);
                Some((other, off))
            })
            .collect()
    }
}

/// The walls of their own between machining, a recess when it has a `shape`, and
/// the `edges` of one finish, read as `gaps` to its pieces.
pub(super) fn of_finish(
    walls: Vec<Wall>,
    shape: Option<&Shape<'_>>,
    edges: &Edges<'_>,
    gaps: &[(usize, Gap)],
) -> Vec<Wall> {
    let is_end = |wall: &Wall| shape.is_some_and(|shape| shape.is_end(wall.ends[0]));
    let past = |side: usize, other: usize| {
        let Some(shape) = shape else {
            return ways(side, Vec::new());
        };
        let joints = (shape.joints(side).into_iter())
            .map(|(next, corner)| {
                let off = (gaps.iter())
                    .filter(|(_, (_, from, _))| {
                        let by = sub2([from[0], from[1]], corner);
                        by[0].hypot(by[1]) <= PROBE_MM
                    })
                    .map(|(_, (wall, ..))| *wall)
                    .fold(f64::INFINITY, f64::min);
                (next, off)
            })
            .collect();
        let mut ways = ways(side, joints);
        // An end of the recess runs into all of its sides.
        if other != side && (shape.is_end(side) || shape.is_end(other)) {
            ways.push((other, None));
        }
        ways
    };
    own_walls(
        walls,
        |[side, edge]| {
            let side = shape.map_or_else(Vec::new, |shape| shape.runs(side));
            [side, edges.runs(edge)]
        },
        |a, b| is_end(a) || is_end(b),
        |wall, other| {
            let ways = [
                past(wall.ends[0], other.ends[0]),
                ways(wall.ends[1], edges.past(wall.ends[1], gaps)),
            ];
            leads(wall, ways, |ends| ends == other.ends)
        },
    )
}
