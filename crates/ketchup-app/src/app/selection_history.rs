//! What was selected in the earlier states of the document. Undo of an edit that took the
//! selection apart, or replaced it with what it made, selects again what it was made from.
use super::object_pick::{PickedObject, object_at, object_of_group};
use crate::*;

/// What was selected as an object of the open context when the document last left each
/// revision, by the revision.
#[derive(Clone, Default)]
pub(crate) struct SelectionHistory(BTreeMap<u64, BTreeSet<PickedObject>>);

impl SelectionHistory {
    /// The window leaves `revision` with `selected`.
    pub(crate) fn leave(&mut self, revision: u64, selected: BTreeSet<PickedObject>) {
        self.0.insert(revision, selected);
        // As many as Undo and Redo together can reach.
        while self.0.len() > 2 * limits::UNDO_REVISIONS + 1 {
            self.0.pop_first();
        }
    }
}

fn is_in(snapshot: &Snapshot, object: &PickedObject) -> bool {
    match object {
        PickedObject::Group(id) => snapshot.group(*id).is_some(),
        PickedObject::Occurrence(path) | PickedObject::LocalGroup(path) => {
            snapshot.resolve_instance_path(path).is_ok()
        }
    }
}

impl KetchupApp {
    /// After Undo or Redo from `before`: selects again what was selected when the document
    /// was last as it is now, when something selected went, or came back while nothing is
    /// selected. Otherwise the user chose anew since, and that stays.
    pub(crate) fn select_as_before(&mut self, before: &Snapshot) {
        let snapshot = self.document.current();
        let history = &self.selection.history.0;
        let Some(then) = history.get(&snapshot.revision_id()) else {
            return;
        };
        let went = (history.get(&before.revision_id()))
            .is_some_and(|left| left.iter().any(|object| !is_in(&snapshot, object)));
        let came_back =
            self.selection.is_empty() && then.iter().any(|object| !is_in(before, object));
        if !went && !came_back {
            return;
        }
        let contexts = &self.selection.edit_context;
        let objects: Vec<_> = (then.iter().filter(|object| is_in(&snapshot, object)))
            .filter_map(|object| match object {
                PickedObject::Group(id) => object_of_group(&snapshot, contexts, *id),
                PickedObject::Occurrence(path) | PickedObject::LocalGroup(path) => {
                    object_at(&snapshot, contexts, path)
                }
            })
            .collect();
        self.select_objects(objects, true);
    }
}
