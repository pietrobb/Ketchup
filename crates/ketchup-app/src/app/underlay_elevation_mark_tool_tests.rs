//! The Elevation mark tool in a headless window (Peťo 2026-12-08, bod 9, T4.4): a click on
//! the ±0,000 level, then one on each level draws its mark with its height in metres into
//! the drawing on the layer drawn into, one Undo step each. Picked with Select, a mark
//! shows its tip and text as grips; its tip dragged marks the level it is let go on.
use super::underlay_grips::UnderlayGrip;
use super::underlay_grips_tests::drag;
use super::underlay_snapping_tests::imported_alone_with;
use super::underlay_transform_tests::{click, press, shell_of};
use crate::*;
use egui_kittest::Harness;
use ketchup_model::underlay::drawn::AddedObject;
use ketchup_model::underlay::elevation_mark::{ElevationGrip, ElevationMark};

/// A circle of radius 40 about (400, 70), so the drawing has more than its wall.
const ROUND: &str = "0\nCIRCLE\n8\nwalls\n10\n400\n20\n70\n40\n40\n";

/// Apart from the next press, so the two are not taken for a double click.
fn click_apart(harness: &mut Harness<'_, KetchupApp>, at: Vec3) {
    click(harness, at);
    for _ in 0..40 {
        harness.step();
    }
}

/// The elevation marks drawn into the drawing, with their layers.
fn marks(harness: &Harness<'_, KetchupApp>) -> Vec<(String, ElevationMark)> {
    let snapshot = harness.state().document.current();
    let underlay = snapshot.underlays().next().unwrap();
    (underlay.edits.added.iter())
        .filter_map(|added| match added {
            AddedObject::Elevation { layer, mark } => Some((layer.clone(), mark.clone())),
            _ => None,
        })
        .collect()
}

/// The tool on, the wall picked first so the marks go on its layer.
fn elevation_tool(harness: &mut Harness<'_, KetchupApp>) {
    click_apart(harness, Vec3::new(140.0, 20.0, 0.0));
    harness
        .state_mut()
        .dispatch_command(AppCommand::ElevationMarkIntoUnderlay);
    let app = harness.state();
    assert_eq!(
        app.active_tool,
        ActiveTool::UnderlayElevationMark,
        "{}",
        app.digest
    );
}

#[test]
fn the_datum_and_a_click_on_each_level_draw_its_mark_in_metres() {
    let mut harness = shell_of(imported_alone_with(ROUND));
    elevation_tool(&mut harness);
    let app = harness.state();
    let layer = app.underlay_draw_target().unwrap().layer;
    let undo = app.undo_step_count();

    // The ±0,000 level: no mark yet.
    click_apart(&mut harness, Vec3::new(700.0, -100.0, 0.0));
    let app = harness.state();
    let datum = app.gesture.underlay_elevation_datum.unwrap();
    assert!((datum.at[1] + 100.0).abs() < 2.0, "{datum:?}");
    assert_eq!(app.undo_step_count(), undo, "the datum only");

    // A level 300 above it, then one 150 below it: one step each.
    click_apart(&mut harness, Vec3::new(700.0, 200.0, 0.0));
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    click_apart(&mut harness, Vec3::new(760.0, -250.0, 0.0));
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 2, "{}", app.digest);
    let drawn = marks(&harness);
    assert_eq!(drawn.len(), 2);
    let (own_layer, above) = &drawn[0];
    assert_eq!(own_layer, &layer);
    assert!((above.level_m() - 0.3).abs() < 0.002, "{above:?}");
    assert!(above.text().starts_with("+0,3"), "{}", above.text());
    assert!(app.digest.contains("-0,15"), "{}", app.digest);
    assert!((drawn[1].1.level_m() + 0.15).abs() < 0.002);
    // Its text right of its triangle.
    assert!(above.text_offset_mm > 0.0);

    // Esc leaves the tool and forgets the datum.
    press(&mut harness, egui::Key::Escape);
    let app = harness.state();
    assert_eq!(app.active_tool, ActiveTool::Select);
    assert_eq!(app.gesture.underlay_elevation_datum, None);

    harness.state_mut().undo();
    assert_eq!(marks(&harness).len(), 1);
}

/// The grips of the elevation mark picked alone, by grip.
fn elevation_grips(harness: &Harness<'_, KetchupApp>) -> Vec<(ElevationGrip, [f64; 2])> {
    let Some((_, _, grips)) = harness.state().underlay_grips() else {
        return Vec::new();
    };
    (grips.iter())
        .filter_map(|grip| match grip {
            UnderlayGrip::Elevation { at, grip } => Some((*grip, *at)),
            _ => None,
        })
        .collect()
}

/// R1223og-AN-7: a mark picked alone and taken by the Move tool to another level says that
/// level, as its tip dragged there does; it does not take its datum along.
#[test]
fn a_mark_moved_alone_with_the_move_tool_marks_the_level_it_lands_on() {
    let mut harness = shell_of(imported_alone_with(ROUND));
    elevation_tool(&mut harness);
    click_apart(&mut harness, Vec3::new(700.0, -100.0, 0.0));
    click_apart(&mut harness, Vec3::new(700.0, 0.0, 0.0));
    let placed = marks(&harness)[0].1.clone();
    press(&mut harness, egui::Key::Escape);
    let text = placed.grip(ElevationGrip::Text);
    click_apart(&mut harness, Vec3::new(text[0], text[1], 0.0));
    assert_eq!(elevation_grips(&harness).len(), 2);
    let undo = harness.state().undo_step_count();

    // From an end of the wall to an end of the axis 100 above it.
    harness.state_mut().dispatch_command(AppCommand::Move);
    click_apart(&mut harness, Vec3::new(240.0, 20.0, 0.0));
    click_apart(&mut harness, Vec3::new(240.0, 120.0, 0.0));
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    let moved = marks(&harness)[0].1.clone();
    assert!((moved.level_m() - placed.level_m() - 0.1).abs() < 1e-9);
    assert_eq!(moved.datum_mm, placed.datum_mm);
    harness.state_mut().undo();
    assert_eq!(marks(&harness)[0].1, placed);
}

/// A mark drawn with the tool and picked alone with Select shows its tip and text as
/// grips (bod 9). Its tip dragged up marks the higher level; its text dragged left goes
/// left of the triangle. One Undo step each, and Undo gives back the mark as drawn.
#[test]
fn a_picked_elevation_mark_shows_grips_and_its_dragged_tip_marks_another_level() {
    let mut harness = shell_of(imported_alone_with(ROUND));
    elevation_tool(&mut harness);
    click_apart(&mut harness, Vec3::new(700.0, -100.0, 0.0));
    // Low enough that its text, far right in this view, stays in it when raised.
    click_apart(&mut harness, Vec3::new(700.0, 0.0, 0.0));
    let drawn = marks(&harness);
    assert_eq!(drawn.len(), 1, "{}", harness.state().digest);
    let placed = drawn[0].1.clone();
    press(&mut harness, egui::Key::Escape);

    // Picked on its baseline under its text: two grips, at its tip and text.
    let text = placed.grip(ElevationGrip::Text);
    click_apart(&mut harness, Vec3::new(text[0], text[1], 0.0));
    let grips = elevation_grips(&harness);
    assert_eq!(grips.len(), 2, "{grips:?} {}", harness.state().digest);
    for (grip, at) in &grips {
        assert_eq!(*at, placed.grip(*grip), "{grip:?}");
    }
    let undo = harness.state().undo_step_count();

    // The tip dragged 100 up: about +0,200, as near as the pointer lands.
    let tip = placed.grip(ElevationGrip::Point);
    drag(
        &mut harness,
        Vec3::new(tip[0], tip[1], 0.0),
        Vec3::new(tip[0], tip[1] + 100.0, 0.0),
    );
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    let raised = marks(&harness)[0].1.clone();
    assert!((raised.level_m() - 0.2).abs() < 0.003, "{raised:?}");
    assert!(app.digest.contains(&raised.text()), "{}", app.digest);
    assert_eq!(raised.datum_mm, placed.datum_mm);

    // Its text dragged left of the tip.
    let text = raised.grip(ElevationGrip::Text);
    drag(
        &mut harness,
        Vec3::new(text[0], text[1], 0.0),
        Vec3::new(raised.point_mm[0] - 60.0, text[1], 0.0),
    );
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 2, "{}", app.digest);
    let left = marks(&harness)[0].1.clone();
    assert!(left.text_offset_mm < 0.0, "{left:?}");
    assert_eq!(left.point_mm, raised.point_mm);

    harness.state_mut().undo();
    harness.state_mut().undo();
    assert_eq!(marks(&harness)[0].1, placed);
}
