//! Group and Ungroup of objects: parts, components and groups, at the top of the model or
//! inside an open group. Ungroup of a component explodes it into a group of its parts.

use crate::*;

/// Why Group cannot take the selection.
#[derive(Clone, Debug, Eq, PartialEq)]
enum GroupRefusal {
    /// Fewer than two objects, or parts of an open component.
    Selection,
    /// The objects lie in different groups, so no one group can hold them where they are.
    Parents,
    /// The object lies in the logical group, which clicks see through, and others do not.
    Logical(PickedObject, GroupId),
}

/// What Ungroup makes of the selection.
#[derive(Debug, Default)]
pub(crate) struct UngroupPlan {
    /// How many groups end.
    groups: usize,
    /// What was right in them.
    parts: BTreeSet<OccurrenceId>,
    child_groups: BTreeSet<GroupId>,
    /// The groups the components become, and how many parts these hold.
    exploded: Vec<GroupId>,
    exploded_parts: usize,
    /// Selected parts there is nothing to take apart in.
    loose: BTreeSet<InstancePath>,
    commands: Vec<CanonicalCommand>,
}

impl UngroupPlan {
    /// Ends `group_id` and leaves what it holds in the group around it.
    fn free_members(&mut self, snapshot: &Snapshot, group_id: GroupId) {
        let Some(group) = snapshot.group(group_id) else {
            return;
        };
        let (frame, parent) = (group.transform(), group.parent());
        let inside = Some(group_id);
        for part in snapshot
            .occurrences()
            .filter(|part| part.parent() == inside)
        {
            let (id, transform) = (part.id(), frame.compose(part.transform()));
            self.parts.insert(id);
            self.commands.extend([
                CanonicalCommand::SetOccurrenceTransform { id, transform },
                CanonicalCommand::SetOccurrenceParent { id, parent },
            ]);
        }
        for child in snapshot.groups().filter(|child| child.parent() == inside) {
            let (id, transform) = (child.id(), frame.compose(child.transform()));
            self.child_groups.insert(id);
            self.commands.extend([
                CanonicalCommand::SetGroupTransform { id, transform },
                CanonicalCommand::SetGroupParent { id, parent },
            ]);
        }
        self.commands
            .push(CanonicalCommand::DeleteGroup { id: group_id });
    }
}

/// Whether the part `id` of the document is a component: made of parts of its own.
fn is_component(snapshot: &Snapshot, id: OccurrenceId) -> bool {
    snapshot
        .occurrence(id)
        .and_then(|part| snapshot.definition(part.definition_id()))
        .is_some_and(|definition| !definition.local_occurrence_ids().is_empty())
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
        let groups = (objects.groups.iter())
            .map(|id| Some((PickedObject::Group(*id), snapshot.group(*id)?.parent())));
        let members: Option<Vec<_>> = parts
            .iter()
            .map(|path| {
                let part = snapshot.occurrence(path.root_occurrence())?;
                Some((PickedObject::Occurrence(path.clone()), part.parent()))
            })
            .chain(groups)
            .collect();
        let members = members.ok_or(GroupRefusal::Selection)?;
        let parent = members.first().and_then(|(_, parent)| *parent);
        if members.iter().all(|(_, other)| *other == parent) {
            return Ok((objects, parent));
        }
        let logical = members.into_iter().find_map(|(object, parent)| {
            let parent = snapshot.group(parent?)?;
            parent.logical().then(|| (object, parent.id()))
        });
        Err(logical.map_or(GroupRefusal::Parents, |(object, group)| {
            GroupRefusal::Logical(object, group)
        }))
    }

    /// Why Group is not offered for the selection.
    pub(crate) fn group_refusal(&self) -> Rejection {
        match self.group_sources() {
            Err(GroupRefusal::Parents) => self.catalog.refusal("command-unavailable-group-parents"),
            Err(GroupRefusal::Logical(object, group)) => self.catalog.refusal_with(
                "command-unavailable-group-logical",
                &BTreeMap::from([
                    ("part", self.arranged_name(&object)),
                    ("group", self.object_name(&PickedObject::Group(group))),
                ]),
            ),
            Ok(_) | Err(GroupRefusal::Selection) => {
                self.catalog.refusal("command-unavailable-pick-two-objects")
            }
        }
    }

    pub(crate) fn group_selection_source_plan(&self) -> Option<GroupSelectionSourcePlan> {
        let (objects, parent) = match self.group_sources() {
            Ok(sources) => sources,
            Err(GroupRefusal::Selection | GroupRefusal::Parents | GroupRefusal::Logical(..)) => {
                return None;
            }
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
        if !self.commit_batch(&CommandBatch::new(plan.commands)) {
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

    /// Whether Ungroup has a group or a component to take apart. What stands in the way of
    /// a component is not asked here, which would read the whole document: the command says
    /// it when it runs.
    pub(crate) fn can_ungroup(&self) -> bool {
        self.component_is_closed()
            && (!self.selection.groups.is_empty() || {
                let snapshot = self.document.current();
                let mut paths = self.selection.occurrences.iter();
                paths.any(|path| path.is_root() && is_component(&snapshot, path.root_occurrence()))
            })
    }

    /// Takes the selected groups and components apart, one level: what a group holds goes to
    /// the group around it, a component becomes a group of its parts, and all of it stays
    /// where it stands. Hidden parts go too, or the group could not be deleted.
    pub(crate) fn ungroup_plan(&self) -> Result<UngroupPlan, Rejection> {
        self.refuse_in_open_component()?;
        let snapshot = self.document.current();
        let loose = self.selection.loose();
        let (components, loose): (BTreeSet<_>, BTreeSet<_>) = loose
            .into_iter()
            .partition(|path| path.is_root() && is_component(&snapshot, path.root_occurrence()));
        let components = components
            .iter()
            .map(InstancePath::root_occurrence)
            .collect();
        let mut plan = UngroupPlan {
            groups: self.selection.groups.len(),
            loose,
            ..UngroupPlan::default()
        };
        for group_id in &self.selection.groups {
            plan.free_members(&snapshot, *group_id);
        }
        for exploded in self.component_explode_plans(&components)? {
            plan.exploded.push(exploded.group_id);
            plan.exploded_parts += exploded.occurrence_ids.len();
            plan.commands.extend(exploded.commands);
        }
        if plan.commands.is_empty() {
            return Err(self.catalog.refusal("command-unavailable-explode"));
        }
        Ok(plan)
    }

    /// Ungroup on the selection, one Undo step. What came out of the groups and the groups
    /// the components became end up selected. A refusal is in the status line.
    pub fn ungroup_selected(&mut self) -> bool {
        let done = self.ungroup_plan().and_then(|mut plan| {
            let batch = CommandBatch::new(std::mem::take(&mut plan.commands));
            self.apply_batch_with_work_recovery(&batch)
                .map_err(|error| failed("component.explode", error))?;
            Ok(plan)
        });
        let plan = match done {
            Ok(plan) => plan,
            Err(refusal) => {
                self.digest = refusal.reason_text().to_owned();
                return false;
            }
        };
        self.digest = self.ungrouped_digest(&plan);
        let snapshot = self.document.current();
        let freed = (plan.parts.iter())
            .filter(|id| snapshot.occurrence_effectively_visible(**id) == Some(true))
            .map(|id| InstancePath::root(*id));
        let groups = plan.child_groups.into_iter().chain(plan.exploded);
        let objects = freed
            .chain(plan.loose)
            .map(PickedObject::Occurrence)
            .chain(groups.map(PickedObject::Group));
        self.select_objects(objects, false);
        true
    }

    fn ungrouped_digest(&self, plan: &UngroupPlan) -> String {
        let freed = (plan.parts.len() + plan.child_groups.len()).to_string();
        match (plan.groups, &plan.exploded[..]) {
            (_, []) => self
                .catalog
                .format("digest-ungrouped", &BTreeMap::from([("count", freed)])),
            (0, [group]) => {
                let named = PickedObject::Group(*group);
                self.catalog.format(
                    "digest-exploded-component",
                    &BTreeMap::from([
                        ("name", self.object_name(&named)),
                        ("count", plan.exploded_parts.to_string()),
                    ]),
                )
            }
            (groups, components) => self.catalog.format(
                "digest-exploded-objects",
                &BTreeMap::from([
                    ("groups", groups.to_string()),
                    ("components", components.len().to_string()),
                ]),
            ),
        }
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
