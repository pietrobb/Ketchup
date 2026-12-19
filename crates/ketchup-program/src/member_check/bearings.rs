use super::{
    BED_MM, Bending, Best, Check, Combination, Design, GAMMA_G_FAVOURABLE, KCR, Loads, MemberLoad,
    Segment, Shape, extremes, factor,
};
use ketchup_tolerance::ROUNDING;

/// Check each bearing for shear at notches (EN 1995-1-1 6.5.2) and compression
/// perpendicular to the fibre direction on the contact faces (6.1.5).
/// Report why any notch could not be checked.
pub(super) fn bearing_checks(
    load: &MemberLoad,
    shape: &Shape,
    design: &Design,
    uls: &[Combination],
    zones: &[Zone],
    segments: &[(Segment, Vec<Option<Bending>>)],
    kinds: &[usize],
) -> (Vec<Check>, Vec<String>) {
    let class = design.class;
    let (b, h) = (shape.b, shape.h);
    let cos_t = shape.horizontal_fibre_component();
    let mut notch = Best(None);
    let mut bearing = Best(None);
    let mut unchecked = Vec::new();
    for zone in zones {
        let names = zone.names(load);
        let reaction = zone.total(load, false);
        // Notched bearings (6.5.2).
        if let Some(depth_at) = &shape.depth_at {
            let h_ef = (0..=8)
                .map(|k| depth_at(zone.lo + (zone.hi - zone.lo) * f64::from(k) / 8.0))
                .filter(|depth| *depth > 1.0)
                .fold(f64::MAX, f64::min);
            if h_ef < 0.95 * h && (zone.hi - zone.lo) * shape.arc > BED_MM {
                // A long bearing supports the member along it: x of fig. 6.11
                // has no reaction line to start from.
                unchecked.push(format!(
                    "it is notched over {names}, a bearing longer than {BED_MM} mm, where the line of its reaction is not known: the notch is not checked (EN 1995-1-1 6.5.2)"
                ));
            } else if h_ef < 0.95 * h {
                let kn = if class.glulam { 6.5 } else { 5.0 };
                let alpha = h_ef / h;
                let (x, corner) = notch_corner(depth_at, zone, load.length_mm, 0.95 * h, shape.arc);
                // A notch in the top, away from the bearing under it, keeps
                // the underside: kv = 1 (6.5.2(2), fig. 6.11(b)), unless the
                // moment there pulls the top (PG-44).
                let middle = (zone.lo + zone.hi) / 2.0;
                let on_top = shape.underside_at.as_ref().is_some_and(|underside| {
                    (underside(middle) - underside(corner)).abs() < (h - h_ef) / 2.0
                }) && !top_pulled_over(zone, segments, uls, kinds);
                let kv = if on_top {
                    1.0
                } else {
                    (kn / (h.sqrt()
                        * ((alpha * (1.0 - alpha)).sqrt()
                            + 0.8 * x / h * (1.0 / alpha - alpha * alpha).sqrt())))
                    .min(1.0)
                };
                for combination in uls {
                    let force = factor(&combination.factors, &reaction) * cos_t;
                    let tau = 1.5 * force / (KCR * b * h_ef);
                    let strength = kv * design.strength(class.fv_k, combination.duration);
                    notch.offer("shear_notch", tau / strength, &combination.label, &names);
                }
            }
        }
        // Compression perpendicular to the fibre direction over the contact area (6.1.5).
        let area = zone.area(load);
        if area > 0.0 {
            let pressed = zone.total(load, true);
            for combination in uls {
                // Divide once: separately rounded stress and strength can disagree at equality.
                let force = factor(&combination.factors, &pressed);
                let strength = design.kmod(combination.duration) * class.fc90_k;
                let utilization = force * design.gamma_m / (area * strength);
                bearing.offer("bearing", utilization, &combination.label, &names);
            }
        }
    }
    (notch.0.into_iter().chain(bearing.0).collect(), unchecked)
}

/// The bounds (largest, smallest) of the signed moment (sagging positive) at
/// each station within `near` of `x`, in every ULS combination.
fn moments_near(
    segments: &[(Segment, Vec<Option<Bending>>)],
    uls: &[Combination],
    kinds: &[usize],
    x: f64,
    near: f64,
) -> Vec<(f64, f64)> {
    let mut bounds = Vec::new();
    for (seg, _) in segments {
        for (j, station) in seg.xs.iter().enumerate() {
            if (station - x).abs() > near {
                continue;
            }
            let values: Vec<f64> = seg.moments.iter().map(|m| m[j]).collect();
            for combination in uls {
                bounds.push(extremes(
                    &combination.factors,
                    kinds,
                    &values,
                    Some(GAMMA_G_FAVOURABLE),
                ));
            }
        }
    }
    bounds
}

/// Review 2026-10-26 PG-44: a hogging moment over an interior support of a
/// continuous member puts a top notch in tension, just as a sagging moment
/// puts a bottom notch in tension at a simply supported end. A near-zero
/// moment over `zone` puts neither face in significant tension.
fn top_pulled_over(
    zone: &Zone,
    segments: &[(Segment, Vec<Option<Bending>>)],
    uls: &[Combination],
    kinds: &[usize],
) -> bool {
    let scale = moments_near(segments, uls, kinds, 0.0, f64::MAX)
        .iter()
        .fold(0.0, |most: f64, (a, b)| most.max(a.abs()).max(b.abs()));
    let near = (zone.hi - zone.lo) / 2.0 + 2.0 * ROUNDING;
    let hogging = moments_near(segments, uls, kinds, (zone.lo + zone.hi) / 2.0, near)
        .iter()
        .fold(0.0, |most: f64, (_, smallest)| most.max(-smallest));
    hogging > ROUNDING * scale
}

/// EN 1995-1-1 6.5.1(2): the stress concentration at a change in depth may be
/// ignored where the change slopes at 1:10 or flatter, or lies on the side
/// in compression.
const NOTCH_SLOPE: f64 = 0.1;

/// Review 2026-10-19 PG-15: where a member's depth changes more steeply than
/// 1:10 on a side that is in tension, away from its bearings (a notch over a
/// bearing is checked with kv, 6.5.2), the stress concentration is not
/// checked; the first such place, as a reason.
pub(super) fn tension_notch(
    shape: &Shape,
    segments: &[(Segment, Vec<Option<Bending>>)],
    zones: &[Zone],
    uls: &[Combination],
    kinds: &[usize],
) -> Option<String> {
    let corners = shape.bending.corners();
    if corners.len() < 3 {
        return None;
    }
    // The signed moments (sagging positive) at the stations within `near` of x.
    let moments = |x: f64, near: f64| moments_near(segments, uls, kinds, x, near);
    let scale = moments(0.0, f64::MAX)
        .iter()
        .fold(0.0, |most: f64, (a, b)| most.max(a.abs()).max(b.abs()));
    let inner = &corners[1..corners.len() - 1];
    for (i, &c) in inner.iter().enumerate() {
        let (before, after) = (corners[i], corners[i + 2]);
        // Underside (0) and top (1); `inward` is the way the edge moves into the member.
        for (side, inward) in [(0, 1.0), (1, -1.0)] {
            let level = |x: f64| shape.bending.edges(x).map(|e| e[side]);
            let stations = [
                (before + c) / 2.0,
                c - ROUNDING,
                c + ROUNDING,
                (c + after) / 2.0,
            ];
            let Some(levels) = stations
                .iter()
                .map(|x| level(*x))
                .collect::<Option<Vec<f64>>>()
            else {
                continue;
            };
            // How fast the edge moves into the member before c, across it (a
            // step) and after it. Where that drops by more than 1:10 the edge
            // has a re-entrant corner: a step, or the floor of a sloped notch;
            // not where it turns in (a cut end tapering off).
            let inwards = |a: usize, b: usize| {
                (levels[b] - levels[a]) * inward / ((stations[b] - stations[a]) * shape.arc)
            };
            let (into, across, out) = (inwards(0, 1), inwards(1, 2), inwards(2, 3));
            if (into - across).max(across - out).max(into - out) <= NOTCH_SLOPE {
                continue;
            }
            // The side the larger moment there pulls; a small reversed moment
            // (variable load on the overhangs only) does not count.
            let (sagging, hogging) = moments(c, 2.0 * ROUNDING)
                .iter()
                .fold((0.0, 0.0), |(s, h): (f64, f64), (largest, smallest)| {
                    (s.max(*largest), h.max(-*smallest))
                });
            let in_tension = sagging.max(hogging) > ROUNDING * scale
                && if side == 0 {
                    sagging >= hogging
                } else {
                    hogging >= sagging
                };
            if !in_tension {
                continue;
            }
            // A notch over a bearing: the edge stays set back from c to it.
            let outer = levels
                .iter()
                .copied()
                .fold(f64::MAX, |most, l| most.min(l * inward))
                * inward;
            let set_back = |x: f64| level(x).is_none_or(|l| (l - outer) * inward > ROUNDING);
            let over_bearing = zones.iter().any(|zone| {
                if zone.lo <= c && c <= zone.hi {
                    return true;
                }
                let (lo, hi) = if zone.hi < c {
                    (zone.hi, c)
                } else {
                    (c, zone.lo)
                };
                let mut probes: Vec<f64> = corners
                    .iter()
                    .filter(|x| lo < **x && **x < hi)
                    .flat_map(|x| [x - ROUNDING, x + ROUNDING])
                    .chain(
                        corners
                            .windows(2)
                            .map(|pair| (pair[0] + pair[1]) / 2.0)
                            .filter(|x| lo < *x && *x < hi),
                    )
                    .collect();
                probes.push(if zone.hi < c {
                    c - ROUNDING
                } else {
                    c + ROUNDING
                });
                probes.into_iter().all(set_back)
            });
            if !over_bearing {
                return Some(format!(
                    "its depth changes more steeply than 1:10 on its {}, which is in tension, at {} mm, away from its bearings: the stress concentration there is not checked (EN 1995-1-1 6.5.1(2))",
                    if side == 0 { "underside" } else { "top" },
                    c.round()
                ));
            }
        }
    }
    None
}

/// EC5 6.5.2, fig. 6.11: `x`, mm, from the middle of the reaction in `zone`
/// to the corner of the notch, where the member is `full` deep again, and
/// that place along the load frame. A notch with a corner on each side takes
/// the farther one. `depth_at` and `length` are along the load frame, `arc`
/// mm per unit of it (review 2026-10-17 PG-3: the half bearing length was
/// taken instead).
fn notch_corner(
    depth_at: &dyn Fn(f64) -> f64,
    zone: &Zone,
    length: f64,
    full: f64,
    arc: f64,
) -> (f64, f64) {
    let middle = (zone.lo + zone.hi) / 2.0;
    let step = 1.0 / arc;
    let corner = |towards: f64| {
        let mut notched = middle;
        loop {
            let next = notched + towards * step;
            if !(0.0..=length).contains(&next) {
                return (0.0, middle);
            }
            if depth_at(next) >= full {
                // The corner lies between the last notched step and this one.
                let (mut a, mut b) = (notched, next);
                for _ in 0..40 {
                    let half = (a + b) / 2.0;
                    if depth_at(half) >= full {
                        b = half;
                    } else {
                        a = half;
                    }
                }
                return ((b - middle).abs() * arc, b);
            }
            notched = next;
        }
    };
    let (ahead, behind) = (corner(1.0), corner(-1.0));
    if ahead.0 >= behind.0 { ahead } else { behind }
}

/// Reactions of a member whose bearings touch or overlap, along its load frame.
pub(super) struct Zone {
    pub(super) lo: f64,
    pub(super) hi: f64,
    reactions: Vec<usize>,
}

impl Zone {
    fn names(&self, load: &MemberLoad) -> String {
        self.reactions
            .iter()
            .map(|r| load.reactions[*r].part.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// The reactions' loads; only those on faces when `on_faces`.
    fn total(&self, load: &MemberLoad, on_faces: bool) -> Loads {
        let mut total = Loads::new();
        for r in &self.reactions {
            let reaction = &load.reactions[*r];
            if on_faces && (reaction.joint.is_some() || reaction.contact_mm2 <= 0.0) {
                continue;
            }
            for (kind, value) in &reaction.loads_n {
                *total.entry(kind.clone()).or_default() += value;
            }
        }
        total
    }

    fn area(&self, load: &MemberLoad) -> f64 {
        self.reactions
            .iter()
            .map(|r| &load.reactions[*r])
            .filter(|r| r.joint.is_none())
            .map(|r| r.contact_mm2)
            .sum()
    }
}

/// Bearing zones of the supports the member stays on.
pub(super) fn zones(load: &MemberLoad) -> Vec<Zone> {
    let mut order: Vec<usize> = (0..load.reactions.len())
        .filter(|r| !load.reactions[*r].lifted_off)
        .collect();
    let span = |r: usize| {
        let reaction = &load.reactions[r];
        (
            reaction.at_mm - reaction.length_mm / 2.0,
            reaction.at_mm + reaction.length_mm / 2.0,
        )
    };
    order.sort_by(|a, b| span(*a).0.total_cmp(&span(*b).0));
    let mut zones: Vec<Zone> = Vec::new();
    for r in order {
        let (lo, hi) = span(r);
        match zones.last_mut() {
            Some(zone) if lo <= zone.hi + 1.0 => {
                zone.hi = zone.hi.max(hi);
                zone.reactions.push(r);
            }
            _ => zones.push(Zone {
                lo,
                hi,
                reactions: vec![r],
            }),
        }
    }
    zones
}
