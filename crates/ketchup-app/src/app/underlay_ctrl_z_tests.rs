//! Ctrl+Z in the tools that draw into a drawing, in a headless window: it takes back the
//! last line drawn, or the points clicked for something not drawn yet, never both
//! (R1223og-DR-13, R1223og-SN-7).
use super::underlay_snapping_tests::imported_alone_with;
use super::underlay_transform_tests::{click, shell_of};
use crate::*;
use egui_kittest::Harness;

fn click_apart(harness: &mut Harness<'_, KetchupApp>, [x, y]: [f64; 2]) {
    click(harness, Vec3::new(x, y, 0.0));
    for _ in 0..40 {
        harness.step();
    }
}

fn ctrl_z(harness: &mut Harness<'_, KetchupApp>) {
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.step();
}

/// How many objects were drawn into the only drawing.
fn drawn(harness: &Harness<'_, KetchupApp>) -> usize {
    let snapshot = harness.state().document.current();
    snapshot.underlays().next().unwrap().edits.added.len()
}

#[test]
fn ctrl_z_takes_back_the_last_line_drawn_and_the_tool_draws_on() {
    let mut harness = shell_of(imported_alone_with(""));
    harness.state_mut().selection.clear();
    harness.state_mut().dispatch_command(AppCommand::Line);
    let points = [[600.0, 0.0], [700.0, 0.0], [700.0, 100.0], [600.0, 150.0]];
    for point in points {
        click_apart(&mut harness, point);
    }
    let undo = harness.state().undo_step_count();
    assert_eq!(drawn(&harness), 3, "{}", harness.state().digest);
    ctrl_z(&mut harness);
    assert_eq!(drawn(&harness), 2);
    assert_eq!(harness.state().undo_step_count(), undo - 1);
    for point in &points[..2] {
        click_apart(&mut harness, *point);
    }
    assert_eq!(drawn(&harness), 3, "a line of its own");
    assert_eq!(harness.state().undo_step_count(), undo);
}

#[test]
fn ctrl_z_takes_back_the_points_clicked_before_the_last_thing_drawn() {
    // On the wall from (40, 20) to (240, 20), then beside it.
    for (command, clicks) in [
        (AppCommand::DimensionIntoUnderlay, 1),
        (AppCommand::DimensionIntoUnderlay, 2),
        (AppCommand::LeaderIntoUnderlay, 2),
        (AppCommand::AngularDimensionIntoUnderlay, 1),
        (AppCommand::OffsetUnderlayLine, 1),
        (AppCommand::FitUnderlay, 1),
        (AppCommand::PrintWindowToPdf, 1),
    ] {
        let what = format!("{command:?} {clicks}");
        let mut harness = shell_of(imported_alone_with(""));
        harness.state_mut().selection.clear();
        harness.state_mut().dispatch_command(AppCommand::Rectangle);
        for point in [[600.0, 0.0], [700.0, 100.0]] {
            click_apart(&mut harness, point);
        }
        assert_eq!(drawn(&harness), 1, "{what}: {}", harness.state().digest);
        let undo = harness.state().undo_step_count();
        harness.state_mut().dispatch_command(command);
        for point in &[[140.0, 20.0], [180.0, -60.0]][..clicks] {
            click_apart(&mut harness, *point);
        }
        assert!(harness.state().gesture_open(), "{what}: a point is clicked");
        ctrl_z(&mut harness);
        assert_eq!(drawn(&harness), 1, "{what}: the rectangle stays");
        assert_eq!(harness.state().undo_step_count(), undo, "{what}");
        ctrl_z(&mut harness);
        assert_eq!(drawn(&harness), 0, "{what}: the rectangle is undone");
        assert_eq!(harness.state().undo_step_count(), undo - 1, "{what}");
    }
}
