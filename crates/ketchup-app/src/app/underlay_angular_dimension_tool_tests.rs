//! The Angular dimension tool in a headless window (Peťo 2026-12-08, bod 9, T4.4): two
//! lines of the drawing and a click for the arc, or a vertex, two arms and the arc, draw
//! the angle into the drawing on the layer drawn into; one Undo step each, Esc drops the
//! lines picked.
use super::underlay_grips::UnderlayGrip;
use super::underlay_grips_tests::drag;
use super::underlay_snapping_tests::imported_alone_with;
use super::underlay_transform_tests::{click, press, shell_of};
use crate::*;
use egui_kittest::Harness;
use ketchup_model::underlay::angular_dimension::{AngularDimension, AngularGrip};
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

/// The grips of the angular dimension picked alone, by grip.
fn angular_grips(harness: &Harness<'_, KetchupApp>) -> Vec<(AngularGrip, [f64; 2])> {
    let Some((_, _, grips)) = harness.state().underlay_grips() else {
        return Vec::new();
    };
    (grips.iter())
        .filter_map(|grip| match grip {
            UnderlayGrip::Angular { at, grip } => Some((*grip, *at)),
            _ => None,
        })
        .collect()
}

/// An angular dimension drawn with the tool and picked alone with Select shows its vertex,
/// arm points and arc point as grips (bod 9, capability review 1470). The arc grip dragged
/// out takes the arc further at the same angle, an arm grip dragged measures anew; one Undo
/// step each, and Undo gives back the dimension as drawn.
#[test]
fn a_picked_angular_dimension_shows_grips_and_a_dragged_one_measures_anew() {
    let mut harness = shell_of(imported_alone_with(SLOPE));
    // The wall picked gives the drawing and layer to draw into.
    click_apart(&mut harness, Vec3::new(220.0, 20.0, 0.0));
    harness
        .state_mut()
        .dispatch_command(AppCommand::AngularDimensionIntoUnderlay);
    for at in [
        [300.0, -80.0],
        [380.0, -80.0],
        [300.0, -10.0],
        [340.0, -40.0],
    ] {
        click_apart(&mut harness, Vec3::new(at[0], at[1], 0.0));
    }
    let drawn = angles(&harness);
    assert_eq!(drawn.len(), 1, "{}", harness.state().digest);
    let placed = drawn[0].1.clone();
    press(&mut harness, egui::Key::Escape);
    assert_eq!(harness.state().active_tool, ActiveTool::Select);

    // Picked on its arc: four grips, at its points.
    let arc = placed.arc_mm;
    click_apart(&mut harness, Vec3::new(arc[0], arc[1], 0.0));
    let grips = angular_grips(&harness);
    assert_eq!(grips.len(), 4, "{grips:?} {}", harness.state().digest);
    let at = |grips: &[(AngularGrip, [f64; 2])], grip| {
        grips.iter().find(|(own, _)| *own == grip).unwrap().1
    };
    for grip in AngularGrip::ALL {
        assert_eq!(at(&grips, grip), placed.grip(grip), "{grip:?}");
    }
    let undo = harness.state().undo_step_count();

    // The arc further out along its middle: the same angle on a larger arc.
    drag(
        &mut harness,
        Vec3::new(arc[0], arc[1], 0.0),
        Vec3::new(arc[0] + 30.0, arc[1] + 30.0, 0.0),
    );
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    assert!(app.digest.contains('°'), "{}", app.digest);
    let moved = angles(&harness)[0].1.clone();
    assert!(moved.radius() > placed.radius() + 30.0, "{moved:?}");
    assert!((moved.measurement() - placed.measurement()).abs() < 1e-9);
    assert_eq!(at(&angular_grips(&harness), AngularGrip::Arc), moved.arc_mm);

    // The second arm turned toward the first, to atan(60 / 30) = 63,4°: measured anew.
    let second = placed.second_mm;
    drag(
        &mut harness,
        Vec3::new(second[0], second[1], 0.0),
        Vec3::new(330.0, -20.0, 0.0),
    );
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 2, "{}", app.digest);
    let turned = angles(&harness)[0].1.clone();
    assert!((turned.measurement() - 63.435).abs() < 3.0, "{turned:?}");
    assert_eq!(turned.vertex_mm, placed.vertex_mm);

    harness.state_mut().undo();
    harness.state_mut().undo();
    assert_eq!(angles(&harness)[0].1, placed);
}
