//! What a program declares to hold its parts. A part that hangs in the air is
//! not put right by an edit that only declares it grounded, or the floor where it
//! hangs (review run 1993).

use super::{Looked, Why, within};
use crate::eval::number_text;
use crate::load_path::on_floor;
use crate::model::ProgramModel;
use crate::relations::{Relation, RelationKind};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq)]
struct Hold {
    grounded: bool,
    /// Whether it stands on the floor; `None` where that is not known.
    on_floor: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Held {
    parts: BTreeMap<String, Hold>,
    floor_mm: Option<f64>,
    /// A bought part whose file is not read, while nothing is said to float.
    unread: Option<String>,
}

impl Held {
    pub(super) fn of(model: &ProgramModel) -> Self {
        let grounded = model.grounded_parts();
        let floor = model.floor_z_mm.unwrap_or(0.0);
        Self {
            parts: (model.parts.iter())
                .map(|part| {
                    let hold = Hold {
                        grounded: grounded.contains(&part.name),
                        on_floor: on_floor(part, floor),
                    };
                    (part.name.clone(), hold)
                })
                .collect(),
            floor_mm: model.floor_z_mm,
            unread: (model.parts.iter())
                .find(|part| part.unread_import().is_some())
                .map(|part| part.name.clone()),
        }
    }

    /// The same with the parts called as `now` calls them.
    pub(super) fn called(&self, now: impl Fn(&str) -> String) -> Self {
        Self {
            parts: (self.parts.iter())
                .map(|(name, hold)| (now(name), *hold))
                .collect(),
            floor_mm: self.floor_mm,
            unread: self.unread.as_deref().map(now),
        }
    }

    fn floor(&self) -> f64 {
        self.floor_mm.unwrap_or(0.0)
    }

    /// Whether `part`, which is not said to float here, where the parts sit as in
    /// `relations`, would not float either by what is declared `there`.
    pub(super) fn looked(
        &self,
        there: &Self,
        part: &str,
        relations: &BTreeMap<[String; 2], Relation>,
    ) -> Looked {
        if let Some(unread) = &self.unread {
            return Looked::No(Why::Unread(unread.clone()));
        }
        let holds = |hold: &Hold| hold.grounded || hold.on_floor != Some(false);
        if self.floor_mm.is_none() && !self.parts.values().any(holds) {
            return Looked::No(Why::NothingStands);
        }
        let same_floor = (self.floor() - there.floor()).abs() < f64::EPSILON;
        let joined = joined(part, relations);
        // The part itself first, then the others by name.
        let mut stated = None;
        for name in std::iter::once(part).chain(joined.iter().copied().filter(|name| *name != part))
        {
            let Some(hold) = self.parts.get(name) else {
                continue;
            };
            let stands = hold.on_floor == Some(true);
            if !hold.grounded && !stands {
                continue;
            }
            // A part only this report has brought its own hold with it.
            if (there.parts.get(name)).is_none_or(|was| was.grounded) || (stands && same_floor) {
                return Looked::Yes;
            }
            stated.get_or_insert((name, hold.grounded));
        }
        let Some((name, grounded)) = stated else {
            return Looked::Yes;
        };
        let touches = (relations.iter()).any(|(pair, relation)| {
            pair.iter().any(|name| name == part) && relation.kind != RelationKind::Gap
        });
        let (touching, name) = match (touches, name == part) {
            (false, true) => (format!("{part} touches no other part and"), "it"),
            (_, true) => (part.to_owned(), "it"),
            (_, false) => (part.to_owned(), name),
        };
        let why = if grounded {
            format!("{name} is declared grounded")
        } else {
            let floor = number_text(self.floor());
            format!("the floor is declared at z = {floor} mm, where {name} stands")
        };
        Looked::Settled(format!("{touching} is held only because {why}"))
    }
}

/// The parts joined to `part` by faces or joints, through each other, and itself.
fn joined<'a>(part: &'a str, relations: &'a BTreeMap<[String; 2], Relation>) -> BTreeSet<&'a str> {
    let mut reached = BTreeSet::from([part]);
    let mut left: Vec<&[String; 2]> = (relations.iter())
        .filter(|(_, relation)| {
            let joint_mm = (relation.joints.iter())
                .map(|joint| joint.max_gap_mm.unwrap_or(0.0))
                .reduce(f64::max);
            // Boxes that overlap hold each other until the solids are measured.
            relation.kind == RelationKind::Overlap || within(relation, joint_mm.unwrap_or(0.0))
        })
        .map(|(pair, _)| pair)
        .collect();
    loop {
        let (near, far): (Vec<_>, Vec<_>) =
            (left.into_iter()).partition(|pair| pair.iter().any(|name| reached.contains(&**name)));
        if near.is_empty() {
            return reached;
        }
        reached.extend(near.into_iter().flatten().map(String::as_str));
        left = far;
    }
}
