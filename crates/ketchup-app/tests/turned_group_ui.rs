//! Commands with a fixed way move a part of a turned or mirrored group along the world
//! axes, as their preview shows (R1223og-MV-13), and patterns and mirrors of it are made
//! at all (R1223og-MV-14).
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
pub(crate) fn grouped(
    inner: Transform,
    outer: Transform,
) -> (tempfile::TempDir, Shell, [OccurrenceId; 3]) {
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

pub(crate) fn turn(angle: f64) -> Transform {
    world_axis_rotation_transform(Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 1.0), angle)
        .unwrap()
}

pub(crate) fn mirror_x() -> Transform {
    let mut matrix = *Transform::identity().matrix();
    matrix[0] = -1.0;
    Transform::from_matrix(matrix).unwrap()
}

fn top_of(shell: &Shell, id: OccurrenceId) -> Pos2 {
    let (origin, size) = shell.app().occurrence_box_geometry(id.0).unwrap();
    let middle = origin + size * 0.5;
    at(shell, middle.x, middle.y, origin.z + size.z)
}

/// Clicks the boards `ids` one after the other, inside the inner group.
fn select(shell: &mut Shell, ids: &[OccurrenceId]) {
    while shell.app().edit_context_depth() < 2 {
        let depth = shell.app().edit_context_depth();
        let top = top_of(shell, ids[0]);
        shell.double_click_at(top);
        assert_eq!(shell.app().edit_context_depth(), depth + 1);
    }
    for (index, id) in ids.iter().enumerate() {
        let top = top_of(shell, *id);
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
        }
    }
}

/// Picks a board of the closed group by its row, or opens the groups and clicks it there.
fn select_board(shell: &mut Shell, id: OccurrenceId, opened: bool) {
    if opened {
        select(shell, &[id]);
    } else {
        shell.click_row("Board    3×    20 × 60 × 40 mm");
        shell.click_row(&format!("Board {}    · Group Inner", id.0));
        assert!(shell.app().occurrence_is_selected(id));
        assert_eq!(shell.app().selected_occurrence_count(), 1);
    }
}

#[test]
fn patterns_of_a_board_of_a_group_are_made_where_their_preview_shows() {
    for (case, inner, outer, _) in placements() {
        for (command, copies) in [
            (AppCommand::LinearPattern, 1),
            (AppCommand::RectangularPattern, 3),
            (AppCommand::CircularPattern, 3),
        ] {
            for opened in [false, true] {
                let what = format!("{case} {command:?} opened={opened}");
                let (_directory, mut shell, [p, ..]) = grouped(inner, outer);
                select_board(&mut shell, p, opened);
                shell.click_menu_command("menu-model", command);
                shell.click_button_label("Preview");
                let new = (4..4 + copies).map(OccurrenceId).collect::<Vec<_>>();
                let shown = new
                    .iter()
                    .map(|id| shell.app().occurrence_operation_preview_geometry(*id))
                    .collect::<Option<Vec<_>>>()
                    .unwrap_or_else(|| panic!("{what}: {}", shell.app().action_digest()));
                let undo_steps = shell.app().undo_step_count();
                shell.click_button_label("Create pattern");
                let made = shell.wait_until(|shell| {
                    shell.settle();
                    shell.app().occurrence_count() == 3 + new.len()
                });
                assert!(made, "{what}: {}", shell.app().action_digest());
                assert_eq!(shell.app().undo_step_count(), undo_steps + 1, "{what}");
                let snapshot = shell.app().document_snapshot();
                for (id, (origin, size)) in new.iter().zip(shown) {
                    let (made_at, made_size) = shell.app().occurrence_box_geometry(id.0).unwrap();
                    assert!(
                        (made_at - origin).length() < 1e-6 && (made_size - size).length() < 1e-6,
                        "{what}: {id:?} at {made_at:?} instead of {origin:?}"
                    );
                    let parent = snapshot.occurrence(*id).unwrap().parent();
                    assert_eq!(parent, Some(GroupId(2)), "{what}");
                }
            }
        }
    }
}

#[test]
fn a_board_of_a_group_is_mirrored_across_the_clicked_face_or_away_from_it() {
    for (case, inner, outer, _) in placements() {
        for away_mm in [0.0, 10.0] {
            let what = format!("{case} away={away_mm}");
            let (_directory, mut shell, [p, ..]) = grouped(inner, outer);
            let (origin, size) = shell.app().occurrence_box_geometry(p.0).unwrap();
            select(&mut shell, &[p]);
            shell.press_key(Key::I);
            let middle = origin + size * 0.5;
            let top = at(&shell, middle.x, middle.y, origin.z + size.z);
            shell.move_pointer(top);
            if away_mm > 0.0 {
                shell.type_text("10");
                shell.press_key(Key::Enter);
            } else {
                shell.click_at(top);
            }
            let made = shell.wait_until(|shell| {
                shell.settle();
                shell.app().occurrence_count() == 4
            });
            assert!(made, "{what}: {}", shell.app().action_digest());
            let (copy, copy_size) = shell.app().occurrence_box_geometry(4).unwrap();
            // The mirror stands `away_mm` over the face, so the copy twice as far.
            let above = origin + Vec3::new(0.0, 0.0, size.z + 2.0 * away_mm);
            assert!((copy - above).length() < 1e-6, "{what}: {copy:?}");
            assert!((copy_size - size).length() < 1e-6, "{what}");
            let snapshot = shell.app().document_snapshot();
            let parent = snapshot.occurrence(OccurrenceId(4)).unwrap().parent();
            assert_eq!(parent, Some(GroupId(2)), "{what}");
        }
    }
}

/// The dashed box shows the copy of a turned board as it will stand, not a larger box around it.
#[test]
fn the_mirror_preview_of_a_turned_board_is_turned_with_it() {
    let (_directory, mut shell, [board, ..]) = grouped(turn(30.0), Transform::identity());
    select(&mut shell, &[board]);
    shell.press_key(Key::I);
    let top = top_of(&shell, board);
    shell.move_pointer(top);
    let [preview] = shell.app().mirror_preview_corners()[..] else {
        panic!("one box: {}", shell.app().action_digest())
    };
    for x in [0.0, 20.0] {
        for y in [0.0, 60.0] {
            for z in [40.0, 80.0] {
                let corner = turn(30.0).transform_point([x, y, z]).into();
                let nearest = preview.map(|point| (point - corner).length());
                let nearest = nearest.into_iter().fold(f64::INFINITY, f64::min);
                assert!(nearest < 1e-6, "{corner:?} is not in {preview:?}");
            }
        }
    }
}
