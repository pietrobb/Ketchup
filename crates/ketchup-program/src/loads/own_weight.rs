//! Own weight of the parts, and what of it no `self_weight()` counts (review run
//! 1790: a member whose own weight takes it over the limit passed, and nothing
//! said it was left out).

use super::{Bearings, lost};
use crate::model::ProgramModel;
use crate::validate::{Issue, Severity, quoted};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Issue kind of members and parts on or by them whose own weight is not counted.
pub const OWN_WEIGHT_UNCOUNTED: &str = "own_weight_uncounted";
/// In the `missing` of every part and joint such a weight would go to.
pub(crate) const OWN_WEIGHT_MISSING: &str =
    "own weight is not counted, its own or that of a part on it or by it (self_weight())";
/// So many parts are named, the rest counted.
const NAMED: usize = 8;

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct MaterialWeight {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kg_m3: Option<f64>,
    /// Per m² of the part's largest face (a layer modelled as one slab).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kg_m2: Option<f64>,
    pub source: String,
}

/// Own weight the program leaves out on purpose (`weight_left_out()`).
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct WeightLeftOut {
    /// None: of every part `self_weight()` does not cover.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags: Option<BTreeSet<String>>,
    pub reason: String,
}

/// The members and the parts resting on them whose own weight is not in the loads.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct OwnWeight {
    /// What they load is not verified.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uncounted: Option<Uncounted>,
    /// Left out on purpose, by reason.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left_out: Vec<LeftOut>,
}

/// `count` parts, the first of them named.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Uncounted {
    pub count: usize,
    pub parts: Vec<String>,
    pub hint: String,
}

/// `count` parts, the first of them named.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct LeftOut {
    pub count: usize,
    pub parts: Vec<String>,
    pub reason: String,
}

fn named(model: &ProgramModel, items: &[usize]) -> Vec<String> {
    (items.iter().take(NAMED))
        .map(|item| model.parts[*item].name.clone())
        .collect()
}

impl OwnWeight {
    pub(super) fn is_empty(&self) -> bool {
        self.uncounted.is_none() && self.left_out.is_empty()
    }

    /// Of the parts that load members with their weight, those `self_weight()`
    /// does not cover; what is not meant so goes to `missing`, by part.
    pub(super) fn of(
        model: &ProgramModel,
        bearings: &Bearings,
        missing: &mut [BTreeSet<String>],
    ) -> Self {
        let loading = loading(model, bearings);
        let mut uncounted = Vec::new();
        let mut meant: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for (item, part) in model.parts.iter().enumerate() {
            if !part.tags.is_disjoint(&model.weight_scope) || !loading[item] {
                continue;
            }
            let stated = (model.weights_left_out.iter())
                .find(|out| (out.tags.as_ref()).is_none_or(|tags| !part.tags.is_disjoint(tags)));
            if let Some(out) = stated {
                meant.entry(&out.reason).or_default().push(item);
            } else {
                missing[item].insert(OWN_WEIGHT_MISSING.to_owned());
                uncounted.push(item);
            }
        }
        let left_out = (meant.into_iter())
            .map(|(reason, items)| LeftOut {
                count: items.len(),
                parts: named(model, &items),
                reason: reason.to_owned(),
            })
            .collect();
        Self {
            uncounted: (!uncounted.is_empty()).then(|| Uncounted {
                count: uncounted.len(),
                parts: named(model, &uncounted),
                hint: hint(model, &uncounted),
            }),
            left_out,
        }
    }
}

/// Whether each part is a member or its weight comes down on one, also through
/// parts that are no carriers (review run 1791: a deck not named as one passed
/// its load on, and its missing weight was not told). So does a part resting on
/// nothing that touches or nearly meets a member (review run 1792): weighed, it
/// leaves that member open ([`lost::told_below`]). What shows a member in other
/// detail (`alternatives()`) weighs nothing more.
fn loading(model: &ProgramModel, bearings: &Bearings) -> Vec<bool> {
    let shown_twice = |item: usize| {
        !model.alternative_tags.is_empty()
            && (model.parts.iter().zip(&bearings.member))
                .any(|(part, member)| *member && model.are_alternatives(part, &model.parts[item]))
    };
    let mut above: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (item, supports) in bearings.supports.iter().enumerate() {
        if !bearings.sink[item] && !shown_twice(item) {
            let mut on: BTreeSet<usize> = (supports.iter().chain(&bearings.stands_on[item]))
                .map(|support| support.supporter)
                .collect();
            if supports.is_empty() {
                let touches = &bearings.touches[item];
                on.extend(touches);
                if touches.is_empty() {
                    let near = lost::nearly_met(item, &model.parts, &bearings.member);
                    on.extend(near.into_iter().map(|(member, _)| member));
                }
            }
            for on in on {
                above.entry(on).or_default().push(item);
            }
        }
    }
    let mut loading = bearings.member.clone();
    let mut next: Vec<usize> = (0..loading.len()).filter(|item| loading[*item]).collect();
    while let Some(item) = next.pop() {
        for &item in above.get(&item).into_iter().flatten() {
            if !std::mem::replace(&mut loading[item], true) {
                next.push(item);
            }
        }
    }
    loading
}

fn hint(model: &ProgramModel, uncounted: &[usize]) -> String {
    let tags: BTreeSet<&str> = (uncounted.iter())
        .flat_map(|item| model.parts[*item].tags.iter().map(String::as_str))
        .collect();
    let carried = if tags.is_empty() {
        "they carry no tag, give them one with tag()".to_owned()
    } else {
        format!("they carry {}", quoted(&mut tags.into_iter()))
    };
    format!(
        "Name their tags in self_weight([...]) ({carried}). If the weight is in a declared load or left out on purpose, say so: weight_left_out([...], reason=\"...\")."
    )
}

impl Uncounted {
    pub(super) fn issue(&self) -> Issue {
        let names = self.parts.join(", ");
        let more = match self.count - self.parts.len() {
            0 => String::new(),
            more => format!(" and {more} more"),
        };
        Issue {
            severity: Severity::Warning,
            kind: OWN_WEIGHT_UNCOUNTED,
            parts: self.parts.clone(),
            message: format!(
                "The own weight of {names}{more} is not counted, so no member it loads can pass."
            ),
            where_mm: None,
            hint: self.hint.clone(),
            source_lines: Vec::new(),
            subject: None,
        }
    }
}
