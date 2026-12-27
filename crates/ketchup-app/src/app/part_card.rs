//! What the selected part is and what it is for: the readable title and the note the
//! program gives it with `describe()`, and the notes typed for the Viewer. The Viewer
//! package carries the same ones.
use crate::program_evaluation::Lookup;
use crate::*;

/// What `describe()` says about one part.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ProgramCard {
    pub(crate) title: Option<String>,
    pub(crate) note: Option<String>,
}

/// The title and the notes shown for one part, the most particular note first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct PartCard {
    pub(crate) title: Option<String>,
    pub(crate) notes: Vec<String>,
}

impl KetchupApp {
    /// What the evaluated program says about the part at `path`; nothing while it is
    /// still being evaluated.
    pub(crate) fn program_card(&self, path: &InstancePath) -> ProgramCard {
        let Some(program) = self.document.current_rule_program() else {
            return ProgramCard::default();
        };
        let Lookup::Ready(Ok(evaluated)) = self.program_evaluations.try_get(program) else {
            return ProgramCard::default();
        };
        let snapshot = self.document.current();
        ketchup_application::rule_program_part_name(&snapshot, path)
            .and_then(|name| evaluated.model.part(&name))
            .map_or_else(ProgramCard::default, |part| ProgramCard {
                title: part.title().map(str::to_owned),
                note: part.note().map(str::to_owned),
            })
    }

    /// The card of the part at `path`. A note typed for this one occurrence replaces the
    /// program's; the note of its component follows. Typed notes that cannot be read are
    /// said to be so.
    pub(crate) fn part_card(&self, path: &InstancePath) -> PartCard {
        let ProgramCard { title, note } = self.program_card(path);
        let Some(settings) = self.stored_viewer_settings().ok() else {
            let unreadable = self.catalog.text("viewer-notes-unreadable");
            return PartCard {
                title,
                notes: note.into_iter().chain([unreadable]).collect(),
            };
        };
        let typed = Some(settings.occurrence_note(path))
            .filter(|note| !note.is_empty())
            .map(str::to_owned);
        let shared = self
            .document
            .current()
            .resolve_instance_path(path)
            .ok()
            .map(|resolved| settings.definition_note(resolved.definition_id).to_owned())
            .filter(|note| !note.is_empty());
        PartCard {
            title,
            notes: typed.or(note).into_iter().chain(shared).collect(),
        }
    }

    /// The title and notes under the name on the selection card, whole and wrapped.
    pub(super) fn show_part_card(&self, ui: &mut egui::Ui, path: &InstancePath) {
        let card = self.part_card(path);
        if let Some(title) = &card.title {
            ui.add(egui::Label::new(egui::RichText::new(title).strong()).wrap());
        }
        for note in &card.notes {
            ui.add(egui::Label::new(note).wrap());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::viewer_settings_tests::install_geometry;
    use egui_kittest::{Harness, kittest::Queryable as _};
    use ketchup_model::document::RuleProgramSource;

    const TITLE: &str = "Západka dosky";
    const NOTE: &str = "Drží dosku plošných spojov, aby nevypadla.";

    fn app(source: &str) -> KetchupApp {
        let mut app = KetchupApp::new();
        app.apply_program_source(
            RuleProgramSource {
                variants: Default::default(),
                file_name: "card.star".into(),
                source: source.into(),
                overrides: BTreeMap::new(),
            },
            true,
        )
        .expect("program");
        app
    }

    fn described(more: &str) -> KetchupApp {
        app(&format!(
            "a = box(\"zapadka_1\", (20, 30, 40), attributes={{\"grain\": \"x\"}})\n\
             describe(a, title=\"{TITLE}\", note=\"{NOTE}\")\n{more}"
        ))
    }

    fn root(app: &KetchupApp, name: &str) -> InstancePath {
        let snapshot = app.document.current();
        let mut parts = snapshot.occurrences();
        InstancePath::root(parts.find(|part| part.name() == name).expect(name).id())
    }

    #[test]
    fn a_click_on_a_part_shows_its_title_and_note_on_every_tab() {
        let mut app = described("box(\"plain\", (20, 30, 40), at=(100, 0, 0))\n");
        let (part, plain) = (root(&app, "zapadka_1"), root(&app, "plain"));
        app.selection
            .select_occurrence(part.root_occurrence(), false);
        let mut harness = Harness::builder()
            .with_size(Vec2::new(1600.0, 1000.0))
            .build_state(|context, app: &mut KetchupApp| app.ui(context), app);
        for tab in DockTab::ALL {
            harness.state_mut().window.dock_tab = Some(tab);
            harness.run_steps(3);
            assert!(harness.query_by_label(TITLE).is_some(), "title on {tab:?}");
            assert!(harness.query_by_label(NOTE).is_some(), "note on {tab:?}");
        }
        harness
            .state_mut()
            .selection
            .select_occurrence(plain.root_occurrence(), false);
        harness.run_steps(3);
        assert!(harness.query_by_label(TITLE).is_none());
        assert!(harness.query_by_label(NOTE).is_none());
    }

    #[test]
    fn the_viewer_gets_the_title_and_note_of_the_card_and_a_typed_note_replaces_the_program_s() {
        let mut app = described("");
        // The fixture holds the geometry of one component.
        install_geometry(&mut app);
        let scene = app.save_view("Front").expect("scene");
        let part = root(&app, "zapadka_1");
        let exported = |app: &KetchupApp| {
            let viewport = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));
            let package = app
                .current_model_viewer_export(&[scene], viewport)
                .expect("export")
                .package;
            let mut parts = package.manifest.occurrences.into_iter();
            parts.find(|item| item.name == TITLE).expect("titled part")
        };
        let item = exported(&app);
        assert_eq!(item.note.as_deref(), Some(NOTE));
        assert_eq!(item.attributes.keys().collect::<Vec<_>>(), ["grain"]);
        assert_eq!(app.part_card(&part).notes, [NOTE]);

        assert!(app.set_viewer_occurrence_note(&part, "Len táto"));
        assert_eq!(app.part_card(&part).notes, ["Len táto"]);
        assert_eq!(exported(&app).note.as_deref(), Some("Len táto"));
    }

    #[test]
    fn typed_notes_that_cannot_be_read_are_said_to_be_so_beside_the_program_s() {
        let mut app = described("");
        app.file.container_data.set_extension(
            ketchup_model::persistence::ExtensionEntry::new(
                "org.ketchup.viewer",
                "sharing-v1.json",
                false,
                b"{\"definition_notes\": 7".to_vec(),
            )
            .expect("entry"),
        );
        let unreadable = app.catalog.text("viewer-notes-unreadable");
        let card = app.part_card(&root(&app, "zapadka_1"));
        assert_eq!(card.title.as_deref(), Some(TITLE));
        assert_eq!(card.notes, [NOTE.to_owned(), unreadable]);
    }

    #[test]
    fn describing_a_part_later_keeps_its_id() {
        let mut app = app("box(\"a\", (20, 30, 40))\n");
        let before = root(&app, "a");
        let mut source = app
            .document
            .current_rule_program()
            .expect("program")
            .clone();
        source.source.push_str("describe(\"a\", title=\"Noha\")\n");
        app.apply_program_source(source, true).expect("described");
        assert_eq!(root(&app, "a"), before);
        assert_eq!(app.part_card(&before).title.as_deref(), Some("Noha"));
    }
}
