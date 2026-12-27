use super::{
    CanonicalError, GroupId, LocalGroupId, LocalGroupKey, LocalOccurrenceId, LocalOccurrenceKey,
    OccurrenceId, ProductModel, ResolvedInstance, Transform, world_group_lineage,
};

#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct InstancePath {
    root: OccurrenceId,
    pub(super) steps: Vec<InstancePathStep>,
}

impl InstancePath {
    #[must_use]
    pub const fn root(root: OccurrenceId) -> Self {
        Self {
            root,
            steps: Vec::new(),
        }
    }

    #[must_use]
    pub const fn root_occurrence(&self) -> OccurrenceId {
        self.root
    }

    #[must_use]
    pub fn steps(&self) -> &[InstancePathStep] {
        &self.steps
    }

    #[must_use]
    pub fn with_step(&self, step: InstancePathStep) -> Self {
        let mut path = self.clone();
        path.steps.push(step);
        path
    }

    #[must_use]
    pub fn is_root(&self) -> bool {
        self.steps.is_empty()
    }

    #[must_use]
    pub fn is_prefix_of(&self, other: &Self) -> bool {
        self.root == other.root && other.steps.starts_with(&self.steps)
    }

    /// This path and each path it lies in, from its root occurrence down.
    pub fn prefixes(&self) -> impl DoubleEndedIterator<Item = Self> {
        (0..=self.steps.len()).map(|length| Self {
            root: self.root,
            steps: self.steps[..length].to_vec(),
        })
    }

    /// The occurrence whose definition this path's local groups are in: the path without
    /// the groups it ends in.
    #[must_use]
    pub fn owner_occurrence(&self) -> Self {
        let groups = self.steps.iter().rev();
        let groups = groups.take_while(|step| matches!(step, InstancePathStep::Group(_)));
        let length = self.steps.len() - groups.count();
        Self {
            root: self.root,
            steps: self.steps[..length].to_vec(),
        }
    }
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum InstancePathStep {
    Group(LocalGroupId),
    Occurrence(LocalOccurrenceId),
}

/// Where `path` is placed, and what is there.
pub(super) fn resolve(
    product: &ProductModel,
    path: &InstancePath,
) -> Result<ResolvedInstance, CanonicalError> {
    let root = product
        .occurrences
        .get(&path.root)
        .ok_or(CanonicalError::InvalidInstancePath)?;
    let mut definition_id = root.definition_id;
    let mut local_transform = root.transform;
    let mut parent_world_transform = root.parent.map_or(Ok(Transform::identity()), |parent| {
        group_world_transform(product, parent)
    })?;
    let mut transform = parent_world_transform.compose(local_transform);
    let mut resolved_path = InstancePath::root(path.root);
    let mut parent = None;
    for step in &path.steps {
        resolved_path = resolved_path.with_step(*step);
        match *step {
            InstancePathStep::Group(local_id) => {
                let group = product
                    .local_groups
                    .get(&LocalGroupKey {
                        definition_id,
                        local_id,
                    })
                    .filter(|group| group.parent == parent)
                    .ok_or(CanonicalError::InvalidInstancePath)?;
                local_transform = group.transform;
                parent = Some(local_id);
            }
            InstancePathStep::Occurrence(local_id) => {
                let occurrence = product
                    .local_occurrences
                    .get(&LocalOccurrenceKey {
                        definition_id,
                        local_id,
                    })
                    .filter(|occurrence| occurrence.parent == parent)
                    .ok_or(CanonicalError::InvalidInstancePath)?;
                local_transform = product
                    .instance_transform_overrides
                    .get(&resolved_path)
                    .copied()
                    .unwrap_or(occurrence.transform);
                definition_id = occurrence.definition_id;
                parent = None;
            }
        }
        parent_world_transform = transform;
        transform = parent_world_transform.compose(local_transform);
    }
    Ok(ResolvedInstance {
        definition_id,
        local_transform,
        parent_world_transform,
        world_transform: transform,
    })
}

/// Where the group `id` of the document is placed.
pub(super) fn group_world_transform(
    product: &ProductModel,
    id: GroupId,
) -> Result<Transform, CanonicalError> {
    Ok(world_group_lineage(product, id)?
        .iter()
        .fold(Transform::identity(), |transform, group| {
            transform.compose(product.groups[group].transform)
        }))
}

/// `path` through the local groups its parts lie in now: grouping a part within its
/// component gives it another path, but it is the same part.
pub(super) fn regrouped(product: &ProductModel, path: &InstancePath) -> Option<InstancePath> {
    let mut definition_id = product.occurrences.get(&path.root)?.definition_id;
    let mut found = InstancePath::root(path.root);
    for step in &path.steps {
        let InstancePathStep::Occurrence(local_id) = *step else {
            continue;
        };
        let part = product.local_occurrences.get(&LocalOccurrenceKey {
            definition_id,
            local_id,
        })?;
        let mut groups = Vec::new();
        let mut parent = part.parent;
        while let Some(local_id) = parent {
            // In the middle of a batch the groups may form a ring.
            if groups.contains(&InstancePathStep::Group(local_id)) {
                return None;
            }
            groups.push(InstancePathStep::Group(local_id));
            parent = product
                .local_groups
                .get(&LocalGroupKey {
                    definition_id,
                    local_id,
                })?
                .parent;
        }
        found.steps.extend(groups.into_iter().rev());
        found.steps.push(*step);
        definition_id = part.definition_id;
    }
    Some(found)
}
