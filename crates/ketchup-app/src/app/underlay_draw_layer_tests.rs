//! Where the drawing tools draw, in a headless window: on a layer that is shown, or saying
//! that what is drawn is not seen (R1223og-UL-13), and into the drawing also when a part
//! that was tried out is deleted again (R1223og-UL-14).
use super::underlay_snapping_tests::{imported_alone_with, imported_with};
use super::underlay_transform_tests::{click, press, shell_of};
use crate::*;
use egui_kittest::Harness;

const ON_LAYER_0: &str = "0\nLINE\n8\n0\n10\n0\n20\n0\n11\n0\n21\n150\n";

/// Shows or hides layer `name` of the only drawing.
fn show_layer(app: &mut KetchupApp, name: &str, shown: bool) {
    let snapshot = app.document.current();
    let underlay = snapshot.underlays().next().unwrap();
    let tag = (underlay.layers.iter())
        .find(|layer| layer.name == name)
        .unwrap()
        .tag;
    assert!(app.set_tag_visibility(tag, shown), "{}", app.digest);
}

fn draw_line(harness: &mut Harness<'_, KetchupApp>, y: f64) {
    harness.state_mut().dispatch_command(AppCommand::Line);
    click(harness, Vec3::new(80.0, y, 0.0));
    click(harness, Vec3::new(200.0, y, 0.0));
    // The next line starts anew, not from the end of this one.
    let digest = harness.state().digest.clone();
    press(harness, egui::Key::Escape);
    harness.state_mut().digest = digest;
}

#[test]
fn drawing_starts_on_a_shown_layer_and_says_when_none_is() {
    let mut harness = shell_of(imported_alone_with(ON_LAYER_0));
    let app = harness.state_mut();
    app.selection.clear();
    show_layer(app, "0", false);
    show_layer(app, "axes", false);
    let undo = app.undo_step_count();
    draw_line(&mut harness, 60.0);
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    assert_eq!(app.underlay_draw_target().unwrap().layer, "walls");
    assert!(app.digest.ends_with("on layer walls"), "{}", app.digest);

    // Its layer hidden meanwhile: drawn there, as asked, and said.
    show_layer(harness.state_mut(), "walls", false);
    let says_hidden = |app: &KetchupApp| {
        assert!(app.digest.contains("hidden"), "{}", app.digest);
        assert!(app.digest.contains("walls"), "{}", app.digest);
    };
    let undo = harness.state().undo_step_count();
    draw_line(&mut harness, 80.0);
    assert_eq!(harness.state().undo_step_count(), undo + 1);
    says_hidden(harness.state());
    let app = harness.state_mut();
    app.dispatch_command(AppCommand::DimensionIntoUnderlay);
    for at in [[80.0, 60.0], [200.0, 60.0], [140.0, 100.0]] {
        click(&mut harness, Vec3::new(at[0], at[1], 0.0));
    }
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 2, "{}", app.digest);
    says_hidden(app);

    // Started with every layer hidden, it says so before anything is drawn.
    let app = harness.state_mut();
    app.dispatch_command(AppCommand::DrawIntoUnderlay);
    app.dispatch_command(AppCommand::DrawIntoUnderlay);
    assert_eq!(app.underlay_draw_target().unwrap().layer, "0");
    assert!(app.digest.contains("hidden"), "{}", app.digest);
}

#[test]
fn a_deleted_part_does_not_keep_the_tools_from_the_drawing() {
    let mut harness = shell_of(imported_with(""));
    let app = harness.state_mut();
    app.selection.clear();
    app.dispatch_command(AppCommand::Line);
    assert!(app.underlay_draw_target().is_none(), "{}", app.digest);
    app.dispatch_command(AppCommand::Select);

    app.select_from_outliner(InstancePath::root(OccurrenceId(1)), false);
    app.dispatch_command(AppCommand::Delete);
    assert_eq!(app.occurrence_count(), 0, "{}", app.digest);
    app.dispatch_command(AppCommand::Line);
    assert!(app.underlay_draw_target().is_some(), "{}", app.digest);
    app.dispatch_command(AppCommand::Select);
    app.gesture.underlay_draw = None;

    assert!(app.undo());
    app.selection.clear();
    app.dispatch_command(AppCommand::Line);
    assert!(app.underlay_draw_target().is_none(), "{}", app.digest);
}
