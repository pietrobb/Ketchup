//! The wall between two holes drilled at an angle to each other, as a face bore
//! and an edge dowel are (review run 1728: 1 mm between them went unsaid).

use super::walls::{Bore, Gap, first_standing};
use super::{PROBE_MM, RIM_LINES};
use crate::frame::closest_points;
use ketchup_geometry::linalg::{add, dot, length, scale, sub};
use ketchup_model::tolerance::{CONTACT_FIT_MM, ROUNDING};

/// Places along a hole its wall is read at, for each `min_wall` of its depth,
/// and how near each other they come at most.
// not a tolerance: a sampling count and distance.
const SLICES: f64 = 8.0;
const LEAST_STEP_MM: f64 = 0.25;
/// Most steps from one hole to the other and back to where they are nearest.
// not a tolerance: an iteration limit.
const MAX_STEPS: u32 = 500;

impl Bore {
    /// The point of the hole nearest `point`.
    fn nearest(&self, point: [f64; 3]) -> [f64; 3] {
        let from = sub(point, self.entry);
        let along = dot(from, self.inward);
        let aside = sub(from, scale(self.inward, along));
        let share = (self.radius / length(aside).max(ROUNDING)).min(1.0);
        let down = scale(self.inward, along.max(0.0).min(self.depth));
        add(self.entry, add(down, scale(aside, share)))
    }

    fn gap(&self, from: [f64; 3]) -> Gap {
        let to = self.nearest(from);
        (length(sub(to, from)), from, to)
    }

    /// Places on the side of the hole between two depths, no more than `step`
    /// apart along it, each with the way out of the hole there. Of its circles
    /// only those whose centre is `kept`.
    fn rims(
        &self,
        [from, to]: [f64; 2],
        step: f64,
        kept: impl Fn([f64; 3]) -> bool,
    ) -> impl Iterator<Item = ([f64; 3], [f64; 3])> {
        let [u, v, _] = self.prism().axes;
        let step = self.depth / (self.depth / step).ceil().max(1.0);
        let last = (to.min(self.depth) / step + ROUNDING).floor();
        let mut next = (from.max(0.0) / step).ceil();
        std::iter::from_fn(move || {
            (next <= last).then(|| {
                let centre = add(self.entry, scale(self.inward, next * step));
                next += 1.0;
                centre
            })
        })
        .filter(move |centre| kept(*centre))
        .flat_map(move |centre| {
            (0..2 * RIM_LINES).map(move |line| {
                let angle = std::f64::consts::PI * f64::from(line) / f64::from(RIM_LINES);
                let out = add(scale(u, angle.cos()), scale(v, angle.sin()));
                (add(centre, scale(out, self.radius)), out)
            })
        })
    }
}

/// The wall between `a` and `b`, when it is thinner than `least`. Two that meet
/// in the material are one shape. Where they come nearest in a recess or past
/// the part's surface, the wall beside that place counts.
pub(super) fn between(
    a: &Bore,
    b: &Bore,
    material: &impl Fn([f64; 3]) -> bool,
    least: f64,
) -> Option<Gap> {
    let limit = least - CONTACT_FIT_MM;
    let (on_a, on_b) = closest_points(a.entry, a.end(), b.entry, b.end());
    if length(sub(on_b, on_a)) - a.radius - b.radius >= limit {
        return None;
    }
    // Two holes at an angle are nearest at the side or the rim of one of them.
    let step = (least / SLICES).max(LEAST_STEP_MM);
    let mut gaps = vec![b.gap(a.nearest(on_b))];
    let mut blocked = Vec::new();
    for (one, two) in [(a, b), (b, a)] {
        for (from, out) in one.rims([0.0, one.depth], step, |centre| {
            two.gap(centre).0 - one.radius < least + step
        }) {
            let gap = two.gap(from);
            if gap.0 < limit && material(add(from, scale(out, PROBE_MM))) {
                blocked.push((two, from));
            }
            gaps.push(gap);
        }
    }
    let mut nearest = (gaps.iter().copied()).min_by(|a, b| a.0.total_cmp(&b.0))?;
    // Each step to the nearest point of the other hole comes no farther apart.
    for _ in 0..MAX_STEPS {
        let on_a = a.nearest(b.nearest(nearest.2));
        let closer = b.gap(on_a);
        let gain = nearest.0 - closer.0;
        nearest = closer;
        if gain.abs() <= ROUNDING {
            break;
        }
    }
    gaps.push(nearest);
    if (gaps.iter()).any(|(wall, from, _)| *wall <= PROBE_MM && material(*from)) {
        return None;
    }
    gaps.retain(|(wall, ..)| *wall > PROBE_MM && *wall < limit);
    first_standing(material, gaps).or_else(|| {
        // The way straight across is open, as where both holes come out beside
        // an inner corner of the part; round it a web can be left.
        let webs = blocked.into_iter().flat_map(|(two, from)| {
            let along = dot(sub(from, two.entry), two.inward);
            two.rims([along - least, along + least], step, |_| true)
                .map(move |(to, out)| (length(sub(to, from)), from, to, out))
                .filter(|(wall, ..)| *wall > PROBE_MM && *wall < limit)
                .filter(|(.., to, out)| material(add(*to, scale(*out, PROBE_MM))))
                .map(|(wall, from, to, _)| (wall, from, to))
        });
        first_standing(material, webs.collect())
    })
}
