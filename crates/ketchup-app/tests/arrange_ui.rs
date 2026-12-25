//! Align and Distribute in the window: groups, components and parts move as whole objects
//! by their world boxes, in one Undo step.

use crate::explode_ui::program_window;
use crate::harness::{Shell, ctrl, shift};
use crate::object_selection_ui::{
    BOARD, HOLDER, OUTER, Scene, door, group, part, paths, root, side,
};
use crate::solids_by_hand::program_owns_the_document;
use eframe::egui::{Key, Modifiers, accesskit::Role};
use ketchup_app::AppCommand;
use ketchup_interaction::Vec3;
use ketchup_model::document::{CanonicalCommand, GroupId, OccurrenceId, Transform};

/// Runs `command` through its dialog: the buttons named by `choices`, Preview, confirm.
fn arrange(shell: &mut Shell, command: AppCommand, choices: &[&str]) {
    let dialog = match command {
        AppCommand::AlignOccurrences => "dialog-align-occurrences",
        _ => "dialog-distribute-occurrences",
    };
    shell.click_menu_command("menu-model", command);
    for button in choices.iter().chain(&["preview", "confirm"]) {
        let label = shell.catalog().text(&format!("{dialog}-{button}"));
        shell.click_role_and_label(Role::Button, &label);
    }
}

fn near(left: [f64; 2], right: [f64; 2]) -> bool {
    left.iter().zip(right).all(|(a, b)| (a - b).abs() < 1e-6)
}

/// A board nobody sees lies in the group it moves with, but not in the group's box.
#[test]
fn a_group_aligns_as_one_by_what_is_visible_in_it() {
    let hidden = CanonicalCommand::SetOccurrenceVisibility {
        id: OccurrenceId(12),
        visible: false,
    };
    let mut scene = Scene::with(true, vec![hidden]);
    let before = scene.app().canonical_digest();
    let steps = scene.app().undo_step_count();
    let boards = [10, 11, 12].map(|id| scene.place(&root(id)));
    scene.click(&root(10), Modifiers::NONE);
    scene.click(&root(14), shift());
    // The visible boards end at 60 and board 14 at 220.
    scene.click_menu_command("menu-model", AppCommand::AlignOccurrences);
    assert_eq!(scene.app().pending_arrange_names(), ["Outer", "Part 14"]);
    let text = |key: &str| scene.catalog().text(key);
    let [maximum, preview] = [
        text("dialog-align-occurrences-maximum"),
        text("dialog-align-occurrences-preview"),
    ];
    scene.click_role_and_label(Role::Button, &maximum);
    scene.click_role_and_label(Role::Button, &preview);
    assert_eq!(scene.app().canonical_digest(), before);
    assert_eq!(scene.app().previewed_paths(), paths([10, 11, 12]));
    let cancel = scene.catalog().text("dialog-align-occurrences-cancel");
    scene.click_role_and_label(Role::Button, &cancel);
    assert!(scene.app().previewed_paths().is_empty());

    arrange(&mut scene, AppCommand::AlignOccurrences, &["maximum"]);
    for (id, [x, y]) in [10, 11, 12].into_iter().zip(boards) {
        let now = scene.place(&root(id));
        assert!(near(now, [x + 160.0, y]), "board {id} is at {now:?}");
    }
    assert_eq!(scene.place(&root(14)), [200.0, 0.0]);
    assert_eq!(scene.app().undo_step_count(), steps + 1);
    assert_eq!(scene.groups(), [OUTER]);
    scene.key(Key::Z, ctrl());
    assert_eq!(scene.app().canonical_digest(), before);

    // The other of the two moves after a swap.
    arrange(
        &mut scene,
        AppCommand::AlignOccurrences,
        &["swap", "maximum"],
    );
    assert!(near(scene.place(&root(14)), [40.0, 0.0]));
    assert_eq!(scene.place(&root(10)), boards[0]);
}

#[test]
fn a_component_aligns_to_a_group_and_groups_distribute_with_a_part() {
    let mut scene = Scene::new(true);
    let steps = scene.app().undo_step_count();
    scene.click(&side(20), Modifiers::NONE);
    scene.click(&side(21), shift());
    arrange(&mut scene, AppCommand::AlignOccurrences, &["minimum"]);
    // Every part of the component goes with it; the copy in the group stays.
    assert!(near(scene.place(&side(20)), [140.0, 100.0]));
    assert!(near(scene.place(&door(20)), [180.0, 100.0]));
    assert!(near(scene.place(&side(21)), [140.0, 100.0]));
    scene.key(Key::Z, ctrl());

    // Extents 100, 60 and 20 in 220: two gaps of 20.
    scene.click(&root(10), Modifiers::NONE);
    scene.click(&side(21), shift());
    scene.click(&root(14), shift());
    assert_eq!(scene.groups(), [OUTER, HOLDER]);
    arrange(
        &mut scene,
        AppCommand::DistributeOccurrences,
        &["equal-gaps"],
    );
    assert!(near(scene.place(&side(21)), [120.0, 100.0]));
    assert_eq!(scene.place(&root(10)), [0.0, 0.0]);
    assert_eq!(scene.place(&root(14)), [200.0, 0.0]);
    assert_eq!(scene.app().undo_step_count(), steps + 1);
}

/// Boxes are measured along the world axes also in a group that is turned.
#[test]
fn objects_of_a_turned_open_group_align_and_distribute_along_the_world() {
    const TURNED: GroupId = GroupId(8);
    const PAIR: GroupId = GroupId(9);
    // A quarter turn: the group's X runs along the world's Y.
    let turned = Transform::from_matrix([
        0.0, -1.0, 0.0, 300.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ])
    .unwrap();
    let mut scene = Scene::with(
        true,
        vec![
            CanonicalCommand::CreateGroup {
                id: TURNED,
                name: "Turned".to_owned(),
                transform: turned,
                parent: None,
            },
            group(PAIR, "Pair", Some(TURNED)),
            part(30, BOARD, [0.0, 0.0], Some(TURNED)),
            part(31, BOARD, [30.0, 0.0], Some(PAIR)),
            part(32, BOARD, [30.0, 50.0], Some(PAIR)),
            part(33, BOARD, [200.0, 0.0], Some(TURNED)),
        ],
    );
    let centre = |scene: &Scene, id: u64| {
        let placed = scene.snapshot().resolve_instance_path(&root(id)).unwrap();
        placed.world_transform.transform_point([10.0, 20.0, 0.0])
    };
    // The corner of a turned board is not where `Scene::click` looks for its middle.
    let click = |scene: &mut Scene, id: u64, held: Modifiers| {
        let [x, y, _] = centre(scene, id);
        let at = scene.point(x, y);
        scene.click_at_with(at, held);
    };
    let [x, y, _] = centre(&scene, 30);
    let at = scene.point(x, y);
    scene.double_click_at(at);
    assert_eq!(scene.open_path(), "Turned");
    let before = [30, 31, 32, 33].map(|id| centre(&scene, id));

    click(&mut scene, 30, Modifiers::NONE);
    click(&mut scene, 31, shift());
    click(&mut scene, 33, shift());
    assert_eq!(scene.groups(), [PAIR]);
    arrange(&mut scene, AppCommand::DistributeOccurrences, &["axis-y"]);
    let after = [30, 31, 32, 33].map(|id| centre(&scene, id));
    let middle = f64::midpoint(before[0][1], before[3][1]);
    for index in [0, 3] {
        assert_eq!(after[index], before[index]);
    }
    for index in [1, 2] {
        assert!((after[index][1] - middle).abs() < 1e-6, "{after:?}");
        assert!((after[index][0] - before[index][0]).abs() < 1e-6);
    }
    scene.key(Key::Z, ctrl());

    click(&mut scene, 31, Modifiers::NONE);
    click(&mut scene, 33, shift());
    arrange(
        &mut scene,
        AppCommand::AlignOccurrences,
        &["axis-y", "maximum"],
    );
    let aligned = [31, 32, 33].map(|id| centre(&scene, id)[1]);
    assert!(aligned.iter().all(|y| (y - before[3][1]).abs() < 1e-6));
}

/// Parts of an open component are arranged in its definition, a group of it as one.
#[test]
fn parts_of_an_open_component_align_in_every_copy() {
    let mut scene = Scene::new(true);
    scene.open(&side(20));
    scene.click(&door(20), Modifiers::NONE);
    scene.click(&side(20), shift());
    arrange(&mut scene, AppCommand::AlignOccurrences, &["minimum"]);
    for cabinet in [20, 21] {
        assert_eq!(scene.place(&door(cabinet)), scene.place(&side(cabinet)));
    }
    let digest = scene.app().action_digest().to_owned();
    assert!(digest.ends_with("copies that changed: 2"), "{digest}");
}

#[test]
fn objects_that_stand_so_already_are_not_moved() {
    let mut scene = Scene::new(true);
    let digest = scene.app().canonical_digest();
    scene.click(&root(10), Modifiers::NONE);
    for command in [
        AppCommand::AlignOccurrences,
        AppCommand::DistributeOccurrences,
    ] {
        assert!(!scene.app().command_is_enabled(command), "{command:?}");
    }
    // They stand on one line already.
    scene.click(&root(14), shift());
    scene.click_menu_command("menu-model", AppCommand::AlignOccurrences);
    for key in [
        "dialog-align-occurrences-axis-y",
        "dialog-align-occurrences-preview",
    ] {
        let label = scene.catalog().text(key);
        scene.click_role_and_label(Role::Button, &label);
    }
    assert_eq!(
        scene.app().action_digest(),
        scene.catalog().text("digest-arrange-nothing-to-move")
    );
    assert_eq!(scene.app().canonical_digest(), digest);
}

/// The program keeps owning the document and says the new places.
#[test]
fn groups_of_a_program_are_distributed_in_the_program() {
    let source = "for i, x in enumerate([0, 60, 200]):\n    \
        group(\"g%d\" % i, [box(\"a%d\" % i, (20, 20, 20), at=(x, 0, 0)),\n        \
        box(\"b%d\" % i, (20, 20, 20), at=(x, 40, 0))])\n";
    let mut shell = program_window(source);
    let steps = shell.app().undo_step_count();
    let before = shell.app().canonical_digest();
    let place = |shell: &Shell, name: &str| {
        let snapshot = shell.app().document_snapshot();
        let part = snapshot.occurrences().find(|part| part.name() == name);
        let world = snapshot.world_transform_for_occurrence(part.unwrap().id());
        world.unwrap().transform_point([0.0; 3])
    };
    for (index, x) in [0.0, 60.0, 200.0].into_iter().enumerate() {
        let at = shell
            .app()
            .viewport_position(Vec3::new(x + 10.0, 10.0, 20.0));
        let held = if index == 0 { Modifiers::NONE } else { shift() };
        shell.click_at_with(at.unwrap(), held);
    }
    assert_eq!(shell.app().selected_groups().len(), 3);
    arrange(&mut shell, AppCommand::DistributeOccurrences, &["centers"]);
    let digest = shell.app().action_digest().to_owned();
    assert_eq!(digest, shell.catalog().text("digest-distribute-committed"));
    for name in ["a1", "b1"] {
        assert!((place(&shell, name)[0] - 100.0).abs() < 1e-6, "{name}");
    }
    assert_eq!(place(&shell, "a2")[0], 200.0);
    assert!(program_owns_the_document(&shell));
    assert_eq!(shell.app().undo_step_count(), steps + 1);
    shell.key(Key::Z, ctrl());
    assert_eq!(shell.app().canonical_digest(), before);
}
