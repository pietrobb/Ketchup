use super::{LocalGroupId, LocalOccurrenceId, OccurrenceId};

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
