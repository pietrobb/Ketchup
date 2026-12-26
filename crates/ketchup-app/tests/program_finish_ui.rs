//! Finishes and Push/Pull of a part a program made that is worked already: what is picked is
//! written by the name it has in the program, and what has none is never taken for another.
#![cfg(unix)]

use crate::finish_live_ui::{tool, volumes};
use crate::harness::Shell;
use crate::program_delete_ui::Program;
use crate::solids_by_hand::{click, idle, typed, v};
use eframe::egui::Key;
use ketchup_app::AppCommand;
use ketchup_interaction::Vec3;
use std::collections::BTreeMap;
use std::f64::consts::PI;

const BOX: &str = "box(\"part\", (100, 60, 20))\n";

/// The volume of the part finished; a body that cut it is a smaller part.
fn largest(shell: &Shell) -> f64 {
    *volumes(shell).last().unwrap()
}

/// What the program gained and the volume after clicking `picks` in `command` and entering
/// `value`. The solid made is the one shown before.
fn finished(source: &str, command: AppCommand, picks: &[Vec3], value: &str) -> (String, f64) {
    let mut program = Program::new(source);
    (program.shell).click_menu_command("menu-view", AppCommand::ViewIso);
    let whole = largest(&program.shell);
    program.shell = tool(program.shell, command);
    for pick in picks {
        click(&mut program.shell, *pick);
    }
    for character in value.chars() {
        program.shell.type_text(&character.to_string());
    }
    let shown = program.shell.wait_until(|shell| {
        shell.settle();
        shell.app().live_preview_is_ready()
    });
    assert!(shown, "{}", program.said());
    let shown = program.shell.app().live_preview_volume_mm3().unwrap();
    program.shell.press_key(Key::Enter);
    idle(&mut program.shell);
    let said = program.said();
    let line = (program.source().unwrap().strip_prefix(source))
        .unwrap()
        .to_owned();
    let made = largest(&program.shell);
    assert!(
        (made - shown).abs() < 1e-6 * whole,
        "{made} instead of {shown}, {line:?}: {said}"
    );
    (line, whole - made)
}

#[test]
fn the_inner_rim_of_a_hollowed_part_is_finished_and_not_the_outer_one() {
    let source = "box(\"part\", (300, 200, 100))\n\
                  shell(\"part\", thickness=2, open=[\"z+\"], name=\"shell 1\")\n";
    let inner = v(298.0, 100.0, 100.0);
    let (line, removed) = finished(source, AppCommand::Chamfer, &[inner], "1");
    assert_eq!(
        line,
        "chamfer(\"part\", edges=[[\"z+\", \"shell 1.x+\"]], distance=1)\n"
    );
    assert!((removed - 0.5 * 196.0).abs() < 0.6, "{removed}");
}

/// The bevel beside the corner is the face picked, not the side it was cut from.
#[test]
fn the_edge_above_a_bevel_is_finished_and_not_the_side_beside_it() {
    let source = format!("{BOX}chamfer(\"part\", edges=[[\"x+\", \"y-\"]], distance=1)\n");
    let (line, removed) = finished(&source, AppCommand::Fillet, &[v(99.5, 0.5, 20.0)], "0.2");
    assert_eq!(
        line,
        "fillet(\"part\", edges=[[\"chamfer(y-,x+)\", \"z+\"]], radius=0.2)\n"
    );
    assert!(removed < 0.02, "{removed}");
}

/// The edge along the bottom of the hollow is filled out: it is hollow itself.
#[test]
fn an_edge_deep_in_a_hollow_is_finished() {
    let source = format!("{BOX}shell(\"part\", thickness=2, open=[\"z+\"], name=\"shell 1\")\n");
    let (line, removed) = finished(&source, AppCommand::Fillet, &[v(50.0, 58.0, 2.0)], "3");
    assert_eq!(
        line,
        "fillet(\"part\", edges=[[\"shell 1.y+\", \"shell 1.z-\"]], radius=3)\n"
    );
    let filled = 9.0 * (1.0 - PI / 4.0) * 96.0;
    assert!((removed + filled).abs() < 1.0, "{removed}");
}

/// The solid of the program is the one shown, also where the walls are as thick as the hollow is
/// deep; the worker could not name those, and the part was gone after Enter.
#[test]
fn a_shallow_hollow_is_made_as_it_was_shown() {
    let (line, removed) = finished(BOX, AppCommand::Shell, &[v(50.0, 30.0, 20.0)], "8");
    assert_eq!(
        line,
        "shell(\"part\", thickness=8, open=[\"z+\"], name=\"shell 1\")\n"
    );
    assert!((removed - 84.0 * 44.0 * 12.0).abs() < 1e-3, "{removed}");
}

/// A step leaves faces of its own beside the box's.
#[test]
fn an_edge_of_a_step_is_finished() {
    let step = "box(\"cutter\", (50, 60, 5), at=(50, 0, 15), tool=True)";
    let source = format!("{BOX}subtract(\"part\", {step}, name=\"step\")\n");
    let (line, removed) = finished(&source, AppCommand::Chamfer, &[v(50.0, 30.0, 20.0)], "2");
    assert_eq!(
        line,
        "chamfer(\"part\", edges=[[\"step.x-\", \"z+\"]], distance=2)\n"
    );
    assert!((removed - 120.0).abs() < 1e-3, "{removed}");
}

/// A groove cuts the top and the front in two; each piece has a number in the program.
#[test]
fn the_edge_beside_a_groove_is_finished_and_not_the_one_across_it() {
    let groove = "box(\"cutter\", (10, 60, 5), at=(60, 0, 15), tool=True)";
    let source = format!("{BOX}subtract(\"part\", {groove}, name=\"groove\")\n");
    for (at, piece, length) in [(30.0, 1, 60.0), (85.0, 2, 30.0)] {
        let edge = v(at, 0.0, 20.0);
        let (line, removed) = finished(&source, AppCommand::Chamfer, &[edge], "2");
        assert_eq!(
            line,
            format!("chamfer(\"part\", edges=[[\"y-\", \"z+#{piece}\"]], distance=2)\n")
        );
        assert!((removed - 2.0 * length).abs() < 1e-3, "{removed}");
    }
    let top = v(85.0, 30.0, 20.0);
    let (line, _) = finished(&source, AppCommand::Shell, &[top], "2");
    assert_eq!(
        line,
        "shell(\"part\", thickness=2, open=[\"z+#2\"], name=\"shell 1\")\n"
    );
}

/// Push/Pull writes the side by its name in the program, also one inside a hollow.
#[test]
fn a_side_pulled_is_named_as_the_program_names_it() {
    let hollow = format!("{BOX}shell(\"part\", thickness=2, open=[\"z+\"], name=\"shell 1\")\n");
    for (source, side, face, added) in [
        (BOX.to_owned(), v(100.0, 30.0, 10.0), "x+", 5.0 * 1200.0),
        (hollow, v(2.0, 30.0, 10.0), "shell 1.x-", 5.0 * 56.0 * 18.0),
    ] {
        let mut program = Program::new(&source);
        let whole = largest(&program.shell);
        program
            .shell
            .click_menu_command("menu-view", AppCommand::ViewIso);
        program.shell.press_key(Key::P);
        click(&mut program.shell, side);
        typed(&mut program.shell, "5");
        let said = program.said();
        let line = program.source().unwrap();
        let line = line.strip_prefix(&source).unwrap();
        assert_eq!(
            line,
            format!("push_pull(\"part\", face=\"{face}\", distance=5, name=\"GUI Push/Pull 1\")\n"),
            "{said}"
        );
        let grown = largest(&program.shell) - whole;
        assert!((grown - added).abs() < 1e-3, "{grown}");
    }
}

/// Where two boards lie flush, their edges are one line: the one pointed at, or the one a pick
/// is on already, is taken.
#[test]
fn the_edge_of_the_board_pointed_at_is_taken_where_two_lie_flush() {
    const ROW: &str = "box(\"a\", (100, 60, 20))\nbox(\"b\", (80, 60, 20), at=(100, 0, 0))\n";
    let beside = |x: f64| v(100.0 + x, 30.0, 20.0);
    for (picks, line) in [
        (
            vec![beside(-0.5)],
            "chamfer(\"a\", edges=[[\"x+\", \"z+\"]], distance=1)\n",
        ),
        (
            vec![beside(0.5)],
            "chamfer(\"b\", edges=[[\"x-\", \"z+\"]], distance=1)\n",
        ),
        (
            vec![v(180.0, 30.0, 20.0), beside(-0.5)],
            "chamfer(\"b\", edges=[[\"x-\", \"z+\"], [\"x+\", \"z+\"]], distance=1)\n",
        ),
    ] {
        let mut program = Program::new(ROW);
        program.shell = tool(program.shell, AppCommand::Chamfer);
        for pick in picks {
            click(&mut program.shell, pick);
        }
        typed(&mut program.shell, "1");
        let said = program.said();
        assert_eq!(
            program.source().unwrap().strip_prefix(ROW).unwrap(),
            line,
            "{said}"
        );
    }
}

/// The front of a part and of a block joined onto it are one face without a name of its own.
#[test]
fn an_edge_of_a_face_joined_of_two_bodies_is_refused_with_the_reason() {
    let block = "box(\"cap\", (40, 60, 20), at=(0, 0, 20))";
    let source = format!("{BOX}union(\"part\", {block}, name=\"join\")\n");
    let mut program = Program::new(&source);
    (program.shell).click_menu_command("menu-view", AppCommand::ViewIso);
    program.shell = tool(program.shell, AppCommand::Chamfer);
    click(&mut program.shell, v(70.0, 0.0, 20.0));
    program.shell.press_key(Key::Enter);
    idle(&mut program.shell);
    let digest = program.shell.app().action_digest().to_owned();
    let unnamed = BTreeMap::from([("part", "part".to_owned())]);
    let reason = (program.shell.catalog()).format("program-edge-unnamed", &unnamed);
    assert!(digest.contains(&reason), "{digest}");
    assert_eq!(program.source().unwrap(), source);
    // The other edges of the part are finished as ever.
    let (line, removed) = finished(&source, AppCommand::Chamfer, &[v(100.0, 30.0, 20.0)], "2");
    assert_eq!(
        line,
        "chamfer(\"part\", edges=[[\"x+\", \"z+\"]], distance=2)\n"
    );
    assert!((removed - 120.0).abs() < 1e-3, "{removed}");
}
