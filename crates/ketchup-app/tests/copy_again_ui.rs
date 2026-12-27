//! A copy made again: each further Paste steps on, and x3 and /3 repeat a copying Rotate as
//! they repeat a copying Move.

use crate::group_copy_ui::{enter, tap_ctrl};
use crate::object_selection_ui::{BOARD, CABINET, Scene, part, paths, root, side};
use eframe::egui::{Key, Modifiers};
use ketchup_app::AppCommand;
use ketchup_model::document::{InstancePath, Snapshot};
use std::collections::BTreeMap;

/// Where the parts stand that `before` did not have, in the order they were made.
fn made(scene: &Scene, before: &Snapshot) -> Vec<[f64; 2]> {
    let after = scene.snapshot();
    let new = after
        .occurrences()
        .filter(|part| before.occurrence(part.id()).is_none());
    new.map(|part| scene.place(&InstancePath::root(part.id())))
        .collect()
}

fn close(actual: &[[f64; 2]], expected: &[[f64; 2]]) -> bool {
    actual.len() == expected.len()
        && actual
            .iter()
            .flatten()
            .zip(expected.iter().flatten())
            .all(|(a, b)| (a - b).abs() < 1e-6)
}

#[test]
fn each_further_paste_steps_on() {
    let mut scene = Scene::new(true);
    let before = scene.snapshot();
    scene.click(&root(14), Modifiers::NONE);
    scene.click_menu_command("menu-edit", AppCommand::Copy);
    let paste = |scene: &mut Scene| scene.click_menu_command("menu-edit", AppCommand::Paste);
    for _ in 0..3 {
        paste(&mut scene);
    }
    let steps = [[300.0, 100.0], [400.0, 200.0], [500.0, 300.0]];
    assert!(
        close(&made(&scene, &before), &steps),
        "{:?}",
        made(&scene, &before)
    );
    // The place an undone Paste left is free again.
    scene.key(Key::Z, crate::harness::ctrl());
    paste(&mut scene);
    assert!(
        close(&made(&scene, &before), &steps),
        "{:?}",
        made(&scene, &before)
    );

    // A whole group and a component in it step on as one.
    let before = scene.snapshot();
    scene.click(&side(21), Modifiers::NONE);
    scene.click_menu_command("menu-edit", AppCommand::Copy);
    paste(&mut scene);
    paste(&mut scene);
    let steps = [[240.0, 200.0], [340.0, 300.0]];
    assert!(
        close(&made(&scene, &before), &steps),
        "{:?}",
        made(&scene, &before)
    );
}

/// Board 14 copied with Rotate about its own corner by `angle`, then `array` typed.
fn turned(angle: &str, array: &str) -> (Scene, Snapshot, Vec<f64>) {
    let mut scene = Scene::new(true);
    let before = scene.snapshot();
    scene.click(&root(14), Modifiers::NONE);
    scene.click_command(AppCommand::Rotate);
    let corner = scene.point(200.0, 0.0);
    scene.click_at(corner);
    tap_ctrl(&mut scene);
    enter(&mut scene, angle);
    assert_eq!(
        made(&scene, &before).len(),
        1,
        "{}",
        scene.app().action_digest()
    );
    enter(&mut scene, array);
    let angles = angles(&scene, &before);
    (scene, before, angles)
}

/// How far the new parts are turned about the corner of board 14, in degrees.
fn angles(scene: &Scene, before: &Snapshot) -> Vec<f64> {
    let after = scene.snapshot();
    let new = after
        .occurrences()
        .filter(|part| before.occurrence(part.id()).is_none());
    new.map(|part| {
        let matrix = *part.transform().matrix();
        let at = [matrix[3], matrix[7]];
        assert!(close(&[at], &[[200.0, 0.0]]), "about the corner: {at:?}");
        matrix[4].atan2(matrix[0]).to_degrees().rem_euclid(360.0)
    })
    .collect()
}

fn same_angles(actual: &[f64], expected: &[f64]) -> bool {
    actual.len() == expected.len()
        && actual
            .iter()
            .zip(expected)
            .all(|(a, b)| (a - b).abs() < 1e-6)
}

#[test]
fn a_rotated_copy_is_multiplied_and_divided() {
    let (mut scene, before, x3) = turned("90", "x3");
    assert!(
        same_angles(&x3, &[90.0, 180.0, 270.0]),
        "{x3:?}: {}",
        scene.app().action_digest()
    );
    let said = scene.app().action_digest().to_owned();
    assert!(said.contains('3'), "{said}");
    // An angle typed after it turns all of them again.
    enter(&mut scene, "30");
    let again = angles(&scene, &before);
    assert!(same_angles(&again, &[30.0, 60.0, 90.0]), "{again:?}");
    enter(&mut scene, "/2");
    let halves = angles(&scene, &before);
    assert!(same_angles(&halves, &[15.0, 30.0]), "{halves:?}");
    // The last copy is selected, and one Undo takes them all back.
    assert_eq!(scene.selected().len(), 1);
    scene.key(Key::Z, crate::harness::ctrl());
    assert_eq!(
        scene.snapshot().occurrences().count(),
        before.occurrences().count()
    );

    let (_, _, thirds) = turned("90", "/3");
    assert!(same_angles(&thirds, &[30.0, 60.0, 90.0]), "{thirds:?}");
}

/// The last copy of a whole turn would lie in the original, so it is left out.
#[test]
fn copies_round_a_whole_turn_do_not_lie_in_the_original() {
    let (scene, _, round) = turned("360", "/6");
    let expected = [60.0, 120.0, 180.0, 240.0, 300.0];
    assert!(
        same_angles(&round, &expected),
        "{round:?}: {}",
        scene.app().action_digest()
    );
    let (_, _, four) = turned("90", "x4");
    assert!(same_angles(&four, &[90.0, 180.0, 270.0]), "{four:?}");
}

/// Parts of several shapes are counted as parts; copies of one shape are called so.
#[test]
fn a_copy_calls_parts_what_they_are() {
    let several = vec![
        part(40, BOARD, [260.0, 0.0], None),
        part(41, CABINET, [260.0, 100.0], None),
    ];
    let mut scene = Scene::with(true, several);
    let text = |scene: &Scene, key: &str, count: &str| {
        scene
            .catalog()
            .format(key, &BTreeMap::from([("count", count.to_owned())]))
    };
    scene.click(&root(40), Modifiers::NONE);
    scene.click(&side(41), crate::harness::shift());
    assert_eq!(scene.selected(), paths([40, 41]));
    scene.key(Key::D, crate::harness::ctrl());
    assert_eq!(
        scene.app().action_digest(),
        text(&scene, "digest-duplicated-parts", "2")
    );
    let said = scene.app().action_digest().to_owned();
    assert!(
        said.contains("2 parts") && !said.contains("shared"),
        "{said}"
    );

    scene.click(&root(14), Modifiers::NONE);
    scene.click(&root(13), crate::harness::shift());
    scene.click_menu_command("menu-edit", AppCommand::Copy);
    scene.click_menu_command("menu-edit", AppCommand::Paste);
    assert_eq!(
        scene.app().action_digest(),
        text(&scene, "digest-pasted-copies", "2")
    );
}
