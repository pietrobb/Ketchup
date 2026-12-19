//! One manual modelling session driven by keyboard shortcuts, clicks and typed
//! values: a rectangle drawn on a face, pushed in as a pocket, the part moved,
//! turned and scaled. Every tool first refuses an invalid value without
//! touching the document, every step is one Undo step, Undo walks back through
//! each earlier document and Redo forward again, and the result survives Save
//! and Open.

use crate::harness::contract::{DocumentState, assert_unchanged, save_open_dialogs};
use crate::harness::{Shell, ctrl, ctrl_shift};
use eframe::egui::{Key, Modifiers, Pos2};
use ketchup_app::AppCommand;
use ketchup_interaction::Vec3;
use std::collections::BTreeMap;

fn exact_worker_path() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_BIN_EXE_ketchup-performance-exact-worker"))
}

fn screen(shell: &Shell, point: Vec3) -> Pos2 {
    shell.app().viewport_position(point).unwrap()
}

/// Types `input` the way keys arrive: its first character opens the value
/// field, which then takes the rest.
fn type_value(shell: &mut Shell, input: &str) {
    let (first, rest) = input.split_at(1);
    shell.type_text(first);
    if !rest.is_empty() {
        shell.type_text(rest);
    }
    assert_eq!(shell.app().value_input(), input);
}

/// Types `input` + Enter and checks the document did not change; the gesture
/// stays armed, so the next typed value replaces the refused one.
fn refused(shell: &mut Shell, step: &str, input: &str) {
    let before = DocumentState::of(shell);
    type_value(shell, input);
    shell.press_key(Key::Enter);
    assert_unchanged(
        shell,
        &before,
        step,
        &format!("the invalid value {input:?}"),
    );
}

/// Types `input` + Enter and checks it made exactly one new Undo step.
fn applied(shell: &mut Shell, step: &str, input: &str, history: &mut Vec<String>) {
    let undo = shell.app().undo_step_count();
    type_value(shell, input);
    shell.press_key(Key::Enter);
    assert_eq!(
        shell.app().undo_step_count(),
        undo + 1,
        "{step}: one Undo step: {}",
        shell.app().action_digest()
    );
    let digest = shell.app().canonical_digest();
    assert_ne!(Some(&digest), history.last(), "{step} changed nothing");
    history.push(digest);
}

#[test]
fn a_keyboard_driven_session_refuses_bad_values_and_walks_its_history_both_ways() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("session.ketchup");
    let mut shell = Shell::with_dialogs(save_open_dialogs(&path));
    shell
        .app_mut()
        .connect_exact_worker(exact_worker_path())
        .unwrap();
    assert!(shell.wait_until(|shell| {
        shell.step();
        shell.app().exact_render_body_count() == 1
    }));
    let mut history = vec![shell.app().canonical_digest()];

    // A rectangle on the box's top face, its size typed after the first corner.
    shell.press_key(Key::R);
    shell.click_at(screen(&shell, Vec3::new(20.0, 20.0, 20.0)));
    refused(&mut shell, "Rectangle", "0;20");
    applied(&mut shell, "Rectangle", "30;20", &mut history);

    // The drawn rectangle is selected; Push/Pull sinks it as a pocket.
    shell.press_key(Key::P);
    refused(&mut shell, "Push/Pull", "0");
    applied(&mut shell, "Push/Pull", "-5", &mut history);

    // The part is picked and moved: a base point, the pointer showing the
    // direction, then the typed distance. Rotate likewise takes its centre and
    // reference arm by clicks and its angle typed.
    // The pocketed part is an exact body now; picks wait until it is shown.
    assert!(shell.wait_until(|shell| {
        shell.step();
        shell.app().exact_render_body_count() == 1
    }));
    let base = Vec3::new(80.0, 50.0, 20.0);
    shell.press_key(Key::Space);
    shell.click_at(screen(&shell, base));
    shell.press_key(Key::M);
    shell.click_at(screen(&shell, base));
    shell.move_pointer(screen(&shell, base + Vec3::new(40.0, 0.0, 0.0)));
    refused(&mut shell, "Move", "5+");
    applied(&mut shell, "Move", "150", &mut history);
    // The part now stands 150 mm further along x.
    let centre = Vec3::new(200.0, 30.0, 20.0);
    shell.press_key(Key::Q);
    shell.click_at(screen(&shell, centre));
    shell.click_at(screen(&shell, centre + Vec3::new(25.0, 0.0, 0.0)));
    shell.move_pointer(screen(&shell, centre + Vec3::new(0.0, 25.0, 0.0)));
    refused(&mut shell, "Rotate", "9q");
    applied(&mut shell, "Rotate", "90", &mut history);
    shell.click_menu_command("menu-tools", AppCommand::Scale);
    refused(&mut shell, "Scale", "1");
    applied(&mut shell, "Scale", "2", &mut history);

    // Undo revisits every earlier document in turn, Redo every later one.
    shell.press_key(Key::Escape);
    for expected in history.iter().rev().skip(1) {
        shell.key(Key::Z, ctrl());
        assert_eq!(&shell.app().canonical_digest(), expected, "Undo walks back");
    }
    assert!(!shell.app().can_undo(), "the session made no hidden steps");
    for expected in history.iter().skip(1) {
        shell.key(Key::Y, ctrl());
        assert_eq!(
            &shell.app().canonical_digest(),
            expected,
            "Redo walks forward"
        );
    }

    let saved = shell.app().canonical_digest();
    shell.click_menu_command("menu-file", AppCommand::SaveAs);
    shell.click_menu_command("menu-file", AppCommand::New);
    assert_ne!(shell.app().canonical_digest(), saved);
    shell.click_menu_command("menu-file", AppCommand::Open);
    assert_eq!(shell.app().canonical_digest(), saved);
}

/// Presses a shortcut whose command cannot run now and checks it says why
/// without touching the document.
fn shortcut_refused(shell: &mut Shell, key: Key, modifiers: Modifiers, reason_key: &str) {
    let before = DocumentState::of(shell);
    shell.key(key, modifiers);
    assert_unchanged(
        shell,
        &before,
        &format!("{key:?}"),
        "an unavailable shortcut",
    );
    assert_eq!(
        shell.app().action_digest(),
        shell.catalog().text(reason_key)
    );
}

/// Runs a shortcut and checks it made exactly one new Undo step.
fn shortcut_applied(shell: &mut Shell, key: Key, modifiers: Modifiers, history: &mut Vec<String>) {
    let undo = shell.app().undo_step_count();
    shell.key(key, modifiers);
    assert_eq!(
        shell.app().undo_step_count(),
        undo + 1,
        "{key:?}: one Undo step: {}",
        shell.app().action_digest()
    );
    history.push(shell.app().canonical_digest());
}

#[test]
fn a_group_is_built_opened_and_taken_apart_by_shortcuts() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("groups.ketchup");
    let mut shell = Shell::with_dialogs(save_open_dialogs(&path));
    shell
        .app_mut()
        .connect_exact_worker(exact_worker_path())
        .unwrap();
    let mut history = vec![shell.app().canonical_digest()];
    shortcut_refused(
        &mut shell,
        Key::Z,
        ctrl(),
        "command-unavailable-nothing-to-undo",
    );

    // A copy of the box beside it, both grouped.
    shell.click_at(shell.top_face_centre(1));
    shortcut_applied(&mut shell, Key::D, ctrl(), &mut history);
    shell.key(Key::Z, Modifiers::SHIFT);
    shell.key(Key::A, ctrl());
    shortcut_applied(&mut shell, Key::G, ctrl(), &mut history);
    shell.press_key(Key::Escape);

    // Once the exact faces are shown (one body, both parts share it) a click
    // picks the part it lands on.
    assert!(shell.wait_until(|shell| {
        shell.step();
        shell.app().exact_render_body_count() == 1
    }));
    shell.click_at(shell.top_face_centre(1));
    assert_eq!(shell.app().selected_occurrence_count(), 1);

    // Inside the opened group a click picks one part; changing what the group
    // holds is refused by name until the group is left again.
    shell.double_click_at(shell.top_face_centre(2));
    assert_eq!(shell.app().edit_context_depth(), 1);
    shell.click_at(shell.top_face_centre(2));
    assert_eq!(shell.app().selected_occurrence_count(), 1);
    shortcut_refused(
        &mut shell,
        Key::Delete,
        Modifiers::NONE,
        "command-unavailable-open-group",
    );
    shortcut_refused(&mut shell, Key::D, ctrl(), "command-unavailable-open-group");
    shell.press_key(Key::Escape);
    shell.press_key(Key::Escape);
    assert_eq!(shell.app().edit_context_depth(), 0);
    // A viewport click picks a part, so the group itself is picked in the
    // outliner, then taken apart by its shortcut.
    shell.click_row(&shell.catalog().format(
        "outliner-group",
        &BTreeMap::from([("name", "Group 1".to_owned()), ("count", "2".to_owned())]),
    ));
    shortcut_applied(&mut shell, Key::G, ctrl_shift(), &mut history);
    assert_eq!(shell.app().group_count(), 0);
    assert_eq!(shell.app().selected_occurrence_count(), 2);
    shell.press_key(Key::Escape);
    shell.click_at(shell.top_face_centre(2));
    shortcut_applied(&mut shell, Key::Delete, Modifiers::NONE, &mut history);
    assert_eq!(shell.app().occurrence_count(), 1);

    for expected in history.iter().rev().skip(1) {
        shell.key(Key::Z, ctrl());
        assert_eq!(&shell.app().canonical_digest(), expected, "Undo walks back");
    }
    for expected in history.iter().skip(1) {
        shell.key(Key::Y, ctrl());
        assert_eq!(
            &shell.app().canonical_digest(),
            expected,
            "Redo walks forward"
        );
    }
    let saved = shell.app().canonical_digest();
    shell.click_menu_command("menu-file", AppCommand::SaveAs);
    shell.click_menu_command("menu-file", AppCommand::New);
    shell.click_menu_command("menu-file", AppCommand::Open);
    assert_eq!(shell.app().canonical_digest(), saved);
}

/// Starts one operation on the selected default box and leaves it half done:
/// its preview showing and a value half typed.
fn start_interrupted(shell: &mut Shell, tool: &str) {
    let corner = Vec3::new(20.0, 20.0, 20.0);
    let base = Vec3::new(80.0, 50.0, 20.0);
    match tool {
        "Move" => {
            shell.press_key(Key::M);
            shell.click_at(screen(shell, base));
            shell.move_pointer(screen(shell, base + Vec3::new(40.0, 0.0, 0.0)));
        }
        "Rotate" => {
            shell.press_key(Key::Q);
            shell.click_at(screen(shell, base));
            shell.click_at(screen(shell, base + Vec3::new(25.0, 0.0, 0.0)));
            shell.move_pointer(screen(shell, base + Vec3::new(0.0, 25.0, 0.0)));
        }
        "Scale" => shell.click_menu_command("menu-tools", AppCommand::Scale),
        "Rectangle" => {
            shell.press_key(Key::R);
            shell.click_at(screen(shell, corner));
            shell.move_pointer(screen(shell, corner + Vec3::new(30.0, 10.0, 0.0)));
        }
        "Push/Pull" => {
            shell.move_pointer(shell.top_face_centre(1));
            shell.press_key(Key::P);
            shell.click_at(shell.top_face_centre(1));
            shell.move_pointer(screen(shell, Vec3::new(50.0, 30.0, 30.0)));
        }
        sketch => {
            shell.click_command(match sketch {
                "Line" => AppCommand::Line,
                "Circle" => AppCommand::Circle,
                "Arc" => AppCommand::Arc,
                "Polygon" => AppCommand::Polygon,
                "Ellipse" => AppCommand::Ellipse,
                "Spline" => AppCommand::Spline,
                _ => unreachable!(),
            });
            shell.click_at(screen(shell, corner));
            if matches!(sketch, "Arc" | "Spline") {
                shell.click_at(screen(shell, corner + Vec3::new(30.0, 0.0, 0.0)));
            }
            shell.move_pointer(screen(shell, corner + Vec3::new(30.0, 10.0, 0.0)));
        }
    }
    type_value(shell, "4");
}

/// UI-2 (review 2026-10-15): only Ctrl+Z drops a value being typed with its
/// operation. Ctrl+Shift+Z is the field's own Redo there and cancels nothing.
#[test]
fn ctrl_shift_z_in_a_typed_value_keeps_the_value_and_its_operation() {
    let mut shell = Shell::new();
    shell.click_at(shell.top_face_centre(1));
    shell.key(Key::D, ctrl());
    shell.key(Key::Z, ctrl());
    start_interrupted(&mut shell, "Move");
    let before = DocumentState::of(&shell);
    shell.key(Key::Z, ctrl_shift());
    assert_eq!(shell.app().value_input(), "4");
    assert!(
        shell.app().action_digest().starts_with("Move"),
        "{}",
        shell.app().action_digest()
    );
    assert!(DocumentState::of(&shell) == before);
    shell.press_key(Key::Escape);
}

/// UI-4 (review 2026-10-15): Ctrl+Z while a shape is half drawn, with no value
/// typed, drops the shape and leaves the document's last step alone; the next
/// Ctrl+Z undoes that step.
#[test]
fn ctrl_z_during_a_half_drawn_shape_drops_the_shape_not_an_earlier_step() {
    let corner = Vec3::new(20.0, 20.0, 20.0);
    for (tool, command) in [
        ("Rectangle", AppCommand::Rectangle),
        ("Line", AppCommand::Line),
        ("Circle", AppCommand::Circle),
    ] {
        let mut shell = Shell::new();
        shell.click_at(shell.top_face_centre(1));
        shell.key(Key::D, ctrl());
        let before = DocumentState::of(&shell);
        let undo = shell.app().undo_step_count();
        shell.click_command(command);
        shell.click_at(screen(&shell, corner));
        shell.move_pointer(screen(&shell, corner + Vec3::new(30.0, 10.0, 0.0)));
        // Nothing typed: the value box only shows the pointer's reading.
        shell.key(Key::Z, ctrl());
        assert!(DocumentState::of(&shell) == before, "{tool}");
        assert_eq!(shell.app().undo_step_count(), undo, "{tool}");
        shell.key(Key::Z, ctrl());
        assert_eq!(shell.app().undo_step_count(), undo - 1, "{tool}");
    }
}

#[test]
fn an_interrupted_operation_leaves_document_selection_and_history_as_they_were() {
    let mut shell = Shell::new();
    // One step to undo and one to redo, so an interruption that reaches the
    // history shows.
    shell.click_at(shell.top_face_centre(1));
    shell.key(Key::D, ctrl());
    shell.key(Key::D, ctrl());
    shell.key(Key::Z, ctrl());
    assert_eq!(shell.app().undo_step_count(), 1);
    assert_eq!(shell.app().redo_step_count(), 1);

    let mut failures = Vec::new();
    for tool in [
        "Move",
        "Rotate",
        "Scale",
        "Rectangle",
        "Push/Pull",
        "Line",
        "Circle",
        "Arc",
        "Polygon",
        "Ellipse",
        "Spline",
    ] {
        for how in ["Escape", "Ctrl+Z", "switching to Line"] {
            shell.press_key(Key::Escape);
            shell.press_key(Key::Escape);
            shell.press_key(Key::Space);
            shell.click_at(shell.top_face_centre(1));
            let before = DocumentState::of(&shell);
            start_interrupted(&mut shell, tool);
            match how {
                "Escape" => shell.press_key(Key::Escape),
                "Ctrl+Z" => shell.key(Key::Z, ctrl()),
                _ if tool == "Line" => shell.click_command(AppCommand::Rectangle),
                _ => shell.click_command(AppCommand::Line),
            }
            // Nothing of the interrupted operation is left to confirm.
            shell.press_key(Key::Enter);
            if DocumentState::of(&shell) != before {
                failures.push(format!(
                    "{tool} interrupted by {how} changed the document: {}",
                    shell.app().action_digest()
                ));
                shell.press_key(Key::Escape);
                while shell.app().undo_step_count() > before.undo_steps {
                    shell.key(Key::Z, ctrl());
                }
                while shell.app().undo_step_count() < before.undo_steps {
                    shell.key(Key::Y, ctrl());
                }
            } else if !shell.app().value_input().is_empty() {
                failures.push(format!("{tool} interrupted by {how} kept the typed value"));
            }
            if how != "switching to Line"
                && !(shell.app().selected_occurrence_count() == 1
                    && shell
                        .app()
                        .occurrence_is_selected(ketchup_model::document::OccurrenceId(1)))
            {
                failures.push(format!("{tool} interrupted by {how} lost the selection"));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");

    // Copy changes nothing; Paste and Cut are one Undo step each, and Undo
    // and Redo walk them both ways.
    shell.press_key(Key::Escape);
    shell.press_key(Key::Escape);
    shell.press_key(Key::Space);
    shell.click_at(shell.top_face_centre(1));
    let parts = shell.app().occurrence_count();
    let mut history = vec![shell.app().canonical_digest()];
    let before = DocumentState::of(&shell);
    let text = shell.native_copy();
    assert_unchanged(&shell, &before, "Ctrl+C", "copying");
    let undo = shell.app().undo_step_count();
    shell.native_paste_text(&text);
    assert_eq!(shell.app().undo_step_count(), undo);
    shell.click_at(shell.top_face_centre(1));
    assert_eq!(shell.app().undo_step_count(), undo + 1);
    history.push(shell.app().canonical_digest());
    assert_eq!(shell.app().occurrence_count(), parts + 1);
    shortcut_applied(&mut shell, Key::X, ctrl(), &mut history);
    assert_eq!(shell.app().occurrence_count(), parts);
    for expected in history.iter().rev().skip(1) {
        shell.key(Key::Z, ctrl());
        assert_eq!(&shell.app().canonical_digest(), expected, "Undo walks back");
    }
    for expected in history.iter().skip(1) {
        shell.key(Key::Y, ctrl());
        assert_eq!(
            &shell.app().canonical_digest(),
            expected,
            "Redo walks forward"
        );
    }
}

#[test]
fn an_unreadable_typed_value_is_refused_by_a_reason_that_stays_readable_in_every_tool() {
    let mut shell = Shell::new();
    let mut failures = Vec::new();
    for tool in [
        "Move",
        "Rotate",
        "Scale",
        "Rectangle",
        "Push/Pull",
        "Line",
        "Circle",
        "Arc",
        "Polygon",
        "Ellipse",
        "Spline",
    ] {
        shell.press_key(Key::Escape);
        shell.press_key(Key::Escape);
        shell.press_key(Key::Space);
        shell.click_at(shell.top_face_centre(1));
        let before = DocumentState::of(&shell);
        start_interrupted(&mut shell, tool);
        shell.type_text("q");
        let live = shell.app().action_digest().to_owned();
        shell.press_key(Key::Enter);
        // A few more frames with the pointer still: the reason must not be
        // replaced by the live reading it refused.
        shell.step();
        shell.step();
        if DocumentState::of(&shell) != before {
            failures.push(format!("{tool} applied the unreadable value \"4q\""));
        } else if shell.app().action_digest() == live {
            failures.push(format!(
                "{tool} refused \"4q\" without a reason; it still shows {live:?}"
            ));
        } else if shell.app().value_input() != "4q" {
            failures.push(format!(
                "{tool} replaced the refused \"4q\" with {:?} while the pointer was still",
                shell.app().value_input()
            ));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// UI-5 (review 2026-10-15): a shape dropped by Esc and started again on the
/// same point shows the pointer's reading again. A quick press-and-drag starts
/// the shape in a frame whose pointer is already at the old reading; before,
/// the value box stayed empty because that reading counted as already shown.
#[test]
fn a_shape_started_again_on_the_same_point_shows_its_reading_again() {
    let corner = Vec3::new(20.0, 20.0, 20.0);
    let mut failures = Vec::new();
    for (tool, command) in [
        ("Rectangle", AppCommand::Rectangle),
        ("Line", AppCommand::Line),
        ("Circle", AppCommand::Circle),
        ("Ellipse", AppCommand::Ellipse),
    ] {
        let mut shell = Shell::new();
        let pointer = screen(&shell, corner + Vec3::new(30.0, 10.0, 0.0));
        shell.click_command(command);
        shell.click_at(screen(&shell, corner));
        shell.move_pointer(pointer);
        let reading = shell.app().value_input().to_owned();
        assert!(!reading.is_empty(), "{tool} shows no reading at all");
        shell.press_key(Key::Escape);
        shell.click_command(command);
        shell.flick_press(screen(&shell, corner), pointer);
        shell.step();
        if shell.app().value_input() != reading {
            failures.push(format!(
                "{tool} started again shows {:?}, not {reading:?}",
                shell.app().value_input()
            ));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// A distance typed during a Move gesture travels the way the pointer shows,
/// not along x, and completes that gesture: the next click starts a new Move.
#[test]
fn a_typed_move_distance_follows_the_pointer_direction() {
    let mut shell = Shell::new();
    shell
        .app_mut()
        .connect_exact_worker(exact_worker_path())
        .unwrap();
    assert!(shell.wait_until(|shell| {
        shell.step();
        shell.app().exact_render_body_count() == 1
    }));
    let (origin, _) = shell.app().occurrence_box_geometry(1).unwrap();
    let base = origin + Vec3::new(50.0, 30.0, 20.0);
    shell.press_key(Key::Space);
    shell.click_at(screen(&shell, base));
    shell.press_key(Key::M);
    shell.click_at(screen(&shell, base));
    // Before the pointer shows a way, a distance has no direction.
    refused(&mut shell, "Move without a direction", "150");
    assert!(
        shell.app().action_digest().contains("direction"),
        "the refusal names the missing direction: {}",
        shell.app().action_digest()
    );
    shell.move_pointer(screen(&shell, base + Vec3::new(0.0, 40.0, 0.0)));
    let undo = shell.app().undo_step_count();
    type_value(&mut shell, "150");
    shell.press_key(Key::Enter);
    assert_eq!(
        shell.app().undo_step_count(),
        undo + 1,
        "{}",
        shell.app().action_digest()
    );
    let (moved, _) = shell.app().occurrence_box_geometry(1).unwrap();
    let travel = moved - origin;
    assert!(
        travel.x.abs() < 0.01 && (travel.y - 150.0).abs() < 0.01 && travel.z.abs() < 0.01,
        "150 mm along +y, the way the pointer showed: {travel:?}"
    );

    // Diagonally the distance is measured along the shown direction, and the
    // click that starts it is a new gesture, not the stale one.
    shell.click_menu_command("menu-view", AppCommand::ZoomFit);
    shell.press_key(Key::M);
    let base = moved + Vec3::new(50.0, 30.0, 20.0);
    shell.click_at(screen(&shell, base));
    shell.move_pointer(screen(&shell, base + Vec3::new(30.0, 30.0, 0.0)));
    type_value(&mut shell, "100");
    shell.press_key(Key::Enter);
    assert_eq!(
        shell.app().undo_step_count(),
        undo + 2,
        "{}",
        shell.app().action_digest()
    );
    let (diagonal, _) = shell.app().occurrence_box_geometry(1).unwrap();
    let travel = diagonal - moved;
    let half = 100.0 / 2.0_f64.sqrt();
    assert!(
        (travel.x - half).abs() < 0.05 && (travel.y - half).abs() < 0.05 && travel.z.abs() < 0.01,
        "100 mm along the diagonal: {travel:?}"
    );
}

/// Review 2026-10-15 status N-10: while the gesture showed a way, `12,5` moved by
/// the vector (12, 5, 0) and `2*20` by (2, 20, 0) instead of 12.5 and 40 mm
/// that way. A vector still needs `;`.
#[test]
fn one_typed_length_during_a_move_gesture_is_a_distance_not_a_vector() {
    let mut shell = Shell::new();
    shell
        .app_mut()
        .connect_exact_worker(exact_worker_path())
        .unwrap();
    assert!(shell.wait_until(|shell| {
        shell.step();
        shell.app().exact_render_body_count() == 1
    }));
    let (mut origin, _) = shell.app().occurrence_box_geometry(1).unwrap();
    shell.press_key(Key::Space);
    shell.click_at(screen(&shell, origin + Vec3::new(50.0, 30.0, 20.0)));
    for (input, expected) in [
        ("12.5", Vec3::new(0.0, 12.5, 0.0)),
        ("2*20", Vec3::new(0.0, 40.0, 0.0)),
        ("12;5", Vec3::new(12.0, 5.0, 0.0)),
    ] {
        shell.click_menu_command("menu-view", AppCommand::ZoomFit);
        shell.press_key(Key::M);
        let base = origin + Vec3::new(50.0, 30.0, 20.0);
        shell.click_at(screen(&shell, base));
        shell.move_pointer(screen(&shell, base + Vec3::new(0.0, 40.0, 0.0)));
        type_value(&mut shell, input);
        shell.press_key(Key::Enter);
        let (moved, _) = shell.app().occurrence_box_geometry(1).unwrap();
        let travel = moved - origin;
        assert!(
            (travel - expected).length() < 0.01,
            "{input:?} moved {travel:?}, not {expected:?}: {}",
            shell.app().action_digest()
        );
        origin = moved;
    }
}
