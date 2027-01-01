//! Declared loads and strength classes that are used nowhere: the program has
//! no load-path member (review run 1788: the check of an overloaded member
//! vanished with its `load_path()` line, and the program passed), or a load
//! is on no part (review run 1789: with its tag misspelled the member passed
//! without it). And calls with one tag of several that no part carries (review
//! run 2051: an overloaded member passed without the load of its deck).

use crate::load_path::{DEFAULT_NAME, LoadPath};
use crate::model::ProgramModel;
use crate::validate::{Issue, Severity, carried_tags, carried_tags_hint, quoted};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const NO_LOAD_PATH: &str = "the program has no load_path()";
const NO_MEMBER: &str = "no part is a member of its load_path()";
const LEFT_OUT: &str =
    "If those parts are left out on purpose, leave the call out together with them.";
const TAG_LEFT_OUT: &str =
    "If those parts are left out on purpose, leave the tag out of the call together with them.";

/// Issue kind of declared loads or strength classes no member is checked with.
pub const LOADS_UNVERIFIED: &str = "loads_unverified";
/// Issue kind of a tag of a load or of `load_path(only=…)` that no part
/// carries, while another one is.
pub const LOAD_TAG_UNUSED: &str = "load_tag_unused";

/// What asks for a load check that no member is checked with.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Uncalculated {
    /// The calls that declare it, as the program writes them.
    pub declared: Vec<String>,
    pub missing: String,
    pub hint: String,
}

impl Uncalculated {
    /// `edge_on`: the area loads each part takes none of.
    pub(super) fn of(model: &ProgramModel, edge_on: &BTreeMap<String, Vec<String>>) -> Vec<Self> {
        if (model.parts.iter()).any(|part| model.load_paths.iter().any(|path| path.member(part))) {
            return Self::on_no_part(model, edge_on);
        }
        let mut declared: Vec<String> = (model.area_loads.iter())
            .map(|load| area_load(&load.name))
            .collect();
        if !model.weight_scope.is_empty() {
            declared.push(SELF_WEIGHT.to_owned());
        }
        if !model.strength_classes.is_empty() {
            declared.push(STRENGTH_CLASSES.to_owned());
        }
        if declared.is_empty() {
            return Self::paths_of_no_part(model);
        }
        let missing = if model.load_paths.is_empty() {
            NO_LOAD_PATH
        } else {
            NO_MEMBER
        };
        vec![Self {
            declared,
            missing: missing.to_owned(),
            hint: "Name the load-bearing parts by their tags: load_path(only=[...]), and what passes loads on to them (a deck) as carriers=[...].".to_owned(),
        }]
    }

    /// What the `declared` call names by `tags` no part carries.
    fn untagged(declared: String, tags: &BTreeSet<String>, carried: &BTreeSet<&str>) -> Self {
        Self {
            declared: vec![declared],
            missing: if tags.is_empty() {
                "it names no tag".to_owned()
            } else {
                format!(
                    "no part carries {}",
                    quoted(&mut tags.iter().map(String::as_str))
                )
            },
            hint: format!("{} {LEFT_OUT}", carried_tags_hint(carried)),
        }
    }

    /// The load paths without a member, for none of their tags is carried.
    fn paths_of_no_part(model: &ProgramModel) -> Vec<Self> {
        let carried = carried_tags(model);
        (model.load_paths.iter())
            .filter(|path| !path.only_tags.is_empty())
            .filter(|path| !(path.only_tags.iter()).any(|tag| carried.contains(tag.as_str())))
            .map(|path| Self::untagged(load_path(path), &path.only_tags, &carried))
            .collect()
    }

    /// The loads that load no part though there are members, and the load paths
    /// that name none of them. A load of zero is left out of nothing.
    fn on_no_part(model: &ProgramModel, edge_on: &BTreeMap<String, Vec<String>>) -> Vec<Self> {
        let carried = carried_tags(model);
        let untagged =
            |declared: String, tags: &BTreeSet<String>| Self::untagged(declared, tags, &carried);
        let mut open = Self::paths_of_no_part(model);
        for load in (model.area_loads.iter()).filter(|load| load.kn_m2 != Some(0.0)) {
            let mut on = (model.parts.iter())
                .filter(|part| !part.tags.is_disjoint(&load.on))
                .peekable();
            if on.peek().is_none() {
                open.push(untagged(area_load(&load.name), &load.on));
            } else if on.all(|part| {
                (edge_on.get(&part.name)).is_some_and(|loads| loads.contains(&load.name))
            }) {
                open.push(Self {
                    declared: vec![area_load(&load.name)],
                    missing: "every part it is on stands on edge with no broad face up".to_owned(),
                    hint: "Put the load on the part that carries it lying flat.".to_owned(),
                });
            }
        }
        let scope = &model.weight_scope;
        if !scope.is_empty() && !scope.iter().any(|tag| carried.contains(tag.as_str())) {
            open.push(untagged(SELF_WEIGHT.to_owned(), scope));
        }
        open
    }

    pub(crate) fn issue(&self) -> Issue {
        warning(
            LOADS_UNVERIFIED,
            format!(
                "No member is checked with {}: {}.",
                self.declared.join(", "),
                self.missing
            ),
            self.hint.clone(),
        )
    }
}

pub(crate) const SELF_WEIGHT: &str = "self_weight()";
pub(crate) const STRENGTH_CLASSES: &str = "timber_design()";

pub(crate) fn area_load(name: &str) -> String {
    format!("area_load({name:?})")
}

pub(crate) fn load_path(path: &LoadPath) -> String {
    if path.name == DEFAULT_NAME {
        "load_path()".to_owned()
    } else {
        format!("load_path(name={:?})", path.name)
    }
}

fn warning(kind: &'static str, message: String, hint: String) -> Issue {
    Issue {
        measured: None,
        severity: Severity::Warning,
        kind,
        parts: Vec::new(),
        message,
        where_mm: None,
        hint,
        source_lines: Vec::new(),
        subject: None,
    }
}

/// A call of which some tags are carried by no part: the load is on fewer parts,
/// or fewer parts are checked, than the program says.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct UnusedTags {
    /// As the program writes it.
    pub call: String,
    /// The tags no part carries.
    pub unused: BTreeSet<String>,
    /// The other tags of the call.
    pub used: BTreeSet<String>,
    pub hint: String,
}

impl UnusedTags {
    /// A load of zero is left out of nothing.
    pub(super) fn of(model: &ProgramModel) -> Vec<Self> {
        let carried = carried_tags(model);
        let calls = (model.area_loads.iter())
            .filter(|load| load.kn_m2 != Some(0.0))
            .map(|load| (area_load(&load.name), &load.on))
            .chain([(SELF_WEIGHT.to_owned(), &model.weight_scope)])
            .chain((model.load_paths.iter()).map(|path| (load_path(path), &path.only_tags)));
        calls
            .filter_map(|(call, tags)| {
                let (used, unused): (BTreeSet<String>, BTreeSet<String>) =
                    (tags.iter().cloned()).partition(|tag| carried.contains(tag.as_str()));
                (!used.is_empty() && !unused.is_empty()).then(|| Self {
                    call,
                    unused,
                    used,
                    hint: format!("{} {TAG_LEFT_OUT}", carried_tags_hint(&carried)),
                })
            })
            .collect()
    }

    pub(crate) fn issue(&self) -> Issue {
        let named = |tags: &BTreeSet<String>| quoted(&mut tags.iter().map(String::as_str));
        let (only, members) = if self.call.starts_with("load_path(") {
            ("only the parts with", " are checked as its members")
        } else {
            ("it loads only the parts with", "")
        };
        let message = format!(
            "{}: no part carries {}, so {only} {}{members}.",
            self.call,
            named(&self.unused),
            named(&self.used)
        );
        Issue {
            subject: Some(self.call.clone()),
            ..warning(LOAD_TAG_UNUSED, message, self.hint.clone())
        }
    }
}
