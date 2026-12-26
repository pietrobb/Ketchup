//! What is asked for while a confirmed edit is calculated is done after it, in order, and
//! what is not done is told: closing the window, another document, saving, the clipboard,
//! clicks and typed values.
#![cfg(unix)]

use crate::harness::{self, ctrl};
use crate::solids_by_hand::{
    assert_close, at, boxed_with, click, gated_worker, idle, point_at, solids, typed, v,
};
use eframe::egui::{Key, Pos2, ViewportCommand};
use harness::Shell;
use ketchup_app::recent_files::MemoryRecentFiles;
use ketchup_app::{AppCommand, KetchupApp, dialogs::ScriptedFileDialogs};
use std::f64::consts::PI;
use std::path::PathBuf;

const BOX_MM3: f64 = 120_000.0;
const FILLET_5_MM3: f64 = (25.0 - PI * 25.0 / 4.0) * 100.0;

/// The default box saved in a file, and an exact worker that answers once it is let go.
struct Held {
    shell: Shell,
    directory: tempfile::TempDir,
    script: ScriptedFileDialogs,
}

impl Held {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let script = ScriptedFileDialogs::new().queue_save(directory.path().join("box.ketchup"));
        let mut shell = Shell::from_app(
            KetchupApp::new()
                .with_dialogs(Box::new(script.clone()))
                .with_recent_files(Box::new(MemoryRecentFiles::default())),
        );
        shell.app_mut().set_manual_cad_tools_visible(false);
        (shell.app_mut())
            .connect_exact_worker(crate::solids_by_hand::worker())
            .unwrap();
        assert!(shell.wait_until(|shell| {
            shell.settle();
            shell.app().exact_render_body_count() == 1
        }));
        shell.click_menu_command("menu-file", AppCommand::Save);
        assert!(!shell.app().is_dirty());
        Self {
            shell,
            directory,
            script,
        }
    }

    fn file(&self) -> PathBuf {
        self.directory.path().join("box.ketchup")
    }

    /// The worker answers nothing until [`Self::answer`].
    fn hold(&mut self) {
        dropped_file(&self.directory.path().join("go"));
        let worker = gated_worker(self.directory.path());
        self.shell
            .app_mut()
            .headless_force_exact_worker_path(worker);
    }

    fn answer(&mut self) {
        std::fs::write(self.directory.path().join("go"), "").unwrap();
        idle(&mut self.shell);
    }

    fn pick_fillet(&mut self) {
        click(&mut self.shell, v(50.0, 0.0, 20.0));
        (self.shell).click_menu_command("menu-model", AppCommand::Fillet);
    }

    /// Types `value`, presses Enter and leaves the edit being calculated.
    fn confirm(&mut self, value: &str) {
        for character in value.chars() {
            self.shell.type_text(&character.to_string());
        }
        self.shell.press_key_once(Key::Enter);
        assert!(
            self.shell.app().confirmation_running(),
            "{}",
            self.shell.app().action_digest()
        );
    }

    fn volumes(&self) -> Vec<f64> {
        volumes(&self.shell)
    }

    /// The volumes of the solids in the file.
    fn saved(&self) -> Vec<f64> {
        let script = ScriptedFileDialogs::new().queue_open(self.file());
        let mut shell = boxed_with(script);
        shell.click_menu_command("menu-file", AppCommand::Open);
        idle(&mut shell);
        volumes(&shell)
    }

    fn text(&self, key: &str) -> String {
        self.shell.catalog().text(key)
    }

    fn says(&self, key: &str) {
        let text = self.text(key);
        let digest = self.shell.app().action_digest();
        assert!(digest.contains(&text), "{digest:?} does not say {text:?}");
    }
}

fn dropped_file(path: &std::path::Path) {
    if path.exists() {
        std::fs::remove_file(path).unwrap();
    }
}

fn volumes(shell: &Shell) -> Vec<f64> {
    let found = solids(shell).unwrap_or_else(|error| panic!("{error}"));
    found.into_iter().map(|(volume, _)| volume).collect()
}

fn assert_volumes(found: &[f64], expected: &[f64], what: &str) {
    assert_eq!(found.len(), expected.len(), "{what}: {found:?}");
    for (found, expected) in found.iter().zip(expected) {
        assert_close(*found, *expected, 1e-5, what);
    }
}

/// The document was still unchanged, so the window closed and the edit was gone.
#[test]
fn closing_the_window_waits_for_the_edit_and_then_asks() {
    let mut held = Held::new();
    held.pick_fillet();
    held.hold();
    held.confirm("5");
    assert!(!held.shell.close_window(), "closed over a confirmed edit");
    let title = held.text("dialog-unsaved-title");
    assert!(!held.shell.paints_text(&title), "asked before it is made");
    std::fs::write(held.directory.path().join("go"), "").unwrap();
    let closes = held.shell.wait_until(|shell| {
        shell.step();
        shell.sends(&ViewportCommand::Close)
    });
    assert!(closes, "the window closes once the edit is made");
    assert_volumes(&held.volumes(), &[BOX_MM3 - FILLET_5_MM3], "the edit");
    // The close the window asks for itself finds unsaved work.
    assert!(!held.shell.close_window());
    held.shell.settle();
    assert!(held.shell.paints_text(&title));
    let save = held.text("file-save");
    held.shell.click_button_label(&save);
    assert_volumes(&held.saved(), &[BOX_MM3 - FILLET_5_MM3], "the file");
}

/// Esc stops the calculation; the window was still asked to close.
#[test]
fn a_stopped_calculation_lets_the_window_close() {
    let mut held = Held::new();
    held.pick_fillet();
    held.hold();
    held.confirm("5");
    assert!(!held.shell.close_window());
    held.shell.press_key_once(Key::Escape);
    let closes = held.shell.sends(&ViewportCommand::Close)
        || held.shell.wait_until(|shell| {
            shell.step();
            shell.sends(&ViewportCommand::Close)
        });
    assert!(closes);
    assert!(held.shell.close_window(), "nothing is unsaved");
}

#[test]
fn a_recent_file_picked_meanwhile_asks_about_the_edit() {
    let mut held = Held::new();
    held.pick_fillet();
    held.hold();
    held.confirm("5");
    held.shell.open_menu("menu-file");
    held.shell.open_submenu("file-open-recent");
    let entry = held.file().display().to_string();
    held.shell.click_button_label_once(&entry);
    for _ in 0..4 {
        held.shell.step();
    }
    assert!(held.shell.app().confirmation_running(), "still calculated");
    held.answer();
    assert_eq!(held.script.discard_prompts(), 1);
    // The question was answered with no.
    assert_volumes(&held.volumes(), &[BOX_MM3 - FILLET_5_MM3], "the edit");
}

/// The tool chosen after it took the place of Save.
#[test]
fn save_and_the_next_tool_both_follow_the_edit() {
    let mut held = Held::new();
    held.pick_fillet();
    held.hold();
    held.confirm("5");
    held.shell.key_once(Key::S, harness::ctrl());
    held.shell.press_key_once(Key::P);
    held.answer();
    assert_volumes(&held.saved(), &[BOX_MM3 - FILLET_5_MM3], "the file");
    assert!(!held.shell.app().is_dirty());
    // Push/Pull is the tool now.
    click(&mut held.shell, v(50.0, 30.0, 20.0));
    typed(&mut held.shell, "10");
    let pushed = BOX_MM3 - FILLET_5_MM3 + 10.0 * 100.0 * 55.0;
    assert_volumes(&held.volumes(), &[pushed], "Push/Pull");
}

#[test]
fn a_refused_edit_still_saves_the_work_before_it_and_says_what_was_left_out() {
    let mut held = Held::new();
    held.shell.press_key(Key::P);
    click(&mut held.shell, v(50.0, 30.0, 20.0));
    typed(&mut held.shell, "10");
    held.shell.press_key(Key::Space);
    click(&mut held.shell, v(50.0, 0.0, 30.0));
    (held.shell).click_menu_command("menu-model", AppCommand::Fillet);
    held.hold();
    held.confirm("300");
    held.shell.key_once(Key::S, harness::ctrl());
    held.shell.press_key_once(Key::P);
    held.answer();
    assert_volumes(&held.volumes(), &[BOX_MM3 + 60_000.0], "refused");
    assert_volumes(&held.saved(), &[BOX_MM3 + 60_000.0], "the file");
    held.says("digest-waiting-dropped");
}

#[test]
fn esc_stops_the_edit_but_not_the_save_after_it() {
    let mut held = Held::new();
    held.shell.press_key(Key::P);
    click(&mut held.shell, v(50.0, 30.0, 20.0));
    typed(&mut held.shell, "10");
    held.shell.press_key(Key::Space);
    click(&mut held.shell, v(50.0, 0.0, 30.0));
    (held.shell).click_menu_command("menu-model", AppCommand::Fillet);
    held.hold();
    held.confirm("5");
    held.shell.key_once(Key::S, harness::ctrl());
    held.shell.press_key(Key::Escape);
    idle(&mut held.shell);
    assert_volumes(&held.volumes(), &[BOX_MM3 + 60_000.0], "stopped");
    assert_volumes(&held.saved(), &[BOX_MM3 + 60_000.0], "the file");
}

/// The click was dropped without a word, and the next value changed the first face.
#[test]
fn a_click_and_a_value_given_meanwhile_go_to_the_next_face() {
    for typed_meanwhile in [false, true] {
        let mut held = Held::new();
        held.pick_fillet();
        typed(&mut held.shell, "5");
        held.shell.press_key(Key::P);
        click(&mut held.shell, v(50.0, 30.0, 20.0));
        held.hold();
        held.confirm("10");
        // The right side, whose middle the push does not move out of reach.
        let side: Pos2 = at(&held.shell, v(100.0, 30.0, 8.0));
        held.shell.click_at_once(side);
        if typed_meanwhile {
            held.shell.type_text_once("2");
            held.shell.type_text_once("0");
            held.shell.press_key_once(Key::Enter);
        }
        held.answer();
        if !typed_meanwhile {
            typed(&mut held.shell, "20");
        }
        // 100 x 60 x 30 less the fillet's corner, and 20 mm more of the end face.
        let end = 60.0 * 30.0 - 5.0 * 10.0 - (25.0 - PI * 25.0 / 4.0);
        let what = format!(
            "typed meanwhile {typed_meanwhile}: {}",
            held.shell.app().action_digest()
        );
        assert_volumes(&held.volumes(), &[end * 120.0], &what);
    }
}

/// The paste changed the document, which dropped the edit.
#[test]
fn a_paste_waits_for_the_edit() {
    let mut held = Held::new();
    click(&mut held.shell, v(50.0, 30.0, 20.0));
    let copied = held.shell.native_copy();
    held.shell.press_key(Key::Escape);
    held.pick_fillet();
    held.hold();
    held.confirm("5");
    held.shell.paste_once(&copied);
    held.shell.step();
    held.answer();
    // It hangs on the pointer until it is put down.
    let place = at(&held.shell, v(50.0, 90.0, 0.0));
    held.shell.click_at(place);
    idle(&mut held.shell);
    let mut found = held.volumes();
    found.sort_by(f64::total_cmp);
    assert_volumes(&found, &[BOX_MM3 - FILLET_5_MM3, BOX_MM3], "both");
}

/// A solid tool has no value to name.
#[test]
fn a_solid_tool_given_up_is_named() {
    let mut held = Held::new();
    let shell = &mut held.shell;
    shell.press_key(Key::R);
    click(shell, v(-60.0, 25.0, 0.0));
    point_at(shell, v(-30.0, 45.0, 0.0));
    typed(shell, "30;20");
    shell.press_key(Key::P);
    typed(shell, "20");
    shell.press_key(Key::Space);
    shell.click_menu_command("menu-model", AppCommand::SolidUnion);
    click(shell, v(50.0, 30.0, 20.0));
    click(shell, v(-45.0, 35.0, 20.0));
    held.hold();
    held.shell.press_key_once(Key::Enter);
    assert!(
        held.shell.app().confirmation_running(),
        "{}",
        held.shell.app().action_digest()
    );
    held.shell.click_row("Box-1    100 × 60 × 20 mm");
    held.answer();
    let name = held.shell.app().command_label(AppCommand::SolidUnion);
    let digest = held.shell.app().action_digest();
    assert!(digest.starts_with(&name), "{digest:?}");
}

/// A hole is checked on a thread before it is published: the same holds for it.
#[test]
fn closing_and_saving_wait_for_a_hole_being_checked() {
    for save in [true, false] {
        let mut held = Held::new();
        (held.shell).click_menu_command("menu-model", AppCommand::Hole);
        let place = at(&held.shell, v(50.0, 30.0, 20.0));
        held.shell.click_at_once(place);
        if save {
            held.shell.key_once(Key::S, harness::ctrl());
            held.shell.settle();
            idle(&mut held.shell);
            assert!(held.saved()[0] < BOX_MM3 - 1.0, "the file has the hole");
        } else {
            assert!(!held.shell.close_window(), "closed over a confirmed hole");
            idle(&mut held.shell);
            assert!(held.volumes()[0] < BOX_MM3 - 1.0);
        }
    }
}

/// Keys pressed right after Ctrl+S, while the document is being written, are done once it is:
/// Undo comes after the save, and the tool and its value after Undo.
#[test]
fn keys_pressed_while_the_document_is_saved_are_done_after_it() {
    let mut held = Held::new();
    let shell = &mut held.shell;
    shell.press_key(Key::R);
    click(shell, v(115.0, 20.0, 0.0));
    typed(shell, "30;20");
    shell.press_key(Key::Space);
    let steps = shell.app().undo_step_count();
    assert!(shell.app().is_dirty());
    for key in [Key::S, Key::Z] {
        shell.key_once(key, ctrl());
    }
    shell.press_key_once(Key::R);
    assert!(shell.wait_until(|shell| {
        shell.step();
        shell.app().file_activity_idle() && shell.app().undo_step_count() < steps
    }));
    idle(shell);
    assert_eq!(shell.app().undo_step_count(), steps - 1);
    assert_eq!(shell.app().tool_hint_key(), "hint-rectangle");
    let saved = held.file();
    let copy = held.directory.path().join("read.ketchup");
    std::fs::copy(saved, &copy).unwrap();
    let mut again = Shell::new();
    assert!(again.app_mut().open_document_path(&copy));
    assert!(again.app().document_snapshot().occurrences().count() > 1);
}
