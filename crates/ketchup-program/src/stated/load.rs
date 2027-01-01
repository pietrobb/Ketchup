//! The loads a program declares. A load that reached no member, or a member
//! braced from too small a part, is not put right where nothing loads the part
//! or checks the member any more (review run 1999).

use super::{Looked, Why};
use crate::Report;
use crate::loads::{
    ANCHORAGE_SMALL, AREA_LOAD_EDGE_ON, LOAD_UNASSIGNED, OWN_WEIGHT_UNCOUNTED, SELF_WEIGHT,
    STRENGTH_CLASSES, area_load, load_path,
};
use crate::model::{Part, ProgramModel};
use crate::validate::Issue;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// Why a report did not look for a problem of the loads.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum NotLoaded {
    NoLoadPath,
    NoLoads,
    /// The part whose load is not declared any more.
    Part(String),
    LeftOut(String),
    /// The calls that are gone.
    NotDeclared(Vec<String>),
}

impl fmt::Display for NotLoaded {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoLoadPath => write!(f, "no load_path() is declared, so no loads are calculated"),
            Self::NoLoads => write!(f, "no self_weight() or area_load() is declared"),
            Self::Part(part) => write!(f, "no self_weight() or area_load() loads {part}"),
            Self::LeftOut(part) => {
                write!(f, "weight_left_out() leaves out the own weight of {part}")
            }
            Self::NotDeclared(calls) => {
                let are = if calls.len() == 1 { "is" } else { "are" };
                write!(f, "{} {are} not declared", calls.join(", "))
            }
        }
    }
}

/// A call that declares a load, its members or strength classes.
#[derive(Clone, Debug, PartialEq)]
struct Call {
    /// Of an area load or a load path, which may be called otherwise.
    kind: Option<String>,
    /// The parts it is about.
    on: BTreeSet<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Declared {
    load_path: bool,
    strengths: bool,
    self_weight: bool,
    area_loads: BTreeSet<String>,
    /// The parts with a load of their own, by their names in the report, as they
    /// are called now.
    loaded: BTreeMap<String, String>,
    /// As the program writes them.
    calls: BTreeMap<String, Call>,
}

fn calls(model: &ProgramModel) -> BTreeMap<String, Call> {
    let on = |about: &dyn Fn(&Part) -> bool| -> BTreeSet<String> {
        (model.parts.iter().filter(|part| about(part)))
            .map(|part| part.name.clone())
            .collect()
    };
    let mut calls: BTreeMap<String, Call> = (model.area_loads.iter())
        .map(|load| {
            let call = Call {
                kind: Some(load.kind.clone()),
                on: on(&|part| !part.tags.is_disjoint(&load.on)),
            };
            (area_load(&load.name), call)
        })
        .collect();
    for path in &model.load_paths {
        let call = calls.entry(load_path(path)).or_insert_with(|| Call {
            kind: Some("load_path".to_owned()),
            on: BTreeSet::new(),
        });
        call.on.extend(on(&|part| path.member(part)));
    }
    if !model.weight_scope.is_empty() {
        let on = on(&|part| !part.tags.is_disjoint(&model.weight_scope));
        calls.insert(SELF_WEIGHT.to_owned(), Call { kind: None, on });
    }
    if !model.strength_classes.is_empty() {
        let on = on(&|part| {
            (part.material.as_ref())
                .is_some_and(|material| model.strength_classes.contains_key(material))
        });
        calls.insert(STRENGTH_CLASSES.to_owned(), Call { kind: None, on });
    }
    calls
}

impl Declared {
    pub(super) fn of(model: &ProgramModel) -> Self {
        let loaded = |tags: &BTreeSet<String>| {
            !tags.is_disjoint(&model.weight_scope)
                || (model.area_loads.iter()).any(|load| !tags.is_disjoint(&load.on))
        };
        Self {
            load_path: !model.load_paths.is_empty(),
            strengths: !model.strength_classes.is_empty(),
            self_weight: !model.weight_scope.is_empty(),
            area_loads: (model.area_loads.iter())
                .map(|load| load.name.clone())
                .collect(),
            loaded: (model.parts.iter())
                .filter(|part| loaded(&part.tags))
                .map(|part| (part.name.clone(), part.name.clone()))
                .collect(),
            calls: calls(model),
        }
    }

    /// The same with the parts called as `now` calls them.
    pub(super) fn called(&self, now: impl Fn(&str) -> String) -> Self {
        let mut declared = self.clone();
        for name in declared.loaded.values_mut() {
            *name = now(name);
        }
        for call in declared.calls.values_mut() {
            call.on = call.on.iter().map(|name| now(name)).collect();
        }
        declared
    }

    /// Whether the program still declares what `told` says no member, or not every
    /// part named, is checked with. A call that went with all its parts leaves
    /// nothing to check.
    pub(super) fn declares(&self, there: &Self, told: &Issue, [is, was]: [&Report; 2]) -> Looked {
        let declared: Vec<&String> = match &told.subject {
            Some(call) => vec![call],
            None => (was.loads.uncalculated.iter())
                .filter(|open| open.issue().message == told.message)
                .flat_map(|open| &open.declared)
                .collect(),
        };
        let gone = |call: &String| {
            let Some(asked) = there
                .calls
                .get(call)
                .filter(|_| !self.calls.contains_key(call))
            else {
                return false;
            };
            let renamed = (self.calls.iter()).any(|(name, call)| {
                call.kind.is_some() && call.kind == asked.kind && !there.calls.contains_key(name)
            });
            !renamed && (asked.on.is_empty() || asked.on.iter().any(|part| is.has_part(part)))
        };
        let gone: Vec<String> = (declared.into_iter().filter(|call| gone(call)))
            .cloned()
            .collect();
        if gone.is_empty() {
            Looked::Yes
        } else {
            Looked::No(Why::NotLoaded(NotLoaded::NotDeclared(gone)))
        }
    }

    fn not_calculated(&self, kind: &str) -> Option<NotLoaded> {
        let unloaded = !self.self_weight && self.area_loads.is_empty();
        if !self.load_path {
            Some(NotLoaded::NoLoadPath)
        } else if unloaded && (!self.strengths || kind == OWN_WEIGHT_UNCOUNTED) {
            Some(NotLoaded::NoLoads)
        } else {
            None
        }
    }

    /// Whether what `told` found in the loads of the report `was` was looked for
    /// in the report `is`. `members`: those of its load path and that of `was`.
    pub(super) fn looked(
        &self,
        there: &Self,
        told: &Issue,
        parts: &[&str],
        [is, was]: [&Report; 2],
        members: [&BTreeSet<String>; 2],
        later: bool,
    ) -> Looked {
        let not_loaded = |why| Looked::No(Why::NotLoaded(why));
        if let Some(why) = self.not_calculated(told.kind) {
            return not_loaded(why);
        }
        // An edit that asks for more brings what then fails.
        let Some(first) = told.parts.first().filter(|_| later) else {
            return Looked::Yes;
        };
        match told.kind {
            LOAD_UNASSIGNED => (there.loaded.get(first))
                .filter(|part| !self.loaded.values().any(|loaded| loaded == *part))
                .map_or(Looked::Yes, |part| {
                    not_loaded(NotLoaded::Part(part.clone()))
                }),
            AREA_LOAD_EDGE_ON => {
                let loads = was.loads.edge_on.get(first).into_iter().flatten();
                let gone = |name: &&String| !self.area_loads.contains(*name);
                match loads
                    .clone()
                    .next()
                    .filter(|_| loads.clone().all(|name| gone(&name)))
                {
                    Some(name) => Looked::No(Why::NotStated {
                        what: "the area load",
                        name: name.clone(),
                    }),
                    None => Looked::Yes,
                }
            }
            ANCHORAGE_SMALL => (parts.iter())
                .find(|&&part| members[1].contains(part) && !members[0].contains(part))
                .map_or(Looked::Yes, |&part| {
                    Looked::No(Why::NoMember(part.to_owned()))
                }),
            OWN_WEIGHT_UNCOUNTED => (is.loads.own_weight.left_out.iter())
                .flat_map(|out| &out.parts)
                .find(|part| parts.contains(&part.as_str()))
                .map_or(Looked::Yes, |part| {
                    not_loaded(NotLoaded::LeftOut(part.clone()))
                }),
            _ => Looked::Yes,
        }
    }
}
