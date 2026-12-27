//! Ortho in a headless window (Peťo 2026-12-08, bod 7): F8 and the ORTHO button of the
//! status bar turn it over; while it is on, a line drawn into the drawing, a grip dragged
//! and a move go only along an axis, the one the pointer went furthest.
use super::underlay_snapping_tests::imported_alone_with;
use super::underlay_transform_tests::{click, point, press, shell, shell_of};
use crate::*;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ketchup_model::underlay::drawn::{AddedObject, DrawnShape};

fn settle(harness: &mut Harness<'_, KetchupApp>) {
    for _ in 0..40 {
        harness.step();
    }
}

#[test]
fn f8_and_the_ortho_button_turn_ortho_on_and_off() {
    let mut harness = shell();
    assert!(!harness.state().ortho());
    press(&mut harness, egui::Key::F8);
    let app = harness.state();
    assert!(app.ortho());
    assert_eq!(app.digest, app.catalog.text("digest-ortho-on"));

    // Not at its place: the button moves as the exact progress beside it changes.
    harness.get_by_label("ORTHO").click_accesskit();
    harness.step();
    harness.step();
    let app = harness.state();
    assert!(!app.ortho());
    assert_eq!(app.digest, app.catalog.text("digest-ortho-off"));
}

/// The line drawn into the drawing from the start of the wall toward a point up and to
/// the right goes along the wall, as the pointer went further across than up.
#[test]
fn with_ortho_a_line_drawn_into_the_drawing_goes_along_an_axis() {
    let mut harness = shell();
    harness.state_mut().set_ortho(true);
    click(&mut harness, Vec3::new(100.0, 120.0, 0.0));
    harness
        .state_mut()
        .dispatch_command(AppCommand::DrawIntoUnderlay);
    assert_eq!(harness.state().active_tool, ActiveTool::Line);
    click(&mut harness, Vec3::new(40.0, 20.0, 0.0));
    click(&mut harness, Vec3::new(200.0, 80.0, 0.0));
    press(&mut harness, egui::Key::Escape);

    let snapshot = harness.state().document.current();
    let drawn = snapshot
        .underlays()
        .next()
        .unwrap()
        .edits
        .added
        .iter()
        .find_map(|added| match added {
            AddedObject::Drawn {
                shape: DrawnShape::Polyline { points_mm, .. },
                ..
            } => Some(points_mm.clone()),
            _ => None,
        })
        .expect("a line was drawn");
    assert_eq!(drawn.len(), 2, "{drawn:?}");
    let [start, end] = [drawn[0], drawn[1]];
    assert!((start[0] - 40.0).abs() < 1e-6 && (start[1] - 20.0).abs() < 1e-6);
    assert!((end[1] - 20.0).abs() < 1e-6, "along the wall: {end:?}");
    assert!((end[0] - 200.0).abs() < 5.0, "{end:?}");
}

/// The end of the wall dragged to the top of the axis across it goes straight up, exactly
/// as far as that end (R1223og-UL-6).
#[test]
fn with_ortho_a_grip_goes_along_an_axis() {
    let mut harness = shell_of(imported_alone_with(""));
    harness.state_mut().set_ortho(true);
    click(&mut harness, Vec3::new(140.0, 20.0, 0.0));
    settle(&mut harness);
    let undo = harness.state().undo_step_count();

    let start = point(&mut harness, Vec3::new(40.0, 20.0, 0.0));
    let end = harness
        .state()
        .viewport_position(Vec3::new(60.0, 150.0, 0.0))
        .unwrap()
        + Vec2::new(3.0, 2.0);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    harness.input_mut().events.push(button(start, true));
    harness.step();
    for step in 1..=4 {
        let at = start + (end - start) * (step as f32 / 4.0);
        harness
            .input_mut()
            .events
            .push(egui::Event::PointerMoved(at));
        harness.step();
    }
    // It is shown going where it is let go, not where the pointer is.
    let app = harness.state();
    let drag = app
        .gesture
        .drag
        .get::<super::underlay_grips::UnderlayGripDrag>();
    let shown = app.underlay_grip_goes_to(drag.unwrap(), app.camera.viewport_rect.unwrap());
    let top = (app.viewport_position(Vec3::new(40.0, 150.0, 0.0))).unwrap();
    assert!(shown.distance(top) < 0.5, "{shown:?} is not {top:?}");
    harness.input_mut().events.push(button(end, false));
    harness.step();
    settle(&mut harness);

    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    let (_, _, grips) = app.underlay_grips().expect("the line stays picked");
    let ends = grips
        .iter()
        .filter_map(|grip| match grip {
            super::underlay_grips::UnderlayGrip::End(at) => Some(*at),
            _ => None,
        })
        .collect::<Vec<_>>();
    let moved = ends
        .iter()
        .find(|at| (at[0] - 240.0).abs() > 1e-6)
        .expect("the moved end");
    assert!((moved[0] - 40.0).abs() < 1e-6, "straight up: {ends:?}");
    assert!((moved[1] - 150.0).abs() < 1e-6, "{ends:?}");
}

/// A drawing moved toward a point far across and a little up moves only across.
#[test]
fn with_ortho_a_move_goes_along_an_axis() {
    let mut harness = shell();
    let app = harness.state_mut();
    app.set_ortho(true);
    let id = app.document.current().underlays().next().unwrap().id;
    let rect = app.camera.viewport_rect.unwrap();
    let start_screen = app.viewport_position(Vec3::new(100.0, 60.0, 0.0)).unwrap();
    let end_screen = app.viewport_position(Vec3::new(250.0, 90.0, 0.0)).unwrap();
    app.select_whole_underlay(id);
    app.dispatch_command(AppCommand::Move);
    app.hover.snap = None;
    assert!(
        app.begin_move_drag_at(start_screen, rect, false),
        "{}",
        app.digest
    );
    let mut drag = app.move_session().unwrap().0.clone();
    app.advance_move(&mut drag, end_screen, rect);
    let delta = drag.delta_mm;
    assert!(delta.y == 0.0 && delta.z == 0.0, "{delta:?}");
    assert!((delta.x - 150.0).abs() < 1.0, "{delta:?}");

    // Off, the same pointer moves it up as well.
    app.set_ortho(false);
    app.advance_move(&mut drag, end_screen, rect);
    assert!(drag.delta_mm.y > 20.0, "{:?}", drag.delta_mm);
}

/// R1223og-MV-5: Shift keeps the drawing on one axis of its own plane also when the pointer
/// snaps to a corner high above it, as Ortho does; the way up would be refused.
#[test]
fn a_drawing_moved_with_shift_toward_a_high_corner_stays_in_its_plane() {
    for (ortho, shift) in [(false, true), (true, false)] {
        let mut harness = shell();
        let app = harness.state_mut();
        app.set_ortho(ortho);
        let id = app.document.current().underlays().next().unwrap().id;
        let height = |app: &KetchupApp| {
            let snapshot = app.document.current();
            snapshot.underlay(id).unwrap().plan_height()
        };
        let before = height(app);
        let rect = app.camera.viewport_rect.unwrap();
        let start = Vec3::new(100.0, 60.0, 0.0);
        let start_screen = app.viewport_position(start).unwrap();
        app.select_whole_underlay(id);
        app.dispatch_command(AppCommand::Move);
        app.hover.snap = None;
        assert!(
            app.begin_move_drag_at(start_screen, rect, false),
            "{}",
            app.digest
        );
        let mut drag = app.move_session().unwrap().0.clone();
        app.hover.snap = Some(SnapResult {
            kind: SnapKind::Endpoint,
            reference: SelectionId {
                definition_id: DefinitionId(1),
                instance_path: InstancePath::root(OccurrenceId(1)),
                element: ElementId::Endpoint(0),
            },
            position_mm: Vec3::new(150.0, 70.0, 500.0),
            distance_mm: 0.0,
        });
        if shift {
            app.gesture
                .directions
                .go_straight_from(drag.pointer_start_world);
        }
        app.advance_move(&mut drag, start_screen, rect);
        assert!(
            length(drag.delta_mm - Vec3::new(50.0, 0.0, 0.0)) < 1e-3,
            "ortho {ortho}: {:?}",
            drag.delta_mm
        );
        assert!(app.commit_move_drag(&drag), "ortho {ortho}: {}", app.digest);
        assert_eq!(height(app), before, "ortho {ortho}");
    }
}

/// Near the blue axis a part goes up; a drawing stays in its plane, and near an axis of that
/// plane it goes along it.
#[test]
fn a_drawing_moved_near_an_axis_never_leaves_its_plane() {
    for (way, along) in [
        (Vec3::Z * 120.0, None),
        (Vec3::Y * 120.0, Some(Vec3::Y)),
        (Vec3::X * 120.0, Some(Vec3::X)),
    ] {
        let mut harness = shell();
        let app = harness.state_mut();
        let id = app.document.current().underlays().next().unwrap().id;
        let rect = app.camera.viewport_rect.unwrap();
        let start = Vec3::new(100.0, 60.0, 0.0);
        let start_screen = app.viewport_position(start).unwrap();
        app.select_whole_underlay(id);
        app.dispatch_command(AppCommand::ViewIso);
        app.dispatch_command(AppCommand::Move);
        app.hover.snap = None;
        assert!(app.begin_move_drag_at(start_screen, rect, false));
        let mut drag = app.move_session().unwrap().0.clone();
        let start = drag.pointer_start_world;
        let end = app.viewport_position(start + way).unwrap() + Vec2::new(3.0, 2.0);
        app.update_viewport_inference(Some(end), rect);
        app.advance_move(&mut drag, end, rect);
        let delta = drag.delta_mm;
        assert_eq!(delta.z, 0.0, "{way:?}: {delta:?}");
        assert!(length(delta) > 20.0, "{way:?}: {delta:?}");
        if let Some(axis) = along {
            assert_eq!(delta - axis * dot(delta, axis), Vec3::ZERO, "{way:?}");
        }
    }
}
