//! A drawn shape that cannot be finished says why, changes nothing and stays open, so
//! that another point finishes it (R1223og-DR-9).

use crate::harness::Shell;
use crate::solids_by_hand::{at, v};
use eframe::egui::Key;
use ketchup_app::AppCommand;

/// Where the tests draw, on the ground beside the default box.
const BESIDE: [f64; 2] = [-40.0, -50.0];

fn click(shell: &mut Shell, [x, y]: [f64; 2]) {
    let position = at(shell, v(BESIDE[0] + x, BESIDE[1] + y, 0.0));
    shell.click_at(position);
}

fn drawing_with(tool: AppCommand) -> Shell {
    let mut shell = Shell::new();
    for view in [
        AppCommand::ViewTop,
        AppCommand::ZoomOut,
        AppCommand::ZoomOut,
    ] {
        shell.click_menu_command("menu-view", view);
        shell.close_menu("menu-view");
    }
    shell.click_menu_command("menu-draw", tool);
    shell
}

/// Clicks `last` of the shape begun and expects nothing changed but the message, which
/// is `text`.
#[track_caller]
fn refused(shell: &mut Shell, last: [f64; 2], text: &str) {
    let state = |shell: &Shell| {
        let app = shell.app();
        (app.canonical_digest(), app.undo_step_count())
    };
    let before = state(shell);
    click(shell, last);
    assert_eq!(state(shell), before);
    assert_eq!(shell.app().action_digest(), shell.catalog().text(text));
}

/// The box around the ends of the pieces of the newest outline, seen from above.
fn newest_bounds(shell: &Shell) -> [f64; 4] {
    let (transform, segments) = shell.app().latest_profile().unwrap();
    let ends = segments.iter().flat_map(|s| [s.start_mm(), s.end_mm()]);
    ends.map(|[x, y]| transform.transform_point([x, y, 0.0]))
        .map(|[x, y, _]| [x - BESIDE[0], y - BESIDE[1]])
        .fold(
            [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ],
            |b, p| {
                [
                    b[0].min(p[0]),
                    b[1].min(p[1]),
                    b[2].max(p[0]),
                    b[3].max(p[1]),
                ]
            },
        )
}

#[track_caller]
fn assert_bounds(shell: &Shell, expected: [f64; 4]) {
    for (actual, expected) in newest_bounds(shell).into_iter().zip(expected) {
        assert!(
            (actual - expected).abs() < 1e-3,
            "{actual} instead of {expected}"
        );
    }
}

#[test]
fn a_crossing_line_loop_says_it_crosses_and_is_drawn_again_without() {
    let mut shell = drawing_with(AppCommand::Line);
    for point in [[-20.0, -20.0], [20.0, 20.0], [20.0, -20.0], [-20.0, 20.0]] {
        click(&mut shell, point);
    }
    refused(&mut shell, [-20.0, -20.0], "digest-shape-crosses");
    // As it says: Esc, then the outline without the crossing.
    shell.press_key(Key::Escape);
    click(&mut shell, [-20.0, -20.0]);
    click(&mut shell, [20.0, 20.0]);
    click(&mut shell, [20.0, -20.0]);
    click(&mut shell, [-20.0, -20.0]);
    assert_bounds(&shell, [-20.0, -20.0, 20.0, 20.0]);
    assert_eq!(shell.app().latest_profile().unwrap().1.len(), 3);
}

#[test]
fn a_loop_on_one_straight_line_says_it_has_no_area() {
    let mut shell = drawing_with(AppCommand::Line);
    for point in [[-20.0, 0.0], [0.0, 0.0], [20.0, 0.0]] {
        click(&mut shell, point);
    }
    refused(&mut shell, [-20.0, 0.0], "digest-shape-no-area");
    click(&mut shell, [0.0, 20.0]);
    click(&mut shell, [-20.0, 0.0]);
    assert_bounds(&shell, [-20.0, 0.0, 20.0, 20.0]);
    assert_eq!(shell.app().latest_profile().unwrap().1.len(), 4);
}

#[test]
fn a_loop_closed_after_one_line_says_how_many_points_it_needs() {
    let mut shell = drawing_with(AppCommand::Line);
    click(&mut shell, [-20.0, 0.0]);
    click(&mut shell, [20.0, 0.0]);
    let before = shell.app().undo_step_count();
    click(&mut shell, [-20.0, 0.0]);
    assert_eq!(shell.app().undo_step_count(), before);
    assert!(
        shell.app().action_digest().contains('3'),
        "{}",
        shell.app().action_digest()
    );
    click(&mut shell, [0.0, 20.0]);
    click(&mut shell, [-20.0, 0.0]);
    assert_bounds(&shell, [-20.0, 0.0, 20.0, 20.0]);
}

#[test]
fn a_rectangle_without_width_says_it_has_no_area() {
    let mut shell = drawing_with(AppCommand::Rectangle);
    click(&mut shell, [0.0, -20.0]);
    refused(&mut shell, [0.0, 20.0], "digest-shape-no-area");
    click(&mut shell, [30.0, 20.0]);
    assert_bounds(&shell, [0.0, -20.0, 30.0, 20.0]);
}

#[test]
fn a_circle_clicked_on_its_centre_says_it_is_too_small() {
    let mut shell = drawing_with(AppCommand::Circle);
    click(&mut shell, [0.0, 0.0]);
    refused(&mut shell, [0.0, 0.0], "digest-shape-too-small");
    click(&mut shell, [25.0, 0.0]);
    assert_bounds(&shell, [-25.0, 0.0, 25.0, 0.0]);
}

#[test]
fn a_flat_arc_ellipse_and_spline_say_they_have_no_area() {
    for (tool, points, good) in [
        (
            AppCommand::Arc,
            &[[-20.0, 0.0], [20.0, 0.0]][..],
            [0.0, 10.0],
        ),
        (
            AppCommand::Ellipse,
            &[[0.0, 0.0], [20.0, 0.0]][..],
            [0.0, 10.0],
        ),
    ] {
        let mut shell = drawing_with(tool);
        for &point in points {
            click(&mut shell, point);
        }
        refused(&mut shell, [10.0, 0.0], "digest-shape-no-area");
        click(&mut shell, good);
        assert!(shell.app().latest_profile().is_some(), "{tool:?}");
    }
    let mut shell = drawing_with(AppCommand::Spline);
    for x in [-30.0, -10.0, 10.0, 30.0] {
        click(&mut shell, [x, 0.0]);
    }
    refused(&mut shell, [-30.0, 0.0], "digest-shape-no-area");
    click(&mut shell, [0.0, 30.0]);
    click(&mut shell, [-30.0, 0.0]);
    assert!(shell.app().latest_profile().is_some());
}
