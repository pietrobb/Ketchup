//! Presses, clicks and windows of the Select tool: what is picked, what the status says of
//! it, and where a selection window can begin.

use crate::harness::{ctrl, shift};
use crate::object_selection_ui::{BOARD, OUTER, Scene, part, paths, root};
use eframe::egui::{Key, Modifiers, Pos2, Vec2};
use ketchup_app::AppCommand;
use ketchup_model::document::{
    CanonicalCommand, DefinitionId, Dimension, FeatureId, FeatureKind, InstancePath, MeshAuthority,
    MeshBodySpec, OccurrenceId, SectionPlane, Transform,
};
use std::collections::{BTreeMap, BTreeSet};

const FLOOR: DefinitionId = DefinitionId(50);

/// A floor of 260 by 180 mm under every board of the scene.
fn on_a_floor(exact_faces: bool) -> Scene {
    let outline = [
        [-20.0, -20.0],
        [240.0, -20.0],
        [240.0, 160.0],
        [-20.0, 160.0],
    ];
    let floor = vec![
        CanonicalCommand::CreateDefinition {
            id: FLOOR,
            name: "Floor".to_owned(),
        },
        CanonicalCommand::CreateFeature {
            id: FeatureId(50),
            definition_id: FLOOR,
            name: "Outline".to_owned(),
            kind: FeatureKind::polygon(&outline),
        },
        CanonicalCommand::CreateFeature {
            id: FeatureId(51),
            definition_id: FLOOR,
            name: "Extrusion".to_owned(),
            kind: FeatureKind::extrusion(FeatureId(50), Dimension::new("10", 10.0).unwrap()),
        },
        CanonicalCommand::CreateOccurrence {
            id: OccurrenceId(50),
            definition_id: FLOOR,
            name: "Floor".to_owned(),
            transform: Transform::from_translation(0.0, 0.0, -10.0).unwrap(),
            parent: None,
            tags: Default::default(),
            visible: true,
        },
    ];
    Scene::with(exact_faces, floor)
}

fn all_but(scene: &Scene, left: &[u64]) -> BTreeSet<InstancePath> {
    let snapshot = scene.snapshot();
    let ids = snapshot.occurrences().map(|part| part.id().0);
    ids.filter(|id| !left.contains(id)).map(root).collect()
}

fn selected_text(scene: &Scene, name: &str, count: usize) -> String {
    scene.catalog().format(
        "digest-selected-viewport",
        &BTreeMap::from([("name", name.to_owned()), ("count", count.to_string())]),
    )
}

#[test]
fn a_window_starts_on_a_solid_and_takes_the_parts_drawn_round() {
    for exact_faces in [false, true] {
        let mut scene = on_a_floor(exact_faces);
        let corner = |scene: &Scene, x, y| scene.point(x, y);
        // Left to right only what lies in it whole: not the floor it began on.
        let (low, high) = (corner(&scene, -10.0, -10.0), corner(&scene, 125.0, 60.0));
        scene.drag(low, high);
        assert_eq!(scene.groups(), [OUTER], "exact faces {exact_faces}");
        assert_eq!(scene.selected(), paths([10, 11, 12]));
        // Right to left also what it touches, the floor among it.
        let (from, to) = (corner(&scene, 230.0, 60.0), corner(&scene, 150.0, -10.0));
        scene.drag(from, to);
        assert_eq!(scene.selected(), paths([13, 14, 50]));

        // A click, also with a hand that shakes, picks the solid.
        scene.click_at(low);
        assert_eq!(scene.selected(), paths([50]));
        scene.press_key(Key::Escape);
        scene.drag(low, low + Vec2::new(2.0, 2.0));
        assert_eq!(scene.selected(), paths([50]));
        assert_eq!(
            scene.app().action_digest(),
            selected_text(&scene, "Floor", 1)
        );
    }
}

/// A button held a while over a part, with the hand moving no more than in a click, picks
/// that part and nothing behind it (review 2026-12-23).
#[test]
fn a_hand_that_moves_a_little_clicks_the_part_and_nothing_behind_it() {
    for exact_faces in [false, true] {
        let mut scene = on_a_floor(exact_faces);
        let board = scene.top(&root(14));
        for moved in [5.0, -5.0] {
            let to = board + Vec2::new(moved, 1.0);
            scene.set_primary_button(board, Modifiers::NONE, true);
            let (pressed, status) = (scene.selected(), scene.app().action_digest().to_owned());
            assert_eq!(pressed, paths([14]));
            scene.hover(to);
            scene.hover(to);
            scene.set_primary_button(to, Modifiers::NONE, false);
            scene.settle();
            assert_eq!(scene.selected(), pressed, "moved by {moved}");
            assert_eq!(scene.app().action_digest(), status, "moved by {moved}");
            scene.press_key(Key::Escape);
        }
        // Further is a window, here one that touches the board and the floor under it.
        scene.drag(board, board - Vec2::new(8.0, 8.0));
        assert_eq!(scene.selected(), paths([14, 50]));
    }
}

#[test]
fn a_window_with_shift_adds_to_what_was_selected_before_its_press() {
    for exact_faces in [false, true] {
        let mut scene = on_a_floor(exact_faces);
        scene.click(&root(14), Modifiers::NONE);
        let floor = scene.point(130.0, -10.0);
        let high = scene.point(165.0, 60.0);
        scene.drag_with(floor, high, shift());
        assert_eq!(
            scene.selected(),
            paths([13, 14]),
            "the floor was not caught"
        );
        // Begun on a selected part it does not take that part away.
        let on_14 = scene.top(&root(14));
        let to = scene.point(135.0, 60.0);
        scene.drag_with(on_14, to, shift());
        assert_eq!(scene.selected(), paths([13, 14, 50]));
    }
}

#[test]
fn esc_drops_a_window_and_gives_back_the_selection_before_it() {
    let mut scene = on_a_floor(false);
    scene.click(&root(14), Modifiers::NONE);
    let floor = scene.point(-10.0, -10.0);
    let undo = scene.app().undo_step_count();
    for moved in [Vec2::ZERO, Vec2::new(90.0, 60.0)] {
        scene.set_primary_button(floor, Modifiers::NONE, true);
        scene.move_pointer(floor + moved);
        scene.press_key(Key::Escape);
        assert_eq!(scene.selected(), paths([14]), "moved by {moved:?}");
        scene.set_primary_button(floor + moved, Modifiers::NONE, false);
        assert_eq!(scene.selected(), paths([14]), "moved by {moved:?}");
        scene.settle();
    }
    assert_eq!(scene.app().undo_step_count(), undo);
}

/// The drag that starts on a solid stays Move's under Move, and a double click opens.
#[test]
fn a_solid_still_moves_and_opens() {
    let mut scene = on_a_floor(false);
    scene.click(&root(14), Modifiers::NONE);
    let before = scene.place(&root(14));
    let from = scene.top(&root(14));
    let to = scene.point(215.0, 80.0);
    scene.key(Key::M, Modifiers::NONE);
    scene.drag(from, to);
    assert_ne!(scene.place(&root(14)), before);
    scene.key(Key::Space, Modifiers::NONE);
    scene.open(&root(10));
    assert_eq!(scene.open_path(), "Outer");
}

#[test]
fn the_status_names_the_part_whose_face_or_edge_was_clicked() {
    let mut scene = Scene::new(true);
    let cleared = scene.catalog().text("digest-selection-cleared");
    let board = selected_text(&scene, "Board", 9);
    let empty = scene.point(100.0, 70.0);
    // The middle of the top of the loose board, then the middle of its side.
    for at in [scene.top(&root(14)), scene.point(200.0, 20.0)] {
        scene.click(&root(14), Modifiers::NONE);
        scene.click_at(empty);
        assert_eq!(scene.app().action_digest(), cleared);
        scene.click_at(at);
        assert_eq!(scene.selected(), paths([14]));
        assert_eq!(scene.app().action_digest(), board);
    }
    let face = scene.top(&root(14));
    scene.click_at(face);
    scene.click_at_with(face, shift());
    assert!(scene.selected().is_empty());
    assert_eq!(scene.app().action_digest(), cleared);
}

/// A mesh of the size of a board.
pub(crate) fn mesh_board() -> Vec<CanonicalCommand> {
    let definition_id = DefinitionId(60);
    let corner = |i: u32| {
        let along = |bit: u32, size: f64| if i & bit == 0 { 0.0 } else { size };
        [along(1, 20.0), along(2, 40.0), along(4, 30.0)]
    };
    let quads = [
        [0, 2, 3, 1],
        [4, 5, 7, 6],
        [0, 1, 5, 4],
        [2, 6, 7, 3],
        [0, 4, 6, 2],
        [1, 3, 7, 5],
    ];
    vec![
        CanonicalCommand::CreateDefinition {
            id: definition_id,
            name: "Mesh".to_owned(),
        },
        CanonicalCommand::CreateFeature {
            id: FeatureId(60),
            definition_id,
            name: "Mesh".to_owned(),
            kind: FeatureKind::MeshBody(MeshBodySpec {
                look: None,
                schema: ketchup_model::document::MESH_BODY_SCHEMA_V1.to_owned(),
                vertices_mm: (0..8).map(corner).collect(),
                triangles: (quads.iter())
                    .flat_map(|[a, b, c, d]| [[*a, *b, *c], [*a, *c, *d]])
                    .collect(),
                authority: MeshAuthority::Authored {
                    provenance: "selection-window".to_owned(),
                },
            }),
        },
        part(60, definition_id, [260.0, 0.0], None),
        part(61, BOARD, [260.0, 100.0], None),
    ]
}

/// Drags from `from` to `to`, in millimetres in plan.
fn window(scene: &mut Scene, from: [f64; 2], to: [f64; 2]) {
    let at = |scene: &Scene, [x, y]: [f64; 2]| -> Pos2 { scene.point(x, y) };
    let (from, to) = (at(scene, from), at(scene, to));
    scene.drag(from, to);
}

#[test]
fn a_window_does_not_reach_what_the_section_hides() {
    for exact_faces in [false, true] {
        let mut scene = Scene::with(exact_faces, mesh_board());
        // Everything from x = 270 on is cut away: half of the mesh and of the board above it.
        let cut = SectionPlane::new([270.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
        scene.app_mut().set_section(cut);
        scene.settle();
        for (y, id) in [(0.0, 60), (100.0, 61)] {
            window(&mut scene, [250.0, y - 5.0], [274.0, y + 45.0]);
            assert_eq!(scene.selected(), paths([id]), "round the piece shown");
            window(&mut scene, [268.0, y + 45.0], [250.0, y + 20.0]);
            assert_eq!(scene.selected(), paths([id]), "over the piece shown");
            window(&mut scene, [284.0, y + 45.0], [274.0, y - 5.0]);
            assert_eq!(scene.selected(), paths([]), "over the piece hidden");
        }

        // The cut only touches the two boards that stand behind it.
        let cut = SectionPlane::new([200.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
        scene.app_mut().set_section(cut);
        scene.settle();
        let before = scene.snapshot();
        window(&mut scene, [284.0, 150.0], [-10.0, -10.0]);
        let shown = all_but(&scene, &[14, 60, 61]);
        assert_eq!(scene.selected(), shown, "exact faces {exact_faces}");
        scene.click_menu_command("menu-edit", AppCommand::Delete);
        let left = scene.snapshot();
        let left = left.occurrences().map(|part| part.id().0);
        assert_eq!(left.collect::<Vec<_>>(), [14, 60, 61]);
        scene.key(Key::Z, ctrl());
        assert_eq!(
            scene.snapshot().occurrences().count(),
            before.occurrences().count()
        );
    }
}
