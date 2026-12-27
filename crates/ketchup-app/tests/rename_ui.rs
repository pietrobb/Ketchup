//! Renaming a group in the window: by hand made ones in the document, those of a program in
//! the program.

use crate::explode_ui::program_window;
use crate::harness::{Shell, ctrl};
use crate::object_selection_ui::{OUTER, Scene, root};
use crate::solids_by_hand::program_owns_the_document;
use eframe::egui::{Key, Modifiers};
use ketchup_app::AppCommand;
use ketchup_model::document::GroupId;

/// F2 on what is selected, `name` typed and Enter.
fn rename(shell: &mut Shell, name: &str) {
    shell.press_key(Key::F2);
    assert!(shell.app().rename_occurrence_visible());
    shell.key(Key::A, ctrl());
    shell.type_text(name);
    shell.press_key(Key::Enter);
}

fn group_name(shell: &Shell, id: GroupId) -> String {
    let snapshot = shell.app().document_snapshot();
    snapshot.group(id).unwrap().name().to_owned()
}

#[test]
fn a_selected_group_is_renamed_with_f2_and_its_rows_say_the_new_name() {
    let mut scene = Scene::new(false);
    scene.click(&root(10), Modifiers::NONE);
    assert_eq!(scene.groups(), [OUTER]);
    let steps = scene.app().undo_step_count();
    rename(&mut scene, "Cabinet row");
    assert!(!scene.app().rename_occurrence_visible());
    assert_eq!(group_name(&scene, OUTER), "Cabinet row");
    assert_eq!(scene.app().undo_step_count(), steps + 1);
    assert_eq!(scene.groups(), [OUTER]);

    // A name that is empty or the same does nothing.
    for name in [" ", "Cabinet row"] {
        rename(&mut scene, name);
        assert_eq!(scene.app().undo_step_count(), steps + 1);
        let cancel = scene.catalog().text("dialog-rename-occurrence-cancel");
        scene.click_role_and_label(eframe::egui::accesskit::Role::Button, &cancel);
    }

    scene.open(&root(10));
    assert_eq!(scene.open_path(), "Cabinet row");
    scene.key(Key::Escape, Modifiers::NONE);
    scene.key(Key::Z, ctrl());
    assert_eq!(group_name(&scene, OUTER), "Outer");
}

#[test]
fn a_group_of_a_program_is_renamed_in_the_program() {
    let source = "a = box(\"a\", (100, 60, 20))\nb = box(\"b\", (100, 60, 20), at=(150, 0, 0))\n\
        group(\"G\", [a, b])\n";
    let mut shell = program_window(source);
    shell.click_menu_command("menu-edit", AppCommand::SelectAll);
    let group = shell.app().selected_groups();
    assert_eq!(group.len(), 1);
    let group = *group.first().unwrap();
    let steps = shell.app().undo_step_count();

    // The name of a part is taken.
    rename(&mut shell, "a");
    assert_eq!(group_name(&shell, group), "G");
    let said = shell.app().action_digest().to_owned();
    assert!(said.contains("already in use"), "{said}");
    let cancel = shell.catalog().text("dialog-rename-occurrence-cancel");
    shell.click_role_and_label(eframe::egui::accesskit::Role::Button, &cancel);

    rename(&mut shell, "Table");
    assert_eq!(
        group_name(&shell, group),
        "Table",
        "{}",
        shell.app().action_digest()
    );
    assert!(program_owns_the_document(&shell));
    assert_eq!(shell.app().undo_step_count(), steps + 1);
    let snapshot = shell.app().document_snapshot();
    assert_eq!(snapshot.groups().count(), 1);
    assert!(
        snapshot
            .occurrences()
            .all(|part| part.parent() == Some(group))
    );
    shell.key(Key::Z, ctrl());
    assert_eq!(group_name(&shell, group), "G");
    assert!(program_owns_the_document(&shell));
}

/// A name the program puts together has no one place to write the new one at.
#[test]
fn a_group_whose_name_a_program_computes_is_not_renamed() {
    let mut shell = program_window(
        "a = box(\"a\", (100, 60, 20))\nb = box(\"b\", (100, 60, 20), at=(150, 0, 0))\n\
         group(\"G%d\" % 1, [a, b])\n",
    );
    shell.click_menu_command("menu-edit", AppCommand::SelectAll);
    let group = *shell.app().selected_groups().first().unwrap();
    let before = shell.app().canonical_digest();
    rename(&mut shell, "Table");
    assert_eq!(shell.app().canonical_digest(), before);
    assert_eq!(group_name(&shell, group), "G1");
    let said = shell.app().action_digest().to_owned();
    assert!(said.contains("change it in the program"), "{said}");
}
