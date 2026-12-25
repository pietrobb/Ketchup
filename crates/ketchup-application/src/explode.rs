//! Explode: a placed component becomes a group of its parts, each where it stood. The window
//! (Ungroup on a component) and the `structure` operation of MCP share this plan.

use crate::unused_definitions::drawn_definitions;
use ketchup_model::annotation::Annotation;
use ketchup_model::document::{
    CanonicalCommand, CanonicalError, GroupId, HeldPart, InstancePath, InstancePathStep,
    LocalGroupId, LocalGroupKey, LocalOccurrence, LocalOccurrenceId, LocalOccurrenceKey,
    Occurrence, OccurrenceId, PartHolder, Snapshot,
};
use ketchup_rejection::{Rejection, RejectionPhase};
use std::collections::{BTreeMap, BTreeSet};

/// The batch that explodes one component; applied whole it is one Undo step.
#[derive(Clone, Debug, PartialEq)]
pub struct ExplodePlan {
    /// The group that stands for the component: its name, place and enclosing group.
    pub group_id: GroupId,
    /// The parts that were in the component, the nested components among them.
    pub occurrence_ids: Vec<OccurrenceId>,
    pub commands: Vec<CanonicalCommand>,
}

/// Plans turning the component `id` into a group of its parts.
///
/// World places, names, layers, visibility, colours (the component's own colour covers those
/// of its parts, as it did), classifications and grounding are kept, its groups stay groups
/// and its nested components stay components. Other copies of the component are untouched;
/// the last one takes the definition with it. `first_group` and `first_occurrence` are the
/// numbers to start from, for a caller that gives out numbers; without them the plan takes
/// free ones. A dimension that follows a part of the component goes on following it.
///
/// # Errors
/// `id` is not a component, or something in the document names a part of it by its place in
/// the component and would be lost.
pub fn plan_explode(
    snapshot: &Snapshot,
    id: OccurrenceId,
    first_group: Option<GroupId>,
    first_occurrence: Option<OccurrenceId>,
) -> Result<ExplodePlan, Rejection> {
    let gone = BTreeSet::from([id]);
    let mut moved = MovedParts::new();
    let mut plan = plan_one(
        snapshot,
        id,
        first_group,
        first_occurrence,
        &gone,
        &mut moved,
    )?;
    plan.commands
        .splice(0..0, carried_dimensions(snapshot, &moved));
    Ok(plan)
}

/// Plans exploding every component of `ids` in one batch, a plan for each in their order.
/// A definition goes with the last of them made from it.
///
/// # Errors
/// As [`plan_explode`], for the first of `ids` that cannot be exploded.
pub fn plan_explode_all(
    snapshot: &Snapshot,
    ids: &BTreeSet<OccurrenceId>,
) -> Result<Vec<ExplodePlan>, Rejection> {
    let mut gone = BTreeSet::new();
    let mut moved = MovedParts::new();
    let mut last = snapshot
        .groups()
        .map(|group| group.id().0)
        .chain(snapshot.occurrences().map(|part| part.id().0))
        .max();
    let mut plans = Vec::with_capacity(ids.len());
    for id in ids {
        gone.insert(*id);
        let group = following(last)?;
        let first = OccurrenceId(following(Some(group))?);
        let group = Some(GroupId(group));
        let plan = plan_one(snapshot, *id, group, Some(first), &gone, &mut moved)?;
        last = (plan.commands.iter())
            .filter_map(|command| match command {
                CanonicalCommand::CreateGroup { id, .. } => Some(id.0),
                CanonicalCommand::CreateOccurrence { id, .. } => Some(id.0),
                _ => None,
            })
            .max();
        plans.push(plan);
    }
    // Once for all of them: the list is written whole.
    if let Some(first) = plans.first_mut() {
        (first.commands).splice(0..0, carried_dimensions(snapshot, &moved));
    }
    Ok(plans)
}

/// What each part of an exploded component is in the document.
type MovedParts = BTreeMap<(OccurrenceId, LocalOccurrenceId), OccurrenceId>;

/// Writes the dimensions that follow a part of `moved` onto what it is afterwards, before the
/// component that held it is deleted; none when no dimension does.
fn carried_dimensions(snapshot: &Snapshot, moved: &MovedParts) -> Option<CanonicalCommand> {
    let mut annotations = snapshot.annotations().to_vec();
    let mut changed = false;
    let anchors = annotations.iter_mut().filter_map(Annotation::anchors_mut);
    for part in anchors.flat_map(|anchors| anchors.ends_mut().filter_map(|end| end.part.as_mut())) {
        let Some(path) = snapshot.regrouped_path(part) else {
            continue;
        };
        let steps = path.steps();
        let placed = steps
            .iter()
            .enumerate()
            .find_map(|(index, step)| match step {
                InstancePathStep::Occurrence(local) => {
                    let id = moved.get(&(path.root_occurrence(), *local))?;
                    Some((*id, index + 1))
                }
                InstancePathStep::Group(_) => None,
            });
        if let Some((id, deeper)) = placed {
            let own = InstancePath::root(id);
            *part = (steps[deeper..].iter()).fold(own, |path, step| path.with_step(*step));
            changed = true;
        }
    }
    changed.then_some(CanonicalCommand::SetAnnotations { annotations })
}

/// [`plan_explode`] of `id` in a batch that takes the components `gone` away, `id` with them,
/// all but the dimensions; notes in `moved` what its parts are afterwards.
fn plan_one(
    snapshot: &Snapshot,
    id: OccurrenceId,
    first_group: Option<GroupId>,
    first_occurrence: Option<OccurrenceId>,
    gone: &BTreeSet<OccurrenceId>,
    moved: &mut MovedParts,
) -> Result<ExplodePlan, Rejection> {
    let component = snapshot.occurrence(id).ok_or_else(|| {
        refused(
            "explode.occurrence_not_found",
            &format!("occurrence:{}", id.0),
        )
        .reason(format!("There is no part or component {}.", id.0))
        .fix_hint("Read the document again and name a component that is in it.")
    })?;
    let parts = exploded_parts(snapshot, component)?;
    check_nothing_is_lost(snapshot, component)?;

    let last = snapshot.occurrences().map(|item| item.id().0).max();
    let first = match first_occurrence {
        Some(first) => first.0,
        None => following(last)?,
    };
    let occurrence_ids = numbered(first, parts.len())?
        .into_iter()
        .map(OccurrenceId)
        .collect::<Vec<_>>();
    // Above every part too, so that no group of the result shares a number with a part.
    let free = following(
        snapshot
            .groups()
            .map(|group| group.id().0)
            .chain(last)
            .chain(occurrence_ids.iter().map(|id| id.0))
            .chain(first_group.map(|group| group.0))
            .max(),
    )?;
    let group_id = first_group.unwrap_or(GroupId(free));
    let mut commands = vec![CanonicalCommand::CreateGroup {
        id: group_id,
        name: component.name().to_owned(),
        transform: component.transform(),
        parent: component.parent(),
    }];
    let first_local = if first_group.is_some() {
        free
    } else {
        following(Some(free))?
    };
    let groups = create_groups(snapshot, component, group_id, first_local, &mut commands)?;
    for (part, new_id) in parts.iter().zip(&occurrence_ids) {
        let parent = part.parent().map_or(group_id, |local| groups[&local]);
        create_part(snapshot, component, part, *new_id, parent, &mut commands)?;
        moved.insert((id, part.key().local_id), *new_id);
    }
    commands.push(CanonicalCommand::DeleteOccurrence { id });
    if definition_ends(snapshot, component, gone) {
        commands.push(CanonicalCommand::DeleteDefinition {
            id: component.definition_id(),
        });
    }
    Ok(ExplodePlan {
        group_id,
        occurrence_ids,
        commands,
    })
}

fn refused(code: &'static str, target: &str) -> Rejection {
    Rejection::new(code, RejectionPhase::Planning).target(target)
}

fn canonical(error: CanonicalError, target: &str) -> Rejection {
    refused(error.code(), target)
        .reason(error.to_string())
        .fix_hint("Read the document again and retry.")
        .caused_by(error)
}

/// The number after `last`.
fn following(last: Option<u64>) -> Result<u64, Rejection> {
    last.unwrap_or(0)
        .checked_add(1)
        .ok_or_else(|| canonical(CanonicalError::IdExhausted, "document"))
}

/// `count` numbers from `first` on.
fn numbered(first: u64, count: usize) -> Result<Vec<u64>, Rejection> {
    let mut next = Some(first);
    std::iter::repeat_with(|| {
        let id = next.ok_or_else(|| canonical(CanonicalError::IdExhausted, "document"))?;
        next = id.checked_add(1);
        Ok(id)
    })
    .take(count)
    .collect()
}

/// The parts directly in the component, or why it is not one that can be exploded.
fn exploded_parts<'a>(
    snapshot: &'a Snapshot,
    component: &Occurrence,
) -> Result<Vec<&'a LocalOccurrence>, Rejection> {
    let id = component.definition_id();
    let definition = snapshot
        .definition(id)
        .ok_or_else(|| canonical(CanonicalError::DefinitionNotFound(id), component.name()))?;
    if definition.local_occurrence_ids().is_empty() {
        return Err(refused("explode.not_a_component", component.name())
            .reason(format!("{:?} is a single part, not a component of parts.", component.name()))
            .fix_hint("Pick a component made of several parts; a single part has nothing to be exploded into."));
    }
    if !definition.feature_ids().is_empty() {
        return Err(refused("explode.own_shape", component.name())
            .reason(format!(
                "Component {:?} has a shape of its own besides its parts, which would be lost.",
                component.name()
            ))
            .fix_hint("Open the component, delete its own shape or model it as one more part in it, then explode it."));
    }
    definition
        .local_occurrence_ids()
        .iter()
        .map(|local_id| {
            let key = LocalOccurrenceKey {
                definition_id: id,
                local_id: *local_id,
            };
            snapshot.local_occurrence(key).ok_or_else(|| {
                canonical(
                    CanonicalError::LocalOccurrenceNotFound(key),
                    component.name(),
                )
            })
        })
        .collect()
}

/// Deleting the component prunes or refuses whatever names it or a part below it, so each of
/// these is named first. The plan carries over the grounding of the whole component.
fn check_nothing_is_lost(snapshot: &Snapshot, component: &Occurrence) -> Result<(), Rejection> {
    let carried =
        |held: &HeldPart| matches!(held.holder, PartHolder::Grounding) && held.path.is_root();
    let lost = snapshot
        .held_parts(|path| path.root_occurrence() == component.id())
        .into_iter()
        .find(|held| !carried(held));
    let Some(held) = lost else {
        return Ok(());
    };
    Err(refused(held.holder.code(), &held.name)
        .reason(format!(
            "Exploding {:?} would lose what holds {:?}: {}.",
            component.name(),
            held.name,
            held.holder
        ))
        .fix_hint(held.holder.fix_hint())
        .caused_by(CanonicalError::PartHeld(held)))
}

/// Makes a group of every group in the component, the outer ones first.
fn create_groups(
    snapshot: &Snapshot,
    component: &Occurrence,
    group_id: GroupId,
    first_local: u64,
    commands: &mut Vec<CanonicalCommand>,
) -> Result<BTreeMap<LocalGroupId, GroupId>, Rejection> {
    let mut waiting = snapshot
        .local_groups()
        .filter(|group| group.key().definition_id == component.definition_id())
        .collect::<Vec<_>>();
    let mut ids = numbered(first_local, waiting.len())?.into_iter();
    let mut made = BTreeMap::new();
    while !waiting.is_empty() {
        let before = waiting.len();
        waiting.retain(|group| {
            let parent = match group.parent() {
                None => Some(group_id),
                Some(parent) => made.get(&parent).copied(),
            };
            let Some((parent, id)) = parent.and_then(|parent| Some((parent, ids.next()?))) else {
                return true;
            };
            made.insert(group.key().local_id, GroupId(id));
            commands.push(CanonicalCommand::CreateGroup {
                id: GroupId(id),
                name: group.name().to_owned(),
                transform: group.transform(),
                parent: Some(parent),
            });
            false
        });
        if waiting.len() == before {
            return Err(canonical(
                CanonicalError::InvalidLocalGraph,
                component.name(),
            ));
        }
    }
    Ok(made)
}

/// Places `part` of the component as a part of the document with all it had.
fn create_part(
    snapshot: &Snapshot,
    component: &Occurrence,
    part: &LocalOccurrence,
    id: OccurrenceId,
    parent: GroupId,
    commands: &mut Vec<CanonicalCommand>,
) -> Result<(), Rejection> {
    let path = path_of(snapshot, component, part);
    // The place in this copy, which a solved assembly may have moved from the shared one.
    let transform = snapshot
        .resolve_instance_path(&path)
        .map_err(|error| canonical(error, part.name()))?
        .local_transform;
    commands.push(CanonicalCommand::CreateOccurrence {
        id,
        definition_id: part.definition_id(),
        name: part.name().to_owned(),
        transform,
        parent: Some(parent),
        tags: part.tags().union(component.tags()).copied().collect(),
        visible: part.visible() && component.visible(),
    });
    // The places parts deeper in it have in this copy only.
    let poses = snapshot.instance_poses(component.id());
    let deeper = poses.filter(|(pose, _)| path.is_prefix_of(pose) && **pose != path);
    commands.extend(deeper.map(|(pose, transform)| {
        let steps = pose.steps().iter().skip(path.steps().len());
        CanonicalCommand::SetInstancePose {
            path: steps.fold(InstancePath::root(id), |path, step| path.with_step(*step)),
            transform,
        }
    }));
    if let Some(color) = component.color().or(part.color()) {
        commands.push(CanonicalCommand::SetOccurrenceColor {
            id,
            color: Some(color),
        });
    }
    let classifications = snapshot.occurrence_classifications(component.id());
    commands.extend(classifications.map(|(dimension_id, category_id)| {
        CanonicalCommand::SetOccurrenceClassification {
            occurrence_id: id,
            dimension_id,
            category_id: Some(category_id),
        }
    }));
    if snapshot.instance_is_grounded(&InstancePath::root(component.id())) {
        commands.push(CanonicalCommand::SetOccurrenceGrounded { id, grounded: true });
    }
    Ok(())
}

fn path_of(snapshot: &Snapshot, component: &Occurrence, part: &LocalOccurrence) -> InstancePath {
    let mut groups = Vec::new();
    let mut parent = part.parent();
    while let Some(local_id) = parent {
        groups.push(InstancePathStep::Group(local_id));
        parent = snapshot
            .local_group(LocalGroupKey {
                definition_id: component.definition_id(),
                local_id,
            })
            .and_then(|group| group.parent());
    }
    let own = InstancePathStep::Occurrence(part.key().local_id);
    groups
        .into_iter()
        .rev()
        .chain([own])
        .fold(InstancePath::root(component.id()), |path, step| {
            path.with_step(step)
        })
}

/// Whether without the components `gone` nothing is made from the definition of `component`
/// or shows it on a sheet.
fn definition_ends(
    snapshot: &Snapshot,
    component: &Occurrence,
    gone: &BTreeSet<OccurrenceId>,
) -> bool {
    let id = component.definition_id();
    let placed = snapshot
        .occurrences()
        .any(|part| part.definition_id() == id && !gone.contains(&part.id()));
    let nested = snapshot
        .local_occurrences()
        .any(|part| part.definition_id() == id);
    !placed && !nested && !drawn_definitions(snapshot).any(|drawn| drawn == id)
}
