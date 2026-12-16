//! Peťo #16428 k44459, body 5 a 11: in a document that is only a drawing, a rectangle he
//! drew with the Rectangle tool was a face of the model: it had no grips, a window did not
//! pick it and the Hatch tool did not fill it. There the drawing tools now draw into the
//! drawing, so what he draws is the drawing's own as what it was read with.
use super::underlay_grips::UnderlayGrip;
use super::underlay_grips_tests::drag;
use super::underlay_snapping_tests::imported_alone_with;
use super::underlay_transform_tests::{click, shell_of};
use crate::*;
use egui_kittest::Harness;
use ketchup_model::underlay::drawn::{AddedObject, DrawnShape};

fn settle(harness: &mut Harness<'_, KetchupApp>) {
    for _ in 0..40 {
        harness.step();
    }
}

/// The shapes drawn into the drawing, in order.
fn drawn(harness: &Harness<'_, KetchupApp>) -> Vec<DrawnShape> {
    let snapshot = harness.state().document.current();
    let underlay = snapshot.underlays().next().unwrap();
    (underlay.edits.added.iter())
        .filter_map(|added| match added {
            AddedObject::Drawn { shape, .. } => Some(shape.clone()),
            _ => None,
        })
        .collect()
}

/// The corners of a closed polyline.
fn closed_corners(shape: &DrawnShape) -> Vec<[f64; 2]> {
    let DrawnShape::Polyline {
        points_mm,
        closed: true,
    } = shape
    else {
        panic!("not a closed polyline: {shape:?}");
    };
    points_mm.clone()
}

/// Whether `point` is within a few millimetres of `near`: a click lands on a pixel.
fn close_to(point: [f64; 2], near: [f64; 2]) -> bool {
    (point[0] - near[0]).hypot(point[1] - near[1]) < 5.0
}

fn model_features(harness: &Harness<'_, KetchupApp>) -> usize {
    harness.state().document.current().features().count()
}

#[test]
fn a_rectangle_drawn_in_a_drawing_document_has_grips_is_window_picked_and_hatched() {
    let mut harness = shell_of(imported_alone_with(""));
    harness.state_mut().selection.clear();
    harness.state_mut().dispatch_command(AppCommand::Rectangle);
    let app = harness.state();
    assert!(app.underlay_draw_target().is_some(), "{}", app.digest);
    click(&mut harness, Vec3::new(800.0, 0.0, 0.0));
    click(&mut harness, Vec3::new(950.0, 150.0, 0.0));
    settle(&mut harness);
    assert_eq!(model_features(&harness), 0, "drawn into the model");
    let shapes = drawn(&harness);
    assert_eq!(shapes.len(), 1, "{shapes:?}");
    let corners = closed_corners(&shapes[0]);
    let expected = [[800.0, 0.0], [950.0, 0.0], [950.0, 150.0], [800.0, 150.0]];
    assert_eq!(corners.len(), 4, "{corners:?}");
    assert!(
        (corners.iter().zip(expected)).all(|(corner, near)| close_to(*corner, near)),
        "{corners:?}"
    );

    // Picked by a click on a side, it shows the grips of its corners (bod 5).
    harness.state_mut().dispatch_command(AppCommand::Select);
    click(&mut harness, Vec3::new(875.0, 0.0, 0.0));
    settle(&mut harness);
    let corners = (harness.state().underlay_grips().map(|(_, _, grips)| grips))
        .unwrap_or_default()
        .into_iter()
        .filter(|grip| matches!(grip, UnderlayGrip::Corner { .. }))
        .count();
    assert_eq!(corners, 4);

    // A window around it, left to right, picks it (bod 11).
    harness.state_mut().selection.clear();
    settle(&mut harness);
    drag(
        &mut harness,
        Vec3::new(760.0, -40.0, 0.0),
        Vec3::new(990.0, 190.0, 0.0),
    );
    let picked = harness.state().picked_underlay_objects();
    assert_eq!(
        picked.as_ref().map(|(_, ids)| ids.len()),
        Some(1),
        "{picked:?}"
    );

    // The Hatch tool fills it with one click inside (bod 11).
    harness.state_mut().selection.clear();
    harness
        .state_mut()
        .dispatch_command(AppCommand::HatchIntoUnderlay);
    crate::tests::shell::step_until(
        &mut harness,
        std::time::Duration::from_secs(60),
        "the closed areas found",
        KetchupApp::underlay_regions_ready,
    );
    let undo = harness.state().undo_step_count();
    click(&mut harness, Vec3::new(875.0, 75.0, 0.0));
    settle(&mut harness);
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    let hatches = (drawn(&harness).into_iter())
        .filter(|shape| matches!(shape, DrawnShape::Hatch { .. }))
        .count();
    assert_eq!(hatches, 1);
}

#[test]
fn a_polygon_drawn_in_a_drawing_document_is_a_closed_polyline_of_it() {
    let mut harness = shell_of(imported_alone_with(""));
    harness.state_mut().selection.clear();
    harness.state_mut().dispatch_command(AppCommand::Polygon);
    let sides = harness.state().gesture.sketch.polygon_sides();
    click(&mut harness, Vec3::new(400.0, 300.0, 0.0));
    click(&mut harness, Vec3::new(500.0, 300.0, 0.0));
    settle(&mut harness);
    assert_eq!(model_features(&harness), 0, "drawn into the model");
    let shapes = drawn(&harness);
    assert_eq!(shapes.len(), 1, "{shapes:?}");
    let corners = closed_corners(&shapes[0]);
    assert_eq!(corners.len(), sides);
    assert!(
        corners
            .iter()
            .any(|corner| close_to(*corner, [500.0, 300.0])),
        "{corners:?}"
    );
}

#[test]
fn a_picked_text_stays_shaded_while_it_is_picked() {
    // Bod 10: the pointer gone off it, the text picked is still shown picked.
    let mut app = imported_alone_with("0\nTEXT\n5\n30\n8\n0\n10\n100\n20\n100\n40\n50\n1\nAB\n");
    let underlay = app.document.current().underlays().next().unwrap().clone();
    let lines = app.cached_underlay_lines(&underlay).unwrap();
    let text = (lines.objects().objects.iter())
        .position(|object| object.kind.name() == "TEXT")
        .and_then(|at| u32::try_from(at).ok())
        .unwrap();
    app.pick_underlay_objects(underlay.id, &[text], false);
    app.hover.underlay_object = None;
    let context = egui::Context::default();
    let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(1200.0, 1000.0));
    let output = context.run(egui::RawInput::default(), |context| {
        let painter = context.layer_painter(egui::LayerId::background());
        app.paint_picked_underlay_objects(&painter, rect);
    });
    let shaded = (output.shapes.iter())
        .filter(|clipped| {
            matches!(&clipped.shape, egui::Shape::Path(path)
                if path.closed && path.fill != Color32::TRANSPARENT)
        })
        .count();
    assert_eq!(shaded, 1);
}

/// Peťo #16428 k44487: "the drawing has no layer \"0\"". Drawing into a drawing on its layer
/// 0 was kept when he opened another document, whose drawing has no layer 0; the rectangle
/// he drew there was refused. The document opened draws on a layer of its own drawing.
#[test]
fn drawing_into_layer_zero_does_not_outlive_the_document_it_was_on() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("no-layer-zero.ketchup");
    let mut other = imported_alone_with("");
    let layer_names = |app: &KetchupApp| {
        let snapshot = app.document.current();
        let underlay = snapshot.underlays().next().unwrap();
        (underlay.layers.iter())
            .map(|layer| layer.name.clone())
            .collect::<Vec<_>>()
    };
    assert!(!layer_names(&other).contains(&"0".to_owned()));
    assert!(other.save_document_to(&path));

    let on_zero = "0\nLINE\n8\n0\n10\n0\n20\n300\n11\n240\n21\n300\n";
    let dialogs = dialogs::ScriptedFileDialogs::new()
        .queue_open(&path)
        .always_discard();
    let mut harness = shell_of(imported_alone_with(on_zero).with_dialogs(Box::new(dialogs)));
    harness.state_mut().selection.clear();
    harness.state_mut().dispatch_command(AppCommand::Rectangle);
    let target = harness.state().underlay_draw_target();
    assert_eq!(target.map(|target| target.layer).as_deref(), Some("0"));

    // File > Open, Ctrl+O.
    harness.input_mut().events.push(egui::Event::Key {
        key: egui::Key::O,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::COMMAND,
    });
    crate::tests::shell::step_until(
        &mut harness,
        std::time::Duration::from_secs(60),
        "the other document opened",
        |app| app.file.path.as_deref() == Some(path.as_path()),
    );
    let layers = layer_names(harness.state());
    // The document opened comes with its own view: out until the rectangle is in it.
    harness.state_mut().dispatch_command(AppCommand::ViewTop);
    harness.step();
    for _ in 0..20 {
        let app = harness.state();
        let rect = app.camera.viewport_rect.unwrap().shrink(20.0);
        let shown = [[800.0, 0.0, 0.0], [950.0, 150.0, 0.0]]
            .into_iter()
            .all(|[x, y, z]| {
                app.viewport_position(Vec3::new(x, y, z))
                    .is_some_and(|screen| rect.contains(screen))
            });
        if shown {
            break;
        }
        harness.state_mut().dispatch_command(AppCommand::ZoomOut);
        harness.step();
    }
    harness.state_mut().selection.clear();
    harness.state_mut().dispatch_command(AppCommand::Rectangle);
    click(&mut harness, Vec3::new(800.0, 0.0, 0.0));
    click(&mut harness, Vec3::new(950.0, 150.0, 0.0));
    settle(&mut harness);
    let app = harness.state();
    let snapshot = app.document.current();
    let underlay = snapshot.underlays().next().unwrap();
    let drawn_on = (underlay.edits.added.iter())
        .filter_map(|added| match added {
            AddedObject::Drawn { layer, .. } => Some(layer.clone()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(drawn_on.len(), 1, "{}", app.digest);
    assert!(layers.contains(&drawn_on[0]), "{drawn_on:?} {layers:?}");
    assert_eq!(layer_names(app), layers);
}

#[test]
fn draw_into_drawing_turned_off_draws_into_the_model_again() {
    let mut harness = shell_of(imported_alone_with(""));
    harness.state_mut().selection.clear();
    harness.state_mut().dispatch_command(AppCommand::Rectangle);
    assert!(harness.state().underlay_draw_target().is_some());
    harness
        .state_mut()
        .dispatch_command(AppCommand::DrawIntoUnderlay);
    assert!(harness.state().underlay_draw_target().is_none());
    harness.state_mut().dispatch_command(AppCommand::Line);
    harness.state_mut().dispatch_command(AppCommand::Rectangle);
    assert!(harness.state().underlay_draw_target().is_none());
    click(&mut harness, Vec3::new(800.0, 0.0, 0.0));
    click(&mut harness, Vec3::new(950.0, 150.0, 0.0));
    settle(&mut harness);
    assert!(drawn(&harness).is_empty());
    assert!(model_features(&harness) > 0, "{}", harness.state().digest);
}
