//! The definitions a document could do without: what Purge unused removes.

use ketchup_model::document::{DefinitionId, Occurrence, Snapshot};
use ketchup_model::drawing::DrawingSource;
use std::collections::{BTreeMap, BTreeSet};

/// The definitions a drawing sheet shows on their own.
pub(crate) fn drawn_definitions(snapshot: &Snapshot) -> impl Iterator<Item = DefinitionId> + '_ {
    snapshot
        .drawing_sheets()
        .filter_map(|sheet| match sheet.source() {
            DrawingSource::Definition(id) => Some(*id),
            DrawingSource::RigidAssembly { .. } | DrawingSource::RigidAssemblyInstances { .. } => {
                None
            }
        })
}

/// The definitions neither the model nor a drawing sheet uses, a component before what it is
/// made of: that is the order they can be deleted in, one after another.
#[must_use]
pub fn unused_definitions(snapshot: &Snapshot) -> Vec<DefinitionId> {
    let mut made_of = BTreeMap::<DefinitionId, Vec<DefinitionId>>::new();
    for part in snapshot.local_occurrences() {
        let owner = part.key().definition_id;
        made_of.entry(owner).or_default().push(part.definition_id());
    }
    let parts = |id: &DefinitionId| made_of.get(id).into_iter().flatten().copied();
    let mut used = BTreeSet::new();
    let mut waiting = snapshot
        .occurrences()
        .map(Occurrence::definition_id)
        .chain(drawn_definitions(snapshot))
        .collect::<Vec<_>>();
    while let Some(id) = waiting.pop() {
        if used.insert(id) {
            waiting.extend(parts(&id));
        }
    }
    let mut unused = snapshot
        .definitions()
        .map(|definition| definition.id())
        .filter(|id| !used.contains(id))
        .collect::<BTreeSet<_>>();
    let mut ordered = Vec::with_capacity(unused.len());
    while !unused.is_empty() {
        let inner = unused.iter().flat_map(parts).collect::<BTreeSet<_>>();
        let outer = unused.difference(&inner).copied().collect::<Vec<_>>();
        if outer.is_empty() {
            break;
        }
        unused.retain(|id| inner.contains(id));
        ordered.extend(outer);
    }
    ordered
}
