//! Declared loads and strength classes that are used nowhere because the
//! program has no load-path member (review run 1788: the check of an overloaded
//! member vanished with its `load_path()` line, and the program passed).

use crate::model::ProgramModel;
use crate::validate::{Issue, Severity};
use serde::{Deserialize, Serialize};

pub(crate) const NO_LOAD_PATH: &str = "the program has no load_path()";
const NO_MEMBER: &str = "no part is a member of its load_path()";

/// Issue kind of declared loads or strength classes no member is checked with.
pub const LOADS_UNVERIFIED: &str = "loads_unverified";

/// What asks for a load check that no member is there for.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Uncalculated {
    /// The calls that declare it, as the program writes them.
    pub declared: Vec<String>,
    pub missing: String,
}

impl Uncalculated {
    /// None: nothing is declared, or there is a member to check.
    pub(super) fn of(model: &ProgramModel) -> Option<Self> {
        let mut declared: Vec<String> = (model.area_loads.iter())
            .map(|load| format!("area_load({:?})", load.name))
            .collect();
        if !model.weight_scope.is_empty() {
            declared.push("self_weight()".to_owned());
        }
        if !model.strength_classes.is_empty() {
            declared.push("timber_design()".to_owned());
        }
        let member =
            (model.parts.iter()).any(|part| model.load_paths.iter().any(|path| path.member(part)));
        if declared.is_empty() || member {
            return None;
        }
        let missing = if model.load_paths.is_empty() {
            NO_LOAD_PATH
        } else {
            NO_MEMBER
        };
        Some(Self {
            declared,
            missing: missing.to_owned(),
        })
    }

    pub(super) fn issue(&self) -> Issue {
        Issue {
            severity: Severity::Warning,
            kind: LOADS_UNVERIFIED,
            parts: Vec::new(),
            message: format!(
                "No member is checked with {}: {}.",
                self.declared.join(", "),
                self.missing
            ),
            where_mm: None,
            hint: "Name the load-bearing parts by their tags: load_path(only=[...]), and what passes loads on to them (a deck) as carriers=[...].".to_owned(),
            source_lines: Vec::new(),
            subject: None,
        }
    }
}
