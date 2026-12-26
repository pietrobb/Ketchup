//! The Dimension tool on a program's model in a headless window (CENTAURY 16438): three
//! clicks put a dimension of the document between two corners of a part, one Undo step,
//! with no drawing made for it, and the program keeps driving the model.
use super::underlay_transform_tests::{click, point, shell_of};
use crate::*;
use egui_kittest::Harness;
use ketchup_model::annotation::AnnotationMark;
use ketchup_model::document::RuleProgramSource;
use ketchup_model::underlay::view::ViewPlane;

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
            pressed: None,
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
    // It is kept as it was drawn and shown as long as the part is now (R1223og-SN-2).
    assert_eq!(app.document.current().annotations(), [dimension]);
    crate::drawn_shape::tests::evaluate_exact(harness.state_mut());
    let shown = harness.state().shown_annotations();
    let [dimension] = &shown.iter().collect::<Vec<_>>()[..] else {
        panic!("{shown:?}");
    };
    assert_eq!(dimension.text().as_deref(), Some("400"));

    // Undo the apply, then the dimension's own single step.
    harness.state_mut().undo();
    harness.state_mut().undo();
    settle(&mut harness);
    assert!(harness.state().document.current().annotations().is_empty());
}

/// SN-5: a drawing in the document made the dimension of a part one of the drawing, flat on
/// it: 344 instead of 300. What the first point is clicked on decides.
#[test]
fn beside_a_drawing_a_part_is_dimensioned_as_a_part_and_the_drawing_as_a_drawing() {
    const OUTLINE: &str = concat!(
        "0\nLWPOLYLINE\n8\nwalls\n90\n4\n70\n1\n",
        "10\n200\n20\n160\n10\n290\n20\n160\n10\n290\n20\n280\n10\n200\n20\n280\n",
        // One that starts at the foot of the part.
        "0\nLINE\n8\nwalls\n10\n100\n20\n0\n11\n100\n21\n-30\n",
    );
    for (points, line, value) in [
        (
            [v(0.0, 0.0, 20.0), v(100.0, 0.0, 20.0)],
            v(50.0, -40.0, 20.0),
            "100",
        ),
        (
            [v(100.0, 0.0, 0.0), v(100.0, 0.0, 20.0)],
            v(70.0, 0.0, 0.0),
            "20",
        ),
    ] {
        let mut app = super::underlay_snapping_tests::imported_with(OUTLINE);
        crate::drawn_shape::tests::evaluate_exact(&mut app);
        let mut harness = shell_of(app);
        harness.state_mut().dispatch_command(AppCommand::ViewIso);
        settle(&mut harness);
        let edits = |app: &KetchupApp| {
            let snapshot = app.document.current();
            let drawing = snapshot.underlays().next().unwrap();
            drawing.edits.added.len()
        };
        let before = edits(harness.state());
        harness
            .state_mut()
            .dispatch_command(AppCommand::DimensionIntoUnderlay);
        for point in points.into_iter().chain([line]) {
            click(&mut harness, point);
            settle(&mut harness);
        }
        let app = harness.state();
        let snapshot = app.document.current();
        let [dimension] = snapshot.annotations() else {
            panic!("{value}: {:?} {}", snapshot.annotations(), app.digest);
        };
        assert_eq!(dimension.text().as_deref(), Some(value));
        assert_eq!(edits(app), before, "nothing drawn into the drawing");

        // The tool goes on with the drawing when that is clicked.
        for point in [
            v(200.0, 160.0, 0.0),
            v(290.0, 160.0, 0.0),
            v(245.0, 130.0, 0.0),
        ] {
            click(&mut harness, point);
            settle(&mut harness);
        }
        let app = harness.state();
        assert_eq!(edits(app), before + 1, "{}", app.digest);
        assert_eq!(app.document.current().annotations().len(), 1);
    }
}

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

/// A part standing on its plan hides the lines behind it: on its face the dimension is the
/// part's. The drawing the tool began to draw into is left again, so that the next shape
/// does not land in it.
#[test]
fn a_line_of_the_plan_behind_a_part_does_not_take_its_dimension() {
    const BEHIND: &str = "0\nLINE\n8\nwalls\n10\n0\n20\n70\n11\n60\n21\n70\n0\nLINE\n8\nwalls\n10\n30\n20\n0\n11\n30\n21\n60\n";
    let mut app = super::underlay_snapping_tests::imported_with(BEHIND);
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let mut harness = shell_of(app);
    harness.state_mut().dispatch_command(AppCommand::ViewIso);
    settle(&mut harness);
    harness
        .state_mut()
        .dispatch_command(AppCommand::DimensionIntoUnderlay);
    settle(&mut harness);
    assert!(harness.state().gesture.underlay_draw.is_some());
    // Where the pointer is over the top of the part and a line of the plan right behind.
    let rect = harness.state().camera.viewport_rect.unwrap();
    let app = harness.state();
    let hidden = (4..56)
        .map(|y| app.project(v(30.0, f64::from(y), 0.0), rect))
        .find(|at| {
            app.surface_point_at_screen(*at, rect)
                .is_some_and(|hit| (hit.z - 20.0).abs() < 1e-6)
                && app.scene_snaps_near(*at, rect, 12.0).is_empty()
        })
        .expect("a line hidden behind the top");
    let on_top = app.surface_point_at_screen(hidden, rect).unwrap();
    for pos in [hidden, hidden] {
        harness
            .input_mut()
            .events
            .push(egui::Event::PointerMoved(pos));
        settle(&mut harness);
        assert_eq!(harness.state().marked_point(), None);
        click(&mut harness, on_top);
        settle(&mut harness);
    }
    let app = harness.state();
    assert!(app.gesture.dimensions_model);
    for point in &app.gesture.underlay_dimension {
        assert!((point.z - 20.0).abs() < 1e-6, "{point:?}");
    }
    assert!(app.gesture.underlay_draw.is_none());

    // The third click does not go to the hidden line either.
    harness
        .state_mut()
        .dispatch_command(AppCommand::DimensionIntoUnderlay);
    settle(&mut harness);
    for corner in [v(0.0, 0.0, 20.0), v(100.0, 0.0, 20.0)] {
        click(&mut harness, corner);
        settle(&mut harness);
    }
    harness
        .input_mut()
        .events
        .push(egui::Event::PointerMoved(hidden));
    settle(&mut harness);
    let line = harness
        .state()
        .dimension_line_point_at_screen(hidden, rect)
        .unwrap();
    assert!((line.z - 20.0).abs() < 1e-6, "{line:?}");
}

/// With two drawings and none selected a part is dimensioned as a part, and the next
/// dimension goes into the drawing whose line is clicked.
#[test]
fn between_two_drawings_the_one_clicked_is_dimensioned() {
    const LINE: &str = "0\nLINE\n8\nwalls\n10\n200\n20\n160\n11\n290\n21\n160\n";
    const OTHER: &str = "0\nLINE\n8\nwalls\n10\n200\n20\n-90\n11\n270\n21\n-90\n";
    let app = super::underlay_snapping_tests::imported_with(LINE);
    let plan = app.document.current().underlays().next().unwrap().id;
    let mut app = super::underlay_snapping_tests::imported_beside(app, OTHER);
    let other = (app.document.current().underlays())
        .map(|drawing| drawing.id)
        .find(|id| *id != plan)
        .unwrap();
    app.selection.clear();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    assert_eq!(app.document.current().underlays().count(), 2);
    let mut harness = shell_of(app);
    harness.state_mut().dispatch_command(AppCommand::ViewIso);
    settle(&mut harness);
    let app = harness.state_mut();
    assert!(app.drawing_to_draw_into().is_none());
    assert!(app.command_enabled(AppCommand::DimensionIntoUnderlay));
    app.dispatch_command(AppCommand::DimensionIntoUnderlay);
    for points in [
        [v(0.0, 0.0, 20.0), v(100.0, 0.0, 20.0), v(50.0, -40.0, 20.0)],
        [
            v(200.0, 160.0, 0.0),
            v(290.0, 160.0, 0.0),
            v(245.0, 130.0, 0.0),
        ],
        [
            v(200.0, -90.0, 0.0),
            v(270.0, -90.0, 0.0),
            v(245.0, -120.0, 0.0),
        ],
    ] {
        for point in points {
            click(&mut harness, point);
            settle(&mut harness);
        }
    }
    let snapshot = harness.state().document.current();
    assert_eq!(snapshot.annotations().len(), 1);
    let added = |id| snapshot.underlay(id).unwrap().edits.added.len();
    assert_eq!(
        (added(plan), added(other)),
        (1, 1),
        "{}",
        harness.state().digest
    );
}

/// With only an upright drawing the parts can still be dimensioned, and a click on nothing
/// says why it does not count instead of starting a dimension that never ends.
#[test]
fn beside_an_upright_drawing_a_part_is_dimensioned() {
    let mut app = super::underlay_snapping_tests::imported_with("");
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let id = app.document.current().underlays().next().unwrap().id;
    assert!(app.set_underlay_view(id, ViewPlane::Front));
    let mut harness = shell_of(app);
    harness.state_mut().dispatch_command(AppCommand::ViewIso);
    harness
        .state_mut()
        .dispatch_command(AppCommand::DimensionIntoUnderlay);
    settle(&mut harness);
    click(&mut harness, v(50.0, -60.0, 0.0));
    settle(&mut harness);
    let app = harness.state();
    assert_eq!(app.active_tool, ActiveTool::UnderlayDimension);
    assert!(app.gesture.underlay_dimension.is_empty());
    assert_eq!(
        app.digest,
        app.catalog.text("digest-underlay-draw-not-plan")
    );
    for point in [v(0.0, 0.0, 20.0), v(100.0, 0.0, 20.0), v(50.0, -40.0, 20.0)] {
        click(&mut harness, point);
        settle(&mut harness);
    }
    let app = harness.state();
    let snapshot = app.document.current();
    let [dimension] = snapshot.annotations() else {
        panic!("{:?} {}", snapshot.annotations(), app.digest);
    };
    assert_eq!(dimension.text().as_deref(), Some("100"));
}

/// SN-9: the mark showed a corner within 8 pixels and the click took one within 12.
#[test]
fn the_dimension_tool_marks_the_corner_it_takes() {
    let mut app = KetchupApp::new();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let mut harness = shell_of(app);
    harness
        .state_mut()
        .dispatch_command(AppCommand::DimensionIntoUnderlay);
    settle(&mut harness);
    let corner = v(100.0, 0.0, 20.0);
    let rect = harness.state().camera.viewport_rect.unwrap();
    for away in [4.0, 10.0] {
        let at = harness.state().project(corner, rect) + Vec2::new(away, 0.0);
        harness
            .input_mut()
            .events
            .push(egui::Event::PointerMoved(at));
        harness.step();
        settle(&mut harness);
        let app = harness.state();
        let taken = app.model_dimension_click(at, rect).unwrap().0;
        assert!(taken.distance(corner) < 1e-6, "{away}: {taken:?}");
        assert_eq!(app.marked_point(), Some(taken), "{away}");
    }
}

/// While a part is being evaluated what is under a click is not known: the third click is
/// not taken, the two points stay, and the same click works once the part is there.
#[test]
fn a_dimension_waits_for_the_part_it_is_drawn_on() {
    let mut app = KetchupApp::new();
    let source = program(
        "box('board', (300, 200, 20))\nhole('board', 'z+', world=(150, 100, 20), diameter=30, depth=20)",
    );
    app.apply_program_source(source, true).unwrap();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let mut harness = shell_of(app);
    harness
        .state_mut()
        .dispatch_command(AppCommand::DimensionIntoUnderlay);
    for corner in [v(0.0, 0.0, 20.0), v(300.0, 0.0, 20.0)] {
        click(&mut harness, corner);
        settle(&mut harness);
    }
    let app = harness.state_mut();
    let evaluated = (
        std::mem::take(&mut app.exact.results),
        std::mem::take(&mut app.exact.topology_results),
        std::mem::take(&mut app.exact.result_history),
        std::mem::take(&mut app.exact.topology_result_history),
        app.exact.source.take(),
    );
    let undo = app.undo_step_count();
    let line = app.gesture.underlay_dimension.clone();
    assert!(app.awaits_bodies(&app.document.current()));
    assert!(!app.draw_model_dimension(v(150.0, -80.0, 20.0)));
    assert_eq!(app.undo_step_count(), undo);
    assert_eq!(app.digest, app.catalog.text("digest-model-dimension-wait"));
    assert_eq!(app.gesture.underlay_dimension, line);

    (
        app.exact.results,
        app.exact.topology_results,
        app.exact.result_history,
        app.exact.topology_result_history,
        app.exact.source,
    ) = evaluated;
    assert!(app.draw_model_dimension(v(150.0, -80.0, 20.0)));
    assert_eq!(app.undo_step_count(), undo + 1);
    let snapshot = app.document.current();
    let AnnotationMark::Dimension { anchors, .. } = &snapshot.annotations()[0].mark else {
        panic!("{:?}", snapshot.annotations());
    };
    assert_eq!(anchors.as_ref().unwrap().ends().count(), 2);
}

/// A click in a face or on its edge follows the part, on a flat face and on a round one.
#[test]
fn a_click_anywhere_on_a_part_is_a_point_to_follow() {
    use ketchup_model::annotation::anchor::Place;
    let mut app = KetchupApp::new();
    let source = program(
        "x, y = 98.4807753012208, 17.364817766693033\n\
         extrude('disc', profile=[('a', (x, y), (-x, -y), {'center': (0, 0)}), \
         ('b', (-x, -y), (x, y), {'center': (0, 0)})], distance=80)",
    );
    app.apply_program_source(source, true).unwrap();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let mut harness = shell_of(app);
    harness.state_mut().dispatch_command(AppCommand::ViewIso);
    settle(&mut harness);
    let mut seen = Vec::new();
    for (near, kind) in [
        (v(20.0, -31.0, 80.0), "face"),
        (v(3.0, -99.9, 37.0), "side"),
        (v(70.7, -70.7, 80.0), "rim"),
        (v(-1.7, -99.98, 80.0), "rim"),
    ] {
        harness
            .state_mut()
            .dispatch_command(AppCommand::DimensionIntoUnderlay);
        for point in [near, v(-30.0, -20.0, 80.0)] {
            click(&mut harness, point);
            settle(&mut harness);
        }
        let app = harness.state_mut();
        assert!(
            app.draw_model_dimension(v(150.0, -80.0, 20.0)),
            "{}",
            app.digest
        );
        let snapshot = app.document.current();
        let AnnotationMark::Dimension {
            anchors, from_mm, ..
        } = &snapshot.annotations().last().unwrap().mark
        else {
            panic!("{:?}", snapshot.annotations());
        };
        let anchors = anchors.as_ref().unwrap();
        assert_eq!(anchors.ends().count(), 2, "{kind}: {}", app.digest);
        let place = anchors.from.as_ref().unwrap().place;
        assert_eq!(
            matches!(place, Place::Rim(_)),
            kind == "rim",
            "{kind} {place:?}"
        );
        if kind == "rim" {
            assert!(
                (from_mm[0].hypot(from_mm[1]) - 100.0).abs() < 1e-9,
                "{from_mm:?}"
            );
        }
        seen.push(place);
    }
    assert_eq!(seen[..2], [Place::Surface; 2]);
}
