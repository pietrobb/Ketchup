use super::{Loads, Patch, Support, Tension, add};
use crate::continuous_span::{self, Piece};
use std::collections::BTreeSet;

/// Distribute loads on a continuous member among its supports. Each support
/// bears on the corresponding interval in `ranges`. A support `held` by a joint
/// may pull the member down (a negative share); any other lets go of it.
/// `across_gravity`: the horizontal part of the member's unit axis (0 for a
/// post, which its loads press along rather than turn).
pub(super) fn support_shares(
    patches: &[Patch],
    ranges: &[(f64, f64)],
    supports: &[Support],
    held: &[bool],
    across_gravity: f64,
) -> Shares {
    let mut order: Vec<usize> = (0..ranges.len()).collect();
    order.sort_by(|a, b| ranges[*a].0.total_cmp(&ranges[*b].0));
    // Treat adjoining bearing intervals as one support in the span calculation.
    #[derive(Clone)]
    struct Bearing {
        range: (f64, f64),
        members: Vec<usize>,
    }
    let centre = |b: &Bearing| f64::midpoint(b.range.0, b.range.1);
    let mut active: Vec<Bearing> = Vec::new();
    for index in order {
        let (lo, hi) = ranges[index];
        match active.last_mut() {
            Some(b) if lo <= b.range.1 + 1.0 => {
                b.range.1 = b.range.1.max(hi);
                b.members.push(index);
            }
            _ => active.push(Bearing {
                range: (lo, hi),
                members: vec![index],
            }),
        }
    }
    let bearing_count = active.len();
    let kinds: BTreeSet<&String> = patches
        .iter()
        .flat_map(|patch| patch.loads_n.keys())
        .collect();
    let pieces: Vec<(&String, Vec<Piece>)> = kinds
        .into_iter()
        .map(|kind| {
            let pieces = patches
                .iter()
                .filter_map(|patch| {
                    let force = patch.loads_n.get(kind).copied().unwrap_or(0.0);
                    (force != 0.0).then_some((
                        patch.from_mm.min(patch.to_mm),
                        patch.from_mm.max(patch.to_mm),
                        force,
                    ))
                })
                .collect();
            (kind, pieces)
        })
        .collect();
    // Reactions on the supports still in contact, by cluster.
    let solve = |active: &[Bearing]| -> Vec<Loads> {
        let at: Vec<f64> = active.iter().map(centre).collect();
        let mut out = vec![Loads::new(); active.len()];
        for (kind, pieces) in pieces.iter().filter(|(_, pieces)| !pieces.is_empty()) {
            let solution = continuous_span::solve(&at, &[], pieces);
            for (k, reaction) in solution.reactions.into_iter().enumerate() {
                out[k].insert((*kind).clone(), reaction);
            }
        }
        out
    };
    // The design value of each reaction for static equilibrium (the member as
    // a rigid body): every kind apart on the overhang beyond the first bearing
    // still in contact, between the outer bearings and beyond the last.
    // Negative: the support has to pull the member down, by `Tension`.
    let equilibrium = |active: &[Bearing]| -> Vec<Tension> {
        let at: Vec<f64> = active.iter().map(centre).collect();
        let (Some(first), Some(last)) = (active.first(), active.last()) else {
            return Vec::new();
        };
        let outer = [first.range.0, last.range.1];
        let mut holding = vec![
            Tension {
                design_n: 0.0,
                characteristic_n: 0.0,
                lifted_by: Vec::new(),
            };
            active.len()
        ];
        for (kind, pieces) in &pieces {
            for stretch in continuous_span::by_stretch(&outer, pieces) {
                if stretch.is_empty() {
                    continue;
                }
                let solution = continuous_span::solve(&at, &[], &stretch);
                for (k, reaction) in solution.reactions.into_iter().enumerate() {
                    let held = &mut holding[k];
                    held.design_n += holding_down(kind, reaction);
                    if kind.as_str() == "permanent" || reaction < 0.0 {
                        held.characteristic_n += reaction;
                    }
                    if reaction < 0.0 && !held.lifted_by.contains(*kind) {
                        held.lifted_by.push((*kind).clone());
                    }
                }
            }
        }
        holding
    };
    // Full reactions and EQU pulls must both preserve the modelled resultant
    // at mid-bearing. Use the contacts retained in each solve independently.
    let pair_weights = |cluster: &Bearing| {
        let &[a, b] = cluster.members.as_slice() else {
            return None;
        };
        let x = f64::midpoint(ranges[a].0, ranges[a].1);
        let y = f64::midpoint(ranges[b].0, ranges[b].1);
        let c = centre(cluster);
        // Overlapping projections can even put the second centre before the first.
        (x != y).then(|| [(y - c) / (y - x), (c - x) / (y - x)])
    };
    let distribution = |cluster: &Bearing| {
        let members = &cluster.members;
        let pair = pair_weights(cluster);
        // On a continuous strip, constant force per unit length preserves the
        // mid-bearing resultant. It implies uniform pressure only at equal depth.
        // The span solver's grouping tolerance does not imply continuous contact.
        let width = |i: usize| ranges[i].1 - ranges[i].0;
        let separate = members.len() >= 3
            && members
                .iter()
                .all(|&i| width(i) > 0.0 && supports[i].area > 0.0)
            && members
                .windows(2)
                .all(|w| ranges[w[0]].1 - ranges[w[1]].0 <= ketchup_tolerance::ROUNDING);
        let mut weights = Vec::new();
        let estimate = if separate {
            weights.extend(members.iter().map(|&i| width(i)));
            let mut has_gap = false;
            // Restore the missing width and first moment with a lever split
            // between adjacent face centres. No reaction acts in the gap.
            for (i, pair) in members.windows(2).enumerate() {
                let (a, b) = (pair[0], pair[1]);
                let gap = ranges[b].0 - ranges[a].1;
                if gap > 0.0 {
                    has_gap |= gap > ketchup_tolerance::ROUNDING;
                    let arms = width(a) + width(b) + 2.0 * gap;
                    weights[i] += gap * (width(b) + gap) / arms;
                    weights[i + 1] += gap * (width(a) + gap) / arms;
                }
            }
            let depth = |i: usize| supports[i].area / width(i);
            let basis = if has_gap {
                "reactions estimated on separate contacts with gaps"
            } else if members
                .windows(2)
                .all(|w| (depth(w[0]) - depth(w[1])).abs() <= ketchup_tolerance::ROUNDING)
            {
                "uniform pressure assumed"
            } else {
                "reactions estimated by width at different contact depths"
            };
            Some(basis)
        } else if members.windows(2).any(|w| {
            ranges[w[0]].1.min(ranges[w[1]].1) - ranges[w[1]].0 > ketchup_tolerance::ROUNDING
        }) {
            if members.len() >= 3 {
                // Start with equal shares. Reduce only the side with the larger
                // total lever arm to balance moments without negative forces.
                let c = centre(cluster);
                let arm = |i: usize| f64::midpoint(ranges[i].0, ranges[i].1) - c;
                let left: f64 = members.iter().map(|&i| (-arm(i)).max(0.0)).sum();
                let right: f64 = members.iter().map(|&i| arm(i).max(0.0)).sum();
                weights.extend(members.iter().map(|&i| {
                    let x = arm(i);
                    if x < 0.0 && left > right {
                        right / left
                    } else if x > 0.0 && right > left {
                        left / right
                    } else {
                        1.0
                    }
                }));
            }
            Some(
                "overlapping projections: estimated 1D reactions, 3D load distribution and torsion not verified",
            )
        } else {
            None
        };
        // Normalize the actual weights even when adjacent edges overlap by roundoff.
        let total = weights.iter().sum::<f64>();
        let equal = 1.0 / members.len() as f64;
        let fraction = move |i: usize| {
            if total > 0.0 {
                weights[i] / total
            } else {
                pair.map_or(equal, |weights| weights[i])
            }
        };
        (fraction, estimate)
    };
    // Release free contacts independently for full transfer and EQU. A tie
    // cannot hold its neighbours in tension: solve again at the retained arm.
    let release =
        |active: &mut Vec<Bearing>, forces: &[f64], uplift: Option<&mut [Option<f64>]>| {
            let Some(k) = (0..active.len())
                .filter(|&k| forces[k] < 0.0 && active[k].members.iter().any(|&i| !held[i]))
                .min_by(|&a, &b| forces[a].total_cmp(&forces[b]))
            else {
                return false;
            };
            let bearing = &mut active[k];
            if bearing.members.iter().any(|&i| held[i]) {
                bearing.members.retain(|&i| held[i]);
                bearing.range = ranges[bearing.members[0]];
                for &i in &bearing.members[1..] {
                    bearing.range.1 = bearing.range.1.max(ranges[i].1);
                }
            } else {
                if let Some(uplift) = uplift {
                    // Estimate the missing restraint on the pre-release geometry only.
                    let (fraction, _) = distribution(bearing);
                    for (i, &member) in bearing.members.iter().enumerate() {
                        uplift[member] = Some(-forces[k] * fraction(i));
                    }
                }
                active.remove(k);
            }
            true
        };
    let mut full = active.clone();
    let reactions = loop {
        let reactions = solve(&full);
        let totals: Vec<f64> = reactions.iter().map(|r| r.values().sum()).collect();
        if full.len() <= 1 || !release(&mut full, &totals, None) {
            break reactions;
        }
    };
    let mut equ_uplift = vec![None; ranges.len()];
    let holding = loop {
        if active.len() <= 1 {
            break Vec::new();
        }
        let holding = equilibrium(&active);
        let design: Vec<_> = holding.iter().map(|h| h.design_n).collect();
        if !release(&mut active, &design, Some(&mut equ_uplift)) {
            break holding;
        }
    };
    let mut shares = vec![Loads::new(); ranges.len()];
    let mut lifted = vec![true; ranges.len()];
    let mut estimated_groups = Vec::new();
    for (k, cluster) in full.iter().enumerate() {
        let (fraction, estimate) = distribution(cluster);
        // A pure pull is estimated on the retained ties below, not as face pressure.
        if let Some(basis) = estimate
            && reactions[k].values().any(|&f| f > 0.0)
        {
            estimated_groups.push((cluster.members.clone(), basis, false));
        }
        for (i, member) in cluster.members.iter().enumerate() {
            add(&mut shares[*member], &reactions[k], fraction(i));
            lifted[*member] = false;
        }
    }
    let mut tension = vec![None; ranges.len()];
    for (cluster, held) in active.iter().zip(&holding) {
        if held.design_n >= 0.0 {
            continue;
        }
        let (fraction, estimate) = distribution(cluster);
        // Distinct arms fix the longitudinal split, not torsion on overlapping contacts.
        let pull_estimate = if cluster.members.len() > 1 && pair_weights(cluster).is_none() {
            Some(ESTIMATED_PULL)
        } else {
            estimate
        };
        if let Some(basis) = pull_estimate {
            estimated_groups.push((cluster.members.clone(), basis, true));
        }
        let mut kinds = held.lifted_by.clone();
        kinds.sort();
        for (i, member) in cluster.members.iter().enumerate() {
            let part = fraction(i);
            tension[*member] = Some(Tension {
                design_n: -held.design_n * part,
                characteristic_n: (-held.characteristic_n * part).max(0.0),
                lifted_by: kinds.clone(),
            });
        }
    }
    // Losing contact at another support does not prove overturning. Check both
    // edges of the last bearing, splitting each action at the edges (PG-41).
    // No joint takes a moment (a hanger or screws do not clamp it).
    let last_bearing = match active.as_slice() {
        [only] if across_gravity > 0.0 => {
            let (lo, hi) = only.range;
            // The moment holding the member on the bearing about one edge,
            // `lever` the arm of a load towards the bearing (negative beyond it).
            let holding = |lever: &dyn Fn(f64) -> f64| -> f64 {
                pieces
                    .iter()
                    .flat_map(|(kind, pieces)| {
                        continuous_span::by_stretch(&[lo, hi], pieces)
                            .into_iter()
                            .map(move |stretch| {
                                let moment = stretch
                                    .iter()
                                    .map(|(from, to, value)| {
                                        value * lever(f64::midpoint(*from, *to))
                                    })
                                    .sum::<f64>();
                                holding_down(kind, moment)
                            })
                    })
                    .sum()
            };
            let over_lo = holding(&|at| at - lo);
            let over_hi = holding(&|at| hi - at);
            // Even a long bed is one mid-bearing reaction for load transfer.
            // Its internal bending moments are not couples passed to the supports.
            let centre = centre(only);
            // Each variable action may be absent, so its moment cannot cancel
            // another action's eccentricity in every load case.
            let eccentric = pieces.iter().any(|(_, action)| {
                let force: f64 = action.iter().map(|(_, _, f)| f.abs()).sum();
                let moment: f64 = action
                    .iter()
                    .map(|(a, b, f)| f * (f64::midpoint(*a, *b) - centre))
                    .sum();
                moment.abs() > force * ketchup_tolerance::ROUNDING
            });
            if over_lo.min(over_hi) < 0.0 {
                Some(LastBearing::Tips)
            } else if bearing_count > 1 || eccentric {
                Some(LastBearing::UnverifiedPressure)
            } else {
                None
            }
        }
        _ => None,
    };
    Shares {
        loads: shares,
        estimated_groups,
        lifted,
        equ_uplift,
        tension,
        last_bearing,
    }
}

const ESTIMATED_PULL: &str = "anchor pulls estimated; anchor stiffness not verified";

/// Loads transferred from the member to each support.
pub(super) struct Shares {
    pub(super) loads: Vec<Loads>,
    /// Contact indices, reason, and whether the estimate applies to EQU pulls.
    pub(super) estimated_groups: Vec<(Vec<usize>, &'static str, bool)>,
    /// The pull a support held by a joint takes holding the member down.
    pub(super) tension: Vec<Option<Tension>>,
    /// The member lifts off this support (it carries nothing).
    pub(super) lifted: Vec<bool>,
    pub(super) equ_uplift: Vec<Option<f64>>,
    pub(super) last_bearing: Option<LastBearing>,
}

pub(super) enum LastBearing {
    Tips,
    UnverifiedPressure,
}

/// The design value for static equilibrium (EN 1990 table A1.2(A)) of the
/// reaction one stretch of one load kind gives: permanent 0.9 holding down and
/// 1.1 lifting, a variable load only lifting, by 1.5. The favourable and the
/// unfavourable stretches of an action count apart (6.4.3.1(4)), so a load on
/// the span does not hide the uplift of the same load on an overhang.
/// Negative: the member lifts off.
fn holding_down(kind: &str, reaction: f64) -> f64 {
    match (kind, reaction >= 0.0) {
        ("permanent", true) => 0.9 * reaction,
        ("permanent", false) => 1.1 * reaction,
        (_, true) => 0.0,
        (_, false) => 1.5 * reaction,
    }
}
