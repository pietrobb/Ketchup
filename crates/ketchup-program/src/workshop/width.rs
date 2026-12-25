//! The narrowest passage of a cut, measured on its outline. The rectangle around
//! a bent cut says nothing of it: an L of 6 mm grooves was as wide as its whole
//! reach (review run 1743).

use super::PROBE_MM;
use ketchup_geometry::linalg::{cross2, dot2, sub2};
use ketchup_model::tolerance::{CONTACT_FIT_MM, ROUNDING};

type Point = [f64; 2];

/// The cosine of how far the line across a passage may lean from square to its
/// sides: sides that close in on each other by more make a corner.
// not a tolerance: about 15 degrees, 30 between the sides.
const FACING: f64 = 0.966;
/// Places looked at along a straight side, and directions out of a corner that
/// stands into the cut.
// not a tolerance: a sampling count.
const PLACES: u32 = 32;
/// Halvings that find the place between two of those where the reading changes.
// not a tolerance: an iteration count.
const HALVINGS: u32 = 40;

/// A side of the outline, the removed area on its left.
struct Side {
    start: Point,
    along: Point,
    length: f64,
    /// The side of the cut's profile it is a piece of, and whether that is one
    /// straight line.
    segment: usize,
    straight: bool,
}

impl Side {
    fn inner(&self) -> Point {
        [-self.along[1], self.along[0]]
    }

    fn at(&self, t: f64) -> Point {
        moved(self.start, self.along, self.length * t)
    }
}

/// The largest disc in the cut that touches its outline at a place.
#[derive(Clone, Copy)]
struct Disc {
    diameter: f64,
    from: Point,
    /// Where it touches the outline next, and the side there.
    to: Point,
    side: usize,
    /// The cosine of how far the line across leans from square.
    square: f64,
    facing: bool,
}

/// The narrowest place found: its width and the two places it lies between.
pub(super) type Passage = (f64, Point, Point);

fn moved(from: Point, along: Point, by: f64) -> Point {
    [from[0] + along[0] * by, from[1] + along[1] * by]
}

pub(super) struct Outline {
    sides: Vec<Side>,
}

impl Outline {
    /// `segments` names for each side of `points` the side of the profile it is
    /// a piece of.
    pub fn new(points: &[Point], segments: &[usize]) -> Self {
        let count = points.len();
        let turned = (0..count)
            .map(|i| cross2(points[i], points[(i + 1) % count]))
            .sum::<f64>()
            < 0.0;
        let mut sides: Vec<Side> = (0..count)
            .map(|i| {
                let (a, b) = (points[i], points[(i + 1) % count]);
                let (start, end) = if turned { (b, a) } else { (a, b) };
                let step = sub2(end, start);
                let length = step[0].hypot(step[1]);
                Side {
                    start,
                    along: step.map(|value| value / length.max(ROUNDING)),
                    length,
                    segment: segments[i],
                    straight: segments.iter().filter(|s| **s == segments[i]).count() == 1,
                }
            })
            .filter(|side| side.length > ROUNDING)
            .collect();
        if turned {
            sides.reverse();
        }
        Self { sides }
    }

    /// The largest disc that touches the outline at `from` with its middle
    /// towards `inward`.
    fn disc(&self, from: Point, inward: Point) -> Option<Disc> {
        let mut best: Option<(f64, Point, usize)> = None;
        let mut take = |radius: f64, to: Point, side: usize| {
            if best.is_none_or(|(least, ..)| radius < least) {
                best = Some((radius, to, side));
            }
        };
        for (index, side) in self.sides.iter().enumerate() {
            let into = side.inner();
            let off = dot2(sub2(from, side.start), into);
            let closing = 1.0 - dot2(into, inward);
            if off > ROUNDING && closing > ROUNDING {
                let radius = off / closing;
                let foot = moved(moved(from, inward, radius), into, -radius);
                let t = dot2(sub2(foot, side.start), side.along);
                if (0.0..=side.length).contains(&t) {
                    take(radius, foot, index);
                }
            }
            let aside = sub2(side.start, from);
            let ahead = dot2(aside, inward);
            if ahead > ROUNDING {
                take(dot2(aside, aside) / (2.0 * ahead), side.start, index);
            }
        }
        best.map(|(radius, to, side)| {
            let across = sub2(to, from);
            let square = dot2(across, inward) / across[0].hypot(across[1]).max(ROUNDING);
            Disc {
                diameter: 2.0 * radius,
                from,
                to,
                side,
                square,
                facing: square >= FACING,
            }
        })
    }

    fn on(&self, side: usize, t: f64) -> Option<Disc> {
        self.disc(self.sides[side].at(t), self.sides[side].inner())
    }

    /// Whether the sides `a` and `b` stand on meet in a sharp corner towards
    /// which the disc at `t` only gets smaller: the wedge of that corner.
    fn wedge(&self, a: usize, t: f64, disc: &Disc) -> bool {
        let count = self.sides.len();
        let b = self.sides[disc.side].segment;
        let segment = self.sides[a].segment;
        [true, false].into_iter().any(|ahead| {
            let turn = if ahead { 1 } else { count - 1 };
            let mut last = a;
            while self.sides[(last + turn) % count].segment == segment {
                last = (last + turn) % count;
                if last == a {
                    return false;
                }
            }
            let next = (last + turn) % count;
            let (before, after) = if ahead { (last, next) } else { (next, last) };
            let [before, after] = [before, after].map(|side| self.sides[side].along);
            if self.sides[next].segment != b || cross2(before, after) <= super::CORNER_SINE {
                return false;
            }
            // A step towards it, over the pieces of a curve.
            let near = if a == last {
                let end = if ahead { 1.0 } else { 0.0 };
                self.on(a, t + (end - t) * 0.1)
            } else {
                self.on((a + turn) % count, 0.5)
            };
            near.is_none_or(|near| near.diameter < disc.diameter)
        })
    }

    /// The discs at places all along the outline, and the diameter of the
    /// largest one.
    fn discs(&self) -> (Vec<Disc>, f64) {
        let mut passing = Vec::new();
        let mut widest = 0.0_f64;
        for (index, side) in self.sides.iter().enumerate() {
            let places: Vec<f64> = if side.straight {
                (0..PLACES)
                    .map(|place| (f64::from(place) + 0.5) / f64::from(PLACES))
                    .collect()
            } else {
                vec![0.5]
            };
            let read: Vec<(f64, Disc)> = (places.iter())
                .filter_map(|t| Some((*t, self.on(index, *t)?)))
                .collect();
            let mut keep = |t: f64, disc: Disc| {
                if disc.facing && !self.wedge(index, t, &disc) {
                    passing.push(disc);
                }
            };
            for (t, disc) in &read {
                keep(*t, *disc);
            }
            // Where a passage narrows up to its end, it is narrowest there.
            for pair in read.windows(2) {
                if pair[0].1.facing == pair[1].1.facing {
                    continue;
                }
                let (mut across, mut other) = if pair[0].1.facing {
                    (pair[0], pair[1].0)
                } else {
                    (pair[1], pair[0].0)
                };
                for _ in 0..HALVINGS {
                    let middle = (across.0 + other) / 2.0;
                    match self.on(index, middle) {
                        Some(disc) if disc.facing => across = (middle, disc),
                        _ => other = middle,
                    }
                }
                keep(across.0, across.1);
            }
            let Some(best) =
                (0..read.len()).max_by(|a, b| read[*a].1.diameter.total_cmp(&read[*b].1.diameter))
            else {
                continue;
            };
            widest = widest.max(read[best].1.diameter);
            if side.straight {
                let mut low = if best == 0 { 0.0 } else { read[best - 1].0 };
                let mut high = read.get(best + 1).map_or(1.0, |next| next.0);
                let size = |t: f64| self.on(index, t).map_or(0.0, |disc| disc.diameter);
                for _ in 0..HALVINGS {
                    let third = (high - low) / 3.0;
                    if size(low + third) < size(high - third) {
                        low += third;
                    } else {
                        high -= third;
                    }
                }
                widest = widest.max(size((low + high) / 2.0));
            }
        }
        for (disc, passes) in self.corner_discs() {
            widest = widest.max(disc.diameter);
            if passes && disc.facing {
                passing.push(disc);
            }
        }
        (passing, widest)
    }

    /// The discs at the corners that stand into the cut, each with whether it
    /// is square to what it touches next.
    fn corner_discs(&self) -> Vec<(Disc, bool)> {
        let count = self.sides.len();
        let standing: Vec<usize> = (0..count)
            .filter(|i| {
                let before = &self.sides[(i + count - 1) % count];
                cross2(before.along, self.sides[*i].along) < -super::CORNER_SINE
            })
            .collect();
        let mut discs = Vec::new();
        for corner in &standing {
            let before = self.sides[(corner + count - 1) % count].inner();
            let after = self.sides[*corner].inner();
            let at = self.sides[*corner].start;
            let sides = (self.sides.iter()).filter_map(|side| {
                let t = dot2(sub2(at, side.start), side.along);
                let into = side.inner();
                ((0.0..=side.length).contains(&t)).then_some([-into[0], -into[1]])
            });
            let corners = (standing.iter()).filter_map(|other| {
                let across = sub2(self.sides[*other].start, at);
                let size = across[0].hypot(across[1]);
                (size > ROUNDING).then(|| across.map(|value| value / size))
            });
            let square = (sides.chain(corners))
                .filter(|u| cross2(before, *u) <= ROUNDING && cross2(*u, after) <= ROUNDING)
                .filter(|u| dot2(before, *u) + dot2(*u, after) > 0.0)
                .map(|u| (u, true));
            let fan = (0..=PLACES).filter_map(|place| {
                let t = f64::from(place) / f64::from(PLACES);
                let u: Point = std::array::from_fn(|i| before[i] * (1.0 - t) + after[i] * t);
                let size = u[0].hypot(u[1]);
                (size > ROUNDING).then(|| (u.map(|value| value / size), false))
            });
            discs.extend(
                (square.chain(fan)).filter_map(|(u, passes)| Some((self.disc(at, u)?, passes))),
            );
        }
        discs
    }

    /// The narrowest passage under `width` between two sides that both stand,
    /// and the diameter of the largest disc in the outline.
    pub fn narrowest(&self, width: f64, stands: impl Fn(Point) -> bool) -> (Option<Passage>, f64) {
        let (mut discs, widest) = self.discs();
        discs.retain(|disc| disc.diameter < width - CONTACT_FIT_MM);
        discs.sort_by(|a, b| a.diameter.total_cmp(&b.diameter));
        let mut found: Option<(f64, Disc)> = None;
        for disc in discs {
            // Of like readings the one straight across: the chords of a curve
            // read a little off.
            if found.is_some_and(|(least, _)| disc.diameter > least + CONTACT_FIT_MM / 2.0) {
                break;
            }
            if found.is_some_and(|(_, best)| disc.square <= best.square + ROUNDING) {
                continue;
            }
            let across = sub2(disc.to, disc.from);
            let size = across[0].hypot(across[1]).max(ROUNDING);
            let along = across.map(|value| value / size);
            if stands(moved(disc.from, along, -PROBE_MM)) && stands(moved(disc.to, along, PROBE_MM))
            {
                found = Some((found.map_or(disc.diameter, |(least, _)| least), disc));
            }
        }
        (
            found.map(|(_, disc)| (disc.diameter, disc.from, disc.to)),
            widest,
        )
    }
}
