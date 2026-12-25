//! Automatic directions: near an axis through its start a line, a move or a measurement runs
//! exactly along it, without a key (R1223og-SN-G1, MV-G4).
use crate::harness;
use crate::snap_points_ui::{assert_near, line_ends, scene};
use crate::solids_by_hand::{click, point_at, v};

use eframe::egui::{Color32, Key, Shape};
use harness::Shell;

/// The red of what runs along X.
const RED: Color32 = Color32::from_rgb(230, 80, 80);

/// The colours of the straight lines painted between the points `from` and `to`.
fn painted(shell: &Shell, ends: [ketchup_interaction::Vec3; 2]) -> Vec<Color32> {
    let ends = ends.map(|end| shell.app().viewport_position(end).unwrap());
    (shell.output_shapes().iter())
        .filter_map(|clipped| match &clipped.shape {
            Shape::LineSegment { points, stroke }
                if points[0].distance(ends[0]) < 0.5 && points[1].distance(ends[1]) < 0.5 =>
            {
                Some(stroke.color)
            }
            _ => None,
        })
        .collect()
}

/// The colour says what the line runs along, whatever put its end there: here a corner.
#[test]
fn a_line_to_a_corner_along_x_is_red_and_names_the_axis() {
    let (mut shell, _) = scene(&[]);
    let ends = [v(0.0, 0.0, 40.0), v(100.0, 0.0, 40.0)];
    shell.press_key(Key::L);
    click(&mut shell, ends[0]);
    point_at(&mut shell, ends[1]);
    assert!(painted(&shell, ends).contains(&RED));
    let name = shell.catalog().text("axis-name-x");
    assert!(shell.paints_text(&format!("{name} · 100 mm")));
    point_at(&mut shell, v(100.0, 60.0, 40.0));
    let across = [ends[0], v(100.0, 60.0, 40.0)];
    assert!(!painted(&shell, across).is_empty());
    assert!(!painted(&shell, across).contains(&RED));
    click(&mut shell, ends[1]);
    let [from, to] = line_ends(&shell);
    assert_near(from, ends[0], "start");
    assert_near(to, ends[1], "end");
}
