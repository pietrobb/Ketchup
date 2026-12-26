use std::collections::{BTreeMap, BTreeSet};

use crate::app::object_pick::lies_in;
use ketchup_application::transforms::{rotation_in_parent_space, world_edit_in_parent_space};
use ketchup_model::document::{
    CanonicalCommand, CommandBatch, DefinitionId, DocumentId, GroupId, InstancePath,
    InstancePathStep, LocalOccurrenceKey, ResolvedInstance, Snapshot, Transform,
};
use ketchup_model::underlay::UnderlayId;
use ketchup_model::underlay::placement::plan_underlay_edit;

/// Groups as wholes, and the parts and components beside them. A path that is no root
/// names a part of an open component.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct ObjectSet {
    pub groups: BTreeSet<GroupId>,
    pub occurrences: BTreeSet<InstancePath>,
}

impl ObjectSet {
    /// `occurrences` with no group beside them.
    pub(crate) fn loose(occurrences: BTreeSet<InstancePath>) -> Self {
        Self {
            groups: BTreeSet::new(),
            occurrences,
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.groups.is_empty() && self.occurrences.is_empty()
    }

    /// Whether the part at `path` is one of these objects or lies in one.
    pub(crate) fn holds(&self, snapshot: &Snapshot, path: &InstancePath) -> bool {
        self.occurrences.contains(path)
            || (!path.is_root() && path.prefixes().any(|path| self.occurrences.contains(&path)))
            || (snapshot.occurrence(path.root_occurrence()))
                .is_some_and(|part| lies_in(snapshot, &self.groups, part.parent()))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum TransformTarget {
    Objects(ObjectSet),
    /// The underlay's placement takes the edit, as a fit does ([`plan_underlay_edit`]).
    Underlay(UnderlayId),
}

#[derive(Clone)]
pub(crate) struct TransformRequest {
    pub source_document_id: DocumentId,
    pub source_revision: u64,
    pub primary_path: InstancePath,
    pub primary_definition: DefinitionId,
    pub target: TransformTarget,
    pub world_edit: Transform,
}

pub(crate) struct TransformPlan {
    target: TransformTarget,
    world_edit: Transform,
    preview_overrides: BTreeMap<InstancePath, Transform>,
    batch: CommandBatch,
}

impl TransformRequest {
    pub(crate) fn matches_source(&self, snapshot: &Snapshot) -> bool {
        self.source_document_id == snapshot.document_id()
            && self.source_revision == snapshot.revision_id()
            && match &self.target {
                TransformTarget::Objects(objects) => {
                    !objects.is_empty()
                        && objects.holds(snapshot, &self.primary_path)
                        && snapshot
                            .resolve_instance_path(&self.primary_path)
                            .is_ok_and(|part| part.definition_id == self.primary_definition)
                        && objects
                            .groups
                            .iter()
                            .all(|id| snapshot.group(*id).is_some())
                        && objects
                            .occurrences
                            .iter()
                            .all(|path| snapshot.resolve_instance_path(path).is_ok())
                }
                TransformTarget::Underlay(id) => snapshot.underlay(*id).is_some(),
            }
    }
}

/// The command that places the part or component at `path` where `world_edit` takes it. A part
/// of a component is moved in the component, for every copy of it; one that this copy places
/// in its own way, as an opened door, is moved in this copy, where alone the edit shows.
fn placed(
    snapshot: &Snapshot,
    path: &InstancePath,
    world_edit: Transform,
) -> Option<CanonicalCommand> {
    if path.is_root() {
        let occurrence = snapshot.occurrence(path.root_occurrence())?;
        return Some(CanonicalCommand::SetOccurrenceTransform {
            id: occurrence.id(),
            transform: world_edit_in_parent_space(
                snapshot,
                occurrence.parent(),
                occurrence.transform(),
                world_edit,
            )?,
        });
    }
    let key = local_part(snapshot, path)?;
    let local = snapshot.local_occurrence(key)?.transform();
    let around = resolved(snapshot, path)?.parent_world_transform;
    let mut poses = snapshot.instance_poses(path.root_occurrence());
    if let Some((_, pose)) = poses.find(|(posed, _)| *posed == path) {
        return Some(CanonicalCommand::SetInstancePose {
            path: path.clone(),
            transform: rotation_in_parent_space(world_edit, around, pose)?,
        });
    }
    Some(CanonicalCommand::SetLocalOccurrenceTransform {
        key,
        transform: rotation_in_parent_space(world_edit, around, local)?,
    })
}

/// Which copies of the open component a move of its parts changes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct MovedCopies {
    pub every: bool,
    /// The open one, for a part that stood elsewhere in it.
    pub this: bool,
}

impl MovedCopies {
    pub(crate) fn of(batch: &CommandBatch) -> Self {
        let any = |made: fn(&CanonicalCommand) -> bool| batch.commands().iter().any(made);
        Self {
            every: any(|c| matches!(c, CanonicalCommand::SetLocalOccurrenceTransform { .. })),
            this: any(|c| matches!(c, CanonicalCommand::SetInstancePose { .. })),
        }
    }
}

/// Where the part, component or group at `path` is and what it shows; `None` when the
/// document no longer has it.
pub(crate) fn resolved(snapshot: &Snapshot, path: &InstancePath) -> Option<ResolvedInstance> {
    match snapshot.resolve_instance_path(path) {
        Ok(instance) => Some(instance),
        Err(error) => {
            ketchup_rejection::log!("{path:?} is not in the document: {error}");
            None
        }
    }
}

/// The part of a definition the path of a component's part names.
pub(crate) fn local_part(snapshot: &Snapshot, path: &InstancePath) -> Option<LocalOccurrenceKey> {
    let Some(InstancePathStep::Occurrence(local_id)) = path.steps().last() else {
        return None;
    };
    let parent = path.prefixes().rev().nth(1)?;
    Some(LocalOccurrenceKey {
        definition_id: resolved(snapshot, &parent)?.definition_id,
        local_id: *local_id,
    })
}

/// What a move or turn does: its commands and where each part it takes is drawn.
type Moved = (Vec<CanonicalCommand>, BTreeMap<InstancePath, Transform>);

/// The commands that take `objects` where `world_edit` does, and where their parts stand
/// then. `None` when one of them cannot be placed so.
pub(crate) fn moved(
    snapshot: &Snapshot,
    objects: &ObjectSet,
    world_edit: Transform,
) -> Option<Moved> {
    let mut commands = objects
        .occurrences
        .iter()
        .map(|path| placed(snapshot, path, world_edit))
        .collect::<Option<Vec<_>>>()?;
    for id in &objects.groups {
        let group = snapshot.group(*id)?;
        commands.push(CanonicalCommand::SetGroupTransform {
            id: *id,
            transform: world_edit_in_parent_space(
                snapshot,
                group.parent(),
                group.transform(),
                world_edit,
            )?,
        });
    }
    let parts = snapshot
        .scene_query()
        .into_iter()
        .filter(|part| objects.holds(snapshot, &part.instance_path))
        .map(|part| (part.instance_path, world_edit.compose(part.transform)))
        .collect();
    Some((commands, parts))
}

#[cfg(test)]
thread_local! {
    /// How many times this thread prepared a [`TransformPlan`], which reads the whole scene.
    pub(crate) static PLANS_PREPARED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl TransformPlan {
    pub(crate) fn prepare(snapshot: &Snapshot, request: TransformRequest) -> Option<Self> {
        #[cfg(test)]
        PLANS_PREPARED.with(|plans| plans.set(plans.get() + 1));
        if !request.matches_source(snapshot) {
            return None;
        }

        let (commands, preview_overrides) = match &request.target {
            TransformTarget::Objects(objects) => moved(snapshot, objects, request.world_edit)?,
            TransformTarget::Underlay(id) => {
                // A refused edit has no plan and no preview; the commit names why
                // (`KetchupApp::underlay_edit_refused`).
                let batch = plan_underlay_edit(snapshot, *id, request.world_edit).ok()?;
                (batch.commands().to_vec(), BTreeMap::new())
            }
        };

        (!commands.is_empty()).then(|| Self {
            target: request.target,
            world_edit: request.world_edit,
            preview_overrides,
            batch: CommandBatch::new(commands),
        })
    }

    /// The plan of the move or turn `world_edit` of the underlay `id` as `snapshot` has it.
    pub(crate) fn underlay(
        snapshot: &Snapshot,
        id: UnderlayId,
        world_edit: Transform,
    ) -> Option<Self> {
        let batch = plan_underlay_edit(snapshot, id, world_edit).ok()?;
        Some(Self {
            target: TransformTarget::Underlay(id),
            world_edit,
            preview_overrides: BTreeMap::new(),
            batch,
        })
    }

    pub(crate) const fn batch(&self) -> &CommandBatch {
        &self.batch
    }

    pub(crate) fn preview_overrides(&self) -> &BTreeMap<InstancePath, Transform> {
        &self.preview_overrides
    }

    pub(crate) const fn target(&self) -> &TransformTarget {
        &self.target
    }

    pub(crate) fn into_commit(self) -> (TransformTarget, CommandBatch) {
        (self.target, self.batch)
    }

    /// The rigid world motion the plan applies to its target.
    pub(crate) const fn world_edit(&self) -> Transform {
        self.world_edit
    }
}
