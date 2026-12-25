//! Renaming the one selected part, component or group.

use crate::transform_operation::ObjectSet;
use crate::*;
use ketchup_application::program_group_name::rename_group_in_program;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Named {
    Occurrence(OccurrenceId),
    Group(GroupId),
}

/// The rename dialog, for what was selected when it was opened.
#[derive(Clone, Debug)]
pub(crate) struct PendingOccurrenceRename {
    source_revision: u64,
    source_objects: ObjectSet,
    source: Named,
    pub(crate) name: String,
    shown: bool,
}

impl KetchupApp {
    /// The one selected object that has a name of its own.
    fn renamed_object(&self) -> Option<Named> {
        let objects = self.selected_objects();
        match (objects.groups.first(), objects.occurrences.first()) {
            (Some(group), None) if objects.groups.len() == 1 => Some(Named::Group(*group)),
            (None, Some(path))
                if objects.occurrences.len() == 1
                    && path.is_root()
                    && self.occurrence_in_active_context(path) =>
            {
                Some(Named::Occurrence(path.root_occurrence()))
            }
            _ => None,
        }
    }

    pub(crate) fn can_rename(&self) -> bool {
        self.renamed_object().is_some()
    }

    fn name_of(&self, named: Named) -> Option<String> {
        let snapshot = self.document.current();
        match named {
            Named::Occurrence(id) => snapshot.occurrence(id).map(|part| part.name().to_owned()),
            Named::Group(id) => snapshot.group(id).map(|group| group.name().to_owned()),
        }
    }

    pub(crate) fn begin_occurrence_rename(&mut self) {
        let source = self.renamed_object();
        let Some((source, name)) = source.and_then(|named| Some((named, self.name_of(named)?)))
        else {
            return;
        };
        self.modal.open(PendingOccurrenceRename {
            source_revision: self.document.current().revision_id(),
            source_objects: self.selected_objects(),
            source,
            name,
            shown: false,
        });
    }

    /// What `pending` renames and its new name, while the selection and the document are as
    /// they were when the dialog was opened.
    fn occurrence_rename(&self, pending: &PendingOccurrenceRename) -> Option<(Named, String)> {
        let name = pending.name.trim();
        (self.renamed_object() == Some(pending.source)
            && self.selected_objects() == pending.source_objects
            && self.document.current().revision_id() == pending.source_revision
            && !name.is_empty()
            && self.name_of(pending.source).as_deref() != Some(name))
        .then(|| (pending.source, name.to_owned()))
    }

    pub fn confirm_occurrence_rename(&mut self) -> bool {
        let Some(pending) = self.modal.get::<PendingOccurrenceRename>().cloned() else {
            return false;
        };
        let Some((named, name)) = self.occurrence_rename(&pending) else {
            return false;
        };
        let renamed = match named {
            Named::Occurrence(id) => {
                let name = name.clone();
                self.commit_part_batch(CommandBatch::new(vec![CanonicalCommand::RenameEntity {
                    id,
                    name,
                }]))
            }
            Named::Group(id) => self.rename_group(id, &name),
        };
        if !renamed {
            return false;
        }
        self.modal.close::<PendingOccurrenceRename>();
        self.digest = self.catalog.format(
            "digest-renamed-occurrence",
            &BTreeMap::from([("name", name)]),
        );
        true
    }

    /// Renames the group in the program that makes it, else in the document.
    fn rename_group(&mut self, id: GroupId, name: &str) -> bool {
        if let Some(program) = self.document.current_rule_program() {
            let current = self.program_evaluations.kept(program);
            let snapshot = self.document.current();
            let rewritten =
                rename_group_in_program(program, current.as_deref(), &snapshot, id, name)
                    .map_err(|refusal| self.program_refusal(refusal))
                    .transpose();
            if let Some(rewritten) = rewritten {
                let result =
                    rewritten.and_then(|program| self.publish_rewritten(program, current, None));
                return self.refused(result).is_some();
            }
        }
        let command = CanonicalCommand::RenameGroup {
            id,
            name: name.to_owned(),
        };
        self.commit_batch(&CommandBatch::new(vec![command]))
    }

    pub(crate) fn show_occurrence_rename_window(&mut self, context: &egui::Context) {
        let Some(mut pending) = self.modal.get::<PendingOccurrenceRename>().cloned() else {
            return;
        };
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
                let input = ui.add(egui::TextEdit::singleline(&mut pending.name));
                input.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, &input_label)
                });
                if !std::mem::replace(&mut pending.shown, true) {
                    input.request_focus();
                }
                let entered =
                    input.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
                ui.separator();
                ui.horizontal(|ui| {
                    let confirm = ui.add_enabled(
                        self.occurrence_rename(&pending).is_some(),
                        egui::Button::new(self.catalog.text("dialog-rename-occurrence-confirm")),
                    );
                    rename = confirm.clicked() || (entered && confirm.enabled());
                    cancel = ui
                        .button(self.catalog.text("dialog-rename-occurrence-cancel"))
                        .clicked();
                });
            });
        if let Some(kept) = self.modal.get_mut::<PendingOccurrenceRename>() {
            *kept = pending;
        }
        if cancel || !open {
            self.modal.close::<PendingOccurrenceRename>();
            self.digest = self.catalog.text("digest-cancelled");
        } else if rename {
            self.confirm_occurrence_rename();
        }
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
        self.name_of(Named::Occurrence(occurrence_id))
    }
}
