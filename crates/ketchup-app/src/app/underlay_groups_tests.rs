//! Groups of a drawing's objects in a headless window (Peťo 2026-12-08, bod 15): Ctrl+G
//! makes the objects picked one group, a click on one member then picks all, a double-click
//! opens the group so a click picks one member, Esc closes it, and Ctrl+Shift+G ends the
//! group; each change of the groups is one Undo step.
use super::underlay_snapping_tests::imported_alone_with;
use super::underlay_transform_tests::{click, point, shell_of};
use crate::*;
use egui_kittest::Harness;

/// Apart from the next press, so the two are not taken for a double click.
fn settle(harness: &mut Harness<'_, KetchupApp>) {
    for _ in 0..40 {
        harness.step();
    }
}

fn picked(harness: &Harness<'_, KetchupApp>) -> Vec<u32> {
    harness
        .state()
        .selection
        .underlay_objects()
        .iter()
        .copied()
        .collect()
}

fn shift_click(harness: &mut Harness<'_, KetchupApp>, world: Vec3) {
    harness.input_mut().modifiers = egui::Modifiers::SHIFT;
    let screen = point(harness, world);
    for pressed in [true, false] {
        harness.input_mut().events.push(egui::Event::PointerButton {
            pos: screen,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::SHIFT,
        });
        harness.step();
    }
    harness.input_mut().modifiers = egui::Modifiers::NONE;
}

fn keys(harness: &mut Harness<'_, KetchupApp>, modifiers: egui::Modifiers, key: egui::Key) {
    harness.key_press_modifiers(modifiers, key);
    harness.step();
    settle(harness);
}

/// Two lines with handles at x 300 to 400, y 0 and 100, and an OBJECTS section whose GROUP
/// names them, as AutoCAD writes a group.
const NAMED_GROUP: &str = "0\nLINE\n5\n40\n8\nwalls\n10\n300\n20\n0\n11\n400\n21\n0\n\
    0\nLINE\n5\n41\n8\nwalls\n10\n300\n20\n100\n11\n400\n21\n100\n\
    0\nENDSEC\n0\nSECTION\n2\nOBJECTS\n\
    0\nDICTIONARY\n5\nC\n330\n0\n100\nAcDbDictionary\n3\nACAD_GROUP\n350\nD\n\
    0\nDICTIONARY\n5\nD\n330\nC\n100\nAcDbDictionary\n3\n*A1\n350\nE\n\
    0\nGROUP\n5\nE\n102\n{ACAD_REACTORS\n330\nD\n102\n}\n330\nD\n100\nAcDbGroup\n\
    300\n\n70\n1\n71\n1\n340\n40\n340\n41\n";

/// A group the drawing names itself is picked as one by a click on a member; Ctrl+Shift+G
/// ends it, one Undo step, so a click picks one line; Undo makes it a group again.
#[test]
fn a_group_the_drawing_names_is_picked_as_one_and_ended_with_ctrl_shift_g() {
    let mut harness = shell_of(imported_alone_with(NAMED_GROUP));
    let low = Vec3::new(350.0, 0.0, 0.0);
    let high = Vec3::new(350.0, 100.0, 0.0);
    let undo = harness.state().undo_step_count();

    click(&mut harness, low);
    settle(&mut harness);
    let group = picked(&harness);
    assert_eq!(group.len(), 2, "{}", harness.state().digest);
    assert!(harness.state().command_enabled(AppCommand::Ungroup));
    assert!(!harness.state().command_enabled(AppCommand::Group));

    keys(
        &mut harness,
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        egui::Key::G,
    );
    assert_eq!(harness.state().undo_step_count(), undo + 1);
    click(&mut harness, high);
    settle(&mut harness);
    assert_eq!(picked(&harness).len(), 1, "{}", harness.state().digest);

    // Clicked elsewhere than the last click, so it is not taken for a double-click.
    harness.state_mut().undo();
    settle(&mut harness);
    click(&mut harness, low);
    settle(&mut harness);
    assert_eq!(picked(&harness), group);
}

#[test]
fn objects_of_a_drawing_grouped_with_ctrl_g_are_picked_as_one() {
    let mut harness = shell_of(imported_alone_with(""));
    let wall = Vec3::new(100.0, 20.0, 0.0);
    let axis = Vec3::new(150.0, 120.0, 0.0);
    let across = Vec3::new(60.0, 60.0, 0.0);
    let undo = harness.state().undo_step_count();

    // The wall and the axis line picked, Ctrl+G makes them one group.
    click(&mut harness, wall);
    settle(&mut harness);
    let [wall_id] = picked(&harness)[..] else {
        panic!("{}", harness.state().digest);
    };
    assert!(!harness.state().command_enabled(AppCommand::Group));
    shift_click(&mut harness, axis);
    settle(&mut harness);
    let group = picked(&harness);
    assert_eq!(group.len(), 2, "{}", harness.state().digest);
    assert!(harness.state().command_enabled(AppCommand::Group));
    assert!(!harness.state().command_enabled(AppCommand::Ungroup));
    keys(&mut harness, egui::Modifiers::COMMAND, egui::Key::G);
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    assert!(app.digest.contains("one group"), "{}", app.digest);
    assert!(
        !app.command_enabled(AppCommand::Group),
        "they are one group already"
    );

    // Another line picks itself alone; a click on one member picks the whole group, and
    // the pointer over it shows the whole group preselected.
    click(&mut harness, across);
    settle(&mut harness);
    let [across_id] = picked(&harness)[..] else {
        panic!("{}", harness.state().digest);
    };
    assert!(!group.contains(&across_id));
    click(&mut harness, axis);
    settle(&mut harness);
    assert_eq!(picked(&harness), group);
    let preselected = harness.state().preselected_underlay_objects();
    assert_eq!(
        preselected.first().map(|(_, ids)| ids.clone()),
        Some(group.clone())
    );

    // A double-click on the wall opens the group: the wall alone is picked, and a click on
    // the axis picks the axis alone; Esc closes it, and a click picks the group again.
    click(&mut harness, wall);
    click(&mut harness, wall);
    settle(&mut harness);
    assert_eq!(
        picked(&harness),
        vec![wall_id],
        "{}",
        harness.state().digest
    );
    assert!(harness.state().selection.open_underlay_group().is_some());
    click(&mut harness, axis);
    settle(&mut harness);
    let [axis_id] = picked(&harness)[..] else {
        panic!("{}", harness.state().digest);
    };
    assert_ne!(axis_id, wall_id);
    keys(&mut harness, egui::Modifiers::NONE, egui::Key::Escape);
    assert!(harness.state().selection.open_underlay_group().is_none());
    click(&mut harness, wall);
    settle(&mut harness);
    assert_eq!(picked(&harness), group);

    // Ctrl+Shift+G ends the group: the wall is picked alone again; Undo brings it back.
    assert!(harness.state().command_enabled(AppCommand::Ungroup));
    keys(
        &mut harness,
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        egui::Key::G,
    );
    assert_eq!(harness.state().undo_step_count(), undo + 2);
    click(&mut harness, across);
    settle(&mut harness);
    click(&mut harness, wall);
    settle(&mut harness);
    assert_eq!(picked(&harness), vec![wall_id]);
    harness.state_mut().undo();
    settle(&mut harness);
    click(&mut harness, axis);
    settle(&mut harness);
    assert_eq!(picked(&harness), group);
}
