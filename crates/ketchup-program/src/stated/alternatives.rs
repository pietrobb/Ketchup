//! The representations of `alternatives()` that are made. Parts counted more than
//! once are not put right where nothing says any more that they are one thing
//! (review run 2003).

use super::{Looked, Why};
use crate::model::ProgramModel;
use crate::validate::quoted;
use std::collections::{BTreeMap, BTreeSet};

/// The parts made of each representation, by its tag.
type Set = BTreeMap<String, BTreeSet<String>>;

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Alternatives {
    sets: Vec<Set>,
    made: BTreeSet<String>,
}

/// The representations of the set that `parts` are of.
fn counted<'a>(set: &'a Set, parts: &BTreeSet<&str>) -> Vec<&'a str> {
    (set.iter())
        .filter(|(_, of)| of.iter().any(|part| parts.contains(part.as_str())))
        .map(|(tag, _)| tag.as_str())
        .collect()
}

impl Alternatives {
    pub(super) fn of(model: &ProgramModel) -> Self {
        let made = || model.parts.iter().filter(|part| model.in_production(part));
        let names = |tag: &String| {
            (made().filter(|part| part.tags.contains(tag)))
                .map(|part| part.name.clone())
                .collect()
        };
        Self {
            sets: (model.alternative_tags.iter())
                .map(|set| set.iter().map(|tag| (tag.clone(), names(tag))).collect())
                .collect(),
            made: made().map(|part| part.name.clone()).collect(),
        }
    }

    /// The same with the parts called as `now` calls them.
    pub(super) fn called(&self, now: impl Fn(&str) -> String) -> Self {
        let names = |names: &BTreeSet<String>| names.iter().map(|name| now(name)).collect();
        Self {
            sets: (self.sets.iter())
                .map(|set| (set.iter().map(|(tag, of)| (tag.clone(), names(of)))).collect())
                .collect(),
            made: names(&self.made),
        }
    }

    /// Whether `parts`, counted more than once `there`, are said to be one thing
    /// here too, if they are still made.
    pub(super) fn looked(&self, there: &Self, parts: &[&str]) -> Looked {
        let still: BTreeSet<&str> = (parts.iter().copied())
            .filter(|&part| self.made.contains(part))
            .collect();
        let twice = |stated: &'_ Self| {
            (stated.sets.iter())
                .map(|set| counted(set, &still))
                .find(|tags| tags.len() > 1)
                .map(|tags| quoted(&mut tags.into_iter()))
        };
        match twice(there) {
            Some(tags) if twice(self).is_none() => Looked::No(Why::NoAlternatives(tags)),
            _ => Looked::Yes,
        }
    }
}
