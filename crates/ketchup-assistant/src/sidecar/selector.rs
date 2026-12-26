//! What of the document an operation of a CAD edit program works on.

use super::{AssistantCadEditOperation, AssistantRequestInvalid, AssistantRequestProblem};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Most parts, or parts and groups together, one selector may name.
pub const MAX_CAD_SELECTOR_TARGETS: usize = 100;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum AssistantCadEntitySelector {
    /// The parts selected in the window.
    CurrentSelection {},
    /// Parts by root occurrence ID, each on its own, also a member of a group.
    Occurrences { occurrence_ids: Vec<u64> },
    /// Whole groups with everything in them, hidden parts too, and single parts
    /// beside them. Only copy, delete, linear_pattern, circular_pattern and mirror
    /// take it: the copy of a group is a new group. At most 100 groups and parts are
    /// named; the 512 parts one program may create count every member part.
    Roots {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        occurrence_ids: Vec<u64>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        group_ids: Vec<u64>,
    },
}

impl AssistantCadEntitySelector {
    pub(super) fn bounded_target_count(&self) -> Result<usize, AssistantRequestInvalid> {
        let named: [&[u64]; 2] = match self {
            Self::CurrentSelection {} => return Ok(MAX_CAD_SELECTOR_TARGETS),
            Self::Occurrences { occurrence_ids } => [occurrence_ids, &[]],
            Self::Roots {
                occurrence_ids,
                group_ids,
            } => [occurrence_ids, group_ids],
        };
        let count = named.iter().map(|ids| ids.len()).sum::<usize>();
        let sound = |ids: &[u64]| {
            !ids.contains(&0) && ids.iter().collect::<BTreeSet<_>>().len() == ids.len()
        };
        if count == 0 || count > MAX_CAD_SELECTOR_TARGETS || !named.into_iter().all(sound) {
            return Err(AssistantRequestInvalid::invalid("CAD selector"));
        }
        Ok(count)
    }

    pub fn validate_resolved_target_count(
        &self,
        target_count: usize,
    ) -> Result<(), AssistantRequestInvalid> {
        self.bounded_target_count()?;
        if target_count == 0 || target_count > MAX_CAD_SELECTOR_TARGETS {
            return Err(AssistantRequestInvalid::invalid(
                "CAD resolved selector target count",
            ));
        }
        Ok(())
    }

    /// Refuses a selector of whole groups: only an operation that copies or deletes takes one.
    pub fn validate_single_parts(&self) -> Result<(), AssistantRequestInvalid> {
        match self {
            Self::CurrentSelection {} | Self::Occurrences { .. } => Ok(()),
            Self::Roots { .. } => Err(AssistantRequestInvalid::new(
                "CAD selector",
                AssistantRequestProblem::Violates(
                    "only copy, delete, linear_pattern, circular_pattern and mirror take whole groups; name the parts with type \"occurrences\"",
                ),
            )
            .item("selector")),
        }
    }
}

impl AssistantCadEditOperation {
    /// The selector of an operation that makes copies, which may name whole groups.
    #[must_use]
    pub const fn copied(&self) -> Option<&AssistantCadEntitySelector> {
        match self {
            Self::Copy { selector, .. }
            | Self::LinearPattern { selector, .. }
            | Self::CircularPattern { selector, .. }
            | Self::Mirror { selector, .. } => Some(selector),
            _ => None,
        }
    }

    /// The selector of an operation that may name whole groups, to name what "the current
    /// selection" is.
    pub const fn grouped_selector_mut(&mut self) -> Option<&mut AssistantCadEntitySelector> {
        match self {
            Self::Delete { selector, .. }
            | Self::Copy { selector, .. }
            | Self::LinearPattern { selector, .. }
            | Self::CircularPattern { selector, .. }
            | Self::Mirror { selector, .. } => Some(selector),
            _ => None,
        }
    }
}
