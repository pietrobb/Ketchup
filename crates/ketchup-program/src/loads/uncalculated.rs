//! Declared loads and strength classes that are used nowhere: the program has
//! no load-path member (review run 1788: the check of an overloaded member
//! vanished with its `load_path()` line, and the program passed), or a load
//! is on no part (review run 1789: with its tag misspelled the member passed
//! without it).

use crate::model::ProgramModel;
use crate::validate::{Issue, Severity, carried_tags, carried_tags_hint, quoted};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const NO_LOAD_PATH: &str = "the program has no load_path()";
const NO_MEMBER: &str = "no part is a member of its load_path()";
const LEFT_OUT: &str =
    "If those parts are left out on purpose, leave the call out together with them.";

/// Issue kind of declared loads or strength classes no member is checked with.
pub const LOADS_UNVERIFIED: &str = "loads_unverified";
/// Issue kind of a tag of a load that no part carries, while another one is.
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
            return Vec::new();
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

    /// The loads that load no part though there are members. One of zero is
    /// left out of nothing.
    fn on_no_part(model: &ProgramModel, edge_on: &BTreeMap<String, Vec<String>>) -> Vec<Self> {
        let carried = carried_tags(model);
        let untagged = |declared: String, tags: &BTreeSet<String>| Self {
            declared: vec![declared],
            missing: if tags.is_empty() {
                "it names no tag".to_owned()
            } else {
                format!(
                    "no part carries {}",
                    quoted(&mut tags.iter().map(String::as_str))
                )
            },
            hint: format!("{} {LEFT_OUT}", carried_tags_hint(&carried)),
        };
        let mut open = Vec::new();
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

/// The tags of loads that no part carries, where another tag of the same load
/// is carried: the load is on fewer parts than the program says.
pub(crate) fn unused_tags(model: &ProgramModel, issues: &mut Vec<Issue>) {
    let carried = carried_tags(model);
    let loads = (model.area_loads.iter())
        .map(|load| (area_load(&load.name), &load.on))
        .chain([(SELF_WEIGHT.to_owned(), &model.weight_scope)]);
    for (call, tags) in loads {
        let (used, unused): (Vec<&str>, Vec<&str>) =
            (tags.iter().map(String::as_str)).partition(|tag| carried.contains(tag));
        if !used.is_empty() && !unused.is_empty() {
            let mut issue = warning(
                LOAD_TAG_UNUSED,
                format!(
                    "{call}: no part carries {}, so it loads only the parts with {}.",
                    quoted(&mut unused.into_iter()),
                    quoted(&mut used.into_iter())
                ),
                format!("{} {LEFT_OUT}", carried_tags_hint(&carried)),
            );
            issue.subject = Some(call);
            issues.push(issue);
        }
    }
}
