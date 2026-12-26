//! Ctrl+Z in the tools that draw into a drawing, in a headless window: it takes back the
//! last line drawn, or the points clicked for something not drawn yet, never both
//! (R1223og-DR-13, R1223og-SN-7).
use super::underlay_snapping_tests::imported_alone_with;
use super::underlay_transform_tests::{click, shell_of};
use crate::*;
use egui_kittest::Harness;
use ketchup_model::underlay::drawn::AddedObject;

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

fn rectangle_drawn() -> Harness<'static, KetchupApp> {
    let mut harness = shell_of(imported_alone_with(""));
    harness.state_mut().selection.clear();
    harness.state_mut().dispatch_command(AppCommand::Rectangle);
    for point in [[600.0, 0.0], [700.0, 100.0]] {
        click_apart(&mut harness, point);
    }
    assert_eq!(drawn(&harness), 1, "{}", harness.state().digest);
    harness
}

/// The heights of the elevation marks drawn, in metres.
fn levels(harness: &Harness<'_, KetchupApp>) -> Vec<f64> {
    let snapshot = harness.state().document.current();
    let underlay = snapshot.underlays().next().unwrap();
    (underlay.edits.added.iter())
        .filter_map(|added| match added {
            AddedObject::Elevation { mark, .. } => Some(mark.level_m()),
            _ => None,
        })
        .collect()
}

fn assert_levels(harness: &Harness<'_, KetchupApp>, expected: &[f64]) {
    let found = levels(harness);
    let close = found.len() == expected.len()
        && (found.iter().zip(expected)).all(|(found, expected)| (found - expected).abs() < 0.003);
    assert!(close, "{found:?} instead of {expected:?}");
}

/// Ctrl+Z took the rectangle back along with the ±0,000 level just clicked.
#[test]
fn ctrl_z_takes_back_the_zero_level_before_the_last_thing_drawn() {
    let mut harness = rectangle_drawn();
    let command = AppCommand::ElevationMarkIntoUnderlay;
    harness.state_mut().dispatch_command(command);
    click_apart(&mut harness, [750.0, -50.0]);
    ctrl_z(&mut harness);
    assert_eq!(drawn(&harness), 1, "the rectangle stays");
    let app = harness.state();
    assert_eq!(app.status_key, "status-underlay-elevation-datum");
    // The next click gives the level again.
    click_apart(&mut harness, [750.0, -100.0]);
    click_apart(&mut harness, [750.0, 200.0]);
    assert_levels(&harness, &[0.3]);
}

/// The level went with the mark, and the next click became a new ±0,000.
#[test]
fn undoing_an_elevation_mark_keeps_the_zero_level() {
    let mut harness = rectangle_drawn();
    let command = AppCommand::ElevationMarkIntoUnderlay;
    harness.state_mut().dispatch_command(command);
    for y in [-100.0, 0.0, 100.0] {
        click_apart(&mut harness, [750.0, y]);
    }
    assert_levels(&harness, &[0.1, 0.2]);
    ctrl_z(&mut harness);
    assert_levels(&harness, &[0.1]);
    click_apart(&mut harness, [750.0, 200.0]);
    assert_levels(&harness, &[0.1, 0.3]);
    // Every mark undone, the next Ctrl+Z takes the level, the one after it the rectangle.
    for left in [1, 0] {
        ctrl_z(&mut harness);
        assert_eq!(levels(&harness).len(), left);
    }
    ctrl_z(&mut harness);
    assert_eq!(drawn(&harness), 1, "only the level");
    assert_eq!(harness.state().gesture.underlay_elevation_datum, None);
    ctrl_z(&mut harness);
    assert_eq!(drawn(&harness), 0);
}

#[test]
fn ctrl_z_gives_up_a_quick_dimension_before_it_undoes() {
    let mut harness = rectangle_drawn();
    harness.state_mut().dispatch_command(AppCommand::Select);
    click_apart(&mut harness, [140.0, 20.0]);
    let command = AppCommand::QuickDimensionIntoUnderlay;
    harness.state_mut().dispatch_command(command);
    assert_eq!(
        harness.state().active_tool,
        ActiveTool::UnderlayQuickDimension
    );
    ctrl_z(&mut harness);
    assert_eq!(drawn(&harness), 1, "the rectangle stays");
    assert_eq!(harness.state().active_tool, ActiveTool::Select);
    ctrl_z(&mut harness);
    assert_eq!(drawn(&harness), 0);
}

/// The end points of the dimensions drawn, along X.
fn spans(harness: &Harness<'_, KetchupApp>) -> Vec<[f64; 2]> {
    let snapshot = harness.state().document.current();
    let underlay = snapshot.underlays().next().unwrap();
    (underlay.edits.added.iter())
        .filter_map(|added| match added {
            AddedObject::Dimension { dimension, .. } => {
                Some([dimension.first_mm[0], dimension.second_mm[0]])
            }
            _ => None,
        })
        .collect()
}

/// The chain went on from the dimension just undone and left a gap.
#[test]
fn a_continued_dimension_goes_on_from_the_last_one_still_there() {
    for baseline in [false, true] {
        let mut harness = shell_of(imported_alone_with(""));
        harness.state_mut().selection.clear();
        let command = AppCommand::DimensionIntoUnderlay;
        harness.state_mut().dispatch_command(command);
        for point in [[40.0, 20.0], [240.0, 20.0], [140.0, -60.0]] {
            click_apart(&mut harness, point);
        }
        harness.state_mut().dispatch_command(if baseline {
            AppCommand::BaselineDimensionIntoUnderlay
        } else {
            AppCommand::ContinuedDimensionIntoUnderlay
        });
        click_apart(&mut harness, [380.0, 20.0]);
        ctrl_z(&mut harness);
        assert_eq!(spans(&harness).len(), 1);
        click_apart(&mut harness, [600.0, 20.0]);
        let drawn = spans(&harness);
        assert_eq!(drawn.len(), 2, "{}", harness.state().digest);
        let from = if baseline { 40.0 } else { 240.0 };
        assert!((drawn[1][0] - from).abs() < 1e-6, "{drawn:?}");
        // Redo of what was undone is no longer offered; the last one leads the chain.
        click_apart(&mut harness, [700.0, 20.0]);
        let drawn = spans(&harness);
        let from = if baseline { 40.0 } else { drawn[1][1] };
        assert!((drawn[2][0] - from).abs() < 1e-6, "{drawn:?}");
        // With every link undone there is nothing to go on from.
        for _ in 0..3 {
            ctrl_z(&mut harness);
        }
        click_apart(&mut harness, [500.0, 20.0]);
        assert!(spans(&harness).is_empty(), "{:?}", spans(&harness));
    }
}
