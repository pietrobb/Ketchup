//! Parts that almost touch: a gap wider than the contact fit but under
//! [`NEAR_GAP_MM`] is usually a slip of a sum, and neither a collision nor a
//! missing contact names it. A gap the program states is meant: `expect_gap()`
//! (any distance condition of the pair) checks it, and a joint of the pair
//! checks it against its `max_gap`. A part lying in a hole, pocket, cut or notch
//! made for it is a fit, not a gap, and is left alone. Other parts whose boxes
//! overlap while a solid is smaller than its box (one in the corner of an
//! angle) are asked like any others, on the exact solids.

use crate::exact::{ExactShapes, box_is_solid, measured_pairs};
use crate::frame::{self, Obb};
use crate::imported::same_assembly_placement;
use crate::model::{Part, ProgramBooleanKind, ProgramModel, ProgramOperation, profile_bounds};
use crate::near_pairs::near_pairs;
use crate::validate::{Issue, Severity};
use ketchup_geometry::linalg::{dot, length};
use ketchup_model::tolerance::{CONTACT_FIT_MM, NEAR_GAP_MM};
use std::collections::BTreeSet;
use std::f64::consts::SQRT_2;
use std::ops::ControlFlow;

/// Issue kind of two parts that almost touch.
pub const NEAR_GAP: &str = "near_gap";
/// Issue kind of two parts that may almost touch while only the exact solids
/// can say how far apart they are.
pub const NEAR_GAP_UNVERIFIED: &str = "near_gap_unverified";

/// Most pairs one report lists: boards a loop sets 0.5 mm apart are one slip.
const MAX_NEAR_GAPS: usize = 100;

/// Two parts that may almost touch, and how far apart their boxes are
/// (negative: they overlap).
struct Near<'a> {
    a: &'a Part,
    b: &'a Part,
    boxes_mm: f64,
}

impl Near<'_> {
    /// Whether the boxes leave no gap, so only the exact solids can have one.
    fn boxes_meet(&self) -> bool {
        self.boxes_mm <= CONTACT_FIT_MM
    }

    fn boxes_are_solids(&self) -> bool {
        box_is_solid(self.a) && box_is_solid(self.b)
    }
}

/// The pairs that may almost touch without the program saying so, in model
/// order; those whose boxes meet only when `meeting`.
fn unstated(model: &ProgramModel, meeting: bool) -> Vec<Near<'_>> {
    let parts = &model.parts;
    let bounds: Vec<_> = parts.iter().map(Part::world_bounds).collect();
    let boxed: Vec<bool> = parts.iter().map(box_is_solid).collect();
    let solids = (0..parts.len())
        .filter(|index| parts[*index].is_solid() && parts[*index].unread_import().is_none())
        .collect();
    let mut found = Vec::new();
    near_pairs(&bounds, solids, NEAR_GAP_MM, |left, right| {
        let (a, b) = (left.min(right), left.max(right));
        let (box_a, box_b) = (parts[a].obb(), parts[b].obb());
        let boxes_mm = box_a.separation(&box_b);
        let near = if boxes_mm <= CONTACT_FIT_MM {
            meeting && !(boxed[a] && boxed[b])
        } else {
            boxes_mm < NEAR_GAP_MM && box_a.distance(&box_b) < NEAR_GAP_MM
        };
        if near {
            found.push((a, b, boxes_mm));
        }
        ControlFlow::Continue(())
    });
    if found.is_empty() {
        return Vec::new();
    }
    found.sort_unstable_by_key(|(a, b, _)| (*a, *b));
    let distances = measured_pairs(model);
    let stated: BTreeSet<(&str, &str)> = distances
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .chain(
            (model.joints.iter()).map(|joint| (joint.parts[0].as_str(), joint.parts[1].as_str())),
        )
        .flat_map(|(a, b)| [(a, b), (b, a)])
        .collect();
    found
        .into_iter()
        .map(|(a, b, boxes_mm)| Near {
            a: &parts[a],
            b: &parts[b],
            boxes_mm,
        })
        .filter(|Near { a, b, .. }| {
            !stated.contains(&(a.name.as_str(), b.name.as_str()))
                && !model.are_alternatives(a, b)
                && !same_assembly_placement(a, b)
        })
        .collect()
}

/// The pairs whose boxes almost touch but misstate their solids, by name: the
/// exact check measures how far apart they are. It measures those whose boxes
/// meet anyway, for the collisions.
#[must_use]
pub fn pairs_to_measure(model: &ProgramModel) -> BTreeSet<(String, String)> {
    unstated(model, false)
        .into_iter()
        .filter(|near| !near.boxes_are_solids())
        .take(MAX_NEAR_GAPS + 1)
        .map(|Near { a, b, .. }| {
            let (first, second) = (a.name.clone(), b.name.clone());
            if first <= second {
                (first, second)
            } else {
                (second, first)
            }
        })
        .collect()
}

/// Whether one of `a` and `b` lies in the other as in its place: what its
/// pieces (a bolt's shank and its head) share with the other's box lies in one
/// hole, pocket, cut or notch each. The clearance around it is its fit; a
/// piece almost touching the other from outside, as a head over its seat, is not.
fn fitted(a: &Part, b: &Part) -> bool {
    [(a, b), (b, a)].into_iter().any(|(host, guest)| {
        let host_box = host.obb();
        let mut placed = false;
        for (min, max) in guest.piece_bounds() {
            let piece = Obb::new(guest.at_mm, &guest.rotation, min, max);
            let apart = piece.separation(&host_box);
            if apart > CONTACT_FIT_MM && apart < NEAR_GAP_MM {
                return false;
            }
            if apart >= -CONTACT_FIT_MM {
                continue;
            }
            let shared: Vec<_> = frame::intersection_vertices(&[host_box, piece], CONTACT_FIT_MM)
                .into_iter()
                .map(|at| host.to_local(at))
                .collect();
            if !in_one_void(host, &shared) {
                return false;
            }
            placed = true;
        }
        placed
    })
}

/// Whether the points `shared`, in the frame of `part`, lie in one hole,
/// pocket, cut or subtracted notch of it, by the bounds of the last three.
/// They are corners of a box, which reach past a round pin inside it. The
/// depth of a cut is left out: a part below its floor would collide.
fn in_one_void(part: &Part, shared: &[[f64; 3]]) -> bool {
    let within = |min: [f64; 3], max: [f64; 3]| {
        shared.iter().all(|at| {
            (0..3).all(|i| at[i] >= min[i] - CONTACT_FIT_MM && at[i] <= max[i] + CONTACT_FIT_MM)
        })
    };
    let hole = part.finished_holes().any(|(hole, (entry, inward))| {
        let Some(inward) = frame::normalized(inward) else {
            return false;
        };
        let reach = hole.diameter_mm / 2.0 * SQRT_2 + CONTACT_FIT_MM;
        shared.iter().all(|at| {
            let from: [f64; 3] = std::array::from_fn(|i| at[i] - entry[i]);
            let depth = dot(from, inward);
            let aside = length(std::array::from_fn(|i| from[i] - depth * inward[i]));
            aside <= reach
                && depth >= -CONTACT_FIT_MM
                && (hole.through || depth <= hole.depth_mm + CONTACT_FIT_MM)
        })
    });
    let pocket = || {
        part.finished_pockets().any(|(_, corners)| {
            let side = |pick: fn(f64, f64) -> f64, from: f64| {
                std::array::from_fn(|i| corners.iter().map(|at| at[i]).fold(from, pick))
            };
            within(
                side(f64::min, f64::INFINITY),
                side(f64::max, f64::NEG_INFINITY),
            )
        })
    };
    let cut = || {
        part.operations.iter().zip(1..).any(|(operation, after)| {
            let ProgramOperation::Cut(cut) = operation else {
                return false;
            };
            let (min, max) = profile_bounds(&cut.segments);
            let (min, max) = part.bounds_after(
                after,
                (
                    [min[0], min[1], f64::NEG_INFINITY],
                    [max[0], max[1], f64::INFINITY],
                ),
            );
            within(min, max)
        })
    };
    let notch = || {
        part.finished_booleans().any(|(boolean, tool)| {
            boolean.kind == ProgramBooleanKind::Subtract
                && shared
                    .iter()
                    .all(|at| tool.contains(part.to_world(*at), CONTACT_FIT_MM))
        })
    };
    hole || pocket() || cut() || notch()
}

pub(crate) fn issues(model: &ProgramModel, exact: &ExactShapes, issues: &mut Vec<Issue>) {
    // Pairs whose boxes meet are asked once the exact check answered them:
    // until then its own state and `collision_unverified` say it is open.
    let mut listed = 0;
    for near in unstated(model, *exact != ExactShapes::default()) {
        let measured = exact.between(near.a, near.b);
        if near.boxes_meet() && measured.is_none() {
            continue;
        }
        let gap = if near.boxes_are_solids() {
            Some(near.a.obb().distance(&near.b.obb()))
        } else {
            measured.and_then(|pair| pair.gap_mm())
        };
        if gap.is_some_and(|gap| gap <= CONTACT_FIT_MM || gap >= NEAR_GAP_MM)
            || near.boxes_meet() && fitted(near.a, near.b)
        {
            continue;
        }
        if listed == MAX_NEAR_GAPS {
            issues.push(Issue {
                source_lines: Vec::new(),
                severity: Severity::Warning,
                kind: NEAR_GAP,
                parts: Vec::new(),
                message: format!(
                    "more than {MAX_NEAR_GAPS} pairs of parts almost touch; the first {MAX_NEAR_GAPS} are listed"
                ),
                where_mm: None,
                hint: "Correct the spacing the parts share, or state it with expect_gap() in their loop."
                    .to_owned(),
            });
            break;
        }
        listed += 1;
        issues.push(issue(&near, gap));
    }
}

/// `gap`: the distance of the solids, `None` when only the exact ones know it.
fn issue(near: &Near, gap: Option<f64>) -> Issue {
    let (a, b) = (near.a, near.b);
    let text = |value: f64| crate::eval::number_text((value * 1000.0).round() / 1000.0 + 0.0);
    let (low, high) = (a.world_bounds(), b.world_bounds());
    let sides: [[f64; 2]; 3] = std::array::from_fn(|axis| {
        let from = low.0[axis].max(high.0[axis]);
        let to = low.1[axis].min(high.1[axis]);
        [from.min(to), from.max(to)]
    });
    let (kind, message) = match gap {
        Some(gap) => (
            NEAR_GAP,
            format!(
                "{} and {} almost touch: {} mm apart, under {} mm",
                a.name,
                b.name,
                text(gap),
                text(NEAR_GAP_MM)
            ),
        ),
        None => (
            NEAR_GAP_UNVERIFIED,
            format!(
                "the boxes of {} and {} {}; how far apart the solids are was not measured",
                a.name,
                b.name,
                if near.boxes_meet() {
                    "meet".to_owned()
                } else {
                    format!("are {} mm apart", text(near.boxes_mm))
                }
            ),
        ),
    };
    let meant = |gap: f64| {
        format!(
            "if it is meant, state it with expect_gap({:?}, {:?}, {}), which then checks it.",
            a.name,
            b.name,
            text(gap)
        )
    };
    let hint = match gap {
        // The boxes' own axis would mislead: the gap is inside them.
        Some(gap) if near.boxes_meet() => format!(
            "If they should touch, move or resize one of them by the gap; {}",
            meant(gap)
        ),
        None if near.boxes_meet() => {
            "Validate again: the exact solids measure the gap; or state it with expect_gap()."
                .to_owned()
        }
        _ => {
            let [x, y, z] = a.obb().separating_axis(&b.obb()).0.map(text);
            format!(
                "If they should touch, close the gap along ({x}, {y}, {z}) from {} to {}; {}",
                a.name,
                b.name,
                meant(gap.unwrap_or(near.boxes_mm))
            )
        }
    };
    Issue {
        source_lines: Vec::new(),
        severity: Severity::Warning,
        kind,
        parts: vec![a.name.clone(), b.name.clone()],
        message,
        where_mm: Some((sides.map(|side| side[0]), sides.map(|side| side[1]))),
        hint,
    }
}
