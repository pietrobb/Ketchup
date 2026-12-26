//! Loads that reach no member: why, and the parts that do not know them.

use super::{Bearings, JointLoad, Patch, Support, plan_box, round, supports_under};
use crate::model::Part;
use std::collections::{BTreeMap, BTreeSet};

/// Why `part`'s load goes nowhere: it rests on nothing, and what it `touches`
/// from the side or below holds nothing without a joint.
pub(super) fn unsupported(part: &Part, touches: &BTreeSet<usize>, parts: &[Part]) -> String {
    let mut reason = format!("{} rests on nothing that carries it", part.name);
    if !touches.is_empty() {
        let names: Vec<&str> = touches
            .iter()
            .map(|other| parts[*other].name.as_str())
            .collect();
        reason.push_str(&format!(
            "; it only touches {} from the side or below, which holds nothing without a joint",
            names.join(", ")
        ));
    }
    reason
}

/// The members whose world bounds lie within [`crate::relations::GAP_LIMIT_MM`] of
/// part `item`'s, with the gap between the bounds: a part resting on nothing there
/// most likely was meant to rest on or hang from them.
fn nearly_met(item: usize, parts: &[Part], member: &[bool]) -> Vec<(usize, f64)> {
    let (low, high) = parts[item].world_bounds();
    parts
        .iter()
        .enumerate()
        .filter(|(other, _)| *other != item && member[*other])
        .filter_map(|(other, part)| {
            let (other_low, other_high) = part.world_bounds();
            let gap = (0..3)
                .map(|axis| {
                    (low[axis] - other_high[axis])
                        .max(other_low[axis] - high[axis])
                        .max(0.0)
                        .powi(2)
                })
                .sum::<f64>()
                .sqrt();
            (gap <= crate::relations::GAP_LIMIT_MM).then_some((other, gap))
        })
        .collect()
}

/// What the parts by `item`, which rests on nothing that carries it, do not know:
/// its load of `newtons` in all, and why the size of the rest is not known
/// (`unsized_loads`, review run 1769: a member below passed).
pub(super) fn told_below(
    item: usize,
    parts: &[Part],
    bearings: &Bearings,
    newtons: f64,
    unsized_loads: &[String],
) -> Vec<(usize, String)> {
    let name = &parts[item].name;
    let not_counted = format!("its {:.2} kN is not counted", newtons / 1000.0);
    // What it touches does not carry it, and does not know it (PG-40).
    let touches = &bearings.touches[item];
    let mut told: Vec<(usize, String)> = touches
        .iter()
        .map(|&on| {
            (
                on,
                format!("{name} touches it without a joint; {not_counted}"),
            )
        })
        .collect();
    // Nor does what it stands on, which may rest on a member (review run 1768:
    // the member under a deck that is no carrier passed).
    told.extend(bearings.stands_on[item].iter().map(|contact| {
        let under = contact.supporter;
        let on = &parts[under].name;
        (
            under,
            format!(
                "{name} stands on {on}, which is neither a load_path() member nor a carrier; {not_counted}"
            ),
        )
    }));
    // Nor does a member it nearly meets: hung 0.5 mm under one, it touched
    // nothing and that member passed (review 2026-10-31 P3, PG-40).
    if touches.is_empty() {
        let near = nearly_met(item, parts, &bearings.member);
        told.extend(near.into_iter().map(|(on, gap)| {
            let gap = round(gap);
            (
                on,
                format!(
                    "{name} lies {gap} mm from it, touching nothing that carries it; {not_counted}"
                ),
            )
        }));
    }
    let on: BTreeSet<usize> = told.iter().map(|(on, _)| *on).collect();
    if newtons <= 0.0 {
        told.clear();
    }
    for on in on {
        told.extend(unsized_loads.iter().map(|why| (on, why.clone())));
    }
    told
}

/// What of a part's load goes to a part it stands on that carries nothing, beside
/// its supports that count, is all told to those: the parts and bearing joints
/// that do not know it, each with the reason.
#[derive(Default)]
pub(super) struct Shared {
    parts: BTreeSet<(usize, String)>,
    joints: BTreeSet<(String, String)>,
}

impl Shared {
    /// Adds what of the loads `patches` of part `item`, and of those of unknown
    /// size, is not counted. No support that counts may lead to a part at all
    /// (review run 1770: a crate on two decks, one of them no carrier, and the
    /// member below that one passed), or none under where the load stands
    /// (review run 1771: a deck over two members told the crate to one). A
    /// member is left out: load_path() checks that it rests on what is declared
    /// to carry it, and a window frame it touches below is not meant to. So is a
    /// part held by its `fixed` tag: insulation between members takes nothing to
    /// the ceiling it touches below.
    pub(super) fn add(
        &mut self,
        item: usize,
        parts: &[Part],
        bearings: &Bearings,
        patches: &[Patch],
        unsized_loads: &[String],
    ) {
        let stands_on = &bearings.stands_on[item];
        if bearings.member[item] || bearings.held[item] || stands_on.is_empty() {
            return;
        }
        let loaded = |patch: &&Patch| patch.loads_n.values().any(|value| *value > 0.0);
        let loads: Vec<&Patch> = patches.iter().filter(loaded).collect();
        let newtons: f64 = (loads.iter().flat_map(|patch| patch.loads_n.values()))
            .filter(|value| **value > 0.0)
            .sum();
        let told = below(item, None, bearings, Way::Told);
        let all: Vec<&Support> = bearings.supports[item].iter().chain(stands_on).collect();
        let by_place: Vec<_> = (loads.iter())
            .map(|patch| {
                let foot = (!patch.footprint.is_empty()).then(|| plan_box(&patch.footprint, 0.0));
                (
                    foot.and_then(|foot| supports_under(foot, &all)),
                    below(item, foot, bearings, Way::Counted),
                )
            })
            .collect();
        for (index, contact) in stands_on.iter().enumerate() {
            let on = contact.supporter;
            let whole = plan_box(&contact.points, 0.0);
            let reached = below(on, Some(whole), bearings, Way::Uncounted);
            for reason in unsized_loads {
                self.tell(&reached, &told, reason);
            }
            if loads.is_empty() {
                continue;
            }
            let reason = format!(
                "{} also stands on {}, which is neither a load_path() member nor a carrier; what of its {:.2} kN goes there is not counted",
                parts[item].name,
                parts[on].name,
                newtons / 1000.0
            );
            self.tell(&reached, &told, &reason);
            let index = bearings.supports[item].len() + index;
            for (under, counted) in &by_place {
                match under.as_ref().map(|under| under[index]) {
                    None => self.tell(&reached, counted, &reason),
                    Some(Some(foot)) => {
                        let reached = below(on, Some(foot), bearings, Way::Uncounted);
                        self.tell(&reached, counted, &reason);
                    }
                    Some(None) => {}
                }
            }
        }
    }

    fn tell(&mut self, reached: &Below, counted: &Below, reason: &str) {
        let parts = reached.parts.difference(&counted.parts);
        self.parts
            .extend(parts.map(|part| (*part, reason.to_owned())));
        let joints = reached.joints.difference(&counted.joints);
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
#[derive(Clone, Copy, PartialEq)]
enum Way {
    /// Every support: so goes the reason why the size of a load is not known.
    Told,
    /// The supports the load is passed to, under where it stands.
    Counted,
    /// Those, and what a part that is no member stands on, but nothing below a
    /// part held from above (a ceiling takes the insulation on it to no post its
    /// edge is screwed to).
    Uncounted,
}

/// What a load comes to on its way down.
#[derive(Default)]
struct Below<'a> {
    parts: BTreeSet<usize>,
    joints: BTreeSet<&'a str>,
}

/// `from` and what a load standing on it at the plan box `foot` (None: all over
/// it) comes to below it.
fn below<'a>(from: usize, foot: Option<[f64; 4]>, bearings: &'a Bearings, way: Way) -> Below<'a> {
    let mut reached = Below::default();
    let mut open = vec![(from, foot)];
    let mut seen = BTreeSet::new();
    while let Some((part, foot)) = open.pop() {
        if !seen.insert((part, foot.map(|foot| foot.map(f64::to_bits)))) {
            continue;
        }
        reached.parts.insert(part);
        let mut supports: Vec<&Support> = bearings.supports[part].iter().collect();
        if way == Way::Uncounted {
            let hangs = |on: &&Support| {
                let below = &bearings.stands_on[on.supporter];
                below.iter().any(|contact| contact.supporter == part)
            };
            if supports.iter().any(hangs) {
                continue;
            }
            if !bearings.member[part] && !bearings.sink[part] {
                supports.extend(&bearings.stands_on[part]);
            }
        }
        // A member shares what it carries among all its supports.
        let by_place = way != Way::Told && !bearings.member[part];
        let under = (foot.filter(|_| by_place)).and_then(|foot| supports_under(foot, &supports));
        for (index, support) in supports.into_iter().enumerate() {
            // The load report spreads a load over the whole contact; what it does
            // not count is followed at its place.
            let whole = plan_box(&support.points, 0.0);
            let foot = match under.as_ref().map(|under| under[index]) {
                None => whole,
                Some(Some(place)) if way == Way::Uncounted => place,
                Some(Some(_)) => whole,
                Some(None) => continue,
            };
            reached.joints.extend(support.joint.as_deref());
            open.push((support.supporter, Some(foot)));
        }
    }
    reached
}

/// Leaves part `item` and the bearing joints that carry it open for `reason`.
fn leave_open(
    item: usize,
    reason: &str,
    bearings: &Bearings,
    missing: &mut [BTreeSet<String>],
    joints: &mut BTreeMap<String, JointLoad>,
) {
    missing[item].insert(reason.to_owned());
    for joint in (bearings.supports[item].iter()).filter_map(|support| support.joint.as_ref()) {
        leave_joint_open(joint, reason, joints);
    }
}

fn leave_joint_open(joint: &str, reason: &str, joints: &mut BTreeMap<String, JointLoad>) {
    if let Some(load) = joints.get_mut(joint)
        && !load.missing.iter().any(|known| known == reason)
    {
        load.missing.push(reason.to_owned());
    }
}

/// Leaves open every part and bearing joint below the parts in `lost`, for the
/// reason given with each. A touched part may have passed its loads down before
/// the part touching it came up, so this comes after all loads went down.
pub(super) fn pass_down(
    lost: Vec<(usize, String)>,
    bearings: &Bearings,
    missing: &mut [BTreeSet<String>],
    joints: &mut BTreeMap<String, JointLoad>,
) {
    for (carrier, reason) in lost {
        let mut below = vec![carrier];
        let mut seen = BTreeSet::new();
        while let Some(item) = below.pop() {
            if !seen.insert(item) {
                continue;
            }
            leave_open(item, &reason, bearings, missing, joints);
            let supports = &bearings.supports[item];
            below.extend(supports.iter().map(|support| support.supporter));
            below.extend(bearings.doubted[item].iter().filter_map(|(on, _)| *on));
            if supports.is_empty() && !bearings.sink[item] {
                let stands_on = bearings.stands_on[item].iter();
                below.extend(stands_on.map(|contact| contact.supporter));
            }
        }
    }
}
