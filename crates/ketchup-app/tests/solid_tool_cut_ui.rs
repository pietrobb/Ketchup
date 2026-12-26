//! Subtract and Trim cut only where the bodies overlap (R1223og-PP-14).

use crate::harness::Shell;
use crate::solids_by_hand::{
    assert_close, boxed_with, click, idle, placed_solids, point_at, typed, v,
};
use eframe::egui::Key;
use ketchup_app::AppCommand;
use ketchup_app::dialogs::ScriptedFileDialogs;
use ketchup_interaction::Vec3;

const BOX_MM3: f64 = 120_000.0;

/// Adds a body of 30 x 20 mm and `size` z, moved from (115, 20) by `by`.
fn body(shell: &mut Shell, size: &str, by: Vec3) {
    shell.press_key(Key::R);
    click(shell, v(115.0, 20.0, 0.0));
    point_at(shell, v(130.0, 30.0, 0.0));
    typed(shell, size);
    shell.press_key(Key::P);
    typed(shell, "20");
    assert!(by == Vec3::ZERO || shell.app_mut().move_selected(by));
    idle(shell);
    shell.press_key(Key::Space);
}

fn volumes(shell: &Shell) -> Vec<f64> {
    let solids = placed_solids(&shell.app().document_snapshot()).unwrap();
    solids.iter().map(|solid| solid.volume_mm3).collect()
}

/// Cuts the body under `target` by the one under `tool` and confirms.
fn cut(shell: &mut Shell, command: AppCommand, target: Vec3, tool: Vec3) {
    shell.click_menu_command("menu-model", command);
    click(shell, target);
    click(shell, tool);
    shell.press_key(Key::Enter);
    idle(shell);
}

#[track_caller]
fn assert_refused(shell: &mut Shell, target: Vec3, tool: Vec3, what: &str) {
    let state = |shell: &Shell| (volumes(shell), shell.app().undo_step_count());
    let before = state(shell);
    for command in [AppCommand::SolidSubtract, AppCommand::SolidTrim] {
        cut(shell, command, target, tool);
        assert_eq!(state(shell), before, "{what} {command:?}");
        let reason = shell.catalog().text("digest-solid-tool-removes-nothing");
        let digest = shell.app().action_digest();
        assert!(digest.contains(&reason), "{what} {command:?}: {digest}");
        shell.press_key(Key::Escape);
        shell.press_key(Key::Escape);
        shell.press_key(Key::Space);
    }
}

#[test]
fn a_body_beside_the_target_is_neither_cut_with_nor_used_up() {
    for (gap, what) in [(15.0, "apart"), (0.0, "sharing a face")] {
        let mut shell = boxed_with(ScriptedFileDialogs::new());
        body(&mut shell, "30;20", v(gap - 15.0, 0.0, 0.0));
        let tool = v(115.0 + gap, 30.0, 20.0);
        assert_refused(&mut shell, v(50.0, 30.0, 20.0), tool, what);
    }
}

#[test]
fn a_cut_removes_the_common_volume_and_a_body_in_the_corner_left_removes_nothing() {
    let mut shell = boxed_with(ScriptedFileDialogs::new());
    // Over the corner at (100, 60): 15 x 15 x 20 mm of it in the box.
    body(&mut shell, "30;20", v(-30.0, 25.0, 0.0));
    let undo = shell.app().undo_step_count();
    let target = v(50.0, 30.0, 20.0);
    cut(
        &mut shell,
        AppCommand::SolidSubtract,
        target,
        v(108.0, 55.0, 20.0),
    );
    let [volume] = volumes(&shell)[..] else {
        panic!("{}", shell.app().action_digest())
    };
    assert_close(volume, BOX_MM3 - 15.0 * 15.0 * 20.0, 1e-6, "the corner cut");
    assert_eq!(shell.app().undo_step_count(), undo + 1);
    // Inside the box of the part, outside its solid.
    body(&mut shell, "10;10", v(-27.0, 28.0, 0.0));
    assert_refused(&mut shell, target, v(93.0, 53.0, 20.0), "in the corner");
}
