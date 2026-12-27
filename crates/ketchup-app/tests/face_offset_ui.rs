//! Offset of the border of a flat face of a solid: a new outline on the face, which Push/Pull
//! takes at once. Volumes and bounds are read from the document evaluated again
//! (R1223og-PP-G5).
#![cfg(unix)]

use crate::group_shapes_ui::{
    INNER, drawn_outlines, grouped, moved, open_groups, placed as in_group,
};
use crate::harness::{Shell, ctrl};
use crate::solids_by_hand::{
    Bounds, assert_close, at, boxed, click, empty, hint_card_shows, idle, placed_solids, point_at,
    program_box, program_owns_the_document, solids, typed, v,
};
use crate::sweep_by_hand_ui::{
    arc, assert_refused, circle, draw, line, placed, rectangle, rounded, solid,
};
use crate::turned_group_ui::{mirror_x, turn};
use eframe::egui::Key;
use ketchup_app::AppCommand;
use ketchup_model::document::{ProfileSegment, Transform};
use std::f64::consts::PI;

/// The one outline drawn: its area and bounds.
#[track_caller]
fn outline(shell: &Shell) -> (f64, Bounds) {
    let [(area, bounds, _)] = drawn_outlines(shell)[..] else {
        panic!("one outline: {}", shell.app().action_digest())
    };
    (area, bounds)
}

/// Offset with nothing selected asks for a face or an outline.
fn offset(shell: &mut Shell) {
    shell.press_key(Key::F);
    assert_eq!(shell.app().tool_hint_key(), "hint-planar-offset");
}

fn zoom_fit(shell: &mut Shell) {
    shell.click_menu_command("menu-view", AppCommand::ZoomFit);
    idle(shell);
}

/// Pushes or pulls the outline just made; the volume of the one solid then.
fn pushed(shell: &mut Shell, distance: &str) -> f64 {
    shell.press_key(Key::P);
    typed(shell, distance);
    let what = shell.app().action_digest().to_owned();
    let [(volume, _)] = solids(shell).unwrap()[..] else {
        panic!("one solid: {what}")
    };
    volume
}

#[test]
fn the_border_of_a_face_is_offset_and_pushed_in_at_once() {
    // The top, a side and an end of the 100 x 60 x 20 box, 5 inside their borders.
    for (face, axis, level, sizes) in [
        (v(50.0, 30.0, 20.0), 2, 20.0, [100.0, 60.0]),
        (v(50.0, 0.0, 10.0), 1, 0.0, [100.0, 20.0]),
        (v(100.0, 30.0, 10.0), 0, 100.0, [60.0, 20.0]),
    ] {
        let mut shell = boxed();
        let (before, undo) = (
            shell.app().canonical_digest(),
            shell.app().undo_step_count(),
        );
        offset(&mut shell);
        click(&mut shell, face);
        assert_eq!(shell.app().canonical_digest(), before);
        typed(&mut shell, "-5");
        let what = format!("{face:?}: {}", shell.app().action_digest());
        assert_eq!(shell.app().undo_step_count(), undo + 1, "{what}");
        let (area, bounds) = outline(&shell);
        let inside = (sizes[0] - 10.0) * (sizes[1] - 10.0);
        assert_close(area, inside, 1e-9, &what);
        for bound in bounds {
            assert!((bound[axis] - level).abs() < 1e-9, "{what}: {bounds:?}");
        }
        assert_close(
            pushed(&mut shell, "-4"),
            120_000.0 - 4.0 * inside,
            1e-6,
            &what,
        );
        shell.key(Key::Z, ctrl());
        shell.key(Key::Z, ctrl());
        assert_eq!(shell.app().canonical_digest(), before, "{what}");
    }
}

/// The face is taken by the first click and the outline goes through the second one, inside
/// or outside the border; a double click takes the face and nothing more.
#[test]
fn the_offset_of_a_face_follows_the_pointer() {
    for (second, area) in [
        (v(50.0, 10.0, 20.0), 80.0 * 40.0),
        (v(50.0, -10.0, 20.0), 6000.0 + 3200.0 + 100.0 * PI),
    ] {
        let mut shell = boxed();
        offset(&mut shell);
        let undo = shell.app().undo_step_count();
        let position = at(&shell, v(40.0, 20.0, 20.0));
        shell.double_click_at(position);
        assert_eq!(shell.app().undo_step_count(), undo, "a double click");
        assert!(shell.app().planar_offset_preview_mm().is_some());
        click(&mut shell, second);
        let what = format!("{second:?}: {}", shell.app().action_digest());
        assert_eq!(shell.app().undo_step_count(), undo + 1, "{what}");
        // A pixel of the window is a fraction of a millimetre.
        assert_close(outline(&shell).0, area, 2e-2, &what);
    }
}

#[test]
fn a_border_grows_with_round_corners_and_arcs_keep_their_centre() {
    let mut shell = boxed();
    offset(&mut shell);
    click(&mut shell, v(50.0, 30.0, 20.0));
    typed(&mut shell, "10");
    let (area, bounds) = outline(&shell);
    assert_close(area, 6000.0 + 3200.0 + 100.0 * PI, 1e-5, "outwards");
    assert!((bounds[0][0] + 10.0).abs() < 1e-3 && (bounds[1][1] - 70.0).abs() < 1e-3);

    let mut shell = empty();
    solid(&mut shell, Transform::identity(), rounded());
    zoom_fit(&mut shell);
    offset(&mut shell);
    click(&mut shell, v(50.0, 30.0, 20.0));
    typed(&mut shell, "-4");
    let (area, _) = outline(&shell);
    // The corners of radius 10 have radius 6 now.
    assert_close(area, 92.0 * 52.0 - (4.0 - PI) * 36.0, 1e-5, "round corners");
}

/// The hole through the face is left out; of the border alone nothing is left 40 inside.
#[test]
fn a_hole_in_the_face_is_left_out_and_too_much_is_refused() {
    let mut shell = boxed();
    shell.press_key(Key::C);
    click(&mut shell, v(50.0, 30.0, 20.0));
    point_at(&mut shell, v(58.0, 30.0, 20.0));
    typed(&mut shell, "8");
    assert_close(
        pushed(&mut shell, "-20"),
        120_000.0 - 1280.0 * PI,
        1e-5,
        "a hole",
    );
    shell.press_key(Key::Space);
    shell.press_key(Key::Escape);
    offset(&mut shell);
    click(&mut shell, v(20.0, 20.0, 20.0));
    let undo = shell.app().undo_step_count();
    typed(&mut shell, "-40");
    let refused = shell.catalog().text("digest-planar-offset-collapses");
    assert_eq!(shell.app().action_digest(), refused);
    assert_eq!(shell.app().undo_step_count(), undo);
    // The face stays taken for another value.
    shell.key(Key::A, ctrl());
    typed(&mut shell, "-10");
    let what = shell.app().action_digest().to_owned();
    assert_eq!(shell.app().undo_step_count(), undo + 1, "{what}");
    assert_close(outline(&shell).0, 3200.0, 1e-9, &what);
}

#[test]
fn a_curved_face_an_ellipse_and_an_open_line_say_why_they_are_not_taken() {
    let mut shell = empty();
    solid(&mut shell, Transform::identity(), circle(30.0));
    let bow = ProfileSegment::CubicBezier {
        start_mm: [40.0, 0.0],
        control_1_mm: [40.0, 30.0],
        control_2_mm: [0.0, 30.0],
        end_mm: [0.0, 0.0],
    };
    let hill = vec![line([0.0, 0.0], [40.0, 0.0]), bow];
    solid(&mut shell, moved(50.0, 0.0, 0.0), hill);
    draw(
        &mut shell,
        moved(0.0, -60.0, 0.0),
        vec![line([0.0, 0.0], [80.0, 0.0])],
        false,
    );
    zoom_fit(&mut shell);
    offset(&mut shell);
    let half = 30.0 / 2.0_f64.sqrt();
    let before = shell.app().canonical_digest();
    for (point, key) in [
        (v(half, -half, 10.0), "error-offset-face-curved"),
        (v(70.0, 10.0, 20.0), "error-offset-face-edge"),
        (v(40.0, -60.0, 0.0), "error-offset-open"),
    ] {
        click(&mut shell, point);
        assert_refused(&shell, key, &[]);
    }
    assert_eq!(shell.app().canonical_digest(), before);
    // The flat end of the round one is taken all the same.
    click(&mut shell, v(0.0, 0.0, 20.0));
    typed(&mut shell, "-10");
    assert_close(outline_areas(&shell)[1], 400.0 * PI, 1e-5, "a round face");
}

fn outline_areas(shell: &Shell) -> Vec<f64> {
    (drawn_outlines(shell).iter())
        .map(|(area, ..)| *area)
        .collect()
}

/// Esc and Ctrl+Z let the face go and keep the tool; one more Esc ends it.
#[test]
fn a_face_taken_is_let_go() {
    let mut shell = boxed();
    let before = shell.app().canonical_digest();
    offset(&mut shell);
    for undone in [false, true] {
        click(&mut shell, v(50.0, 20.0, 20.0));
        assert!(shell.app().planar_offset_preview_mm().is_some());
        if undone {
            shell.key(Key::Z, ctrl());
        } else {
            shell.press_key(Key::Escape);
        }
        assert!(shell.app().planar_offset_preview_mm().is_none());
        assert_eq!(shell.app().tool_hint_key(), "hint-planar-offset");
        assert_eq!(shell.app().canonical_digest(), before);
    }
    shell.press_key(Key::Escape);
    assert_ne!(shell.app().tool_hint_key(), "hint-planar-offset");
}

/// An outline drawn on a face is taken before the face, and what is selected needs no click.
#[test]
fn an_outline_on_the_face_comes_first_and_a_selected_face_is_taken_at_once() {
    let mut shell = boxed();
    draw(&mut shell, moved(50.0, 30.0, 20.0), circle(12.0), true);
    idle(&mut shell);
    offset(&mut shell);
    click(&mut shell, v(50.0, 30.0, 20.0));
    typed(&mut shell, "3");
    let areas = outline_areas(&shell);
    assert_close(areas[1], 225.0 * PI, 1e-5, shell.app().action_digest());

    let mut shell = boxed();
    click(&mut shell, v(50.0, 30.0, 20.0));
    offset(&mut shell);
    typed(&mut shell, "-10");
    assert_close(outline(&shell).0, 3200.0, 1e-9, shell.app().action_digest());
}

/// An outline is taken by its line as well: a click on that is as often a pixel outside.
#[test]
fn a_circle_is_offset_by_a_click_just_outside_its_line() {
    for turn in [0.0_f64, 30.0, 45.0, 90.0, 135.0, 200.0, 270.0] {
        for pixels in [1.0, 2.0, 2.9] {
            let mut shell = boxed();
            draw(&mut shell, moved(50.0, 30.0, 20.0), circle(15.0), true);
            idle(&mut shell);
            offset(&mut shell);
            let (sine, cosine) = turn.to_radians().sin_cos();
            let on_line = at(&shell, v(50.0 + 15.0 * cosine, 30.0 + 15.0 * sine, 20.0));
            // Across the line as it is seen.
            let next = at(
                &shell,
                v(
                    50.0 + 15.0 * cosine - sine,
                    30.0 + 15.0 * sine + cosine,
                    20.0,
                ),
            );
            let along = (next - on_line).normalized();
            let across = eframe::egui::vec2(along.y, -along.x);
            let middle = at(&shell, v(50.0, 30.0, 20.0));
            let outwards = across * across.dot(on_line - middle).signum();
            let pointer = on_line + outwards * pixels;
            shell.move_pointer(pointer);
            shell.settle();
            shell.click_at(pointer);
            typed(&mut shell, "-5");
            let what = format!("{turn} {pixels}: {}", shell.app().action_digest());
            let areas = outline_areas(&shell);
            assert_eq!(areas.len(), 2, "{what}: {areas:?}");
            let made = areas.iter().any(|area| (area - 100.0 * PI).abs() < 1e-3);
            assert!(made, "{what}: {areas:?}");
        }
    }
}

/// Of outlines in each other the one right around the pointer is offset; a circle is none for a
/// pointer in the corner of the square around it, and Tab takes the next one out.
#[test]
fn of_outlines_in_each_other_the_one_around_the_pointer_is_offset() {
    let (round, rectangular, whole) = (100.0 * PI, 70.0 * 30.0, 90.0 * 50.0);
    for (at, tabs, area) in [
        (v(50.0, 30.0, 20.0), 0, round),
        (v(50.0, 30.0, 20.0), 1, rectangular),
        (v(63.0, 43.0, 20.0), 0, rectangular),
        (v(5.0, 5.0, 20.0), 0, whole),
    ] {
        for circle_first in [true, false] {
            let mut shell = boxed();
            let mut outlines = [circle(15.0), rectangle([-40.0, -20.0], [40.0, 20.0])];
            if !circle_first {
                outlines.reverse();
            }
            for outline in outlines {
                draw(&mut shell, moved(50.0, 30.0, 20.0), outline, true);
            }
            idle(&mut shell);
            offset(&mut shell);
            point_at(&mut shell, at);
            for _ in 0..tabs {
                shell.press_key(Key::Tab);
                idle(&mut shell);
            }
            click(&mut shell, at);
            typed(&mut shell, "-5");
            let areas = outline_areas(&shell);
            let said = shell.app().action_digest();
            assert_eq!(areas.len(), 3, "{areas:?} {said}");
            let made = areas.iter().any(|made| (made - area).abs() < 1e-3);
            assert!(
                made,
                "{at:?} {tabs} {circle_first}: {areas:?} instead of {area} {said}"
            );
        }
    }
}

/// An outline drawn in an opened component would stand outside of it, so the tool says to
/// leave the component, also when that was opened with the tool on.
#[test]
fn in_an_opened_component_nothing_is_offset() {
    let mut shell = boxed();
    click(&mut shell, v(50.0, 30.0, 20.0));
    shell.click_menu_command("menu-model", AppCommand::MakeComponent);
    idle(&mut shell);
    shell.press_key(Key::Escape);
    offset(&mut shell);
    shell.double_click_row("Box-1    100 × 60 × 20 mm");
    assert_eq!(shell.app().edit_context_depth(), 1);
    let why = shell.catalog().text("command-unavailable-open-component");
    click(&mut shell, v(50.0, 20.0, 20.0));
    assert_eq!(shell.app().action_digest(), why);
    typed(&mut shell, "-10");
    assert!(drawn_outlines(&shell).is_empty());
}

/// Turned, mirrored and in a component the outline is on the face, and it goes into the
/// opened group.
#[test]
fn a_face_in_a_group_is_offset_where_it_stands() {
    for (name, inner, outer) in [
        ("turned", turn(30.0), moved(0.0, 15.0, 5.0)),
        ("mirrored", mirror_x(), moved(120.0, 0.0, 0.0)),
    ] {
        let (_directory, mut shell, world) = grouped(inner, outer);
        offset(&mut shell);
        click(&mut shell, in_group(world, 50.0, 30.0, 20.0));
        typed(&mut shell, "-10");
        let what = format!("{name}: {}", shell.app().action_digest());
        let (area, bounds) = outline(&shell);
        assert_close(area, 3200.0, 1e-9, &what);
        let top = in_group(world, 0.0, 0.0, 20.0).z;
        assert!((bounds[0][2] - top).abs() < 1e-9 && (bounds[1][2] - top).abs() < 1e-9);
        shell.press_key(Key::P);
        typed(&mut shell, "-5");
        let what = format!("{what}: {}", shell.app().action_digest());
        let volumes = placed_solids(&shell.app().document_snapshot()).unwrap();
        let cut = (volumes.iter()).filter(|solid| (solid.volume_mm3 - 104_000.0).abs() < 1.0);
        // Both boards share their shape.
        assert_eq!(cut.count(), 2, "{what}");
    }
}

/// In an opened group the outline goes into it, and a part of a component is one like any
/// other.
#[test]
fn an_offset_goes_into_the_opened_group_and_a_component_is_no_obstacle() {
    let (_directory, mut shell, world) = grouped(turn(30.0), moved(0.0, 15.0, 5.0));
    open_groups(&mut shell, in_group(world, 50.0, 30.0, 20.0), 2);
    offset(&mut shell);
    click(&mut shell, in_group(world, 50.0, 20.0, 20.0));
    typed(&mut shell, "-10");
    let drawn = drawn_outlines(&shell)[0];
    assert_close(drawn.0, 3200.0, 1e-9, shell.app().action_digest());
    let snapshot = shell.app().document_snapshot();
    assert_eq!(snapshot.occurrence(drawn.2).unwrap().parent(), INNER);

    let mut shell = boxed();
    click(&mut shell, v(50.0, 30.0, 20.0));
    shell.click_menu_command("menu-model", AppCommand::MakeComponent);
    idle(&mut shell);
    shell.press_key(Key::Escape);
    offset(&mut shell);
    click(&mut shell, v(50.0, 20.0, 20.0));
    typed(&mut shell, "-10");
    assert_close(outline(&shell).0, 3200.0, 1e-9, shell.app().action_digest());
}

#[test]
fn a_face_of_a_program_part_is_offset_and_the_program_stays_in_charge() {
    let mut shell = program_box();
    offset(&mut shell);
    click(&mut shell, v(50.0, 30.0, 20.0));
    typed(&mut shell, "-10");
    let what = shell.app().action_digest().to_owned();
    assert!(program_owns_the_document(&shell), "{what}");
    assert_close(outline(&shell).0, 3200.0, 1e-9, &what);
    assert_close(pushed(&mut shell, "-5"), 104_000.0, 1e-6, &what);
    assert!(program_owns_the_document(&shell), "{what}");
}

/// Upright and askew faces of a free-standing solid, and one stretched along one way: its
/// sides are offset evenly in the model.
#[test]
fn a_stretched_part_is_offset_evenly_in_the_model() {
    let mut shell = empty();
    let mut stretched = *Transform::identity().matrix();
    stretched[0] = 2.0;
    let stretched = Transform::from_matrix(stretched).unwrap();
    let square = |side: f64| {
        vec![
            line([0.0, 0.0], [side, 0.0]),
            line([side, 0.0], [side, side]),
            line([side, side], [0.0, side]),
            line([0.0, side], [0.0, 0.0]),
        ]
    };
    solid(&mut shell, stretched, square(50.0));
    let round = vec![
        line([-20.0, 0.0], [20.0, 0.0]),
        arc([20.0, 0.0], [-20.0, 0.0], [0.0, 0.0]),
    ];
    let mut beside = *stretched.matrix();
    beside[7] = 80.0;
    let beside = Transform::from_matrix(beside).unwrap();
    solid(&mut shell, beside, round);
    zoom_fit(&mut shell);
    offset(&mut shell);
    click(&mut shell, v(0.0, 88.0, 20.0));
    let part = (shell.app().document_snapshot().occurrences())
        .map(|part| part.name().to_owned())
        .last()
        .unwrap();
    assert_refused(&shell, "error-sweep-part-stretched", &[("part", &part)]);
    click(&mut shell, v(50.0, 25.0, 20.0));
    typed(&mut shell, "-5");
    assert_close(
        outline(&shell).0,
        90.0 * 40.0,
        1e-9,
        shell.app().action_digest(),
    );
}

#[test]
fn offset_is_offered_once_there_is_something_to_offset() {
    let mut shell = empty();
    shell.press_key(Key::F);
    let reason = shell.catalog().text("command-unavailable-no-outline");
    assert_eq!(shell.app().action_digest(), reason);
    let wall = placed([0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
    draw(&mut shell, wall, circle(20.0), true);
    offset(&mut shell);
    let ask = shell.catalog().text("hint-planar-offset");
    assert!(hint_card_shows(&shell, &ask));
}
