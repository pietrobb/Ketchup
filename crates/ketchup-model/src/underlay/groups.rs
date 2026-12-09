//! Groups of objects of an underlay's drawing (Peťo 2026-12-08, bod 15): lines, texts,
//! dimensions and hatches picked as one. A group made in Kečup names top-level objects by
//! id ([`super::edits::UnderlayEdits::groups`]); one the drawing names itself, an AutoCAD
//! GROUP, is read with the drawing ([`ReadGroup`]). Neither changes a line, and a drawing
//! written back has each as a GROUP: an AutoCAD group ended in Kečup without members.

use std::collections::{BTreeMap, BTreeSet};

use super::edits::{UnderlayEdits, UnderlayObjectError, top_level, with_edits};
use super::objects::UnderlayObject;
use super::{Reader, UnderlayLines, UnderlayLinesError, push_count};
use crate::document::{CommandBatch, Snapshot};

/// A group the drawing names: an AutoCAD GROUP by its handle, with those of its members
/// that are top-level objects of the drawing, by id, two or more, in order. Ended in
/// Kečup, its handle is in [`UnderlayEdits::ungrouped`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadGroup {
    pub handle: u64,
    pub members: Vec<u32>,
}

impl UnderlayLines {
    /// Keeps `groups`, each a GROUP of the drawing by its handle with the handles of its
    /// members, as the groups of the objects read: a member that is no top-level object
    /// is left out, and a group with fewer than two members left is, as the 1527 empty
    /// GROUPs of a drawing of Peťo's.
    pub fn set_read_groups(&mut self, groups: &[(u64, Vec<u64>)]) {
        let mut by_handle = BTreeMap::new();
        for (id, object) in self.objects.objects.iter().enumerate() {
            if object.parent.is_none() && object.added_by.is_none() && object.handle != 0 {
                let id = u32::try_from(id).expect("an underlay count fits the blob's u32");
                by_handle.entry(object.handle).or_insert(id);
            }
        }
        self.objects.groups = groups
            .iter()
            .filter_map(|(handle, members)| {
                let members: BTreeSet<u32> = members
                    .iter()
                    .filter_map(|member| by_handle.get(member).copied())
                    .collect();
                (members.len() >= 2).then(|| ReadGroup {
                    handle: *handle,
                    members: members.into_iter().collect(),
                })
            })
            .collect();
    }
}

/// Writes `groups` after the objects of a blob of version 9: their count, then of each its
/// handle and its members.
pub(super) fn encode_read_groups(groups: &[ReadGroup], bytes: &mut Vec<u8>) {
    push_count(bytes, groups.len());
    for group in groups {
        bytes.extend_from_slice(&group.handle.to_le_bytes());
        push_count(bytes, group.members.len());
        for member in &group.members {
            bytes.extend_from_slice(&member.to_le_bytes());
        }
    }
}

/// Reads what [`encode_read_groups`] wrote for a drawing of `objects`: each member a
/// top-level object of them, two or more in order.
pub(super) fn decode_read_groups(
    reader: &mut Reader<'_>,
    objects: &[UnderlayObject],
) -> Result<Vec<ReadGroup>, UnderlayLinesError> {
    let mut groups = Vec::new();
    for _ in 0..reader.count()? {
        let handle = reader.take(1, 8)?;
        let handle = u64::from_le_bytes(handle.try_into().expect("8 bytes taken"));
        let count = reader.count()?;
        let members: Vec<u32> = reader
            .take(count, 4)?
            .chunks_exact(4)
            .map(|member| u32::from_le_bytes([member[0], member[1], member[2], member[3]]))
            .collect();
        let top_level = |member: &u32| {
            usize::try_from(*member)
                .ok()
                .and_then(|at| objects.get(at))
                .is_some_and(|object| object.parent.is_none())
        };
        if members.len() < 2
            || !members.windows(2).all(|pair| pair[0] < pair[1])
            || !members.iter().all(top_level)
        {
            return Err(UnderlayLinesError::InvalidObject);
        }
        groups.push(ReadGroup { handle, members });
    }
    Ok(groups)
}

impl UnderlayEdits {
    /// The groups of `read`, those the drawing names, not ended in Kečup.
    fn read_groups<'a>(&'a self, read: &'a [ReadGroup]) -> impl Iterator<Item = &'a ReadGroup> {
        read.iter()
            .filter(|group| !self.ungrouped.contains(&group.handle))
    }

    /// The group object `id` is in, members taken out left out: one made in Kečup, else
    /// one of `read`, the groups the drawing names; `None` when it is in none.
    #[must_use]
    pub fn group_of(&self, read: &[ReadGroup], id: u32) -> Option<BTreeSet<u32>> {
        let group: BTreeSet<u32> = match self.groups.iter().find(|group| group.contains(&id)) {
            Some(group) => group.clone(),
            None => (self.read_groups(read))
                .find(|group| group.members.contains(&id))?
                .members
                .iter()
                .copied()
                .collect(),
        };
        Some(
            group
                .into_iter()
                .filter(|member| !self.removed_objects.contains(member))
                .collect(),
        )
    }
}

/// One batch, so one Undo step, that groups the top-level objects `ids` of the drawing of
/// underlay `id`, whose lines as drawn now are `lines`, with the members of every group
/// one of them is in: those groups become the one, and one the drawing names ends.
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
    let read = &lines.objects().groups;
    let removed = &underlay.edits.removed_objects;
    let mut edits = underlay.edits.clone();
    let mut group: BTreeSet<u32> = ids.iter().copied().collect();
    // A group joined brings members that may be in another, so it goes round until none
    // more joins.
    loop {
        let before = group.len();
        edits.groups.retain(|other| {
            let joined = other.iter().any(|member| group.contains(member));
            if joined {
                group.extend(other.iter().filter(|m| !removed.contains(m)));
            }
            !joined
        });
        let joined: Vec<&ReadGroup> = edits
            .read_groups(read)
            .filter(|other| other.members.iter().any(|member| group.contains(member)))
            .collect();
        for other in &joined {
            group.extend(other.members.iter().filter(|m| !removed.contains(m)));
        }
        let handles: Vec<u64> = joined.iter().map(|other| other.handle).collect();
        edits.ungrouped.extend(handles);
        if group.len() == before {
            break;
        }
    }
    if group.len() < 2 {
        return Err(UnderlayObjectError::TooFewToGroup);
    }
    edits.groups.push(group);
    Ok(with_edits(underlay, edits))
}

/// One batch, so one Undo step, that ends every group of the drawing of underlay `id`,
/// whose lines as drawn now are `lines`, one of the objects `ids` is in, made in Kečup or
/// named by the drawing; its members stay as they are.
pub fn plan_underlay_ungrouping(
    snapshot: &Snapshot,
    id: super::UnderlayId,
    lines: &UnderlayLines,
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
    let ended: Vec<u64> = edits
        .read_groups(&lines.objects().groups)
        .filter(|group| ids.iter().any(|member| group.members.contains(member)))
        .map(|group| group.handle)
        .collect();
    edits.ungrouped.extend(ended);
    if edits == underlay.edits {
        return Err(UnderlayObjectError::NotGrouped);
    }
    Ok(with_edits(underlay, edits))
}
