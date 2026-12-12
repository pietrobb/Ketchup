//! The Quick dimension tool in a headless window (Peťo 2026-12-08, bod 9, T4.4): with lines,
//! an arc and a circle of a drawing picked, one click below them draws a chain of
//! dimensions of their ends and centres along X on the layer drawn into, one Undo step, and
//! Select is back. With nothing to measure picked the tool is not taken up.
use super::underlay_snapping_tests::imported_alone_with;
use super::underlay_transform_tests::{click, shell_of};
use crate::*;
use egui_kittest::Harness;
use ketchup_model::underlay::dimension::LinearDimension;
use ketchup_model::underlay::drawn::AddedObject;

/// A circle of radius 40 about (400, 70), object 4 after the wall, its arc and two axes.
const ROUND: &str = "0\nCIRCLE\n8\nwalls\n10\n400\n20\n70\n40\n40\n";

/// Apart from the next press, so the two are not taken for a double click.
fn click_apart(harness: &mut Harness<'_, KetchupApp>, at: Vec3) {
    click(harness, at);
    for _ in 0..40 {
        harness.step();
    }
}

fn dimensions(harness: &Harness<'_, KetchupApp>) -> Vec<(String, LinearDimension)> {
    let snapshot = harness.state().document.current();
    let underlay = snapshot.underlays().next().unwrap();
    (underlay.edits.added.iter())
        .filter_map(|added| match added {
            AddedObject::Dimension { layer, dimension } => Some((layer.clone(), dimension.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn a_click_below_the_picked_objects_draws_a_chain_of_their_ends_and_centres_in_one_step() {
    let mut harness = shell_of(imported_alone_with(ROUND));
    // Nothing picked: the tool is not taken up.
    harness
        .state_mut()
        .dispatch_command(AppCommand::QuickDimensionIntoUnderlay);
    assert_eq!(harness.state().active_tool, ActiveTool::Select);

    // The wall (40, 20)–(240, 20) picked, then its arc about (240, 70) from (240, 20) to
    // (290, 70) and the circle about (400, 70) with it.
    click_apart(&mut harness, Vec3::new(140.0, 20.0, 0.0));
    let picked = harness.state().picked_underlay_objects();
    assert_eq!(
        picked.as_ref().map(|(_, objects)| objects.clone()),
        Some(vec![0])
    );
    harness
        .state_mut()
        .selection
        .pick_underlay_objects(&[1, 4], true);
    harness
        .state_mut()
        .dispatch_command(AppCommand::QuickDimensionIntoUnderlay);
    let app = harness.state();
    assert_eq!(
        app.active_tool,
        ActiveTool::UnderlayQuickDimension,
        "{}",
        app.digest
    );
    let layer = app.underlay_draw_target().unwrap().layer;
    let undo = app.undo_step_count();

    // Below them: along X at x = 40, 240, 290 and 400 — 200, 50 and 110, one step.
    click_apart(&mut harness, Vec3::new(200.0, -60.0, 0.0));
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    assert_eq!(app.active_tool, ActiveTool::Select, "the tool ends");
    assert!(app.digest.contains("200 + 50 + 110"), "{}", app.digest);
    let drawn = dimensions(&harness);
    let measured: Vec<f64> = drawn.iter().map(|(_, d)| d.measurement()).collect();
    assert_eq!(measured.len(), 3, "{measured:?}");
    for (got, want) in measured.iter().zip([200.0, 50.0, 110.0]) {
        assert!((got - want).abs() < 1e-6, "{measured:?}");
    }
    for (own_layer, dimension) in &drawn {
        assert_eq!(own_layer, &layer);
        assert_eq!(dimension.angle_deg, 0.0);
        // Where nothing snaps, a click is as near as the pixels let it be.
        assert!((dimension.ends()[0][1] + 60.0).abs() < 3.0, "{dimension:?}");
    }
    // A chain: each starts where the last ended.
    assert_eq!(drawn[0].1.second_mm, drawn[1].1.first_mm);
    assert_eq!(drawn[1].1.second_mm, drawn[2].1.first_mm);

    // One Undo takes the whole chain away.
    harness.state_mut().undo();
    assert!(dimensions(&harness).is_empty());
}
