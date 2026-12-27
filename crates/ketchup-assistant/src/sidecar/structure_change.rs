//! One assistant change to the group and component structure, and its validation.

use super::assistant_cad_vector_is_bounded;
use crate::request_invalid::AssistantRequestInvalid;
use ketchup_tolerance::limits;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum AssistantStructureChange {
    /// A new empty group at the root, or inside `parent_group_id`.
    CreateGroup {
        group_id: u64,
        name: String,
        parent_group_id: Option<u64>,
    },
    /// Moves an occurrence into `group_id`, or back to the root without it.
    MoveOccurrence {
        occurrence_id: u64,
        group_id: Option<u64>,
    },
    /// Nests a group inside `parent_group_id`, or moves it back to the root.
    MoveGroup {
        group_id: u64,
        parent_group_id: Option<u64>,
    },
    /// Sets the translation of a group, keeping its rotation; its content moves with it.
    SetGroupTranslation {
        group_id: u64,
        translation_mm: [f64; 3],
    },
    /// Removes an empty group.
    DeleteGroup {
        group_id: u64,
    },
    /// Turns a group and its content into one component occurrence of a new definition.
    /// Logical groups in it end, their members stay in place. Refused while something names
    /// a part of it, as for `explode_component`.
    MakeComponent {
        group_id: u64,
        name: String,
    },
    /// Turns a component occurrence into the new group `group_id` of its parts, each where
    /// it stands and as it looks; its groups become groups in it, its nested components stay
    /// components. Other copies stay; the definition goes with the last one. Refused while a
    /// joint, mate, collection, drawing sheet, production code or grounding names the
    /// component or a part in it, since that would be lost.
    ExplodeComponent {
        occurrence_id: u64,
        group_id: u64,
    },
    /// Points an occurrence at another existing definition.
    ReplaceDefinition {
        occurrence_id: u64,
        definition_id: u64,
    },
    RenameDefinition {
        definition_id: u64,
        name: String,
    },
    SetOccurrenceVisibility {
        occurrence_id: u64,
        visible: bool,
    },
    /// Removes a tag no occurrence carries.
    DeleteTag {
        tag_id: u64,
    },
    /// Removes a definition no occurrence uses.
    DeleteDefinition {
        definition_id: u64,
    },
}

impl AssistantStructureChange {
    pub(super) fn validate(&self) -> Result<(), AssistantRequestInvalid> {
        let name_is_valid = |name: &str| {
            !name.trim().is_empty()
                && name.len() <= limits::NAME_BYTES
                && !name.chars().any(char::is_control)
        };
        let valid = match self {
            Self::CreateGroup {
                group_id,
                name,
                parent_group_id,
            } => *group_id != 0 && name_is_valid(name) && *parent_group_id != Some(0),
            Self::MoveOccurrence {
                occurrence_id,
                group_id,
            } => *occurrence_id != 0 && *group_id != Some(0),
            Self::MoveGroup {
                group_id,
                parent_group_id,
            } => {
                *group_id != 0 && *parent_group_id != Some(0) && *parent_group_id != Some(*group_id)
            }
            Self::SetGroupTranslation {
                group_id,
                translation_mm,
            } => *group_id != 0 && assistant_cad_vector_is_bounded(*translation_mm),
            Self::MakeComponent { group_id, name } => *group_id != 0 && name_is_valid(name),
            Self::ExplodeComponent {
                occurrence_id,
                group_id,
            } => *occurrence_id != 0 && *group_id != 0,
            Self::ReplaceDefinition {
                occurrence_id,
                definition_id,
            } => *occurrence_id != 0 && *definition_id != 0,
            Self::RenameDefinition {
                definition_id,
                name,
            } => *definition_id != 0 && name_is_valid(name),
            Self::SetOccurrenceVisibility { occurrence_id, .. } => *occurrence_id != 0,
            Self::DeleteGroup { group_id } => *group_id != 0,
            Self::DeleteTag { tag_id } => *tag_id != 0,
            Self::DeleteDefinition { definition_id } => *definition_id != 0,
        };
        if valid {
            Ok(())
        } else {
            Err(AssistantRequestInvalid::invalid("CAD structure change"))
        }
    }
}
