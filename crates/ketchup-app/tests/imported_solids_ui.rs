//! An imported solid is worked on as one drawn here, from the first edit on:
//! its edges take a fillet and a chamfer and its faces a hole (R1223og-PP-16).

use crate::harness;
use crate::solids_by_hand::{assert_close, at, click, idle, placed_solids_of, point_at, typed, v};
use eframe::egui::Key;
use harness::Shell;
use ketchup_app::AppCommand;
use ketchup_app::dialogs::ScriptedFileDialogs;
use ketchup_interaction::Vec3;
use ketchup_model::import::ImportFormat;
use ketchup_model::persistence::ContainerData;
use ketchup_scheduler::ExactWorkerSupervisor;
use std::f64::consts::PI;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

/// The box of `self-authored-box.step`, 10 x 20 x 30 mm from the origin.
const BOX_MM3: f64 = 6_000.0;

fn corpus(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpora/r0/step")
        .join(name)
}

/// The window holding only what `source` holds, `bodies` different solids.
fn imported(format: ImportFormat, source: &Path, bodies: usize) -> Shell {
    let (command, confirm) = match format {
        ImportFormat::Iges => (AppCommand::ImportExactIges, "dialog-import-iges-confirm"),
        _ => (AppCommand::ImportExactStep, "dialog-import-step-confirm"),
    };
    let mut shell = crate::solids_by_hand::boxed_with(
        ScriptedFileDialogs::new()
            .queue_import(format, source)
            .always_confirm_high_risk_as(117),
    );
    shell.click_menu_command("menu-file", AppCommand::New);
    idle(&mut shell);
    shell.click_import(command);
    shell.click_button_label(&shell.catalog().text(confirm));
    let shown = shell.wait_until(|shell| {
        shell.settle();
        shell.app().exact_render_body_count() == bodies
    });
    assert!(shown, "{}", shell.app().action_digest());
    shell
}

/// The volume of the one solid worked on here, evaluated anew from the
/// document and the imported file; parts as they were imported are left out.
fn worked_volume(shell: &Shell, source: &Path, what: &str) -> f64 {
    let mut container = ContainerData::default();
    container
        .insert_import_blob(std::fs::read(source).unwrap())
        .unwrap();
    let solids = placed_solids_of(&shell.app().document_snapshot(), &container).expect(what);
    let [solid] = &solids[..] else {
        panic!("{what}: {} solids", solids.len())
    };
    solid.volume_mm3
}

fn finish_edge(shell: &mut Shell, edge: Vec3, command: AppCommand, value: &str) {
    shell.press_key(Key::Space);
    click(shell, edge);
    shell.click_menu_command("menu-model", command);
    typed(shell, value);
}

/// Drills the hole the tool offers at `point` and gives its diameter.
fn drill(shell: &mut Shell, point: Vec3) -> f64 {
    shell.press_key(Key::Space);
    shell.click_menu_command("menu-model", AppCommand::Hole);
    shell.close_menu("menu-model");
    point_at(shell, point);
    let diameter = shell.app().value_input().parse().expect("a diameter");
    let undo = shell.app().undo_step_count();
    let position = at(shell, point);
    shell.click_at(position);
    let drilled = shell.wait_until(|shell| {
        shell.settle();
        shell.app().undo_step_count() > undo
    });
    assert!(drilled, "{}", shell.app().action_digest());
    idle(shell);
    diameter
}

/// The one step `edit` makes leaves `expected` of the box and is taken back whole.
fn changes_the_box(
    shell: &mut Shell,
    source: &Path,
    what: &str,
    edit: impl FnOnce(&mut Shell) -> f64,
) {
    let before = shell.app().canonical_digest();
    let undo = shell.app().undo_step_count();
    let removed = edit(shell);
    let what = format!("{what}: {}", shell.app().action_digest());
    assert_eq!(shell.app().undo_step_count(), undo + 1, "{what}");
    let volume = worked_volume(shell, source, &what);
    assert_close(volume, BOX_MM3 - removed, 1e-6, &what);
    shell.press_key(Key::Escape);
    shell.key(Key::Z, harness::ctrl());
    idle(shell);
    assert_eq!(shell.app().canonical_digest(), before, "{what}: undone");
}

fn work_on_the_box(format: ImportFormat, source: &Path) {
    let shell = &mut imported(format, source, 1);
    // Each edit is the first one after the import: the ones before are undone.
    changes_the_box(shell, source, "fillet", |shell| {
        finish_edge(shell, v(5.0, 0.0, 30.0), AppCommand::Fillet, "4");
        (16.0 - PI * 4.0) * 10.0
    });
    changes_the_box(shell, source, "chamfer", |shell| {
        finish_edge(shell, v(10.0, 10.0, 30.0), AppCommand::Chamfer, "4");
        8.0 * 20.0
    });
    changes_the_box(shell, source, "hole", |shell| {
        let diameter = drill(shell, v(5.0, 9.0, 30.0));
        PI * diameter * diameter / 4.0 * 30.0
    });
}

#[test]
fn an_imported_step_box_takes_a_fillet_a_chamfer_and_a_hole_at_once() {
    work_on_the_box(ImportFormat::Step, &corpus("self-authored-box.step"));
}

#[test]
fn an_imported_iges_box_takes_a_fillet_a_chamfer_and_a_hole_at_once() {
    let directory = tempfile::tempdir().unwrap();
    let iges = directory.path().join("box.iges");
    ExactWorkerSupervisor::spawn(env!("CARGO_BIN_EXE_ketchup-performance-exact-worker"))
        .unwrap()
        .convert_step_to_iges_with_cancellation(
            &corpus("self-authored-box.step"),
            &iges,
            1,
            &AtomicBool::new(false),
        )
        .unwrap();
    work_on_the_box(ImportFormat::Iges, &iges);
}

/// The pin of an assembly, a cylinder of radius 5 and height 15 standing at
/// (20, 10, 5), is the second part its file holds.
#[test]
fn a_part_of_an_imported_assembly_takes_a_hole_at_once() {
    let source = corpus("independent-xde-assembly.step");
    let mut shell = imported(ImportFormat::Step, &source, 2);
    let undo = shell.app().undo_step_count();
    let diameter = drill(&mut shell, v(20.0, 10.0, 20.0));
    let what = shell.app().action_digest().to_owned();
    assert_eq!(shell.app().undo_step_count(), undo + 1, "{what}");
    let volume = worked_volume(&shell, &source, &what);
    let expected = PI * (25.0 - diameter * diameter / 4.0) * 15.0;
    assert_close(volume, expected, 1e-6, &what);
}
