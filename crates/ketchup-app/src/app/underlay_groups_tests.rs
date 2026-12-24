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

fn pair(drawing: bool) -> (Harness<'static, KetchupApp>, Vec3, Vec3) {
    if drawing {
        return (
            shell_of(imported_alone_with("")),
            Vec3::new(100.0, 20.0, 0.0),
            Vec3::new(150.0, 120.0, 0.0),
        );
    }
    let mut app = KetchupApp::new();
    app.selection.select_occurrence(OccurrenceId(1), false);
    let offset = Vec3::new(240.0, 0.0, 0.0);
    assert!(app.copy_selected(offset));
    app.clear_selection();
    let (origin, size) = app.occurrence_box_geometry(1).unwrap();
    let center = origin + size * 0.5;
    let mut harness = shell_of(app);
    let app = harness.state_mut();
    app.camera.projection_mode = ProjectionMode::Perspective;
    app.camera.pitch = 0.4;
    app.refresh_camera_distance();
    harness.step();
    (harness, center, center + offset)
}

fn shift_zoom(drawing: bool) {
    let (mut harness, first, second) = pair(drawing);
    let third = if drawing {
        Vec3::new(60.0, 60.0, 0.0)
    } else {
        let app = harness.state_mut();
        let offset = Vec3::new(0.0, 150.0, 0.0);
        app.selection.select_occurrence(OccurrenceId(1), false);
        assert!(app.copy_selected(offset));
        app.clear_selection();
        first + offset
    };
    let digest = harness.state().canonical_digest();
    let selection = |h: &Harness<'_, KetchupApp>| {
        let app = h.state();
        (
            app.selection.underlay(),
            app.selection.underlay_objects().clone(),
            app.selected_instance_paths(),
        )
    };
    // Identify the intended addition independently, before moving the camera.
    click(&mut harness, third);
    settle(&mut harness);
    let (layer, added_objects, added_parts) = selection(&harness);
    assert_eq!(added_objects.len() + added_parts.len(), 1);
    click(&mut harness, first);
    settle(&mut harness);
    shift_click(&mut harness, second);
    let original = selection(&harness);
    assert_eq!(original.0, layer);
    assert_eq!(original.1.len() + original.2.len(), 2);
    harness.input_mut().modifiers = egui::Modifiers::SHIFT;
    point(&mut harness, first);
    for direction in [1.0, -1.0] {
        let before = harness.state().camera.zoom;
        harness.input_mut().events.push(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: Vec2::new(0.0, direction),
            modifiers: egui::Modifiers::SHIFT,
        });
        harness.step();
        let after = harness.state().camera.zoom;
        assert!(
            (after - before) * direction > 0.0,
            "zoom {before} -> {after}"
        );
        assert_eq!(selection(&harness), original);
        eprintln!("Shift+wheel {before} -> {after}, selection {original:?}");
    }
    settle(&mut harness);
    shift_click(&mut harness, Vec3::new(160.0, -120.0, 0.0));
    assert_eq!(selection(&harness), original);
    for modifiers in [egui::Modifiers::SHIFT, egui::Modifiers::NONE] {
        let before = harness.state().camera_orientation();
        let pan = harness.state().camera.pan;
        harness.input_mut().modifiers = modifiers;
        let start = point(&mut harness, first);
        let end = start + Vec2::new(25.0, 15.0);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Middle,
            pressed,
            modifiers,
        };
        for event in [
            button(start, true),
            egui::Event::PointerMoved(end),
            button(end, false),
        ] {
            harness.input_mut().events.push(event);
            harness.step();
        }
        if modifiers.shift {
            assert_ne!(harness.state().camera.pan, pan);
        } else {
            assert_ne!(harness.state().camera_orientation(), before);
        }
        assert_eq!(selection(&harness), original);
    }
    settle(&mut harness);
    shift_click(&mut harness, third);
    let mut expected = original;
    expected.1.extend(added_objects);
    expected.2.extend(added_parts);
    assert_eq!(expected.1.len() + expected.2.len(), 3);
    assert_eq!(selection(&harness), expected);
    eprintln!("After Shift+click {expected:?}");
    assert_eq!(harness.state().canonical_digest(), digest);
}

#[test]
fn shift_wheel_while_adding_drawing_objects() {
    shift_zoom(true);
}

#[test]
fn shift_wheel_while_adding_model_parts() {
    shift_zoom(false);
}

fn group_from_menu(drawing: bool) {
    use egui_kittest::kittest::Queryable as _;
    let (mut harness, first, second) = pair(drawing);
    click(&mut harness, first);
    settle(&mut harness);
    shift_click(&mut harness, second);
    settle(&mut harness);
    let undo = harness.state().undo_step_count();
    assert!(harness.state().command_enabled(AppCommand::Group));
    let pos = point(&mut harness, first);
    for pressed in [true, false] {
        harness.input_mut().events.push(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        harness.step();
    }
    settle(&mut harness);
    let label = harness.state().catalog.text("model-group");
    harness.get_by_label(&label).click();
    settle(&mut harness);
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    assert!(app.command_enabled(AppCommand::Ungroup));
    if drawing {
        assert_eq!(picked(&harness).len(), 2);
        assert!(app.picked_underlay_objects_grouped());
    } else {
        assert!(app.selection.single_group().is_some());
        assert_eq!(app.selection_count(), 2);
    }
}

#[test]
fn group_drawing_objects_from_menu() {
    group_from_menu(true);
}

#[test]
fn group_model_parts_from_menu() {
    group_from_menu(false);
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
