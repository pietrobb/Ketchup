//! Undo of an edit that took the selection apart selects again what was selected before it:
//! the objects that came back, or the ones a copy was made of.

use crate::explode_ui::program_window;
use crate::harness::{ctrl, ctrl_shift, shift};
use crate::object_selection_ui::{INNER, OUTER, Scene, paths, root, side};
use eframe::egui::{Key, Modifiers};
use ketchup_app::AppCommand;

fn undo(scene: &mut Scene) {
    scene.key(Key::Z, ctrl());
}

fn redo(scene: &mut Scene) {
    scene.key(Key::Y, ctrl());
}

/// Selects the outer group, board 14 and the cabinet 20.
fn select_three(scene: &mut Scene) {
    scene.press_key(Key::Space);
    scene.click(&root(10), Modifiers::NONE);
    scene.click(&root(14), shift());
    scene.click(&side(20), shift());
    assert_three(scene, "selected");
}

fn assert_three(scene: &Scene, what: &str) {
    assert_eq!(scene.groups(), [OUTER], "{what}");
    assert_eq!(scene.selected(), paths([10, 11, 12, 14, 20]), "{what}");
}

#[test]
fn undo_selects_again_what_the_edit_took() {
    let mut scene = Scene::new(true);
    let commands = [
        ("Duplicate", Key::D, ctrl()),
        ("Delete", Key::Delete, Modifiers::NONE),
        ("Explode", Key::G, ctrl_shift()),
    ];
    for (what, key, held) in commands {
        select_three(&mut scene);
        let before = scene.app().canonical_digest();
        scene.key(key, held);
        assert_ne!(scene.app().canonical_digest(), before, "{what}");
        undo(&mut scene);
        assert_eq!(scene.app().canonical_digest(), before, "{what}");
        assert_three(&scene, what);
    }

    select_three(&mut scene);
    scene.click_menu_command("menu-edit", AppCommand::Cut);
    assert!(scene.selected().is_empty());
    undo(&mut scene);
    assert_three(&scene, "Cut");
    scene.click_menu_command("menu-edit", AppCommand::Copy);
    scene.click_menu_command("menu-edit", AppCommand::Paste);
    assert!(!scene.selected().contains(&root(14)));
    undo(&mut scene);
    assert_three(&scene, "Paste");
}

#[test]
fn undo_and_redo_of_make_component_select_the_whole_object() {
    let mut scene = Scene::new(true);
    scene.click(&root(10), Modifiers::NONE);
    scene.click_menu_command("menu-model", AppCommand::MakeComponent);
    let component = scene.selected();
    assert_eq!(component.len(), 1, "{}", scene.app().action_digest());
    undo(&mut scene);
    assert_eq!(scene.groups(), [OUTER]);
    assert_eq!(scene.selected(), paths([10, 11, 12]));
    redo(&mut scene);
    assert_eq!(scene.selected(), component);
    assert!(scene.groups().is_empty());
}

/// Inside an open group too, and what the user selected since is left alone.
#[test]
fn undo_leaves_a_later_choice_of_the_user() {
    let mut scene = Scene::new(true);
    scene.open(&root(10));
    scene.click(&root(10), Modifiers::NONE);
    assert_eq!(scene.groups(), [INNER]);
    scene.key(Key::Delete, Modifiers::NONE);
    undo(&mut scene);
    assert_eq!(scene.groups(), [INNER]);

    scene.key(Key::Delete, Modifiers::NONE);
    scene.click(&root(12), Modifiers::NONE);
    undo(&mut scene);
    assert!(scene.groups().is_empty());
    assert_eq!(scene.selected(), paths([12]));

    // Nothing came back and nothing went that was selected: Esc stands.
    scene.key(Key::D, ctrl());
    scene.press_key(Key::Escape);
    assert!(scene.selected().is_empty());
    undo(&mut scene);
    assert!(scene.selected().is_empty());
}

/// The program makes the deleted board again under a new number.
#[test]
fn undo_of_delete_in_a_program_selects_the_part_again() {
    let mut shell = program_window(
        "a = box(\"a\", (20, 60, 40))\n\
         b = box(\"b\", (20, 60, 40), at=(60, 0, 0))\n",
    );
    let at = ketchup_interaction::Vec3::new(70.0, 30.0, 40.0);
    let at = shell.app().viewport_position(at).unwrap();
    shell.click_at(at);
    let selected = shell.app().selected_paths();
    assert_eq!(selected.len(), 1);
    shell.press_key(Key::Delete);
    assert_eq!(shell.app().occurrence_count(), 1);
    shell.key(Key::Z, ctrl());
    assert_eq!(shell.app().selected_paths(), selected);
}
