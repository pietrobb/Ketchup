//! Fillet, Chamfer and Shell take their edges and faces while they are the tool, and show
//! the finished solid from the first click on.
#![cfg(unix)]

use crate::harness;
use crate::object_selection_ui::{Scene, door, root};
use crate::program_delete_ui::Program;
use crate::selection_window_ui::mesh_board;
use crate::solids_by_hand::{
    assert_close, at, boxed, click, empty, hint_card_shows, idle, point_at, program_box,
    program_document, program_owns_the_document, solids, typed, v,
};
use crate::sweep_by_hand_ui::{placed, rectangle, solid};
use eframe::egui::{Color32, Key, Modifiers, Shape};
use harness::{Shell, ctrl};
use ketchup_app::AppCommand;
use ketchup_interaction::Vec3;
use std::collections::BTreeMap;
use std::f64::consts::PI;

const BOX_MM3: f64 = 120_000.0;
/// The top edges of the box in front, behind and at the right.
const FRONT: Vec3 = Vec3::new(50.0, 0.0, 20.0);
const BACK: Vec3 = Vec3::new(50.0, 60.0, 20.0);
const RIGHT: Vec3 = Vec3::new(100.0, 30.0, 20.0);
const TOP: Vec3 = Vec3::new(50.0, 30.0, 20.0);

/// What rounding one 100 mm edge takes away.
fn rounded_mm3(radius_mm: f64) -> f64 {
    radius_mm * radius_mm * (1.0 - PI / 4.0) * 100.0
}

/// `command` chosen with nothing picked.
pub(crate) fn tool(mut shell: Shell, command: AppCommand) -> Shell {
    shell.click_menu_command("menu-model", command);
    assert_eq!(shell.app().live_preview_volume_mm3(), None);
    shell
}

/// The solid shown instead of the committed one is `volume_mm3` large in a moment.
#[track_caller]
pub(crate) fn shows(shell: &mut Shell, volume_mm3: f64) {
    let shown = shell.wait_until(|shell| {
        shell.step();
        (shell.app().live_preview_volume_mm3())
            .is_some_and(|shown| (shown - volume_mm3).abs() < volume_mm3 * 1e-5)
    });
    let found = shell.app().live_preview_volume_mm3();
    let digest = shell.app().action_digest();
    assert!(shown, "{found:?} instead of {volume_mm3}: {digest}");
}

fn type_text(shell: &mut Shell, text: &str) {
    for character in text.chars() {
        shell.type_text(&character.to_string());
    }
}

/// The volumes of the solids in the document, the smallest first.
pub(crate) fn volumes(shell: &Shell) -> Vec<f64> {
    let mut found: Vec<_> = (solids(shell).unwrap().into_iter())
        .map(|(volume, _)| volume)
        .collect();
    found.sort_by(f64::total_cmp);
    found
}

#[track_caller]
fn assert_volumes(shell: &Shell, expected: &[f64]) {
    let digest = shell.app().action_digest();
    let found = volumes(shell);
    assert_eq!(found.len(), expected.len(), "{digest}");
    for (found, expected) in found.into_iter().zip(expected) {
        assert_close(found, *expected, 1e-5, digest);
    }
}

fn says(shell: &Shell, key: &str) -> bool {
    shell.app().action_digest() == shell.catalog().text(key)
}

/// A second box beside the default one, 30 x 20 x 20.
fn two_boxes() -> Shell {
    let mut shell = boxed();
    shell.press_key(Key::R);
    click(&mut shell, v(-60.0, 25.0, 0.0));
    point_at(&mut shell, v(-30.0, 45.0, 0.0));
    typed(&mut shell, "30;20");
    shell.press_key(Key::P);
    typed(&mut shell, "20");
    shell.press_key(Key::Space);
    shell.press_key(Key::Escape);
    shell
}

#[test]
fn a_fillet_is_picked_in_the_tool_and_seen_before_enter() {
    let mut shell = tool(boxed(), AppCommand::Fillet);
    let before = shell.app().canonical_digest();
    let undo = shell.app().undo_step_count();
    let hint = shell.catalog().text("hint-fillet");
    assert!(hint_card_shows(&shell, &hint));
    click(&mut shell, FRONT);
    shows(&mut shell, BOX_MM3 - rounded_mm3(1.0));
    // Each value typed is shown; the last one counts.
    type_text(&mut shell, "10");
    shows(&mut shell, BOX_MM3 - rounded_mm3(10.0));
    shell.press_key(Key::Backspace);
    shell.press_key(Key::Backspace);
    type_text(&mut shell, "5");
    shows(&mut shell, BOX_MM3 - rounded_mm3(5.0));
    // No Shift for the second edge, and another click takes it back.
    click(&mut shell, BACK);
    shows(&mut shell, BOX_MM3 - 2.0 * rounded_mm3(5.0));
    click(&mut shell, BACK);
    shows(&mut shell, BOX_MM3 - rounded_mm3(5.0));
    assert_eq!(shell.app().canonical_digest(), before);
    assert_eq!(shell.app().undo_step_count(), undo);

    shell.press_key(Key::Enter);
    idle(&mut shell);
    assert_eq!(shell.app().undo_step_count(), undo + 1);
    assert_volumes(&shell, &[BOX_MM3 - rounded_mm3(5.0)]);
    // The tool goes on with the same radius and nothing picked.
    assert_eq!(shell.app().tool_hint_key(), "hint-fillet");
    assert_eq!(shell.app().value_input(), "5");
    shell.press_key(Key::Enter);
    assert!(says(&shell, "digest-finish-pick-edge"));
    assert_eq!(shell.app().undo_step_count(), undo + 1);
    click(&mut shell, BACK);
    shell.press_key(Key::Enter);
    idle(&mut shell);
    assert_eq!(shell.app().undo_step_count(), undo + 2);
    assert_volumes(&shell, &[BOX_MM3 - 2.0 * rounded_mm3(5.0)]);
}

/// The key that deletes a part outside the tool edits the value the box shows for the edge.
#[test]
fn backspace_in_a_finish_edits_the_value_and_deletes_nothing() {
    let mut shell = tool(boxed(), AppCommand::Fillet);
    let undo = shell.app().undo_step_count();
    click(&mut shell, FRONT);
    shows(&mut shell, BOX_MM3 - rounded_mm3(1.0));
    shell.press_key(Key::Backspace);
    type_text(&mut shell, "12");
    shows(&mut shell, BOX_MM3 - rounded_mm3(12.0));
    shell.press_key(Key::Enter);
    idle(&mut shell);
    assert_eq!(shell.app().undo_step_count(), undo + 1);
    // The next edge starts from the last value, which can be edited before it is picked.
    shell.press_key(Key::Backspace);
    assert_eq!(shell.app().value_input(), "1");
    click(&mut shell, BACK);
    let one_more = BOX_MM3 - rounded_mm3(12.0) - rounded_mm3(1.0);
    shows(&mut shell, one_more);
    shell.press_key(Key::Enter);
    idle(&mut shell);
    assert_eq!(shell.app().undo_step_count(), undo + 2);
    assert_volumes(&shell, &[one_more]);
}

#[test]
fn a_shell_takes_the_faces_clicked_and_drops_one_clicked_again() {
    let mut shell = tool(boxed(), AppCommand::Shell);
    let undo = shell.app().undo_step_count();
    let open_top = BOX_MM3 - 96.0 * 56.0 * 18.0;
    click(&mut shell, TOP);
    shows(&mut shell, open_top);
    // The right side is open too: the hollow goes through to it.
    let side = v(100.0, 30.0, 10.0);
    click(&mut shell, side);
    shows(&mut shell, BOX_MM3 - 98.0 * 56.0 * 18.0);
    click(&mut shell, side);
    shows(&mut shell, open_top);
    shell.press_key(Key::Enter);
    idle(&mut shell);
    assert_eq!(shell.app().undo_step_count(), undo + 1);
    assert_volumes(&shell, &[open_top]);
    assert_eq!(shell.app().tool_hint_key(), "hint-shell");
}

/// The part is drawn whole again, the pick stays and the reason names what does fit.
#[test]
fn a_radius_that_does_not_fit_keeps_the_picked_edge() {
    let mut shell = tool(boxed(), AppCommand::Fillet);
    let undo = shell.app().undo_step_count();
    click(&mut shell, FRONT);
    type_text(&mut shell, "30");
    let refused = shell.wait_until(|shell| {
        shell.step();
        shell.app().action_digest().contains("19.9")
    });
    assert!(refused, "{}", shell.app().action_digest());
    assert_eq!(shell.app().live_preview_volume_mm3(), None);
    let status = shell.app().action_digest().to_owned();
    assert!(hint_card_shows(&shell, &status));
    shell.press_key(Key::Enter);
    assert_eq!(shell.app().undo_step_count(), undo);
    typed(&mut shell, "5");
    assert_eq!(shell.app().undo_step_count(), undo + 1);
    assert_volumes(&shell, &[BOX_MM3 - rounded_mm3(5.0)]);
}

#[test]
fn esc_drops_the_picks_and_then_the_tool() {
    let mut shell = tool(boxed(), AppCommand::Chamfer);
    let before = shell.app().canonical_digest();
    click(&mut shell, FRONT);
    type_text(&mut shell, "4");
    shows(&mut shell, BOX_MM3 - 8.0 * 100.0);
    shell.press_key(Key::Escape);
    assert_eq!(shell.app().live_preview_volume_mm3(), None);
    assert_eq!(shell.app().canonical_digest(), before);
    assert_eq!(shell.app().tool_hint_key(), "hint-chamfer");
    assert_eq!(shell.app().value_input(), "1", "a value is still offered");
    click(&mut shell, BACK);
    shows(&mut shell, BOX_MM3 - 0.5 * 100.0);
    shell.press_key(Key::Escape);
    shell.press_key(Key::Escape);
    assert_ne!(shell.app().tool_hint_key(), "hint-chamfer");
    assert_eq!(shell.app().canonical_digest(), before);
}

/// Undo with an edge picked drops the pick, not the step before it.
#[test]
fn undo_with_an_edge_picked_takes_back_no_step() {
    let mut shell = tool(boxed(), AppCommand::Fillet);
    click(&mut shell, FRONT);
    typed(&mut shell, "5");
    let before = shell.app().canonical_digest();
    let undo = shell.app().undo_step_count();
    click(&mut shell, BACK);
    shows(&mut shell, BOX_MM3 - 2.0 * rounded_mm3(5.0));
    shell.key(Key::Z, harness::ctrl());
    assert_eq!(shell.app().live_preview_volume_mm3(), None);
    assert_eq!(shell.app().canonical_digest(), before);
    assert_eq!(shell.app().undo_step_count(), undo);
    // With nothing picked it takes back the fillet.
    shell.key(Key::Z, harness::ctrl());
    idle(&mut shell);
    assert_eq!(shell.app().undo_step_count(), undo - 1);
    assert_volumes(&shell, &[BOX_MM3]);
}

#[test]
fn edges_of_two_parts_are_two_steps() {
    let mut shell = tool(two_boxes(), AppCommand::Fillet);
    let undo = shell.app().undo_step_count();
    let other = v(-45.0, 25.0, 20.0);
    click(&mut shell, FRONT);
    click(&mut shell, other);
    assert!(says(&shell, "error-finish-other-part"));
    shows(&mut shell, BOX_MM3 - rounded_mm3(1.0));
    typed(&mut shell, "5");
    assert_eq!(shell.app().undo_step_count(), undo + 1);
    click(&mut shell, other);
    shell.press_key(Key::Enter);
    idle(&mut shell);
    assert_eq!(shell.app().undo_step_count(), undo + 2);
    let small = 12_000.0 - rounded_mm3(5.0) * 0.3;
    assert_volumes(&shell, &[small, BOX_MM3 - rounded_mm3(5.0)]);
}

/// A click beside every edge is no pick and loses none.
#[test]
fn a_click_on_a_face_or_on_nothing_keeps_the_picked_edges() {
    let mut shell = tool(boxed(), AppCommand::Fillet);
    click(&mut shell, FRONT);
    shows(&mut shell, BOX_MM3 - rounded_mm3(1.0));
    click(&mut shell, TOP);
    assert!(says(&shell, "digest-finish-pick-edge"));
    click(&mut shell, v(-40.0, 30.0, 0.0));
    typed(&mut shell, "5");
    assert_volumes(&shell, &[BOX_MM3 - rounded_mm3(5.0)]);
}

/// The edge the pointer is at is drawn as the one a click takes, not the face beside it.
#[test]
fn the_edge_under_the_pointer_is_marked() {
    let mut shell = tool(boxed(), AppCommand::Fillet);
    let ends = [v(0.0, 0.0, 20.0), v(100.0, 0.0, 20.0)].map(|end| at(&shell, end));
    let marked = |shell: &Shell| {
        let color = Color32::from_rgb(76, 156, 216);
        (shell.output_shapes().iter()).any(|clipped| match &clipped.shape {
            Shape::Path(path) => {
                let [from, to] = [path.points.first(), path.points.last()];
                path.stroke.color == eframe::egui::epaint::ColorMode::Solid(color)
                    && ends.iter().all(|end| {
                        [from, to]
                            .iter()
                            .flatten()
                            .any(|point| point.distance(*end) < 1.0)
                    })
            }
            _ => false,
        })
    };
    point_at(&mut shell, FRONT);
    assert!(marked(&shell));
    point_at(&mut shell, TOP);
    assert!(!marked(&shell));
}

/// An edge picked before the tool is taken over; a face picked before Fillet is not.
#[test]
fn a_selection_made_before_the_tool_is_taken_when_it_fits() {
    let mut shell = boxed();
    click(&mut shell, RIGHT);
    shell.click_menu_command("menu-model", AppCommand::Fillet);
    shows(&mut shell, BOX_MM3 - rounded_mm3(1.0) * 0.6);

    let mut shell = boxed();
    click(&mut shell, TOP);
    let mut shell = tool(shell, AppCommand::Fillet);
    click(&mut shell, FRONT);
    shows(&mut shell, BOX_MM3 - rounded_mm3(1.0));
}

#[test]
fn a_fillet_of_a_program_keeps_the_program() {
    let mut shell = tool(program_box(), AppCommand::Fillet);
    let undo = shell.app().undo_step_count();
    click(&mut shell, FRONT);
    typed(&mut shell, "5");
    assert_eq!(shell.app().undo_step_count(), undo + 1);
    assert_volumes(&shell, &[BOX_MM3 - rounded_mm3(5.0)]);
    assert!(program_owns_the_document(&shell));
}

/// Shell let the program go. Now it is a line of it, and Undo takes the line back.
#[test]
fn a_shell_of_a_program_is_written_into_the_program() {
    const SOURCE: &str =
        "box(\"part\", (100, 60, 20))\nbox(\"other\", (20, 20, 20), at=(200, 0, 0))\n";
    let mut program = Program::new(SOURCE);
    program.shell = tool(program.shell, AppCommand::Shell);
    click(&mut program.shell, TOP);
    typed(&mut program.shell, "3");
    let hollow = BOX_MM3 - 94.0 * 54.0 * 17.0;
    assert_volumes(&program.shell, &[8_000.0, hollow]);
    let line = "shell(\"part\", thickness=3, open=[\"z+\"], name=\"shell 1\")\n";
    assert_eq!(program.source().unwrap(), format!("{SOURCE}{line}"));
    program.shell.key(Key::Z, harness::ctrl());
    idle(&mut program.shell);
    assert_volumes(&program.shell, &[8_000.0, BOX_MM3]);
    assert_eq!(program.source().as_deref(), Some(SOURCE));
}

#[test]
fn a_shell_of_a_program_opens_every_face_clicked() {
    let mut shell = tool(program_box(), AppCommand::Shell);
    click(&mut shell, TOP);
    click(&mut shell, v(100.0, 30.0, 10.0));
    shell.press_key(Key::Enter);
    idle(&mut shell);
    assert_volumes(&shell, &[BOX_MM3 - 98.0 * 56.0 * 18.0]);
    assert!(program_owns_the_document(&shell));
}

/// A swept part has no faces the program could name: it stays as it is and says why.
#[test]
fn a_swept_part_of_a_program_is_not_hollowed() {
    let source = "sweep(\"part\", profile=[[-10, -10], [10, -10], [10, 10], [-10, 10]], \
                  path=[(0, 0, 0), (0, 0, 40)])\n";
    let mut shell = tool(program_document(source, 1), AppCommand::Shell);
    let before = shell.app().canonical_digest();
    click(&mut shell, v(0.0, 0.0, 40.0));
    typed(&mut shell, "2");
    let status = shell.app().action_digest();
    let unnamed = BTreeMap::from([("part", "part".to_owned())]);
    let unnamed = shell.catalog().format("program-face-unnamed", &unnamed);
    assert!(status.contains(&unnamed), "{status}");
    assert_eq!(shell.app().canonical_digest(), before);
    assert!(program_owns_the_document(&shell));
}

/// A mesh has nothing to pick, a part in a closed component is out of reach: the click says so.
#[test]
fn a_click_that_picks_nothing_says_why() {
    let mut scene = Scene::with(true, mesh_board());
    scene.click_menu_command("menu-model", AppCommand::Shell);
    scene.click(&root(60), Modifiers::NONE);
    assert!(says(&scene, "error-finish-mesh"));
    scene.click(&door(20), Modifiers::NONE);
    assert!(says(&scene, "error-part-inside-component"));
    assert!(scene.selected().is_empty());

    let shell = empty();
    assert!(!shell.app().command_is_enabled(AppCommand::Fillet));
}

/// With every part inside a component the tools still have edges to pick, once it is open.
#[test]
fn an_edge_inside_an_open_component_is_rounded() {
    let mut shell = two_boxes();
    shell.click_menu_command("menu-edit", AppCommand::SelectAll);
    shell.click_menu_command("menu-model", AppCommand::MakeComponent);
    idle(&mut shell);
    assert!(shell.app().command_is_enabled(AppCommand::Fillet));
    let top = at(&shell, TOP);
    shell.double_click_at(top);
    let mut shell = tool(shell, AppCommand::Fillet);
    click(&mut shell, FRONT);
    shows(&mut shell, BOX_MM3 - rounded_mm3(1.0));
    shell.press_key(Key::Enter);
    idle(&mut shell);
    assert_volumes(&shell, &[12_000.0, BOX_MM3 - rounded_mm3(1.0)]);
}

/// The lines painted in `color`, 3 points wide or less, that go through more than two points.
fn curves(shell: &Shell, color: Color32) -> usize {
    (shell.output_shapes().iter())
        .filter(|clipped| match &clipped.shape {
            Shape::Path(path) => {
                path.stroke.color == eframe::egui::epaint::ColorMode::Solid(color)
                    && path.points.len() > 2
            }
            _ => false,
        })
        .count()
}

/// The rims of a tube share their centre and not their edge: only the one a click takes is
/// marked, and a click on the other one adds it.
#[test]
fn of_two_rims_only_the_one_taken_is_marked() {
    let source = "part = revolve(\"part\", profile=[[30, 0], [50, 0], [50, 20], [30, 20]], \
                  axis=[(0, 0), (0, 1)])\nrotate(part, axis=(1, 0, 0), angle=90)\n";
    let mut shell = tool(program_document(source, 1), AppCommand::Chamfer);
    let hovered = Color32::from_rgb(76, 156, 216);
    let picked = Color32::from_rgb(240, 78, 35);
    let [outer, inner] = [50.0, 30.0].map(|radius: f64| {
        let along = radius * std::f64::consts::FRAC_1_SQRT_2;
        v(along, -along, 20.0)
    });
    point_at(&mut shell, outer);
    assert_eq!(curves(&shell, hovered), 1);
    click(&mut shell, outer);
    let volume = PI * (2500.0 - 900.0) * 20.0;
    let cut = |radius: f64, inside: f64| PI * (radius - inside / 3.0);
    shows(&mut shell, volume - cut(50.0, 1.0));
    assert_eq!(curves(&shell, picked), 1);
    click(&mut shell, inner);
    shows(&mut shell, volume - cut(50.0, 1.0) - cut(30.0, -1.0));
    assert_eq!(curves(&shell, picked), 2);
    click(&mut shell, outer);
    shows(&mut shell, volume - cut(30.0, -1.0));
    assert_eq!(curves(&shell, picked), 1);
}

/// Another part hidden, shown or renamed while a fillet is previewed changes nothing about it.
#[test]
fn the_picks_outlive_a_change_of_another_part() {
    let mut shell = tool(two_boxes(), AppCommand::Fillet);
    click(&mut shell, FRONT);
    shows(&mut shell, BOX_MM3 - rounded_mm3(1.0));
    for key in ["outliner-hide-part", "outliner-show-part"] {
        let args = BTreeMap::from([("name", "Box-2".to_owned())]);
        let eye = shell.catalog().format(key, &args);
        shell.click_row(&eye);
        shows(&mut shell, BOX_MM3 - rounded_mm3(1.0));
    }
    let undo = shell.app().undo_step_count();
    shell.press_key(Key::Enter);
    idle(&mut shell);
    assert_eq!(shell.app().undo_step_count(), undo + 1);
    assert_volumes(&shell, &[12_000.0, BOX_MM3 - rounded_mm3(1.0)]);
}

/// Two solids are there, so that a rounded one cannot be joined is what the window has to say.
#[test]
fn a_finished_solid_is_named_as_what_stops_a_solid_tool() {
    let mut shell = boxed();
    let aside = placed([200.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
    solid(&mut shell, aside, rectangle([0.0; 2], [40.0; 2]));
    idle(&mut shell);
    assert!(shell.app().command_is_enabled(AppCommand::SolidUnion));
    shell = tool(shell, AppCommand::Fillet);
    click(&mut shell, FRONT);
    shell.press_key(Key::Enter);
    idle(&mut shell);
    shell.press_key(Key::Escape);
    assert!(!shell.app().command_is_enabled(AppCommand::SolidUnion));
    let why = shell.catalog().text("command-unavailable-finished-solids");
    shell.key(Key::K, ctrl());
    shell.type_text("union");
    assert!(shell.has_visible_label(&why));
}
