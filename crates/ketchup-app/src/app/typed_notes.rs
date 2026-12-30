//! The notes typed for a part or for every copy of it are kept by its number, and a part made
//! later can get the number of one that is gone. At the step that makes it the note there is set
//! aside; Undo of that step brings it back and sets aside the one typed since, Redo the other
//! way round. They are kept beside the model for as long as those steps are.
use super::moved_parts::rebased;
use super::viewer_settings::ViewerSettings;
use crate::*;
use serde::{Deserialize, Serialize};

const PATH: &str = "typed-notes-v1.json";

/// What a note is typed for.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
enum Owner {
    /// Every copy of a component.
    Component(u64),
    Part(InstancePath),
}

#[derive(Serialize, Deserialize)]
struct SetAside {
    /// The revision that made the owner anew.
    step: u64,
    owner: Owner,
    note: String,
}

impl Owner {
    fn is_in(&self, snapshot: &Snapshot) -> bool {
        match self {
            Self::Component(id) => snapshot.definition(DefinitionId(*id)).is_some(),
            Self::Part(path) => snapshot.resolve_instance_path(path).is_ok(),
        }
    }

    /// Its name in the program that made `snapshot`.
    fn name(&self, snapshot: &Snapshot) -> Option<String> {
        match self {
            Self::Component(id) => {
                let definition = snapshot.definition(DefinitionId(*id))?;
                Some(definition.name().to_owned())
            }
            Self::Part(path) => ketchup_application::rule_program_part_name(snapshot, path),
        }
    }

    /// Puts `note` in the place of its note and gives that one.
    fn replace_note(&self, settings: &mut ViewerSettings, note: Option<String>) -> Option<String> {
        match self {
            Self::Component(id) => {
                let was = settings.definition_notes.remove(id);
                settings
                    .definition_notes
                    .extend(note.map(|note| (*id, note)));
                was
            }
            Self::Part(path) => {
                let notes = &mut settings.occurrence_notes;
                let at = notes.iter().position(|(other, _)| other == path);
                let was = at.map(|at| notes.remove(at).1);
                notes.extend(note.map(|note| (path.clone(), note)));
                notes.sort_by(|a, b| a.0.cmp(&b.0));
                was
            }
        }
    }
}

/// The notes of the components made since `before`, each of the one its parts were of, and those
/// of the parts `moved` since. One made of nothing has none.
fn carried_notes(
    before: &Snapshot,
    after: &Snapshot,
    moved: &BTreeMap<InstancePath, InstancePath>,
    settings: &ViewerSettings,
) -> BTreeMap<Owner, String> {
    let mut carried = BTreeMap::new();
    for (path, note) in &settings.occurrence_notes {
        // Of a part and what holds it, the innermost.
        let to = (path.prefixes().rev()).find_map(|from| rebased(path, &from, moved.get(&from)?));
        if let Some(to) = to {
            carried.insert(Owner::Part(to), note.clone());
        }
    }
    if settings.definition_notes.is_empty() {
        return carried;
    }
    for part in after.occurrences() {
        if before.definition(part.definition_id()).is_none()
            && let Some(was) = before.occurrence(part.id())
            && was.name() == part.name()
        {
            let note = settings.definition_note(was.definition_id());
            if !note.is_empty() {
                (carried.entry(Owner::Component(part.definition_id().0)))
                    .or_insert_with(|| note.to_owned());
            }
        }
    }
    carried
}

impl KetchupApp {
    /// Brings the typed notes up to one step from `before`: an edit just made, Undo or Redo.
    pub(super) fn typed_notes_follow_step(
        &mut self,
        before: &Snapshot,
        moved: &BTreeMap<InstancePath, InstancePath>,
        made: bool,
    ) {
        let after = self.document.current();
        let undone = after.revision_id() < before.revision_id();
        let (older, newer) = if undone {
            (&after, before)
        } else {
            (before, &after)
        };
        let step = newer.revision_id();
        if step == older.revision_id() {
            return;
        }
        let mut settings = match self.stored_viewer_settings() {
            Ok(settings) => settings,
            Err(error) => {
                ketchup_rejection::log!("the typed notes do not follow the edit: {error}");
                return;
            }
        };
        let mut aside = (self.kept_entry::<Vec<SetAside>>(PATH).into_iter())
            .flatten()
            .collect::<Vec<_>>();
        let changed = made && self.set_aside_follows_edit(&mut aside, before, step);
        let mut carried = if made {
            carried_notes(before, &after, moved, &settings)
        } else {
            BTreeMap::new()
        };
        let owners = (settings.definition_notes.keys().copied())
            .map(Owner::Component)
            .chain((settings.occurrence_notes.iter()).map(|(path, _)| Owner::Part(path.clone())))
            .chain((aside.iter().filter(|kept| kept.step == step)).map(|kept| kept.owner.clone()))
            .chain(carried.keys().cloned())
            .filter(|owner| !owner.is_in(older) && owner.is_in(newer))
            .filter(|owner| !(made && self.program_brought_back(owner, before, &after)))
            .collect::<BTreeSet<_>>();
        if owners.is_empty() {
            if changed {
                self.store_kept(PATH, &aside);
            }
            return;
        }
        for owner in owners {
            let kept = (aside.iter()).position(|kept| kept.step == step && kept.owner == owner);
            let note = carried
                .remove(&owner)
                .or_else(|| kept.map(|at| aside.swap_remove(at).note));
            if let Some(note) = owner.replace_note(&mut settings, note) {
                aside.push(SetAside { step, owner, note });
            }
        }
        if self.store_viewer_settings(settings) {
            self.store_kept(PATH, &aside);
        }
    }

    /// Drops from `aside` the notes no Undo or Redo reaches after the edit from `before` that is
    /// `step` now, and gives that step those of the one it replaces; `true` when it did either.
    fn set_aside_follows_edit(
        &self,
        aside: &mut Vec<SetAside>,
        before: &Snapshot,
        step: u64,
    ) -> bool {
        let edited = before.revision_id();
        let mut history = self
            .document
            .revision_history()
            .map(|revision| revision.id());
        let first = history.next();
        // A typed size draws the last shape again in place of the step that drew it.
        let replaced = first != Some(edited) && !history.any(|id| id == edited);
        let count = aside.len();
        // A file opens without its Undo history, and the next edit gets the number of a step
        // undone before it was saved.
        aside.retain(|kept| kept.step <= edited && first.is_some_and(|first| kept.step > first));
        let mut changed = aside.len() != count;
        for kept in aside
            .iter_mut()
            .filter(|kept| replaced && kept.step == edited)
        {
            kept.step = step;
            changed = true;
        }
        changed
    }

    /// Whether the edit from `before` only set other values of the program, and `owner` is what
    /// it was when it was there last: a part switched off and on again is the same part.
    fn program_brought_back(&self, owner: &Owner, before: &Snapshot, after: &Snapshot) -> bool {
        let earlier = || {
            (self.document.revision_history())
                .filter(|revision| revision.id() <= before.revision_id())
        };
        let was = earlier()
            .last()
            .and_then(|revision| revision.rule_program());
        let (Some(was), Some(now)) = (was, self.document.current_rule_program()) else {
            return false;
        };
        let name = owner.name(after);
        name.is_some()
            && was.source == now.source
            && (earlier().filter_map(|revision| owner.name(revision.snapshot()))).last() == name
    }
}

#[cfg(test)]
mod tests {
    use crate::app::feature_card::{app, join_by_hand};
    use crate::drawn_shape::tests::evaluate_exact;
    use crate::*;

    const PARTS: &str =
        "box(\"kryt\", (100, 60, 10))\nbox(\"packa\", (20, 10, 15), at=(70, 10, 10))\n";
    const FIRST: &str = "Chráni svorky.";
    const SECOND: &str = "Podpera.";

    fn root(app: &KetchupApp, name: &str) -> InstancePath {
        let snapshot = app.document.current();
        let mut parts = snapshot.occurrences();
        InstancePath::root(parts.find(|part| part.name() == name).expect(name).id())
    }

    /// Draws a rectangle with the tool and gives its part.
    fn draw(app: &mut KetchupApp, x: f64) -> InstancePath {
        let before = app.document.current();
        let corners = [Vec3::new(x, 0.0, 0.0), Vec3::new(x + 30.0, 20.0, 0.0)];
        assert!(
            app.complete_rectangle_sketch(corners[0], corners[1]),
            "{}",
            app.digest
        );
        let after = app.document.current();
        let mut parts = after.occurrences();
        let drawn = parts.find(|part| before.occurrence(part.id()).is_none());
        InstancePath::root(drawn.expect("drawn").id())
    }

    /// Types `note` for the part at `path` alone, or for every copy of it.
    fn note(app: &mut KetchupApp, path: &InstancePath, every: bool, note: &str) {
        let id = (app.document.current().occurrence(path.root_occurrence()))
            .expect("part")
            .definition_id();
        assert!(if every {
            app.set_viewer_definition_note(id, note)
        } else {
            app.set_viewer_occurrence_note(path, note)
        });
    }

    fn told(app: &KetchupApp, path: &InstancePath) -> Vec<String> {
        app.part_card(path).notes
    }

    fn delete(app: &mut KetchupApp, path: &InstancePath) {
        (app.selection).select_occurrence(path.root_occurrence(), false);
        app.dispatch_command(AppCommand::Delete);
        let left = app.document.current();
        assert!(left.occurrence(path.root_occurrence()).is_none());
    }

    /// Review run 1957: only the note for every copy was kept from the part drawn next.
    #[test]
    fn a_part_drawn_after_undo_does_not_take_over_the_note_of_the_undone_one() {
        for detached in [false, true] {
            let mut app = app(PARTS);
            if detached {
                join_by_hand(&mut app, "kryt", "packa");
            }
            assert_eq!(app.document.current_rule_program().is_none(), detached);
            let undone = draw(&mut app, 200.0);
            note(&mut app, &undone, false, FIRST);
            assert_eq!(told(&app, &undone), [FIRST]);
            assert!(app.undo());
            let drawn = draw(&mut app, 300.0);
            assert_eq!(drawn, undone, "the number is used again");
            assert_eq!(told(&app, &drawn), Vec::<String>::new(), "{detached}");
        }
    }

    #[test]
    fn a_part_drawn_after_union_does_not_take_over_the_note_of_the_one_used_up() {
        let mut app = app(PARTS);
        let used = root(&app, "packa");
        note(&mut app, &used, false, FIRST);
        join_by_hand(&mut app, "kryt", "packa");
        let drawn = draw(&mut app, 200.0);
        assert_eq!(drawn, used, "the number is used again");
        assert_eq!(told(&app, &drawn), Vec::<String>::new());
        assert!(app.undo() && app.undo());
        evaluate_exact(&mut app);
        assert_eq!(told(&app, &used), [FIRST]);
    }

    /// Undo and Redo give each of the two parts of one number its own note.
    #[test]
    fn undo_and_redo_tell_each_part_of_one_number_its_own_note() {
        for every in [false, true] {
            for (first, second) in [(FIRST, SECOND), (FIRST, ""), ("", SECOND)] {
                let case = format!("every {every}, {first:?}, {second:?}");
                let notes = |note: &str| {
                    let note = (!note.is_empty()).then(|| note.to_owned());
                    note.into_iter().collect::<Vec<_>>()
                };
                let mut app = app(PARTS);
                let part = draw(&mut app, 200.0);
                note(&mut app, &part, every, first);
                delete(&mut app, &part);
                assert_eq!(draw(&mut app, 300.0), part, "the number is used again");
                assert_eq!(told(&app, &part), notes(""), "{case}: drawn");
                note(&mut app, &part, every, second);
                for time in 1..=2 {
                    assert!(app.undo() && app.undo(), "{case}: {}", app.digest);
                    assert_eq!(told(&app, &part), notes(first), "{case}: Undo {time}");
                    assert!(app.redo() && app.redo(), "{case}: {}", app.digest);
                    assert_eq!(told(&app, &part), notes(second), "{case}: Redo {time}");
                }
                // An edit after Undo leaves the part drawn second out of the history.
                assert!(app.undo() && app.undo(), "{case}: {}", app.digest);
                draw(&mut app, 400.0);
                assert_eq!(told(&app, &part), notes(first), "{case}: went on");
            }
        }
    }

    /// A file holds no Undo history: its next step gets the number of one undone before saving.
    #[test]
    fn a_part_drawn_after_opening_does_not_get_the_note_of_an_undone_one() {
        for every in [false, true] {
            for first in [FIRST, ""] {
                let case = format!("every {every}, {first:?}");
                let mut app = app(PARTS);
                let part = draw(&mut app, 200.0);
                note(&mut app, &part, every, first);
                delete(&mut app, &part);
                assert_eq!(draw(&mut app, 300.0), part, "the number is used again");
                note(&mut app, &part, every, SECOND);
                let undone = app.document_revision();
                assert!(app.undo(), "{case}: {}", app.digest);
                let folder = tempfile::tempdir().expect("folder");
                let file = folder.path().join("notes.ketchup");
                assert!(app.save_document_to(&file), "{}", app.digest);
                drop(app);
                let mut opened = KetchupApp::new();
                assert!(opened.open_document_from(&file), "{}", opened.digest);
                assert!(!opened.can_undo());
                assert_eq!(draw(&mut opened, 400.0), part, "the number is used again");
                assert_eq!(opened.document_revision(), undone, "so is the step");
                assert_eq!(told(&opened, &part), Vec::<String>::new(), "{case}: drawn");
                assert!(opened.undo() && opened.redo(), "{case}: {}", opened.digest);
                assert_eq!(told(&opened, &part), Vec::<String>::new(), "{case}: Redo");
            }
        }
    }

    /// A size typed after drawing makes the step that drew the part again under a new number.
    #[test]
    fn undo_of_a_part_drawn_with_a_typed_size_gives_the_other_its_note_back() {
        for every in [false, true] {
            let mut app = app(PARTS);
            let part = draw(&mut app, 200.0);
            note(&mut app, &part, every, FIRST);
            delete(&mut app, &part);
            app.active_tool = ActiveTool::Rectangle;
            let corners = [Vec3::new(300.0, 0.0, 0.0), Vec3::new(330.0, 20.0, 0.0)];
            app.gesture.sketch.start = Some(corners[0]);
            app.mark_sketch_source();
            assert!(
                app.finish_shape(Some(corners[1]), |app| {
                    app.complete_rectangle_sketch(corners[0], corners[1])
                }),
                "{}",
                app.digest
            );
            let steps = app.document.visible_undo_steps();
            app.value_box.input = "40;50".to_owned();
            assert!(app.apply_typed_drawing(), "{}", app.digest);
            assert_eq!(app.document.visible_undo_steps(), steps, "one step");
            assert_eq!(told(&app, &part), Vec::<String>::new(), "every {every}");
            assert!(app.undo() && app.undo(), "{}", app.digest);
            assert_eq!(told(&app, &part), [FIRST], "every {every}");
        }
    }

    /// Review run 1959: the copy kept for a crash was written with the edit, before the notes
    /// followed it, and nothing wrote it again.
    #[test]
    fn work_recovered_after_a_crash_tells_the_notes_the_window_told() {
        for on_thread in [false, true] {
            let mut app = app(PARTS);
            let (kept, used) = (root(&app, "kryt"), root(&app, "packa"));
            note(&mut app, &kept, true, FIRST);
            note(&mut app, &used, false, SECOND);
            let folder = tempfile::tempdir().expect("folder");
            let file = folder.path().join("notes.ketchup");
            assert!(app.save_document_to(&file), "{}", app.digest);
            join_by_hand(&mut app, "kryt", "packa");
            if on_thread {
                // The next edit does not wait for a copy still being written.
                app.file.activity.context = Some(egui::Context::default());
                app.start_background_checkpoint();
                assert!(app.file.activity.checkpointing.is_some());
            }
            let drawn = draw(&mut app, 200.0);
            assert_eq!(drawn, used, "the number is used again");
            assert_eq!(told(&app, &kept), [FIRST]);
            assert_eq!(told(&app, &drawn), Vec::<String>::new());
            // As the next frame does.
            app.settle_background_checkpoint(true);
            app.refresh_work_recovery_checkpoint();
            drop(app);
            let mut opened = KetchupApp::new();
            assert!(opened.open_document_from(&file), "{}", opened.digest);
            assert!(opened.file.recovery_open.is_some(), "{}", opened.digest);
            let case = format!("on a thread {on_thread}");
            assert!(
                !told(&opened, &drawn).contains(&SECOND.to_owned()),
                "{case}: drawn"
            );
            assert!(
                told(&opened, &kept).contains(&FIRST.to_owned()),
                "{case}: joined"
            );
        }
    }

    /// Review run 1961: a note typed letter by letter changes no revision, so the copy kept
    /// for a crash stayed at its first letter, or without it after an edit.
    #[test]
    fn work_recovered_after_a_crash_tells_the_whole_typed_note() {
        let mut recovered = Vec::new();
        for (every, edited) in [(false, false), (true, false), (false, true), (true, true)] {
            let case = format!("every {every}, after an edit {edited}");
            let mut app = app(PARTS);
            evaluate_exact(&mut app);
            let folder = tempfile::tempdir().expect("folder");
            let file = folder.path().join("notes.ketchup");
            assert!(app.save_document_to(&file), "{}", app.digest);
            let mut harness = egui_kittest::Harness::builder()
                .with_size(Vec2::new(1600.0, 1200.0))
                .build_state(|context, app: &mut KetchupApp| app.ui(context), app);
            harness.step();
            let part = if edited {
                draw(harness.state_mut(), 200.0)
            } else {
                root(harness.state(), "kryt")
            };
            harness.step();
            for typed in ["C", "Chráni", FIRST] {
                note(harness.state_mut(), &part, every, typed);
                harness.step();
            }
            assert_eq!(told(harness.state(), &part), [FIRST], "{case}");
            crate::tests::shell::step_until(
                &mut harness,
                std::time::Duration::from_secs(60),
                "the copy was not written",
                |app| {
                    app.viewer_prep.recovery_behind.is_none()
                        && app.file.activity.checkpointing.is_none()
                },
            );
            drop(harness);
            let mut opened = KetchupApp::new();
            assert!(opened.open_document_from(&file), "{}", opened.digest);
            assert!(opened.file.recovery_open.is_some(), "{}", opened.digest);
            // The card also says that the program is still being read, before a shared note.
            let mut notes = told(&opened, &part).into_iter();
            recovered.push(notes.find(|note| FIRST.starts_with(note.as_str())));
        }
        assert_eq!(recovered, vec![Some(FIRST.to_owned()); 4]);
    }

    /// Sets which of the parts `kryt` and `packa` the program makes.
    fn switch(app: &mut KetchupApp, lid: f64, lever: f64) {
        let mut program = (app.document.current_rule_program().expect("program")).clone();
        program.overrides = BTreeMap::from([("lid".to_owned(), lid), ("lever".to_owned(), lever)]);
        app.apply_program_source(program, true).expect("switched");
    }

    #[test]
    fn a_part_switched_off_and_on_keeps_its_note_and_another_does_not_get_it() {
        for every in [false, true] {
            let mut app = app(
                "LID = param(\"lid\", 1, unit=\"\")\nLEVER = param(\"lever\", 0, unit=\"\")\n\
                 box(\"doska\", (100, 60, 10))\n\
                 def more():\n    if LID > 0:\n        box(\"kryt\", (20, 30, 40), at=(200, 0, 0))\n    \
                 if LEVER > 0:\n        box(\"packa\", (20, 10, 15), at=(300, 0, 0))\n\nmore()\n",
            );
            let lid = root(&app, "kryt");
            note(&mut app, &lid, every, FIRST);
            switch(&mut app, 0.0, 0.0);
            switch(&mut app, 1.0, 0.0);
            assert_eq!(root(&app, "kryt"), lid, "the number is used again");
            assert_eq!(
                told(&app, &lid),
                [FIRST],
                "every {every}: switched on again"
            );
            switch(&mut app, 0.0, 0.0);
            switch(&mut app, 0.0, 1.0);
            assert_eq!(root(&app, "packa"), lid, "the number is used again");
            assert_eq!(
                told(&app, &lid),
                Vec::<String>::new(),
                "every {every}: another"
            );
        }
    }
}
