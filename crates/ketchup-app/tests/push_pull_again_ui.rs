//! A double click with Push/Pull goes as far as the last one did (R1223og-PP-G4).

use crate::harness::Shell;
use crate::solids_by_hand::{
    assert_close, at, boxed_with, click, idle, program_document, program_owns_the_document, solids,
    typed, v,
};
use eframe::egui::Key;
use ketchup_app::dialogs::ScriptedFileDialogs;
use ketchup_interaction::Vec3;

/// The default 100 x 60 x 20 box.
fn boxed() -> Shell {
    boxed_with(ScriptedFileDialogs::new())
}

fn double_click(shell: &mut Shell, point: Vec3) {
    let position = at(shell, point);
    shell.double_click_at(position);
    idle(shell);
}

/// The volume and the top of the one solid there is.
fn volume_and_top(shell: &Shell) -> (f64, f64) {
    let [(volume, bounds)] = solids(shell).unwrap()[..] else {
        panic!("{}", shell.app().action_digest())
    };
    (volume, bounds[1][2])
}

#[test]
fn a_double_click_repeats_the_last_push_pull_as_a_step_of_its_own() {
    let mut shell = boxed();
    shell.press_key(Key::P);
    click(&mut shell, v(50.0, 30.0, 20.0));
    typed(&mut shell, "25");
    let undo = shell.app().undo_step_count();

    // The same face again: 25 more, not a correction of the last step.
    double_click(&mut shell, v(50.0, 30.0, 45.0));
    let (volume, top) = volume_and_top(&shell);
    assert_close(top, 70.0, 1e-9, shell.app().action_digest());
    assert_close(volume, 100.0 * 60.0 * 70.0, 1e-6, "volume");
    assert_eq!(shell.app().undo_step_count(), undo + 1);

    // A side of it by as much.
    double_click(&mut shell, v(50.0, 0.0, 30.0));
    let (volume, _) = volume_and_top(&shell);
    assert_close(volume, 100.0 * 85.0 * 70.0, 1e-6, "side");
    assert_eq!(shell.app().undo_step_count(), undo + 2);

    // A value typed after it corrects the side only.
    typed(&mut shell, "10");
    let (volume, _) = volume_and_top(&shell);
    assert_close(volume, 100.0 * 70.0 * 70.0, 1e-6, "corrected");
    assert_eq!(shell.app().undo_step_count(), undo + 2);
}

#[test]
fn a_double_click_pulls_a_drawn_outline_as_far_and_cuts_as_deep() {
    let mut shell = boxed();
    shell.press_key(Key::P);
    click(&mut shell, v(50.0, 30.0, 20.0));
    typed(&mut shell, "-5");
    shell.press_key(Key::R);
    click(&mut shell, v(20.0, 20.0, 15.0));
    typed(&mut shell, "30;10");
    shell.press_key(Key::P);
    double_click(&mut shell, v(30.0, 25.0, 15.0));
    let (volume, top) = volume_and_top(&shell);
    assert_close(top, 15.0, 1e-9, shell.app().action_digest());
    assert_close(volume, 100.0 * 60.0 * 15.0 - 30.0 * 10.0 * 5.0, 1e-6, "cut");
}

#[test]
fn a_double_click_with_nothing_to_repeat_changes_nothing_and_says_so() {
    let mut shell = boxed();
    shell.press_key(Key::P);
    let undo = shell.app().undo_step_count();
    double_click(&mut shell, v(50.0, 30.0, 20.0));
    assert_eq!(
        shell.app().action_digest(),
        shell.catalog().text("digest-push-pull-nothing-to-repeat")
    );
    assert_eq!(shell.app().undo_step_count(), undo);
    assert!(!shell.app().push_pull_click_anchor_active());
    assert_close(volume_and_top(&shell).1, 20.0, 1e-9, "top");
}

/// Two clicks with a pause between them begin and end an ordinary gesture.
#[test]
fn two_slow_clicks_are_no_double_click() {
    let mut shell = boxed();
    shell.press_key(Key::P);
    click(&mut shell, v(50.0, 30.0, 20.0));
    typed(&mut shell, "25");
    let undo = shell.app().undo_step_count();
    let top = at(&shell, v(50.0, 30.0, 45.0));
    shell.click_at(top);
    shell.click_at(top);
    assert_eq!(shell.app().undo_step_count(), undo);
    assert!(shell.app().push_pull_click_anchor_active());
}

#[test]
fn a_double_click_repeats_in_a_program_and_keeps_it() {
    let mut shell = program_document("box(\"a\", (100, 60, 20))\n", 1);
    shell.press_key(Key::P);
    click(&mut shell, v(50.0, 30.0, 20.0));
    typed(&mut shell, "25");
    double_click(&mut shell, v(50.0, 30.0, 45.0));
    let (volume, top) = volume_and_top(&shell);
    assert_close(top, 70.0, 1e-6, shell.app().action_digest());
    assert_close(volume, 100.0 * 60.0 * 70.0, 1e-6, "volume");
    assert!(program_owns_the_document(&shell));
}

/// The value typed once more leaves the part as it is; it was answered with "duplicate
/// exact result for definition ..." when the exact solid of the part was there already.
#[test]
fn the_same_value_typed_again_changes_nothing_and_is_not_refused() {
    enum Case {
        ExactFace,
        Outline,
        Pocket,
    }
    for (case, value, expected) in [
        (Case::ExactFace, "10", None),
        (Case::Outline, "10", Some(20.0 * 20.0 * 10.0)),
        (Case::Pocket, "-5", Some(120_000.0 - 20.0 * 20.0 * 5.0)),
    ] {
        let mut shell = match case {
            Case::Outline => crate::solids_by_hand::empty(),
            _ => boxed(),
        };
        let z = if matches!(case, Case::Outline) {
            0.0
        } else {
            20.0
        };
        let face = v(50.0, 40.0, z);
        if matches!(case, Case::ExactFace) {
            click(&mut shell, v(50.0, 0.0, 20.0));
            shell.click_menu_command("menu-model", ketchup_app::AppCommand::Fillet);
            typed(&mut shell, "5");
        } else {
            shell.press_key(Key::R);
            click(&mut shell, v(40.0, 30.0, z));
            click(&mut shell, v(60.0, 50.0, z));
        }
        shell.press_key(Key::Space);
        shell.press_key(Key::P);
        click(&mut shell, face);
        typed(&mut shell, value);
        let (volume, top) = volume_and_top(&shell);
        if let Some(expected) = expected {
            assert_close(volume, expected, 1e-6, shell.app().action_digest());
        }
        let undo = shell.app().undo_step_count();
        typed(&mut shell, value);
        let said = shell.app().action_digest().to_owned();
        assert!(!said.contains("duplicate"), "{said}");
        assert_eq!(volume_and_top(&shell), (volume, top), "{said}");
        assert_eq!(shell.app().undo_step_count(), undo, "{said}");
    }
}
