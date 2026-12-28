//! What the selected part is and what it is for: the readable title and the note the
//! program gives it with `describe()`, and the notes typed for the Viewer. The Viewer
//! package carries the same ones. They stay when an edit detaches the program.
use super::kept_cards::CardsUnread;
use crate::program_evaluation::Lookup;
use crate::*;

/// What the program says about one part, mostly with `describe()`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ProgramCard {
    pub(crate) title: Option<String>,
    pub(crate) note: Option<String>,
    /// What a bought part is ordered as.
    pub(crate) designation: Option<String>,
}

impl ProgramCard {
    pub(super) fn of(part: &ketchup_program::model::Part) -> Self {
        Self {
            title: part.title().map(str::to_owned),
            note: part.note().map(str::to_owned),
            designation: part.designation().map(str::to_owned),
        }
    }
}

/// The title and the notes shown for one part, the most particular note first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct PartCard {
    pub(crate) title: Option<String>,
    pub(crate) designation: Option<String>,
    pub(crate) notes: Vec<String>,
}

impl KetchupApp {
    /// What the evaluated program says about the part at `path`, or said before an edit
    /// detached it; nothing while it is still being evaluated.
    pub(crate) fn program_card(&self, path: &InstancePath) -> ProgramCard {
        let Some(program) = self.document.current_rule_program() else {
            return match self.detached_cards() {
                Ok(cards) => cards
                    .get(path)
                    .map_or_else(ProgramCard::default, Clone::clone),
                Err(CardsUnread::Pending | CardsUnread::Failed) => ProgramCard::default(),
            };
        };
        let Lookup::Ready(Ok(evaluated)) = self.program_evaluations.try_get(program) else {
            return ProgramCard::default();
        };
        let snapshot = self.document.current();
        ketchup_application::rule_program_part_name(&snapshot, path)
            .and_then(|name| evaluated.model.part(&name))
            .map_or_else(ProgramCard::default, ProgramCard::of)
    }

    /// What [`Self::program_card`] says about every described part, for a caller that asks
    /// about many.
    pub(super) fn program_cards(&self) -> BTreeMap<InstancePath, ProgramCard> {
        let Some(program) = self.document.current_rule_program() else {
            // None while they cannot be told; the search says why.
            return self.detached_cards().into_iter().flatten().collect();
        };
        match self.program_evaluations.try_get(program) {
            Lookup::Ready(Ok(evaluated)) => {
                super::kept_cards::described(&self.document.current(), &evaluated)
            }
            Lookup::Ready(Err(_)) | Lookup::Pending => BTreeMap::new(),
        }
    }

    /// The card of the part at `path`. A note typed for this one occurrence replaces the
    /// program's; the note of its component follows. Typed notes that cannot be read are
    /// said to be so, and so are descriptions of the program that are not read yet or cannot be.
    pub(crate) fn part_card(&self, path: &InstancePath) -> PartCard {
        let ProgramCard {
            title,
            note,
            designation,
        } = self.program_card(path);
        let unread = self.unread_program_card(path);
        let Some(settings) = self.stored_viewer_settings().ok() else {
            let unreadable = self.catalog.text("viewer-notes-unreadable");
            return PartCard {
                title,
                designation,
                notes: note.into_iter().chain(unread).chain([unreadable]).collect(),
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
            designation,
            notes: (typed.or(note).into_iter())
                .chain(unread)
                .chain(shared)
                .collect(),
        }
    }

    /// Whether the descriptions can be told: `ready`, `pending` or `failed`.
    pub(crate) fn part_card_state(&self) -> &'static str {
        match self.document.current_rule_program() {
            Some(program) => match self.program_evaluations.try_get(program) {
                Lookup::Ready(Ok(_)) => "ready",
                Lookup::Ready(Err(_)) => "failed",
                Lookup::Pending => "pending",
            },
            None => match self.detached_cards() {
                Ok(_) => "ready",
                Err(CardsUnread::Pending) => "pending",
                Err(CardsUnread::Failed) => "failed",
            },
        }
    }

    /// Says that the descriptions of the program are not read yet or cannot be, so that a part
    /// does not look as if it had none. Of a component it does not; see [`Self::show_part_card`].
    fn unread_program_card(&self, path: &InstancePath) -> Option<String> {
        let key = match self.part_card_state() {
            "pending" => "part-card-pending",
            "failed" => "part-card-failed",
            _ => return None,
        };
        (!self.holds_parts(path)).then(|| self.catalog.text(key))
    }

    /// Whether the object at `path` is made of parts of its own, which `describe()` cannot name.
    fn holds_parts(&self, path: &InstancePath) -> bool {
        let snapshot = self.document.current();
        (snapshot.resolve_instance_path(path).ok())
            .and_then(|resolved| snapshot.definition(resolved.definition_id))
            .is_some_and(|definition| !definition.local_occurrence_ids().is_empty())
    }

    /// The title and notes under the name on the selection card, whole and wrapped. A bought
    /// part without a title is told by what it is ordered as. Without a note the card says that
    /// nothing tells what the part is for; of a component it does not, for the question is about
    /// the part of it that was clicked.
    pub(super) fn show_part_card(&self, ui: &mut egui::Ui, path: &InstancePath) {
        let card = self.part_card(path);
        if let Some(title) = card.title.as_ref().or(card.designation.as_ref()) {
            ui.add(egui::Label::new(egui::RichText::new(title).strong()).wrap());
        }
        for note in &card.notes {
            ui.add(egui::Label::new(note).wrap());
        }
        if card.notes.is_empty() && self.part_card_state() == "ready" && !self.holds_parts(path) {
            ui.add(egui::Label::new(self.catalog.text("part-not-described")).wrap());
        }
    }

    /// The part a click on a group or component landed on, by name, with its title and
    /// notes: the whole object is selected, the question is about that part.
    pub(super) fn show_clicked_part_card(&self, ui: &mut egui::Ui) {
        let Some((clicked, _)) = &self.selection.clicked else {
            return;
        };
        let path = &clicked.instance_path;
        let name = ketchup_application::rule_program_part_name(&self.document.current(), path)
            .unwrap_or_else(|| self.object_name(&PickedObject::Occurrence(path.clone())));
        let line = self
            .catalog
            .format("selection-clicked-part", &BTreeMap::from([("name", name)]));
        ui.add(egui::Label::new(line).wrap());
        self.show_part_card(ui, path);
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

    /// Whether the card of the one part named `name`, selected, says that nothing tells what
    /// the part is for.
    fn told_undescribed(app: &mut KetchupApp, name: &str) -> bool {
        let part = root(app, name);
        app.selection
            .select_occurrence(part.root_occurrence(), false);
        let mut harness = Harness::builder()
            .with_size(Vec2::new(1600.0, 1000.0))
            .build_state(|context, app: &mut &mut KetchupApp| app.ui(context), app);
        harness.run_steps(3);
        let line = harness.state().catalog.text("part-not-described");
        harness.query_by_label(&line).is_some()
    }

    #[test]
    fn a_part_nothing_is_said_of_is_told_to_be_so() {
        let mut app = described(
            "box(\"plain\", (20, 30, 40), at=(100, 0, 0))\n\
             describe(box(\"titled\", (20, 30, 40), at=(200, 0, 0)), title=\"Noha\")\n",
        );
        assert!(!told_undescribed(&mut app, "zapadka_1"));
        assert!(told_undescribed(&mut app, "plain"));
        assert!(told_undescribed(&mut app, "titled"), "a title alone");
        // A typed note says it.
        let plain = root(&app, "plain");
        assert!(app.set_viewer_occurrence_note(&plain, "Podpera"));
        assert!(!told_undescribed(&mut app, "plain"));
        assert!(app.set_viewer_occurrence_note(&plain, ""));
        assert!(told_undescribed(&mut app, "plain"));

        // While a detached program is being read, it is not known yet.
        let program = (app.document.current_rule_program().expect("program")).clone();
        let evaluation = crate::program_evaluation::ProgramEvaluations::evaluate_for_test(&program);
        let held = app.program_evaluations.hold(&program);
        scale(&mut app, "titled");
        assert!(!told_undescribed(&mut app, "plain"));
        held.send(evaluation).expect("evaluation");
        assert!(told_undescribed(&mut app, "plain"));
        assert!(!told_undescribed(&mut app, "zapadka_1"));
    }

    #[test]
    fn every_part_of_the_cabinet_example_says_what_it_is_for() {
        let mut app = app(include_str!("../../../../examples/programs/cabinet.star"));
        let snapshot = app.document.current();
        let names = (snapshot.occurrences().map(|part| part.name().to_owned())).collect::<Vec<_>>();
        assert_eq!(names.len(), 7, "{names:?}");
        for name in names {
            assert!(app.part_card(&root(&app, &name)).title.is_some(), "{name}");
            assert!(!told_undescribed(&mut app, &name), "{name}");
        }
    }

    /// A bought part nothing is said of is told by what it is ordered as, by a title when it has
    /// one.
    #[test]
    fn a_bought_part_without_a_title_is_told_by_its_designation() {
        const DESIGNATION: &str = "ISO 4017 M8x40";
        let mut app = app(&format!(
            "bolt(\"skrutka\", \"M8\", 40)\n\
             describe(bolt(\"druha\", \"M8\", 40, at=(50, 0, 0)), title=\"{TITLE}\", note=\"{NOTE}\")\n\
             box(\"plain\", (20, 30, 40), at=(100, 0, 0))\n"
        ));
        let check = |app: &mut KetchupApp, when: &str| {
            for (name, designation, title, undescribed) in [
                ("skrutka", 1, 0, 1),
                ("druha", 0, 1, 0),
                ("plain", 0, 0, 1),
            ] {
                let part = root(app, name);
                (app.selection).select_occurrence(part.root_occurrence(), false);
                let card = crate::live_bridge::LiveBridge::selected_context(app)["card"].clone();
                let bought = (name != "plain").then_some(DESIGNATION);
                assert_eq!(card["designation"], serde_json::json!(bought), "{when}");
                let mut harness = Harness::builder()
                    .with_size(Vec2::new(1600.0, 1000.0))
                    .build_state(
                        |context, app: &mut &mut KetchupApp| app.ui(context),
                        &mut *app,
                    );
                harness.run_steps(3);
                let line = harness.state().catalog.text("part-not-described");
                assert_eq!(
                    [DESIGNATION, TITLE, &line]
                        .map(|line| harness.query_all_by_label(line).count()),
                    [designation, title, undescribed],
                    "{name} {when}"
                );
            }
        };
        check(&mut app, "owned by the program");
        scale(&mut app, "plain");
        assert!(app.document.current_rule_program().is_none());
        check(&mut app, "detached");
        let folder = tempfile::tempdir().expect("folder");
        let path = folder.path().join("card.ketchup");
        assert!(app.save_document_to(&path), "{}", app.digest);
        drop(app);
        let mut opened = KetchupApp::new();
        assert!(opened.open_document_from(&path), "{}", opened.digest);
        check(&mut opened, "after opening the file");
    }

    fn clicked(name: &str) -> String {
        KetchupApp::new().catalog.format(
            "selection-clicked-part",
            &BTreeMap::from([("name", name.to_owned())]),
        )
    }

    /// Clicks the part named `name` in the viewport and gives what the card then shows.
    fn click<'a>(app: &'a mut KetchupApp, name: &str) -> Harness<'a, &'a mut KetchupApp> {
        let snapshot = app.document.current();
        let part = (snapshot.scene_query().into_iter())
            .find(|part| {
                ketchup_application::rule_program_part_name(&snapshot, &part.instance_path)
                    .as_deref()
                    == Some(name)
            })
            .expect(name);
        let target = SelectionId {
            definition_id: part.definition_id,
            instance_path: part.instance_path.clone(),
            element: ElementId::Face {
                axis: Axis::Z,
                side: Side::Maximum,
            },
        };
        app.select_from_viewport(Some(target), false);
        let (clicked, _) = app.selection.clicked.as_ref().expect("a part of an object");
        assert_eq!(clicked.instance_path, part.instance_path);
        let mut harness = Harness::builder()
            .with_size(Vec2::new(1600.0, 1000.0))
            .build_state(|context, app: &mut &mut KetchupApp| app.ui(context), app);
        harness.run_steps(3);
        harness
    }

    #[test]
    fn a_click_on_a_part_of_a_group_shows_its_title_and_note() {
        let mut app = described(
            "b = box(\"plain\", (20, 30, 40), at=(20, 0, 0))\ngroup(\"celok\", [a, b])\n",
        );
        let harness = click(&mut app, "zapadka_1");
        let group = harness.state().selection.single_group().expect("group");
        assert!(harness.query_by_label(&clicked("zapadka_1")).is_some());
        assert!(harness.query_by_label(TITLE).is_some());
        assert!(harness.query_by_label(NOTE).is_some());
        drop(harness);
        let mut harness = click(&mut app, "plain");
        assert!(harness.query_by_label(&clicked("plain")).is_some());
        assert!(harness.query_by_label(TITLE).is_none());
        assert!(harness.query_by_label(NOTE).is_none());
        let undescribed = harness.state().catalog.text("part-not-described");
        assert!(harness.query_by_label(&undescribed).is_some());
        // Selected from the list, no one part of the group was pointed at.
        harness.state_mut().select_group(group);
        harness.run_steps(3);
        assert!(harness.query_by_label(&clicked("plain")).is_none());
    }

    #[test]
    fn a_click_on_a_part_of_a_component_shows_its_title_and_note() {
        let mut app = described(
            "b = box(\"plain\", (20, 30, 40), at=(20, 0, 0))\n\
             component(\"celok\", [a, b])\ninstance(\"druhy\", \"celok\", at=(100, 0, 0))\n",
        );
        let harness = click(&mut app, "druhy/zapadka_1");
        assert!(
            harness
                .query_by_label(&clicked("druhy/zapadka_1"))
                .is_some()
        );
        assert!(harness.query_by_label(TITLE).is_some());
        assert!(harness.query_by_label(NOTE).is_some());
        let undescribed = harness.state().catalog.text("part-not-described");
        let told =
            |harness: &Harness<&mut KetchupApp>| harness.query_all_by_label(&undescribed).count();
        assert_eq!(told(&harness), 0, "the clicked part is described");
        drop(harness);
        let mut harness = click(&mut app, "druhy/plain");
        assert!(harness.query_by_label(TITLE).is_none());
        assert_eq!(told(&harness), 1, "said of the clicked part only");
        // Selected from the list, no one part of the component was pointed at.
        let component = root(harness.state(), "druhy");
        (harness.state_mut().selection).select_occurrence(component.root_occurrence(), false);
        harness.run_steps(3);
        assert!(harness.query_by_label(&clicked("druhy/plain")).is_none());
        assert_eq!(told(&harness), 0, "a component is no part");
        assert!((harness.state_mut()).set_viewer_occurrence_note(&component, "Celá zostava"));
        harness.run_steps(3);
        assert!(harness.query_by_label("Celá zostava").is_some());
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

    /// Scales the part named `name` by hand, which no program can write.
    fn scale(app: &mut KetchupApp, name: &str) {
        let id = root(app, name).root_occurrence();
        let snapshot = app.document.current();
        let transform = snapshot.occurrence(id).expect(name).transform();
        let twice = Transform::from_matrix([
            2.0, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ])
        .expect("scale");
        app.apply_batch_with_work_recovery(&CommandBatch::new(vec![
            CanonicalCommand::SetOccurrenceTransform {
                id,
                transform: transform.compose(twice),
            },
        ]))
        .expect("scaled");
    }

    #[test]
    fn a_part_keeps_its_title_and_note_when_an_edit_of_another_detaches_the_program() {
        let mut app = described("box(\"plain\", (20, 30, 40), at=(100, 0, 0))\n");
        let part = root(&app, "zapadka_1");
        let card = PartCard {
            title: Some(TITLE.to_owned()),
            designation: None,
            notes: vec![NOTE.to_owned()],
        };
        assert_eq!(app.part_card(&part), card);
        scale(&mut app, "plain");
        assert!(app.document.current_rule_program().is_none());
        assert_eq!(root(&app, "zapadka_1"), part);
        assert_eq!(app.part_card(&part), card, "after the edit");
        let exported = |app: &KetchupApp| {
            let viewport = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));
            let paths = [part.clone(), root(app, "plain")];
            let data = app.viewer_source_data(&paths, &[], viewport);
            let mut occurrences = data.expect("source data").occurrences;
            let item = occurrences.remove(&part).expect("described part");
            assert!(occurrences.is_empty(), "nothing is said of the other part");
            (item.title, item.note)
        };
        let told = (Some(TITLE.to_owned()), Some(NOTE.to_owned()));
        assert_eq!(exported(&app), told);

        // More edits than Undo steps back over: the program is out of the history.
        for _ in 0..=ketchup_model::tolerance::limits::UNDO_REVISIONS {
            scale(&mut app, "plain");
        }
        assert!(app.document.detached_rule_program().is_none());
        assert_eq!(app.part_card(&part), card, "after many edits");

        let folder = tempfile::tempdir().expect("folder");
        let path = folder.path().join("card.ketchup");
        assert!(app.save_document_to(&path), "{}", app.digest);
        drop(app);
        let mut opened = KetchupApp::new();
        assert!(opened.open_document_from(&path), "{}", opened.digest);
        assert!(opened.document.current_rule_program().is_none());
        assert_eq!(opened.part_card(&part), card, "after opening the file");
        assert_eq!(exported(&opened), told);
        assert!(opened.set_viewer_occurrence_note(&part, "Len táto"));
        assert_eq!(opened.part_card(&part).notes, ["Len táto"]);
    }

    #[test]
    fn a_file_saved_right_after_the_detaching_edit_keeps_the_titles() {
        let mut app = described("box(\"plain\", (20, 30, 40), at=(100, 0, 0))\n");
        let part = root(&app, "zapadka_1");
        scale(&mut app, "plain");
        let folder = tempfile::tempdir().expect("folder");
        let path = folder.path().join("card.ketchup");
        assert!(app.save_document_to(&path), "{}", app.digest);
        drop(app);
        let mut opened = KetchupApp::new();
        assert!(opened.open_document_from(&path), "{}", opened.digest);
        assert!(opened.part_cards_to_read().is_none(), "nothing to evaluate");
        assert_eq!(opened.part_card(&part).title.as_deref(), Some(TITLE));
    }

    #[test]
    fn the_card_says_that_a_detached_program_is_still_being_read() {
        let mut app = described("box(\"plain\", (20, 30, 40), at=(100, 0, 0))\n");
        let part = root(&app, "zapadka_1");
        let program = app
            .document
            .current_rule_program()
            .expect("program")
            .clone();
        let evaluation = crate::program_evaluation::ProgramEvaluations::evaluate_for_test(&program);
        let held = app.program_evaluations.hold(&program);
        scale(&mut app, "plain");
        let pending = app.catalog.text("part-card-pending");
        assert_eq!(app.part_card(&part).title, None);
        assert_eq!(app.part_card(&part).notes, [pending]);
        held.send(evaluation).expect("evaluation");
        assert_eq!(app.part_card(&part).title.as_deref(), Some(TITLE));
        assert_eq!(app.part_card(&part).notes, [NOTE]);
    }

    /// Review run 1892: after Open, Undo or Redo the program owns the parts while it is still
    /// being evaluated, and a click told neither what the part is nor why not.
    #[test]
    fn the_card_says_that_the_program_of_the_model_is_still_being_read_or_no_longer_runs() {
        let component = "b = box(\"plain\", (20, 30, 40), at=(20, 0, 0))\n\
             component(\"celok\", [a, b])\ninstance(\"druhy\", \"celok\", at=(100, 0, 0))\n";
        let mut told = Vec::new();
        let mut expected = Vec::new();
        for (case, more) in [("a part", ""), ("a part of a component", component)] {
            for runs in [true, false] {
                let mut app = described(more);
                let program = (app.document.current_rule_program().expect("program")).clone();
                let mut evaluated = program.clone();
                if !runs {
                    evaluated.source.push_str("fail(\"koniec\")\n");
                }
                let evaluation =
                    crate::program_evaluation::ProgramEvaluations::evaluate_for_test(&evaluated);
                assert_eq!(evaluation.is_ok(), runs);
                let [pending, failed, undescribed] = [
                    "part-card-pending",
                    "part-card-failed",
                    "part-not-described",
                ]
                .map(|key| app.catalog.text(key));
                let held = app.program_evaluations.hold(&program);
                let mut harness = if more.is_empty() {
                    let part = root(&app, "zapadka_1").root_occurrence();
                    app.selection.select_occurrence(part, false);
                    let mut harness = Harness::builder()
                        .with_size(Vec2::new(1600.0, 1000.0))
                        .build_state(
                            |context, app: &mut &mut KetchupApp| app.ui(context),
                            &mut app,
                        );
                    harness.run_steps(3);
                    harness
                } else {
                    click(&mut app, "druhy/zapadka_1")
                };
                let lines = |harness: &Harness<&mut KetchupApp>| {
                    [TITLE, NOTE, &pending, &failed, &undescribed]
                        .map(|line| harness.query_all_by_label(line).count())
                };
                assert!(harness.state().document.current_rule_program().is_some());
                told.push((case, runs, "held", lines(&harness)));
                expected.push((case, runs, "held", [0, 0, 1, 0, 0]));
                held.send(evaluation).expect("evaluation");
                harness.run_steps(3);
                told.push((case, runs, "done", lines(&harness)));
                let done = if runs {
                    [1, 1, 0, 0, 0]
                } else {
                    [0, 0, 0, 1, 0]
                };
                expected.push((case, runs, "done", done));
            }
        }
        assert_eq!(told, expected);
    }

    #[test]
    fn a_program_applied_again_replaces_the_kept_titles() {
        let mut app = described("box(\"plain\", (20, 30, 40), at=(100, 0, 0))\n");
        let part = root(&app, "zapadka_1");
        let mut program = app
            .document
            .current_rule_program()
            .expect("program")
            .clone();
        scale(&mut app, "plain");
        assert_eq!(app.part_card(&part).title.as_deref(), Some(TITLE));
        assert!(app.undo());
        program.source = program.source.replace(TITLE, "Nová západka");
        app.apply_program_source(program, true).expect("renamed");
        scale(&mut app, "plain");
        assert_eq!(root(&app, "zapadka_1"), part);
        assert_eq!(app.part_card(&part).title.as_deref(), Some("Nová západka"));
    }

    #[test]
    fn a_part_drawn_under_the_id_of_a_deleted_one_does_not_take_over_its_title() {
        let mut app = app(&format!(
            "box(\"plain\", (20, 30, 40), at=(100, 0, 0))\n\
             describe(box(\"zapadka_1\", (20, 30, 40)), title=\"{TITLE}\")\n"
        ));
        let part = root(&app, "zapadka_1");
        let id = part.root_occurrence();
        scale(&mut app, "plain");
        let title = |app: &KetchupApp| app.part_card(&part).title;
        assert_eq!(title(&app).as_deref(), Some(TITLE));
        let edit = |app: &mut KetchupApp, command| {
            app.apply_batch_with_work_recovery(&CommandBatch::new(vec![command]))
                .expect("edit");
        };
        edit(&mut app, CanonicalCommand::DeleteOccurrence { id });
        let snapshot = app.document.current();
        let plain = snapshot.occurrences().next().expect("plain");
        edit(
            &mut app,
            CanonicalCommand::CreateOccurrence {
                id,
                definition_id: plain.definition_id(),
                name: "druhy".to_owned(),
                transform: plain.transform(),
                parent: None,
                tags: BTreeSet::new(),
                visible: true,
            },
        );
        assert_eq!(root(&app, "druhy"), part);
        assert_eq!(title(&app), None);
        assert!(app.undo() && app.undo());
        assert_eq!(title(&app).as_deref(), Some(TITLE));
        assert!(app.redo() && app.redo());
        assert_eq!(title(&app), None);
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
