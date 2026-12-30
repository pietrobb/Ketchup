//! The overlaps a program allows by what it declares: the volume of a joint, or
//! alternatives of which one is made. Solids that reach into each other as before
//! are not put right by it (review run 1993).

use super::{Looked, Why};
use crate::eval::number_text;
use crate::exact::box_is_solid;
use crate::model::{Part, ProgramModel};
use crate::relations::{OverlapStatus, Relation};
use crate::validate::{contains, overlap};
use std::collections::{BTreeMap, BTreeSet};

type Region = ([f64; 3], [f64; 3]);

/// What the joints of a pair allow, and what the two share.
#[derive(Clone, Debug, Default, PartialEq)]
struct Jointed {
    volumes: Vec<(String, Region)>,
    shared: Option<Region>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Overlaps {
    /// By the two parts in name order.
    joints: BTreeMap<[String; 2], Jointed>,
    /// The parts that are whole boxes, whose overlap needs no measuring.
    whole: BTreeSet<String>,
}

fn sorted(mut pair: [String; 2]) -> [String; 2] {
    pair.sort_unstable();
    pair
}

impl Overlaps {
    pub(super) fn of(model: &ProgramModel) -> Self {
        let volumes: Vec<_> = (model.joints.iter())
            .filter_map(|joint| Some((joint, joint.volume_mm?)))
            .collect();
        if volumes.is_empty() && model.alternative_tags.is_empty() {
            return Self::default();
        }
        let parts: BTreeMap<&str, &Part> = (model.parts.iter())
            .map(|part| (part.name.as_str(), part))
            .collect();
        let mut joints: BTreeMap<_, Jointed> = BTreeMap::new();
        for (joint, volume) in volumes {
            let [a, b] = [0, 1].map(|end| parts.get(joint.parts[end].as_str()));
            let Some((a, b)) = a.zip(b) else {
                continue;
            };
            let jointed = joints.entry(sorted(joint.parts.clone())).or_default();
            jointed.shared = overlap(a, b);
            jointed.volumes.push((joint.name.clone(), volume));
        }
        Self {
            joints,
            whole: (model.parts.iter())
                .filter(|part| box_is_solid(part))
                .map(|part| part.name.clone())
                .collect(),
        }
    }

    /// The same with the parts called as `now` calls them.
    pub(super) fn called(&self, now: impl Fn(&str) -> String) -> Self {
        Self {
            joints: (self.joints.iter())
                .map(|([a, b], jointed)| (sorted([now(a), now(b)]), jointed.clone()))
                .collect(),
            whole: self.whole.iter().map(|name| now(name)).collect(),
        }
    }

    /// Whether the pair, which is not said to collide here, would not collide
    /// either by what is declared `there`.
    pub(super) fn looked(&self, there: &Self, pair: Option<&Relation>) -> Looked {
        let Some(relation) = pair else {
            return Looked::Yes;
        };
        let parts = sorted(relation.parts.clone());
        let [a, b] = &parts;
        let by = match relation.status {
            Some(OverlapStatus::Joint) => {
                let Some((jointed, shared)) =
                    (self.joints.get(&parts)).and_then(|jointed| Some((jointed, jointed.shared?)))
                else {
                    return Looked::Yes;
                };
                let allowing = |jointed: &Jointed| {
                    (jointed.volumes.iter())
                        .find(|(_, volume)| contains(*volume, shared))
                        .map(|(name, _)| name.clone())
                };
                // The joint was there: it is the parts that moved into its volume.
                if there.joints.get(&parts).and_then(allowing).is_some() {
                    return Looked::Yes;
                }
                let Some(joint) = allowing(jointed) else {
                    return Looked::Yes;
                };
                format!("the volume of the joint {joint:?} allows it")
            }
            Some(OverlapStatus::Alternatives) => {
                "alternatives() allows it: only one of them is made".to_owned()
            }
            _ => return Looked::Yes,
        };
        let whole = parts.iter().all(|name| self.whole.contains(name));
        match relation.depth_mm.filter(|_| whole) {
            Some(depth) => Looked::Settled(format!(
                "{a} and {b} overlap by {} mm; {by}",
                number_text(depth)
            )),
            None => Looked::No(Why::OverlapAllowed {
                parts: parts.join(" and "),
                by,
            }),
        }
    }
}
