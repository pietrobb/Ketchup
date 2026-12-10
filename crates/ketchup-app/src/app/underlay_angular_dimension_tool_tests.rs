//! The Angular dimension tool in a headless window (Peťo 2026-12-08, bod 9, T4.4): two
//! lines of the drawing and a click for the arc, or a vertex, two arms and the arc, draw
//! the angle into the drawing on the layer drawn into; one Undo step each, Esc drops the
//! lines picked.
use super::underlay_snapping_tests::imported_alone_with;
use super::underlay_transform_tests::{click, press, shell_of};
use crate::*;
use egui_kittest::Harness;
use ketchup_model::underlay::angular_dimension::AngularDimension;
use ketchup_model::underlay::drawn::AddedObject;

/// A 3-4-5 slope rising from the wall at x = 100: atan(60 / 80) = 36.869 897 6°.
const SLOPE: &str = "0\nLINE\n8\nwalls\n10\n100\n20\n20\n11\n180\n21\n80\n";
const SLOPE_DEG: f64 = 36.869_897_645_844_02;

/// Apart from the next press, so the two are not taken for a double click.
fn click_apart(harness: &mut Harness<'_, KetchupApp>, at: Vec3) {
    click(harness, at);
    for _ in 0..40 {
        harness.step();
    }
}

/// The angular dimensions drawn into the drawing, with their layers.
fn angles(harness: &Harness<'_, KetchupApp>) -> Vec<(String, AngularDimension)> {
    let snapshot = harness.state().document.current();
    let underlay = snapshot.underlays().next().unwrap();
    (underlay.edits.added.iter())
        .filter_map(|added| match added {
            AddedObject::Angular { layer, dimension } => Some((layer.clone(), dimension.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn two_lines_or_three_points_and_the_arc_draw_an_angular_dimension() {
    let mut harness = shell_of(imported_alone_with(SLOPE));
    // The wall picked: the dimension goes on its layer.
    click_apart(&mut harness, Vec3::new(220.0, 20.0, 0.0));
    harness
        .state_mut()
        .dispatch_command(AppCommand::AngularDimensionIntoUnderlay);
    let app = harness.state();
    assert_eq!(
        app.active_tool,
        ActiveTool::UnderlayAngularDimension,
        "{}",
        app.digest
    );
    let layer = app.underlay_draw_target().unwrap().layer;
    let undo = app.undo_step_count();

    // The wall, the slope, then the arc between them: the slope's angle, exactly, as the
    // lines of the drawing give it.
    click_apart(&mut harness, Vec3::new(220.0, 20.0, 0.0));
    click_apart(&mut harness, Vec3::new(140.0, 50.0, 0.0));
    assert_eq!(harness.state().gesture.underlay_angle_lines.len(), 2);
    assert_eq!(harness.state().undo_step_count(), undo, "the lines only");
    click_apart(&mut harness, Vec3::new(200.0, 45.0, 0.0));
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    assert!(app.digest.contains("37°"), "{}", app.digest);
    assert!(app.gesture.underlay_angle_lines.is_empty());
    let drawn = angles(&harness);
    assert_eq!(drawn.len(), 1);
    let (own_layer, dimension) = &drawn[0];
    assert_eq!(own_layer, &layer);
    assert!(
        (dimension.measurement() - SLOPE_DEG).abs() < 1e-9,
        "{dimension:?}"
    );

    // The arc on the far side of the slope: the angle there, 180° less the slope's.
    click_apart(&mut harness, Vec3::new(220.0, 20.0, 0.0));
    click_apart(&mut harness, Vec3::new(140.0, 50.0, 0.0));
    click_apart(&mut harness, Vec3::new(70.0, 60.0, 0.0));
    let drawn = angles(&harness);
    assert_eq!(drawn.len(), 2, "{}", harness.state().digest);
    assert!(
        (drawn[1].1.measurement() - (180.0 - SLOPE_DEG)).abs() < 1e-9,
        "{drawn:?}"
    );

    // Away from the lines: a vertex, a point on each arm and the arc; a right angle as
    // near as the pixels let the clicks be.
    click_apart(&mut harness, Vec3::new(300.0, -80.0, 0.0));
    click_apart(&mut harness, Vec3::new(380.0, -80.0, 0.0));
    click_apart(&mut harness, Vec3::new(300.0, -10.0, 0.0));
    assert_eq!(harness.state().undo_step_count(), undo + 2);
    click_apart(&mut harness, Vec3::new(340.0, -40.0, 0.0));
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 3, "{}", app.digest);
    let drawn = angles(&harness);
    assert!((drawn[2].1.measurement() - 90.0).abs() < 2.0, "{drawn:?}");

    // Esc drops a line picked and leaves the tool.
    click_apart(&mut harness, Vec3::new(220.0, 20.0, 0.0));
    assert_eq!(harness.state().gesture.underlay_angle_lines.len(), 1);
    press(&mut harness, egui::Key::Escape);
    let app = harness.state();
    assert!(app.gesture.underlay_angle_lines.is_empty());
    assert_eq!(app.active_tool, ActiveTool::Select);

    // One Undo step each.
    harness.state_mut().undo();
    assert_eq!(angles(&harness).len(), 2);
}
