//! Shapes drawn in an open group of an open component.

use crate::harness::{Shell, ctrl};
use crate::object_selection_ui::{CABINET, Scene, door, root};
use eframe::egui::accesskit::Role;
use eframe::egui::{Key, Modifiers};
use ketchup_app::AppCommand;
use ketchup_geometry::sketch::SketchEntity;
use ketchup_interaction::Vec3;
use ketchup_model::document::{FeatureKind, Snapshot, Transform};

/// The corners of the rectangle sketches of the component, in the component.
fn sketched(snapshot: &Snapshot) -> Vec<[f64; 3]> {
    let features = snapshot.definition(CABINET).unwrap().feature_ids();
    let kind = |id| snapshot.feature(id).unwrap().kind();
    let mut corners = Vec::new();
    for id in features {
        let FeatureKind::Sketch(sketch) = kind(*id) else {
            continue;
        };
        let FeatureKind::Workplane(plane) = kind(sketch.workplane) else {
            panic!("a sketch stands on a workplane");
        };
        let frame = plane.frame;
        corners.extend(sketch.entities.iter().map(|entity| {
            let SketchEntity::Line { start_mm: at, .. } = entity else {
                panic!("a rectangle is made of lines");
            };
            std::array::from_fn(|axis| {
                frame.origin_mm[axis] + frame.x_axis[axis] * at[0] + frame.y_axis[axis] * at[1]
            })
        }));
    }
    corners
}

fn draw_upright(shell: &mut Shell, from: Vec3, to: Vec3) {
    shell.click_command(AppCommand::Rectangle);
    shell.click_role_and_label(Role::Button, &shell.catalog().text("face-workflow-title"));
    shell.click_role_and_label(
        Role::RadioButton,
        &shell.catalog().text("face-workflow-datum-xz"),
    );
    shell.click_command(AppCommand::Rectangle);
    for at in [from, to] {
        let at = shell.app().viewport_position(at).unwrap();
        assert!(shell.viewport_rect().contains(at));
        shell.click_at(at);
    }
}

/// An upright rectangle belongs to the component that owns the open group, stands where it
/// was drawn and is in every copy.
#[test]
fn a_rectangle_drawn_in_an_open_group_of_a_component_goes_into_the_component() {
    let mut scene = Scene::new(false);
    scene.open(&root(20));
    scene.open(&door(20));
    assert_eq!(scene.open_path(), "Cabinet › Doors");
    let before = scene.app().canonical_digest();
    let (definitions, parts) = (
        scene.snapshot().definitions().count(),
        scene.snapshot().occurrences().count(),
    );
    scene.click_menu_command("menu-view", AppCommand::HomeView);
    draw_upright(&mut scene, Vec3::ZERO, Vec3::new(30.0, 0.0, 15.0));

    let snapshot = scene.snapshot();
    let digest = scene.app().action_digest().to_owned();
    assert_eq!(snapshot.definitions().count(), definitions, "{digest}");
    assert_eq!(snapshot.occurrences().count(), parts, "{digest}");
    let corners = sketched(&snapshot);
    assert_eq!(corners.len(), 4, "{digest}");
    let world = |id: u64| -> Transform {
        snapshot
            .world_transform_for_occurrence(root(id).root_occurrence())
            .unwrap()
    };
    let bounds = |placement: Transform| {
        let points = corners
            .iter()
            .map(|corner| placement.transform_point(*corner));
        points.fold(
            [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]],
            |[low, high], point| {
                [
                    std::array::from_fn(|axis| f64::min(low[axis], point[axis])),
                    std::array::from_fn(|axis| f64::max(high[axis], point[axis])),
                ]
            },
        )
    };
    for (copy, shift) in [(20, [0.0, 0.0]), (21, [140.0, 0.0])] {
        let expected =
            [[0.0, 0.0, 0.0], [30.0, 0.0, 15.0]].map(|[x, y, z]| [x + shift[0], y + shift[1], z]);
        for (actual, expected) in bounds(world(copy)).iter().zip(expected) {
            for axis in 0..3 {
                let off = (actual[axis] - expected[axis]).abs();
                assert!(off < 0.5, "copy {copy}: {actual:?} instead of {expected:?}");
            }
        }
    }

    scene.key(Key::Escape, Modifiers::NONE);
    scene.key(Key::Z, ctrl());
    assert_eq!(scene.app().canonical_digest(), before);
}
