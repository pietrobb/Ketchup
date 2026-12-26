//! Loads that reach no member: why, and the parts that do not know them.

use super::{Bearings, JointLoad, round};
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
pub(super) fn nearly_met(item: usize, parts: &[Part], member: &[bool]) -> Vec<(usize, f64)> {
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

pub(super) fn leave_joint_open(
    joint: &str,
    reason: &str,
    joints: &mut BTreeMap<String, JointLoad>,
) {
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
