use super::*;
use crate::annotation::Annotation;
use crate::annotation::anchor::DimensionAnchors;

pub(super) fn rename_local_occurrence(
    product: &mut ProductModel,
    key: LocalOccurrenceKey,
    name: &str,
) -> Result<(), CanonicalError> {
    ensure_name(name)?;
    local_occurrence_mut(product, key)?.name = name.to_owned();
    Ok(())
}

pub(super) fn rename_occurrence(
    product: &mut ProductModel,
    id: OccurrenceId,
    name: &str,
) -> Result<(), CanonicalError> {
    ensure_name(name)?;
    let occurrence = product
        .occurrences
        .get_mut(&id)
        .ok_or(CanonicalError::OccurrenceNotFound(id))?;
    Arc::make_mut(occurrence).name = name.to_owned();
    Ok(())
}

pub(super) fn local_occurrence_mut(
    product: &mut ProductModel,
    key: LocalOccurrenceKey,
) -> Result<&mut LocalOccurrence, CanonicalError> {
    product
        .local_occurrences
        .get_mut(&key)
        .map(Arc::make_mut)
        .ok_or(CanonicalError::LocalOccurrenceNotFound(key))
}

pub(super) fn create_local_occurrence(
    product: &mut ProductModel,
    occurrence: LocalOccurrence,
) -> Result<(), CanonicalError> {
    let key = occurrence.key;
    ensure_name(&occurrence.name)?;
    validate_transform(occurrence.transform)?;
    let owner = product
        .definitions
        .get_mut(&key.definition_id)
        .ok_or(CanonicalError::DefinitionNotFound(key.definition_id))?;
    if owner.local_occurrence_ids.contains(&key.local_id)
        || owner
            .local_group_ids
            .iter()
            .any(|id| id.0 == key.local_id.0)
    {
        return Err(CanonicalError::LocalOccurrenceAlreadyExists(key));
    }
    Arc::make_mut(owner).local_occurrence_ids.push(key.local_id);
    product.local_occurrences.insert(key, Arc::new(occurrence));
    Ok(())
}

pub(super) fn delete_local_occurrence(
    product: &mut ProductModel,
    key: LocalOccurrenceKey,
) -> Result<(), CanonicalError> {
    part_references::release_dimensions(product, |product, path| {
        part_references::path_visits(product, path, key)
    });
    product
        .local_occurrences
        .remove(&key)
        .ok_or(CanonicalError::LocalOccurrenceNotFound(key))?;
    let owner = product
        .definitions
        .get_mut(&key.definition_id)
        .ok_or(CanonicalError::DefinitionNotFound(key.definition_id))?;
    Arc::make_mut(owner)
        .local_occurrence_ids
        .retain(|id| *id != key.local_id);
    Ok(())
}

pub(super) fn local_group_mut(
    product: &mut ProductModel,
    key: LocalGroupKey,
) -> Result<&mut LocalGroup, CanonicalError> {
    product
        .local_groups
        .get_mut(&key)
        .map(Arc::make_mut)
        .ok_or(CanonicalError::LocalGroupNotFound(key))
}

pub(super) fn create_local_group(
    product: &mut ProductModel,
    group: LocalGroup,
) -> Result<(), CanonicalError> {
    let key = group.key;
    ensure_name(&group.name)?;
    validate_transform(group.transform)?;
    let owner = product
        .definitions
        .get_mut(&key.definition_id)
        .ok_or(CanonicalError::DefinitionNotFound(key.definition_id))?;
    if owner.local_group_ids.contains(&key.local_id)
        || owner
            .local_occurrence_ids
            .iter()
            .any(|id| id.0 == key.local_id.0)
    {
        return Err(CanonicalError::LocalGroupAlreadyExists(key));
    }
    Arc::make_mut(owner).local_group_ids.push(key.local_id);
    product.local_groups.insert(key, Arc::new(group));
    Ok(())
}

pub(super) fn delete_local_group(
    product: &mut ProductModel,
    key: LocalGroupKey,
) -> Result<(), CanonicalError> {
    product
        .local_groups
        .remove(&key)
        .ok_or(CanonicalError::LocalGroupNotFound(key))?;
    let owner = product
        .definitions
        .get_mut(&key.definition_id)
        .ok_or(CanonicalError::DefinitionNotFound(key.definition_id))?;
    Arc::make_mut(owner)
        .local_group_ids
        .retain(|id| *id != key.local_id);
    Ok(())
}

pub(super) fn delete_group(product: &mut ProductModel, id: GroupId) -> Result<(), CanonicalError> {
    if product
        .occurrences
        .values()
        .any(|occurrence| occurrence.parent == Some(id))
        || product
            .groups
            .values()
            .any(|group| group.parent == Some(id))
    {
        return Err(CanonicalError::GroupNotEmpty(id));
    }
    product
        .groups
        .remove(&id)
        .ok_or(CanonicalError::GroupNotFound(id))?;
    Ok(())
}

pub(super) fn create_occurrence(
    product: &mut ProductModel,
    occurrence: Occurrence,
) -> Result<(), CanonicalError> {
    ensure_product_id(occurrence.id.0)?;
    ensure_name(&occurrence.name)?;
    validate_transform(occurrence.transform)?;
    if product.occurrences.contains_key(&occurrence.id) {
        return Err(CanonicalError::OccurrenceAlreadyExists(occurrence.id));
    }
    if let Some(tag) = occurrence
        .tags
        .iter()
        .find(|tag| !product.tags.contains_key(tag))
    {
        return Err(CanonicalError::TagNotFound(*tag));
    }
    product
        .occurrences
        .insert(occurrence.id, Arc::new(occurrence));
    Ok(())
}

pub(super) fn delete_occurrence(
    product: &mut ProductModel,
    id: OccurrenceId,
) -> Result<(), CanonicalError> {
    if product
        .collections
        .values()
        .any(|collection| collection.occurrence_ids.contains(&id))
    {
        return Err(CanonicalError::OccurrenceInCollection(id));
    }
    if product.assembly_mates.values().any(|mate| {
        mate.endpoint_a().occurrence_id() == id || mate.endpoint_b().occurrence_id() == id
    }) {
        return Err(CanonicalError::OccurrenceInAssemblyMate(id));
    }
    if product
        .assembly_joints
        .values()
        .any(|joint| joint.parent_occurrence_id() == id || joint.child_occurrence_id() == id)
    {
        return Err(CanonicalError::OccurrenceInAssemblyJoint(id));
    }
    if product.pin_joints.values().any(|joint| {
        joint.first.instance_path.root_occurrence() == id
            || joint.second.instance_path.root_occurrence() == id
    }) {
        return Err(CanonicalError::OccurrenceInPinJoint(id));
    }
    part_references::release_dimensions(product, |_, path| path.root_occurrence() == id);
    product
        .occurrences
        .remove(&id)
        .ok_or(CanonicalError::OccurrenceNotFound(id))?;
    product.grounded_occurrences.remove(&id);
    product
        .instance_transform_overrides
        .retain(|path, _| path.root_occurrence() != id);
    product
        .classification_assignments
        .retain(|(occurrence_id, _), _| *occurrence_id != id);
    Ok(())
}

pub(super) fn next_id(ids: impl Iterator<Item = u64>) -> Result<u64, CanonicalError> {
    ids.max()
        .unwrap_or(0)
        .checked_add(1)
        .ok_or(CanonicalError::IdExhausted)
}

pub(super) fn group_is_descendant(product: &ProductModel, root: GroupId, target: GroupId) -> bool {
    let mut cursor = Some(target);
    let mut visited = BTreeSet::new();
    while let Some(candidate) = cursor {
        if !visited.insert(candidate) {
            return false;
        }
        if candidate == root {
            return true;
        }
        cursor = product
            .groups
            .get(&candidate)
            .and_then(|group| group.parent);
    }
    false
}

pub(super) fn descendant_groups(
    product: &ProductModel,
    root: GroupId,
) -> Result<Vec<GroupId>, CanonicalError> {
    if !product.groups.contains_key(&root) {
        return Err(CanonicalError::GroupNotFound(root));
    }
    Ok(product
        .groups
        .keys()
        .cloned()
        .filter(|id| group_is_descendant(product, root, *id))
        .collect())
}

pub(super) fn world_group_lineage(
    product: &ProductModel,
    target: GroupId,
) -> Result<Vec<GroupId>, CanonicalError> {
    let mut lineage = Vec::new();
    let mut cursor = Some(target);
    let mut visited = BTreeSet::new();
    while let Some(id) = cursor {
        if !visited.insert(id) {
            return Err(CanonicalError::GroupCycle(id));
        }
        let group = product
            .groups
            .get(&id)
            .ok_or(CanonicalError::GroupNotFound(id))?;
        lineage.push(id);
        cursor = group.parent;
    }
    lineage.reverse();
    Ok(lineage)
}

pub(super) fn group_lineage(
    product: &ProductModel,
    root: GroupId,
    target: GroupId,
) -> Result<Vec<GroupId>, CanonicalError> {
    let mut lineage = Vec::new();
    let mut cursor = Some(target);
    let mut visited = BTreeSet::new();
    while let Some(id) = cursor {
        if !visited.insert(id) {
            return Err(CanonicalError::GroupCycle(id));
        }
        lineage.push(id);
        if id == root {
            lineage.reverse();
            return Ok(lineage);
        }
        cursor = product.groups.get(&id).and_then(|group| group.parent);
    }
    Err(CanonicalError::InvalidLocalGraph)
}

/// Where a part or a kept group of a converted group goes inside the component.
#[derive(Clone, Copy)]
struct LocalPlace {
    parent: Option<LocalGroupId>,
    transform: Transform,
}

/// How the content of a converted group is laid out in its component.
///
/// Parts keep their number. Hand-made groups and parts are numbered apart, while the local
/// groups and parts of a definition share one row of numbers, so a group whose number a part
/// has gets a new one. A logical subgroup, which only gathers parts to be found, has no
/// counterpart in a definition: its members go to the group around it, where they stood.
struct ConversionLayout {
    kept: BTreeMap<GroupId, (LocalGroupId, LocalPlace)>,
    dissolved: BTreeSet<GroupId>,
    parts: BTreeMap<OccurrenceId, LocalPlace>,
}

impl ConversionLayout {
    fn new(product: &ProductModel, root: GroupId) -> Result<Self, CanonicalError> {
        let groups = descendant_groups(product, root)?
            .into_iter()
            .collect::<BTreeSet<_>>();
        let members = product
            .occurrences
            .values()
            .filter_map(|part| Some((part, part.parent.filter(|id| groups.contains(id))?)))
            .collect::<Vec<_>>();
        let taken = members
            .iter()
            .map(|(part, _)| part.id.0)
            .collect::<BTreeSet<_>>();
        let mut fresh = groups
            .iter()
            .map(|id| id.0)
            .chain(taken.iter().copied())
            .max()
            .unwrap_or(0);
        let mut local_ids = BTreeMap::new();
        let mut dissolved = BTreeSet::new();
        for id in groups.iter().filter(|id| **id != root) {
            if product.groups[id].logical {
                dissolved.insert(*id);
            } else if taken.contains(&id.0) {
                fresh = fresh.checked_add(1).ok_or(CanonicalError::IdExhausted)?;
                local_ids.insert(*id, LocalGroupId(fresh));
            } else {
                local_ids.insert(*id, LocalGroupId(id.0));
            }
        }
        // The nearest kept group around `parent` and the way from it down to `parent`.
        let place = |parent: GroupId, own: Transform| -> Result<LocalPlace, CanonicalError> {
            let mut place = LocalPlace {
                parent: None,
                transform: Transform::identity(),
            };
            for id in group_lineage(product, root, parent)?.iter().skip(1) {
                place = match local_ids.get(id) {
                    Some(local_id) => LocalPlace {
                        parent: Some(*local_id),
                        transform: Transform::identity(),
                    },
                    None => LocalPlace {
                        transform: place.transform.compose(product.groups[id].transform),
                        ..place
                    },
                };
            }
            // Not composed with an identity, which would rewrite the numbers of a part
            // that stays in its group.
            if place.transform != Transform::identity() {
                place.transform = place.transform.compose(own);
            } else {
                place.transform = own;
            }
            Ok(place)
        };
        let mut kept = BTreeMap::new();
        for (id, local_id) in &local_ids {
            let group = &product.groups[id];
            let parent = group.parent.ok_or(CanonicalError::InvalidLocalGraph)?;
            kept.insert(*id, (*local_id, place(parent, group.transform)?));
        }
        let mut parts = BTreeMap::new();
        for (part, parent) in members {
            parts.insert(part.id, place(parent, part.transform)?);
        }
        Ok(Self {
            kept,
            dissolved,
            parts,
        })
    }

    /// The steps from the component to the local group `parent`.
    fn steps_to(&self, parent: Option<LocalGroupId>) -> Vec<InstancePathStep> {
        let mut steps = Vec::new();
        let mut cursor = parent;
        while let Some(id) = cursor {
            steps.push(InstancePathStep::Group(id));
            cursor = self
                .kept
                .values()
                .find(|(local_id, _)| *local_id == id)
                .and_then(|(_, place)| place.parent);
        }
        steps.reverse();
        steps
    }

    /// Where the part `path` names is once its root is a part of the component `id`; `path`
    /// itself when it does not go into it.
    fn moved(&self, mut path: InstancePath, id: OccurrenceId) -> InstancePath {
        let part = path.root_occurrence();
        let Some(place) = self.parts.get(&part) else {
            return path;
        };
        let mut moved = InstancePath::root(id);
        moved.steps = self.steps_to(place.parent);
        (moved.steps).push(InstancePathStep::Occurrence(LocalOccurrenceId(part.0)));
        moved.steps.append(&mut path.steps);
        moved
    }

    fn resolution(&self, id: WorldEntityId, plan: &ConvertGroupPlan) -> MappingResolution {
        let definition_id = plan.new_definition_id;
        let resolved = |new_id, place: Option<&LocalPlace>, own: Option<InstancePathStep>| {
            let mut new_path = InstancePath::root(plan.new_occurrence_id);
            new_path.steps = self.steps_to(place.and_then(|place| place.parent));
            new_path.steps.extend(own);
            MappingResolution::Resolved { new_id, new_path }
        };
        match id {
            WorldEntityId::Group(id) if id == plan.group_id => resolved(
                ConvertedEntityId::ComponentOccurrence(plan.new_occurrence_id),
                None,
                None,
            ),
            WorldEntityId::Group(id) if self.dissolved.contains(&id) => {
                MappingResolution::Unresolved {
                    reason: UnresolvedMappingReason::LogicalGroupDissolved,
                }
            }
            WorldEntityId::Group(id) => self
                .kept
                .get(&id)
                .map(|(local_id, place)| {
                    resolved(
                        ConvertedEntityId::LocalGroup(LocalGroupKey {
                            definition_id,
                            local_id: *local_id,
                        }),
                        Some(place),
                        Some(InstancePathStep::Group(*local_id)),
                    )
                })
                .unwrap_or(NOT_CONVERTED),
            WorldEntityId::Occurrence(id) => self
                .parts
                .get(&id)
                .map(|place| {
                    let local_id = LocalOccurrenceId(id.0);
                    resolved(
                        ConvertedEntityId::LocalOccurrence(LocalOccurrenceKey {
                            definition_id,
                            local_id,
                        }),
                        Some(place),
                        Some(InstancePathStep::Occurrence(local_id)),
                    )
                })
                .unwrap_or(NOT_CONVERTED),
        }
    }
}

const NOT_CONVERTED: MappingResolution = MappingResolution::Unresolved {
    reason: UnresolvedMappingReason::NotInConvertedGroup,
};

pub(super) fn conversion_mappings(
    product: &ProductModel,
    plan: &ConvertGroupPlan,
) -> Result<Vec<ConversionMapping>, CanonicalError> {
    let layout = ConversionLayout::new(product, plan.group_id)?;
    let mapping = |old_id, groups, occurrence| ConversionMapping {
        old_id,
        old_path: WorldEntityPath { groups, occurrence },
        resolution: layout.resolution(old_id, plan),
    };
    let mut mappings = Vec::new();
    for id in product.groups.keys().copied() {
        let groups = world_group_lineage(product, id)?;
        mappings.push(mapping(WorldEntityId::Group(id), groups, None));
    }
    for occurrence in product.occurrences.values() {
        let groups = occurrence.parent.map_or_else(
            || Ok(Vec::new()),
            |parent| world_group_lineage(product, parent),
        )?;
        let id = WorldEntityId::Occurrence(occurrence.id);
        mappings.push(mapping(id, groups, Some(occurrence.id)));
    }
    mappings.sort_by(|left, right| left.old_path.cmp(&right.old_path));
    Ok(mappings)
}

impl Snapshot {
    /// Refuses parts that cannot go into one component without losing what the document says
    /// about them (a joint, a collection, a production code, …), and names the first one and
    /// what holds it. `ConvertGroupToComponent` refuses the parts of its group the same way.
    pub fn check_component_parts(
        &self,
        parts: &BTreeSet<OccurrenceId>,
    ) -> Result<(), CanonicalError> {
        check_parts(&self.product, parts).map(|_grounded| ())
    }
}

/// Whether the component stands on the ground, as all of its `parts` did.
fn check_parts(
    product: &ProductModel,
    parts: &BTreeSet<OccurrenceId>,
) -> Result<bool, CanonicalError> {
    let grounded = |id: &OccurrenceId| {
        product.grounded_occurrences.contains(id)
            || product
                .grounded_instances
                .contains(&InstancePath::root(*id))
    };
    let all_grounded = !parts.is_empty() && parts.iter().all(grounded);
    let held =
        part_references::held_parts(product, &|path| parts.contains(&path.root_occurrence()))
            .into_iter()
            .find(|held| {
                !(all_grounded && held.path.is_root() && held.holder == PartHolder::Grounding)
            })
            .or_else(|| {
                let id = parts.iter().find(|id| !all_grounded && grounded(id))?;
                let path = InstancePath::root(*id);
                Some(HeldPart::new(product, path, PartHolder::Grounding))
            })
            .or_else(|| part_with_own_category(product, parts));
    held.map_or(Ok(all_grounded), |held| Err(CanonicalError::PartHeld(held)))
}

/// The first of `parts` with a category the others do not all have: a component has one
/// category in each classification, so this one would be lost.
fn part_with_own_category(
    product: &ProductModel,
    parts: &BTreeSet<OccurrenceId>,
) -> Option<HeldPart> {
    product
        .classification_dimensions
        .iter()
        .find_map(|(dimension_id, dimension)| {
            let category = |part: &OccurrenceId| {
                let assignments = &product.classification_assignments;
                assignments.get(&(*part, *dimension_id)).copied()
            };
            let (part, own) = parts
                .iter()
                .find_map(|part| Some((*part, category(part)?)))?;
            if parts.iter().all(|part| category(part) == Some(own)) {
                return None;
            }
            let category = dimension.category(own).map_or("", |item| item.name());
            let name = format!("{}: {category}", dimension.name());
            let holder = PartHolder::Category(name);
            Some(HeldPart::new(product, InstancePath::root(part), holder))
        })
}

pub(super) fn convert_group_to_component_model(
    product: &mut ProductModel,
    plan: &ConvertGroupPlan,
) -> Result<(), CanonicalError> {
    ensure_name(&plan.component_name)?;
    let definition_id = plan.new_definition_id;
    if product.definitions.contains_key(&definition_id) {
        return Err(CanonicalError::DefinitionAlreadyExists(definition_id));
    }
    if product.occurrences.contains_key(&plan.new_occurrence_id) {
        return Err(CanonicalError::OccurrenceAlreadyExists(
            plan.new_occurrence_id,
        ));
    }
    let layout = ConversionLayout::new(product, plan.group_id)?;
    let grounded = check_parts(product, &layout.parts.keys().copied().collect())?;
    // All parts have the same, or `check_parts` refused them.
    let inherited_classifications = (layout.parts.keys().next())
        .into_iter()
        .flat_map(|first| {
            let (low, high) = (
                ClassificationDimensionId(0),
                ClassificationDimensionId(u64::MAX),
            );
            (product.classification_assignments).range((*first, low)..=(*first, high))
        })
        .map(|((_, dimension_id), category_id)| (*dimension_id, *category_id))
        .collect::<Vec<_>>();
    product.definitions.insert(
        definition_id,
        Arc::new(Definition {
            local_occurrence_ids: layout
                .parts
                .keys()
                .map(|id| LocalOccurrenceId(id.0))
                .collect(),
            local_group_ids: layout.kept.values().map(|(id, _)| *id).collect(),
            ..new_definition(definition_id, plan.component_name.clone())
        }),
    );
    for (id, (local_id, place)) in &layout.kept {
        let key = LocalGroupKey {
            definition_id,
            local_id: *local_id,
        };
        let group = LocalGroup {
            key,
            name: product.groups[id].name.clone(),
            transform: place.transform,
            parent: place.parent,
        };
        product.local_groups.insert(key, Arc::new(group));
        product.groups.remove(id);
    }
    for id in &layout.dissolved {
        product.groups.remove(id);
    }
    for (id, place) in &layout.parts {
        let key = LocalOccurrenceKey {
            definition_id,
            local_id: LocalOccurrenceId(id.0),
        };
        let part = product
            .occurrences
            .remove(id)
            .ok_or(CanonicalError::OccurrenceNotFound(*id))?;
        product.grounded_occurrences.remove(id);
        let part = LocalOccurrence {
            key,
            definition_id: part.definition_id,
            name: part.name.clone(),
            transform: place.transform,
            parent: place.parent,
            tags: part.tags.clone(),
            visible: part.visible,
            color: part.color,
        };
        product.local_occurrences.insert(key, Arc::new(part));
    }
    product
        .classification_assignments
        .retain(|(id, _), _| !layout.parts.contains_key(id));
    for (dimension_id, category_id) in inherited_classifications {
        product
            .classification_assignments
            .insert((plan.new_occurrence_id, dimension_id), category_id);
    }
    let root = product
        .groups
        .remove(&plan.group_id)
        .ok_or(CanonicalError::GroupNotFound(plan.group_id))?;
    if grounded {
        product.grounded_occurrences.insert(plan.new_occurrence_id);
    }
    // A part moved within its copy of a component stays where it was moved to.
    let poses = std::mem::take(&mut product.instance_transform_overrides);
    product.instance_transform_overrides = poses
        .into_iter()
        .map(|(path, transform)| (layout.moved(path, plan.new_occurrence_id), transform))
        .collect();
    let mut dimensions = Vec::clone(&product.annotations);
    let anchors = dimensions.iter_mut().filter_map(Annotation::anchors_mut);
    for end in anchors.flat_map(DimensionAnchors::ends_mut) {
        end.part = (end.part.take()).map(|part| layout.moved(part, plan.new_occurrence_id));
    }
    if dimensions != *product.annotations {
        product.annotations = Arc::new(dimensions);
    }
    product.occurrences.insert(
        plan.new_occurrence_id,
        Arc::new(Occurrence {
            id: plan.new_occurrence_id,
            definition_id,
            name: plan.component_name.clone(),
            transform: root.transform,
            parent: root.parent,
            tags: BTreeSet::new(),
            visible: true,
            color: None,
        }),
    );
    Ok(())
}

pub(super) fn refresh_override_health(product: &mut ProductModel) {
    for value in product.overrides.values_mut() {
        let audited = resolve_derived_identity(&product.evaluator_nodes, &value.target);
        if value.health != audited {
            let mut refreshed = value.as_ref().clone();
            refreshed.health = audited;
            *value = Arc::new(refreshed);
        }
    }
}

pub(super) fn validate_overrides(product: &ProductModel) -> Result<(), CanonicalError> {
    for value in product.overrides.values() {
        if let Some(root) = product.evaluator_nodes.get(&value.target.root_rule_node_id)
            && !root
                .allowed_parameters()
                .iter()
                .any(|parameter| parameter.name() == value.parameter)
        {
            return Err(CanonicalError::UndeclaredOverrideParameter);
        }
    }
    Ok(())
}
