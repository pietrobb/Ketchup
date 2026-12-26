//! A confirmed edit is calculated while the window goes on: frames keep running, Esc
//! stops it, another value replaces it and what is asked for next waits (R1223og-PP-17).
#![cfg(unix)]

use crate::harness;
use crate::solids_by_hand::{
    assert_close, at, boxed, click, draw_on_front, gated_worker, hanging_worker, idle, program_box,
    solids, typed, v, worker,
};
use eframe::egui::Key;
use harness::Shell;
use ketchup_app::AppCommand;
use std::f64::consts::PI;

const FILLET_5_MM3: f64 = (25.0 - PI * 25.0 / 4.0) * 100.0;

/// Types `value` and presses Enter, and lets one frame run after it.
fn confirm(shell: &mut Shell, value: &str) {
    for character in value.chars() {
        shell.type_text(&character.to_string());
    }
    shell.press_key_once(Key::Enter);
}

fn hang(shell: &mut Shell, directory: &std::path::Path) {
    shell
        .app_mut()
        .headless_force_exact_worker_path(hanging_worker(directory));
}

fn answer_again(shell: &mut Shell) {
    shell.app_mut().headless_force_exact_worker_path(worker());
}

/// A Fillet with its edge picked, and the box it would round.
fn fillet(program: bool) -> Shell {
    let mut shell = if program { program_box() } else { boxed() };
    click(&mut shell, v(50.0, 0.0, 20.0));
    shell.click_menu_command("menu-model", AppCommand::Fillet);
    shell
}

fn volume(shell: &Shell, what: &str) -> f64 {
    let [(volume, _)] = solids(shell).unwrap()[..] else {
        panic!("{what}")
    };
    volume
}

/// The window stood still for up to a minute, and Esc was heard only after it.
#[test]
fn the_window_goes_on_while_a_confirmed_edit_is_calculated_and_esc_stops_it() {
    let directory = tempfile::tempdir().unwrap();
    for (program, pocket) in [(false, false), (true, false), (false, true)] {
        let mut shell = if pocket {
            let mut shell = boxed();
            draw_on_front(&mut shell, Key::R);
            shell.press_key(Key::P);
            shell
        } else {
            fillet(program)
        };
        let before = shell.app().canonical_digest();
        let undo = shell.app().undo_step_count();
        hang(&mut shell, directory.path());
        let value = if pocket { "-5" } else { "5" };
        confirm(&mut shell, value);
        for _ in 0..10 {
            shell.step();
        }
        // The worker has not answered: a window that waited for it would have the edit made.
        let calculating = shell.catalog().text("status-exact-calculating");
        let what = format!("program {program} pocket {pocket}");
        assert!(shell.app().confirmation_running(), "{what}");
        assert!(shell.paints_text(&calculating), "{what}: says so");
        assert_eq!(shell.app().undo_step_count(), undo, "{what}");

        shell.press_key(Key::Escape);
        assert!(!shell.app().confirmation_running(), "{what}");
        assert_eq!(shell.app().canonical_digest(), before, "{what}");
        assert_eq!(shell.app().undo_step_count(), undo, "{what}");
        assert!(!shell.paints_text(&calculating), "{what}: no longer");

        // The tool is still open and goes on calculating what it shows; once that worker has
        // ended, the same value is applied.
        answer_again(&mut shell);
        let ended = shell.wait_until(|shell| {
            shell.settle();
            !shell.app().live_preview_runs()
        });
        assert!(ended, "{what}");
        typed(&mut shell, value);
        let what = format!("{what}: {}", shell.app().action_digest());
        assert_eq!(shell.app().undo_step_count(), undo + 1, "{what}");
        let removed = if pocket { 1_000.0 } else { FILLET_5_MM3 };
        assert_close(volume(&shell, &what), 120_000.0 - removed, 1e-5, &what);
    }
}

/// The solid a Push/Pull of a face shows is calculated beside the window from the drag on
/// (R1223og-PP-G1): the pointer goes on meanwhile and Esc leaves the part as it was.
#[test]
fn a_dragged_face_goes_on_while_its_solid_is_calculated_and_esc_leaves_the_part() {
    let directory = tempfile::tempdir().unwrap();
    let mut shell = boxed();
    let before = shell.app().canonical_digest();
    let undo = shell.app().undo_step_count();
    hang(&mut shell, directory.path());
    shell.press_key(Key::P);
    let top = v(50.0, 30.0, 20.0);
    click(&mut shell, top);
    let mut shown = Vec::new();
    for height in [25.0, 30.0, 35.0] {
        let to = at(&shell, v(50.0, 30.0, height));
        shell.move_pointer(to);
        let calculated = shell.wait_until(|shell| {
            shell.step();
            shell.app().live_preview_runs()
        });
        assert!(calculated, "{}", shell.app().action_digest());
        shown.push(shell.app().value_input().to_owned());
        assert!(shell.app().preview_action_digest().is_some());
    }
    shown.dedup();
    assert_eq!(
        shown.len(),
        3,
        "each step of the drag is followed: {shown:?}"
    );
    assert_eq!(shell.app().canonical_digest(), before);
    shell.press_key(Key::Escape);
    assert!(shell.app().preview_action_digest().is_none());
    assert_eq!(shell.app().canonical_digest(), before);
    assert_eq!(shell.app().undo_step_count(), undo);

    answer_again(&mut shell);
    click(&mut shell, top);
    typed(&mut shell, "10");
    let what = shell.app().action_digest().to_owned();
    assert_eq!(shell.app().undo_step_count(), undo + 1, "{what}");
    assert_close(volume(&shell, &what), 180_000.0, 1e-5, &what);
}

/// Fillet shows the rounded part for the value typed, before Enter.
#[test]
fn a_fillet_shows_its_solid_for_the_value_typed_and_esc_takes_it_back() {
    let mut shell = fillet(false);
    let before = shell.app().canonical_digest();
    let whole = volume(&shell, "the box");
    shell.type_text("5");
    let rounded = shell.wait_until(|shell| {
        shell.step();
        (shell.app().live_preview_volume_mm3())
            .is_some_and(|shown| (shown - (whole - FILLET_5_MM3)).abs() < 1.0)
    });
    assert!(rounded, "{:?}", shell.app().live_preview_volume_mm3());
    // Typed on, 5 becomes 50, which does not fit; the refusal names what does.
    shell.type_text("0");
    let refused = shell.wait_until(|shell| {
        shell.step();
        shell.app().action_digest().contains("19.9")
    });
    assert!(refused, "{}", shell.app().action_digest());
    assert!(shell.app().live_preview_volume_mm3().is_none());
    assert_eq!(shell.app().canonical_digest(), before);
    shell.press_key(Key::Escape);
    assert_eq!(shell.app().canonical_digest(), before);
}

/// The edit stopped was the one shown; the tool stood there with nothing drawn until another
/// value was typed.
#[test]
fn esc_goes_back_to_the_preview_of_the_value_it_did_not_confirm() {
    let directory = tempfile::tempdir().unwrap();
    let mut shell = fillet(false);
    let before = shell.app().canonical_digest();
    (shell.app_mut()).headless_force_exact_worker_path(gated_worker(directory.path()));
    confirm(&mut shell, "5");
    assert!(shell.app().confirmation_running());
    shell.press_key_once(Key::Escape);
    assert!(!shell.app().confirmation_running());
    assert!(
        shell.app().live_preview_runs(),
        "it goes on for the preview"
    );
    let cancelled = shell.catalog().text("digest-exact-calculation-cancelled");
    assert_eq!(shell.app().action_digest(), cancelled);
    std::fs::write(directory.path().join("go"), "").unwrap();
    let shown = shell.wait_until(|shell| {
        shell.step();
        (shell.app().live_preview_volume_mm3())
            .is_some_and(|shown| (shown - (120_000.0 - FILLET_5_MM3)).abs() < 1.0)
    });
    assert!(shown, "{}", shell.app().action_digest());
    assert_eq!(shell.app().canonical_digest(), before);
}

/// The window asks for a frame now and then while the solid of a typed value is calculated; it
/// drew one after the other, and on a slow machine the test below never came to a rest.
#[test]
fn the_window_rests_while_a_typed_value_is_calculated() {
    let directory = tempfile::tempdir().unwrap();
    let mut shell = fillet(false);
    hang(&mut shell, directory.path());
    shell.type_text("8");
    let runs = shell.wait_until(|shell| {
        shell.step();
        shell.app().live_preview_runs()
    });
    assert!(runs, "{}", shell.app().action_digest());
    // Draws until the window asks for no further frame at once.
    shell.settle();
    assert!(shell.app().live_preview_runs());
}

#[test]
fn another_value_replaces_the_one_being_calculated() {
    let directory = tempfile::tempdir().unwrap();
    let mut shell = fillet(false);
    let undo = shell.app().undo_step_count();
    hang(&mut shell, directory.path());
    confirm(&mut shell, "8");
    assert!(shell.app().confirmation_running());
    answer_again(&mut shell);
    typed(&mut shell, "5");
    let what = shell.app().action_digest().to_owned();
    assert_eq!(shell.app().undo_step_count(), undo + 1, "{what}");
    assert_close(volume(&shell, &what), 120_000.0 - FILLET_5_MM3, 1e-5, &what);
}

/// Undo while an edit is calculated takes back that edit, not the one before it.
#[test]
fn undo_stops_the_edit_being_calculated() {
    let directory = tempfile::tempdir().unwrap();
    let mut shell = fillet(false);
    typed(&mut shell, "5");
    let before = shell.app().canonical_digest();
    let undo = shell.app().undo_step_count();
    shell.press_key(Key::Space);
    click(&mut shell, v(100.0, 30.0, 20.0));
    shell.click_menu_command("menu-model", AppCommand::Fillet);
    hang(&mut shell, directory.path());
    confirm(&mut shell, "3");
    assert!(shell.app().confirmation_running());
    shell.key(Key::Z, harness::ctrl());
    assert!(!shell.app().confirmation_running());
    assert_eq!(shell.app().undo_step_count(), undo);
    assert_eq!(shell.app().canonical_digest(), before);
}

/// A command given in the same moment used to wait behind the edit, and still does; a
/// click in the model does not take the edit away either.
#[test]
fn what_is_asked_for_next_waits_for_the_edit() {
    let mut shell = fillet(false);
    let undo = shell.app().undo_step_count();
    let aside = at(&shell, v(50.0, 30.0, 20.0));
    confirm(&mut shell, "5");
    assert!(shell.app().confirmation_running());
    shell.click_at_once(aside);
    shell.press_key_once(Key::P);
    idle(&mut shell);
    let what = shell.app().action_digest().to_owned();
    assert_eq!(shell.app().undo_step_count(), undo + 1, "{what}");
    assert_close(volume(&shell, &what), 120_000.0 - FILLET_5_MM3, 1e-5, &what);
    // The tool asked for came after it.
    click(&mut shell, v(50.0, 30.0, 20.0));
    typed(&mut shell, "10");
    let what = shell.app().action_digest().to_owned();
    assert_eq!(shell.app().undo_step_count(), undo + 2, "{what}");
    assert_close(
        volume(&shell, &what),
        120_000.0 - FILLET_5_MM3 + 10.0 * 100.0 * 55.0,
        1e-5,
        &what,
    );
}
