//! Automatic directions: near an axis through its start a line, a move or a measurement runs
//! exactly along it, without a key (R1223og-SN-G1, MV-G4).
use crate::harness;
use crate::snap_points_ui::{assert_near, line_ends, scene};
use crate::solids_by_hand::{at, click, empty, point_at, typed, v};

use eframe::egui::accesskit::Role;
use eframe::egui::{Color32, Key, Modifiers, Pos2, Shape, Vec2};
use harness::Shell;
use ketchup_interaction::Vec3;

/// The red of what runs along X.
const RED: Color32 = Color32::from_rgb(230, 80, 80);

/// The colours of the straight lines painted between the points `from` and `to`.
fn painted(shell: &Shell, ends: [Vec3; 2]) -> Vec<Color32> {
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

/// The place `pixels` beside the line on screen from `start` to `point`, at `point`.
fn beside(shell: &Shell, start: Vec3, point: Vec3, pixels: f32) -> Pos2 {
    let [from, to] = [start, point].map(|point| at(shell, point));
    to + (to - from).normalized().rot90() * pixels
}

fn aim(shell: &mut Shell, position: Pos2) {
    shell.move_pointer(position);
    shell.settle();
}

fn click_there(shell: &mut Shell, position: Pos2) {
    aim(shell, position);
    shell.click_at(position);
}

/// The line tool with a line begun at `start` over an empty floor.
fn line_from(start: Vec3) -> Shell {
    let mut shell = empty();
    shell.press_key(Key::L);
    click(&mut shell, start);
    shell
}

const START: Vec3 = Vec3 {
    x: 40.0,
    y: 50.0,
    z: 0.0,
};
const AXES: [Vec3; 3] = [Vec3::X, Vec3::Y, Vec3::Z];

fn off_axis(start: Vec3, end: Vec3, axis: Vec3) -> Vec3 {
    let way = end - start;
    way - axis * way.dot(axis)
}

#[test]
fn a_point_clicked_near_an_axis_lies_exactly_on_it() {
    for axis in AXES {
        for (pixels, exactly) in [(5.0, true), (-6.0, true), (20.0, false)] {
            let mut shell = line_from(START);
            let near = beside(&shell, START, START + axis * 80.0, pixels);
            click_there(&mut shell, near);
            let [[from, to]] = all_line_ends(&shell)[..] else {
                panic!("{axis:?} {pixels}: {}", shell.app().action_digest())
            };
            let off = off_axis(from, to, axis).length();
            assert_eq!(off < 1e-9, exactly, "{axis:?} {pixels}: {to:?}");
            assert!(
                !exactly || ((to - from).dot(axis) - 80.0).abs() < 8.0,
                "{to:?}"
            );
        }
    }
}

#[test]
fn a_typed_length_goes_along_the_axis_shown() {
    for axis in AXES {
        for side in [1.0, -1.0] {
            // Down from the floor there is nothing to see in a small window.
            let start = START + Vec3::Z * 60.0 * if axis == Vec3::Z { 1.0 } else { 0.0 };
            let mut shell = line_from(START);
            if axis == Vec3::Z {
                typed(&mut shell, "0;0;60");
            }
            let near = beside(&shell, start, start + axis * (55.0 * side), 5.0);
            aim(&mut shell, near);
            typed(&mut shell, "1250");
            let drawn = all_line_ends(&shell);
            let [from, to] = *drawn.last().expect("a line");
            assert_near(to, from + axis * (1250.0 * side), "typed");
        }
    }
}

/// The ends of every line drawn, in the order drawn.
fn all_line_ends(shell: &Shell) -> Vec<[Vec3; 2]> {
    crate::typed_values_ui::lines(shell)
}

fn shift(shell: &mut Shell, down: bool) {
    let modifiers = if down {
        harness::shift()
    } else {
        Modifiers::NONE
    };
    shell.set_modifiers(modifiers);
    shell.settle();
}

#[test]
fn shift_holds_the_way_shown() {
    let mut shell = line_from(START);
    let near = beside(&shell, START, START + Vec3::X * 60.0, 4.0);
    aim(&mut shell, near);
    shift(&mut shell, true);
    let aside = beside(&shell, START, START + Vec3::X * 90.0, 70.0);
    shell.click_at_with(aside, harness::shift());
    let [from, to] = line_ends(&shell);
    assert!(off_axis(from, to, Vec3::X).length() < 1e-9, "{to:?}");
    assert!(to.x > from.x + 20.0, "{to:?}");
}

#[test]
fn a_way_let_go_stays_until_the_pointer_moves() {
    for moves in [false, true] {
        let mut shell = line_from(START);
        let near = beside(&shell, START, START + Vec3::X * 60.0, 4.0);
        aim(&mut shell, near);
        shift(&mut shell, true);
        let aside = beside(&shell, START, START + Vec3::X * 90.0, 70.0);
        aim(&mut shell, aside);
        shift(&mut shell, false);
        if moves {
            aim(&mut shell, aside + Vec2::new(4.0, 3.0));
        }
        typed(&mut shell, "500");
        let [from, to] = line_ends(&shell);
        assert!(((to - from).length() - 500.0).abs() < 1e-6, "{to:?}");
        let off = off_axis(from, to, Vec3::X).length();
        assert_eq!(off < 1e-6, !moves, "{to:?}");
    }
}

#[test]
fn shift_with_no_way_shown_goes_along_the_nearest_axis() {
    let mut shell = line_from(START);
    let free = at(&shell, START + v(90.0, 40.0, 0.0));
    aim(&mut shell, free);
    shift(&mut shell, true);
    shell.click_at_with(free, harness::shift());
    let [from, to] = line_ends(&shell);
    assert!(off_axis(from, to, Vec3::X).length() < 1e-9, "{to:?}");
    assert!((to.x - from.x - 90.0).abs() < 1.0, "{to:?}");
}

/// On some keyboards the digits need Shift, as `*` does on most.
#[test]
fn shift_for_a_character_does_not_turn_the_line() {
    let mut shell = line_from(START);
    let way = v(90.0, 40.0, 0.0);
    point_at(&mut shell, START + way);
    shift(&mut shell, true);
    shell.type_text("2");
    shift(&mut shell, false);
    shift(&mut shell, true);
    shell.type_text("*");
    shift(&mut shell, false);
    shell.type_text("200");
    shell.press_key(Key::Enter);
    let [from, to] = line_ends(&shell);
    let expected = way * (400.0 / way.length());
    assert!((to - from - expected).length() < 2.0, "{to:?}");
    assert!(((to - from).length() - 400.0).abs() < 1e-6, "{to:?}");
}

#[test]
fn a_pinned_axis_wins_over_the_one_near() {
    let mut shell = line_from(START);
    shell.press_key(Key::ArrowLeft);
    let near = beside(&shell, START, START + Vec3::X * 60.0, 3.0);
    click_there(&mut shell, near);
    let [from, to] = line_ends(&shell);
    assert!(off_axis(from, to, Vec3::Y).length() < 1e-9, "{to:?}");
}

#[test]
fn nothing_is_taken_with_snapping_off() {
    let mut shell = empty();
    shell.press_key(Key::R);
    for (role, key) in [
        (Role::Button, "face-workflow-title"),
        (Role::CheckBox, "face-workflow-snaps"),
    ] {
        let label = shell.catalog().text(key);
        shell.click_role_and_label(role, &label);
    }
    shell.press_key(Key::L);
    click(&mut shell, START);
    let near = beside(&shell, START, START + Vec3::X * 60.0, 5.0);
    click_there(&mut shell, near);
    let [from, to] = line_ends(&shell);
    assert!(off_axis(from, to, Vec3::X).length() > 0.1, "{to:?}");
}

/// The chord of an arc runs along an axis as a line does.
#[test]
fn the_ends_of_an_arc_lie_along_an_axis() {
    let mut shell = empty();
    shell.press_key(Key::A);
    click(&mut shell, START);
    let near = beside(&shell, START, START + Vec3::Y * 70.0, 5.0);
    click_there(&mut shell, near);
    click(&mut shell, START + v(-20.0, 30.0, 0.0));
    let [from, to] = line_ends(&shell);
    assert!(off_axis(from, to, Vec3::Y).length() < 1e-9, "{to:?}");
}

/// A length typed with the pointer still at the clicked end corrects that line, however the
/// end was put on its way.
#[test]
fn a_length_typed_at_an_end_put_on_the_axis_corrects_the_line() {
    let mut shell = line_from(START);
    let near = beside(&shell, START, START + Vec3::X * 80.0, 7.0);
    click_there(&mut shell, near);
    // A hand that rests is not quite still.
    aim(&mut shell, near + Vec2::new(5.0, 5.0));
    typed(&mut shell, "95");
    let [[from, to]] = all_line_ends(&shell)[..] else {
        panic!("one line: {:?}", all_line_ends(&shell))
    };
    assert_near(to, from + Vec3::X * 95.0, "end");
}
