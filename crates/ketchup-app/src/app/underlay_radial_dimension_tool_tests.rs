//! The Radius and Diameter dimension tools in a headless window (Peťo 2026-12-08, bod 9,
//! T4.4): a circle or arc of the drawing and a click for the text draw its radius or
//! diameter into the drawing on the layer drawn into, one Undo step each; Esc drops the
//! circle picked. Picked with Select, it shows its centre, point and text as grips.
use super::underlay_grips::UnderlayGrip;
use super::underlay_grips_tests::drag;
use super::underlay_snapping_tests::imported_alone_with;
use super::underlay_transform_tests::{click, press, shell_of};
use crate::*;
use egui_kittest::Harness;
use ketchup_model::underlay::drawn::AddedObject;
use ketchup_model::underlay::radial_dimension::{RadialDimension, RadialGrip, RadialKind};

/// A circle of radius 40 about (400, 70) and the upper half of one of radius 30 about
/// (600, 70).
const ROUND: &str = concat!(
    "0\nCIRCLE\n8\nwalls\n10\n400\n20\n70\n40\n40\n",
    "0\nARC\n8\nwalls\n10\n600\n20\n70\n40\n30\n50\n0\n51\n180\n",
);

/// Apart from the next press, so the two are not taken for a double click.
fn click_apart(harness: &mut Harness<'_, KetchupApp>, at: Vec3) {
    click(harness, at);
    for _ in 0..40 {
        harness.step();
    }
}

/// The radius and diameter dimensions drawn into the drawing, with their layers.
fn radials(harness: &Harness<'_, KetchupApp>) -> Vec<(String, RadialDimension)> {
    let snapshot = harness.state().document.current();
    let underlay = snapshot.underlays().next().unwrap();
    (underlay.edits.added.iter())
        .filter_map(|added| match added {
            AddedObject::Radial { layer, dimension } => Some((layer.clone(), dimension.clone())),
            _ => None,
        })
        .collect()
}

fn near(a: [f64; 2], b: [f64; 2], within: f64) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) <= within
}

#[test]
fn a_circle_or_arc_and_a_click_for_the_text_draw_its_radius_or_diameter() {
    let mut harness = shell_of(imported_alone_with(ROUND));
    // The wall picked: the dimensions go on its layer.
    click_apart(&mut harness, Vec3::new(140.0, 20.0, 0.0));
    harness
        .state_mut()
        .dispatch_command(AppCommand::RadiusDimensionIntoUnderlay);
    let app = harness.state();
    assert_eq!(
        app.active_tool,
        ActiveTool::UnderlayRadiusDimension,
        "{}",
        app.digest
    );
    let layer = app.underlay_draw_target().unwrap().layer;
    let undo = app.undo_step_count();

    // A click off any circle picks none and says so.
    click_apart(&mut harness, Vec3::new(500.0, -100.0, 0.0));
    let app = harness.state();
    assert_eq!(app.gesture.underlay_circle, None);
    assert!(app.digest.contains("circle or arc"), "{}", app.digest);

    // The circle, then the text right of it: R40 exactly, as the drawing gives it, its
    // line from the centre through the circle at (440, 70).
    click_apart(&mut harness, Vec3::new(440.0, 70.0, 0.0));
    let (center, radius) = harness.state().gesture.underlay_circle.unwrap();
    assert!(near(center, [400.0, 70.0], 1e-6), "{center:?}");
    assert!((radius - 40.0).abs() < 1e-6, "{radius}");
    assert_eq!(harness.state().undo_step_count(), undo, "the circle only");
    click_apart(&mut harness, Vec3::new(480.0, 70.0, 0.0));
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    assert!(app.digest.contains("R40"), "{}", app.digest);
    assert_eq!(app.gesture.underlay_circle, None);
    let drawn = radials(&harness);
    assert_eq!(drawn.len(), 1);
    let (own_layer, radius) = &drawn[0];
    assert_eq!(own_layer, &layer);
    assert_eq!(radius.kind, RadialKind::Radius);
    assert!((radius.measurement() - 40.0).abs() < 1e-6, "{radius:?}");
    assert!(near(radius.chord_mm, [440.0, 70.0], 1.0), "{radius:?}");

    // The arc with the Diameter tool, the text above it: Ø60.
    harness
        .state_mut()
        .dispatch_command(AppCommand::DiameterDimensionIntoUnderlay);
    click_apart(&mut harness, Vec3::new(600.0, 100.0, 0.0));
    click_apart(&mut harness, Vec3::new(600.0, 150.0, 0.0));
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 2, "{}", app.digest);
    assert!(app.digest.contains("Ø60"), "{}", app.digest);
    let drawn = radials(&harness);
    let diameter = &drawn[1].1;
    assert_eq!(diameter.kind, RadialKind::Diameter);
    assert!((diameter.measurement() - 60.0).abs() < 1e-6, "{diameter:?}");

    // Esc drops the circle picked, here at its bottom, and leaves the tool.
    click_apart(&mut harness, Vec3::new(400.0, 30.0, 0.0));
    assert!(harness.state().gesture.underlay_circle.is_some());
    press(&mut harness, egui::Key::Escape);
    let app = harness.state();
    assert_eq!(app.gesture.underlay_circle, None);
    assert_eq!(app.active_tool, ActiveTool::Select);

    // One Undo step each.
    harness.state_mut().undo();
    assert_eq!(radials(&harness).len(), 1);
}

/// The grips of the radial dimension picked alone, by grip.
fn radial_grips(harness: &Harness<'_, KetchupApp>) -> Vec<(RadialGrip, [f64; 2])> {
    let Some((_, _, grips)) = harness.state().underlay_grips() else {
        return Vec::new();
    };
    (grips.iter())
        .filter_map(|grip| match grip {
            UnderlayGrip::Radial { at, grip } => Some((*grip, *at)),
            _ => None,
        })
        .collect()
}

/// A radius dimension drawn with the tool and picked alone with Select shows its centre,
/// point and text as grips (bod 9). The text dragged turns the line toward it, the radius
/// kept; the point dragged away measures a larger circle. One Undo step each, and Undo
/// gives back the dimension as drawn.
#[test]
fn a_picked_radius_dimension_shows_grips_and_a_dragged_one_measures_anew() {
    let mut harness = shell_of(imported_alone_with(ROUND));
    click_apart(&mut harness, Vec3::new(140.0, 20.0, 0.0));
    harness
        .state_mut()
        .dispatch_command(AppCommand::RadiusDimensionIntoUnderlay);
    click_apart(&mut harness, Vec3::new(440.0, 70.0, 0.0));
    click_apart(&mut harness, Vec3::new(480.0, 70.0, 0.0));
    let drawn = radials(&harness);
    assert_eq!(drawn.len(), 1, "{}", harness.state().digest);
    let placed = drawn[0].1.clone();
    press(&mut harness, egui::Key::Escape);
    assert_eq!(harness.state().active_tool, ActiveTool::Select);

    // Picked on its line beyond the circle: three grips, at its points.
    click_apart(&mut harness, Vec3::new(465.0, 70.0, 0.0));
    let grips = radial_grips(&harness);
    assert_eq!(grips.len(), 3, "{grips:?} {}", harness.state().digest);
    let at = |grips: &[(RadialGrip, [f64; 2])], grip| {
        grips.iter().find(|(own, _)| *own == grip).unwrap().1
    };
    for grip in RadialGrip::ALL {
        assert_eq!(at(&grips, grip), placed.grip(grip), "{grip:?}");
    }
    let undo = harness.state().undo_step_count();

    // The text dragged straight above the centre: the line turns up, R40 kept.
    let text = placed.grip(RadialGrip::Text);
    drag(
        &mut harness,
        Vec3::new(text[0], text[1], 0.0),
        Vec3::new(400.0, 150.0, 0.0),
    );
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    assert!(app.digest.contains("R40"), "{}", app.digest);
    let turned = radials(&harness)[0].1.clone();
    assert!(near(turned.chord_mm, [400.0, 110.0], 2.0), "{turned:?}");
    assert!((turned.measurement() - placed.measurement()).abs() < 1e-9);

    // Its point dragged below the centre, clear of the lines it would snap to: a circle of
    // radius about 130.
    let chord = turned.chord_mm;
    drag(
        &mut harness,
        Vec3::new(chord[0], chord[1], 0.0),
        Vec3::new(400.0, -60.0, 0.0),
    );
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 2, "{}", app.digest);
    let larger = radials(&harness)[0].1.clone();
    assert!((larger.measurement() - 130.0).abs() < 2.0, "{larger:?}");
    assert_eq!(larger.center_mm, placed.center_mm);

    harness.state_mut().undo();
    harness.state_mut().undo();
    assert_eq!(radials(&harness)[0].1, placed);
}
