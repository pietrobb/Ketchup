//! The Dimension tool in a headless window (Peťo 2026-12-08, bod 9): three clicks draw a
//! dimension into the drawing on the layer drawn into, measuring the two points clicked
//! horizontally or vertically as the third lies; one Undo step, and Esc drops the points.
use super::underlay_snapping_tests::imported_alone_with;
use super::underlay_transform_tests::{click, press, shell_of};
use crate::*;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ketchup_model::underlay::dimension::LinearDimension;
use ketchup_model::underlay::drawn::AddedObject;

/// Apart from the next press, so the two are not taken for a double click.
fn settle(harness: &mut Harness<'_, KetchupApp>) {
    for _ in 0..40 {
        harness.step();
    }
}

fn click_apart(harness: &mut Harness<'_, KetchupApp>, at: Vec3) {
    click(harness, at);
    settle(harness);
}

/// The dimensions drawn into the drawing, with their layers.
fn dimensions(harness: &Harness<'_, KetchupApp>) -> Vec<(String, LinearDimension)> {
    let snapshot = harness.state().document.current();
    let underlay = snapshot.underlays().next().unwrap();
    underlay
        .edits
        .added
        .iter()
        .filter_map(|added| match added {
            AddedObject::Dimension { layer, dimension } => Some((layer.clone(), dimension.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn three_clicks_draw_a_dimension_of_two_points_into_the_drawing() {
    let mut harness = shell_of(imported_alone_with(""));
    // The wall line picked: the dimension goes on its layer.
    click_apart(&mut harness, Vec3::new(140.0, 20.0, 0.0));
    harness
        .state_mut()
        .dispatch_command(AppCommand::DimensionIntoUnderlay);
    let app = harness.state();
    assert_eq!(
        app.active_tool,
        ActiveTool::UnderlayDimension,
        "{}",
        app.digest
    );
    let layer = app.underlay_draw_target().unwrap().layer;
    let undo = app.undo_step_count();

    // The wall's two ends, then a point below it: a horizontal dimension of 200.
    click_apart(&mut harness, Vec3::new(40.0, 20.0, 0.0));
    click_apart(&mut harness, Vec3::new(240.0, 20.0, 0.0));
    assert_eq!(harness.state().undo_step_count(), undo, "two points only");
    assert!(dimensions(&harness).is_empty());
    click_apart(&mut harness, Vec3::new(140.0, -60.0, 0.0));
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    assert!(app.digest.contains("200"), "{}", app.digest);
    let drawn = dimensions(&harness);
    assert_eq!(drawn.len(), 1);
    let (own_layer, dimension) = &drawn[0];
    assert_eq!(own_layer, &layer);
    assert_eq!(dimension.angle_deg, 0.0);
    assert!(
        (dimension.measurement() - 200.0).abs() < 1e-6,
        "{dimension:?}"
    );
    assert!(
        // Where nothing snaps, a click is as near as the pixels let it be.
        (dimension.ends()[0][1] + 60.0).abs() < 3.0,
        "its line where clicked: {dimension:?}"
    );

    // The axis up at x = 60, its line beside it: a vertical dimension of 150; the tool
    // is ready for the next one at once.
    click_apart(&mut harness, Vec3::new(60.0, 0.0, 0.0));
    click_apart(&mut harness, Vec3::new(60.0, 150.0, 0.0));
    click_apart(&mut harness, Vec3::new(-40.0, 75.0, 0.0));
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 2, "{}", app.digest);
    let drawn = dimensions(&harness);
    assert_eq!(drawn.len(), 2);
    assert_eq!(drawn[1].1.angle_deg, 90.0);
    assert!((drawn[1].1.measurement() - 150.0).abs() < 1e-6, "{drawn:?}");

    // Esc drops a point clicked and leaves the tool.
    click_apart(&mut harness, Vec3::new(40.0, 20.0, 0.0));
    press(&mut harness, egui::Key::Escape);
    let app = harness.state();
    assert!(app.gesture.underlay_dimension.is_empty());
    assert_eq!(app.active_tool, ActiveTool::Select);
    assert_eq!(app.undo_step_count(), undo + 2);

    // One Undo step each.
    harness.state_mut().undo();
    settle(&mut harness);
    assert_eq!(dimensions(&harness).len(), 1);
}

/// Tools > Continued dimension into drawing (T4.4): after the wall's 200 is drawn, a click
/// at x = 300 draws 60 from where it ended on its line, and one at x = 380 another 80; one
/// Undo step each, and without a dimension to go on from the tool is refused.
#[test]
fn the_continued_dimension_tool_goes_on_from_the_last_dimension_on_its_line() {
    let mut harness = shell_of(imported_alone_with(""));
    click_apart(&mut harness, Vec3::new(140.0, 20.0, 0.0));
    harness
        .state_mut()
        .dispatch_command(AppCommand::ContinuedDimensionIntoUnderlay);
    let app = harness.state();
    assert_ne!(app.active_tool, ActiveTool::UnderlayContinuedDimension);
    assert!(dimensions(&harness).is_empty());

    harness
        .state_mut()
        .dispatch_command(AppCommand::DimensionIntoUnderlay);
    click_apart(&mut harness, Vec3::new(40.0, 20.0, 0.0));
    click_apart(&mut harness, Vec3::new(240.0, 20.0, 0.0));
    click_apart(&mut harness, Vec3::new(140.0, -60.0, 0.0));
    press(&mut harness, egui::Key::Escape);
    assert_eq!(dimensions(&harness).len(), 1, "{}", harness.state().digest);
    let wall = dimensions(&harness)[0].1.clone();

    harness
        .state_mut()
        .dispatch_command(AppCommand::ContinuedDimensionIntoUnderlay);
    let app = harness.state();
    assert_eq!(
        app.active_tool,
        ActiveTool::UnderlayContinuedDimension,
        "{}",
        app.digest
    );
    let undo = app.undo_step_count();
    // Nothing to snap to past the wall: as near as the pixels let the clicks be.
    click_apart(&mut harness, Vec3::new(300.0, 20.0, 0.0));
    click_apart(&mut harness, Vec3::new(380.0, 20.0, 0.0));
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 2, "{}", app.digest);
    let drawn = dimensions(&harness);
    assert_eq!(drawn.len(), 3);
    let (second, third) = (&drawn[1].1, &drawn[2].1);
    assert_eq!(
        second.first_mm, wall.second_mm,
        "it starts where the wall's ended"
    );
    assert_eq!(third.first_mm, second.second_mm);
    for (next, value) in [(second, 60.0), (third, 80.0)] {
        assert!((next.measurement() - value).abs() < 3.0, "{next:?}");
        assert_eq!(
            (next.angle_deg, next.line_mm),
            (wall.angle_deg, wall.line_mm)
        );
    }

    harness.state_mut().undo();
    settle(&mut harness);
    assert_eq!(dimensions(&harness).len(), 2);
}

/// Tools > Dimension style: arrows, text 5 mm high below the line; the next dimension the
/// tool draws has them, and so does the window started next (bod 9).
#[test]
fn the_dimension_style_window_styles_the_next_dimension_and_is_kept() {
    use super::dimension_style::PendingDimensionStyle;
    use crate::recent_files::user_settings::SettingsFile;
    use ketchup_model::underlay::dimension::{DimensionMark, DimensionTextPlace};

    let folder = tempfile::tempdir().unwrap();
    let file = SettingsFile::at(folder.path().join("display.txt"));
    let mut app = imported_alone_with("");
    app.keep_display_settings_in(file.clone());
    let mut harness = shell_of(app);
    let text = |harness: &Harness<'_, KetchupApp>, key: &str| harness.state().catalog.text(key);

    let tools = text(&harness, "menu-tools");
    harness
        .get_by_role_and_label(egui::accesskit::Role::Button, &tools)
        .click();
    settle(&mut harness);
    harness
        .get_by_label(&text(&harness, "menu-dimension-style"))
        .click();
    settle(&mut harness);
    assert!(
        harness
            .state()
            .modal
            .get::<PendingDimensionStyle>()
            .is_some()
    );
    harness.get_by_label("Arrow").click();
    harness.get_by_label("Below the line").click();
    settle(&mut harness);
    if let Some(pending) = harness.state_mut().modal.get_mut::<PendingDimensionStyle>() {
        pending.text_height = "5".to_owned();
    }
    settle(&mut harness);
    harness.get_by_label("Draw new dimensions so").click();
    settle(&mut harness);
    let app = harness.state();
    assert!(app.modal.get::<PendingDimensionStyle>().is_none());
    assert!(app.digest.contains("style"), "{}", app.digest);

    click_apart(&mut harness, Vec3::new(140.0, 20.0, 0.0));
    harness
        .state_mut()
        .dispatch_command(AppCommand::DimensionIntoUnderlay);
    click_apart(&mut harness, Vec3::new(40.0, 20.0, 0.0));
    click_apart(&mut harness, Vec3::new(240.0, 20.0, 0.0));
    click_apart(&mut harness, Vec3::new(140.0, -60.0, 0.0));
    let drawn = dimensions(&harness);
    assert_eq!(drawn.len(), 1, "{}", harness.state().digest);
    let style = drawn[0].1.style;
    assert_eq!(style.mark, DimensionMark::Arrow);
    assert_eq!(style.text_place, DimensionTextPlace::Below);
    // Ticks or arrows stay 2 mm on the paper, the text is 5 mm.
    assert!(
        (style.text_height_mm / style.mark_size_mm - 2.5).abs() < 1e-9,
        "{style:?}"
    );

    harness.state_mut().display_saved();
    assert_eq!(file.values("dimension-mark"), ["arrow"]);
    let mut next = KetchupApp::new();
    next.keep_display_settings_in(file);
    let kept = next.window.dimension;
    assert_eq!(
        (kept.mark, kept.text_place, kept.text_height_mm, kept.scale),
        (DimensionMark::Arrow, DimensionTextPlace::Below, 5.0, 50.0)
    );
}

/// With nothing to draw into, the Dimension tool makes an empty drawing to draw into, as
/// drawing into one does (capability review 1444).
#[test]
fn the_dimension_tool_draws_into_an_empty_drawing_in_a_blank_document() {
    let mut harness = shell_of(KetchupApp::with_catalog_and_initial_box(
        LocaleCatalog::english(),
        false,
    ));
    harness
        .state_mut()
        .dispatch_command(AppCommand::DimensionIntoUnderlay);
    let app = harness.state();
    assert_eq!(
        app.active_tool,
        ActiveTool::UnderlayDimension,
        "{}",
        app.digest
    );
    assert!(app.underlay_draw_target().is_some());
    let undo = app.undo_step_count();
    click_apart(&mut harness, Vec3::new(0.0, 0.0, 0.0));
    click_apart(&mut harness, Vec3::new(300.0, 0.0, 0.0));
    click_apart(&mut harness, Vec3::new(150.0, 100.0, 0.0));
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    let drawn = dimensions(&harness);
    assert_eq!(drawn.len(), 1);
    // Nothing to snap to: as near as the pixels let the clicks be.
    assert!((drawn[0].1.measurement() - 300.0).abs() < 3.0, "{drawn:?}");
    assert_eq!(drawn[0].1.angle_deg, 0.0);
}

/// Tools > Aligned dimension into drawing measures a slanted wall at its true length, not
/// its horizontal or vertical share (capability review 1455).
#[test]
fn the_aligned_dimension_tool_measures_a_slope_at_its_true_length() {
    let mut harness = shell_of(KetchupApp::with_catalog_and_initial_box(
        LocaleCatalog::english(),
        false,
    ));
    let menu = |harness: &Harness<'_, KetchupApp>, key: &str| harness.state().catalog.text(key);
    let tools = menu(&harness, "menu-tools");
    harness
        .get_by_role_and_label(egui::accesskit::Role::Button, &tools)
        .click();
    settle(&mut harness);
    harness
        .get_by_label(&menu(&harness, "tool-aligned-dimension-into-underlay"))
        .click();
    settle(&mut harness);
    let app = harness.state();
    assert_eq!(
        app.active_tool,
        ActiveTool::UnderlayAlignedDimension,
        "{}",
        app.digest
    );
    let undo = app.undo_step_count();

    // A 3-4-5 slope of 150, its line off to one side of the middle.
    click_apart(&mut harness, Vec3::new(0.0, 0.0, 0.0));
    click_apart(&mut harness, Vec3::new(90.0, 120.0, 0.0));
    click_apart(&mut harness, Vec3::new(25.0, 75.0, 0.0));
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    assert_eq!(app.active_tool, ActiveTool::UnderlayAlignedDimension);
    let drawn = dimensions(&harness);
    assert_eq!(drawn.len(), 1);
    let dimension = &drawn[0].1;
    // Nothing to snap to: as near as the pixels let the clicks be.
    assert!(
        (dimension.measurement() - 150.0).abs() < 3.0,
        "{dimension:?}"
    );
    assert!((dimension.angle_deg - 53.13).abs() < 2.0, "{dimension:?}");
}
