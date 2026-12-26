//! A chosen drawing tool takes the next click whatever ended the shape before it,
//! and Ctrl+Z takes back the points clicked before a step of the document
//! (R1223og-DR-1, R1223og-DR-13, R1223og-SN-7).

use crate::harness::{self, Shell};
use crate::solids_by_hand::{at, v};
use eframe::egui::Key;
use harness::{ctrl, translate_occurrence};
use ketchup_app::AppCommand;
use ketchup_interaction::Vec3;
use ketchup_model::document::FeatureKind;

/// A tool, the ground points its shape is clicked at, and the box around the ends of
/// the pieces of that shape.
type Shape = (AppCommand, &'static [[f64; 2]], [[f64; 2]; 2]);

const SHAPES: [Shape; 7] = [
    (
        AppCommand::Line,
        &[[10.0, -40.0], [60.0, -40.0]],
        [[10.0, -40.0], [60.0, -40.0]],
    ),
    (
        AppCommand::Rectangle,
        &[[10.0, -60.0], [60.0, -30.0]],
        [[10.0, -60.0], [60.0, -30.0]],
    ),
    (
        AppCommand::Circle,
        &[[80.0, -45.0], [95.0, -45.0]],
        [[65.0, -45.0], [95.0, -45.0]],
    ),
    (
        AppCommand::Arc,
        &[[10.0, -40.0], [60.0, -40.0], [35.0, -55.0]],
        [[10.0, -40.0], [60.0, -40.0]],
    ),
    (
        AppCommand::Polygon,
        &[[80.0, -45.0], [95.0, -45.0]],
        [[65.0, -57.990381], [95.0, -32.009619]],
    ),
    (
        AppCommand::Ellipse,
        &[[80.0, -45.0], [100.0, -45.0], [80.0, -35.0]],
        [[60.0, -55.0], [100.0, -35.0]],
    ),
    (
        AppCommand::Spline,
        &[
            [10.0, -40.0],
            [50.0, -40.0],
            [50.0, -60.0],
            [10.0, -60.0],
            [10.0, -40.0],
        ],
        [[10.0, -60.0], [50.0, -40.0]],
    ),
];

fn click(shell: &mut Shell, [x, y]: [f64; 2]) {
    let position = at(shell, v(x, y, 0.0));
    shell.click_at(position);
}

/// The ends of the pieces of the newest outline, in the model.
fn newest_ends(shell: &Shell) -> Vec<[f64; 3]> {
    let (transform, segments) = shell.app().latest_profile().unwrap();
    let ends = segments.iter().flat_map(|s| [s.start_mm(), s.end_mm()]);
    ends.map(|[x, y]| transform.transform_point([x, y, 0.0]))
        .collect()
}

/// Draws the whole shape with the tool as it is and checks what came of it.
#[track_caller]
fn draws(shell: &mut Shell, (tool, points, [low, high]): Shape, after: &str) {
    let what = format!("{tool:?} after {after}");
    let undo = shell.app().undo_step_count();
    for point in points {
        click(shell, *point);
    }
    assert_eq!(shell.app().undo_step_count(), undo + 1, "{what}");
    let ends = newest_ends(shell);
    for axis in 0..2 {
        let across = |pick: fn(f64, f64) -> f64| ends.iter().map(|p| p[axis]).reduce(pick).unwrap();
        assert!(
            (across(f64::min) - low[axis]).abs() < 1e-3
                && (across(f64::max) - high[axis]).abs() < 1e-3,
            "{what}: {ends:?}"
        );
    }
}

#[test]
fn a_drawing_tool_draws_again_after_esc_undo_and_redo() {
    for shape in SHAPES {
        let mut shell = Shell::new();
        // From above no axis runs behind the ground drawn on.
        for view in [
            AppCommand::ViewTop,
            AppCommand::ZoomOut,
            AppCommand::ZoomOut,
        ] {
            shell.click_menu_command("menu-view", view);
            shell.close_menu("menu-view");
        }
        shell.click_command(shape.0);
        for (key, modifiers, name) in [
            (Key::Escape, Default::default(), "Esc"),
            (Key::Z, ctrl(), "Ctrl+Z"),
            (Key::Y, ctrl(), "Ctrl+Y"),
        ] {
            let undo = shell.app().undo_step_count();
            click(&mut shell, shape.1[0]);
            shell.key(key, modifiers);
            assert_eq!(shell.app().undo_step_count(), undo, "{:?} {name}", shape.0);
            draws(&mut shell, shape, name);
            if shape.0 == AppCommand::Line {
                // The chain goes on from the end of the line.
                shell.press_key(Key::Escape);
            }
            // With nothing begun Ctrl+Z takes back the shape, and the tool stays.
            shell.key(Key::Z, ctrl());
            assert_eq!(shell.app().undo_step_count(), undo, "{:?} {name}", shape.0);
        }
    }
}

#[test]
fn a_line_follows_a_closed_outline_without_choosing_the_tool_again() {
    let mut shell = Shell::new();
    shell.click_command(AppCommand::Line);
    for point in [[15.0, -55.0], [50.0, -55.0], [50.0, -35.0], [15.0, -55.0]] {
        click(&mut shell, point);
    }
    let (_, outline) = shell.app().latest_profile().unwrap();
    assert_eq!(outline.len(), 3, "the outline is closed");
    draws(&mut shell, SHAPES[0], "a closed outline");
}

/// Esc drops a started shape first; with none it deselects at once, though a
/// drawing tool is chosen.
#[test]
fn esc_deselects_under_a_drawing_tool_with_no_shape_begun() {
    let mut shell = Shell::new();
    shell.click_at(shell.top_face_centre(1));
    shell.press_key(Key::R);
    shell.press_key(Key::Escape);
    assert!(shell.app().selected_reference().is_none());

    shell.press_key(Key::Space);
    shell.click_at(shell.top_face_centre(1));
    shell.press_key(Key::R);
    click(&mut shell, [10.0, -60.0]);
    shell.press_key(Key::Escape);
    assert!(shell.app().selected_reference().is_some(), "the shape went");
    shell.press_key(Key::Escape);
    assert!(shell.app().selected_reference().is_none());
}

fn open_lines(shell: &Shell) -> usize {
    let snapshot = shell.app().document_snapshot();
    let open = |kind: &FeatureKind| matches!(kind, FeatureKind::Profile { closed: false, .. });
    snapshot.features().filter(|f| open(f.kind())).count()
}

/// A spline keeps its points like a chain of lines but none of them is a step yet.
#[test]
fn ctrl_z_takes_back_a_line_of_a_chain_but_the_points_of_a_spline() {
    let points = [[10.0, -40.0], [50.0, -40.0], [50.0, -60.0], [20.0, -60.0]];
    let mut shell = Shell::new();
    shell.click_command(AppCommand::Line);
    for point in points {
        click(&mut shell, point);
    }
    let undo = shell.app().undo_step_count();
    assert_eq!(open_lines(&shell), 3);
    shell.key(Key::Z, ctrl());
    assert_eq!(open_lines(&shell), 2);
    assert_eq!(shell.app().undo_step_count(), undo - 1);

    shell.click_command(AppCommand::Spline);
    for point in &points[..3] {
        click(&mut shell, *point);
    }
    shell.key(Key::Z, ctrl());
    assert_eq!(open_lines(&shell), 2, "the lines stay");
    assert_eq!(shell.app().undo_step_count(), undo - 1);
    assert_eq!(
        shell.app().action_digest(),
        shell.catalog().text("digest-cancelled")
    );
}

fn part_x(shell: &Shell) -> f64 {
    let snapshot = shell.app().document_snapshot();
    let part = snapshot.occurrences().next().unwrap().id();
    let placed = snapshot.world_transform_for_occurrence(part).unwrap();
    placed.transform_point([0.0; 3])[0]
}

#[test]
fn ctrl_z_takes_back_the_points_measured_before_the_last_step() {
    for (tool, clicks) in [
        (AppCommand::Measure, 1),
        (AppCommand::DimensionIntoUnderlay, 1),
        (AppCommand::DimensionIntoUnderlay, 2),
    ] {
        let what = format!("{tool:?} {clicks}");
        let mut shell = Shell::new();
        translate_occurrence(shell.app_mut(), 1, [5.0, 0.0, 0.0]);
        shell.settle();
        let undo = shell.app().undo_step_count();
        if tool == AppCommand::Measure {
            shell.click_command(tool);
        } else {
            shell.click_menu_command("menu-tools", tool);
        }
        let corners = [v(5.0, 0.0, 20.0), v(105.0, 0.0, 20.0)];
        for corner in &corners[..clicks] {
            let position = at(&shell, *corner);
            shell.click_at(position);
        }
        shell.key(Key::Z, ctrl());
        assert_eq!(shell.app().undo_step_count(), undo, "{what}");
        assert_eq!(part_x(&shell), 5.0, "{what}: the part stays");
        if tool == AppCommand::Measure {
            // The point is gone: two more clicks measure between them.
            for corner in corners {
                let position = at(&shell, corner);
                shell.click_at(position);
            }
            let (from, to) = shell.app().measured_points().unwrap();
            let span: Vec3 = to - from;
            assert!((span.length() - 100.0).abs() < 1e-6, "{what}: {span:?}");
        }
        // A finished measurement is only a reading.
        shell.key(Key::Z, ctrl());
        assert_eq!(shell.app().undo_step_count(), undo - 1, "{what}");
        assert_eq!(part_x(&shell), 0.0, "{what}: the move is undone");
    }
}
