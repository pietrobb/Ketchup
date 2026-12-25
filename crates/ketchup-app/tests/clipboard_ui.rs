//! Ctrl+C, Ctrl+X and Ctrl+V within one document take every part Edit > Copy and
//! Edit > Paste take, also those another document cannot be given (R1223og-MV-1, SE-3).
use crate::harness;

use eframe::egui::{Key, Pos2};
use harness::{BoxPart, Shell, ctrl, replace_scene_with_boxes, shift};
use ketchup_app::AppCommand;
use ketchup_interaction::Vec3;
use ketchup_model::document::{OccurrenceId, Snapshot};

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

/// A document of one 300 × 200 × 100 part an edit program made, seen with room around it.
fn part() -> Shell {
    let mut shell = Shell::new();
    replace_scene_with_boxes(
        shell.app_mut(),
        &[BoxPart {
            name: "A",
            size_mm: [300.0, 200.0, 100.0],
            origin_mm: [0.0; 3],
        }],
    );
    shell.show_exact_parts(3);
    shell
}

/// The same part with a hole drilled at (100, 60).
fn drilled() -> Shell {
    let mut shell = part();
    let features = shell.app().document_snapshot().features().count();
    shell.click_menu_command("menu-model", AppCommand::Hole);
    let hole = at(&shell, 100.0, 60.0, 100.0);
    shell.move_pointer(hole);
    shell.click_at(hole);
    assert!(shell.wait_until(|shell| {
        shell.step();
        shell.app().document_snapshot().features().count() > features
            && !shell.app().exact_evaluation_running()
    }));
    shell.press_key(Key::Escape);
    shell.press_key(Key::Space);
    shell
}

fn origins(snapshot: &Snapshot) -> Vec<(OccurrenceId, u64, [f64; 3])> {
    snapshot
        .occurrences()
        .map(|occurrence| {
            let matrix = *snapshot
                .world_transform_for_occurrence(occurrence.id())
                .unwrap()
                .matrix();
            (
                occurrence.id(),
                occurrence.definition_id().0,
                [matrix[3], matrix[7], matrix[11]],
            )
        })
        .collect()
}

fn no_sentence(shell: &Shell, text: &str) {
    assert!(
        text.starts_with("Ketchup selection v1 "),
        "the system clipboard got {text:?}"
    );
    assert!(!text.contains(&shell.catalog().text("digest-clipboard-unsupported")));
}

#[test]
fn ctrl_c_and_ctrl_v_copy_a_part_another_document_cannot_take() {
    for (case, mut shell) in [("made by a program", part()), ("drilled", drilled())] {
        let before = shell.app().canonical_digest();
        let source = origins(&shell.app().document_snapshot());
        let undo = shell.app().undo_step_count();
        shell.click_at(at(&shell, 220.0, 150.0, 100.0));
        let text = shell.native_copy();
        no_sentence(&shell, &text);
        let copied = shell.app().action_digest().to_owned();
        assert_ne!(
            copied,
            shell.catalog().text("digest-clipboard-unsupported"),
            "{case}"
        );
        shell.native_paste_text(&text);
        let pasted = origins(&shell.app().document_snapshot());
        assert_eq!(
            pasted.len(),
            source.len() + 1,
            "{case}: {}",
            shell.app().action_digest()
        );
        // The copy shares the part's shape and lies where Edit > Paste puts it.
        let (_, definition, origin) = *pasted.last().unwrap();
        assert_eq!(definition, source[0].1, "{case}");
        assert_eq!(origin, [100.0, 100.0, 0.0], "{case}");
        assert_eq!(shell.app().undo_step_count(), undo + 1, "{case}");
        // Once more, then both are undone one by one.
        shell.native_paste_text(&text);
        assert_eq!(shell.app().occurrence_count(), source.len() + 2, "{case}");
        shell.key(Key::Z, ctrl());
        shell.key(Key::Z, ctrl());
        assert_eq!(shell.app().canonical_digest(), before, "{case}");

        // Edit > Copy says the same as Ctrl+C.
        shell.press_key(Key::Escape);
        shell.click_at(at(&shell, 220.0, 150.0, 100.0));
        shell.click_menu_command("menu-edit", AppCommand::Copy);
        assert_eq!(shell.app().action_digest(), copied, "{case}");
        shell.click_menu_command("menu-edit", AppCommand::Paste);
        assert_eq!(shell.app().occurrence_count(), source.len() + 1, "{case}");
    }
}

#[test]
fn ctrl_v_brings_back_a_drilled_part_ctrl_x_took() {
    let mut shell = drilled();
    let features = shell.app().document_snapshot().features().count();
    shell.click_at(at(&shell, 220.0, 150.0, 100.0));
    let text = shell.native_cut();
    no_sentence(&shell, &text);
    assert_eq!(shell.app().occurrence_count(), 0);
    shell.native_paste_text(&text);
    let pasted = origins(&shell.app().document_snapshot());
    assert_eq!(pasted.len(), 1, "{}", shell.app().action_digest());
    assert_eq!(pasted[0].2, [100.0, 100.0, 0.0]);
    assert_eq!(
        shell.app().document_snapshot().features().count(),
        features,
        "the hole comes with the part"
    );
    shell.key(Key::Z, ctrl());
    assert_eq!(shell.app().occurrence_count(), 0);
    shell.key(Key::Z, ctrl());
    assert_eq!(shell.app().occurrence_count(), 1);
}

#[test]
fn a_copy_that_only_its_document_has_replaces_an_older_one_and_is_refused_elsewhere() {
    // A plain box, which another window can be given.
    let mut other = Shell::new();
    other.click_at(other.top_face_centre(1));
    let portable = other.native_copy();
    let mut shell = drilled();
    shell.click_at(at(&shell, 220.0, 150.0, 100.0));
    let local = shell.native_copy();
    assert_ne!(local, portable);

    let before = other.app().canonical_digest();
    other.native_paste_text(&local);
    assert_eq!(
        other.app().action_digest(),
        other.catalog().text("digest-clipboard-other-document")
    );
    other.click_at(other.top_face_centre(1));
    assert_eq!(other.app().canonical_digest(), before);

    // The same window with another document is another document.
    let _directory = replace_document(&mut shell);
    let count = shell.app().occurrence_count();
    shell.native_paste_text(&local);
    assert_eq!(shell.app().occurrence_count(), count);
    assert_eq!(
        shell.app().action_digest(),
        shell.catalog().text("digest-clipboard-other-document")
    );
    // A portable copy of another window is still placed by a click.
    shell.native_paste_text(&portable);
    assert_eq!(shell.app().occurrence_count(), count);
    shell.click_at(shell.top_face_centre(1));
    assert_eq!(shell.app().occurrence_count(), count + 1);
}

/// Opens another document in the window; its folder lives as long as the test.
fn replace_document(shell: &mut Shell) -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("other.ketchup");
    ketchup_model::persistence::save_atomic(&path, &Shell::new().app().document_snapshot())
        .unwrap();
    assert!(
        shell.app_mut().open_document_path(&path),
        "{}",
        shell.app().action_digest()
    );
    shell.settle();
    directory
}

/// Ctrl+C with nothing selected takes the place of the older transfer as well, and what it
/// writes is no sentence of the window for the user to paste into a letter.
#[test]
fn ctrl_c_with_nothing_to_copy_leaves_no_older_copy_and_no_sentence() {
    let mut shell = Shell::new();
    shell.click_at(shell.top_face_centre(1));
    let copied = shell.native_copy();
    shell.press_key(Key::Escape);
    assert_eq!(shell.app().selected_occurrence_count(), 0);
    let text = shell.native_copy();
    no_sentence(&shell, &text);
    assert_ne!(text, copied);
    let before = shell.app().canonical_digest();
    shell.native_paste_text(&text);
    assert_eq!(
        shell.app().action_digest(),
        shell.catalog().text("command-unavailable-nothing-to-paste")
    );
    shell.click_at(shell.top_face_centre(1));
    assert_eq!(shell.app().canonical_digest(), before);
}

/// Inside an opened group the copy joins the group, at the place of the first board.
#[test]
fn ctrl_v_in_an_opened_group_puts_the_copy_into_it() {
    let mut shell = Shell::new();
    let boxes = ["A", "B"].map(|name| BoxPart {
        name,
        size_mm: [100.0, 60.0, 40.0],
        origin_mm: [if name == "A" { 0.0 } else { 200.0 }, 0.0, 0.0],
    });
    replace_scene_with_boxes(shell.app_mut(), &boxes);
    shell.show_exact_parts(1);
    shell.click_at(at(&shell, 50.0, 30.0, 40.0));
    shell.click_at_with(at(&shell, 250.0, 30.0, 40.0), shift());
    shell.key(Key::G, ctrl());
    shell.press_key(Key::Escape);
    shell.double_click_at(at(&shell, 50.0, 30.0, 40.0));
    assert_eq!(shell.app().edit_context_depth(), 1);
    shell.click_at(at(&shell, 50.0, 30.0, 40.0));
    let text = shell.native_copy();
    shell.native_paste_text(&text);
    let snapshot = shell.app().document_snapshot();
    let parents: Vec<_> = snapshot.occurrences().map(|part| part.parent()).collect();
    assert_eq!(parents.len(), 3, "{}", shell.app().action_digest());
    assert!(parents[0].is_some() && parents.iter().all(|parent| *parent == parents[0]));
    assert_eq!(shell.app().edit_context_depth(), 1, "the group stays open");
}

/// A copy keeps the part as it was: a deleted one is pasted again. Once the shape is gone from
/// the document too, pasting says so and what to do.
#[test]
fn a_deleted_part_is_pasted_again_unless_its_shape_is_gone() {
    for purged in [false, true] {
        let mut shell = drilled();
        shell.click_at(at(&shell, 220.0, 150.0, 100.0));
        let snapshot = shell.app().document_snapshot();
        let name = snapshot.occurrences().next().unwrap().name().to_owned();
        let text = shell.native_copy();
        shell.press_key(Key::Delete);
        assert_eq!(shell.app().occurrence_count(), 0);
        if purged {
            shell.click_menu_command("menu-model", AppCommand::PurgeUnused);
            let before = shell.app().canonical_digest();
            shell.native_paste_text(&text);
            assert_eq!(shell.app().canonical_digest(), before);
            assert_eq!(
                shell.app().action_digest(),
                shell
                    .catalog()
                    .format("copy-refused-shape-gone", &[("name", name)].into())
            );
            // Undo brings the shape back, as the sentence says.
            shell.key(Key::Z, ctrl());
        }
        shell.native_paste_text(&text);
        assert_eq!(
            shell.app().occurrence_count(),
            1,
            "{}",
            shell.app().action_digest()
        );
    }
}
