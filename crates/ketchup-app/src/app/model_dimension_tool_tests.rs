//! The Dimension tool on a program's model in a headless window (CENTAURY 16438): three
//! clicks put a dimension of the document between two corners of a part, one Undo step,
//! with no drawing made for it, and the program keeps driving the model.
use super::underlay_transform_tests::{click, point, shell_of};
use crate::*;
use egui_kittest::Harness;
use ketchup_model::annotation::AnnotationMark;
use ketchup_model::document::RuleProgramSource;

fn program(source: &str) -> RuleProgramSource {
    RuleProgramSource {
        variants: Default::default(),
        file_name: "kitchen.star".into(),
        source: source.into(),
        overrides: BTreeMap::new(),
    }
}

fn settle(harness: &mut Harness<'_, KetchupApp>) {
    for _ in 0..40 {
        harness.step();
    }
}

#[test]
fn a_dimension_between_parts_in_the_startup_perspective_keeps_the_program() {
    let mut app = KetchupApp::startup_window(LocaleCatalog::english());
    let source = program(
        "box('left', (20, 40, 30), at=(-60, 0, 0))\nbox('right', (20, 40, 30), at=(40, 0, 0))",
    );
    app.apply_program_source(source.clone(), true).unwrap();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let mut harness = Harness::builder()
        .with_size(Vec2::new(1600.0, 1000.0))
        .build_state(|ctx, app: &mut KetchupApp| app.ui(ctx), app);
    settle(&mut harness);
    let app = harness.state_mut();
    assert_eq!(app.projection_mode(), ProjectionMode::Perspective);
    let undo = app.undo_step_count();
    app.dispatch_command(AppCommand::DimensionIntoUnderlay);
    for x in [-40.0, 40.0] {
        click(&mut harness, Vec3::new(x, 0.0, 30.0));
        settle(&mut harness);
    }
    assert_eq!(harness.state().undo_step_count(), undo);
    click(&mut harness, Vec3::new(0.0, -25.0, 30.0));
    settle(&mut harness);
    let app = harness.state_mut();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    assert_eq!(app.document.current_rule_program(), Some(&source));
    let snapshot = app.document.current();
    assert_eq!(snapshot.underlays().count(), 0);
    assert_eq!(snapshot.annotations().len(), 1);
    assert_eq!(snapshot.annotations()[0].text().as_deref(), Some("80"));
    app.dispatch_command(AppCommand::ViewProjection);
    assert_eq!(app.projection_mode(), ProjectionMode::Parallel);
    assert_eq!(app.undo_step_count(), undo + 1);
}

#[test]
fn shelf_edge_behind_a_panel_is_not_a_click_snap_or_dimension_target() {
    let mut app = KetchupApp::new();
    app.apply_program_source(
        program("box('panel', (240, 18, 220), at=(0, 160, 0))\nbox('shelf', (120, 80, 18), at=(40, 30, 70))"),
        true,
    )
    .unwrap();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let mut harness = shell_of(app);
    let app = harness.state_mut();
    app.camera.projection_mode = ProjectionMode::Perspective;
    app.camera.yaw = 0.0;
    app.camera.pitch = 1.35;
    app.refresh_camera_distance();
    harness.step();
    harness.state().wait_for_scene_snaps();
    let edge = Vec3::new(72.0, 30.0, 88.0);
    let screen = point(&mut harness, edge);
    let app = harness.state();
    let rect = app.camera.viewport_rect.unwrap();
    let face = app
        .pick_result_at_screen(screen, rect, 8.0)
        .unwrap()
        .primary;
    assert!((face.position_mm.y - 178.0).abs() < 0.001, "{face:?}");
    let hover = app.painted_hover_target().cloned();
    let snap = app.hover.snap.clone().unwrap();
    click(&mut harness, edge);
    let selected = harness.state().selection.primary.clone();
    harness
        .state_mut()
        .dispatch_command(AppCommand::DimensionIntoUnderlay);
    settle(&mut harness);
    assert_eq!(point(&mut harness, edge), screen);
    click(&mut harness, edge);
    let dimension = harness.state().gesture.underlay_dimension.first().copied();
    assert_eq!(snap.kind, SnapKind::Face);
    assert_eq!(hover.as_ref(), Some(&face.reference));
    assert_eq!(selected.as_ref(), Some(&face.reference));
    assert_eq!(snap.reference, face.reference);
    assert!(snap.position_mm.distance(face.position_mm) < 0.001);
    assert!(dimension.unwrap().distance(face.position_mm) < 0.001);

    let app = harness.state_mut();
    app.dispatch_command(AppCommand::Select);
    app.clear_selection();
    app.camera.yaw = std::f32::consts::PI;
    settle(&mut harness);
    let rotated = point(&mut harness, edge);
    let app = harness.state();
    assert_eq!(app.hovered_overlap_choice().unwrap().0, 0);
    assert_eq!(
        app.painted_hover_target(),
        app.exact_pick_at_screen(rotated, rect).as_ref()
    );
    let exposed = app.hover.snap.clone().unwrap();
    assert_eq!(exposed.kind, SnapKind::Edge);
    assert!((exposed.position_mm.y - edge.y).abs() < 0.001);
    assert!((exposed.position_mm.z - edge.z).abs() < 0.001);
    assert_ne!(
        exposed.reference.instance_path,
        face.reference.instance_path
    );
    assert_eq!(
        app.painted_hover_target().unwrap().instance_path,
        exposed.reference.instance_path
    );
    click(&mut harness, edge);
    assert_eq!(
        harness.state().selection.primary.as_ref(),
        Some(&exposed.reference)
    );
    harness
        .state_mut()
        .dispatch_command(AppCommand::DimensionIntoUnderlay);
    settle(&mut harness);
    click(&mut harness, edge);
    let app = harness.state_mut();
    assert!(app.gesture.underlay_dimension[0].distance(exposed.position_mm) < 0.001);

    app.dispatch_command(AppCommand::Select);
    let rect = app.camera.viewport_rect.unwrap();
    let mut window = Rect::NOTHING;
    for corner in box_corners(120.0, 80.0, 18.0) {
        window.extend_with(app.project(corner + Vec3::new(40.0, 30.0, 70.0), rect));
    }
    let window = window.expand(2.0);
    app.complete_selection_window(
        SelectionWindowDrag {
            start: window.left_top(),
            cursor: window.right_bottom(),
            additive: false,
        },
        rect,
    );
    assert_eq!(
        app.selected_instance_paths(),
        BTreeSet::from([exposed.reference.instance_path])
    );
}

#[test]
fn three_clicks_on_a_programs_part_dimension_it_and_keep_the_program() {
    let mut app = KetchupApp::new();
    let mut source =
        program("w = param('width', 250)\nbox('carcass', (w, 300, 20), material='oak')");
    source.overrides.insert("width".into(), 300.0);
    app.apply_program_source(source.clone(), true).unwrap();
    // The clicks snap to the part's corners, which come from its exact solid.
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let mut harness = shell_of(app);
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
    assert!(app.dimensions_the_model());
    assert_eq!(
        app.document.current().underlays().count(),
        0,
        "no drawing made"
    );
    assert!(app.document.current_rule_program().is_some());
    let undo = app.undo_step_count();

    click(&mut harness, Vec3::new(0.0, 0.0, 20.0));
    settle(&mut harness);
    click(&mut harness, Vec3::new(300.0, 0.0, 20.0));
    settle(&mut harness);
    // The preview follows the pointer before the third click.
    point(&mut harness, Vec3::new(150.0, -80.0, 20.0));
    assert_eq!(harness.state().undo_step_count(), undo, "two points only");
    click(&mut harness, Vec3::new(150.0, -80.0, 20.0));
    settle(&mut harness);

    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    assert!(app.digest.contains("300"), "{}", app.digest);
    assert_eq!(app.document.current_rule_program(), Some(&source));
    app.program_evaluations.get_blocking(&source).unwrap();
    assert_eq!(app.material_takeoff().unwrap().counted_parts, 1);
    let snapshot = app.document.current();
    assert_eq!(snapshot.underlays().count(), 0);
    let [dimension] = snapshot.annotations() else {
        panic!("{:?}", snapshot.annotations());
    };
    let dimension = dimension.clone();
    let AnnotationMark::Dimension {
        from_mm,
        to_mm,
        offset_mm,
        ..
    } = dimension.mark
    else {
        panic!("{dimension:?}");
    };
    let length = (0..3)
        .map(|axis| (to_mm[axis] - from_mm[axis]).powi(2))
        .sum::<f64>()
        .sqrt();
    assert!((length - 300.0).abs() < 1e-6, "{dimension:?}");
    // Its line below the part, where the third click went.
    assert!((offset_mm.abs() - 80.0).abs() < 3.0, "{dimension:?}");
    assert!(
        app.gesture.underlay_dimension.is_empty(),
        "ready for the next"
    );

    // The program applied again with other sizes keeps the dimension by hand.
    source.overrides.insert("width".into(), 400.0);
    harness
        .state_mut()
        .apply_program_source(source.clone(), false)
        .unwrap();
    let app = harness.state();
    assert_eq!(app.document.current_rule_program(), Some(&source));
    app.program_evaluations.get_blocking(&source).unwrap();
    assert_eq!(app.material_takeoff().unwrap().counted_parts, 1);
    assert_eq!(app.document.current().annotations(), [dimension]);

    // Undo the apply, then the dimension's own single step.
    harness.state_mut().undo();
    harness.state_mut().undo();
    settle(&mut harness);
    assert!(harness.state().document.current().annotations().is_empty());
}
