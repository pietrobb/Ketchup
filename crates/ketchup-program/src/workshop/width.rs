//! The narrowest passage of a pocket or cut, measured on its outline. The
//! rectangle around a bent cut says nothing of it: an L of 6 mm grooves was as
//! wide as its whole reach (review run 1743). Nor do the sides drawn past the
//! part's edge: only those with material behind them hold a cutter (review runs
//! 1744 and 1745).
//!
//! The Shaper report's `narrowest_opening` (`ketchup-manufacturing`, which this
//! crate does not build on) measures straight across from side to side. It takes
//! every side as standing and a sharp corner as narrow, so it cannot tell what
//! cannot be made.

use super::PROBE_MM;
use ketchup_geometry::linalg::{cross2, dot2, point_segment_distance2, sub2};
use ketchup_model::tolerance::{CONTACT_FIT_MM, ROUNDING};
use std::collections::BTreeMap;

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
    /// Whether material is behind it.
    stands: bool,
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

/// The narrowest place found.
pub(super) struct Passage {
    pub width: f64,
    /// The two places it lies between.
    pub from: Point,
    pub to: Point,
    /// It is the end of a notch narrower than `width`, the widest cutter that
    /// still reaches it.
    pub end: bool,
}

impl Passage {
    /// The unit direction across it.
    pub fn along(&self) -> Point {
        unit(self.from, self.to)
    }

    pub fn middle(&self) -> Point {
        middle(self.from, self.to)
    }
}

/// The wall between two sides of the profile.
pub(super) struct Wall {
    /// The sides, the first one in the profile first.
    pub sides: [usize; 2],
    pub thinnest: Passage,
    /// How thick it was read, and the middle of it there.
    pub places: Vec<(f64, Point)>,
}

fn unit(from: Point, to: Point) -> Point {
    let step = sub2(to, from);
    let size = step[0].hypot(step[1]).max(ROUNDING);
    step.map(|value| value / size)
}

fn middle(from: Point, to: Point) -> Point {
    std::array::from_fn(|i| (from[i] + to[i]) / 2.0)
}

fn moved(from: Point, along: Point, by: f64) -> Point {
    [from[0] + along[0] * by, from[1] + along[1] * by]
}

pub(super) struct Outline {
    sides: Vec<Side>,
    /// How far to the left of a side its material is looked for.
    behind: f64,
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
                    stands: true,
                }
            })
            .filter(|side| side.length > ROUNDING)
            .collect();
        if turned {
            sides.reverse();
        }
        Self {
            sides,
            behind: -PROBE_MM,
        }
    }

    /// All that is outside the same outline.
    pub fn outside(mut self) -> Self {
        for side in &mut self.sides {
            side.start = side.at(1.0);
            side.along = side.along.map(|value| -value);
        }
        self.sides.reverse();
        self
    }

    /// The same outline as that of the material, not of what is removed: its
    /// passages are walls.
    pub fn of_material(mut self) -> Self {
        self.behind = PROBE_MM;
        self
    }

    /// The same outline with its sides parted where the material behind them
    /// begins and ends: at a face of the part's body, each a line of `body` by
    /// its normal and how far along it lies, or at another recess.
    pub fn standing(self, body: &[(Point, f64)], material: impl Fn(Point) -> bool) -> Self {
        let mut sides = Vec::new();
        for side in self.sides {
            let stands = |t: f64| material(moved(side.at(t), side.inner(), self.behind));
            let looks = if side.straight { PLACES } else { 1 };
            let mut ends: Vec<f64> = (0..=looks)
                .map(|place| f64::from(place) / f64::from(looks))
                .collect();
            for (normal, far) in body {
                let lean = dot2(side.along, *normal);
                if lean.abs() > ROUNDING {
                    let t = (far - dot2(side.start, *normal)) / lean / side.length;
                    ends.extend((0.0..=1.0).contains(&t).then_some(t));
                }
            }
            ends.sort_by(f64::total_cmp);
            let read: Vec<(f64, bool)> = (ends.windows(2))
                .map(|pair| (pair[0] + pair[1]) / 2.0)
                .map(|t| (t, stands(t)))
                .collect();
            let mut from = 0.0;
            let mut part = |to: f64, stands: bool| {
                let length = side.length * (to - from);
                if length > ROUNDING {
                    sides.push(Side {
                        start: side.at(from),
                        length,
                        stands,
                        ..side
                    });
                }
                from = to;
            };
            for (pair, edge) in read.windows(2).zip(&ends[1..]) {
                let ((mut low, before), (mut high, after)) = (pair[0], pair[1]);
                if before == after {
                    continue;
                }
                for _ in 0..HALVINGS {
                    let middle = (low + high) / 2.0;
                    if stands(middle) == before {
                        low = middle;
                    } else {
                        high = middle;
                    }
                }
                // Looked for a little behind the side, where a slanted edge of the
                // part ends elsewhere.
                let near = side.length * (high - edge).abs() <= 4.0 * PROBE_MM;
                part(if near { *edge } else { high }, before);
            }
            part(1.0, read.last().is_some_and(|(_, stands)| *stands));
        }
        Self {
            sides,
            behind: self.behind,
        }
    }

    fn next(&self, side: usize) -> usize {
        (side + 1) % self.sides.len()
    }

    fn before(&self, side: usize) -> usize {
        (side + self.sides.len() - 1) % self.sides.len()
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
            if !side.stands {
                continue;
            }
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
            let end = (!self.sides[self.next(index)].stands).then(|| side.at(1.0));
            for corner in std::iter::once(side.start).chain(end) {
                let aside = sub2(corner, from);
                let ahead = dot2(aside, inward);
                if ahead > ROUNDING {
                    take(dot2(aside, aside) / (2.0 * ahead), corner, index);
                }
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

    /// The widest disc that gets between `side` and the one it meets in a sharp
    /// corner, where the two are farthest apart: a wider one stays out of it.
    fn corner_mouth(&self, side: usize) -> Option<f64> {
        let ends = [
            (ROUNDING, self.before(side)),
            (1.0 - ROUNDING, self.next(side)),
        ];
        let (t, beyond, disc) = (ends.into_iter())
            .filter_map(|(t, beyond)| Some((t, beyond, self.on(side, t)?)))
            .max_by(|a, b| a.2.diameter.total_cmp(&b.2.diameter))?;
        // Led on by a smooth joint it widens there.
        let [this, next] = [side, beyond].map(|side| &self.sides[side]);
        let led_on = next.stands && cross2(this.along, next.along).abs() <= super::CORNER_SINE;
        (disc.facing && !led_on && self.wedge(side, t, &disc)).then_some(disc.diameter)
    }

    /// Whether `side` is the end of a notch, between two sides that face each
    /// other: a cutter wider than the notch may still reach it, if it is shallow.
    fn ends_notch(&self, side: usize) -> bool {
        let [before, after] = [self.before(side), self.next(side)].map(|at| &self.sides[at]);
        let along = self.sides[side].along;
        self.sides[side].straight
            && before.stands
            && after.stands
            && cross2(before.along, along) > super::CORNER_SINE
            && cross2(along, after.along) > super::CORNER_SINE
            && dot2(before.along, after.along) <= 1.0 - 2.0 * FACING * FACING
    }

    /// The discs at places all along the outline, those that reach the end of a
    /// notch by its side, and the diameter of the largest one.
    fn discs(&self) -> (Vec<Disc>, Vec<(f64, usize)>, f64) {
        let mut passing = Vec::new();
        let mut reaching = Vec::new();
        let mut widest = 0.0_f64;
        for (index, side) in self.sides.iter().enumerate() {
            if !side.stands {
                continue;
            }
            let places: Vec<f64> = if side.straight {
                (0..PLACES)
                    .map(|place| (f64::from(place) + 0.5) / f64::from(PLACES))
                    .collect()
            } else {
                vec![0.5]
            };
            let read: Vec<(f64, Option<Disc>)> =
                (places.iter()).map(|t| (*t, self.on(index, *t))).collect();
            let faces = |disc: Option<Disc>| disc.is_some_and(|disc| disc.facing);
            let mut keep = |t: f64, disc: Disc| {
                if disc.facing && !self.wedge(index, t, &disc) {
                    passing.push(disc);
                }
            };
            for (t, disc) in &read {
                disc.iter().for_each(|disc| keep(*t, *disc));
            }
            // Where a passage narrows up to its end, it is narrowest there.
            for pair in read.windows(2) {
                if faces(pair[0].1) == faces(pair[1].1) {
                    continue;
                }
                let (mut across, mut other) = if faces(pair[0].1) {
                    (pair[0], pair[1].0)
                } else {
                    (pair[1], pair[0].0)
                };
                for _ in 0..HALVINGS {
                    let middle = (across.0 + other) / 2.0;
                    let disc = self.on(index, middle);
                    if faces(disc) {
                        across = (middle, disc);
                    } else {
                        other = middle;
                    }
                }
                across.1.iter().for_each(|disc| keep(across.0, *disc));
            }
            if side.straight {
                reaching.extend(self.corner_mouth(index).map(|widest| (widest, index)));
            }
            // Nothing in its way: no limit to a disc there.
            let size = |disc: Option<Disc>| disc.map_or(f64::INFINITY, |disc| disc.diameter);
            let Some(best) =
                (0..read.len()).max_by(|a, b| size(read[*a].1).total_cmp(&size(read[*b].1)))
            else {
                continue;
            };
            let mut largest = size(read[best].1);
            if side.straight {
                let mut low = if best == 0 { 0.0 } else { read[best - 1].0 };
                let mut high = read.get(best + 1).map_or(1.0, |next| next.0);
                let size = |t: f64| size(self.on(index, t));
                for _ in 0..HALVINGS {
                    let third = (high - low) / 3.0;
                    if size(low + third) < size(high - third) {
                        low += third;
                    } else {
                        high -= third;
                    }
                }
                largest = largest.max(size((low + high) / 2.0));
            }
            widest = widest.max(largest);
            if self.ends_notch(index) {
                reaching.push((largest, index));
            }
        }
        for (disc, passes) in self.corner_discs() {
            widest = widest.max(disc.diameter);
            if passes && disc.facing {
                passing.push(disc);
            }
        }
        (passing, reaching, widest)
    }

    /// The corners of the material that stand into the cut, each between the
    /// directions square to its two sides. Where the material ends along a side,
    /// the second one leads on along that side, which is named too.
    fn standing_corners(&self) -> Vec<(Point, Point, Point, Option<usize>)> {
        let mut corners = Vec::new();
        for (index, side) in self.sides.iter().enumerate() {
            let before = &self.sides[self.before(index)];
            if side.stands && before.stands {
                if cross2(before.along, side.along) < -super::CORNER_SINE {
                    corners.push((side.start, before.inner(), side.inner(), None));
                }
            } else if side.stands {
                let back = [-side.along[0], -side.along[1]];
                corners.push((side.start, back, side.inner(), Some(index)));
            } else if before.stands {
                let ended = Some(self.before(index));
                corners.push((side.start, before.inner(), before.along, ended));
            }
        }
        corners
    }

    /// Whether `disc` lies in a gap of one wall, where another recess runs into
    /// this one: nothing of this one is behind it, so no cutter must pass it.
    fn in_gap(&self, disc: &Disc, ended: usize) -> bool {
        let sides = [ended, disc.side].map(|side| &self.sides[side]);
        let across = sub2(disc.to, disc.from);
        let size = across[0].hypot(across[1]);
        sides[0].segment == sides[1].segment
            || (sides.iter())
                .all(|side| cross2(side.along, across).abs() <= super::CORNER_SINE * size)
    }

    /// The discs at the corners that stand into the cut, each with whether it
    /// is square to what it touches next.
    fn corner_discs(&self) -> Vec<(Disc, bool)> {
        let standing = self.standing_corners();
        let mut discs = Vec::new();
        for (at, before, after, ended) in standing.iter().copied() {
            let sides = (self.sides.iter())
                .filter(|side| side.stands)
                .filter_map(|side| {
                    let t = dot2(sub2(at, side.start), side.along);
                    let into = side.inner();
                    ((0.0..=side.length).contains(&t)).then_some([-into[0], -into[1]])
                });
            let corners = (standing.iter()).filter_map(|(other, ..)| {
                let across = sub2(*other, at);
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
            discs.extend((square.chain(fan)).filter_map(|(u, passes)| {
                let disc = self.disc(at, u)?;
                let gap = ended.is_some_and(|side| self.in_gap(&disc, side));
                Some((disc, passes && !gap))
            }));
        }
        discs
    }

    /// The diameter of the largest disc in the outline.
    pub fn widest(&self) -> f64 {
        self.discs().2
    }

    /// The narrowest place straight across, between two sides that both stand.
    pub fn across(&self) -> Option<Passage> {
        Self::least(self.discs().0)
    }

    /// The side of the profile that is touched at `at` from the direction
    /// `towards`: at a corner the one squarest to it.
    fn touched(&self, at: Point, towards: Point) -> Option<usize> {
        let near = (self.sides.iter())
            .filter(|side| side.stands)
            .filter(|side| point_segment_distance2(at, side.start, side.at(1.0)) <= CONTACT_FIT_MM)
            .map(|side| (dot2(side.inner(), towards), side.segment));
        // Of two as square the first one in the profile.
        near.reduce(|best, side| {
            let first = side.1 < best.1;
            let ahead = side.0 - best.0;
            if ahead > ROUNDING || first && ahead > -ROUNDING {
                side
            } else {
                best
            }
        })
        .map(|(_, segment)| segment)
    }

    /// Straight across from the ends of each side to the one that faces it: a
    /// disc lies wholly in the outline, so it does not get to the end of a wall
    /// that narrows up to there.
    fn across_ends(&self) -> Vec<Disc> {
        let across = |index: usize, t: f64| {
            let (from, inward) = (self.sides[index].at(t), self.sides[index].inner());
            let (diameter, to, side) = (self.sides.iter().enumerate())
                .filter_map(|(other, side)| {
                    let closing = -dot2(inward, side.inner());
                    let off = dot2(sub2(from, side.start), side.inner());
                    let far = (closing > ROUNDING && off > ROUNDING).then(|| off / closing)?;
                    let foot = moved(from, inward, far);
                    let along = dot2(sub2(foot, side.start), side.along);
                    (-CONTACT_FIT_MM..=side.length + CONTACT_FIT_MM)
                        .contains(&along)
                        .then_some((far, foot, other))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))?;
            let met = &self.sides[side];
            let disc = Disc {
                diameter,
                from,
                to,
                side,
                square: 1.0,
                // The lean of a disc's line is half of that between the sides.
                facing: -dot2(inward, met.inner()) >= 2.0 * FACING * FACING - 1.0,
            };
            (met.stands && disc.facing && !self.wedge(index, t, &disc)).then_some(disc)
        };
        (0..self.sides.len())
            .filter(|index| self.sides[*index].stands)
            .flat_map(|index| [0.0, 1.0].map(|t| across(index, t)))
            .flatten()
            .collect()
    }

    /// The walls between two sides each that are somewhere thinner than `least`
    /// and `filled` with material there.
    pub fn walls(&self, least: f64, filled: impl Fn(Point, Point) -> bool) -> Vec<Wall> {
        let mut between: BTreeMap<[usize; 2], Vec<Disc>> = BTreeMap::new();
        for disc in self.discs().0.into_iter().chain(self.across_ends()) {
            if disc.diameter < least && !filled(disc.from, disc.to) {
                continue;
            }
            let along = unit(disc.from, disc.to);
            let from = self.touched(disc.from, along);
            let to = self.touched(disc.to, along.map(|value| -value));
            if let (Some(from), Some(to)) = (from, to) {
                let sides = [from.min(to), from.max(to)];
                between.entry(sides).or_default().push(disc);
            }
        }
        (between.into_iter())
            .filter_map(|(sides, discs)| {
                let places = (discs.iter())
                    .map(|disc| (disc.diameter, middle(disc.from, disc.to)))
                    .collect();
                let thinnest = Self::least(discs).filter(|found| found.width < least)?;
                Some(Wall {
                    sides,
                    thinnest,
                    places,
                })
            })
            .collect()
    }

    fn least(mut discs: Vec<Disc>) -> Option<Passage> {
        discs.sort_by(|a, b| a.diameter.total_cmp(&b.diameter));
        // Of like readings the one straight across: the chords of a curve read a
        // little off.
        let like = (discs.iter())
            .take_while(|disc| disc.diameter <= discs[0].diameter + CONTACT_FIT_MM / 2.0)
            .reduce(|best, disc| {
                if disc.square > best.square + ROUNDING {
                    disc
                } else {
                    best
                }
            });
        like.map(|disc| Passage {
            width: disc.diameter,
            from: disc.from,
            to: disc.to,
            end: false,
        })
    }

    /// The narrowest passage between two sides that both stand.
    pub fn narrowest(&self) -> Option<Passage> {
        let (discs, reaching, _) = self.discs();
        let across = Self::least(discs);
        let end = (reaching.into_iter())
            .filter(|(width, _)| width.is_finite())
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(width, side)| Passage {
                width,
                from: self.sides[side].start,
                to: self.sides[side].at(1.0),
                end: width > self.sides[side].length + CONTACT_FIT_MM,
            });
        match (across, end) {
            (Some(across), Some(end)) if end.width >= across.width - CONTACT_FIT_MM => Some(across),
            (across, end) => end.or(across),
        }
    }
}
