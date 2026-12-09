//! Groups of objects of an underlay's drawing (Peťo 2026-12-08, bod 15): lines, texts,
//! dimensions and hatches picked as one. A group names top-level objects by id
//! ([`super::edits::UnderlayEdits::groups`]); it changes no line, and a drawing written
//! back has it as a GROUP.

use std::collections::BTreeSet;

use super::UnderlayLines;
use super::edits::{UnderlayEdits, UnderlayObjectError, top_level, with_edits};
use crate::document::{CommandBatch, Snapshot};

impl UnderlayEdits {
    /// The group object `id` is in, members taken out left out; `None` when it is in none.
    #[must_use]
    pub fn group_of(&self, id: u32) -> Option<BTreeSet<u32>> {
        let group = self.groups.iter().find(|group| group.contains(&id))?;
        Some(
            group
                .iter()
                .copied()
                .filter(|member| !self.removed_objects.contains(member))
                .collect(),
        )
    }
}

/// One batch, so one Undo step, that groups the top-level objects `ids` of the drawing of
/// underlay `id`, whose lines as drawn now are `lines`, with the members of every group
/// one of them is in: those groups become the one.
pub fn plan_underlay_grouping(
    snapshot: &Snapshot,
    id: super::UnderlayId,
    lines: &UnderlayLines,
    ids: &[u32],
) -> Result<CommandBatch, UnderlayObjectError> {
    let underlay = snapshot.underlay(id).ok_or(UnderlayObjectError::Plan(
        super::UnderlayPlanError::NotFound(id),
    ))?;
    let objects = &lines.objects().objects;
    if objects.is_empty() {
        return Err(UnderlayObjectError::NoObjects);
    }
    if ids.is_empty() {
        return Err(UnderlayObjectError::Empty);
    }
    for object_id in ids {
        top_level(objects, *object_id)?;
    }
    let mut edits = underlay.edits.clone();
    let mut group: BTreeSet<u32> = ids.iter().copied().collect();
    edits.groups.retain(|other| {
        let joined = other.iter().any(|member| group.contains(member));
        if joined {
            group.extend(
                other
                    .iter()
                    .filter(|m| !underlay.edits.removed_objects.contains(m)),
            );
        }
        !joined
    });
    if group.len() < 2 {
        return Err(UnderlayObjectError::TooFewToGroup);
    }
    edits.groups.push(group);
    Ok(with_edits(underlay, edits))
}

/// One batch, so one Undo step, that ends every group of the drawing of underlay `id` one
/// of the objects `ids` is in; its members stay as they are.
pub fn plan_underlay_ungrouping(
    snapshot: &Snapshot,
    id: super::UnderlayId,
    ids: &[u32],
) -> Result<CommandBatch, UnderlayObjectError> {
    let underlay = snapshot.underlay(id).ok_or(UnderlayObjectError::Plan(
        super::UnderlayPlanError::NotFound(id),
    ))?;
    if ids.is_empty() {
        return Err(UnderlayObjectError::Empty);
    }
    let mut edits = underlay.edits.clone();
    edits
        .groups
        .retain(|group| !ids.iter().any(|member| group.contains(member)));
    if edits.groups.len() == underlay.edits.groups.len() {
        return Err(UnderlayObjectError::NotGrouped);
    }
    Ok(with_edits(underlay, edits))
}
