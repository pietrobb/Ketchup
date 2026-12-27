//! Reconcile program group membership without replacing part or group identities.
use crate::{RuleProgramApplyError, SessionError};
use ketchup_model::document::{
    CanonicalCommand, CommandBatch, DocumentStore, GroupId, OccurrenceId, Snapshot, Transform,
};
use ketchup_program::{ProgramModel, model::ProgramGroup};
use std::collections::{BTreeMap, BTreeSet};

/// The commands that build `model` into `document`. `stop` is asked before
/// each step of the plan and before each part; once it answers yes the plan
/// ends with the code `cancelled`, so a request given up stops within one part
/// instead of after the whole plan (R1126ac P3).
pub fn plan_rule_model_batch(
    document: &DocumentStore,
    model: &ProgramModel,
    stop: &dyn Fn() -> bool,
) -> Result<CommandBatch, RuleProgramApplyError> {
    let step = || crate::rule_program::stop_planning_if(stop());
    step()?;
    let batch = if !model.components.is_empty() {
        crate::rule_components::build(document, model, stop)?
    } else {
        let parts = crate::planner::plan_rule_part_batch_until(document, &model.parts, stop)
            .map_err(SessionError::Planning)?
            .ok_or_else(crate::rule_program::planning_cancelled)?;
        step()?;
        reconcile(&document.current(), &ProgramModel::default(), model, parts)?
    };
    step()?;
    let batch = crate::rule_support::append(document, model, None, batch)?;
    step()?;
    let batch = crate::rule_motion::append_pose(document, model, batch)?;
    step()?;
    crate::rule_sheets::append(document, &document.current(), model, None, batch)
}

pub(crate) fn reconcile(
    snapshot: &Snapshot,
    old: &ProgramModel,
    new: &ProgramModel,
    parts: CommandBatch,
) -> Result<CommandBatch, RuleProgramApplyError> {
    reconcile_members(
        snapshot,
        &old.groups,
        &new.groups,
        new.parts.iter().map(|part| part.name.as_str()),
        parts,
    )
}

pub(crate) fn reconcile_members<'a>(
    snapshot: &Snapshot,
    old: &[ProgramGroup],
    new: &[ProgramGroup],
    members: impl Iterator<Item = &'a str>,
    parts: CommandBatch,
) -> Result<CommandBatch, RuleProgramApplyError> {
    if old.is_empty() && new.is_empty() {
        return Ok(parts);
    }
    let mut commands = parts.commands().to_vec();
    let mut occurrences = snapshot
        .occurrences()
        .map(|occurrence| {
            (
                occurrence.id(),
                (occurrence.name().to_owned(), occurrence.parent()),
            )
        })
        .collect::<BTreeMap<_, _>>();
    for command in parts.commands() {
        match command {
            CanonicalCommand::CreateOccurrence {
                id, name, parent, ..
            } => {
                occurrences.insert(*id, (name.clone(), *parent));
            }
            CanonicalCommand::DeleteOccurrence { id } => {
                occurrences.remove(id);
            }
            _ => {}
        }
    }
    let mut groups = BTreeMap::new();
    for group in old {
        let existing = snapshot
            .groups()
            .find(|item| item.name() == group.name)
            .ok_or(RuleProgramApplyError::IncrementalUnsupported)?;
        if existing.transform() != Transform::identity() {
            return Err(RuleProgramApplyError::IncrementalUnsupported);
        }
        groups.insert(group.name.clone(), existing.id());
    }
    let mut next_id = snapshot
        .groups()
        .map(|group| group.id().0)
        .chain(occurrences.keys().map(|id| id.0))
        .max()
        .unwrap_or(0);
    for group in new {
        if groups.contains_key(&group.name) {
            continue;
        }
        if snapshot.groups().any(|item| item.name() == group.name) {
            return Err(RuleProgramApplyError::IncrementalUnsupported);
        }
        // The same members under a new name: the group of the document keeps its identity.
        let renamed = (old.iter())
            .find(|was| was.members == group.members && !new.iter().any(|g| g.name == was.name))
            .and_then(|was| groups.remove(&was.name));
        if let Some(id) = renamed {
            groups.insert(group.name.clone(), id);
            commands.push(CanonicalCommand::RenameGroup {
                id,
                name: group.name.clone(),
            });
            continue;
        }
        next_id = next_id
            .checked_add(1)
            .ok_or(RuleProgramApplyError::IncrementalUnsupported)?;
        let id = GroupId(next_id);
        groups.insert(group.name.clone(), id);
        commands.push(CanonicalCommand::CreateGroup {
            id,
            name: group.name.clone(),
            transform: Transform::identity(),
            parent: None,
        });
    }
    let parents = new
        .iter()
        .flat_map(|group| {
            group
                .members
                .iter()
                .map(|member| (member.as_str(), groups[&group.name]))
        })
        .collect::<BTreeMap<_, _>>();
    let mut placed = BTreeSet::new();
    for member in members {
        let (id, (_, current_parent)) = occurrences
            .iter()
            .find(|(_, (name, _))| name == member)
            .ok_or(RuleProgramApplyError::IncrementalUnsupported)?;
        placed.insert(*id);
        let parent = parents.get(member).copied();
        if *current_parent != parent {
            commands.push(CanonicalCommand::SetOccurrenceParent { id: *id, parent });
        }
    }
    // Detach every removed group's children before deletion, irrespective of declaration order.
    for (name, id) in &groups {
        let parent = parents.get(name.as_str()).copied();
        let current = snapshot.group(*id).and_then(|group| group.parent());
        if current != parent {
            commands.push(CanonicalCommand::SetGroupParent { id: *id, parent });
        }
    }
    for group in new {
        let id = groups[&group.name];
        let current = snapshot.group(id).is_some_and(|group| group.logical());
        if current != group.logical {
            commands.push(CanonicalCommand::SetGroupLogical {
                id,
                logical: group.logical,
            });
        }
    }
    let removed = old
        .iter()
        .filter(|group| !new.iter().any(|item| item.name == group.name))
        .filter_map(|group| groups.get(&group.name).copied())
        .collect::<BTreeSet<_>>();
    occurrences.retain(|id, _| !placed.contains(id));
    let own_groups = groups.values().copied().collect();
    release_children(snapshot, &removed, &occurrences, &own_groups, &mut commands)?;
    commands.extend(
        removed
            .into_iter()
            .map(|id| CanonicalCommand::DeleteGroup { id }),
    );
    Ok(CommandBatch::new(commands))
}

/// Takes out of the `removed` groups what the user put there, such as a shape drawn in an
/// opened group: it stays in the model where it stands.
fn release_children(
    snapshot: &Snapshot,
    removed: &BTreeSet<GroupId>,
    others: &BTreeMap<OccurrenceId, (String, Option<GroupId>)>,
    own_groups: &BTreeSet<GroupId>,
    commands: &mut Vec<CanonicalCommand>,
) -> Result<(), RuleProgramApplyError> {
    let in_removed = |parent: Option<GroupId>| parent.is_some_and(|id| removed.contains(&id));
    for (id, _) in others.iter().filter(|(_, (_, parent))| in_removed(*parent)) {
        let world = snapshot
            .world_transform_for_occurrence(*id)
            .ok_or(RuleProgramApplyError::IncrementalUnsupported)?;
        commands.extend([
            CanonicalCommand::SetOccurrenceTransform {
                id: *id,
                transform: world,
            },
            CanonicalCommand::SetOccurrenceParent {
                id: *id,
                parent: None,
            },
        ]);
    }
    for group in snapshot
        .groups()
        .filter(|group| in_removed(group.parent()) && !own_groups.contains(&group.id()))
    {
        let world = snapshot
            .world_transform_for_group(group.id())
            .ok_or(RuleProgramApplyError::IncrementalUnsupported)?;
        commands.extend([
            CanonicalCommand::SetGroupTransform {
                id: group.id(),
                transform: world,
            },
            CanonicalCommand::SetGroupParent {
                id: group.id(),
                parent: None,
            },
        ]);
    }
    Ok(())
}
