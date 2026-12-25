//! A confirmed edit is calculated while the window goes on: frames keep running, Esc
//! stops it, another value replaces it and what is asked for next waits (R1223og-PP-17).
#![cfg(unix)]

use crate::harness;
use crate::solids_by_hand::{
    assert_close, at, boxed, click, draw_on_front, hanging_worker, idle, program_box, solids,
    typed, v, worker,
};
use eframe::egui::Key;
use harness::Shell;
use ketchup_app::AppCommand;
use std::f64::consts::PI;
use std::time::{Duration, Instant};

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
        let started = Instant::now();
        confirm(&mut shell, value);
        for _ in 0..10 {
            shell.step();
        }
        // The worker answers after 20 seconds at the earliest.
        assert!(started.elapsed() < Duration::from_secs(15));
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

        // The tool is still open: the same value is applied now.
        answer_again(&mut shell);
        typed(&mut shell, value);
        let what = format!("{what}: {}", shell.app().action_digest());
        assert_eq!(shell.app().undo_step_count(), undo + 1, "{what}");
        let removed = if pocket { 1_000.0 } else { FILLET_5_MM3 };
        assert_close(volume(&shell, &what), 120_000.0 - removed, 1e-5, &what);
    }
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
