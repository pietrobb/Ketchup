//! Loads that part of which goes to what carries nothing: the parts below that
//! take more of them than the report counts.

use super::lost::leave_joint_open;
use super::{
    Bearings, JointLoad, Loads, Patch, Support, area_shares, own_shares, plan_box, round,
    support_shares, supports_under,
};
use crate::model::Part;
use std::collections::{BTreeMap, BTreeSet};

/// What of a part's load goes to a part it stands on that carries nothing, beside
/// its supports that count, is all told to those: the parts and bearing joints
/// that do not know it, each with the reason.
pub(super) struct Shared<'a> {
    routes: Routes<'a>,
    parts: BTreeSet<(usize, String)>,
    joints: BTreeSet<(String, String)>,
}

impl<'a> Shared<'a> {
    pub(super) fn of(parts: &'a [Part], bearings: &'a Bearings<'a>) -> Self {
        Self {
            routes: Routes {
                parts,
                bearings,
                passages: BTreeMap::new(),
            },
            parts: BTreeSet::new(),
            joints: BTreeSet::new(),
        }
    }

    /// Adds what of the loads `patches` of part `item`, and of those of unknown
    /// size, is not counted. No support that counts may lead to a part at all
    /// (review run 1770: a crate on two decks, one of them no carrier, and the
    /// member below that one passed), none under where the load stands (review
    /// run 1771: a deck over two members told the crate to one), or they tell a
    /// member less of it than stands above it (review run 1773: a narrow foot
    /// told it a tenth of the crate, a pallet that does not count held half), or
    /// all of it where it bends the member less. A member is left out:
    /// load_path() checks that it rests on what is declared to carry it, and a
    /// window frame it touches below is not meant to. So is a part held by its
    /// `fixed` tag: insulation between members takes nothing to the ceiling it
    /// touches below.
    pub(super) fn add(&mut self, item: usize, patches: &[Patch], unsized_loads: &[String]) {
        let Routes {
            parts, bearings, ..
        } = self.routes;
        let stands_on = &bearings.stands_on[item];
        if bearings.member[item] || !bearings.held[item].is_empty() || stands_on.is_empty() {
            return;
        }
        // The loads by the plan box they stand on; own ones stand on none.
        let mut newtons = 0.0;
        let mut places = BTreeMap::new();
        for patch in patches {
            let force: f64 = patch.loads_n.values().filter(|value| **value > 0.0).sum();
            if force > 0.0 {
                newtons += force;
                let foot = (!patch.footprint.is_empty()).then(|| plan_box(&patch.footprint, 0.0));
                let key = foot.map(|foot| foot.map(f64::to_bits));
                places.entry(key).or_insert((foot, 0.0)).1 += force;
            }
        }
        let told = told_to(vec![item], bearings);
        let reason = |contact: &Support| {
            format!(
                "{} also stands on {}, which is neither a load_path() member nor a carrier; what of its {:.2} kN goes there is not counted",
                parts[item].name,
                parts[contact.supporter].name,
                newtons / 1000.0
            )
        };
        for contact in stands_on {
            let reached = self.routes.below(contact, None, 1.0, Way::Uncounted);
            for reason in unsized_loads {
                self.tell(f64::INFINITY, &reached, &reached, &told, reason);
            }
            if !places.is_empty() {
                self.tell(newtons, &reached, &reached, &told, &reason(contact));
            }
        }
        let counted: Vec<&Support> = bearings.supports[item].iter().collect();
        let (fillings, beside): (Vec<&Support>, Vec<&Support>) =
            (stands_on.iter()).partition(|contact| is_filling(contact.supporter, &told, bearings));
        for (foot, newtons) in places.into_values() {
            let (mut known, _) = self.routes.split(item, foot, &counted, &[]);
            for (others, fill) in [(&beside, false), (&fillings, true)] {
                if others.is_empty() {
                    continue;
                }
                if fill {
                    known.take_all(bearings);
                }
                let (whole, by) = self.routes.split(item, foot, &counted, others);
                for (contact, reached) in others.iter().zip(by) {
                    let whole = if fill { &reached } else { &whole };
                    self.tell(newtons, &reached, whole, &known, &reason(contact));
                }
            }
        }
    }

    /// Of what a load of `newtons` has `reached`, leaves open what takes more of it
    /// by `whole` than is `known`, as far as the report shows forces; a member also
    /// where it bends more by it or presses more on one of its supports.
    fn tell(&mut self, newtons: f64, reached: &Below, whole: &Below, known: &Below, reason: &str) {
        let more = |whole: f64, known: f64| whole > known && round((whole - known) * newtons) > 0.0;
        let harder = |part: &usize| {
            let effects = whole.effects.get(part).into_iter().flatten();
            let known = known.effects.get(part).into_iter().flatten();
            (effects.zip(known.copied().chain(std::iter::repeat(0.0)))).any(|(whole, known)| {
                more(*whole, known.max(0.0)) || more(-whole, (-known).max(0.0))
            })
        };
        let parts = (reached.parts.keys()).filter(|part| {
            let known = known.parts.get(part).copied().unwrap_or(0.0);
            more(whole.parts[part], known) || (known.is_finite() && harder(part))
        });
        self.parts
            .extend(parts.map(|part| (*part, reason.to_owned())));
        let joints = (reached.joints.keys()).filter(|joint| {
            let known = known.joints.get(*joint).copied().unwrap_or(0.0);
            more(whole.joints[*joint], known)
        });
        self.joints
            .extend(joints.map(|joint| ((*joint).to_owned(), reason.to_owned())));
    }

    /// Leaves them open, once all loads went down.
    pub(super) fn leave_open(
        self,
        open_loads: &mut BTreeSet<String>,
        missing: &mut [BTreeSet<String>],
        joints: &mut BTreeMap<String, JointLoad>,
    ) {
        for (joint, reason) in &self.joints {
            leave_joint_open(joint, reason, joints);
        }
        for (part, reason) in self.parts {
            open_loads.insert(reason.clone());
            missing[part].insert(reason);
        }
    }
}

/// Which of the ways down from a part to follow.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Way {
    /// The supports the load is passed to, under where it stands.
    Counted,
    /// Those, and what a part that is no member stands on, but nothing below a
    /// part held from above (a ceiling takes the insulation on it to no post its
    /// edge is screwed to).
    Uncounted,
    /// The same, with the load spread as on those that count.
    Spread,
}

/// How much of a load comes to each part and bearing joint on its way down, as
/// a fraction of it.
#[derive(Default)]
struct Below<'a> {
    parts: BTreeMap<usize, f64>,
    joints: BTreeMap<&'a str, f64>,
    /// What it does to each member, as [`Passage::effects`].
    effects: BTreeMap<usize, Vec<f64>>,
}

impl<'a> Below<'a> {
    fn include(&mut self, other: &Self) {
        for (part, share) in &other.parts {
            *self.parts.entry(*part).or_default() += share;
        }
        for (joint, share) in &other.joints {
            *self.joints.entry(joint).or_default() += share;
        }
        for (member, effects) in &other.effects {
            self.act(*member, effects, 1.0);
        }
    }

    /// Adds the `effects` of a load on `member`, `share` times.
    fn act(&mut self, member: usize, effects: &[f64], share: f64) {
        let sums = self.effects.entry(member).or_default();
        sums.resize(effects.len(), 0.0);
        for (sum, effect) in sums.iter_mut().zip(effects) {
            *sum += share * effect;
        }
    }

    /// Counts all of the load as known wherever some of it comes, and on every
    /// way down from a member it comes to.
    fn take_all(&mut self, bearings: &'a Bearings) {
        for share in self.parts.values_mut().chain(self.joints.values_mut()) {
            *share = f64::INFINITY;
        }
        let members = (self.parts.keys().copied()).filter(|part| bearings.member[*part]);
        self.include(&told_to(members.collect(), bearings));
    }
}

/// A support, the fraction of a load it takes, and the plan box it takes it at
/// (None: all over it).
type Step<'a> = (&'a Support, f64, Option<[f64; 4]>);

/// What a load of 1 N standing on a part does.
#[derive(Clone, Default)]
struct Passage<'a> {
    next: Vec<Step<'a>>,
    /// On a member: what it presses on each support, then the moment it bends it
    /// by at [`STATIONS`] places along it, by its length.
    effects: Vec<f64>,
}

/// Places along a member its bending is compared at.
const STATIONS: u32 = 24;

/// The ways down from the parts of a model.
struct Routes<'a> {
    parts: &'a [Part],
    bearings: &'a Bearings<'a>,
    /// What a load does standing on a part at a plan box (its bits).
    passages: BTreeMap<(usize, [u64; 4], Way), Passage<'a>>,
}

impl<'a> Routes<'a> {
    /// Where a load standing on part `item`, no member, at the plan box `foot`
    /// (None: its own load) goes if `others` carry their part of it beside the
    /// supports `counted`: all of it, and what of it comes by each of `others`.
    fn split(
        &mut self,
        item: usize,
        foot: Option<[f64; 4]>,
        counted: &[&'a Support],
        others: &[&'a Support],
    ) -> (Below<'a>, Vec<Below<'a>>) {
        let all: Vec<&Support> = counted.iter().chain(others).copied().collect();
        let mut whole = Below::default();
        let mut by = Vec::new();
        for (index, (support, share, foot)) in
            (shares(&self.parts[item], foot, &all).into_iter()).enumerate()
        {
            let way = if index < counted.len() {
                Way::Counted
            } else {
                Way::Uncounted
            };
            let mut below = self.below(support, foot, share, way);
            if way == Way::Uncounted {
                // Where the load presses is compared as the report would tell it.
                below.effects = self.below(support, foot, share, Way::Spread).effects;
            }
            whole.include(&below);
            if way == Way::Uncounted {
                by.push(below);
            }
        }
        (whole, by)
    }

    /// Where the fraction `share` of a load that comes to `support` at the plan box
    /// `foot` (None: all over it) goes.
    fn below(
        &mut self,
        support: &'a Support,
        foot: Option<[f64; 4]>,
        share: f64,
        way: Way,
    ) -> Below<'a> {
        let mut below = Below::default();
        let mut coming = BTreeMap::new();
        self.come(&mut below, &mut coming, (support, share, foot), way);
        // Parts leaning on each other in a loop pass a load on for ever.
        for _ in 0..self.parts.len() {
            if coming.is_empty() {
                break;
            }
            for ((part, bits), share) in std::mem::take(&mut coming) {
                *below.parts.entry(part).or_default() += share;
                let passage = (self.passages.entry((part, bits, way)))
                    .or_insert_with(|| {
                        let foot = bits.map(f64::from_bits);
                        passage(part, foot, self.parts, self.bearings, way)
                    })
                    .clone();
                if !passage.effects.is_empty() {
                    below.act(part, &passage.effects, share);
                }
                for (support, part_of, foot) in passage.next {
                    self.come(
                        &mut below,
                        &mut coming,
                        (support, share * part_of, foot),
                        way,
                    );
                }
            }
        }
        below
    }

    /// Adds a step to the joint it goes through in `below`, and to what is
    /// `coming` to a part and the plan box it presses on there.
    fn come(
        &self,
        below: &mut Below<'a>,
        coming: &mut BTreeMap<(usize, [u64; 4]), f64>,
        (support, share, foot): Step<'a>,
        way: Way,
    ) {
        if share == 0.0 {
            return;
        }
        if let Some(joint) = &support.joint {
            *below.joints.entry(joint).or_default() += share.abs();
        }
        // An upward pull is not passed down as relief.
        if share < 0.0 {
            return;
        }
        // The load report spreads a load over the whole contact with a part that is
        // no member; what it does not count is followed at its place.
        let foot = foot
            .filter(|_| way == Way::Uncounted || self.bearings.member[support.supporter])
            .unwrap_or_else(|| plan_box(&support.points, 0.0));
        *(coming.entry((support.supporter, foot.map(f64::to_bits)))).or_default() += share;
    }
}

/// What a load does standing on `part` at the plan box `foot`.
fn passage<'a>(
    part: usize,
    foot: [f64; 4],
    parts: &[Part],
    bearings: &'a Bearings,
    way: Way,
) -> Passage<'a> {
    let mut supports: Vec<&Support> = bearings.supports[part].iter().collect();
    if way != Way::Counted {
        let hangs = |on: &&Support| {
            let below = &bearings.stands_on[on.supporter];
            below.iter().any(|contact| contact.supporter == part)
        };
        if supports.iter().any(hangs) {
            return Passage::default();
        }
        if !bearings.member[part] && !bearings.sink[part] {
            supports.extend(&bearings.stands_on[part]);
        }
    }
    if supports.is_empty() {
        Passage::default()
    } else if bearings.member[part] {
        over_member(part, foot, parts, bearings)
    } else {
        Passage {
            next: shares(&parts[part], Some(foot), &supports),
            effects: Vec::new(),
        }
    }
}

/// Whether `part` fills the space between members: held by its `fixed` tag to two
/// of them or more that are `told` of what stands on it anyway, as insulation
/// under the decking they carry is.
fn is_filling(part: usize, told: &Below, bearings: &Bearings) -> bool {
    let between = (bearings.held[part].iter()).filter(|on| told.parts.contains_key(on));
    between.count() >= 2
}

/// The fraction of a load standing on `part`, no member, at the plan box `foot`
/// (None: its own load) that each of `supports` takes, and where it lies under it.
fn shares<'a>(part: &Part, foot: Option<[f64; 4]>, supports: &[&'a Support]) -> Vec<Step<'a>> {
    let (shares, under) = match foot.and_then(|foot| supports_under(foot, supports)) {
        Some(under) => (area_shares(&under), under),
        None => (own_shares(part, supports), vec![None; supports.len()]),
    };
    (supports.iter().zip(shares).zip(under))
        .map(|((support, share), foot)| (*support, share, foot))
        .collect()
}

/// What a load does standing on member `item` at the plan box `foot`; it goes on
/// to each support by a fraction, negative where it lifts the member off a joint.
fn over_member<'a>(
    item: usize,
    foot: [f64; 4],
    parts: &[Part],
    bearings: &'a Bearings,
) -> Passage<'a> {
    let frame = &bearings.frames[item];
    let list = &bearings.supports[item];
    let [x0, y0, x1, y1] = foot;
    let (from_mm, to_mm) = frame
        .plan_range(&[[x0, y0], [x1, y0], [x0, y1], [x1, y1]])
        .unwrap_or((0.0, frame.length));
    let (from_mm, to_mm) = (from_mm.max(0.0), to_mm.min(frame.length));
    let kind = "permanent".to_owned();
    let load = Patch {
        from_mm,
        to_mm,
        loads_n: Loads::from([(kind.clone(), 1.0)]),
        source: String::new(),
        footprint: Vec::new(),
    };
    let ranges: Vec<_> = (list.iter())
        .map(|support| frame.range(&support.points))
        .collect();
    let held: Vec<bool> = (list.iter())
        .map(|support| bearings.holds(item, support, parts))
        .collect();
    let across = frame.across_gravity();
    let mut effects: Vec<f64> = support_shares(&[load], &ranges, list, &held, across)
        .loads
        .into_iter()
        .map(|share| share.get(&kind).copied().unwrap_or(0.0))
        .collect();
    let next = (list.iter().zip(&effects))
        .map(|(support, share)| (support, *share, None))
        .collect();
    let bending = |at: f64| {
        let held: f64 = (ranges.iter().zip(&effects))
            .map(|((lo, hi), share)| share * (at - f64::midpoint(*lo, *hi)).max(0.0))
            .sum();
        let before = (at.min(to_mm) - from_mm).max(0.0);
        let part_of = if to_mm > from_mm {
            before / (to_mm - from_mm)
        } else {
            f64::from(u8::from(at > from_mm))
        };
        across * (held - part_of * (at - from_mm - before / 2.0)) / frame.length
    };
    let moments: Vec<f64> = (1..STATIONS)
        .map(|k| bending(frame.length * f64::from(k) / f64::from(STATIONS)))
        .collect();
    effects.extend(moments);
    Passage { next, effects }
}

/// The parts and bearing joints on every way down from the parts `open`, which are
/// told all that is not known of their loads.
fn told_to<'a>(mut open: Vec<usize>, bearings: &'a Bearings) -> Below<'a> {
    let mut told = Below::default();
    while let Some(part) = open.pop() {
        if told.parts.insert(part, f64::INFINITY).is_none() {
            for support in &bearings.supports[part] {
                let joint = support.joint.as_deref();
                told.joints
                    .extend(joint.map(|joint| (joint, f64::INFINITY)));
                open.push(support.supporter);
            }
        }
    }
    told
}
