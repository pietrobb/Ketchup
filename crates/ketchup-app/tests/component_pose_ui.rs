//! A part that stands elsewhere in one copy of a component than in the others, an opened door,
//! is moved in that copy alone.

use crate::harness::ctrl;
use crate::object_selection_ui::{Scene, side};
use eframe::egui::{Key, Modifiers};
use ketchup_app::AppCommand;
use ketchup_interaction::Vec3;
use ketchup_model::assembly_joint::{AssemblyJoint, AssemblyJointId, AssemblyJointKind};
use ketchup_model::document::{CanonicalCommand, OccurrenceId, Transform};

/// The scene whose cabinet 20 has its loose board moved by `y`, as a joint set it.
fn moved_in_cabinet(y: f64) -> Scene {
    let more = vec![
        CanonicalCommand::SetInstancePose {
            path: side(20),
            transform: Transform::from_translation(0.0, y, 0.0).unwrap(),
        },
        CanonicalCommand::CreateAssemblyJoint(AssemblyJoint::new_at_paths(
            AssemblyJointId(1),
            crate::object_selection_ui::door(20),
            side(20),
            AssemblyJointKind::Fixed,
        )),
    ];
    Scene::with(true, more)
}

#[test]
fn a_part_with_a_place_of_its_own_moves_in_its_copy_only() {
    let mut scene = moved_in_cabinet(60.0);
    scene.click(&side(20), Modifiers::NONE);
    scene.key(Key::D, ctrl());
    let said = scene.app().action_digest().to_owned();
    let left = [("count", "1".to_owned())].into();
    let left = scene.catalog().format("copy-joints-left", &left);
    assert!(said.contains(&left), "the copy has no joint: {said}");
    let copy = scene.selected().first().unwrap().root_occurrence().0;
    let height = |scene: &Scene, id: u64| {
        let snapshot = scene.snapshot();
        let of_cabinet = snapshot.occurrence(OccurrenceId(id)).unwrap();
        let world = snapshot.world_transform_for_occurrence(of_cabinet.id());
        scene.place(&side(id))[1] - world.unwrap().matrix()[7]
    };
    assert_eq!(height(&scene, copy), 60.0);

    let from = scene.top(&side(copy));
    scene.double_click_at(from);
    scene.click_at(from);
    scene.click_command(AppCommand::Move);
    let to = from - eframe::egui::vec2(0.0, 40.0);
    scene.drag(from, to);
    let moved = height(&scene, copy);
    assert!(moved > 61.0, "{moved}: {}", scene.app().action_digest());
    assert_eq!([20, 21].map(|id| height(&scene, id)), [60.0, 0.0]);
    let alone = scene.catalog().text("digest-local-one-copy-follows");
    assert!(scene.app().action_digest().ends_with(&alone));

    // Back where the component has it, it goes with the component again.
    assert!(scene.app_mut().move_selected(Vec3::new(0.0, -moved, 0.0)));
    assert_eq!(height(&scene, copy), 0.0);
    assert!(scene.app_mut().move_selected(Vec3::new(0.0, 7.0, 0.0)));
    assert_eq!(
        [copy, 20, 21].map(|id| height(&scene, id)),
        [7.0, 60.0, 7.0]
    );
    assert!(
        scene
            .app()
            .action_digest()
            .contains("copies that changed: 3")
    );
}

/// As a part of the document that a joint holds can be moved, and the validators tell.
#[test]
fn a_part_a_joint_holds_in_an_open_component_can_be_moved() {
    let mut scene = moved_in_cabinet(60.0);
    scene.open(&side(20));
    scene.click(&side(20), Modifiers::NONE);
    assert!(scene.app_mut().move_selected(Vec3::new(0.0, -60.0, 0.0)));
    assert_eq!(scene.place(&side(20)), [0.0, 100.0]);
    assert_eq!(scene.place(&side(21)), [140.0, 100.0]);
}
