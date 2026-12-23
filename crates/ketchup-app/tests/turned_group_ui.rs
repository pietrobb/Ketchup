//! Commands with a fixed way move a part of a turned or mirrored group along the world
//! axes, as their preview shows (R1223og-MV-13).
use crate::harness;

use eframe::egui::{Key, Modifiers, Pos2};
use harness::{Shell, ctrl, shift};
use ketchup_app::AppCommand;
use ketchup_application::transforms::world_axis_rotation_transform;
use ketchup_interaction::Vec3;
use ketchup_model::{
    document::{
        CanonicalCommand, CommandBatch, DefinitionId, Dimension, DocumentStore, FeatureId,
        FeatureKind, GroupId, OccurrenceId, Transform,
    },
    persistence,
};

fn at(shell: &Shell, x: f64, y: f64, z: f64) -> Pos2 {
    let point = shell
        .app()
        .viewport_position(Vec3::new(x, y, z))
        .expect("a point in view");
    assert!(
        shell.viewport_rect().contains(point),
        "({x}, {y}, {z}) is at {point:?}, outside {:?}",
        shell.viewport_rect()
    );
    point
}

fn origin(shell: &Shell, id: OccurrenceId) -> Vec3 {
    shell.app().occurrence_box_geometry(id.0).unwrap().0
}

/// Three 20 × 60 × 40 boards at x = 0, 60 and 300 in an inner group placed by `inner`, in
/// an outer one placed by `outer`, and their ids in that order.
fn grouped(inner: Transform, outer: Transform) -> (tempfile::TempDir, Shell, [OccurrenceId; 3]) {
    let outline = [[0.0, 0.0], [20.0, 0.0], [20.0, 60.0], [0.0, 60.0]];
    let mut commands = vec![
        CanonicalCommand::CreateDefinition {
            id: DefinitionId(1),
            name: "Board".to_owned(),
        },
        CanonicalCommand::CreateFeature {
            id: FeatureId(1),
            definition_id: DefinitionId(1),
            name: "Profile".to_owned(),
            kind: FeatureKind::polygon(&outline),
        },
        CanonicalCommand::CreateFeature {
            id: FeatureId(2),
            definition_id: DefinitionId(1),
            name: "Extrusion".to_owned(),
            kind: FeatureKind::extrusion(FeatureId(1), Dimension::new("40", 40.0).unwrap()),
        },
        CanonicalCommand::CreateGroup {
            id: GroupId(1),
            name: "Outer".to_owned(),
            transform: outer,
            parent: None,
        },
        CanonicalCommand::CreateGroup {
            id: GroupId(2),
            name: "Inner".to_owned(),
            transform: inner,
            parent: Some(GroupId(1)),
        },
    ];
    let ids = [1, 2, 3].map(OccurrenceId);
    for (id, x) in ids.into_iter().zip([0.0, 60.0, 300.0]) {
        commands.push(CanonicalCommand::CreateOccurrence {
            id,
            definition_id: DefinitionId(1),
            name: format!("Board {}", id.0),
            transform: Transform::from_translation(x, 0.0, 0.0).unwrap(),
            parent: Some(GroupId(2)),
            tags: Default::default(),
            visible: true,
        });
    }
    let mut store = DocumentStore::default();
    store.apply_batch(&CommandBatch::new(commands)).unwrap();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("grouped.ketchup");
    persistence::save_atomic(&path, &store.current()).unwrap();
    let mut shell = Shell::new();
    assert!(shell.app_mut().open_document_path(&path));
    shell.show_exact_parts(1);
    (directory, shell, ids)
}

fn turn(angle: f64) -> Transform {
    world_axis_rotation_transform(Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 1.0), angle)
        .unwrap()
}

fn mirror_x() -> Transform {
    let mut matrix = *Transform::identity().matrix();
    matrix[0] = -1.0;
    Transform::from_matrix(matrix).unwrap()
}

fn select(shell: &mut Shell, ids: &[OccurrenceId]) {
    for (index, id) in ids.iter().enumerate() {
        let (origin, size) = shell.app().occurrence_box_geometry(id.0).unwrap();
        let top = at(
            shell,
            origin.x + size.x / 2.0,
            origin.y + size.y / 2.0,
            origin.z + size.z,
        );
        let held = if index == 0 { Modifiers::NONE } else { shift() };
        shell.click_at_with(top, held);
    }
    assert_eq!(shell.app().selected_occurrence_count(), ids.len());
}

/// (name, inner, outer, the row's world axis)
fn placements() -> [(&'static str, Transform, Transform, &'static str); 4] {
    [
        (
            "plain",
            Transform::identity(),
            Transform::identity(),
            "X axis",
        ),
        ("turned", turn(90.0), Transform::identity(), "Y axis"),
        ("mirrored", mirror_x(), Transform::identity(), "X axis"),
        ("nested", turn(-30.0), turn(120.0), "Y axis"),
    ]
}

#[test]
fn distribute_moves_a_board_of_a_turned_group_along_the_row() {
    for (case, inner, outer, axis) in placements() {
        let (_directory, mut shell, [p, q, r]) = grouped(inner, outer);
        let before = [p, q, r].map(|id| origin(&shell, id));
        select(&mut shell, &[p, q, r]);
        shell.click_menu_command("menu-model", AppCommand::DistributeOccurrences);
        if axis != "X axis" {
            shell.click_button_label(axis);
        }
        shell.click_button_label("Preview");
        shell.click_button_label("Distribute");
        shell.settle();
        let after = [p, q, r].map(|id| origin(&shell, id));
        assert!((after[0] - before[0]).length() < 1e-6, "{case}: {after:?}");
        assert!((after[2] - before[2]).length() < 1e-6, "{case}: {after:?}");
        let middle = (before[0] + before[2]) * 0.5;
        assert!(
            (after[1] - middle).length() < 1e-6,
            "{case}: {:?} is not {middle:?}: {}",
            after[1],
            shell.app().action_digest()
        );
    }
}

#[test]
fn duplicate_and_paste_put_the_copy_beside_a_board_of_a_turned_group() {
    for (case, inner, outer, _) in placements() {
        let (_directory, mut shell, [p, ..]) = grouped(inner, outer);
        let source = origin(&shell, p);
        for commands in [
            &[AppCommand::Duplicate][..],
            &[AppCommand::Copy, AppCommand::Paste],
        ] {
            select(&mut shell, &[p]);
            for command in commands {
                shell.click_menu_command("menu-edit", *command);
            }
            let snapshot = shell.app().document_snapshot();
            let copy = snapshot.occurrences().map(|o| o.id()).max().unwrap();
            assert_eq!(snapshot.occurrences().count(), 4, "{case}");
            let way = origin(&shell, copy) - source;
            assert!(
                (way - Vec3::new(100.0, 100.0, 0.0)).length() < 1e-6,
                "{case} {commands:?}: {way:?}"
            );
            shell.key(Key::Z, ctrl());
            shell.press_key(Key::Escape);
        }
    }
}
