//! Group and Ungroup of objects: parts, components and groups, at the top of the model or
//! inside an open group.

use crate::*;

/// Why Group cannot take the selection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum GroupRefusal {
    /// Fewer than two objects, or parts of an open component.
    Selection,
    /// The objects lie in different groups, so no one group can hold them where they are.
    Parents,
}

impl KetchupApp {
    /// What Group puts together and the group they all lie in.
    fn group_sources(&self) -> Result<(ObjectSet, Option<GroupId>), GroupRefusal> {
        let objects = self.selected_objects();
        let parts = &objects.occurrences;
        if objects.groups.len() + parts.len() < 2
            || !self.component_is_closed()
            || !parts
                .iter()
                .all(|path| path.is_root() && self.occurrence_in_active_context(path))
        {
            return Err(GroupRefusal::Selection);
        }
        let snapshot = self.document.current();
        let groups = objects
            .groups
            .iter()
            .map(|id| snapshot.group(*id)?.parent());
        let parents: BTreeSet<_> = parts
            .iter()
            .map(|path| snapshot.occurrence(path.root_occurrence())?.parent())
            .chain(groups)
            .collect();
        match (parents.first(), parents.len()) {
            (Some(parent), 1) => Ok((objects, *parent)),
            _ => Err(GroupRefusal::Parents),
        }
    }

    /// Why Group is not offered for the selection.
    pub(crate) fn group_unavailable_key(&self) -> &'static str {
        match self.group_sources() {
            Err(GroupRefusal::Parents) => "command-unavailable-group-parents",
            _ => "command-unavailable-selection",
        }
    }

    pub(crate) fn group_selection_source_plan(&self) -> Option<GroupSelectionSourcePlan> {
        let (objects, parent) = match self.group_sources() {
            Ok(sources) => sources,
            Err(GroupRefusal::Selection | GroupRefusal::Parents) => return None,
        };
        let snapshot = self.document.current();
        let group_id = GroupId(
            snapshot
                .groups()
                .map(|group| group.id().0)
                .max()
                .unwrap_or(0)
                .checked_add(1)?,
        );
        let occurrence_ids: BTreeSet<_> = objects
            .occurrences
            .iter()
            .map(InstancePath::root_occurrence)
            .collect();
        let mut commands = vec![CanonicalCommand::CreateGroup {
            id: group_id,
            name: self.catalog.format(
                "model-default-group",
                &BTreeMap::from([("number", group_id.0.to_string())]),
            ),
            transform: Transform::identity(),
            parent,
        }];
        let parent = Some(group_id);
        commands.extend(
            (occurrence_ids.iter())
                .map(|id| CanonicalCommand::SetOccurrenceParent { id: *id, parent }),
        );
        commands.extend(
            (objects.groups.iter()).map(|id| CanonicalCommand::SetGroupParent { id: *id, parent }),
        );
        Some(GroupSelectionSourcePlan {
            source_revision: snapshot.revision_id(),
            group_id,
            occurrence_count: occurrence_ids.len(),
            occurrence_ids,
            child_groups: objects.groups,
            edit_context: self.selection.edit_context.clone(),
            commands,
        })
    }

    pub(crate) fn apply_group_selection_source_plan(
        &mut self,
        plan: GroupSelectionSourcePlan,
    ) -> bool {
        if plan.source_revision != self.document_revision()
            || plan.occurrence_count != plan.occurrence_ids.len()
            || self.group_selection_source_plan().as_ref() != Some(&plan)
        {
            return false;
        }
        if self
            .apply_batch_with_work_recovery(&CommandBatch::new(plan.commands))
            .is_err()
        {
            return false;
        }
        self.select_group(plan.group_id);
        let count = plan.occurrence_count + plan.child_groups.len();
        self.digest = self.catalog.format(
            "digest-grouped",
            &BTreeMap::from([("count", count.to_string())]),
        );
        true
    }

    pub fn group_selected(&mut self) -> bool {
        let Some(plan) = self.group_selection_source_plan() else {
            return false;
        };
        self.apply_group_selection_source_plan(plan)
    }

    /// Takes the selected groups apart, one level: what each holds goes to the group around
    /// it, where it stands. Hidden parts go too, or the group could not be deleted.
    pub(crate) fn ungroup_selection_source_plan(&self) -> Option<UngroupSelectionSourcePlan> {
        let group_ids = &self.selection.groups;
        if !self.component_is_closed() || group_ids.is_empty() {
            return None;
        }
        let snapshot = self.document.current();
        let mut occurrence_ids = BTreeSet::new();
        let mut child_groups = BTreeSet::new();
        let mut commands = Vec::new();
        for group_id in group_ids {
            let group = snapshot.group(*group_id)?;
            let (frame, parent) = (group.transform(), group.parent());
            for part in snapshot.occurrences() {
                if part.parent() != Some(*group_id) {
                    continue;
                }
                let id = part.id();
                occurrence_ids.insert(id);
                commands.push(CanonicalCommand::SetOccurrenceTransform {
                    id,
                    transform: frame.compose(part.transform()),
                });
                commands.push(CanonicalCommand::SetOccurrenceParent { id, parent });
            }
            for child in snapshot.groups() {
                if child.parent() != Some(*group_id) {
                    continue;
                }
                let id = child.id();
                child_groups.insert(id);
                commands.push(CanonicalCommand::SetGroupTransform {
                    id,
                    transform: frame.compose(child.transform()),
                });
                commands.push(CanonicalCommand::SetGroupParent { id, parent });
            }
            commands.push(CanonicalCommand::DeleteGroup { id: *group_id });
        }
        Some(UngroupSelectionSourcePlan {
            source_revision: snapshot.revision_id(),
            group_ids: group_ids.clone(),
            occurrence_count: occurrence_ids.len(),
            occurrence_ids,
            child_groups,
            edit_context: self.selection.edit_context.clone(),
            commands,
        })
    }

    pub(crate) fn apply_ungroup_selection_source_plan(
        &mut self,
        plan: UngroupSelectionSourcePlan,
    ) -> bool {
        if plan.source_revision != self.document_revision()
            || plan.occurrence_count != plan.occurrence_ids.len()
            || self.ungroup_selection_source_plan().as_ref() != Some(&plan)
        {
            return false;
        }
        let loose = self.selected_objects().occurrences;
        if self
            .apply_batch_with_work_recovery(&CommandBatch::new(plan.commands))
            .is_err()
        {
            return false;
        }
        let snapshot = self.document.current();
        let count = plan.occurrence_count + plan.child_groups.len();
        let freed = (plan.occurrence_ids.into_iter())
            .filter(|id| snapshot.occurrence_effectively_visible(*id) == Some(true))
            .map(InstancePath::root);
        let objects = freed
            .chain(loose)
            .map(PickedObject::Occurrence)
            .chain(plan.child_groups.into_iter().map(PickedObject::Group));
        self.select_objects(objects, false);
        self.digest = self.catalog.format(
            "digest-ungrouped",
            &BTreeMap::from([("count", count.to_string())]),
        );
        true
    }

    pub fn ungroup_selected(&mut self) -> bool {
        let Some(plan) = self.ungroup_selection_source_plan() else {
            return false;
        };
        self.apply_ungroup_selection_source_plan(plan)
    }

    /// Whether no component is open: the parts of the document itself are edited, those of
    /// an open group or all of them.
    pub(crate) fn component_is_closed(&self) -> bool {
        !matches!(
            self.selection.edit_context.last(),
            Some(EditContext::Definition { .. })
        )
    }
}
