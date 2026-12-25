//! Edits of the parts of an open component. They are made in its definition, so every copy
//! of the component changes with them, and the digest says how many there are.

use crate::*;

/// What the user does to the selected parts of the open component.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum LocalEdit {
    Delete,
    Color(Option<[u8; 3]>),
}

/// Why an edit of the open component is not made.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum LocalRefusal {
    /// The selection is not only parts that lie right in the open component.
    Selection,
    /// A component without a part would show nothing.
    WouldEmpty,
}

impl KetchupApp {
    /// The selected parts and components that lie right in the open component, by their
    /// place in its definition. `None` when the selection is anything else.
    fn selected_local_parts(&self) -> Option<Vec<LocalOccurrenceKey>> {
        let Some(EditContext::Definition { instance_path, .. }) =
            self.selection.edit_context.last()
        else {
            return None;
        };
        let snapshot = self.document.current();
        let paths = self.selection.occurrences.iter();
        let keys = paths
            .map(|path| {
                (path != instance_path && self.occurrence_in_active_context(path))
                    .then(|| local_part(&snapshot, path))
                    .flatten()
            })
            .collect::<Option<Vec<_>>>()?;
        (!keys.is_empty()).then_some(keys)
    }

    /// Whether [`Self::apply_local_edit`] has parts to work on.
    pub(crate) fn has_local_parts_selected(&self) -> bool {
        self.selected_local_parts().is_some()
    }

    /// The colours of the selected parts of the open component.
    pub(crate) fn selected_local_colors(&self) -> Vec<Option<[u8; 3]>> {
        let Some(keys) = self.selected_local_parts() else {
            return Vec::new();
        };
        let snapshot = self.document.current();
        keys.iter()
            .filter_map(|key| Some(snapshot.local_occurrence(*key)?.color()))
            .collect()
    }

    /// How many copies of the open component the document has: an edit inside it shows in
    /// all of them.
    fn open_component_copies(&self, snapshot: &Snapshot) -> usize {
        match self.selection.edit_context.last() {
            Some(EditContext::Definition { definition_id, .. }) => {
                copies_of(snapshot, *definition_id)
            }
            _ => 0,
        }
    }

    fn plan_local_edit(&self, edit: LocalEdit) -> Result<Vec<CanonicalCommand>, LocalRefusal> {
        let keys = self.selected_local_parts().ok_or(LocalRefusal::Selection)?;
        let snapshot = self.document.current();
        let owner = keys[0].definition_id;
        let parts = snapshot
            .definition(owner)
            .map_or(0, |definition| definition.local_occurrence_ids().len());
        if edit == LocalEdit::Delete && parts == keys.len() {
            return Err(LocalRefusal::WouldEmpty);
        }
        let commands = keys.into_iter().filter_map(|key| match edit {
            LocalEdit::Delete => Some(CanonicalCommand::DeleteLocalOccurrence { key }),
            LocalEdit::Color(color) => (snapshot.local_occurrence(key)?.color() != color)
                .then_some(CanonicalCommand::SetLocalOccurrenceColor { key, color }),
        });
        Ok(commands.collect())
    }

    /// Makes `edit` to the selected parts of the open component, or says why not.
    pub(crate) fn apply_local_edit(&mut self, edit: LocalEdit) -> bool {
        let commands = match self.plan_local_edit(edit) {
            Ok(commands) => commands,
            Err(refusal) => {
                self.digest = self.catalog.text(match refusal {
                    LocalRefusal::Selection => "command-unavailable-open-component",
                    LocalRefusal::WouldEmpty => "digest-local-delete-would-empty",
                });
                return false;
            }
        };
        let count = commands.len();
        if count == 0 || !self.commit_batch(&CommandBatch::new(commands)) {
            return false;
        }
        let snapshot = self.document.current();
        let hidden_by_copy = matches!(edit, LocalEdit::Color(Some(_)))
            && self.selection.occurrences.iter().any(|path| {
                snapshot
                    .occurrence(path.root_occurrence())
                    .is_some_and(|root| root.color().is_some())
            });
        if edit == LocalEdit::Delete {
            self.selection.clear();
            self.status_key = "status-object-deleted";
        }
        self.digest = self.catalog.format(
            match edit {
                LocalEdit::Delete => "digest-local-deleted",
                LocalEdit::Color(_) if hidden_by_copy => "digest-local-colored-under-copy",
                LocalEdit::Color(_) => "digest-local-colored",
            },
            &BTreeMap::from([
                ("count", count.to_string()),
                ("copies", self.open_component_copies(&snapshot).to_string()),
            ]),
        );
        true
    }

    /// Whether the selected parts of the open component cannot be moved; the digest says why.
    pub(crate) fn local_move_refused(&mut self) -> bool {
        let Some(EditContext::Definition { instance_path, .. }) =
            self.selection.edit_context.last()
        else {
            return false;
        };
        let snapshot = self.document.current();
        let objects = self.selected_objects();
        let placed_by_copy = |path: &InstancePath| {
            let local = local_part(&snapshot, path).and_then(|key| snapshot.local_occurrence(key));
            let shown = snapshot.resolve_instance_path(path);
            local.is_none_or(|part| shown.is_ok_and(|at| at.local_transform != part.transform()))
        };
        let reason = if objects.occurrences.contains(instance_path) {
            "digest-open-part-does-not-move"
        } else if objects.occurrences.iter().any(placed_by_copy) {
            "digest-local-placed-by-copy"
        } else {
            return false;
        };
        self.digest = self.catalog.text(reason);
        true
    }

    /// Adds to the digest of a Move or Rotate inside an open component how many copies of
    /// the component changed with it.
    pub(crate) fn note_changed_copies(&mut self) {
        if let Some(EditContext::Definition { definition_id, .. }) =
            self.selection.edit_context.last()
        {
            self.note_changed_copies_of(&[*definition_id]);
        }
    }

    /// Adds to the digest of an edit of `shapes` how many copies changed with them, when one
    /// has more than one.
    pub(crate) fn note_changed_copies_of<'a>(
        &mut self,
        shapes: impl IntoIterator<Item = &'a DefinitionId>,
    ) {
        let snapshot = self.document.current();
        let copies = shapes.into_iter().map(|id| copies_of(&snapshot, *id));
        let copies: usize = copies.filter(|count| *count > 1).sum();
        if copies > 0 {
            let note = self.catalog.format(
                "digest-local-copies-follow",
                &BTreeMap::from([("copies", copies.to_string())]),
            );
            self.digest = format!("{} · {note}", self.digest);
        }
    }
}

/// How many parts and components of the document are made from `definition_id`.
fn copies_of(snapshot: &Snapshot, definition_id: DefinitionId) -> usize {
    let scene = snapshot.scene_query();
    let made = scene
        .iter()
        .filter(|part| part.definition_id == definition_id);
    made.count()
}
