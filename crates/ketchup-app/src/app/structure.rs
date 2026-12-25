//! Model structure: occurrences, definitions, groups, components, renaming, replacing and visibility.

use crate::*;
use ketchup_application::unused_definitions::unused_definitions;

impl KetchupApp {
    #[cfg(feature = "testing")]
    pub fn headless_select_occurrence(&mut self, occurrence_id: OccurrenceId) -> bool {
        if self.document.current().occurrence(occurrence_id).is_none() {
            return false;
        }
        self.selection.select_occurrence(occurrence_id, false);
        true
    }

    pub(crate) fn definition_is_imported_exact_body(
        snapshot: &Snapshot,
        definition_id: DefinitionId,
    ) -> bool {
        snapshot
            .definition(definition_id)
            .is_some_and(|definition| {
                matches!(
                    definition.feature_ids(),
                    [feature_id]
                        if snapshot.feature(*feature_id).is_some_and(|feature| {
                            matches!(feature.kind(), FeatureKind::ImportedExactBody(_))
                        })
                )
            })
    }

    /// Canonical definition referenced by an occurrence.
    #[must_use]
    pub fn occurrence_definition_id(&self, occurrence_id: OccurrenceId) -> Option<DefinitionId> {
        self.document
            .current()
            .occurrence(occurrence_id)
            .map(|occurrence| occurrence.definition_id())
    }

    /// Derived box origin and size for an occurrence in model millimetres.
    #[must_use]
    pub fn occurrence_box_geometry(&self, occurrence_id: u64) -> Option<(Vec3, Vec3)> {
        self.active_boxes()
            .into_iter()
            .find(|item| item.instance_path == InstancePath::root(OccurrenceId(occurrence_id)))
            .map(|item| (item.origin_mm, item.size_mm))
    }

    /// How many occurrences are currently selected.
    #[must_use]
    pub fn selected_occurrence_count(&self) -> usize {
        self.selection.occurrences.len()
    }

    #[must_use]
    pub fn occurrence_is_selected(&self, id: OccurrenceId) -> bool {
        self.selected_instance_paths()
            .contains(&InstancePath::root(id))
    }

    /// How many definitions the active document holds.
    #[must_use]
    pub fn definition_count(&self) -> usize {
        self.document.current().definitions().count()
    }

    #[must_use]
    pub fn occurrence_count(&self) -> usize {
        self.document.current().occurrences().count()
    }

    /// How many groups the active document holds.
    #[must_use]
    pub fn group_count(&self) -> usize {
        self.document.current().groups().count()
    }

    pub(crate) fn selected_root_occurrence_ids(
        &self,
    ) -> Result<BTreeSet<OccurrenceId>, RootOccurrenceSelectionError> {
        let paths = self.selected_instance_paths();
        let root_count = paths.iter().filter(|path| path.is_root()).count();
        if root_count == paths.len() {
            return Ok(paths
                .into_iter()
                .map(|path| path.root_occurrence())
                .collect());
        }
        Err(if root_count == 0 {
            RootOccurrenceSelectionError::Nested { paths }
        } else {
            RootOccurrenceSelectionError::Mixed { paths }
        })
    }

    pub(crate) fn root_occurrence_selection_error(
        &self,
        error: &RootOccurrenceSelectionError,
    ) -> Rejection {
        let (key, paths) = match error {
            RootOccurrenceSelectionError::Nested { paths } => {
                ("selection-error-nested-instance-paths", paths)
            }
            RootOccurrenceSelectionError::Mixed { paths } => {
                ("selection-error-mixed-instance-paths", paths)
            }
        };
        self.catalog.refusal_with(
            key,
            &BTreeMap::from([(
                "paths",
                paths
                    .iter()
                    .map(Self::instance_path_label)
                    .collect::<Vec<_>>()
                    .join(", "),
            )]),
        )
    }

    pub(crate) fn selected_occurrence_ids(&self) -> BTreeSet<OccurrenceId> {
        if matches!(
            self.selection.edit_context.last(),
            Some(EditContext::Definition { .. })
        ) {
            return BTreeSet::new();
        }
        self.selected_root_occurrence_ids().unwrap_or_default()
    }

    pub(crate) fn selected_definition_id(&self) -> Option<DefinitionId> {
        self.selected_definition_id_for_snapshot(&self.document.current())
    }

    pub(crate) fn selected_definition_id_for_snapshot(
        &self,
        snapshot: &Snapshot,
    ) -> Option<DefinitionId> {
        let selected = self.selected_instance_paths();
        let definitions = self
            .active_scene_query_for_snapshot(snapshot)
            .into_iter()
            .filter(|item| selected.contains(&item.instance_path))
            .map(|item| item.definition_id)
            .collect::<BTreeSet<_>>();
        (definitions.len() == 1).then(|| *definitions.first().expect("one definition exists"))
    }

    /// Selects the part or component of an Outliner row, exactly that one: the way to one
    /// part of a closed group.
    pub(crate) fn select_from_outliner(&mut self, instance_path: InstancePath, additive: bool) {
        if !self.occurrence_in_active_context(&instance_path) {
            return;
        }
        let snapshot = self.document.current();
        let mut scene = snapshot.scene_query().into_iter();
        let row = scene.find(|item| item.instance_path == instance_path);
        self.select_object(PickedObject::Occurrence(instance_path), additive);
        if let Some(item) = row {
            self.digest = self.catalog.format(
                "digest-selected-outliner",
                &BTreeMap::from([("name", item.occurrence_name)]),
            );
        }
    }

    pub(crate) fn select_definition(&mut self, definition_id: DefinitionId, additive: bool) {
        let snapshot = self.document.current();
        let Some(definition) = snapshot.definition(definition_id) else {
            return;
        };
        self.end_transform_correction();
        let ids = self
            .active_scene_query()
            .into_iter()
            .filter(|item| item.definition_id == definition_id)
            .map(|item| item.instance_path)
            .collect::<Vec<_>>();
        let name = definition.name().to_owned();
        if !additive {
            self.selection.clear();
        }
        self.selection.occurrences.extend(ids.iter().cloned());
        self.digest = self.catalog.format(
            "digest-selected-definition",
            &BTreeMap::from([("name", name), ("count", ids.len().to_string())]),
        );
    }

    pub(crate) fn outliner_query(&self) -> Vec<OutlinerDefinition> {
        let snapshot = self.document.current();
        let projection = CanonicalInteractionProjection::from_snapshot(&snapshot);
        let scoped = !self.selection.edit_context.is_empty();
        let scene = if scoped {
            self.active_scene_query()
        } else {
            snapshot.scene_query()
        };
        // One pass each instead of a scan per definition: a program model has
        // hundreds of single-use definitions and this runs every frame.
        let mut sizes = BTreeMap::new();
        for occurrence in projection.occurrences() {
            sizes
                .entry(occurrence.body.definition_id)
                .or_insert(occurrence.local_box);
        }
        // Program and imported parts have no canonical box; read them the way
        // the selection readout does instead of claiming 0 × 0 × 0.
        let exact = self.exact_results_for_snapshot(&snapshot);
        let mut by_definition = BTreeMap::<_, Vec<_>>::new();
        for item in &scene {
            by_definition
                .entry(item.definition_id)
                .or_default()
                .push(item);
        }
        snapshot
            .definitions()
            .filter(|definition| !scoped || by_definition.contains_key(&definition.id()))
            .map(|definition| {
                let local_box = sizes.get(&definition.id()).copied().flatten();
                let specification =
                    Self::object_bounds(&snapshot, exact, definition.id(), local_box).map_or_else(
                        || "—".to_owned(),
                        |[minimum, maximum]| {
                            let size = maximum - minimum;
                            self.user_decimal(format!(
                                "{} × {} × {}",
                                format_height(size.x),
                                format_height(size.y),
                                format_height(size.z)
                            ))
                        },
                    );
                let occurrences = by_definition
                    .get(&definition.id())
                    .into_iter()
                    .flatten()
                    .map(|item| {
                        #[cfg(test)]
                        let matrix = item.transform.matrix();
                        OutlinerOccurrence {
                            instance_path: item.instance_path.clone(),
                            name: item.occurrence_name.clone(),
                            #[cfg(test)]
                            position: format!(
                                "{},{}",
                                format_height(matrix[3]),
                                format_height(matrix[7])
                            ),
                            visible: item.visible,
                            parent: item.parent,
                        }
                    })
                    .collect();
                OutlinerDefinition {
                    id: definition.id(),
                    name: definition.name().to_owned(),
                    specification,
                    occurrences,
                }
            })
            .collect()
    }

    /// The groups of the open context, each followed by the groups in it, with the count of
    /// all parts below. An open component shows its own groups instead.
    pub(crate) fn outliner_groups(&self) -> Vec<OutlinerGroup> {
        let snapshot = self.document.current();
        let open = match self.selection.edit_context.last() {
            Some(EditContext::Definition { .. }) => return Vec::new(),
            Some(EditContext::Group(id)) => Some(*id),
            None => None,
        };
        let mut counts = BTreeMap::<GroupId, usize>::new();
        for parent in snapshot.occurrences().filter_map(|part| part.parent()) {
            for group in snapshot.group_lineage(parent) {
                *counts.entry(group).or_default() += 1;
            }
        }
        let mut children = BTreeMap::<Option<GroupId>, Vec<&Group>>::new();
        for group in snapshot.groups() {
            children.entry(group.parent()).or_default().push(group);
        }
        let mut rows = Vec::new();
        let mut waiting: Vec<(u16, &Group)> = Vec::new();
        let mut below = |parent, depth: u16, waiting: &mut Vec<(u16, _)>| {
            let inside = children.remove(&parent).into_iter().flatten().rev();
            waiting.extend(inside.map(|group| (depth, group)));
        };
        below(open, 0, &mut waiting);
        while let Some((depth, group)) = waiting.pop() {
            rows.push(OutlinerGroup {
                id: group.id(),
                name: group.name().to_owned(),
                depth,
                member_count: counts.get(&group.id()).copied().unwrap_or(0),
            });
            below(Some(group.id()), depth.saturating_add(1), &mut waiting);
        }
        rows
    }

    pub(crate) fn make_unique_source_plan(&self) -> Option<MakeUniqueSourcePlan> {
        let occurrence_paths = self.selected_instance_paths();
        let source_path = (occurrence_paths.len() == 1)
            .then(|| occurrence_paths.first().expect("one occurrence exists"))?;
        source_path.is_root().then_some(())?;
        let occurrence_id = source_path.root_occurrence();
        let snapshot = self.document.current();
        let source_definition_id = snapshot.occurrence(occurrence_id)?.definition_id();
        let source = snapshot.definition(source_definition_id)?;
        let source_definition_name = source.name().to_owned();
        let visible_peer_ids = self
            .active_scene_query()
            .into_iter()
            .filter(|item| item.definition_id == source_definition_id)
            .filter_map(|item| {
                item.instance_path
                    .is_root()
                    .then(|| item.instance_path.root_occurrence())
            })
            .collect::<BTreeSet<_>>();
        let visible_peer_count = visible_peer_ids.len();
        (visible_peer_count > 1 && visible_peer_ids.contains(&occurrence_id)).then_some(())?;
        let new_definition_id = DefinitionId(
            snapshot
                .definitions()
                .map(|definition| definition.id().0)
                .max()
                .unwrap_or(0)
                .checked_add(1)?,
        );
        let first_feature_id = snapshot
            .features()
            .map(|feature| feature.id().0)
            .max()
            .unwrap_or(0)
            .checked_add(1)?;
        let feature_id_map = source
            .feature_ids()
            .iter()
            .enumerate()
            .map(|(offset, source_id)| {
                first_feature_id
                    .checked_add(offset as u64)
                    .map(|new_id| (*source_id, FeatureId(new_id)))
            })
            .collect::<Option<Vec<_>>>()?;
        let new_definition_name = self.catalog.format(
            "model-unique-name",
            &BTreeMap::from([("name", source_definition_name.clone())]),
        );
        Some(MakeUniqueSourcePlan {
            source_revision: snapshot.revision_id(),
            occurrence_paths,
            occurrence_id,
            source_primary: self.selection.primary.clone(),
            source_groups: self.selection.groups.clone(),
            edit_context: self.selection.edit_context.clone(),
            source_definition_id,
            source_definition_name,
            visible_peer_ids,
            visible_peer_count,
            command: CloneDefinitionPlan::new(
                occurrence_id,
                source_definition_id,
                new_definition_id,
                new_definition_name,
                feature_id_map,
            ),
        })
    }

    pub(crate) fn occurrence_rename_source_plan(&self) -> Option<OccurrenceRenameSourcePlan> {
        let occurrence_paths = self.selected_instance_paths();
        let occurrence_count = occurrence_paths.len();
        let occurrence_path = (occurrence_count == 1)
            .then(|| occurrence_paths.first().expect("one occurrence exists"))?;
        occurrence_path.is_root().then_some(())?;
        let occurrence_id = occurrence_path.root_occurrence();
        let snapshot = self.document.current();
        let original_name = snapshot.occurrence(occurrence_id)?.name().to_owned();
        self.occurrence_in_active_context(occurrence_path)
            .then_some(OccurrenceRenameSourcePlan {
                source_revision: snapshot.revision_id(),
                source_digest: snapshot.canonical_digest(),
                occurrence_paths,
                occurrence_count,
                source_primary: self.selection.primary.clone(),
                source_groups: self.selection.groups.clone(),
                edit_context: self.selection.edit_context.clone(),
                occurrence_id,
                original_name,
            })
    }

    pub(crate) fn occurrence_rename_plan(
        &self,
        pending: &PendingOccurrenceRename,
    ) -> Option<OccurrenceRenamePlan> {
        let source = self.occurrence_rename_source_plan()?;
        (source == pending.source && source.occurrence_count == source.occurrence_paths.len())
            .then_some(())?;
        let target_name = pending.name.trim();
        (!target_name.is_empty() && target_name != source.original_name).then_some(())?;
        Some(OccurrenceRenamePlan {
            command: CanonicalCommand::RenameEntity {
                id: source.occurrence_id,
                name: target_name.to_owned(),
            },
            source,
            target_name: target_name.to_owned(),
        })
    }

    pub(crate) fn begin_occurrence_rename(&mut self) {
        let Some(source) = self.occurrence_rename_source_plan() else {
            return;
        };
        self.modal.open(PendingOccurrenceRename {
            name: source.original_name.clone(),
            source,
        });
    }

    pub(crate) fn apply_occurrence_rename_plan(&mut self, plan: OccurrenceRenamePlan) -> bool {
        let pending = PendingOccurrenceRename {
            source: plan.source.clone(),
            name: plan.target_name.clone(),
        };
        if self.occurrence_rename_plan(&pending).as_ref() != Some(&plan)
            || !self.commit_part_batch(CommandBatch::new(vec![plan.command]))
        {
            return false;
        }
        self.modal.close::<PendingOccurrenceRename>();
        self.digest = self.catalog.format(
            "digest-renamed-occurrence",
            &BTreeMap::from([("name", plan.target_name)]),
        );
        true
    }

    pub fn confirm_occurrence_rename(&mut self) -> bool {
        let Some(pending) = self.modal.get::<PendingOccurrenceRename>().cloned() else {
            return false;
        };
        let Some(plan) = self.occurrence_rename_plan(&pending) else {
            return false;
        };
        self.apply_occurrence_rename_plan(plan)
    }

    #[must_use]
    pub fn rename_occurrence_visible(&self) -> bool {
        self.modal.get::<PendingOccurrenceRename>().is_some()
    }

    #[must_use]
    pub fn rename_occurrence_input(&self) -> Option<&str> {
        self.modal
            .get::<PendingOccurrenceRename>()
            .map(|pending| pending.name.as_str())
    }

    #[must_use]
    pub fn occurrence_name(&self, occurrence_id: OccurrenceId) -> Option<String> {
        self.document
            .current()
            .occurrence(occurrence_id)
            .map(|occurrence| occurrence.name().to_owned())
    }

    pub(crate) fn replacement_definition_options(
        &self,
        occurrence_id: OccurrenceId,
    ) -> Vec<(DefinitionId, String)> {
        let snapshot = self.document.current();
        let Some(occurrence) = snapshot.occurrence(occurrence_id) else {
            return Vec::new();
        };
        snapshot
            .definitions()
            .filter(|definition| definition.id() != occurrence.definition_id())
            .map(|definition| (definition.id(), definition.name().to_owned()))
            .collect()
    }

    pub(crate) fn component_replacement_source_plan(
        &self,
    ) -> Option<ComponentReplacementSourcePlan> {
        let occurrence_paths = self.selected_instance_paths();
        let source_path = (occurrence_paths.len() == 1)
            .then(|| occurrence_paths.first().expect("one occurrence exists"))?;
        source_path.is_root().then_some(())?;
        let occurrence_id = source_path.root_occurrence();
        let snapshot = self.document.current();
        let occurrence = snapshot.occurrence(occurrence_id)?;
        let source_definition_id = occurrence.definition_id();
        let source_definition_name = snapshot.definition(source_definition_id)?.name().to_owned();
        let candidate_definitions = self
            .replacement_definition_options(occurrence_id)
            .into_iter()
            .collect::<BTreeMap<_, _>>();
        let candidate_count = candidate_definitions.len();
        let initial_target_definition_id = *candidate_definitions.first_key_value()?.0;
        Some(ComponentReplacementSourcePlan {
            source_revision: snapshot.revision_id(),
            occurrence_paths,
            occurrence_count: 1,
            occurrence_id,
            source_primary: self.selection.primary.clone(),
            source_groups: self.selection.groups.clone(),
            edit_context: self.selection.edit_context.clone(),
            source_definition_id,
            source_definition_name,
            candidate_definitions,
            candidate_count,
            initial_target_definition_id,
        })
    }

    pub(crate) fn component_replacement_plan(
        &self,
        pending: &PendingComponentReplacement,
    ) -> Option<ComponentReplacementPlan> {
        let source = self.component_replacement_source_plan()?;
        (source == pending.source
            && source.occurrence_count == source.occurrence_paths.len()
            && source.candidate_count == source.candidate_definitions.len())
        .then_some(())?;
        let target_definition_name = source
            .candidate_definitions
            .get(&pending.target_definition_id)?
            .clone();
        Some(ComponentReplacementPlan {
            command: CanonicalCommand::RepointOccurrence {
                id: source.occurrence_id,
                definition_id: pending.target_definition_id,
            },
            source,
            target_definition_id: pending.target_definition_id,
            target_definition_name,
        })
    }

    pub(crate) fn begin_component_replacement(&mut self) {
        let Some(source) = self.component_replacement_source_plan() else {
            return;
        };
        let target_definition_id = source.initial_target_definition_id;
        self.modal.open(PendingComponentReplacement {
            source,
            target_definition_id,
        });
    }

    #[must_use]
    pub fn component_replacement_visible(&self) -> bool {
        self.modal.get::<PendingComponentReplacement>().is_some()
    }

    #[must_use]
    pub fn component_replacement_input(&self) -> Option<(OccurrenceId, DefinitionId)> {
        self.modal
            .get::<PendingComponentReplacement>()
            .map(|pending| (pending.source.occurrence_id, pending.target_definition_id))
    }

    pub(crate) fn apply_component_replacement_plan(
        &mut self,
        plan: ComponentReplacementPlan,
    ) -> bool {
        let pending = PendingComponentReplacement {
            source: plan.source.clone(),
            target_definition_id: plan.target_definition_id,
        };
        if self.component_replacement_plan(&pending).as_ref() != Some(&plan) {
            return false;
        }
        let ComponentReplacementPlan {
            source,
            target_definition_id,
            target_definition_name,
            command,
        } = plan;
        if self
            .apply_batch_with_work_recovery(&CommandBatch::new(vec![command]))
            .is_err()
        {
            return false;
        }
        if let Some(primary) = self.selection.primary.as_mut()
            && primary.instance_path == InstancePath::root(source.occurrence_id)
        {
            primary.definition_id = target_definition_id;
        }
        self.modal.close::<PendingComponentReplacement>();
        self.digest = self.catalog.format(
            "digest-replaced-component",
            &BTreeMap::from([("name", target_definition_name)]),
        );
        true
    }

    pub fn confirm_component_replacement(&mut self) -> bool {
        let Some(pending) = self.modal.get::<PendingComponentReplacement>().cloned() else {
            return false;
        };
        let Some(plan) = self.component_replacement_plan(&pending) else {
            return false;
        };
        self.apply_component_replacement_plan(plan)
    }

    pub(crate) fn definition_rename_source_plan(&self) -> Option<DefinitionRenameSourcePlan> {
        let instance_paths = self.selected_instance_paths();
        let instance_count = instance_paths.len();
        (instance_count > 0).then_some(())?;
        let definition_id = self.selected_definition_id()?;
        let snapshot = self.document.current();
        let original_name = snapshot.definition(definition_id)?.name().to_owned();
        Some(DefinitionRenameSourcePlan {
            source_revision: snapshot.revision_id(),
            source_digest: snapshot.canonical_digest(),
            instance_paths,
            instance_count,
            source_primary: self.selection.primary.clone(),
            source_groups: self.selection.groups.clone(),
            edit_context: self.selection.edit_context.clone(),
            definition_id,
            original_name,
        })
    }

    pub(crate) fn definition_rename_plan(
        &self,
        pending: &PendingDefinitionRename,
    ) -> Option<DefinitionRenamePlan> {
        let source = self.definition_rename_source_plan()?;
        (source == pending.source && source.instance_count == source.instance_paths.len())
            .then_some(())?;
        let target_name = pending.name.trim();
        (!target_name.is_empty() && target_name != source.original_name).then_some(())?;
        Some(DefinitionRenamePlan {
            command: CanonicalCommand::RenameDefinition {
                id: source.definition_id,
                name: target_name.to_owned(),
            },
            source,
            target_name: target_name.to_owned(),
        })
    }

    pub(crate) fn begin_definition_rename(&mut self) {
        let Some(source) = self.definition_rename_source_plan() else {
            return;
        };
        self.modal.open(PendingDefinitionRename {
            name: source.original_name.clone(),
            source,
        });
    }

    pub(crate) fn apply_definition_rename_plan(&mut self, plan: DefinitionRenamePlan) -> bool {
        let pending = PendingDefinitionRename {
            source: plan.source.clone(),
            name: plan.target_name.clone(),
        };
        if self.definition_rename_plan(&pending).as_ref() != Some(&plan)
            || self
                .apply_batch_with_work_recovery(&CommandBatch::new(vec![plan.command]))
                .is_err()
        {
            return false;
        }
        self.modal.close::<PendingDefinitionRename>();
        self.digest = self.catalog.format(
            "digest-renamed-definition",
            &BTreeMap::from([("name", plan.target_name)]),
        );
        true
    }

    pub fn confirm_definition_rename(&mut self) -> bool {
        let Some(pending) = self.modal.get::<PendingDefinitionRename>().cloned() else {
            return false;
        };
        let Some(plan) = self.definition_rename_plan(&pending) else {
            return false;
        };
        self.apply_definition_rename_plan(plan)
    }

    pub(crate) fn purge_unused_source_plan(&self) -> Option<PurgeUnusedSourcePlan> {
        let definition_ids = unused_definitions(&self.document.current());
        let definition_count = definition_ids.len();
        (definition_count > 0).then_some(PurgeUnusedSourcePlan {
            definition_ids,
            definition_count,
        })
    }

    #[must_use]
    pub fn rename_definition_visible(&self) -> bool {
        self.modal.get::<PendingDefinitionRename>().is_some()
    }

    #[must_use]
    pub fn rename_definition_input(&self) -> Option<&str> {
        self.modal
            .get::<PendingDefinitionRename>()
            .map(|pending| pending.name.as_str())
    }

    #[must_use]
    pub fn definition_name(&self, definition_id: DefinitionId) -> Option<String> {
        self.document
            .current()
            .definition(definition_id)
            .map(|definition| definition.name().to_owned())
    }

    /// Number of definitions the Model menu can safely purge right now.
    #[must_use]
    pub fn purgeable_definition_count(&self) -> usize {
        self.purge_unused_source_plan()
            .map_or(0, |plan| plan.definition_count)
    }

    pub(crate) fn apply_purge_unused_source_plan(&mut self, plan: PurgeUnusedSourcePlan) -> bool {
        if plan.definition_count != plan.definition_ids.len()
            || self.purge_unused_source_plan().as_ref() != Some(&plan)
            || self
                .apply_batch_with_work_recovery(&CommandBatch::new(
                    plan.definition_ids
                        .into_iter()
                        .map(|id| CanonicalCommand::DeleteDefinition { id })
                        .collect(),
                ))
                .is_err()
        {
            return false;
        }
        self.digest = self.catalog.format(
            "digest-purged-unused",
            &BTreeMap::from([("count", plan.definition_count.to_string())]),
        );
        true
    }

    /// Remove every definition nothing is made from as one canonical undo step.
    pub fn purge_unused_definitions(&mut self) -> bool {
        let Some(plan) = self.purge_unused_source_plan() else {
            return false;
        };
        self.apply_purge_unused_source_plan(plan)
    }

    pub(crate) fn grounded_occurrence_source_plan(
        &self,
        target_grounded: bool,
    ) -> Option<GroundedOccurrenceSourcePlan> {
        if !self.selection.groups.is_empty() || !self.component_is_closed() {
            return None;
        }
        let occurrence_paths = self.selected_instance_paths();
        let occurrence_count = occurrence_paths.len();
        let occurrence_path = (occurrence_count == 1)
            .then(|| occurrence_paths.first().expect("one occurrence exists"))?;
        if !occurrence_path.is_root() {
            return None;
        }
        let occurrence_id = occurrence_path.root_occurrence();
        let snapshot = self.document.current();
        snapshot.occurrence(occurrence_id)?;
        let source_grounded = snapshot.occurrence_is_grounded(occurrence_id);
        (source_grounded != target_grounded).then_some(GroundedOccurrenceSourcePlan {
            source_revision: snapshot.revision_id(),
            source_digest: snapshot.canonical_digest(),
            occurrence_paths,
            occurrence_count,
            source_primary: self.selection.primary.clone(),
            source_groups: self.selection.groups.clone(),
            edit_context: self.selection.edit_context.clone(),
            occurrence_id,
            source_grounded,
            target_grounded,
            command: CanonicalCommand::SetOccurrenceGrounded {
                id: occurrence_id,
                grounded: target_grounded,
            },
        })
    }

    pub(crate) fn apply_grounded_occurrence_source_plan(
        &mut self,
        plan: GroundedOccurrenceSourcePlan,
    ) -> bool {
        if plan.source_revision != self.document.current().revision_id()
            || plan.source_digest != self.document.current().canonical_digest()
            || plan.occurrence_count != plan.occurrence_paths.len()
            || self
                .grounded_occurrence_source_plan(plan.target_grounded)
                .as_ref()
                != Some(&plan)
            || self
                .apply_batch_with_work_recovery(&CommandBatch::new(vec![plan.command]))
                .is_err()
        {
            return false;
        }
        self.digest = self.catalog.text(if plan.target_grounded {
            "digest-grounded-occurrence"
        } else {
            "digest-ungrounded-occurrence"
        });
        true
    }

    /// Ground or unground the one selected root occurrence as one undo step.
    pub fn set_selected_occurrence_grounded(&mut self, grounded: bool) -> bool {
        let Some(plan) = self.grounded_occurrence_source_plan(grounded) else {
            return false;
        };
        self.apply_grounded_occurrence_source_plan(plan)
    }

    pub(crate) fn hide_others_source_plan(&self) -> Option<HideOthersSourcePlan> {
        self.component_is_closed().then_some(())?;
        let selected_occurrence_ids = self.selected_occurrence_ids();
        let selected_paths = self.selected_instance_paths();
        if selected_occurrence_ids.is_empty()
            || selected_occurrence_ids.len() != selected_paths.len()
            || selected_paths.iter().any(|path| !path.is_root())
        {
            return None;
        }
        let snapshot = self.document.current();
        let hidden_occurrence_ids = snapshot
            .occurrences()
            .filter(|occurrence| {
                occurrence.visible() && !selected_occurrence_ids.contains(&occurrence.id())
            })
            .map(|occurrence| occurrence.id())
            .collect::<BTreeSet<_>>();
        let occurrence_count = hidden_occurrence_ids.len();
        let commands = hidden_occurrence_ids
            .iter()
            .copied()
            .map(|id| CanonicalCommand::SetOccurrenceVisibility { id, visible: false })
            .collect::<Vec<_>>();
        (occurrence_count > 0).then_some(HideOthersSourcePlan {
            source_revision: snapshot.revision_id(),
            source_digest: snapshot.canonical_digest(),
            selected_occurrence_ids,
            edit_context: self.selection.edit_context.clone(),
            hidden_occurrence_ids,
            occurrence_count,
            commands,
        })
    }

    pub(crate) fn apply_hide_others_source_plan(&mut self, plan: HideOthersSourcePlan) -> bool {
        if plan.occurrence_count != plan.hidden_occurrence_ids.len()
            || plan.occurrence_count != plan.commands.len()
            || self.hide_others_source_plan().as_ref() != Some(&plan)
            || self
                .apply_batch_with_work_recovery(&CommandBatch::new(plan.commands))
                .is_err()
        {
            return false;
        }
        self.digest = self.catalog.format(
            "digest-hidden-others",
            &BTreeMap::from([("count", plan.occurrence_count.to_string())]),
        );
        true
    }

    /// Hide every visible unselected root occurrence as one canonical undo step.
    pub fn hide_others(&mut self) -> bool {
        let Some(plan) = self.hide_others_source_plan() else {
            return false;
        };
        self.apply_hide_others_source_plan(plan)
    }

    pub(crate) fn unhide_all_source_plan(&self) -> Option<UnhideAllSourcePlan> {
        self.component_is_closed().then_some(())?;
        let snapshot = self.document.current();
        let hidden_occurrence_ids = snapshot
            .occurrences()
            .filter(|occurrence| !occurrence.visible())
            .map(|occurrence| occurrence.id())
            .collect::<BTreeSet<_>>();
        let occurrence_count = hidden_occurrence_ids.len();
        let commands = hidden_occurrence_ids
            .iter()
            .copied()
            .map(|id| CanonicalCommand::SetOccurrenceVisibility { id, visible: true })
            .collect::<Vec<_>>();
        (occurrence_count > 0).then_some(UnhideAllSourcePlan {
            source_revision: snapshot.revision_id(),
            source_digest: snapshot.canonical_digest(),
            edit_context: self.selection.edit_context.clone(),
            hidden_occurrence_ids,
            occurrence_count,
            commands,
        })
    }

    pub(crate) fn apply_unhide_all_source_plan(&mut self, plan: UnhideAllSourcePlan) -> bool {
        if plan.occurrence_count != plan.hidden_occurrence_ids.len()
            || plan.occurrence_count != plan.commands.len()
            || self.unhide_all_source_plan().as_ref() != Some(&plan)
            || self
                .apply_batch_with_work_recovery(&CommandBatch::new(plan.commands))
                .is_err()
        {
            return false;
        }
        self.digest = self.catalog.format(
            "digest-unhidden-all",
            &BTreeMap::from([("count", plan.occurrence_count.to_string())]),
        );
        true
    }

    /// Restore every hidden root occurrence as one canonical undo step.
    pub fn unhide_all(&mut self) -> bool {
        let Some(plan) = self.unhide_all_source_plan() else {
            return false;
        };
        self.apply_unhide_all_source_plan(plan)
    }

    #[must_use]
    pub const fn outliner_visible(&self) -> bool {
        self.window.panes.outliner_visible
    }

    /// How many occurrences of the active document are hidden.
    #[must_use]
    pub fn hidden_occurrence_count(&self) -> usize {
        self.document
            .current()
            .scene_query()
            .iter()
            .filter(|item| !item.visible)
            .count()
    }

    pub(crate) fn apply_make_unique_source_plan(&mut self, plan: MakeUniqueSourcePlan) -> bool {
        if plan.source_revision != self.document_revision()
            || plan.visible_peer_count != plan.visible_peer_ids.len()
            || self.make_unique_source_plan().as_ref() != Some(&plan)
        {
            return false;
        }
        let MakeUniqueSourcePlan {
            occurrence_id,
            command,
            ..
        } = plan;
        if self
            .apply_batch_with_work_recovery(&CommandBatch::new(vec![
                CanonicalCommand::CloneDefinitionAndRepoint(command),
            ]))
            .is_err()
        {
            return false;
        }
        self.selection.select_occurrence(occurrence_id, false);
        self.digest = self.catalog.text("digest-made-unique");
        true
    }

    pub fn make_unique(&mut self) -> bool {
        let Some(plan) = self.make_unique_source_plan() else {
            return false;
        };
        self.apply_make_unique_source_plan(plan)
    }

    pub fn exact_reference_for_occurrence(
        &self,
        instance_path: &InstancePath,
        role: ExactFaceRole,
    ) -> Option<AssemblySelectionTarget> {
        let snapshot = self.document.current();
        let occurrence = snapshot
            .scene_query()
            .into_iter()
            .find(|occurrence| &occurrence.instance_path == instance_path)?;
        let package = self
            .exact
            .results
            .get_render(&snapshot, occurrence.definition_id)?;
        Some(AssemblySelectionTarget {
            instance_path: instance_path.clone(),
            body: package.reference(role)?.clone(),
        })
    }

    pub(crate) fn select_solid_tool_occurrence(
        &mut self,
        selection: Option<SelectionId>,
        keep_tool: bool,
    ) {
        let Some(selection) = selection else {
            self.digest = self.catalog.text("digest-solid-tool-invalid");
            return;
        };
        if self.solid_tool_candidate(&selection).is_none() {
            self.digest = self.catalog.text("digest-solid-tool-invalid");
            return;
        }
        if self.solid_tools.target.is_none() {
            self.solid_tools.target = Some(selection.clone());
            self.selection.select_exact(selection, false);
            self.status_key = if self.active_solid_tool_operation() == Some(BooleanOperation::Split)
            {
                "status-solid-split-tool"
            } else {
                "status-solid-tool-tool"
            };
            self.digest = self.catalog.text(
                if self.active_solid_tool_operation() == Some(BooleanOperation::Split) {
                    "digest-solid-split-target-selected"
                } else {
                    "digest-solid-tool-target-selected"
                },
            );
            return;
        }
        self.prepare_solid_tool_preview(selection, keep_tool);
    }

    pub(crate) fn canonical_occurrence_preview_is_current(
        &self,
        preview: &OccurrenceOperationPreview,
    ) -> bool {
        match preview.canonical_plan.as_ref() {
            None => true,
            Some(
                OccurrenceCanonicalPreviewPlan::Alignment(plan)
                | OccurrenceCanonicalPreviewPlan::Distribution(plan),
            ) => self.arrange_preview_plan_is_current(plan),
            // Its commands are the bridge's, and its boxes are drawn from this very plan.
            Some(OccurrenceCanonicalPreviewPlan::Pattern(plan)) => {
                self.pattern_source_is_current(&plan.source)
            }
        }
    }

    #[must_use]
    pub fn has_occurrence_operation_preview(&self) -> bool {
        self.tool_preview
            .get::<OccurrenceOperationPreview>()
            .is_some_and(|preview| {
                let authority_count = [
                    preview.canonical_plan.is_some(),
                    preview.solid_tool_plan.is_some(),
                ]
                .into_iter()
                .filter(|present| *present)
                .count();
                authority_count == 1
                    && self.canonical_occurrence_preview_is_current(preview)
                    && preview.source_revision == self.document.current().revision_id()
                    && preview.command_digest == preview.batch.digest()
                    && preview.solid_tool_plan.as_ref().is_none_or(|plan| {
                        self.solid_tool_preview_plan(&plan.source).as_ref() == Some(plan)
                            && preview.batch == CommandBatch::new(vec![plan.command.clone()])
                            && preview.boxes
                                == BTreeMap::from([(
                                    plan.source.target_selection.instance_path.clone(),
                                    plan.preview_box.clone(),
                                )])
                            && preview.hidden_occurrences == plan.hidden_occurrences
                            && preview.selection_after.as_ref() == Some(&plan.selection_after)
                            && preview.committed_digest_key == plan.committed_digest_key
                    })
            })
    }

    #[must_use]
    pub fn occurrence_operation_preview_geometry(
        &self,
        occurrence_id: OccurrenceId,
    ) -> Option<(Vec3, Vec3)> {
        self.tool_preview
            .get::<OccurrenceOperationPreview>()?
            .boxes
            .get(&InstancePath::root(occurrence_id))
            .map(|item| (item.origin_mm, item.size_mm))
            .or_else(|| self.arranged_geometry(occurrence_id))
    }

    pub fn confirm_occurrence_operation_preview(&mut self) -> bool {
        if !self.has_occurrence_operation_preview() {
            self.tool_preview.close::<OccurrenceOperationPreview>();
            self.status_key = "error-preview-stale";
            return false;
        }
        if let Some(arranged) = self.confirm_arrange_preview() {
            return arranged;
        }
        let operation = self
            .tool_preview
            .get::<OccurrenceOperationPreview>()
            .and_then(|preview| preview.canonical_plan.as_ref())
            .and_then(OccurrenceCanonicalPreviewPlan::window_operation);
        if operation.is_some() && self.live.edits.is_running() {
            return false;
        }
        let Some(preview) = self.tool_preview.remove::<OccurrenceOperationPreview>() else {
            return false;
        };
        // A pattern is published by the bridge, as the MCP edit of the same
        // operation; its preview holds no commands of its own.
        if let Some(operation) = operation {
            self.solid_tools.target = None;
            self.queue_window_edit(operation, preview.committed_digest_key, None);
            return true;
        }
        if self.apply_batch_with_work_recovery(&preview.batch).is_err() {
            self.status_key = "error-preview-stale";
            return false;
        }
        if let Some(selection) = preview.selection_after {
            self.selection.select_exact(selection, false);
        }
        self.solid_tools.target = None;
        self.status_key = "status-ready";
        self.digest = self.catalog.text(preview.committed_digest_key);
        true
    }

    /// The definition a push/pull preview is reshaping.
    pub(crate) fn push_pull_preview_definition(&self) -> Option<DefinitionId> {
        self.tool_preview
            .get::<EphemeralBoxPreview>()
            .map(|preview| preview.plan.source.target.definition_id)
    }

    /// The bounds of `definition_id` in its own space, taken from whatever
    /// geometry the viewport actually paints for it.
    ///
    /// An imported exact body carries no canonical box, so a Rotate pivot read
    /// from the box proxies alone would silently miss every STEP part.
    pub(crate) fn definition_local_bounds(
        &self,
        snapshot: &Snapshot,
        definition_id: DefinitionId,
        local_box: Option<ProjectedBox>,
        use_exact_bounds: bool,
    ) -> Option<[Vec3; 2]> {
        Self::definition_bounds(
            snapshot,
            use_exact_bounds
                .then(|| self.exact_results_for_snapshot(snapshot))
                .flatten(),
            definition_id,
            local_box,
        )
    }

    pub(super) fn definition_bounds(
        snapshot: &Snapshot,
        results: Option<&ExactResultRegistry>,
        definition_id: DefinitionId,
        local_box: Option<ProjectedBox>,
    ) -> Option<[Vec3; 2]> {
        if let Some(package) =
            results.and_then(|results| results.get_render(snapshot, definition_id))
        {
            let [minimum, maximum] = package.bounds_mm();
            return Some([
                Vec3::new(minimum[0], minimum[1], minimum[2]),
                Vec3::new(maximum[0], maximum[1], maximum[2]),
            ]);
        }
        if let Some(definition) = snapshot.definition(definition_id) {
            if let [feature_id] = definition.feature_ids()
                && let Some(feature) = snapshot.feature(*feature_id)
                && let FeatureKind::ImportedExactBody(spec) = feature.kind()
            {
                return Some([
                    Vec3::new(
                        spec.bounds_mm[0][0],
                        spec.bounds_mm[0][1],
                        spec.bounds_mm[0][2],
                    ),
                    Vec3::new(
                        spec.bounds_mm[1][0],
                        spec.bounds_mm[1][1],
                        spec.bounds_mm[1][2],
                    ),
                ]);
            }
            if let Some([minimum, maximum]) =
                definition
                    .feature_ids()
                    .iter()
                    .rev()
                    .find_map(|feature_id| {
                        snapshot
                            .exact_brep_graph(definition_id, *feature_id)?
                            .producer_bounds_mm()
                            .ok()?
                    })
            {
                return Some([
                    Vec3::new(minimum[0], minimum[1], minimum[2]),
                    Vec3::new(maximum[0], maximum[1], maximum[2]),
                ]);
            }
            for feature_id in definition.feature_ids() {
                if let Some(feature) = snapshot.feature(*feature_id)
                    && let FeatureKind::MeshBody(mesh) = feature.kind()
                {
                    return bounds_of(
                        mesh.vertices_mm
                            .iter()
                            .map(|vertex| Vec3::new(vertex[0], vertex[1], vertex[2])),
                    );
                }
            }
            if let Some((_, vertices, _)) = canonical_sketch_profile_mesh(snapshot, definition_id) {
                return bounds_of(
                    vertices
                        .into_iter()
                        .map(|vertex| Vec3::new(vertex[0], vertex[1], vertex[2])),
                );
            }
        }
        local_box.map(|item| [item.origin_mm, item.origin_mm + item.size_mm])
    }

    /// The bounds of a part, or of a component as the box around its visible parts: it has
    /// no shape of its own, so [`Self::definition_bounds`] has none for it.
    fn object_bounds(
        snapshot: &Snapshot,
        results: Option<&ExactResultRegistry>,
        definition_id: DefinitionId,
        local_box: Option<ProjectedBox>,
    ) -> Option<[Vec3; 2]> {
        if let Some(own) = Self::definition_bounds(snapshot, results, definition_id, local_box) {
            return Some(own);
        }
        let definition = snapshot.definition(definition_id)?;
        let mut corners = Vec::new();
        for local_id in definition.local_occurrence_ids() {
            let part = snapshot.local_occurrence(LocalOccurrenceKey {
                definition_id: definition.id(),
                local_id: *local_id,
            })?;
            let bounds = Self::object_bounds(snapshot, results, part.definition_id(), None);
            let (true, Some([minimum, maximum])) = (part.visible(), bounds) else {
                continue;
            };
            let mut placement = part.transform();
            let mut group = part.parent();
            while let Some(local_id) = group {
                let key = LocalGroupKey {
                    definition_id: definition.id(),
                    local_id,
                };
                let around = snapshot.local_group(key)?;
                placement = around.transform().compose(placement);
                group = around.parent();
            }
            let size = maximum - minimum;
            corners.extend(
                box_corners(size.x, size.y, size.z)
                    .map(|corner| transform_model_point(placement, corner + minimum)),
            );
        }
        bounds_of(corners.into_iter())
    }

    pub(crate) fn show_occurrence_rename_window(&mut self, context: &egui::Context) {
        let Some(pending) = self.modal.get::<PendingOccurrenceRename>().cloned() else {
            return;
        };
        let mut name = pending.name.clone();
        let mut open = true;
        let mut rename = false;
        let mut cancel = false;
        egui::Window::new(self.catalog.text("dialog-rename-occurrence-title"))
            .id(egui::Id::new("rename-occurrence"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(context, |ui| {
                let input_label = self.catalog.text("dialog-rename-occurrence-name");
                ui.label(&input_label);
                let input = ui.add(egui::TextEdit::singleline(&mut name));
                input.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, &input_label)
                });
                ui.separator();
                ui.horizontal(|ui| {
                    let mut candidate = pending.clone();
                    candidate.name = name.clone();
                    rename = ui
                        .add_enabled(
                            self.occurrence_rename_plan(&candidate).is_some(),
                            egui::Button::new(
                                self.catalog.text("dialog-rename-occurrence-confirm"),
                            ),
                        )
                        .clicked();
                    cancel = ui
                        .button(self.catalog.text("dialog-rename-occurrence-cancel"))
                        .clicked();
                });
            });
        if let Some(pending) = self.modal.get_mut::<PendingOccurrenceRename>() {
            pending.name = name;
        }
        if cancel || !open {
            self.modal.close::<PendingOccurrenceRename>();
            self.digest = self.catalog.text("digest-cancelled");
        } else if rename {
            self.confirm_occurrence_rename();
        }
    }

    pub(crate) fn show_definition_rename_window(&mut self, context: &egui::Context) {
        let Some(pending) = self.modal.get::<PendingDefinitionRename>().cloned() else {
            return;
        };
        let mut name = pending.name.clone();
        let mut open = true;
        let mut rename = false;
        let mut cancel = false;
        egui::Window::new(self.catalog.text("dialog-rename-definition-title"))
            .id(egui::Id::new("rename-definition"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(context, |ui| {
                let input_label = self.catalog.text("dialog-rename-definition-name");
                ui.label(&input_label);
                let input = ui.add(egui::TextEdit::singleline(&mut name));
                input.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, &input_label)
                });
                ui.separator();
                ui.horizontal(|ui| {
                    let mut candidate = pending.clone();
                    candidate.name = name.clone();
                    rename = ui
                        .add_enabled(
                            self.definition_rename_plan(&candidate).is_some(),
                            egui::Button::new(
                                self.catalog.text("dialog-rename-definition-confirm"),
                            ),
                        )
                        .clicked();
                    cancel = ui
                        .button(self.catalog.text("dialog-rename-definition-cancel"))
                        .clicked();
                });
            });
        if let Some(pending) = self.modal.get_mut::<PendingDefinitionRename>() {
            pending.name = name;
        }
        if cancel || !open {
            self.modal.close::<PendingDefinitionRename>();
            self.digest = self.catalog.text("digest-cancelled");
        } else if rename {
            self.confirm_definition_rename();
        }
    }

    pub(crate) fn show_component_replacement_window(&mut self, context: &egui::Context) {
        let Some(pending) = self.modal.get::<PendingComponentReplacement>().cloned() else {
            return;
        };
        let mut definition_id = pending.target_definition_id;
        let options = pending
            .source
            .candidate_definitions
            .iter()
            .map(|(id, name)| (*id, name.clone()))
            .collect::<Vec<_>>();
        let mut open = true;
        let mut replace = false;
        let mut cancel = false;
        egui::Window::new(self.catalog.text("dialog-replace-component-title"))
            .id(egui::Id::new("replace-component"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(context, |ui| {
                ui.label(self.catalog.text("dialog-replace-component-definition"));
                for (candidate, name) in &options {
                    ui.selectable_value(&mut definition_id, *candidate, name);
                }
                ui.separator();
                ui.horizontal(|ui| {
                    let mut candidate = pending.clone();
                    candidate.target_definition_id = definition_id;
                    replace = ui
                        .add_enabled(
                            self.component_replacement_plan(&candidate).is_some(),
                            egui::Button::new(
                                self.catalog.text("dialog-replace-component-confirm"),
                            ),
                        )
                        .clicked();
                    cancel = ui
                        .button(self.catalog.text("dialog-replace-component-cancel"))
                        .clicked();
                });
            });
        if let Some(pending) = self.modal.get_mut::<PendingComponentReplacement>() {
            pending.target_definition_id = definition_id;
        }
        if cancel || !open {
            self.modal.close::<PendingComponentReplacement>();
            self.digest = self.catalog.text("digest-cancelled");
        } else if replace {
            self.confirm_component_replacement();
        }
    }
}

/// `local` in `parent` moved by `delta` along the world axes, however the group is turned.
pub(crate) fn translated_in_parent_space(
    snapshot: &Snapshot,
    parent: Option<GroupId>,
    local: Transform,
    delta: Vec3,
) -> Option<Transform> {
    moved_in_parent_space(snapshot, parent, local, delta).ok()
}
