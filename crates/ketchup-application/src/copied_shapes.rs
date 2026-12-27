//! The shapes of copied parts in the model the copies go into: those still there, and those
//! it lost since, as a cut takes them out of a program, which are made again.
use crate::copies::{CopySource, ids_exhausted, part_gone, refused, still_has_tag};
use ketchup_model::document::{
    BodyId, CanonicalCommand, CanonicalError, CommandBatch, Definition, DefinitionId, FeatureId,
    LocalGroupId, LocalGroupKey, LocalOccurrence, LocalOccurrenceKey, Occurrence, Snapshot,
};
use ketchup_rejection::Rejection;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// The empty body a new definition has, which takes the features made first.
const FIRST_BODY: BodyId = BodyId(1);

/// How the copies get their shapes.
pub(crate) struct CopiedShapes {
    /// Makes the shapes that are gone.
    pub(crate) commands: Vec<CanonicalCommand>,
    /// The definition made for each of them.
    pub(crate) definitions: BTreeMap<DefinitionId, DefinitionId>,
}

fn shape_gone(part: &Occurrence) -> Rejection {
    refused("copy.shape_gone", format!("occurrence:{}", part.id().0))
        .reason(format!(
            "The copied shape of \"{}\" is no longer in the model.",
            part.name()
        ))
        .fix_hint("Copy the part again.")
}

impl CopiedShapes {
    /// The shapes of `source` in `into`. A shape made again gets no ID `kept` uses.
    ///
    /// # Errors
    /// A shape changed in `into`, or cannot be made there again.
    pub(crate) fn of(
        kept: &Snapshot,
        into: &Snapshot,
        source: &CopySource,
    ) -> Result<Self, Rejection> {
        let from = source.snapshot();
        let mut checked = BTreeSet::new();
        let mut restore = Restore::new([kept, into, from], from, into);
        for id in source.members() {
            let part = from.occurrence(id).ok_or_else(|| part_gone(id))?;
            let shape = part.definition_id();
            if restore.definitions.contains_key(&shape)
                || same_shape(into, from, shape, &mut checked)
            {
                continue;
            }
            // Another shape may have got the ID of one that is gone.
            let was = from.definition(shape).map(Definition::name);
            if into.definition(shape).map(Definition::name) == was {
                return Err(
                    refused("copy.shape_changed", format!("occurrence:{}", id.0))
                        .reason(format!(
                            "The shape of \"{}\" changed since it was copied.",
                            part.name()
                        ))
                        .fix_hint("Copy the part again to paste it as it is now."),
                );
            }
            let first = restore.commands.len();
            restore.definition(part, shape)?;
            restore
                .check(first)
                .map_err(|error| shape_gone(part).caused_by(error))?;
        }
        Ok(Self {
            commands: restore.commands,
            definitions: restore.definitions,
        })
    }
}

/// Makes definitions of `from` again in `into`.
struct Restore<'a> {
    from: &'a Snapshot,
    into: &'a Snapshot,
    /// `into` with the shapes made so far.
    made: Option<Snapshot>,
    next_definition: u64,
    next_feature: u64,
    commands: Vec<CanonicalCommand>,
    definitions: BTreeMap<DefinitionId, DefinitionId>,
}

impl<'a> Restore<'a> {
    fn new(used: [&Snapshot; 3], from: &'a Snapshot, into: &'a Snapshot) -> Self {
        let definitions = used.iter().flat_map(|model| model.definitions());
        let features = used.iter().flat_map(|model| model.features());
        Self {
            from,
            into,
            made: None,
            next_definition: definitions.map(|made| made.id().0).max().unwrap_or(0),
            next_feature: features.map(|made| made.id().0).max().unwrap_or(0),
            commands: Vec::new(),
            definitions: BTreeMap::new(),
        }
    }

    /// Applies the commands from `first` on, so what cannot be made again is refused here and
    /// not when the copies are committed.
    fn check(&mut self, first: usize) -> Result<(), CanonicalError> {
        let batch = CommandBatch::new(self.commands[first..].to_vec());
        let before = self.made.as_ref().unwrap_or(self.into);
        self.made = Some(before.preview_batch(&batch)?);
        Ok(())
    }

    /// The definition made for `id`, after those placed in it, which `copied` needs.
    fn definition(
        &mut self,
        copied: &Occurrence,
        id: DefinitionId,
    ) -> Result<DefinitionId, Rejection> {
        if let Some(made) = self.definitions.get(&id) {
            return Ok(*made);
        }
        let definition = (self.from.definition(id)).ok_or_else(|| shape_gone(copied))?;
        let mut placed = Vec::new();
        for local_id in definition.local_occurrence_ids() {
            let key = LocalOccurrenceKey {
                definition_id: id,
                local_id: *local_id,
            };
            let part = (self.from.local_occurrence(key)).ok_or_else(|| shape_gone(copied))?;
            let shape = part.definition_id();
            let still = same_shape(self.into, self.from, shape, &mut BTreeSet::new());
            let made = if still {
                shape
            } else {
                self.definition(copied, shape)?
            };
            placed.push((part, made));
        }
        let new_id = if self.into.definition(id).is_none() {
            id
        } else {
            self.next_definition =
                (self.next_definition.checked_add(1)).ok_or_else(ids_exhausted)?;
            DefinitionId(self.next_definition)
        };
        self.commands.push(CanonicalCommand::CreateDefinition {
            id: new_id,
            name: definition.name().to_owned(),
        });
        self.features(copied, definition, new_id)?;
        self.local_groups(definition, new_id);
        for (part, shape) in placed {
            self.local_part(part, new_id, shape);
        }
        self.definitions.insert(id, new_id);
        Ok(new_id)
    }

    /// The features of `definition` in the bodies they make, in order.
    fn features(
        &mut self,
        copied: &Occurrence,
        definition: &Definition,
        new_id: DefinitionId,
    ) -> Result<(), Rejection> {
        let mut mapping = BTreeMap::new();
        for id in definition.feature_ids() {
            let new = if self.into.feature(*id).is_none() {
                *id
            } else {
                self.next_feature = (self.next_feature.checked_add(1)).ok_or_else(ids_exhausted)?;
                FeatureId(self.next_feature)
            };
            mapping.insert(*id, new);
        }
        let same_ids = new_id == definition.id() && mapping.iter().all(|(was, now)| was == now);
        let (mut there, mut active) = (BTreeSet::from([FIRST_BODY]), FIRST_BODY);
        for id in definition.feature_ids() {
            let (Some(feature), Some(ownership)) = (
                self.from.feature(*id),
                definition.feature_body_ownership(*id),
            ) else {
                return Err(shape_gone(copied));
            };
            if let Some(body) = ownership.output_body_id().filter(|body| *body != active) {
                self.enter_body(definition, new_id, body, there.insert(body));
                active = body;
            }
            let kind = if same_ids {
                feature.kind().clone()
            } else {
                feature
                    .kind()
                    .for_copy(new_id, mapping[id], &mapping)
                    .map_err(|error| shape_gone(copied).caused_by(error))?
            };
            self.commands.push(CanonicalCommand::CreateFeature {
                id: mapping[id],
                definition_id: new_id,
                name: feature.name().to_owned(),
                kind,
            });
            self.threads(*id, mapping[id]);
            for body in definition
                .bodies()
                .filter(|body| body.consumed_by() == Some(*id))
            {
                self.commands.push(CanonicalCommand::ConsumeBody {
                    definition_id: new_id,
                    id: body.id(),
                    by_feature_id: mapping[id],
                });
            }
        }
        for body in definition.bodies().map(|body| body.id()) {
            if there.insert(body) {
                self.enter_body(definition, new_id, body, true);
                active = body;
            }
            let suppressed = self.from.suppressed_feature_ids(definition.id(), body);
            let suppressed = suppressed.into_iter().flatten();
            let suppressed: Vec<_> = suppressed.map(|id| mapping[id]).collect();
            if !suppressed.is_empty() {
                self.commands
                    .push(CanonicalCommand::SetBodyFeatureSuppression {
                        definition_id: new_id,
                        body_id: body,
                        suppressed_feature_ids: suppressed,
                    });
            }
        }
        if active != definition.active_body_id() {
            self.enter_body(definition, new_id, definition.active_body_id(), false);
        }
        self.first_body(definition, new_id);
        Ok(())
    }

    /// Makes `body` the one the next features go into, `new` when it is not there yet.
    fn enter_body(
        &mut self,
        of: &Definition,
        definition_id: DefinitionId,
        body: BodyId,
        new: bool,
    ) {
        if new && let Some(made) = of.body(body) {
            self.commands.push(CanonicalCommand::CreateBody {
                definition_id,
                id: body,
                name: made.name().to_owned(),
                visible: made.visible(),
            });
        }
        self.commands.push(CanonicalCommand::SetActiveBody {
            definition_id,
            id: body,
        });
    }

    /// The name and the visibility of the body a new definition has.
    fn first_body(&mut self, of: &Definition, definition_id: DefinitionId) {
        let Some(body) = of.body(FIRST_BODY) else {
            return;
        };
        self.commands.push(CanonicalCommand::RenameBody {
            definition_id,
            id: FIRST_BODY,
            name: body.name().to_owned(),
        });
        if !body.visible() {
            self.commands.push(CanonicalCommand::SetBodyVisibility {
                definition_id,
                id: FIRST_BODY,
                visible: false,
            });
        }
    }

    /// The threads tapped into feature `was` or cut on it, on `id`.
    fn threads(&mut self, was: FeatureId, id: FeatureId) {
        let mut tapped = self.from.hole_threads();
        if let Some((_, thread)) = tapped.find(|(feature, _)| *feature == was) {
            self.commands.push(CanonicalCommand::SetHoleThread {
                id,
                thread: Some(thread.clone()),
            });
        }
        if let Some(thread) = self.from.shaft_thread(was) {
            self.commands.push(CanonicalCommand::SetShaftThread {
                id,
                thread: Some(thread.clone()),
            });
        }
    }

    /// The groups inside `definition`, each after the one it lies in.
    fn local_groups(&mut self, definition: &Definition, definition_id: DefinitionId) {
        let key = |definition_id, local_id| LocalGroupKey {
            definition_id,
            local_id,
        };
        let group = |id: LocalGroupId| self.from.local_group(key(definition.id(), id));
        let depth = |id| std::iter::successors(Some(id), |id| group(*id)?.parent()).count();
        let mut ids = definition.local_group_ids().to_vec();
        ids.sort_by_key(|id| depth(*id));
        let groups = ids.into_iter().filter_map(group);
        self.commands
            .extend(groups.map(|group| CanonicalCommand::CreateLocalGroup {
                key: key(definition_id, group.key().local_id),
                name: group.name().to_owned(),
                transform: group.transform(),
                parent: group.parent(),
            }));
    }

    /// `part` of a component, in `definition_id` and of `shape`.
    fn local_part(
        &mut self,
        part: &LocalOccurrence,
        definition_id: DefinitionId,
        shape: DefinitionId,
    ) {
        let key = LocalOccurrenceKey {
            definition_id,
            local_id: part.key().local_id,
        };
        let tags = part.tags().iter().copied();
        self.commands.push(CanonicalCommand::CreateLocalOccurrence {
            key,
            definition_id: shape,
            name: part.name().to_owned(),
            transform: part.transform(),
            parent: part.parent(),
            tags: tags
                .filter(|tag| still_has_tag(self.into, self.from, *tag))
                .collect(),
            visible: part.visible(),
        });
        if part.color().is_some() {
            self.commands
                .push(CanonicalCommand::SetLocalOccurrenceColor {
                    key,
                    color: part.color(),
                });
        }
    }
}

/// Whether definition `id` makes the same shape in both models: its features,
/// bodies and threads, and those of every definition placed in it. Its name may
/// differ.
fn same_shape(
    left: &Snapshot,
    right: &Snapshot,
    id: DefinitionId,
    checked: &mut BTreeSet<DefinitionId>,
) -> bool {
    if !checked.insert(id) {
        return true;
    }
    let (Some(a), Some(b)) = (left.definition(id), right.definition(id)) else {
        return false;
    };
    let same_feature = |feature: &FeatureId| {
        let same = match (
            left.shared_feature(*feature),
            right.shared_feature(*feature),
        ) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a == b,
            _ => false,
        };
        let hole = |snapshot: &Snapshot| {
            let made = snapshot.hole_threads().find(|(id, _)| id == feature);
            made.map(|(_, thread)| thread.clone())
        };
        same && a.feature_body_ownership(*feature) == b.feature_body_ownership(*feature)
            && left.shaft_thread(*feature) == right.shaft_thread(*feature)
            && hole(left) == hole(right)
    };
    let same_local = |local_id| {
        let key = LocalOccurrenceKey {
            definition_id: id,
            local_id,
        };
        left.local_occurrence(key) == right.local_occurrence(key)
    };
    let same_group = |local_id| {
        let key = LocalGroupKey {
            definition_id: id,
            local_id,
        };
        left.local_group(key) == right.local_group(key)
    };
    a.feature_ids() == b.feature_ids()
        && a.active_body_id() == b.active_body_id()
        && a.bodies().eq(b.bodies())
        && a.bodies().all(|body| {
            left.suppressed_feature_ids(id, body.id())
                == right.suppressed_feature_ids(id, body.id())
        })
        && a.local_occurrence_ids() == b.local_occurrence_ids()
        && a.local_group_ids() == b.local_group_ids()
        && a.feature_ids().iter().all(same_feature)
        && a.local_occurrence_ids().iter().copied().all(same_local)
        && a.local_group_ids().iter().copied().all(same_group)
        && a.local_occurrence_ids().iter().all(|local_id| {
            let key = LocalOccurrenceKey {
                definition_id: id,
                local_id: *local_id,
            };
            left.local_occurrence(key)
                .is_some_and(|part| same_shape(left, right, part.definition_id(), checked))
        })
}
