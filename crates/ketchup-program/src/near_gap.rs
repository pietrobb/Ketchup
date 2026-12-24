//! Parts that almost touch: a gap wider than the contact fit but under
//! [`NEAR_GAP_MM`] is usually a slip of a sum, and neither a collision nor a
//! missing contact names it. A gap the program states is meant: `expect_gap()`
//! (any distance condition of the pair) checks it, and a joint of the pair
//! checks it against its `max_gap`. Parts whose boxes overlap, such as a pin in
//! its hole or a panel in its groove, are fits, not gaps, and are left alone.

use crate::exact::{ExactShapes, box_is_solid, measured_pairs};
use crate::imported::same_assembly_placement;
use crate::model::{Part, ProgramModel};
use crate::near_pairs::near_pairs;
use crate::validate::{Issue, Severity};
use ketchup_model::tolerance::{CONTACT_FIT_MM, NEAR_GAP_MM};
use std::collections::BTreeSet;
use std::ops::ControlFlow;

/// Issue kind of two parts that almost touch.
pub const NEAR_GAP: &str = "near_gap";
/// Issue kind of two parts whose boxes almost touch while only the exact
/// solids can say how far apart they are.
pub const NEAR_GAP_UNVERIFIED: &str = "near_gap_unverified";

/// Most pairs one report lists: boards a loop sets 0.5 mm apart are one slip.
const MAX_NEAR_GAPS: usize = 100;

/// The pairs whose boxes almost touch without the program saying so, in model
/// order, and whether more than [`MAX_NEAR_GAPS`] do.
fn unstated(model: &ProgramModel) -> (Vec<(&Part, &Part)>, bool) {
    let parts = &model.parts;
    let bounds: Vec<_> = parts.iter().map(Part::world_bounds).collect();
    let solids = (0..parts.len())
        .filter(|index| parts[*index].is_solid() && parts[*index].unread_import().is_none())
        .collect();
    let mut found = Vec::new();
    near_pairs(&bounds, solids, NEAR_GAP_MM, |left, right| {
        let (a, b) = (left.min(right), left.max(right));
        let (box_a, box_b) = (parts[a].obb(), parts[b].obb());
        let separation = box_a.separation(&box_b);
        if separation > CONTACT_FIT_MM
            && separation < NEAR_GAP_MM
            && box_a.distance(&box_b) < NEAR_GAP_MM
        {
            found.push((a, b));
        }
        ControlFlow::Continue(())
    });
    if found.is_empty() {
        return (Vec::new(), false);
    }
    found.sort_unstable();
    let distances = measured_pairs(model);
    let stated: BTreeSet<(&str, &str)> = distances
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .chain(
            (model.joints.iter()).map(|joint| (joint.parts[0].as_str(), joint.parts[1].as_str())),
        )
        .flat_map(|(a, b)| [(a, b), (b, a)])
        .collect();
    let mut pairs: Vec<_> = found
        .into_iter()
        .map(|(a, b)| (&parts[a], &parts[b]))
        .filter(|(a, b)| {
            !stated.contains(&(a.name.as_str(), b.name.as_str()))
                && !model.are_alternatives(a, b)
                && !same_assembly_placement(a, b)
        })
        .take(MAX_NEAR_GAPS + 1)
        .collect();
    let more = pairs.len() > MAX_NEAR_GAPS;
    pairs.truncate(MAX_NEAR_GAPS);
    (pairs, more)
}

/// The almost touching pairs whose boxes misstate their solids, by name: the
/// exact check measures how far apart they are.
#[must_use]
pub fn pairs_to_measure(model: &ProgramModel) -> BTreeSet<(String, String)> {
    unstated(model)
        .0
        .into_iter()
        .filter(|(a, b)| !box_is_solid(a) || !box_is_solid(b))
        .map(|(a, b)| {
            let (first, second) = (a.name.clone(), b.name.clone());
            if first <= second {
                (first, second)
            } else {
                (second, first)
            }
        })
        .collect()
}

pub(crate) fn issues(model: &ProgramModel, exact: &ExactShapes, issues: &mut Vec<Issue>) {
    let (pairs, more) = unstated(model);
    for (a, b) in pairs {
        let boxes = box_is_solid(a) && box_is_solid(b);
        let gap = if boxes {
            Some(a.obb().distance(&b.obb()))
        } else {
            exact.between(a, b).and_then(|pair| pair.gap_mm())
        };
        if gap.is_none_or(|gap| gap > CONTACT_FIT_MM && gap < NEAR_GAP_MM) {
            issues.push(issue(a, b, gap));
        }
    }
    if more {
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
    }
}

/// `gap`: the distance of the solids, `None` when only the exact ones know it.
fn issue(a: &Part, b: &Part, gap: Option<f64>) -> Issue {
    let text = |value: f64| crate::eval::number_text((value * 1000.0).round() / 1000.0 + 0.0);
    let (direction, separation) = a.obb().separating_axis(&b.obb());
    let [x, y, z] = direction.map(text);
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
                "the boxes of {} and {} are {} mm apart; how far apart the solids are was not measured",
                a.name,
                b.name,
                text(separation)
            ),
        ),
    };
    Issue {
        source_lines: Vec::new(),
        severity: Severity::Warning,
        kind,
        parts: vec![a.name.clone(), b.name.clone()],
        message,
        where_mm: Some((sides.map(|side| side[0]), sides.map(|side| side[1]))),
        hint: format!(
            "If they should touch, close the gap along ({x}, {y}, {z}) from {} to {}; if it is \
             meant, state it with expect_gap({:?}, {:?}, {}), which then checks it.",
            a.name,
            b.name,
            a.name,
            b.name,
            text(gap.unwrap_or(separation))
        ),
    }
}
