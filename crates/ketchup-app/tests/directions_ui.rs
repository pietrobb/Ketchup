//! Automatic directions: near an axis through its start a line, a move or a measurement runs
//! exactly along it, without a key (R1223og-SN-G1, MV-G4).
use crate::harness;
use crate::snap_points_ui::{assert_near, line_ends, scene};
use crate::solids_by_hand::{at, click, empty, idle, point_at, typed, v};

use eframe::egui::accesskit::Role;
use eframe::egui::{Color32, Key, Modifiers, Pos2, Shape, Vec2};
use harness::Shell;
use ketchup_interaction::Vec3;
use ketchup_model::document::OccurrenceId;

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

/// Two walls 140 apart along Y; the one behind shows its near face.
fn between_walls() -> Shell {
    let (mut shell, _) = scene(&[([60.0, 200.0, 0.0], 90.0)]);
    shell.press_key(Key::T);
    click(&mut shell, v(100.0, 60.0, 40.0));
    shell
}

#[test]
fn a_measurement_near_an_axis_ends_exactly_on_the_wall_it_meets() {
    for pixels in [5.0, -4.0] {
        let mut shell = between_walls();
        let (from, to) = (v(100.0, 60.0, 40.0), v(100.0, 200.0, 40.0));
        let near = beside(&shell, from, to, pixels);
        click_there(&mut shell, near);
        let (_, end) = shell.app().measured_points().unwrap();
        assert_near(end, to, "end");
    }
}

/// Over a face the axis does not meet, Measure reads the face and not a point in front of it.
#[test]
fn a_measurement_does_not_end_in_the_air_before_a_face() {
    let (mut shell, _) = scene(&[([-50.0, 100.0, 0.0], 260.0)]);
    shell.press_key(Key::T);
    let from = v(40.0, 60.0, 40.0);
    click(&mut shell, from);
    // Up along blue, with the wall behind it.
    let near = beside(&shell, from, from + Vec3::Z * 120.0, 1.0);
    click_there(&mut shell, near);
    let (from, end) = shell.app().measured_points().unwrap();
    assert_near(from, v(from.x, 60.0, 40.0), "from the edge");
    assert!((end.y - 100.0).abs() < 1e-6, "{end:?}");
}

#[test]
fn shift_holds_the_axis_measured_along() {
    let mut shell = between_walls();
    let (from, to) = (v(100.0, 60.0, 40.0), v(100.0, 120.0, 40.0));
    let near = beside(&shell, from, to, 3.0);
    aim(&mut shell, near);
    shift(&mut shell, true);
    let corner = at(&shell, v(140.0, 200.0, 90.0));
    shell.click_at_with(corner, harness::shift());
    let (_, end) = shell.app().measured_points().unwrap();
    assert_near(end, v(100.0, 200.0, 40.0), "level with the corner");
}

/// Seen from above, a part dragged up beside the blue axis goes straight up.
#[test]
fn a_part_moved_near_an_axis_goes_exactly_along_it() {
    for axis in AXES {
        let (mut shell, id) = scene(&[]);
        let undo = shell.app().undo_step_count();
        let grabbed = v(0.0, 0.0, 40.0);
        shell.press_key(Key::M);
        click(&mut shell, grabbed);
        let near = beside(&shell, grabbed, grabbed + axis * 30.0, 5.0);
        aim(&mut shell, near);
        click_there(&mut shell, near);
        idle(&mut shell);
        let origin = |shell: &Shell| shell.app().occurrence_box_geometry(id.0).unwrap().0;
        let moved = origin(&shell);
        assert!(
            off_axis(Vec3::ZERO, moved, axis).length() < 1e-9,
            "{axis:?}: {moved:?}"
        );
        assert!((moved.dot(axis) - 30.0).abs() < 5.0, "{axis:?}: {moved:?}");
        assert_eq!(shell.app().undo_step_count(), undo + 1);
        shell.key(Key::Z, harness::ctrl());
        idle(&mut shell);
        assert_near(origin(&shell), Vec3::ZERO, "after Undo");
    }
}

#[test]
fn a_typed_distance_moves_along_the_axis_shift_holds() {
    let (mut shell, id) = scene(&[]);
    let grabbed = v(0.0, 0.0, 40.0);
    shell.press_key(Key::M);
    click(&mut shell, grabbed);
    let near = beside(&shell, grabbed, grabbed + Vec3::Z * 30.0, 4.0);
    aim(&mut shell, near);
    shift(&mut shell, true);
    aim(&mut shell, near + Vec2::new(60.0, -20.0));
    shift(&mut shell, false);
    typed(&mut shell, "75");
    let (origin, _) = shell.app().occurrence_box_geometry(id.0).unwrap();
    assert_near(origin, Vec3::Z * 75.0, "moved up");
}

/// The line from the point grabbed says where the part goes.
#[test]
fn a_move_along_an_axis_shows_its_name_and_distance() {
    let (mut shell, _) = scene(&[]);
    let grabbed = v(0.0, 0.0, 40.0);
    shell.press_key(Key::M);
    click(&mut shell, grabbed);
    point_at(&mut shell, v(35.0, 0.0, 40.0));
    let distance = shell.app().value_input().to_owned();
    let name = shell.catalog().text("axis-name-x");
    assert!(
        shell.paints_text(&format!("{name} · {distance} mm")),
        "{distance}"
    );
}

/// Begun freely on a face, a line stays on it while the pointer is over it, though blue is as
/// near on screen; begun at a corner, it goes up.
#[test]
fn a_line_begun_on_a_face_does_not_leave_it_for_an_axis() {
    for (start, stays) in [(v(20.0, 12.0, 40.0), true), (v(0.0, 0.0, 40.0), false)] {
        let (mut shell, _) = scene(&[]);
        shell.press_key(Key::L);
        click(&mut shell, start);
        let near = beside(&shell, start, start + Vec3::Z * 22.0, 2.0);
        click_there(&mut shell, near);
        let [_, to] = line_ends(&shell);
        assert_eq!((to.z - 40.0).abs() < 1e-6, stays, "{to:?}");
    }
}

/// The violet of what runs along an edge.
const VIOLET: Color32 = Color32::from_rgb(190, 130, 255);

/// The directions along the boards turned by 30 degrees and square to them.
fn turned_by_30() -> [Vec3; 2] {
    let (sin, cos) = 30.0_f64.to_radians().sin_cos();
    [v(cos, sin, 0.0), v(-sin, cos, 0.0)]
}

/// A board turned by 30 degrees about the origin.
fn turned_board() -> (Shell, OccurrenceId) {
    let (mut shell, id) = scene(&[]);
    harness::rotate_occurrence(shell.app_mut(), id.0, [0.0; 3], [0.0, 0.0, 1.0], 30.0);
    idle(&mut shell);
    shell.key(Key::Z, harness::shift());
    shell.press_key(Key::Space);
    shell.settle();
    (shell, id)
}

#[test]
fn a_line_runs_parallel_or_square_to_the_edge_pointed_at() {
    let [along, square] = turned_by_30();
    for (way, length, name) in [(along, 60.0, "way-parallel"), (square, 30.0, "way-square")] {
        let (mut shell, _) = turned_board();
        shell.press_key(Key::L);
        let edge = [v(0.0, 0.0, 40.0), along * 100.0 + v(0.0, 0.0, 40.0)];
        point_at(&mut shell, edge[0].lerp(edge[1], 0.3));
        let start = square * -40.0 + along * 30.0;
        click(&mut shell, start);
        let near = beside(&shell, start, start + way * length, 5.0);
        aim(&mut shell, near);
        assert!(painted(&shell, edge).contains(&VIOLET), "{name}");
        let text = format!("{} · ", shell.catalog().text(name));
        assert!(shell.paints_text_beginning(&text), "{name}");
        click_there(&mut shell, near);
        let [from, to] = line_ends(&shell);
        assert!(off_axis(from, to, way).length() < 1e-6, "{name}: {to:?}");
        assert!(
            ((to - from).dot(way) - length).abs() < 8.0,
            "{name}: {to:?}"
        );
    }
}

/// How a wall is drawn square to the last one, at any angle: only lengths are typed.
#[test]
fn a_turned_rectangle_is_drawn_from_typed_lengths_and_square_ways() {
    let mut shell = line_from(START);
    typed(&mut shell, "90<30");
    let [along, square] = turned_by_30();
    let [start, mut at_end] = all_line_ends(&shell)[0];
    for (way, length) in [(square, 50.0), (along * -1.0, 90.0)] {
        let near = beside(&shell, at_end, at_end + way * 45.0, 5.0);
        aim(&mut shell, near);
        typed(&mut shell, &format!("{length}"));
        at_end += way * length;
        let last = *all_line_ends(&shell).last().unwrap();
        assert_near(last[1], at_end, "corner");
    }
    click(&mut shell, start);
    idle(&mut shell);
    shell.press_key(Key::P);
    typed(&mut shell, "25");
    let solids = crate::solids_by_hand::solids(&shell).unwrap();
    let [(volume, _)] = solids[..] else {
        panic!("one solid: {solids:?}")
    };
    assert!((volume - 90.0 * 50.0 * 25.0).abs() < 1e-3, "{volume}");
}

/// After an arc the chain goes on where the arc was heading.
#[test]
fn a_line_goes_smoothly_on_from_an_arc() {
    let mut shell = line_from(START);
    click(&mut shell, START + v(40.0, 0.0, 0.0));
    shell.press_key(Key::A);
    // A quarter of a circle about (80, 80), from going along X to going along Y, stopped at
    // 60 degrees.
    let centre = v(80.0, 80.0, 0.0);
    let on_arc = |degrees: f64| {
        let (sin, cos) = degrees.to_radians().sin_cos();
        centre + v(30.0 * sin, -30.0 * cos, 0.0)
    };
    click(&mut shell, on_arc(60.0));
    click(&mut shell, on_arc(30.0));
    shell.press_key(Key::L);
    let start = on_arc(60.0);
    let (sin, cos) = 60.0_f64.to_radians().sin_cos();
    let heading = v(cos, sin, 0.0);
    let near = beside(&shell, start, start + heading * 15.0, 2.0);
    aim(&mut shell, near);
    let text = format!("{} · ", shell.catalog().text("way-on-from-arc"));
    assert!(shell.paints_text_beginning(&text));
    click_there(&mut shell, near);
    let [from, to] = *all_line_ends(&shell).last().unwrap();
    let ran = (to - from).normalized().unwrap();
    // The arc was clicked, so it is only as exact as the screen.
    assert!(ran.dot(heading) > 0.9999, "{ran:?}");
}

/// Where the way crosses an edge pointed at, the line ends on both.
#[test]
fn a_line_along_an_axis_stops_at_the_edge_it_crosses() {
    let [along, square] = turned_by_30();
    let (mut shell, _) = turned_board();
    shell.press_key(Key::L);
    // Toward the lower front edge, along Y.
    let foot = along * 60.0;
    let start = foot - Vec3::Y * 70.0;
    click(&mut shell, start);
    let near = beside(&shell, start, foot, 3.0);
    click_there(&mut shell, near);
    let [from, to] = line_ends(&shell);
    assert!(off_axis(from, to, Vec3::Y).length() < 1e-6, "{to:?}");
    assert!(to.dot(square).abs() < 1e-6, "on the edge: {to:?}");
}

/// Taken by its edge, a leaning board slides along itself.
#[test]
fn a_leaning_board_is_moved_along_its_own_edge() {
    let (mut shell, id) = scene(&[]);
    harness::rotate_occurrence(shell.app_mut(), id.0, [0.0; 3], [0.0, 1.0, 0.0], -40.0);
    idle(&mut shell);
    shell.key(Key::Z, harness::shift());
    shell.press_key(Key::Space);
    shell.settle();
    let place = |shell: &Shell, point: [f64; 3]| {
        let snapshot = shell.app().document_snapshot();
        let world = snapshot.world_transform_for_occurrence(id).unwrap();
        Vec3::from(world.transform_point(point))
    };
    let ends = [[0.0, 0.0, 40.0], [100.0, 0.0, 40.0]].map(|end| place(&shell, end));
    let along = (ends[1] - ends[0]).normalized().unwrap();
    let grabbed = ends[0].lerp(ends[1], 0.3);
    shell.press_key(Key::M);
    click(&mut shell, grabbed);
    let near = beside(&shell, grabbed, grabbed + along * 35.0, 4.0);
    aim(&mut shell, near);
    typed(&mut shell, "250");
    let moved = place(&shell, [0.0, 0.0, 40.0]) - ends[0];
    assert!((moved - along * 250.0).length() < 1e-6, "{moved:?}");
}

/// The end lies on the way and not under the pointer; clicked again there, nothing is drawn.
#[test]
fn a_second_click_beside_the_end_on_a_way_draws_nothing() {
    let mut shell = line_from(START);
    let near = beside(&shell, START, START + Vec3::X * 60.0, 6.0);
    click_there(&mut shell, near);
    click_there(&mut shell, near + Vec2::new(1.0, 1.0));
    assert_eq!(all_line_ends(&shell).len(), 1);
}

/// Whether a dashed line starts at the corner.
fn dashed_from(shell: &Shell, corner: Vec3) -> bool {
    let corner = shell.app().viewport_position(corner).unwrap();
    shell.output_shapes().iter().any(|clipped| {
        matches!(&clipped.shape, Shape::LineSegment { points, stroke }
            if points[0].distance(corner) < 0.5
                && stroke.width == 1.0
                && (3.0..12.0).contains(&points[0].distance(points[1])))
    })
}

/// Along red the line stops level with the corner pointed at before.
#[test]
fn a_line_along_an_axis_stops_level_with_the_corner_pointed_at() {
    let (mut shell, _) = scene(&[([80.0, -60.0, 0.0], 20.0)]);
    let corner = v(80.0, -60.0, 0.0);
    let start = v(20.0, -90.0, 0.0);
    shell.press_key(Key::L);
    click(&mut shell, start);
    point_at(&mut shell, corner);
    let foot = v(80.0, -90.0, 0.0);
    let near = beside(&shell, start, foot, 4.0) + Vec2::new(3.0, 0.0);
    aim(&mut shell, near);
    assert!(dashed_from(&shell, corner));
    click_there(&mut shell, near);
    let [from, to] = line_ends(&shell);
    assert_near(to, v(80.0, from.y, 0.0), "level with the corner");
}

/// Held to an axis by Shift, a corner pointed at gives the length.
#[test]
fn a_corner_gives_the_length_along_the_axis_shift_holds() {
    let (mut shell, _) = scene(&[([80.0, -60.0, 0.0], 20.0)]);
    let start = v(20.0, -90.0, 0.0);
    shell.press_key(Key::L);
    click(&mut shell, start);
    let near = beside(&shell, start, start + Vec3::X * 40.0, 3.0);
    aim(&mut shell, near);
    shift(&mut shell, true);
    let corner = at(&shell, v(80.0, -60.0, 0.0));
    shell.click_at_with(corner, harness::shift());
    let [from, to] = line_ends(&shell);
    assert_near(to, v(80.0, from.y, 0.0), "level with the corner");
}

/// The first point of a shape and the second corner of a rectangle line up with a corner too.
#[test]
fn a_rectangle_lines_up_with_the_corner_pointed_at() {
    let (mut shell, _) = scene(&[([80.0, -60.0, 0.0], 20.0)]);
    let corner = v(80.0, -60.0, 0.0);
    shell.press_key(Key::R);
    point_at(&mut shell, corner);
    let first = at(&shell, v(30.0, -60.0, 0.0)) + Vec2::new(2.0, 3.0);
    aim(&mut shell, first);
    assert!(dashed_from(&shell, corner));
    click_there(&mut shell, first);
    let second = at(&shell, v(80.0, -100.0, 0.0)) + Vec2::new(3.0, -2.0);
    aim(&mut shell, second);
    assert!(dashed_from(&shell, corner));
    click_there(&mut shell, second);
    idle(&mut shell);
    let (_, outline, _) = crate::group_shapes_ui::drawn_outline(&shell);
    assert!((outline[1][1] + 60.0).abs() < 1e-6, "{outline:?}");
    assert!((outline[1][0] - 80.0).abs() < 1e-6, "{outline:?}");
}

/// Esc forgets the corner: nothing lines up with it any more.
#[test]
fn escape_forgets_the_corner() {
    let (mut shell, _) = scene(&[([80.0, -60.0, 0.0], 20.0)]);
    let corner = v(80.0, -60.0, 0.0);
    shell.press_key(Key::L);
    click(&mut shell, v(20.0, -90.0, 0.0));
    point_at(&mut shell, corner);
    let level = at(&shell, v(30.0, -60.0, 0.0)) + Vec2::new(2.0, 3.0);
    aim(&mut shell, level);
    assert!(dashed_from(&shell, corner));
    shell.press_key(Key::Escape);
    aim(&mut shell, level);
    assert!(!dashed_from(&shell, corner));
}

/// Where the mark of the point a tool takes is painted.
fn mark(shell: &Shell) -> Option<Pos2> {
    shell
        .output_shapes()
        .iter()
        .find_map(|clipped| match &clipped.shape {
            Shape::Circle(circle)
                if circle.radius == 6.0
                    && circle.stroke.color == Color32::from_rgb(80, 206, 190) =>
            {
                Some(circle.center)
            }
            _ => None,
        })
}

/// Measured along an axis to an edge that crosses it, the mark is where the reading ends and
/// not beside it on the edge.
#[test]
fn the_mark_of_a_measurement_is_where_it_ends() {
    let [along, _] = turned_by_30();
    let (mut shell, _) = turned_board();
    shell.press_key(Key::T);
    let foot = along * 60.0;
    let start = foot - Vec3::Y * 70.0;
    click(&mut shell, start);
    let near = beside(&shell, start, foot, 5.0);
    aim(&mut shell, near);
    let marked = mark(&shell).expect("a mark on the edge");
    shell.click_at(near);
    let (from, end) = shell.app().measured_points().unwrap();
    assert!(off_axis(from, end, Vec3::Y).length() < 1e-6, "{end:?}");
    let ended = shell.app().viewport_position(end).unwrap();
    assert!(marked.distance(ended) < 0.5, "{marked:?} and {ended:?}");
}

/// Where the way crosses an axis of the model the line ends on both, and there the axis is
/// marked.
#[test]
fn a_line_along_an_axis_ends_on_the_axis_of_the_model_it_crosses() {
    let start = v(60.0, 50.0, 0.0);
    let mut shell = line_from(start);
    let foot = v(60.0, 0.0, 0.0);
    let near = beside(&shell, start, foot, 4.0) + Vec2::new(0.0, 3.0);
    aim(&mut shell, near);
    assert_eq!(axis_mark(&shell, "X"), Some(at(&shell, foot)));
    click_there(&mut shell, near);
    let [_, to] = line_ends(&shell);
    assert!(to.y.abs() < 1e-9, "on the red axis: {to:?}");
    assert!((to.x - line_ends(&shell)[0].x).abs() < 1e-9, "{to:?}");
}

/// The place of the mark of the axis with this name.
fn axis_mark(shell: &Shell, name: &str) -> Option<Pos2> {
    let mut shapes = shell.output_shapes().iter().map(|clipped| &clipped.shape);
    let named = |shape: &Shape| matches!(shape, Shape::Text(text) if text.galley.text() == name);
    let ring = |shape: &Shape| match shape {
        Shape::Circle(circle) if circle.radius == 9.0 => Some(circle.center),
        _ => None,
    };
    let marked = shapes.clone().find_map(ring);
    marked.filter(|_| shapes.any(named))
}

/// An axis the line does not end on is not marked: here it goes along a pinned one.
#[test]
fn an_axis_of_the_model_the_line_does_not_end_on_is_not_marked() {
    let start = v(60.0, 50.0, 0.0);
    let mut shell = line_from(start);
    shell.press_key(Key::ArrowLeft);
    let on_red = at(&shell, v(110.0, 0.0, 0.0));
    aim(&mut shell, on_red);
    assert_eq!(axis_mark(&shell, "X"), None);
}

/// With Shift for the first digit the length still goes along the way shown, also when it was
/// kept a little farther than it is taken.
#[test]
fn shift_for_a_digit_keeps_the_way_shown() {
    let mut shell = line_from(START);
    for pixels in [3.0, 10.5] {
        let near = beside(&shell, START, START + Vec3::X * 60.0, pixels);
        aim(&mut shell, near);
    }
    shift(&mut shell, true);
    shell.type_text("1");
    shift(&mut shell, false);
    typed(&mut shell, "250");
    let [from, to] = line_ends(&shell);
    assert_near(to, from + Vec3::X * 1250.0, "typed");
}

/// A hand that is not quite still between Shift and the digit does not turn the line.
#[test]
fn shift_for_a_digit_keeps_a_free_direction_with_an_unsteady_hand() {
    let mut shell = line_from(START);
    let way = v(90.0, 40.0, 0.0);
    point_at(&mut shell, START + way);
    shift(&mut shell, true);
    let there = at(&shell, START + way) + Vec2::new(3.0, 1.0);
    aim(&mut shell, there);
    shell.type_text("4");
    shift(&mut shell, false);
    typed(&mut shell, "00");
    let [from, to] = line_ends(&shell);
    let ran = (to - from).normalized().unwrap();
    assert!(ran.dot(way.normalized().unwrap()) > 0.998, "{to:?}");
}

/// A move goes level with corners of the other parts only: where its own corner was is empty.
#[test]
fn a_move_does_not_stop_level_with_its_own_old_corner() {
    let (mut shell, id) = scene(&[]);
    let grabbed = v(20.0, 0.0, 40.0);
    shell.press_key(Key::M);
    point_at(&mut shell, v(100.0, 60.0, 40.0));
    click(&mut shell, grabbed);
    let aimed = beside(&shell, grabbed, v(99.0, 0.0, 40.0), 3.0);
    aim(&mut shell, aimed);
    assert!(!dashed_from(&shell, v(100.0, 60.0, 40.0)));
    click_there(&mut shell, aimed);
    idle(&mut shell);
    let (origin, _) = shell.app().occurrence_box_geometry(id.0).unwrap();
    assert!(
        off_axis(Vec3::ZERO, origin, Vec3::X).length() < 1e-9,
        "{origin:?}"
    );
    assert!((origin.x - 80.0).abs() > 0.1, "{origin:?}");
}

/// Ortho squares lines and moves; a measurement still goes along the axis it is near.
#[test]
fn a_measurement_goes_along_an_axis_with_ortho_on() {
    let mut shell = between_walls();
    shell.press_key(Key::Escape);
    shell.app_mut().set_ortho(true);
    let (from, to) = (v(100.0, 60.0, 40.0), v(100.0, 200.0, 40.0));
    click(&mut shell, from);
    let near = beside(&shell, from, to, 5.0);
    click_there(&mut shell, near);
    let (_, end) = shell.app().measured_points().unwrap();
    assert_near(end, to, "end");
}

/// With Shift down all the time the outline of a turned house goes parallel and square to
/// the edge pointed at, one line after the other.
#[test]
fn shift_held_through_a_click_holds_the_next_way() {
    let [along, square] = turned_by_30();
    let (mut shell, _) = turned_board();
    shell.press_key(Key::L);
    let edge = [v(0.0, 0.0, 40.0), along * 100.0 + v(0.0, 0.0, 40.0)];
    point_at(&mut shell, edge[0].lerp(edge[1], 0.3));
    let start = square * -50.0 + along * 60.0;
    click(&mut shell, start);
    let near = beside(&shell, start, start - along * 50.0, 3.0);
    aim(&mut shell, near);
    shift(&mut shell, true);
    for pressed in [true, false] {
        shell.set_primary_button(near, harness::shift(), pressed);
    }
    shell.settle();
    let corner = all_line_ends(&shell)[0][1];
    // Along the way out of the corner, step by step.
    for travel in [2.0, 6.0, 12.0, 20.0, 30.0, 36.0] {
        let near = beside(&shell, corner, corner + square * travel, 2.0);
        aim(&mut shell, near);
    }
    let aside = beside(&shell, corner, corner + square * 36.0, 30.0);
    aim(&mut shell, aside);
    shell.click_at_with(aside, harness::shift());
    let lines = all_line_ends(&shell);
    let [from, to] = lines[1];
    assert!(off_axis(lines[0][0], corner, along).length() < 1e-6);
    assert!(off_axis(from, to, square).length() < 1e-6, "{to:?}");
}

/// An edge that is level but for the rounding of its file gives a direction in the plane.
#[test]
fn an_arc_parallel_to_an_edge_a_hair_out_of_level_is_drawn() {
    let [along, square] = turned_by_30();
    let (mut shell, id) = turned_board();
    for degrees in [10.0, -10.0 + 3e-5] {
        let about = square.to_array();
        harness::rotate_occurrence(shell.app_mut(), id.0, [0.0; 3], about, degrees);
    }
    idle(&mut shell);
    shell.press_key(Key::A);
    let edge = [v(0.0, 0.0, 40.0), along * 100.0 + v(0.0, 0.0, 40.0)];
    point_at(&mut shell, edge[0].lerp(edge[1], 0.3));
    let start = square * -60.0 + along * 10.0;
    click(&mut shell, start);
    let near = beside(&shell, start, start + along * 80.0, 4.0);
    aim(&mut shell, near);
    let text = format!("{} · ", shell.catalog().text("way-parallel"));
    assert!(shell.paints_text_beginning(&text));
    click_there(&mut shell, near);
    click(&mut shell, start + along * 40.0 + square * 20.0);
    let [from, to] = line_ends(&shell);
    assert!(off_axis(from, to, along).length() < 1e-3, "{to:?}");
}
