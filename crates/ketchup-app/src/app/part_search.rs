//! The search over the list of parts: by the name, the readable title, the designation of a
//! bought part and the notes the card of a part shows, ignoring case and diacritics.
use super::command_words::fold_for_search;
use super::outliner::OutlinerDefinition;
use super::part_card::ProgramCard;
use crate::*;

#[cfg(test)]
#[path = "part_search_tests.rs"]
mod tests;

/// The search field, by which Esc knows it.
fn field() -> egui::Id {
    egui::Id::new("outliner-search")
}

/// What is searched for and, read once for the whole list, what is said of the parts.
pub(super) struct PartSearch {
    /// The typed words, folded; a part is found by all of them, in any order.
    words: Vec<String>,
    program: BTreeMap<InstancePath, ProgramCard>,
    typed: BTreeMap<InstancePath, String>,
    shared: BTreeMap<u64, String>,
}

impl PartSearch {
    pub(super) fn finds_text(&self, text: &str) -> bool {
        let text = fold_for_search(text);
        self.words.iter().all(|word| text.contains(word))
    }

    /// Whether the part at `path` is found by one of its `names`, its title, its designation or its
    /// notes.
    pub(super) fn finds(
        &self,
        definition: DefinitionId,
        path: &InstancePath,
        names: &[&str],
    ) -> bool {
        let card = self.program.get(path);
        // As on the card, a note typed for the part replaces the program's.
        let note = (self.typed.get(path)).or_else(|| card.and_then(|card| card.note.as_ref()));
        let title = card.and_then(|card| card.title.as_ref());
        let designation = card.and_then(|card| card.designation.as_ref());
        let said = [title, designation, note, self.shared.get(&definition.0)];
        let texts = (names.iter().copied())
            .chain(said.into_iter().flatten().map(String::as_str))
            .collect::<Vec<_>>();
        self.finds_text(&texts.join("\n"))
    }

    /// Leaves the components with a found part, and of their parts the found ones.
    pub(super) fn keep_found(&self, definitions: &mut Vec<OutlinerDefinition>) {
        definitions.retain_mut(|definition| {
            let (id, name) = (definition.id, &definition.name);
            (definition.occurrences)
                .retain(|part| self.finds(id, &part.instance_path, &[name, &part.name]));
            !definition.occurrences.is_empty() || (definition.count == 0 && self.finds_text(name))
        });
    }
}

impl KetchupApp {
    /// The search over the parts; `None` while nothing is typed.
    pub(super) fn part_search(&self) -> Option<PartSearch> {
        let words = fold_for_search(&self.dock.part_search)
            .split_whitespace()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        if words.is_empty() {
            return None;
        }
        // Unreadable notes are said to be so under the search.
        let (typed, shared) = self.stored_viewer_settings().ok().map_or_else(
            || (BTreeMap::new(), BTreeMap::new()),
            |settings| {
                (
                    settings.occurrence_notes.into_iter().collect(),
                    settings.definition_notes.into_iter().collect(),
                )
            },
        );
        Some(PartSearch {
            words,
            program: self.program_cards(),
            typed,
            shared,
        })
    }

    /// The heading of the list of parts, with the search field beside it when there is what
    /// to search: on a line of its own it would take a row from the list.
    pub(super) fn show_outliner_header(&mut self, ui: &mut egui::Ui, searched: bool) {
        let (palette, title) = (self.palette(), self.catalog.text("dock-outliner"));
        section_header_with(ui, palette, &title, |ui| {
            if searched {
                self.show_part_search(ui);
            }
        });
    }

    fn show_part_search(&mut self, ui: &mut egui::Ui) {
        let label = self.catalog.text("outliner-search");
        let response = ui
            .add(
                egui::TextEdit::singleline(&mut self.dock.part_search)
                    .id(field())
                    .hint_text(self.catalog.text("outliner-search-hint"))
                    .desired_width(f32::INFINITY),
            )
            .on_hover_text(&label);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, label.clone())
        });
    }

    /// What the list says while the search finds nothing, or cannot look into the program's
    /// descriptions or the typed notes.
    pub(super) fn show_part_search_notice(&self, ui: &mut egui::Ui, nothing_found: bool) {
        let unread = match self.part_card_state() {
            "pending" => Some("part-card-pending"),
            "failed" => Some("part-card-failed"),
            _ => None,
        };
        let empty = nothing_found.then_some("outliner-search-empty");
        let notes = (self.stored_viewer_settings().is_err()).then_some("viewer-notes-unreadable");
        for key in empty.into_iter().chain(unread).chain(notes) {
            ui.add(egui::Label::new(egui::RichText::new(self.catalog.text(key)).weak()).wrap());
        }
    }

    /// Esc in the search field empties it and leaves the selection alone; false when the
    /// field is empty or Esc was pressed elsewhere.
    pub(super) fn escape_part_search(&mut self, context: &egui::Context) -> bool {
        let typing = context
            .memory(|memory| memory.has_focus(field()) || memory.had_focus_last_frame(field()));
        typing && !std::mem::take(&mut self.dock.part_search).is_empty()
    }
}
