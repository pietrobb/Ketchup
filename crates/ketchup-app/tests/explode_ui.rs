//! Explode (Ungroup on a component) in the window: the component becomes a group of its
//! parts where they stood, and pressed again the group frees them.

use crate::harness::{Shell, ctrl, ctrl_shift, shift};
use crate::object_selection_ui::{CABINET, HOLDER, INNER, OUTER, Scene, door, paths, root, side};
use crate::solids_by_hand::program_owns_the_document;
use eframe::egui::{Key, Modifiers};
use ketchup_app::AppCommand;
use ketchup_model::document::{CanonicalCommand, OccurrenceId, RuleProgramSource, Snapshot};
use std::collections::BTreeSet;

/// Where every single part stands, in order: components are left out, their parts are in.
fn places(snapshot: &Snapshot) -> Vec<[i64; 12]> {
    let mut places: Vec<_> = (snapshot.scene_query().into_iter())
        .filter(|part| {
            let definition = snapshot.definition(part.definition_id).unwrap();
            definition.local_occurrence_ids().is_empty()
        })
        .map(|part| {
            let matrix = part.transform.matrix();
            std::array::from_fn(|index| (matrix[index] * 1000.0).round() as i64)
        })
        .collect();
    places.sort_unstable();
    places
}

/// The document of the program `source` seen from above, its parts with exact solids.
pub(crate) fn program_window(source: &str) -> Shell {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("program.ketchup");
    let mut session = ketchup_application::DocumentSession::new(Default::default());
    let program = RuleProgramSource {
        variants: Default::default(),
        file_name: "table.star".into(),
        source: source.into(),
        overrides: Default::default(),
    };
    session.apply_rule_program(program, false).unwrap();
    session.save(&path, Default::default()).unwrap();
    let mut shell = Shell::new();
    assert!(shell.app_mut().open_document_path(&path));
    // The window keeps saving its recovery copy beside the file.
    std::mem::forget(directory);
    shell.show_exact_parts(2);
    shell.click_menu_command("menu-view", AppCommand::ViewTop);
    shell
}

fn parent(shell: &Shell, id: OccurrenceId) -> Option<ketchup_model::document::GroupId> {
    let snapshot = shell.app().document_snapshot();
    snapshot.occurrence(id).unwrap().parent()
}

#[test]
fn a_component_made_by_hand_explodes_and_the_group_frees_its_parts() {
    let mut scene = Scene::new(true);
    let before = places(&scene.snapshot());
    scene.open(&root(10));
    scene.click(&root(12), Modifiers::NONE);
    scene.click(&root(10), shift());
    scene.click_menu_command("menu-model", AppCommand::MakeComponent);
    let component = scene.selected();
    assert_eq!(component.len(), 1, "{}", scene.app().action_digest());
    let component = component.first().unwrap().root_occurrence();
    assert_eq!(parent(&scene, component), Some(OUTER));
    let made = scene.app().canonical_digest();
    let steps = scene.app().undo_step_count();

    // Clicked on a part of it, in the open group.
    let on_part = (scene.snapshot().scene_query().into_iter())
        .map(|part| part.instance_path)
        .find(|path| path.root_occurrence() == component && !path.is_root())
        .unwrap();
    scene.key(Key::Escape, Modifiers::NONE);
    scene.click(&on_part, Modifiers::NONE);
    assert_eq!(scene.selected(), BTreeSet::from([root(component.0)]));
    scene.key(Key::G, ctrl_shift());

    assert_eq!(places(&scene.snapshot()), before);
    let group = scene.groups();
    assert_eq!(group.len(), 1, "{}", scene.app().action_digest());
    assert_eq!(
        scene.snapshot().group(group[0]).unwrap().parent(),
        Some(OUTER)
    );
    assert!(scene.snapshot().occurrence(component).is_none());
    assert_eq!(scene.app().undo_step_count(), steps + 1);
    assert_eq!(scene.open_path(), "Outer");

    scene.key(Key::G, ctrl_shift());
    assert_eq!(places(&scene.snapshot()), before);
    assert!(scene.snapshot().group(group[0]).is_none());
    // The subgroup the component was made with is a group again, and what was freed is
    // selected.
    let freed = scene.groups();
    assert_eq!(freed.len(), 1);
    let inner = scene.snapshot().group(freed[0]).unwrap().name().to_owned();
    assert_eq!(inner, "Inner");
    assert_eq!(scene.selected().len(), 3);
    assert_eq!(scene.app().undo_step_count(), steps + 2);

    scene.key(Key::Z, ctrl());
    scene.key(Key::Z, ctrl());
    assert_eq!(scene.app().canonical_digest(), made);
}

/// The user named the group; as a component and as a group again it has that name.
#[test]
fn a_group_made_a_component_and_exploded_keeps_its_name() {
    let mut scene = Scene::new(true);
    let before = places(&scene.snapshot());
    let name = |scene: &Scene| {
        let group = *scene.groups().first()?;
        Some(scene.snapshot().group(group)?.name().to_owned())
    };
    scene.click(&root(10), Modifiers::NONE);
    let named = name(&scene);
    assert_eq!(named.as_deref(), Some("Outer"));
    scene.click_menu_command("menu-model", AppCommand::MakeComponent);
    let made = scene.selected().first().unwrap().root_occurrence();
    let snapshot = scene.snapshot();
    let made = snapshot.occurrence(made).unwrap();
    let shape = snapshot.definition(made.definition_id()).unwrap();
    assert_eq!([made.name(), shape.name()], ["Outer"; 2]);
    scene.key(Key::G, ctrl_shift());
    assert_eq!(name(&scene), named);
    assert_eq!(places(&scene.snapshot()), before);
}

/// Two copies, a group and a loose part selected together: one Undo step, and what can be
/// taken apart is.
#[test]
fn several_objects_are_taken_apart_in_one_step() {
    let loose = CanonicalCommand::SetOccurrenceParent {
        id: OccurrenceId(21),
        parent: None,
    };
    let mut scene = Scene::with(true, vec![loose]);
    let before = places(&scene.snapshot());
    let digest = scene.app().canonical_digest();
    let steps = scene.app().undo_step_count();
    scene.click(&door(20), Modifiers::NONE);
    scene.click(&side(21), shift());
    scene.click(&root(10), shift());
    scene.click(&root(14), shift());
    let at = scene.top(&root(14));
    scene.secondary_click_at(at);
    scene.click_command(AppCommand::Ungroup);

    let snapshot = scene.snapshot();
    assert_eq!(places(&snapshot), before);
    assert!(snapshot.definition(CABINET).is_none(), "no copy is left");
    assert!(snapshot.group(OUTER).is_none());
    assert_eq!(scene.app().undo_step_count(), steps + 1);
    let selected = scene.groups();
    assert!(selected.contains(&INNER), "{selected:?}");
    assert_eq!(selected.len(), 3, "{selected:?}");
    assert!(scene.selected().is_superset(&paths([10, 11, 12, 14])));
    scene.key(Key::Z, ctrl());
    assert_eq!(scene.app().canonical_digest(), digest);
}

#[test]
fn explode_works_in_an_open_group_and_says_why_it_does_not() {
    let mut scene = Scene::new(true);
    let before = places(&scene.snapshot());
    let reason = scene.catalog().text("command-unavailable-explode");
    scene.click(&root(14), Modifiers::NONE);
    scene.key(Key::G, ctrl_shift());
    assert_eq!(scene.app().action_digest(), reason);

    scene.open(&side(21));
    scene.click(&door(21), Modifiers::NONE);
    scene.key(Key::G, ctrl_shift());
    let group = scene.groups();
    assert_eq!(group.len(), 1);
    assert_eq!(
        scene.snapshot().group(group[0]).unwrap().parent(),
        Some(HOLDER)
    );
    assert_eq!(scene.open_path(), "Holder");
    assert_eq!(places(&scene.snapshot()), before);
    // The other copy stays a component.
    assert!(scene.snapshot().definition(CABINET).is_some());

    // In an open component nothing is exploded.
    scene.key(Key::Escape, Modifiers::NONE);
    scene.key(Key::Escape, Modifiers::NONE);
    scene.open(&side(20));
    scene.click(&side(20), Modifiers::NONE);
    let digest = scene.app().canonical_digest();
    scene.key(Key::G, ctrl_shift());
    assert_eq!(
        scene.app().action_digest(),
        scene.catalog().text("command-unavailable-open-component")
    );
    assert_eq!(scene.app().canonical_digest(), digest);
}

#[test]
fn a_component_of_a_program_explodes_and_detaches_it() {
    let source = "leg = box(\"leg\", (40, 40, 40))\n\
        top = box(\"top\", (60, 40, 40), at = (60, 0, 0))\n\
        table = component(\"table\", [group(\"legs\", [leg]), top])\n\
        instance(\"second\", table, at = (0, 200, 0))\n";
    let mut shell = program_window(source);
    let before = places(&shell.app().document_snapshot());
    assert_eq!(before.len(), 4);
    assert!(program_owns_the_document(&shell));
    let digest = shell.app().canonical_digest();
    let at = shell
        .app()
        .viewport_position(ketchup_interaction::Vec3::new(80.0, 220.0, 40.0))
        .unwrap();
    shell.click_at(at);
    shell.key(Key::G, ctrl_shift());

    let snapshot = shell.app().document_snapshot();
    let group = shell.app().selected_groups();
    assert_eq!(group.len(), 1, "{}", shell.app().action_digest());
    let name = |id| snapshot.group(id).unwrap().name().to_owned();
    assert_eq!(name(*group.first().unwrap()), "second");
    assert!(snapshot.groups().any(|legs| legs.name() == "legs"));
    assert_eq!(places(&snapshot), before);
    assert!(!program_owns_the_document(&shell), "the program let go");
    shell.key(Key::Z, ctrl());
    assert_eq!(shell.app().canonical_digest(), digest);
    assert!(program_owns_the_document(&shell));
}
