//! Push/Pull of the area between outlines: between the border of a face or a drawn outline and
//! the closed outlines drawn inside it, which stay where they are. Volumes and bounds are read
//! from the document evaluated again.
#![cfg(unix)]

use crate::group_shapes_ui::{
    BOX_MM3, INNER, drawn_outlines, grouped, moved, open_groups, placed as in_group,
};
use crate::harness::{Shell, ctrl};
use crate::solids_by_hand::{
    Bounds, assert_close, at, bounds_of, boxed, click, empty, idle, placed_solids, point_at,
    program_box, program_document, program_owns_the_document, solids, typed, v,
};
use crate::sweep_by_hand_ui::{assert_refused, circle, draw, draw_in, line, rectangle, solid};
use crate::turned_group_ui::{mirror_x, turn};
use eframe::egui::Key;
use ketchup_app::AppCommand;
use ketchup_model::document::{FeatureKind, OccurrenceId, ProfileSegment, Transform};
use std::f64::consts::PI;

/// The area of the top of the default box around an outline of 80 x 40.
const RING: f64 = 100.0 * 60.0 - 80.0 * 40.0;

fn inner() -> Vec<ProfileSegment> {
    rectangle([-40.0, -20.0], [40.0, 20.0])
}

fn on_top(x: f64, y: f64) -> Transform {
    moved(x, y, 20.0)
}

/// The default box with an outline of 80 x 40 in the middle of its top.
fn ringed_box() -> Shell {
    let mut shell = boxed();
    draw(&mut shell, on_top(50.0, 30.0), inner(), true);
    idle(&mut shell);
    shell
}

/// Clicks `point` with Push/Pull and types how far what is there goes.
fn push(shell: &mut Shell, point: ketchup_interaction::Vec3, distance: &str) {
    if shell.app().tool_hint_key() != "hint-push-pull" {
        shell.press_key(Key::P);
    }
    click(shell, point);
    typed(shell, distance);
}

/// The one solid there is.
#[track_caller]
fn one_solid(shell: &Shell, what: &str) -> (f64, Bounds) {
    let what = format!("{what}: {}", shell.app().action_digest());
    let solids = solids(shell).unwrap();
    let [solid] = solids[..] else {
        panic!("{what}: {solids:?}")
    };
    solid
}

/// Whether the solids have a corner at `z` strictly inside the rectangle from `low` to `high`.
fn has_corners_at(shell: &Shell, z: f64, [x0, y0]: [f64; 2], [x1, y1]: [f64; 2]) -> bool {
    placed_solids(&shell.app().document_snapshot())
        .unwrap()
        .iter()
        .flat_map(|solid| solid.points.iter())
        .any(|[x, y, at]| (at - z).abs() < 1e-6 && *x > x0 && *x < x1 && *y > y0 && *y < y1)
}

/// Pushed in, the island stays at the height of the face; pulled out, a tray with the old face
/// as its floor. The outline is used up and one Undo brings all back.
#[test]
fn between_the_border_of_a_face_and_an_outline_only_that_area_moves() {
    for (distance, volume, top) in [
        ("-5", BOX_MM3 - 5.0 * RING, 20.0),
        ("5", BOX_MM3 + 5.0 * RING, 25.0),
    ] {
        let mut shell = ringed_box();
        let (before, undo) = (
            shell.app().canonical_digest(),
            shell.app().undo_step_count(),
        );
        push(&mut shell, v(5.0, 30.0, 20.0), distance);
        assert_eq!(shell.app().undo_step_count(), undo + 1, "{distance}");
        let (made, bounds) = one_solid(&shell, distance);
        assert_close(made, volume, 1e-9, distance);
        assert!((bounds[1][2] - top).abs() < 1e-9, "{distance}: {bounds:?}");
        // The outline's own corners stand at the height it was drawn at.
        assert!(has_corners_at(&shell, 20.0, [9.0, 9.0], [91.0, 51.0]));
        assert!(drawn_outlines(&shell).is_empty(), "the outline is used up");
        shell.key(Key::Z, ctrl());
        assert_eq!(shell.app().canonical_digest(), before, "{distance}");
    }
}

/// The same with the mouse alone: a click takes the area, another one where it goes ends it;
/// the solid is shown before.
#[test]
fn the_area_follows_the_pointer_and_is_shown_before_it_is_made() {
    let mut shell = ringed_box();
    let before = shell.app().canonical_digest();
    shell.press_key(Key::P);
    click(&mut shell, v(5.0, 5.0, 20.0));
    point_at(&mut shell, v(5.0, 5.0, 40.0));
    let shown = shell.wait_until(|shell| {
        shell.settle();
        shell.app().live_preview_is_ready()
    });
    assert!(shown, "{}", shell.app().action_digest());
    assert_eq!(shell.app().canonical_digest(), before);
    let volume = shell.app().live_preview_volume_mm3().unwrap();
    let position = at(&shell, v(5.0, 5.0, 40.0));
    shell.click_at(position);
    idle(&mut shell);
    let (made, bounds) = one_solid(&shell, "with the mouse");
    let height = bounds[1][2] - 20.0;
    assert!((15.0..25.0).contains(&height), "{height}");
    assert_close(made, BOX_MM3 + height * RING, 1e-9, "with the mouse");
    assert_close(volume, made, 1e-9, "what was shown");
}

/// The outlines around the area are marked before the click and while it is pulled; the border of
/// the box has four sides and the outline too.
#[test]
fn what_moves_is_marked_by_its_outlines() {
    let mut shell = ringed_box();
    let marks = |shell: &Shell| shell.app().headless_ring_mark_count();
    point_at(&mut shell, v(5.0, 5.0, 20.0));
    assert_eq!(marks(&shell), 0, "with Select");
    shell.press_key(Key::P);
    point_at(&mut shell, v(5.0, 6.0, 20.0));
    assert_eq!(marks(&shell), 8);
    click(&mut shell, v(50.0, 30.0, 20.0));
    assert_eq!(marks(&shell), 0, "all inside the outline moves");
    shell.press_key(Key::Escape);
    click(&mut shell, v(5.0, 5.0, 20.0));
    point_at(&mut shell, v(5.0, 5.0, 40.0));
    assert_eq!(marks(&shell), 8, "while it is pulled");
    shell.press_key(Key::Space);
    point_at(&mut shell, v(5.0, 5.0, 20.0));
    assert_eq!(marks(&shell), 0, "without the tool");
}

/// The corners around a circle belong to the face it is drawn on.
#[test]
fn beside_a_circle_the_face_is_taken() {
    let mut shell = boxed();
    draw(&mut shell, on_top(50.0, 30.0), circle(20.0), true);
    idle(&mut shell);
    push(&mut shell, v(68.0, 48.0, 20.0), "-5");
    let volume = BOX_MM3 - 5.0 * (6000.0 - 400.0 * PI);
    assert_close(one_solid(&shell, "a disc").0, volume, 1e-5, "a disc");
}

/// Esc lets the area go and keeps the tool and the outline.
#[test]
fn the_area_is_let_go_with_esc() {
    let mut shell = ringed_box();
    let before = shell.app().canonical_digest();
    shell.press_key(Key::P);
    click(&mut shell, v(5.0, 5.0, 20.0));
    point_at(&mut shell, v(5.0, 5.0, 40.0));
    assert!(shell.app().has_drawn_shape_preview());
    shell.press_key(Key::Escape);
    assert!(!shell.app().has_drawn_shape_preview());
    assert_eq!(shell.app().tool_hint_key(), "hint-push-pull");
    assert_eq!(shell.app().canonical_digest(), before);
}

#[test]
fn a_hole_in_the_area_stays_open_and_every_outline_inside_stays() {
    let mut shell = boxed();
    draw(&mut shell, on_top(20.0, 30.0), circle(5.0), true);
    idle(&mut shell);
    push(&mut shell, v(20.0, 30.0, 20.0), "-20");
    let hole = 25.0 * PI;
    assert_close(
        one_solid(&shell, "a hole").0,
        BOX_MM3 - 20.0 * hole,
        1e-5,
        "",
    );
    let boxes = rectangle([-10.0, -10.0], [10.0, 10.0]);
    draw(&mut shell, on_top(50.0, 30.0), boxes, true);
    draw(&mut shell, on_top(80.0, 30.0), circle(8.0), true);
    idle(&mut shell);
    push(&mut shell, v(5.0, 5.0, 20.0), "5");
    let area = 6000.0 - hole - 400.0 - 64.0 * PI;
    assert_close(
        one_solid(&shell, "two islands").0,
        BOX_MM3 - 20.0 * hole + 5.0 * area,
        1e-5,
        "two islands",
    );
    assert!(drawn_outlines(&shell).is_empty());
}

/// An outline inside an outline is none of the area's: it stays drawn. The area between the two
/// is taken where the pointer is between them, the inner one inside it.
#[test]
fn of_outlines_in_each_other_the_two_around_the_pointer_count() {
    let nested = || {
        let mut shell = ringed_box();
        let small = rectangle([-10.0, -5.0], [10.0, 5.0]);
        draw(&mut shell, on_top(50.0, 30.0), small, true);
        idle(&mut shell);
        shell
    };
    for (what, point, distance, volume, left) in [
        ("around", v(5.0, 30.0, 20.0), "-5", 5.0 * RING, vec![200.0]),
        ("between", v(20.0, 30.0, 20.0), "-5", 5.0 * 3000.0, vec![]),
        (
            "inside",
            v(50.0, 30.0, 20.0),
            "-5",
            5.0 * 200.0,
            vec![3200.0],
        ),
    ] {
        let mut shell = nested();
        push(&mut shell, point, distance);
        assert_close(
            one_solid(&shell, what).0,
            BOX_MM3 - volume,
            1e-9,
            &format!("{what}: {}", shell.app().action_digest()),
        );
        let drawn = drawn_outlines(&shell);
        assert_eq!(drawn.len(), left.len(), "{what}");
        for ((area, ..), left) in drawn.iter().zip(left) {
            assert_close(*area, left, 1e-9, what);
        }
    }
}

/// One drawn from the corner of the outer one, so that they share two sides, is inside it all
/// the same: it stays for the next step.
#[test]
fn an_outline_inside_another_that_touches_it_stays_drawn() {
    let mut shell = ringed_box();
    let corner = rectangle([-40.0, -20.0], [-10.0, 0.0]);
    draw(&mut shell, on_top(50.0, 30.0), corner, true);
    idle(&mut shell);
    push(&mut shell, v(5.0, 30.0, 20.0), "-5");
    let made = one_solid(&shell, "around both").0;
    assert_close(made, BOX_MM3 - 5.0 * RING, 1e-9, "around both");
    let left = drawn_outlines(&shell);
    assert_eq!(left.len(), 1);
    assert_close(left[0].0, 600.0, 1e-9, "the small one stays");
}

/// An outline the area goes across, as it runs to the border, is said not to divide it.
#[test]
fn an_outline_that_does_not_divide_an_area_is_named() {
    // Inside an outline, at its side; then beside one that does divide the face.
    for (first, second, at, key, volume) in [
        (
            inner(),
            rectangle([-40.0, -10.0], [0.0, 10.0]),
            v(80.0, 30.0, 20.0),
            "digest-ring-reaches-outline",
            5.0 * 3200.0,
        ),
        (
            rectangle([-10.0, -10.0], [10.0, 10.0]),
            rectangle([20.0, -10.0], [50.0, 10.0]),
            v(5.0, 30.0, 20.0),
            "digest-ring-reaches-border",
            5.0 * 5600.0,
        ),
    ] {
        let mut shell = boxed();
        draw(&mut shell, on_top(50.0, 30.0), first, true);
        draw(&mut shell, on_top(50.0, 30.0), second, true);
        idle(&mut shell);
        let note = shell.catalog().text(key);
        shell.press_key(Key::P);
        click(&mut shell, at);
        point_at(&mut shell, v(at.x, at.y, 10.0));
        let live = shell.app().action_digest().to_owned();
        shell.press_key(Key::Escape);
        push(&mut shell, at, "-5");
        let said = shell.app().action_digest().to_owned();
        assert_close(one_solid(&shell, key).0, BOX_MM3 - volume, 1e-9, key);
        assert!(live.contains(&note), "{live}");
        assert!(said.contains(&note), "{said}");
    }
    // One that only leans on the outside of the area is none of its business.
    let mut shell = ringed_box();
    draw(
        &mut shell,
        on_top(50.0, 30.0),
        rectangle([40.0, -5.0], [45.0, 5.0]),
        true,
    );
    idle(&mut shell);
    push(&mut shell, v(50.0, 30.0, 20.0), "-5");
    let said = shell.app().action_digest().to_owned();
    assert!(
        !said.contains(&shell.catalog().text("digest-ring-reaches-outline")),
        "{said}"
    );
}

#[test]
fn an_outline_that_reaches_the_edge_does_not_divide_the_face() {
    let mut shell = boxed();
    let to_the_edge = rectangle([-50.0, -20.0], [0.0, 20.0]);
    draw(&mut shell, on_top(50.0, 30.0), to_the_edge, true);
    idle(&mut shell);
    shell.press_key(Key::P);
    click(&mut shell, v(80.0, 30.0, 20.0));
    point_at(&mut shell, v(80.0, 30.0, 40.0));
    let note = shell.catalog().text("digest-ring-reaches-edge");
    let live = shell.app().action_digest().to_owned();
    assert!(live.contains(&note), "{live}");
    shell.press_key(Key::Escape);
    push(&mut shell, v(80.0, 30.0, 20.0), "5");
    let digest = shell.app().action_digest().to_owned();
    assert_close(one_solid(&shell, "the whole face").0, 150_000.0, 1e-9, "");
    assert!(digest.contains(&note), "{digest}");
    // Without an outline at the edge nothing is said of one.
    let mut shell = boxed();
    push(&mut shell, v(80.0, 30.0, 20.0), "5");
    assert!(!shell.app().action_digest().contains(&note));
}

/// Walls from an outline: a rectangle, its Offset and one Push/Pull between them.
#[test]
fn between_two_outlines_on_the_ground_walls_rise() {
    let mut shell = empty();
    let outer = rectangle([0.0, 0.0], [6000.0, 4000.0]);
    let outer = draw(&mut shell, Transform::identity(), outer, true);
    shell.click_menu_command("menu-view", AppCommand::ZoomFit);
    idle(&mut shell);
    assert!(shell.app_mut().headless_select_occurrence(outer));
    shell.press_key(Key::F);
    typed(&mut shell, "-300");
    assert_eq!(drawn_outlines(&shell).len(), 2);
    let undo = shell.app().undo_step_count();
    push(&mut shell, v(150.0, 2000.0, 0.0), "2700");
    let what = shell.app().action_digest().to_owned();
    assert_eq!(shell.app().undo_step_count(), undo + 1, "{what}");
    let (volume, bounds) = one_solid(&shell, "walls");
    assert_close(volume, 2700.0 * (24.0e6 - 5400.0 * 3400.0), 1e-9, &what);
    assert_eq!(
        bounds.map(|corner| corner.map(f64::round)),
        [[0.0, 0.0, 0.0], [6000.0, 4000.0, 2700.0]]
    );
    assert!(has_corners_at(
        &shell,
        2700.0,
        [299.0, 299.0],
        [5701.0, 3701.0]
    ));
    assert!(drawn_outlines(&shell).is_empty(), "{what}");
    // One part, the one the outer outline was.
    let snapshot = shell.app().document_snapshot();
    let parts = snapshot.occurrences().map(|part| part.id());
    assert_eq!(parts.collect::<Vec<_>>(), [outer]);
}

/// A box 20 high on the ground, an outline 20 mm outside of it and one 10 mm outside.
const PLINTH: f64 = 140.0 * 100.0 - 120.0 * 80.0;

/// What stands inside the inner outline is not what the area is pushed into, however much of it
/// the outer outline is around: the area becomes a part, here a frame lower and one higher than
/// the box.
#[test]
fn around_a_part_inside_the_inner_outline_a_frame_rises() {
    for (made_by, distance, height) in [
        ("hand", "10", 10.0),
        ("hand", "50", 50.0),
        ("program", "10", 10.0),
        ("program", "50", 50.0),
    ] {
        let what = format!("{made_by} {distance}");
        let mut shell = if made_by == "hand" {
            boxed()
        } else {
            program_box()
        };
        let ground = Transform::identity();
        let [outer, inner] = [20.0, 10.0].map(|by| rectangle([-by, -by], [100.0 + by, 60.0 + by]));
        draw(&mut shell, ground, outer, true);
        draw(&mut shell, ground, inner, true);
        shell.click_menu_command("menu-view", AppCommand::ZoomFit);
        idle(&mut shell);
        push(&mut shell, v(50.0, -15.0, 0.0), distance);
        let said = shell.app().action_digest().to_owned();
        let mut made = solids(&shell).unwrap();
        made.sort_by(|a, b| a.0.total_cmp(&b.0));
        let volumes = made.iter().map(|(volume, _)| *volume).collect::<Vec<_>>();
        let mut expected = [BOX_MM3, PLINTH * height];
        expected.sort_by(f64::total_cmp);
        assert_eq!(volumes.len(), 2, "{what}: {volumes:?} {said}");
        for (volume, expected) in volumes.iter().zip(expected) {
            assert_close(*volume, expected, 1e-6, &format!("{what}: {said}"));
        }
        assert!(drawn_outlines(&shell).is_empty(), "{what}");
        assert!(
            made_by == "hand" || program_owns_the_document(&shell),
            "{what}"
        );
    }
}

/// An outline round a whole part of a program, pulled through all of it, was drawn round it and
/// not on it: the part stays. Pulled less than its height the area is cut out of it.
#[test]
fn an_outline_round_a_whole_program_part_does_not_mill_it_away() {
    for (distance, expected) in [
        ("50", vec![140.0 * 100.0 * 50.0, BOX_MM3]),
        ("5", vec![90_000.0]),
    ] {
        let mut shell = program_box();
        let around = rectangle([-20.0, -20.0], [120.0, 80.0]);
        draw(&mut shell, Transform::identity(), around, true);
        shell.click_menu_command("menu-view", AppCommand::ZoomFit);
        idle(&mut shell);
        push(&mut shell, v(50.0, -15.0, 0.0), distance);
        let said = shell.app().action_digest().to_owned();
        let made = solids(&shell)
            .unwrap()
            .iter()
            .map(|made| made.0)
            .collect::<Vec<_>>();
        assert_eq!(made.len(), expected.len(), "{distance}: {made:?} {said}");
        for volume in expected {
            let found = made.iter().any(|made| (made - volume).abs() < 1e-3);
            assert!(found, "{distance}: {made:?} {said}");
        }
    }
}

/// A door panel flush in its frame: the area between the outlines lies on the frame alone.
#[test]
fn of_two_flush_parts_the_one_under_the_area_is_milled() {
    let mut shell = empty();
    let frame = vec![
        rectangle([0.0, 0.0], [20.0, 100.0]),
        rectangle([80.0, 0.0], [100.0, 100.0]),
    ];
    let panel = rectangle([20.0, 20.0], [80.0, 80.0]);
    let [left, right] = <[_; 2]>::try_from(frame).unwrap();
    for part in [left, right, panel] {
        solid(&mut shell, Transform::identity(), part);
    }
    // Around the panel and 5 mm more on all sides.
    let top = moved(0.0, 0.0, 20.0);
    draw(&mut shell, top, rectangle([15.0, 15.0], [85.0, 85.0]), true);
    draw(&mut shell, top, rectangle([20.0, 20.0], [80.0, 80.0]), true);
    shell.click_menu_command("menu-view", AppCommand::ZoomFit);
    idle(&mut shell);
    push(&mut shell, v(17.0, 50.0, 20.0), "-5");
    let said = shell.app().action_digest().to_owned();
    let volumes = solids(&shell)
        .unwrap()
        .iter()
        .map(|made| made.0)
        .collect::<Vec<_>>();
    assert!(
        volumes
            .iter()
            .any(|volume| (volume - 72_000.0).abs() < 1e-3),
        "{volumes:?} {said}"
    );
    let milled = 40_000.0 - 5.0 * 5.0 * 70.0;
    assert!(
        volumes.iter().any(|volume| (volume - milled).abs() < 1e-3),
        "{volumes:?} {said}"
    );
}

/// Below the ground, too, and with a round opening.
#[test]
fn between_two_outlines_the_part_may_go_down() {
    let mut shell = empty();
    draw(&mut shell, Transform::identity(), circle(30.0), true);
    draw(&mut shell, moved(5.0, 0.0, 0.0), circle(10.0), true);
    shell.click_menu_command("menu-view", AppCommand::ZoomFit);
    idle(&mut shell);
    push(&mut shell, v(-20.0, 0.0, 0.0), "-12");
    let (volume, bounds) = one_solid(&shell, "a washer");
    assert_close(volume, 12.0 * 800.0 * PI, 1e-5, "a washer");
    assert!((bounds[0][2] + 12.0).abs() < 1e-9 && bounds[1][2].abs() < 1e-9);
}

#[test]
fn between_two_outlines_on_a_part_push_mills_and_pull_makes_another_part() {
    let on_box = || {
        let mut shell = ringed_box();
        draw(&mut shell, on_top(50.0, 30.0), circle(10.0), true);
        idle(&mut shell);
        shell
    };
    let area = 3200.0 - 100.0 * PI;
    let mut shell = on_box();
    push(&mut shell, v(20.0, 30.0, 20.0), "-5");
    let (volume, _) = one_solid(&shell, "a groove");
    assert_close(volume, BOX_MM3 - 5.0 * area, 1e-6, "a groove");

    let mut shell = on_box();
    push(&mut shell, v(20.0, 30.0, 20.0), "5");
    let mut made = solids(&shell).unwrap();
    made.sort_by(|a, b| a.0.total_cmp(&b.0));
    let [(frame, bounds), (under, _)] = made[..] else {
        panic!("{made:?} {}", shell.app().action_digest())
    };
    assert_close(frame, 5.0 * area, 1e-5, "a frame");
    assert!((bounds[0][2] - 20.0).abs() < 1e-9 && (bounds[1][2] - 25.0).abs() < 1e-9);
    assert_close(under, BOX_MM3, 1e-9, "the box");
}

/// Through the part the middle would fall out; the part and the value stay for another depth.
#[test]
fn a_groove_through_the_part_is_refused() {
    let mut shell = ringed_box();
    draw(&mut shell, on_top(50.0, 30.0), circle(10.0), true);
    idle(&mut shell);
    let before = shell.app().canonical_digest();
    for depth in ["-20", "-30"] {
        push(&mut shell, v(20.0, 30.0, 20.0), depth);
        assert_refused(&shell, "error-ring-comes-loose", &[]);
        assert_eq!(shell.app().canonical_digest(), before, "{depth}");
        shell.press_key(Key::Escape);
    }
    // The border of the face leaves nothing outside: the part shrinks to the outline.
    let mut shell = ringed_box();
    push(&mut shell, v(5.0, 30.0, 20.0), "-20");
    let (volume, bounds) = one_solid(&shell, "cut to the outline");
    assert_close(volume, 3200.0 * 20.0, 1e-9, "cut to the outline");
    assert!((bounds[0][0] - 10.0).abs() < 1e-9 && (bounds[1][1] - 50.0).abs() < 1e-9);
}

#[test]
fn outlines_that_cross_are_refused_and_touching_ones_are_not() {
    let mut shell = boxed();
    let tall = rectangle([-5.0, -20.0], [5.0, 20.0]);
    let wide = rectangle([-20.0, -5.0], [20.0, 5.0]);
    draw(&mut shell, on_top(50.0, 30.0), tall, true);
    draw(&mut shell, on_top(50.0, 30.0), wide, true);
    idle(&mut shell);
    let before = shell.app().canonical_digest();
    push(&mut shell, v(5.0, 5.0, 20.0), "-5");
    let refused = shell.catalog().text("error-ring-outlines-cross");
    assert!(shell.app().action_digest().contains(&refused));
    assert_eq!(shell.app().canonical_digest(), before);

    let mut shell = boxed();
    for x in [40.0, 60.0] {
        let square = rectangle([-10.0, -10.0], [10.0, 10.0]);
        draw(&mut shell, on_top(x, 30.0), square, true);
    }
    idle(&mut shell);
    push(&mut shell, v(5.0, 5.0, 20.0), "-5");
    let (volume, _) = one_solid(&shell, "side by side");
    assert_close(volume, BOX_MM3 - 5.0 * 5200.0, 1e-9, "side by side");
}

/// The end of a part cut off by a curve that is no arc: the outline around has to be drawn.
#[test]
fn a_face_with_a_free_curve_asks_for_the_outer_outline() {
    let mut shell = empty();
    let bow = ProfileSegment::CubicBezier {
        start_mm: [80.0, 0.0],
        control_1_mm: [80.0, 80.0],
        control_2_mm: [0.0, 80.0],
        end_mm: [0.0, 0.0],
    };
    let hill = vec![line([0.0, 0.0], [80.0, 0.0]), bow];
    solid(&mut shell, Transform::identity(), hill);
    draw(&mut shell, on_top(40.0, 25.0), circle(10.0), true);
    shell.click_menu_command("menu-view", AppCommand::ZoomFit);
    idle(&mut shell);
    let before = shell.app().canonical_digest();
    push(&mut shell, v(12.0, 5.0, 20.0), "-5");
    let refused = shell.catalog().text("error-ring-face-curved");
    assert!(
        shell.app().action_digest().contains(&refused),
        "{}",
        shell.app().action_digest()
    );
    assert_eq!(shell.app().canonical_digest(), before);
}

/// The two parts share their shape, so both change, wherever their group puts them.
#[test]
fn in_a_turned_mirrored_or_scaled_group_the_area_is_where_it_is_drawn() {
    let scaled = Transform::from_matrix([
        2.0, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ])
    .unwrap();
    for (name, inner_group, outer, scale) in [
        ("turned", turn(30.0), moved(0.0, 15.0, 5.0), 1.0_f64),
        ("mirrored", mirror_x(), moved(120.0, 0.0, 0.0), 1.0),
        ("twice", scaled, Transform::identity(), 2.0),
    ] {
        for (distance, open) in [("-4", false), ("4", true)] {
            let what = format!("{name} {distance}");
            let (_directory, mut shell, world) = grouped(inner_group, outer);
            if open {
                open_groups(&mut shell, in_group(world, 50.0, 30.0, 20.0), 2);
            }
            let outline = rectangle([-40.0, -20.0], [40.0, 20.0]);
            let placed = moved(50.0, 30.0, 20.0);
            if open {
                draw_in(&mut shell, INNER, placed, outline, true);
            } else {
                draw(&mut shell, world.compose(placed), outline, true);
            }
            idle(&mut shell);
            let undo = shell.app().undo_step_count();
            push(&mut shell, in_group(world, 5.0, 30.0, 20.0), distance);
            let what = format!("{what}: {}", shell.app().action_digest());
            assert_eq!(shell.app().undo_step_count(), undo + 1, "{what}");
            let made = placed_solids(&shell.app().document_snapshot()).unwrap();
            assert_eq!(made.len(), 2, "{what}");
            let signed: f64 = distance.parse().unwrap();
            for solid in &made {
                let expected = BOX_MM3 + signed / scale * RING;
                assert_close(solid.volume_mm3, expected, 1e-9, &what);
            }
            let top = in_group(world, 0.0, 0.0, 20.0).z + signed.max(0.0);
            let bounds = bounds_of(&made[0].points).unwrap();
            assert!((bounds[1][2] - top).abs() < 1e-6, "{what}: {bounds:?}");
            assert!(drawn_outlines(&shell).is_empty(), "{what}");
        }
    }
}

/// A box made by a program: the line keeps the inside, the program stays in charge.
#[test]
fn in_a_program_the_area_is_a_line_that_keeps_the_inside() {
    for (distance, volume, call) in [
        ("-5", BOX_MM3 - 5.0 * RING, "pocket_shape(\"part\", \"z+\""),
        ("5", BOX_MM3 + 5.0 * RING, "boss(\"part\", \"z+\""),
    ] {
        let mut shell = program_box();
        shell.press_key(Key::R);
        click(&mut shell, v(10.0, 10.0, 20.0));
        click(&mut shell, v(90.0, 50.0, 20.0));
        idle(&mut shell);
        let (_, drawn, _) = drawn_outlines(&shell)[0];
        assert!((drawn[0][0] - 10.0).abs() < 1e-4 && (drawn[1][1] - 50.0).abs() < 1e-4);
        push(&mut shell, v(5.0, 30.0, 20.0), distance);
        let what = shell.app().action_digest().to_owned();
        assert!(program_owns_the_document(&shell), "{what}");
        let (made, _) = one_solid(&shell, distance);
        // The corners were clicked, which is as exact as a pixel of the window.
        assert_close(made, volume, 1e-5, &what);
        let source = program_source(&shell);
        assert!(
            source.contains(call) && source.contains("keep=[[["),
            "{source}"
        );
        assert!(drawn_outlines(&shell).is_empty(), "{what}");
    }
}

fn program_source(shell: &Shell) -> &str {
    (shell.app().headless_program_source()).expect("a program owns the document")
}

/// The size of a program part is what its arithmetic gives, not a whole micrometre: the area to
/// the border of its face goes all the way there, and so does an outline drawn to its edges.
#[test]
fn on_a_program_part_no_skin_stays_along_the_border() {
    let program = "box(\"part\", (100 / 3, 60, 20))\n";
    let width = 100.0 / 3.0;
    let is_clean = |shell: &Shell| {
        (placed_solids(&shell.app().document_snapshot()).unwrap()[0]
            .points
            .iter())
        .all(|[x, y, z]| {
            let inside = *x > 1.0 && *x < width - 1.0 && *y > 1.0 && *y < 59.0;
            inside || (z - 20.0).abs() > 1.0
        })
    };
    let mut shell = program_document(program, 1);
    draw(&mut shell, on_top(15.0, 30.0), circle(5.0), true);
    idle(&mut shell);
    push(&mut shell, v(5.0, 5.0, 20.0), "-5");
    let what = shell.app().action_digest().to_owned();
    assert!(program_owns_the_document(&shell), "{what}");
    let volume = width * 1200.0 - 5.0 * (width * 60.0 - 25.0 * PI);
    assert_close(one_solid(&shell, "around a circle").0, volume, 1e-5, &what);
    assert!(is_clean(&shell), "{}", program_source(&shell));

    let mut shell = program_document(program, 1);
    let top = rectangle([10.0, 0.0], [width, 60.0]);
    draw(&mut shell, on_top(0.0, 0.0), top, true);
    idle(&mut shell);
    push(&mut shell, v(20.0, 30.0, 20.0), "-5");
    let what = shell.app().action_digest().to_owned();
    let volume = width * 1200.0 - 5.0 * (width - 10.0) * 60.0;
    assert_close(one_solid(&shell, "to the edge").0, volume, 1e-5, &what);
    let steps = &placed_solids(&shell.app().document_snapshot()).unwrap()[0].points;
    let skin = steps
        .iter()
        .any(|[x, _, z]| *x > 11.0 && (z - 20.0).abs() < 1.0);
    assert!(!skin, "{}", program_source(&shell));
}

/// Between two outlines on the ground of a program the part belongs to it and to the opened
/// group, and its inside is open.
#[test]
fn walls_drawn_in_a_program_belong_to_it() {
    let program = "box(\"a\", (100, 60, 20))\nbox(\"b\", (30, 30, 30), at=(0, 80, 0))\n\
                   group(\"g\", [\"a\", \"b\"])\n";
    let mut shell = program_document(program, 2);
    open_groups(&mut shell, v(50.0, 30.0, 20.0), 1);
    shell.press_key(Key::R);
    click(&mut shell, v(0.0, -20.0, 0.0));
    click(&mut shell, v(40.0, -50.0, 0.0));
    shell.press_key(Key::F);
    typed(&mut shell, "-5");
    assert_eq!(drawn_outlines(&shell).len(), 2);
    push(&mut shell, v(2.0, -35.0, 0.0), "10");
    let what = shell.app().action_digest().to_owned();
    assert!(program_owns_the_document(&shell), "{what}");
    let made = placed_solids(&shell.app().document_snapshot()).unwrap();
    let walls = made.iter().find(|solid| solid.volume_mm3 < 20_000.0);
    let walls = walls.unwrap_or_else(|| panic!("{what}"));
    assert_close(walls.volume_mm3, 10.0 * 600.0, 1e-5, &what);
    let bounds = bounds_of(&walls.points).unwrap();
    assert!((bounds[1][2] - 10.0).abs() < 1e-9 && bounds[0][2].abs() < 1e-9);
    assert!((bounds[0][1] + 50.0).abs() < 1e-4 && (bounds[1][0] - 40.0).abs() < 1e-4);
    let snapshot = shell.app().document_snapshot();
    let part = (snapshot.occurrences()).find(|part| part.name() == walls.name);
    let group = part.unwrap().parent().and_then(|id| snapshot.group(id));
    assert_eq!(group.map(|group| group.name()), Some("g"), "{what}");
    let source = program_source(&shell);
    assert!(source.contains("tool = True"), "{source}");
}

/// In a program, too, the middle of a groove may not fall out.
#[test]
fn a_groove_through_a_program_part_is_refused() {
    let mut shell = program_box();
    for radius in [25.0, 10.0] {
        shell.press_key(Key::C);
        click(&mut shell, v(50.0, 30.0, 20.0));
        click(&mut shell, v(50.0 + radius, 30.0, 20.0));
    }
    idle(&mut shell);
    assert_eq!(drawn_outlines(&shell).len(), 2);
    let (before, source) = (
        shell.app().canonical_digest(),
        program_source(&shell).to_owned(),
    );
    push(&mut shell, v(50.0, 47.0, 20.0), "-20");
    assert_refused(&shell, "error-ring-comes-loose", &[]);
    assert_eq!(shell.app().canonical_digest(), before);
    assert_eq!(program_source(&shell), source);
    // A groove that leaves a floor is made.
    shell.press_key(Key::Escape);
    push(&mut shell, v(50.0, 47.0, 20.0), "-5");
    let what = shell.app().action_digest().to_owned();
    let volume = BOX_MM3 - 5.0 * PI * (625.0 - 100.0);
    assert_close(one_solid(&shell, "a groove").0, volume, 1e-3, &what);
}

/// A hole of the face is kept by the line of the program as well: it stays open in the rim.
#[test]
fn a_hole_in_the_area_of_a_program_part_stays_open() {
    let program = "p = box(\"part\", (100, 60, 20))\n\
                   pocket_shape(p, \"z+\", [[5, 5], [15, 5], [15, 15], [5, 15]], 21)\n";
    let mut shell = program_document(program, 1);
    shell.press_key(Key::R);
    click(&mut shell, v(30.0, 20.0, 20.0));
    click(&mut shell, v(70.0, 40.0, 20.0));
    idle(&mut shell);
    push(&mut shell, v(90.0, 50.0, 20.0), "5");
    let what = shell.app().action_digest().to_owned();
    assert!(program_owns_the_document(&shell), "{what}");
    let volume = 5900.0 * 20.0 + 5.0 * (5900.0 - 800.0);
    assert_close(one_solid(&shell, "a rim").0, volume, 1e-5, &what);
}

/// The floor of a pocket is no side a program names.
#[test]
fn a_face_a_program_cannot_name_is_refused() {
    let program = "p = box(\"part\", (100, 60, 20))\n\
                   pocket_shape(p, \"z+\", [[10, 10], [90, 10], [90, 50], [10, 50]], 5)\n";
    let mut shell = program_document(program, 1);
    shell.press_key(Key::R);
    click(&mut shell, v(40.0, 20.0, 15.0));
    click(&mut shell, v(60.0, 40.0, 15.0));
    idle(&mut shell);
    assert!(program_owns_the_document(&shell));
    let (area, drawn, _) = drawn_outlines(&shell)[0];
    assert_close(area, 400.0, 1e-6, "on the floor");
    assert!((drawn[0][2] - 15.0).abs() < 1e-6, "{drawn:?}");
    let before = shell.app().canonical_digest();
    push(&mut shell, v(25.0, 30.0, 15.0), "-2");
    let refused = shell.catalog().text("error-ring-program-face");
    let digest = shell.app().action_digest().to_owned();
    assert!(digest.contains(&refused), "{digest}");
    assert_eq!(shell.app().canonical_digest(), before);
}

/// A value typed after the area moved does not take the step back: it is no correction.
#[test]
fn a_value_typed_after_it_corrects_nothing() {
    let mut shell = ringed_box();
    push(&mut shell, v(5.0, 30.0, 20.0), "-5");
    let (undo, made) = (
        shell.app().undo_step_count(),
        shell.app().canonical_digest(),
    );
    typed(&mut shell, "-3");
    assert_eq!(shell.app().undo_step_count(), undo);
    assert_eq!(shell.app().canonical_digest(), made);
}

/// The history of the part is made of the features every program and version reads.
#[test]
fn a_groove_is_made_of_plain_features() {
    let mut shell = ringed_box();
    push(&mut shell, v(5.0, 30.0, 20.0), "-5");
    let snapshot = shell.app().document_snapshot();
    let part = snapshot.occurrence(OccurrenceId(1)).unwrap();
    let definition = snapshot.definition(part.definition_id()).unwrap();
    let cuts = (definition.feature_ids().iter())
        .filter(|id| {
            matches!(
                snapshot.feature(**id).unwrap().kind(),
                FeatureKind::Boolean { .. }
            )
        })
        .count();
    assert_eq!(cuts, 2, "the island from the tool, the tool from the part");
}

fn volumes_of(shell: &Shell) -> Vec<f64> {
    let mut volumes = (solids(shell).unwrap().iter())
        .map(|made| made.0)
        .collect::<Vec<_>>();
    volumes.sort_by(f64::total_cmp);
    volumes
}

#[track_caller]
fn assert_volumes(shell: &Shell, mut expected: Vec<f64>, what: &str) {
    let what = format!("{what}: {}", shell.app().action_digest());
    let made = volumes_of(shell);
    expected.sort_by(f64::total_cmp);
    assert_eq!(made.len(), expected.len(), "{what}: {made:?}");
    for (made, expected) in made.iter().zip(expected) {
        assert_close(*made, expected, 1e-5, &what);
    }
}

/// The mesh of a round part has other chords than the circle drawn round its foot. What lies
/// between the two is none of the area, however large the part is.
#[test]
fn round_a_round_part_a_collar_rises() {
    for made_by in ["hand", "program"] {
        for radius in [30.0, 50.0, 400.0] {
            let mut shell = if made_by == "hand" {
                let mut shell = empty();
                solid(&mut shell, Transform::identity(), circle(radius));
                shell
            } else {
                let half = |from: f64| {
                    let turn = "{\"center\": (0, 0), \"clockwise\": False}";
                    format!("[\"half{from}\", [{from}, 0], [{}, 0], {turn}]", -from)
                };
                let source = format!(
                    "extrude(\"post\", profile=[{}, {}], distance=20)\n",
                    half(radius),
                    half(-radius)
                );
                program_document(&source, 1)
            };
            for outline in [radius, radius + 20.0] {
                draw(&mut shell, Transform::identity(), circle(outline), true);
            }
            shell.click_menu_command("menu-view", AppCommand::ZoomFit);
            idle(&mut shell);
            push(&mut shell, v(0.0, -radius - 10.0, 0.0), "10");
            let collar = 10.0 * PI * ((radius + 20.0).powi(2) - radius.powi(2));
            let post = 20.0 * PI * radius.powi(2);
            assert_volumes(&shell, vec![collar, post], &format!("{made_by} {radius}"));
            assert!(made_by == "hand" || program_owns_the_document(&shell));
        }
    }
}

/// The groove round a flush inlay is in the plate alone, so no part is said to be left uncut.
#[test]
fn round_a_flush_inlay_only_the_plate_is_milled() {
    for radius in [37.0, 45.0] {
        let mut shell = empty();
        let plate = rectangle([-100.0; 2], [100.0; 2]);
        solid(&mut shell, Transform::identity(), plate);
        let top = moved(0.0, 0.0, 20.0);
        draw(&mut shell, top, circle(radius), true);
        shell.click_menu_command("menu-view", AppCommand::ZoomFit);
        idle(&mut shell);
        push(&mut shell, v(0.0, 0.0, 20.0), "-20");
        solid(&mut shell, Transform::identity(), circle(radius));
        for outline in [radius, radius + 3.0] {
            draw(&mut shell, top, circle(outline), true);
        }
        idle(&mut shell);
        push(&mut shell, v(0.0, -radius - 1.5, 20.0), "-5");
        let said = shell.app().action_digest().to_owned();
        let inlay = 20.0 * PI * radius.powi(2);
        let groove = 5.0 * PI * ((radius + 3.0).powi(2) - radius.powi(2));
        assert_volumes(&shell, vec![800_000.0 - inlay - groove, inlay], &said);
        let committed = shell.catalog().format(
            "digest-drawn-shape-groove-committed",
            &std::collections::BTreeMap::from([
                ("amount", "5".to_owned()),
                ("part", "Drawn 1".to_owned()),
            ]),
        );
        assert_eq!(said, committed, "{radius}");
    }
}

/// Pushed through all it lies on, an outline would leave a part of no material or, as it once
/// did, a second one in the same place.
#[test]
fn an_outline_over_a_whole_part_does_not_go_through_it() {
    for made_by in ["hand", "program"] {
        for depth in ["-20", "-25"] {
            let (mut shell, part) = if made_by == "hand" {
                (boxed(), "Box 1")
            } else {
                (program_box(), "part")
            };
            let cover = rectangle([0.0, 0.0], [100.0, 60.0]);
            draw(&mut shell, on_top(0.0, 0.0), cover, true);
            idle(&mut shell);
            let part = (shell.app().document_snapshot().occurrences().next())
                .map_or_else(|| part.to_owned(), |part| part.name().to_owned());
            let before = shell.app().canonical_digest();
            push(&mut shell, v(50.0, 30.0, 20.0), depth);
            let parts = std::collections::BTreeMap::from([("parts", part)]);
            let refused = (shell.catalog()).format("error-drawn-shape-whole-part", &parts);
            let said = shell.app().action_digest();
            assert!(said.contains(&refused), "{made_by} {depth}: {said}");
            assert_eq!(shell.app().canonical_digest(), before, "{made_by} {depth}");
            // Less deep it takes a layer off.
            shell.press_key(Key::Escape);
            push(&mut shell, v(50.0, 30.0, 20.0), "-5");
            assert_volumes(&shell, vec![90_000.0], made_by);
        }
    }
}

/// A round one, whose rim lies past the chords its outline is measured with, is no exception.
#[test]
fn an_outline_over_a_whole_round_part_does_not_go_through_it() {
    for radius in [20.0, 80.0] {
        let mut shell = empty();
        solid(&mut shell, Transform::identity(), circle(radius));
        draw(&mut shell, on_top(0.0, 0.0), circle(radius), true);
        shell.click_menu_command("menu-view", AppCommand::ZoomFit);
        idle(&mut shell);
        let snapshot = shell.app().document_snapshot();
        let part = snapshot.occurrences().next().unwrap().name().to_owned();
        let before = shell.app().canonical_digest();
        push(&mut shell, v(0.0, 0.0, 20.0), "-20");
        let parts = std::collections::BTreeMap::from([("parts", part)]);
        let refused = (shell.catalog()).format("error-drawn-shape-whole-part", &parts);
        let said = shell.app().action_digest();
        assert!(said.contains(&refused), "{radius}: {said}");
        assert_eq!(shell.app().canonical_digest(), before, "{radius}");
    }
}

/// Of three strips side by side the outline covers the middle one whole: that stays, and the
/// status line says so.
#[test]
fn a_part_covered_whole_beside_the_one_cut_is_named() {
    let program = "box(\"a\", (30, 60, 20))\nbox(\"b\", (30, 60, 20), at=(30, 0, 0))\n\
                   box(\"c\", (30, 60, 20), at=(60, 0, 0))\n";
    let mut shell = program_document(program, 3);
    let across = rectangle([20.0, 0.0], [65.0, 60.0]);
    draw(&mut shell, on_top(0.0, 0.0), across, true);
    shell.click_menu_command("menu-view", AppCommand::ZoomFit);
    idle(&mut shell);
    push(&mut shell, v(45.0, 30.0, 20.0), "-20");
    assert_volumes(&shell, vec![24_000.0, 36_000.0, 36_000.0], "three strips");
    let parts = std::collections::BTreeMap::from([("parts", "c, b".to_owned())]);
    let uncut = (shell.catalog()).format("digest-drawn-shape-left-uncut", &parts);
    let said = shell.app().action_digest();
    assert!(said.ends_with(&uncut), "{said}");
    assert!(program_owns_the_document(&shell));
}

/// A point clicked in the window is as exact as a pixel; its other digits only make the program
/// hard to read.
#[test]
fn clicked_outlines_are_written_with_six_decimals() {
    for (tool, distance) in [(Key::R, "-5"), (Key::R, "5"), (Key::C, "-5"), (Key::C, "5")] {
        let mut shell = program_box();
        let program = program_source(&shell).to_owned();
        shell.press_key(tool);
        click(&mut shell, v(31.37, 22.71, 20.0));
        click(&mut shell, v(47.93, 34.19, 20.0));
        idle(&mut shell);
        push(&mut shell, v(33.0, 24.0, 20.0), distance);
        let what = format!("{tool:?} {distance}: {}", shell.app().action_digest());
        assert!(program_owns_the_document(&shell), "{what}");
        let line = (program_source(&shell).strip_prefix(&program))
            .unwrap_or_else(|| panic!("{what}"))
            .to_owned();
        assert!(line.contains('.'), "{what}: {line}");
        let decimals = (line.split(|c: char| !c.is_ascii_digit() && c != '.'))
            .filter_map(|number| Some(number.split_once('.')?.1.len()))
            .max();
        assert!(decimals.is_some_and(|most| most <= 6), "{what}: {line}");
    }
}

/// A strip that crosses the area with no corner and no middle of a side in it divides it as
/// little as one that ends in it.
#[test]
fn an_outline_right_across_the_area_is_named() {
    let strip = || rectangle([-70.0, -5.0], [355.0, 5.0]);
    for (with_inner, key, volume) in [
        (true, "digest-ring-reaches-outline", 5.0 * 3200.0),
        (false, "digest-ring-reaches-edge", 5.0 * 6000.0),
    ] {
        let mut shell = boxed();
        if with_inner {
            draw(&mut shell, on_top(50.0, 30.0), inner(), true);
        }
        draw(&mut shell, on_top(50.0, 30.0), strip(), true);
        idle(&mut shell);
        push(&mut shell, v(50.0, 40.0, 20.0), "-5");
        let said = shell.app().action_digest().to_owned();
        assert_volumes(&shell, vec![BOX_MM3 - volume], key);
        assert!(said.contains(&shell.catalog().text(key)), "{said}");
    }
}
