//! A dimension picked on the model is deleted as anything else picked is (R1223og-SN-3).
use crate::harness;

use eframe::egui::{Key, Pos2, Vec2};
use harness::{BoxPart, Shell, ctrl, replace_scene_with_boxes};
use ketchup_app::{AppCommand, dialogs::ScriptedFileDialogs};
use ketchup_application::{DocumentSession, SaveOptions, SessionSettings};
use ketchup_interaction::Vec3;
use ketchup_model::document::RuleProgramSource;

fn at(shell: &Shell, x: f64, y: f64, z: f64) -> Pos2 {
    let point = shell
        .app()
        .viewport_position(Vec3::new(x, y, z))
        .expect("a point in view");
    assert!(
        shell.viewport_rect().contains(point),
        "({x}, {y}, {z}) is at {point:?}, outside {:?}",
        shell.viewport_rect()
    );
    point
}

fn click(shell: &mut Shell, x: f64, y: f64, z: f64) {
    let point = at(shell, x, y, z);
    shell.move_pointer(point - Vec2::new(4.0, 2.0));
    shell.move_pointer(point);
    shell.settle();
    shell.click_at(point);
}

fn annotations(shell: &Shell) -> Vec<String> {
    shell
        .app()
        .document_snapshot()
        .annotations()
        .iter()
        .map(|annotation| annotation.name.clone())
        .collect()
}

/// Dimensions the 300 mm top edge of the part at the origin, its line at y = -60, and
/// leaves the Select tool.
fn dimension(shell: &mut Shell) {
    shell.click_menu_command("menu-tools", AppCommand::DimensionIntoUnderlay);
    click(shell, 0.0, 0.0, 100.0);
    click(shell, 300.0, 0.0, 100.0);
    click(shell, 150.0, -60.0, 100.0);
    shell.press_key(Key::Escape);
    shell.press_key(Key::Escape);
    shell.press_key(Key::Space);
}

fn dimensioned(dialogs: ScriptedFileDialogs) -> Shell {
    let mut shell = Shell::with_dialogs(dialogs);
    replace_scene_with_boxes(
        shell.app_mut(),
        &[BoxPart {
            name: "A",
            size_mm: [300.0, 200.0, 100.0],
            origin_mm: [0.0; 3],
        }],
    );
    shell.show_exact_parts(2);
    dimension(&mut shell);
    assert_eq!(annotations(&shell).len(), 1);
    shell
}

/// Where the shown Delete buttons are.
fn delete_rows(shell: &Shell) -> Vec<Pos2> {
    let delete = shell.app().command_label(AppCommand::Delete);
    shell
        .menu_items()
        .into_iter()
        .filter(|(text, _, _)| *text == delete)
        .map(|(_, _, rect)| rect.center())
        .collect()
}

#[test]
fn a_picked_dimension_is_deleted_by_the_key_the_menu_and_the_right_click_menu() {
    let mut shell = dimensioned(ScriptedFileDialogs::new());
    let name = annotations(&shell)[0].clone();
    let before = shell.app().canonical_digest();
    let undo = shell.app().undo_step_count();
    for way in ["key", "menu", "right click"] {
        if way == "right click" {
            // It picks the dimension it points at, as it selects a part.
            shell.press_key(Key::Escape);
            click(&mut shell, 150.0, 150.0, 100.0);
            assert_eq!(shell.app().selected_occurrence_count(), 1);
            let before = delete_rows(&shell);
            let line = at(&shell, 60.0, -60.0, 100.0);
            shell.secondary_click_at(line);
            assert_eq!(shell.app().selected_occurrence_count(), 0);
            let row = delete_rows(&shell)
                .into_iter()
                .find(|row| !before.contains(row))
                .expect("Delete in the right-click menu");
            shell.click_at(row);
        } else {
            click(&mut shell, 60.0, -60.0, 100.0);
            assert!(
                shell.app().action_digest().contains(&name),
                "{}",
                shell.app().action_digest()
            );
            assert!(shell.app().command_is_enabled(AppCommand::Delete));
            if way == "key" {
                shell.press_key(Key::Delete);
            } else {
                shell.click_menu_command("menu-edit", AppCommand::Delete);
            }
        }
        assert!(
            annotations(&shell).is_empty(),
            "{way}: {}",
            shell.app().action_digest()
        );
        assert_eq!(shell.app().occurrence_count(), 1, "{way}");
        assert_eq!(shell.app().undo_step_count(), undo + 1, "{way}");
        assert!(!shell.app().command_is_enabled(AppCommand::Delete), "{way}");
        shell.key(Key::Z, ctrl());
        assert_eq!(shell.app().canonical_digest(), before, "{way}");
        assert_eq!(annotations(&shell), std::slice::from_ref(&name), "{way}");
    }
}

/// The pick ends as soon as anything else is selected or Esc lets it go, so a later Delete
/// takes no dimension the user no longer points at.
#[test]
fn a_dimension_picked_before_something_else_is_not_deleted_later() {
    let mut deleted_after = Vec::new();
    for way in [
        "select all and delete",
        "delete the part right-clicked",
        "right-click a part and deselect",
        "cut",
        "deselect by the key",
        "deselect by the menu",
    ] {
        let mut shell = dimensioned(ScriptedFileDialogs::new());
        click(&mut shell, 60.0, -60.0, 100.0);
        assert!(shell.app().command_is_enabled(AppCommand::Delete), "{way}");
        let part = at(&shell, 150.0, 150.0, 100.0);
        let mut parts = 1;
        match way {
            "select all and delete" => {
                shell.key(Key::A, ctrl());
                shell.press_key(Key::Delete);
                parts = 0;
            }
            "delete the part right-clicked" => {
                let before = delete_rows(&shell);
                shell.secondary_click_at(part);
                assert_eq!(shell.app().selected_occurrence_count(), 1);
                let row = delete_rows(&shell)
                    .into_iter()
                    .find(|row| !before.contains(row))
                    .expect("Delete in the right-click menu");
                shell.click_at(row);
                parts = 0;
            }
            "right-click a part and deselect" => {
                shell.secondary_click_at(part);
                assert_eq!(shell.app().selected_occurrence_count(), 1);
                assert!(shell.wait_until(|shell| {
                    shell.press_key(Key::Escape);
                    shell.app().selected_occurrence_count() == 0
                }));
            }
            "cut" => {
                shell.key(Key::A, ctrl());
                shell.native_cut();
                parts = 0;
            }
            "deselect by the key" => shell.press_key(Key::Escape),
            _ => shell.click_menu_command("menu-edit", AppCommand::Deselect),
        }
        assert_eq!(shell.app().occurrence_count(), parts, "{way}");
        let offered = shell.app().command_is_enabled(AppCommand::Delete);
        shell.press_key(Key::Delete);
        assert_eq!(shell.app().occurrence_count(), parts, "{way}");
        if offered || annotations(&shell).is_empty() {
            deleted_after.push(way);
        }
    }
    assert!(deleted_after.is_empty(), "{deleted_after:?}");
}

#[test]
fn a_dimension_is_deleted_after_save_and_reopen() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("dimension.ketchup");
    let mut shell = dimensioned(ScriptedFileDialogs::new().queue_save(&path));
    shell.key(Key::S, ctrl());
    assert!(shell.wait_until(|shell| {
        shell.step();
        !shell.app().is_dirty()
    }));
    drop(shell);
    let mut shell = Shell::new();
    assert!(shell.app_mut().open_document_path(&path));
    shell.show_exact_parts(2);
    assert_eq!(annotations(&shell).len(), 1);
    click(&mut shell, 60.0, -60.0, 100.0);
    shell.press_key(Key::Delete);
    assert!(
        annotations(&shell).is_empty(),
        "{}",
        shell.app().action_digest()
    );
    assert_eq!(shell.app().undo_step_count(), 1);
}

#[test]
fn a_dimension_of_the_program_is_removed_in_the_program_and_one_drawn_by_hand_here() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("program.ketchup");
    let mut session = DocumentSession::new(SessionSettings::default());
    session
        .apply_rule_program(
            RuleProgramSource {
                variants: Default::default(),
                file_name: "p.star".into(),
                source: "box('a', (300, 200, 100), at=(0, 0, 0))\n\
                         chain_dim('depth', [(300, 0, 100), (300, 200, 100)], offset_mm=-80)\n"
                    .into(),
                overrides: Default::default(),
            },
            false,
        )
        .unwrap();
    session
        .save(&path, SaveOptions { overwrite: true })
        .unwrap();
    let mut shell = Shell::new();
    assert!(shell.app_mut().open_document_path(&path));
    shell.show_exact_parts(2);
    let of_program = annotations(&shell);
    assert_eq!(of_program.len(), 1);
    dimension(&mut shell);
    assert_eq!(annotations(&shell).len(), 2);

    click(&mut shell, 380.0, 50.0, 100.0);
    assert!(
        shell.app().action_digest().contains(&of_program[0]),
        "{}",
        shell.app().action_digest()
    );
    let refusal = shell.catalog().format(
        "digest-annotation-of-program",
        &std::collections::BTreeMap::from([("name", of_program[0].clone())]),
    );
    // Until the program is evaluated the window says so instead.
    assert!(shell.wait_until(|shell| {
        shell.press_key(Key::Delete);
        shell.app().action_digest() == refusal
    }));
    assert_eq!(annotations(&shell).len(), 2);

    click(&mut shell, 60.0, -60.0, 100.0);
    shell.press_key(Key::Delete);
    assert_eq!(
        annotations(&shell),
        of_program,
        "{}",
        shell.app().action_digest()
    );
    assert!(shell.paints_text("Program p.star"), "the program stays");
}
