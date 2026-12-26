//! What the loads of a program do not look at. A support missing there is not
//! one that is gone (review run 1767: a member left out of `load_path()` read
//! as if its posts had been taken away).

use crate::load_path::on_floor;
use crate::model::ProgramModel;
use std::collections::BTreeSet;

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct UnreadSupports {
    /// Why no loads are calculated at all.
    no_loads: Option<&'static str>,
    members: BTreeSet<String>,
    /// Grounded or on the floor: takes its load out of the model.
    grounded: BTreeSet<String>,
    /// Neither a member nor grounded, but declared to carry.
    carriers: BTreeSet<String>,
    /// The parts of every bearing joint, the one that rests first.
    hung: BTreeSet<[String; 2]>,
}

impl UnreadSupports {
    pub(crate) fn of(model: &ProgramModel) -> Self {
        let no_loads = if model.load_paths.is_empty() {
            Some("the program has no load_path()")
        } else if model.weight_scope.is_empty()
            && model.area_loads.is_empty()
            && model.strength_classes.is_empty()
        {
            Some("no load is declared (self_weight() or area_load())")
        } else {
            None
        };
        let mut unread = Self {
            no_loads,
            ..Self::default()
        };
        if no_loads.is_some() {
            return unread;
        }
        let floor = model.floor_z_mm.unwrap_or(0.0);
        unread.grounded = model.grounded_parts();
        for part in &model.parts {
            if on_floor(part, floor) == Some(true) {
                unread.grounded.insert(part.name.clone());
            }
            if model.load_paths.iter().any(|path| path.member(part)) {
                unread.members.insert(part.name.clone());
            } else if (model.load_paths.iter())
                .any(|path| !part.tags.is_disjoint(&path.carrier_tags))
            {
                unread.carriers.insert(part.name.clone());
            }
        }
        unread.hung = (model.joints.iter())
            .filter(|joint| joint.bearing)
            .map(|joint| [joint.parts[0].clone(), joint.parts[1].clone()])
            .collect();
        unread
    }

    /// Whether `on` carries because the program says so, not only for standing
    /// on the ground: a post whose foot is cut away carries no more.
    pub(crate) fn declared_to_carry(&self, on: &str) -> bool {
        self.members.contains(on) || self.carriers.contains(on)
    }

    /// Why the loads would not tell that the member `part` rests on `on`; None:
    /// they would.
    /// `declared`: elsewhere `on` was [declared to carry](Self::declared_to_carry).
    pub(crate) fn why(&self, part: &str, on: &str, declared: bool) -> Option<String> {
        if self.no_loads.is_none() && !self.members.contains(part) {
            return Some(format!(
                "{part} is no load_path() member: what it rests on is not looked at"
            ));
        }
        self.why_not_passed(part, on, declared)
    }

    /// Why the load of `part`, a member or not, would not go on to `on` though
    /// it rests there; None: it would.
    pub(crate) fn why_not_passed(&self, part: &str, on: &str, declared: bool) -> Option<String> {
        if let Some(reason) = self.no_loads {
            return Some(format!("no loads are calculated: {reason}"));
        }
        if self.grounded.contains(part) {
            return Some(format!(
                "{part} is grounded or stands on the floor: what else it rests on is not looked at"
            ));
        }
        let looked_at = self.declared_to_carry(on)
            || self.grounded.contains(on)
            || (self.hung.iter()).any(|[a, b]| a == part && b == on);
        (declared && !looked_at).then(|| {
            format!(
                "{on} is neither a load_path() member nor a carrier, nor on the ground: what rests on it is not looked at"
            )
        })
    }
}
