//! What is asked for while a confirmed edit is calculated is done after it, in order, and
//! what is not done is told: closing the window, another document, saving, the clipboard,
//! clicks and typed values.
#![cfg(unix)]

use crate::harness::{self, ctrl};
use crate::solids_by_hand::{
    assert_close, at, boxed_with, click, gated_worker, idle, point_at, solids, typed, v,
};
use eframe::egui::accesskit::Role;
use eframe::egui::{Key, Pos2, ViewportCommand, vec2};
use harness::Shell;
use ketchup_app::recent_files::MemoryRecentFiles;
use ketchup_app::{AppCommand, DockTab, KetchupApp, dialogs::ScriptedFileDialogs};
use ketchup_model::document::RuleProgramSource;
use std::collections::BTreeMap;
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

    /// The document of the program `source`, which makes one part and owns the document.
    fn of_program(source: &str) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("box.ketchup");
        let mut session = ketchup_application::DocumentSession::new(Default::default());
        let program = RuleProgramSource {
            variants: Default::default(),
            file_name: "part.star".into(),
            source: source.into(),
            overrides: Default::default(),
        };
        session.apply_rule_program(program, false).unwrap();
        session.save(&path, Default::default()).unwrap();
        drop(session);
        let script = ScriptedFileDialogs::new().queue_open(&path);
        let mut shell = boxed_with(script.clone());
        shell.click_menu_command("menu-file", AppCommand::Open);
        assert!(shell.wait_until(|shell| {
            shell.settle();
            let snapshot = shell.app().document_snapshot();
            snapshot.occurrences().any(|part| part.name() == "part")
                && shell.app().exact_render_body_count() == 1
                && !shell.app().exact_evaluation_running()
        }));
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
        // Beside the file lies the recovery copy of what this window changed since.
        let aside = tempfile::tempdir().unwrap();
        let copy = aside.path().join("copy.ketchup");
        std::fs::copy(self.file(), &copy).unwrap();
        let script = ScriptedFileDialogs::new().queue_open(&copy);
        let mut shell = boxed_with(script);
        shell.click_menu_command("menu-file", AppCommand::Open);
        idle(&mut shell);
        volumes(&shell)
    }

    fn text(&self, key: &str) -> String {
        self.shell.catalog().text(key)
    }

    fn text_of(&self, key: &str, name: &str) -> String {
        let name = BTreeMap::from([("name", name.to_owned())]);
        self.shell.catalog().format(key, &name)
    }

    /// Types each letter of `text` in a frame of its own while the edit is calculated.
    fn type_meanwhile(&mut self, text: &str) {
        for character in text.chars() {
            self.shell.type_text_once(&character.to_string());
        }
        assert!(self.shell.app().confirmation_running());
    }

    fn tool(&self) -> &'static str {
        self.shell.app().tool_hint_key()
    }

    /// The hint of the tool `command` chooses.
    fn hint_of(command: AppCommand) -> &'static str {
        let mut shell = Shell::new();
        shell.click_command(command);
        shell.app().tool_hint_key()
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
    held.shell.press_key_once(Key::Delete);
    held.shell.click_row("Box-1    100 × 60 × 20 mm");
    held.answer();
    // Delete was not given for the part chosen after it.
    assert_eq!(held.volumes().len(), 2);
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

/// What a panel, a list or the scene tabs change at once gave the edit up.
#[test]
fn an_edit_made_in_a_panel_waits_for_the_edit() {
    type Act = fn(&mut Held);
    type Done = fn(&Held) -> bool;
    let cases: [(&str, Act, Done); 3] = [
        (
            "the eye of a row",
            |held| {
                let eye = held.text_of("outliner-hide-part", "Box-1");
                held.shell.click_button_label_once(&eye);
            },
            |held| {
                let snapshot = held.shell.app().document_snapshot();
                snapshot.occurrences().all(|part| !part.visible())
            },
        ),
        (
            "a new scene",
            |held| {
                let add = held.text("scenes-add");
                held.shell.click_button_label_once(&add);
            },
            |held| held.shell.app().saved_views().len() == 1,
        ),
        (
            "hiding the layers",
            |held| {
                let hide = held.text("tags-hide-all");
                held.shell.click_button_label_once(&hide);
            },
            |held| {
                let snapshot = held.shell.app().document_snapshot();
                snapshot.tags().all(|tag| !tag.visible())
            },
        ),
    ];
    for (what, act, done) in cases {
        let mut held = Held::new();
        let create = held.text("tags-create");
        held.shell.click_button_label(&create);
        held.shell.type_text("Walls");
        held.shell.press_key(Key::Enter);
        held.shell.settle();
        held.pick_fillet();
        held.hold();
        held.confirm("5");
        act(&mut held);
        assert!(held.shell.app().confirmation_running(), "{what}");
        held.answer();
        let digest = held.shell.app().action_digest().to_owned();
        assert!(done(&held), "{what}: {digest}");
        // `solids` counts hidden parts as well.
        assert_volumes(&held.volumes(), &[BOX_MM3 - FILLET_5_MM3], what);
    }
}

/// Its letters chose tools behind the dialog, and the digit became the name.
#[test]
fn a_name_typed_meanwhile_goes_to_the_dialog_asked_for_before_it() {
    let mut held = Held::new();
    held.pick_fillet();
    held.hold();
    held.confirm("5");
    held.shell.press_key_once(Key::F2);
    held.type_meanwhile("Noha 2");
    held.shell.press_key_once(Key::Enter);
    held.answer();
    let snapshot = held.shell.app().document_snapshot();
    let names = (snapshot.occurrences())
        .map(|part| part.name().to_owned())
        .collect::<Vec<_>>();
    assert_eq!(names, ["Noha 2"], "{}", held.shell.app().action_digest());
    assert!(!held.shell.app().rename_occurrence_visible());
    assert_eq!(held.tool(), Held::hint_of(AppCommand::Select));
    assert_volumes(&held.volumes(), &[BOX_MM3 - FILLET_5_MM3], "the edit");
}

/// A tool chosen after the dialog waits until the dialog is closed.
#[test]
fn a_tool_chosen_meanwhile_does_not_start_behind_a_dialog() {
    let mut held = Held::new();
    held.pick_fillet();
    held.hold();
    held.confirm("5");
    held.shell.press_key_once(Key::F2);
    held.shell.click_command_once(AppCommand::Circle);
    assert!(held.shell.app().confirmation_running());
    held.answer();
    assert!(held.shell.app().rename_occurrence_visible());
    assert_ne!(held.tool(), Held::hint_of(AppCommand::Circle));
    held.shell.type_text("Leg");
    held.shell.press_key(Key::Enter);
    held.shell.settle();
    assert!(!held.shell.app().rename_occurrence_visible());
    assert_eq!(held.tool(), Held::hint_of(AppCommand::Circle));
}

#[test]
fn the_command_search_opens_at_once_and_its_command_waits() {
    let mut held = Held::new();
    held.pick_fillet();
    held.hold();
    held.confirm("5");
    held.shell.key_once(Key::K, harness::ctrl());
    held.type_meanwhile("circle");
    assert!(held.shell.has_visible_label("circle"), "the search has it");
    held.shell.press_key_once(Key::Enter);
    assert!(held.shell.app().confirmation_running());
    held.answer();
    assert_eq!(held.tool(), Held::hint_of(AppCommand::Circle));
    assert_volumes(&held.volumes(), &[BOX_MM3 - FILLET_5_MM3], "the edit");
}

/// The cut opens at once, and a click before it still meets what was shown then.
#[test]
fn the_section_opens_at_once_and_a_click_before_it_keeps_its_face() {
    let mut held = Held::new();
    held.pick_fillet();
    held.hold();
    held.confirm("5");
    held.shell.press_key_once(Key::P);
    let top = at(&held.shell, v(50.0, 30.0, 20.0));
    held.shell.click_at_once(top);
    held.shell.open_menu("menu-view");
    let section = held.shell.app().command_label(AppCommand::Section);
    held.shell.click_button_label_once(&section);
    assert!(held.shell.app().confirmation_running());
    assert!(held.shell.app().section().is_some(), "the cut is open");
    held.answer();
    assert!(held.shell.app().section().is_some(), "it stays open");
    typed(&mut held.shell, "10");
    let pushed = BOX_MM3 - FILLET_5_MM3 + 10.0 * 100.0 * 55.0;
    assert_volumes(&held.volumes(), &[pushed], "the top face");
}

/// The value was given to the menu or the review, which threw it away.
#[test]
fn a_value_typed_meanwhile_is_not_lost_to_an_open_menu_or_review() {
    for over in ["menu", "review"] {
        let mut held = Held::new();
        if over == "review" {
            held.shell.key(Key::A, harness::ctrl());
            held.shell.click_submenu_command(
                "menu-tools",
                "menu-tools-analysis",
                AppCommand::ReviewSteadyThermal,
            );
        }
        held.pick_fillet();
        held.hold();
        held.confirm("5");
        held.shell.press_key_once(Key::P);
        let top = at(&held.shell, v(50.0, 30.0, 20.0));
        held.shell.click_at_once(top);
        held.type_meanwhile("10");
        held.shell.press_key_once(Key::Enter);
        if over == "review" {
            let title = held.text("thermal-review-title");
            let title = held.shell.label_rect(&title).center();
            held.shell.move_pointer(title);
        } else {
            held.shell.open_menu("menu-file");
        }
        held.answer();
        let pushed = BOX_MM3 - FILLET_5_MM3 + 10.0 * 100.0 * 55.0;
        let what = format!("{over}: {}", held.shell.app().action_digest());
        assert_volumes(&held.volumes(), &[pushed], &what);
    }
}

/// The window under the pointer took the Esc the status line offers.
#[test]
fn esc_over_a_window_stops_the_calculation_first() {
    let mut held = Held::new();
    (held.shell).click_menu_command("menu-window", AppCommand::MaterialTakeoff);
    held.shell.close_menu("menu-window");
    let title = held.text("window-material-takeoff");
    held.pick_fillet();
    held.hold();
    held.confirm("5");
    let over = held.shell.label_rect(&title).center() + vec2(0.0, 1.0);
    held.shell.move_pointer(over);
    held.shell.press_key_once(Key::Escape);
    assert!(!held.shell.app().confirmation_running());
    held.says("digest-exact-calculation-cancelled");
    assert!(held.shell.has_visible_label(&title), "the window stays");
    held.shell.press_key_once(Key::Escape);
    held.shell.step();
    assert!(!held.shell.has_role_and_label(Role::Window, &title));
    held.answer();
    assert_volumes(&held.volumes(), &[BOX_MM3], "stopped");
}

/// New threw away what was asked for after it. A tool is for any document; the eye was that
/// of a part of the old one.
#[test]
fn what_follows_a_new_document_is_done_in_it_or_said_to_be_left_out() {
    let mut held = Held::new();
    held.pick_fillet();
    held.hold();
    held.confirm("5");
    held.shell.key_once(Key::S, harness::ctrl());
    held.shell.key_once(Key::N, harness::ctrl());
    held.shell.press_key_once(Key::C);
    let eye = held.text_of("outliner-hide-part", "Box-1");
    held.shell.click_button_label_once(&eye);
    held.answer();
    assert_volumes(&held.volumes(), &[], "the new document");
    assert_eq!(held.tool(), Held::hint_of(AppCommand::Circle));
    held.says("digest-waiting-dropped");
    assert_volumes(&held.saved(), &[BOX_MM3 - FILLET_5_MM3], "the file");
}

/// A click on a menu command, and the one frame that takes it.
fn pick(held: &mut Held, menu: &str, command: AppCommand) {
    held.shell.open_menu(menu);
    held.shell.click_command_once(command);
    assert!(held.shell.app().confirmation_running());
}

/// Types `value` into the field of a parameter in the dock while an edit is calculated.
fn set_parameter(held: &mut Held, name: &str, value: &str) {
    let field = held.text_of("params-field", name);
    held.shell.focus_text_input_once(&field);
    held.shell.key_once(Key::A, harness::ctrl());
    held.type_meanwhile(value);
    held.shell.press_key_once(Key::Enter);
    held.shell.step();
}

/// Only the last of them ran, and it was refused because the one before still did.
#[test]
fn parameters_set_meanwhile_are_all_set_and_saved() {
    let source = "w = param(\"width\", 100)\nh = param(\"height\", 20)\n\
                  box(\"part\", (w, 60, h))\n";
    let mut held = Held::of_program(source);
    held.pick_fillet();
    held.shell.show_dock_tab(DockTab::Program);
    held.hold();
    held.confirm("5");
    set_parameter(&mut held, "width", "130");
    set_parameter(&mut held, "height", "30");
    held.shell.key_once(Key::S, harness::ctrl());
    held.answer();
    let saved = held.shell.wait_until(|shell| {
        shell.settle();
        shell.app().nothing_waits() && !shell.app().is_dirty()
    });
    let what = held.shell.app().action_digest().to_owned();
    assert!(saved, "{what}");
    idle(&mut held.shell);
    let expected = 130.0 * 60.0 * 30.0 - FILLET_5_MM3 * 1.3;
    assert_volumes(&held.volumes(), &[expected], &what);
    assert_volumes(&held.saved(), &[expected], "the file");
}

/// Tab went to the Undo button, the count was lost and Enter stopped the edit.
#[test]
fn tab_typed_meanwhile_goes_to_the_next_field_of_the_dialog() {
    let mut held = Held::new();
    held.pick_fillet();
    held.hold();
    held.confirm("5");
    pick(&mut held, "menu-model", AppCommand::LinearPattern);
    held.type_meanwhile("150");
    held.shell.press_key_once(Key::Tab);
    held.type_meanwhile("4");
    held.shell.press_key_once(Key::Enter);
    assert!(held.shell.app().confirmation_running(), "Enter stopped it");
    held.answer();
    let what = held.shell.app().action_digest().to_owned();
    let inputs = held.shell.app().linear_pattern_inputs();
    let inputs = inputs.map(|(_, spacing, count)| (spacing.to_owned(), count.to_owned()));
    assert_eq!(inputs, Some(("150".into(), "4".into())), "{what}");
    assert!(held.shell.app().pattern_preview_is_current(), "{what}");
    held.shell.press_key(Key::Enter);
    let made = held.shell.wait_until(|shell| {
        shell.settle();
        shell.app().document_snapshot().occurrences().count() == 4
    });
    assert!(made, "{}", held.shell.app().action_digest());
    idle(&mut held.shell);
    assert_volumes(&held.volumes(), &[BOX_MM3 - FILLET_5_MM3; 4], "the pattern");
}

/// The spacing became the name of the part.
#[test]
fn keys_typed_for_the_second_of_two_dialogs_wait_for_it() {
    let mut held = Held::new();
    held.pick_fillet();
    held.hold();
    held.confirm("5");
    held.shell.press_key_once(Key::F2);
    pick(&mut held, "menu-model", AppCommand::LinearPattern);
    held.type_meanwhile("150");
    held.answer();
    assert!(held.shell.app().rename_occurrence_visible());
    held.shell.type_text("Leg");
    held.shell.press_key(Key::Enter);
    held.shell.settle();
    let snapshot = held.shell.app().document_snapshot();
    assert!(snapshot.occurrences().all(|part| part.name() == "Leg"));
    let inputs = held.shell.app().linear_pattern_inputs();
    let what = held.shell.app().action_digest();
    assert_eq!(inputs.map(|(_, spacing, _)| spacing), Some("150"), "{what}");
}

fn all_shown(held: &Held) -> bool {
    let snapshot = held.shell.app().document_snapshot();
    snapshot.occurrences().all(|part| part.visible())
}

/// The edit asked for first was stopped and the click meant to be undone was done.
#[test]
fn undo_takes_back_the_last_thing_asked_for_and_only_then_stops_the_edit() {
    let mut held = Held::new();
    let eye = held.text_of("outliner-hide-part", "Box-1");
    held.pick_fillet();
    held.hold();
    held.confirm("5");
    held.shell.click_button_label_once(&eye);
    held.shell.key_once(Key::Z, harness::ctrl());
    assert!(held.shell.app().confirmation_running(), "the edit goes on");
    held.says("digest-waiting-taken-back");
    held.answer();
    assert!(all_shown(&held));
    assert_volumes(&held.volumes(), &[BOX_MM3 - FILLET_5_MM3], "the edit");

    // Undo after Save takes back what was asked for before it, once the file has it.
    let mut held = Held::new();
    held.pick_fillet();
    held.hold();
    held.confirm("5");
    held.shell.click_button_label_once(&eye);
    held.shell.key_once(Key::S, harness::ctrl());
    held.shell.key_once(Key::Z, harness::ctrl());
    held.answer();
    assert!(all_shown(&held));
    assert!(held.shell.app().is_dirty());
    assert_volumes(&held.saved(), &[BOX_MM3 - FILLET_5_MM3], "the file");

    let mut held = Held::new();
    held.pick_fillet();
    held.hold();
    held.confirm("5");
    held.shell.key_once(Key::Z, harness::ctrl());
    assert!(!held.shell.app().confirmation_running());
    held.says("digest-exact-calculation-cancelled");
}

/// Nothing showed that the click was taken, so a second one made a second scene.
#[test]
fn a_click_that_waits_says_so_and_the_same_click_again_is_not_done_twice() {
    let mut held = Held::new();
    let add = held.text("scenes-add");
    held.pick_fillet();
    held.hold();
    held.confirm("5");
    held.shell.click_button_label_once(&add);
    held.says("digest-waits-for-edit");
    held.shell.click_button_label_once(&add);
    held.says("digest-waits-for-edit");
    held.answer();
    assert_eq!(held.shell.app().saved_views().len(), 1);
    let digest = held.shell.app().action_digest();
    assert_ne!(digest, held.text("digest-waits-for-edit"));
}

/// The scene came last and took away the section opened after it.
#[test]
fn what_is_looked_at_after_a_scene_with_layers_stays() {
    let mut held = Held::new();
    let create = held.text("tags-create");
    held.shell.click_button_label(&create);
    held.shell.type_text("Walls");
    held.shell.press_key(Key::Enter);
    let hide = held.text("tags-hide-all");
    held.shell.click_button_label(&hide);
    let add = held.text("scenes-add");
    held.shell.click_button_label(&add);
    let show = held.text("tags-show-all");
    held.shell.click_button_label(&show);
    let (_, name) = held.shell.app().saved_views()[0].clone();
    let tab = held.text_of("scenes-tab", &name);
    (held.shell).click_menu_command("menu-view", AppCommand::ZoomIn);
    let point = v(100.0, 60.0, 20.0);
    let zoomed = at(&held.shell, point);
    held.pick_fillet();
    held.hold();
    held.confirm("5");
    held.shell.click_button_label_once(&tab);
    // The tab waits for a second click.
    let section = held.shell.app().command_label(AppCommand::Section);
    held.shell.open_menu("menu-view");
    let scene = at(&held.shell, point);
    assert!(
        scene.distance(zoomed) > 1.0,
        "the scene is looked at at once"
    );
    held.shell.click_button_label_once(&section);
    assert!(held.shell.app().section().is_some());
    assert!(held.shell.app().confirmation_running());
    held.answer();
    assert!(held.shell.app().section().is_some(), "it stays open");
    let snapshot = held.shell.app().document_snapshot();
    let digest = held.shell.app().action_digest();
    assert!(snapshot.tags().all(|tag| !tag.visible()), "{digest}");
}

/// Two boxes: the default one and another drawn beside it, 30 x 20 x 20.
fn two_boxes() -> Held {
    let mut held = Held::new();
    let shell = &mut held.shell;
    shell.press_key(Key::R);
    click(shell, v(-60.0, 25.0, 0.0));
    point_at(shell, v(-30.0, 45.0, 0.0));
    typed(shell, "30;20");
    shell.press_key(Key::P);
    typed(shell, "20");
    shell.press_key(Key::Space);
    idle(shell);
    assert_eq!(held.volumes().len(), 2);
    held
}

fn other_row(held: &Held) -> String {
    let labels = held.shell.visible_button_labels();
    let found = labels
        .into_iter()
        .find(|label| label.contains("30 × 20 × 20"));
    found.expect("the row of the small box")
}

/// Delete was given for the big box, and took away the small one chosen after it.
#[test]
fn delete_never_hits_a_part_chosen_after_it() {
    let mut held = two_boxes();
    let other = other_row(&held);
    (held.shell).click_menu_command("menu-model", AppCommand::Hole);
    let place = at(&held.shell, v(50.0, 30.0, 20.0));
    held.hold();
    held.shell.click_at_once(place);
    held.shell.key_once(Key::S, harness::ctrl());
    held.shell.press_key_once(Key::Delete);
    assert!(!held.shell.app().nothing_waits(), "the hole is checked");
    held.shell.click_button_label_once(&other);
    held.answer();
    let saved = held.shell.wait_until(|shell| {
        shell.settle();
        shell.app().nothing_waits() && !shell.app().is_dirty()
    });
    let what = held.shell.app().action_digest().to_owned();
    assert!(saved, "{what}");
    held.says("digest-waiting-dropped");
    let mut found = held.volumes();
    found.sort_by(f64::total_cmp);
    assert_eq!(found.len(), 2, "{what}");
    assert!(found[1] < BOX_MM3 - 1.0, "the hole: {found:?}");
}

/// The rename dialog holds Delete back; the part chosen beside it is another one.
#[test]
fn delete_held_back_by_a_dialog_never_hits_a_part_chosen_beside_it() {
    let mut held = two_boxes();
    let other = other_row(&held);
    let eye = held.text_of("outliner-hide-part", "Box-1");
    held.pick_fillet();
    held.hold();
    held.confirm("5");
    held.shell.press_key_once(Key::F2);
    pick(&mut held, "menu-edit", AppCommand::Delete);
    held.shell.click_button_label_once(&eye);
    held.answer();
    assert!(held.shell.app().rename_occurrence_visible());
    assert_eq!(held.volumes().len(), 2, "Delete waits for the dialog");
    assert!(all_shown(&held), "so does the eye");
    held.shell.click_row(&other);
    held.says("digest-waiting-dropped");
    held.shell.press_key(Key::Escape);
    held.shell.settle();
    assert!(!held.shell.app().rename_occurrence_visible());
    assert_eq!(held.volumes().len(), 2, "nothing is deleted");
    let snapshot = held.shell.app().document_snapshot();
    let hidden = (snapshot.occurrences())
        .filter(|part| !part.visible())
        .map(|part| part.name().to_owned())
        .collect::<Vec<_>>();
    // The eye was that of a part, whichever is chosen.
    assert_eq!(hidden, ["Box-1 #1"]);
}
