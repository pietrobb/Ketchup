//! Every way of copying takes whole groups with everything in them, and components: Move and
//! Rotate with Ctrl, Duplicate, the clipboard, Mirror and the patterns.
use crate::harness;
use crate::turned_group_ui::{mirror_x, turn};

use eframe::egui::{Key, Modifiers, Pos2};
use harness::{Shell, ctrl, shift};
use ketchup_app::AppCommand;
use ketchup_application::transforms::world_axis_rotation_transform;
use ketchup_interaction::Vec3;
use ketchup_model::{
    assembly_joint::{AssemblyJoint, AssemblyJointId, AssemblyJointKind},
    document::{
        CanonicalCommand, CommandBatch, DefinitionId, Dimension, DocumentStore, FeatureId,
        FeatureKind, GroupId, OccurrenceId, RuleProgramSource, Snapshot, TagId, Transform,
    },
    persistence,
};
use std::collections::BTreeSet;

const SIZE: [f64; 3] = [20.0, 60.0, 40.0];
/// The boards of the turned group "Frame"; 3 is hidden.
const FRAME: [u64; 4] = [1, 2, 3, 4];

fn moved(x: f64, y: f64, z: f64) -> Transform {
    Transform::from_translation(x, y, z).unwrap()
}

/// Boards 1 (plain) and 4 (tagged) in the turned group Frame with the mirrored group Inner in
/// it, which holds 2 (blue) and 3 (hidden); board 5 in the logical group Pair
/// of the group Other; board 6 on its own.
fn document() -> DocumentStore {
    let outline = [[0.0, 0.0], [20.0, 0.0], [20.0, 60.0], [0.0, 60.0]];
    let group = |id, name: &str, transform, parent: Option<u64>| CanonicalCommand::CreateGroup {
        id: GroupId(id),
        name: name.to_owned(),
        transform,
        parent: parent.map(GroupId),
    };
    let board = |id: u64, x, y, parent: Option<u64>| CanonicalCommand::CreateOccurrence {
        id: OccurrenceId(id),
        definition_id: DefinitionId(1),
        name: format!("Board {id}"),
        transform: moved(x, y, 0.0),
        parent: parent.map(GroupId),
        tags: (id == 4).then_some(TagId(1)).into_iter().collect(),
        visible: id != 3,
    };
    let commands = vec![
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
        CanonicalCommand::CreateTag {
            id: TagId(1),
            name: "Boards".to_owned(),
            visible: true,
        },
        group(11, "Frame", turn(30.0), None),
        group(
            12,
            "Inner",
            moved(0.0, 100.0, 0.0).compose(mirror_x()),
            Some(11),
        ),
        group(13, "Other", turn(90.0), None),
        group(14, "Pair", moved(0.0, 150.0, 0.0), Some(13)),
        CanonicalCommand::SetGroupLogical {
            id: GroupId(14),
            logical: true,
        },
        board(1, 0.0, 0.0, Some(11)),
        board(2, 0.0, 0.0, Some(12)),
        board(3, -60.0, 0.0, Some(12)),
        board(4, 60.0, 0.0, Some(11)),
        board(5, 0.0, 0.0, Some(14)),
        board(6, 200.0, 0.0, None),
        CanonicalCommand::SetOccurrenceColor {
            id: OccurrenceId(2),
            color: Some([12, 70, 220]),
        },
    ];
    let mut store = DocumentStore::default();
    store.apply_batch(&CommandBatch::new(commands)).unwrap();
    store
}

fn scene() -> (tempfile::TempDir, Shell) {
    opened(&document().current())
}

fn opened(snapshot: &Snapshot) -> (tempfile::TempDir, Shell) {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("copies.ketchup");
    persistence::save_atomic(&path, snapshot).unwrap();
    let mut shell = Shell::new();
    assert!(shell.app_mut().open_document_path(&path));
    shell.show_exact_parts(2);
    (directory, shell)
}

fn world(snapshot: &Snapshot, id: u64) -> Transform {
    snapshot
        .world_transform_for_occurrence(OccurrenceId(id))
        .unwrap()
}

/// The bounds of a board placed by `transform`.
fn bounds(transform: Transform) -> [Vec3; 2] {
    let corners = (0..8_usize).map(|corner| {
        let along = |axis: usize| {
            if corner >> axis & 1 == 1 {
                SIZE[axis]
            } else {
                0.0
            }
        };
        transform.transform_point([along(0), along(1), along(2)])
    });
    corners.fold(
        [Vec3::new(1e9, 1e9, 1e9), Vec3::new(-1e9, -1e9, -1e9)],
        |[low, high], [x, y, z]| {
            [
                Vec3::new(low.x.min(x), low.y.min(y), low.z.min(z)),
                Vec3::new(high.x.max(x), high.y.max(y), high.z.max(z)),
            ]
        },
    )
}

fn same_bounds(a: [Vec3; 2], b: [Vec3; 2]) -> bool {
    (a[0] - b[0]).length() < 1e-6 && (a[1] - b[1]).length() < 1e-6
}

fn top_of(shell: &Shell, id: u64) -> Pos2 {
    let [low, high] = bounds(world(&shell.app().document_snapshot(), id));
    let top = Vec3::new((low.x + high.x) * 0.5, (low.y + high.y) * 0.5, high.z);
    let point = shell.app().viewport_position(top).unwrap();
    assert!(shell.viewport_rect().contains(point), "board {id}");
    point
}

/// Clicks board `id`, which selects the outermost closed group it lies in.
fn pick(shell: &mut Shell, id: u64) {
    shell.press_key(Key::Space);
    shell.click_at(top_of(shell, id));
}

/// The groups board `id` lies in, the innermost first.
fn groups_of(snapshot: &Snapshot, id: u64) -> Vec<GroupId> {
    let parent = snapshot.occurrence(OccurrenceId(id)).unwrap().parent();
    std::iter::successors(parent, |id| snapshot.group(*id).unwrap().parent()).collect()
}

/// The document as it was, to compare the copies with.
struct Before {
    snapshot: Snapshot,
    digest: String,
    undo_steps: usize,
}

impl Before {
    fn of(shell: &Shell) -> Self {
        Self {
            snapshot: shell.app().document_snapshot(),
            digest: shell.app().canonical_digest(),
            undo_steps: shell.app().undo_step_count(),
        }
    }

    /// Asserts that `motions` each made one copy of every board of `originals`, with its
    /// groups, colour, tag and visibility, that nothing else changed, that the last (or, with
    /// `all`, every) copy is selected, and that one Undo takes it all back.
    fn assert_copied(
        &self,
        case: &str,
        shell: &mut Shell,
        originals: &[u64],
        motions: &[Transform],
        all: bool,
    ) {
        let after = shell.app().document_snapshot();
        let said = shell.app().action_digest().to_owned();
        for part in self.snapshot.occurrences() {
            assert_eq!(after.occurrence(part.id()), Some(part), "{case}: {said}");
        }
        let mut new: BTreeSet<_> = after
            .occurrences()
            .map(|part| part.id().0)
            .filter(|id| self.snapshot.occurrence(OccurrenceId(*id)).is_none())
            .collect();
        assert_eq!(new.len(), originals.len() * motions.len(), "{case}: {said}");
        let mut groups = BTreeSet::new();
        for (index, motion) in motions.iter().enumerate() {
            let mut parts = BTreeSet::new();
            for id in originals {
                let original = self.snapshot.occurrence(OccurrenceId(*id)).unwrap();
                let expected = bounds(motion.compose(world(&self.snapshot, *id)));
                let copy = new
                    .iter()
                    .copied()
                    .find(|copy| {
                        let part = after.occurrence(OccurrenceId(*copy)).unwrap();
                        same_bounds(bounds(world(&after, *copy)), expected)
                            && (part.color(), part.tags(), part.visible())
                                == (original.color(), original.tags(), original.visible())
                    })
                    .unwrap_or_else(|| panic!("{case}: no copy {index} of board {id}: {said}"));
                new.remove(&copy);
                if original.visible() {
                    parts.insert(OccurrenceId(copy));
                    let (origin, size) = shell.app().occurrence_box_geometry(copy).unwrap();
                    assert!(same_bounds([origin, origin + size], expected), "{case}");
                }
                let (from, to) = (groups_of(&self.snapshot, *id), groups_of(&after, copy));
                assert_eq!(from.len(), to.len(), "{case}: board {id}");
                for (from, to) in from.iter().zip(&to) {
                    let (from, to) = (after.group(*from).unwrap(), after.group(*to).unwrap());
                    assert_eq!(from.logical(), to.logical(), "{case}");
                    let base = from.name().split(' ').next().unwrap();
                    assert!(to.name().starts_with(base), "{case}: {:?}", to.name());
                    if self.snapshot.group(to.id()).is_none() {
                        groups.insert(to.id());
                    }
                }
            }
            let selected = shell.app().selected_paths();
            let copied = |id: &OccurrenceId| {
                selected.contains(&ketchup_model::document::InstancePath::root(*id))
            };
            if all || index + 1 == motions.len() {
                assert!(parts.iter().all(copied), "{case}: copy {index} is selected");
            } else {
                assert!(!parts.iter().any(copied), "{case}: copy {index}");
            }
        }
        // The hidden boards of a selected group are taken with it, not selected themselves.
        let shown = originals.iter().filter(|id| **id != 3).count();
        let selected = if all { motions.len() } else { 1 } * shown;
        assert_eq!(shell.app().selected_paths().len(), selected, "{case}");
        let added = after.groups().count() - self.snapshot.groups().count();
        assert_eq!(added, groups.len(), "{case}: no group is left empty");
        let picked = shell.app().selected_groups();
        assert!(!picked.is_empty() && picked.is_subset(&groups), "{case}");
        self.assert_undone(case, shell);
    }

    fn assert_undone(&self, case: &str, shell: &mut Shell) {
        assert_eq!(shell.app().undo_step_count(), self.undo_steps + 1, "{case}");
        shell.press_key(Key::Escape);
        shell.press_key(Key::Escape);
        shell.key(Key::Z, ctrl());
        assert_eq!(shell.app().canonical_digest(), self.digest, "{case}");
    }
}

pub(crate) fn enter(shell: &mut Shell, value: &str) {
    shell.type_text(value);
    shell.press_key(Key::Enter);
}

/// Ctrl pressed and let go while a gesture runs turns copying on.
pub(crate) fn tap_ctrl(shell: &mut Shell) {
    shell.set_modifiers(ctrl());
    shell.set_modifiers(Modifiers::NONE);
}

fn wait_for_boards(shell: &mut Shell, count: usize) {
    let made = shell.wait_until(|shell| {
        shell.settle();
        shell.app().occurrence_count() == count && !shell.app().exact_evaluation_running()
    });
    assert!(made, "{}", shell.app().action_digest());
}

#[test]
fn ctrl_move_copies_a_whole_group_and_typed_values_make_the_copies_again() {
    let (_directory, mut shell) = scene();
    let before = Before::of(&shell);
    pick(&mut shell, 1);
    assert_eq!(shell.app().selected_groups(), BTreeSet::from([GroupId(11)]));
    shell.click_command(AppCommand::Move);
    let start = top_of(&shell, 1);
    shell.click_at(start);
    tap_ctrl(&mut shell);
    assert!(shell.app().move_copy_mode_active());

    // The ghost shows every visible board of the group moved, and the group stays.
    shell.move_pointer(start + eframe::egui::vec2(60.0, 0.0));
    let ghost = shell.app().copy_preview_bounds();
    let shown = [1, 2, 4].map(|id| bounds(world(&before.snapshot, id)));
    assert_eq!(ghost.len(), shown.len());
    let way = ghost[0][0] - shown[0][0];
    assert!(way.length() > 1.0);
    for (ghost, shown) in ghost.iter().zip(&shown) {
        assert!(same_bounds(*ghost, [shown[0] + way, shown[1] + way]));
    }
    for id in [1, 2, 4] {
        let (origin, size) = shell.app().occurrence_box_geometry(id).unwrap();
        assert!(same_bounds(
            [origin, origin + size],
            bounds(world(&before.snapshot, id))
        ));
    }
    assert_eq!(shell.app().canonical_digest(), before.digest);

    enter(&mut shell, "300;0;0");
    assert_eq!(shell.app().occurrence_count(), 10);
    enter(&mut shell, "400");
    enter(&mut shell, "x3");
    let motions = [400.0, 800.0, 1200.0].map(|x| moved(x, 0.0, 0.0));
    before.assert_copied("Move x3", &mut shell, &FRAME, &motions, false);
}

#[test]
fn a_divided_copy_of_two_groups_and_a_board_keeps_each_whole() {
    let (_directory, mut shell) = scene();
    let before = Before::of(&shell);
    pick(&mut shell, 1);
    for id in [5, 6] {
        let top = top_of(&shell, id);
        shell.click_at_with(top, shift());
    }
    assert_eq!(shell.app().selected_groups().len(), 2);
    shell.click_command(AppCommand::Move);
    let start = top_of(&shell, 1);
    shell.click_at(start);
    tap_ctrl(&mut shell);
    enter(&mut shell, "0;600;0");
    enter(&mut shell, "/2");
    let motions = [300.0, 600.0].map(|y| moved(0.0, y, 0.0));
    before.assert_copied("Move /2", &mut shell, &[1, 2, 3, 4, 5, 6], &motions, false);
}

#[test]
fn rotate_with_ctrl_copies_a_whole_group_and_a_typed_angle_turns_the_copy_again() {
    let (_directory, mut shell) = scene();
    let before = Before::of(&shell);
    pick(&mut shell, 1);
    shell.click_command(AppCommand::Rotate);
    let start = top_of(&shell, 1);
    shell.click_at(start);
    tap_ctrl(&mut shell);
    assert!(shell.app().rotate_copy_mode_active());
    enter(&mut shell, "90");
    assert_eq!(shell.app().occurrence_count(), 10);
    enter(&mut shell, "40");
    // The group turns about its own middle, which the first board tells.
    let after = shell.app().document_snapshot();
    let copy = after
        .occurrences()
        .map(|part| part.id().0)
        .find(|id| *id > 6)
        .unwrap();
    let quarter = turn(40.0).compose(world(&before.snapshot, 1));
    let way: Vec<f64> = [3, 7, 11]
        .map(|index| world(&after, copy).matrix()[index] - quarter.matrix()[index])
        .into();
    let motion = moved(way[0], way[1], way[2]).compose(turn(40.0));
    assert!(way[2].abs() < 1e-6);
    before.assert_copied("Rotate", &mut shell, &FRAME, &[motion], false);
}

#[test]
fn duplicate_and_the_clipboard_copy_a_whole_group_beside_it() {
    let (_directory, mut shell) = scene();
    let before = Before::of(&shell);
    let beside = [moved(100.0, 100.0, 0.0)];
    pick(&mut shell, 1);
    shell.key(Key::D, ctrl());
    before.assert_copied("Duplicate", &mut shell, &FRAME, &beside, false);

    pick(&mut shell, 1);
    shell.click_menu_command("menu-edit", AppCommand::Copy);
    assert_eq!(shell.app().canonical_digest(), before.digest);
    shell.click_menu_command("menu-edit", AppCommand::Paste);
    before.assert_copied("Edit > Paste", &mut shell, &FRAME, &beside, false);
}

/// Pastes with a click where the first board of the group had its first corner, moved by
/// `way`.
fn paste_moved(shell: &mut Shell, text: &str, corner: Vec3, way: Vec3) {
    shell.native_paste_text(text);
    let target = shell.app().viewport_position(corner + way).unwrap();
    assert!(shell.viewport_rect().contains(target));
    shell.move_pointer(target);
    shell.click_at(target);
}

/// How the group lies in `after` to the group in `before`, from board 1 and its new copy.
fn motion_of_paste(before: &Snapshot, after: &Snapshot, copy: u64) -> Transform {
    let (from, to) = (world(before, 1), world(after, copy));
    let along = |index: usize| to.matrix()[index] - from.matrix()[index];
    let [x, y, z] = [3, 7, 11].map(along);
    moved(x, y, z)
}

#[test]
fn ctrl_v_places_a_copied_group_where_the_pointer_clicks() {
    let (_directory, mut shell) = scene();
    let before = Before::of(&shell);
    pick(&mut shell, 1);
    let text = shell.native_copy();
    let corner = Vec3::new(0.0, 0.0, 0.0);
    paste_moved(&mut shell, &text, corner, Vec3::new(-150.0, -150.0, 0.0));
    assert_eq!(
        shell.app().occurrence_count(),
        10,
        "{}",
        shell.app().action_digest()
    );
    let motion = motion_of_paste(&before.snapshot, &shell.app().document_snapshot(), 7);
    let [x, y, z] = [3, 7, 11].map(|index| motion.matrix()[index]);
    assert!((x + 150.0).abs() < 2.0 && (y + 150.0).abs() < 2.0 && z.abs() < 2.0);
    before.assert_copied("Ctrl+V", &mut shell, &FRAME, &[motion], false);
}

#[test]
fn a_cut_group_comes_back_whole_with_its_hidden_board() {
    let (_directory, mut shell) = scene();
    let before = Before::of(&shell);
    pick(&mut shell, 1);
    let text = shell.native_cut();
    let cut = shell.app().document_snapshot();
    let left: Vec<_> = cut.occurrences().map(|part| part.id().0).collect();
    assert_eq!(left, [5, 6], "{}", shell.app().action_digest());
    assert_eq!(cut.groups().count(), 2);
    before.assert_undone("Cut", &mut shell);

    pick(&mut shell, 1);
    let text_again = shell.native_cut();
    assert_ne!(text, text_again);
    let after_cut = Before::of(&shell);
    shell.click_menu_command("menu-edit", AppCommand::Paste);
    let pasted = shell.app().document_snapshot();
    assert_eq!(pasted.occurrences().count(), 6);
    let beside = moved(100.0, 100.0, 0.0);
    for id in FRAME {
        let expected = bounds(beside.compose(world(&before.snapshot, id)));
        let original = before.snapshot.occurrence(OccurrenceId(id)).unwrap();
        let found = pasted.occurrences().any(|part| {
            same_bounds(bounds(world(&pasted, part.id().0)), expected)
                && (part.color(), part.tags(), part.visible())
                    == (original.color(), original.tags(), original.visible())
        });
        assert!(found, "board {id}");
    }
    let names: BTreeSet<_> = pasted.groups().map(|group| group.name()).collect();
    assert_eq!(names, BTreeSet::from(["Frame", "Inner", "Other", "Pair"]));
    after_cut.assert_undone("Paste of a cut group", &mut shell);
}

/// R1223og-MV-15: the copy keeps what was copied. A board drawn later gets the number of the
/// deleted one and was pasted in its place.
#[test]
fn paste_gives_what_was_copied_after_it_was_deleted_and_its_number_taken() {
    let (_directory, mut shell) = scene();
    pick(&mut shell, 6);
    let text = shell.native_copy();
    shell.press_key(Key::Delete);
    assert!(shell.app_mut().create_box());
    let snapshot = shell.app().document_snapshot();
    let taken = snapshot.occurrence(OccurrenceId(6)).unwrap();
    assert_ne!(taken.definition_id(), DefinitionId(1), "another shape");

    let before = Before::of(&shell);
    shell.press_key(Key::Escape);
    let way = Vec3::new(-150.0, -150.0, 0.0);
    paste_moved(&mut shell, &text, Vec3::new(200.0, 0.0, 0.0), way);
    let after = shell.app().document_snapshot();
    let pasted = after
        .occurrences()
        .find(|part| before.snapshot.occurrence(part.id()).is_none())
        .unwrap_or_else(|| panic!("{}", shell.app().action_digest()));
    assert_eq!(pasted.definition_id(), DefinitionId(1));
    let [low, high] = bounds(world(&after, pasted.id().0));
    assert!(
        (low - Vec3::new(50.0, -150.0, 0.0)).length() < 3.0,
        "{low:?}"
    );
    assert!((high - low - Vec3::new(20.0, 60.0, 40.0)).length() < 1e-6);
    before.assert_undone("MV-15", &mut shell);
}

/// The system clipboard carries plain boards with their groups into another window.
#[test]
fn another_document_gets_the_boards_of_a_group_in_their_groups() {
    let (_directory, mut shell) = scene();
    pick(&mut shell, 1);
    let text = shell.native_copy();
    assert!(text.contains("\"groups\"") && text.contains("\"hidden\":true"));

    let mut other = Shell::new();
    let digest = other.app().canonical_digest();
    let steps = other.app().undo_step_count();
    other.native_paste_text(&text);
    other.click_at(other.top_face_centre(1));
    let after = other.app().document_snapshot();
    assert_eq!(
        after.occurrences().count(),
        5,
        "{}",
        other.app().action_digest()
    );
    let groups: Vec<_> = after
        .groups()
        .map(|group| (group.name(), group.logical(), group.parent()))
        .collect();
    let frame = after
        .groups()
        .find(|group| group.name() == "Frame")
        .unwrap();
    assert_eq!(
        groups,
        [("Frame", false, None), ("Inner", false, Some(frame.id()))]
    );
    assert_eq!(other.app().selected_groups(), BTreeSet::from([frame.id()]));
    let hidden = after.occurrences().filter(|part| !part.visible()).count();
    assert_eq!(hidden, 1);
    let blue = after
        .occurrences()
        .filter(|part| part.color() == Some([12, 70, 220]))
        .count();
    assert_eq!(blue, 1);
    // They lie to each other as in the first document.
    let source = shell.app().document_snapshot();
    let first = after
        .occurrences()
        .map(|part| part.id().0)
        .find(|id| *id > 1)
        .unwrap();
    let motion = motion_of_paste(&source, &after, first);
    for id in FRAME {
        let expected = bounds(motion.compose(world(&source, id)));
        assert!(
            after
                .occurrences()
                .any(|part| same_bounds(bounds(world(&after, part.id().0)), expected)),
            "board {id}"
        );
    }
    // A second paste numbers the groups, and each paste is one step back.
    other.native_paste_text(&text);
    other.click_at(other.top_face_centre(1));
    let names = other.app().document_snapshot();
    let names: BTreeSet<_> = names
        .groups()
        .map(|group| group.name().to_owned())
        .collect();
    assert!(
        names.contains("Frame 2") && names.contains("Inner 2"),
        "{names:?}"
    );
    assert_eq!(other.app().undo_step_count(), steps + 2);
    other.press_key(Key::Escape);
    other.key(Key::Z, ctrl());
    other.key(Key::Z, ctrl());
    assert_eq!(other.app().canonical_digest(), digest);

    // An older version wrote neither groups nor hidden parts; its text still pastes.
    let (prefix, json) = text.split_at(text.find('{').unwrap());
    let mut older: serde_json::Value = serde_json::from_str(json).unwrap();
    for part in older["Parts"].as_array_mut().unwrap() {
        let part = part.as_object_mut().unwrap();
        part.remove("groups");
        part.remove("hidden");
    }
    other.native_paste_text(&format!("{prefix}{older}"));
    other.click_at(other.top_face_centre(1));
    let after = other.app().document_snapshot();
    assert_eq!(
        (after.occurrences().count(), after.groups().count()),
        (5, 0)
    );
}

#[test]
fn mirror_copies_a_whole_group_across_the_clicked_face() {
    let (_directory, mut shell) = scene();
    let before = Before::of(&shell);
    pick(&mut shell, 1);
    shell.press_key(Key::I);
    let top = top_of(&shell, 1);
    shell.move_pointer(top);
    assert_eq!(shell.app().mirror_preview_corners().len(), 3);
    shell.click_at(top);
    wait_for_boards(&mut shell, 10);
    let mut matrix = *moved(0.0, 0.0, 80.0).matrix();
    matrix[10] = -1.0;
    let motion = Transform::from_matrix(matrix).unwrap();
    before.assert_copied("Mirror", &mut shell, &FRAME, &[motion], true);
}

#[test]
fn every_pattern_repeats_a_whole_group_where_its_preview_shows() {
    let quarter = |angle| {
        let zero = Vec3::new(0.0, 0.0, 0.0);
        world_axis_rotation_transform(zero, Vec3::new(0.0, 0.0, 1.0), angle).unwrap()
    };
    let cases = [
        (AppCommand::LinearPattern, vec![moved(100.0, 0.0, 0.0)]),
        (
            AppCommand::RectangularPattern,
            [(0.0, 100.0), (100.0, 0.0), (100.0, 100.0)]
                .map(|(x, y)| moved(x, y, 0.0))
                .into(),
        ),
        (
            AppCommand::CircularPattern,
            [90.0, 180.0, 270.0].map(quarter).into(),
        ),
    ];
    let (_directory, mut shell) = scene();
    for (command, motions) in cases {
        let case = format!("{command:?}");
        let before = Before::of(&shell);
        pick(&mut shell, 1);
        shell.click_menu_command("menu-model", command);
        shell.click_button_label("Preview");
        let ghost = shell.app().copy_preview_bounds();
        assert_eq!(ghost.len(), 3 * motions.len(), "{case}");
        for motion in &motions {
            for id in [1, 2, 4] {
                // The preview is the box along the axes, which holds the turned board.
                let expected = bounds(motion.compose(world(&before.snapshot, id)));
                let middle = (expected[0] + expected[1]) * 0.5;
                assert!(
                    ghost
                        .iter()
                        .any(|[low, high]| ((*low + *high) * 0.5 - middle).length() < 1e-6),
                    "{case}: board {id}"
                );
            }
        }
        shell.click_button_label("Create pattern");
        wait_for_boards(&mut shell, 6 + FRAME.len() * motions.len());
        before.assert_copied(&case, &mut shell, &FRAME, &motions, true);
    }
}

#[test]
fn a_pattern_past_the_limit_counts_the_boards_of_the_group_and_names_both_numbers() {
    let (_directory, mut shell) = scene();
    let before = Before::of(&shell);
    pick(&mut shell, 1);
    shell.click_command(AppCommand::Move);
    let start = top_of(&shell, 1);
    shell.click_at(start);
    tap_ctrl(&mut shell);
    enter(&mut shell, "300;0;0");
    let copied = shell.app().canonical_digest();
    enter(&mut shell, "x200");
    assert_eq!(shell.app().canonical_digest(), copied);
    let said = shell.app().action_digest();
    assert!(said.contains("800") && said.contains("512"), "{said}");
    before.assert_undone("limit", &mut shell);
}

/// Joints are set between two named parts, so the copies have none; the status line says how
/// many are missing, for a copy made at once and for one the model process plans.
#[test]
fn a_copy_says_how_many_joints_stayed_with_the_original() {
    let mut store = document();
    let joint = AssemblyJoint::new(
        AssemblyJointId(1),
        OccurrenceId(1),
        OccurrenceId(4),
        AssemblyJointKind::Fixed,
    );
    let batch = CommandBatch::new(vec![CanonicalCommand::CreateAssemblyJoint(joint)]);
    store.apply_batch(&batch).unwrap();
    let (_directory, mut shell) = opened(&store.current());
    let note = shell
        .catalog()
        .format("copy-joints-left", &[("count", "1".to_owned())].into());
    pick(&mut shell, 1);
    shell.key(Key::D, ctrl());
    assert_eq!(shell.app().occurrence_count(), 10);
    let said = shell.app().action_digest();
    assert!(said.contains(&note), "{said}");
    shell.key(Key::Z, ctrl());

    pick(&mut shell, 1);
    shell.click_menu_command("menu-model", AppCommand::LinearPattern);
    shell.click_button_label("Preview");
    shell.click_button_label("Create pattern");
    wait_for_boards(&mut shell, 10);
    let said = shell.app().action_digest();
    assert!(said.contains(&note), "{said}");
}

#[test]
fn a_component_is_copied_as_a_component_of_the_same_shape() {
    let (_directory, mut shell) = scene();
    shell.click_at(top_of(&shell, 1));
    shell.click_menu_command("menu-edit", AppCommand::Ungroup);
    pick(&mut shell, 1);
    let top = top_of(&shell, 4);
    shell.click_at_with(top, shift());
    shell.click_menu_command("menu-model", AppCommand::MakeComponent);
    let snapshot = shell.app().document_snapshot();
    let made = snapshot
        .occurrences()
        .find(|part| {
            let shape = snapshot.definition(part.definition_id()).unwrap();
            !shape.local_occurrence_ids().is_empty()
        })
        .unwrap_or_else(|| panic!("{}", shell.app().action_digest()));
    let before = Before::of(&shell);
    for (case, run) in [
        ("Ctrl+D", Key::D),
        ("Ctrl+C, Ctrl+V", Key::C),
        ("Mirror", Key::I),
    ] {
        shell.press_key(Key::Space);
        let [low, high] = [Vec3::new(0.0, 0.0, 40.0), Vec3::new(20.0, 60.0, 40.0)];
        let [x, y, z] = turn(30.0).transform_point(((low + high) * 0.5).to_array());
        let top = shell.app().viewport_position(Vec3::new(x, y, z)).unwrap();
        shell.click_at(top);
        match run {
            Key::D => shell.key(Key::D, ctrl()),
            Key::C => {
                let text = shell.native_copy();
                shell.native_paste_text(&text);
            }
            _ => {
                shell.press_key(Key::I);
                shell.click_at(top);
                wait_for_boards(&mut shell, before.snapshot.occurrences().count() + 1);
            }
        }
        let after = shell.app().document_snapshot();
        let copy = after
            .occurrences()
            .find(|part| before.snapshot.occurrence(part.id()).is_none())
            .unwrap_or_else(|| panic!("{case}: {}", shell.app().action_digest()));
        assert_eq!(copy.definition_id(), made.definition_id(), "{case}");
        let motion = if run == Key::I {
            let mut matrix = *moved(0.0, 0.0, 80.0).matrix();
            matrix[10] = -1.0;
            Transform::from_matrix(matrix).unwrap()
        } else {
            moved(100.0, 100.0, 0.0)
        };
        let expected = motion.compose(world(&before.snapshot, made.id().0));
        let placed = world(&after, copy.id().0);
        for (placed, expected) in placed.matrix().iter().zip(expected.matrix()) {
            assert!((placed - expected).abs() < 1e-6, "{case}: {placed:?}");
        }
        assert!(shell.app().occurrence_is_selected(copy.id()), "{case}");
        before.assert_undone(case, &mut shell);
    }
}

#[test]
fn a_group_copied_inside_an_open_group_stays_in_it() {
    let (_directory, mut shell) = scene();
    let before = Before::of(&shell);
    let inner = top_of(&shell, 2);
    shell.double_click_at(inner);
    assert_eq!(shell.app().edit_context_depth(), 1);
    shell.click_at(inner);
    assert_eq!(shell.app().selected_groups(), BTreeSet::from([GroupId(12)]));
    shell.key(Key::D, ctrl());
    let after = shell.app().document_snapshot();
    let copy = after
        .groups()
        .find(|group| before.snapshot.group(group.id()).is_none())
        .unwrap_or_else(|| panic!("{}", shell.app().action_digest()));
    assert_eq!(copy.parent(), Some(GroupId(11)));
    assert_eq!(shell.app().edit_context_depth(), 1, "the group stays open");
    let beside = [moved(100.0, 100.0, 0.0)];
    // Its boards lie two groups deep, as the originals do.
    before.assert_copied("Ctrl+D inside", &mut shell, &[2, 3], &beside, false);
}

/// Inside an open component Ctrl has nothing to leave a copy of: the board stays, and the
/// window says what to do instead.
#[test]
fn ctrl_over_a_board_of_an_open_component_moves_nothing_and_says_why() {
    let (_directory, mut shell) = scene();
    pick(&mut shell, 1);
    shell.click_menu_command("menu-model", AppCommand::MakeComponent);
    let made = Before::of(&shell);
    shell.press_key(Key::Space);
    let [x, y, z] = turn(30.0).transform_point([10.0, 30.0, 40.0]);
    let top = shell.app().viewport_position(Vec3::new(x, y, z)).unwrap();
    shell.double_click_at(top);
    assert_eq!(
        shell.app().edit_context_depth(),
        1,
        "{}",
        shell.app().action_digest()
    );
    shell.click_at(top);
    assert_eq!(shell.app().selected_occurrence_count(), 1);
    let said = shell.catalog().text("command-unavailable-open-component");
    for tool in [AppCommand::Move, AppCommand::Rotate] {
        shell.click_command(tool);
        shell.click_at_with(top, ctrl());
        assert_eq!(shell.app().action_digest(), said, "{tool:?}");
        assert!(!shell.app().transform_gesture_active(), "{tool:?}");
        shell.press_key(Key::Escape);
    }
    // Ctrl held only at the second click.
    shell.click_command(AppCommand::Move);
    shell.click_at(top);
    let target = top + eframe::egui::vec2(50.0, 0.0);
    shell.move_pointer(target);
    shell.click_at_with(target, ctrl());
    assert_eq!(shell.app().action_digest(), said);
    assert_eq!(shell.app().canonical_digest(), made.digest);
}

/// A copy made with the window is no line of the program, so it detaches with the notice;
/// Mirror is one, and its group is written with it.
#[test]
fn copying_a_group_of_a_program_detaches_it_and_mirroring_keeps_it() {
    let source = "a = box(\"a\", (20, 60, 40), at=(0, 0, 0))\n\
                  b = box(\"b\", (20, 60, 40), at=(60, 0, 0))\n\
                  group(\"pair\", [a, b])\n";
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("program.ketchup");
    let mut session =
        ketchup_application::DocumentSession::new(ketchup_application::SessionSettings::default());
    let program = RuleProgramSource {
        variants: Default::default(),
        file_name: "pair.star".into(),
        source: source.into(),
        overrides: Default::default(),
    };
    session.apply_rule_program(program, false).unwrap();
    session
        .save(&path, ketchup_application::SaveOptions { overwrite: true })
        .unwrap();
    let mut shell = Shell::new();
    assert!(shell.app_mut().open_document_path(&path));
    shell.show_exact_parts(2);
    // The program as the saved document holds it, read from a copy of the file: the window
    // keeps its own locked.
    let written = |shell: &mut Shell| {
        shell.key(Key::S, ctrl());
        assert!(shell.wait_until(|shell| {
            shell.step();
            !shell.app().is_dirty()
        }));
        let read = directory.path().join("read.ketchup");
        std::fs::copy(&path, &read).unwrap();
        let settings = ketchup_application::SessionSettings::default();
        let saved = ketchup_application::DocumentSession::open(&read, settings).unwrap();
        saved.rule_program().map(|program| program.source.clone())
    };
    let before = Before::of(&shell);
    let boards: Vec<_> = before
        .snapshot
        .occurrences()
        .map(|part| part.id().0)
        .collect();

    pick(&mut shell, boards[0]);
    shell.press_key(Key::I);
    let top = top_of(&shell, boards[0]);
    shell.move_pointer(top);
    shell.click_at(top);
    wait_for_boards(&mut shell, 4);
    let program = written(&mut shell).unwrap_or_else(|| panic!("{}", shell.app().action_digest()));
    assert!(program.starts_with(source), "{program}");
    assert!(program.contains("group(\"pair mirrored\""), "{program}");
    let mirrored = shell.app().selected_groups();
    let snapshot = shell.app().document_snapshot();
    let names: Vec<_> = mirrored
        .iter()
        .map(|id| snapshot.group(*id).unwrap().name())
        .collect();
    assert_eq!(names, ["pair mirrored"]);
    before.assert_undone("Mirror", &mut shell);

    pick(&mut shell, boards[0]);
    shell.key(Key::D, ctrl());
    assert_eq!(shell.app().occurrence_count(), 4);
    assert!(written(&mut shell).is_none());
    assert!(shell.paints_text(&shell.catalog().text("program-detached-title")));
    assert_eq!(shell.app().selected_groups().len(), 1);
    assert_eq!(shell.app().undo_step_count(), before.undo_steps + 1);
    shell.app_mut().undo();
    assert_eq!(written(&mut shell).as_deref(), Some(source));
}

/// The document of [`scene`] with a contact joint in the Frame, one of its boards on the
/// ground, and names of the user's own.
fn jointed() -> (tempfile::TempDir, Shell) {
    let mut store = document();
    let joint = ketchup_model::document::ContactJoint {
        name: "dowel".to_owned(),
        parts: [1, 4].map(|id| ketchup_model::document::InstancePath::root(OccurrenceId(id))),
        max_gap_mm: 0.5,
        fastens: true,
    };
    let batch = CommandBatch::new(vec![
        CanonicalCommand::SetContactJoints {
            joints: vec![joint],
        },
        CanonicalCommand::SetOccurrenceGrounded {
            id: OccurrenceId(1),
            grounded: true,
        },
        CanonicalCommand::RenameEntity {
            id: OccurrenceId(4),
            name: "Left door".to_owned(),
        },
    ]);
    store.apply_batch(&batch).unwrap();
    opened(&store.current())
}

/// What a cut takes away for good is said when it is cut, and the names
/// of the parts come back.
#[test]
fn a_cut_names_what_paste_will_not_bring_back_and_paste_keeps_the_names() {
    let (_directory, mut shell) = jointed();
    let before = Before::of(&shell);
    pick(&mut shell, 1);
    let _text = shell.native_cut();
    assert_eq!(shell.app().document_snapshot().contact_joints().len(), 0);
    let said = shell.app().action_digest().to_owned();
    let count = |key: &str| {
        let count = [("count", "1".to_owned())].into();
        shell.catalog().format(key, &count)
    };
    for key in ["cut-lost-joints", "cut-lost-grounding"] {
        assert!(said.contains(&count(key)), "{said}");
    }
    assert!(!said.contains(&count("cut-lost-categories")), "{said}");
    shell.click_menu_command("menu-edit", AppCommand::Paste);
    let names = |snapshot: &Snapshot| {
        (snapshot.occurrences())
            .map(|part| part.name().to_owned())
            .collect::<BTreeSet<_>>()
    };
    assert_eq!(
        names(&shell.app().document_snapshot()),
        names(&before.snapshot)
    );

    // Nothing is lost with the loose board, and nothing is said.
    pick(&mut shell, 6);
    let _text = shell.native_cut();
    let said = shell.app().action_digest();
    let lost = shell
        .catalog()
        .format("cut-lost", &[("what", String::new())].into());
    assert!(!said.contains(lost.trim()), "{said}");
}

/// Into another document too.
#[test]
fn another_document_gets_the_names_the_user_gave() {
    let (_directory, mut shell) = jointed();
    pick(&mut shell, 1);
    let text = shell.native_copy();
    let mut other = Shell::new();
    for _ in 0..2 {
        other.native_paste_text(&text);
        other.click_at(other.top_face_centre(1));
    }
    let after = other.app().document_snapshot();
    let names: BTreeSet<_> = after.occurrences().map(|part| part.name()).collect();
    assert!(
        names.contains("Left door") && names.contains("Left door 2"),
        "{names:?}"
    );
    assert_eq!(names.len(), after.occurrences().count());
}

/// A hidden part of a clipboard text from outside is held to the same limits.
#[test]
fn a_hidden_part_too_far_away_is_not_pasted() {
    let (_directory, mut shell) = scene();
    pick(&mut shell, 1);
    let text = shell.native_copy();
    let (prefix, json) = text.split_at(text.find('{').unwrap());
    let mut far: serde_json::Value = serde_json::from_str(json).unwrap();
    let hidden = far["Parts"].as_array_mut().unwrap().iter_mut();
    for part in hidden.filter(|part| part["hidden"] == true) {
        part["matrix"][3] = 1.0e15.into();
    }
    let mut other = Shell::new();
    let digest = other.app().canonical_digest();
    other.native_paste_text(&format!("{prefix}{far}"));
    let said = other.catalog().text("digest-clipboard-unsupported");
    assert_eq!(other.app().action_digest(), said);
    other.click_at(other.top_face_centre(1));
    assert_eq!(other.app().canonical_digest(), digest);
}

/// The point clicked is marked on an edge of a board outside the open group, which lies on
/// the board that is moved. The tool used to say that it must start on a part.
#[test]
fn a_board_of_an_open_group_is_taken_beside_the_edge_of_what_lies_on_it() {
    let mut store = document();
    let on_top = CanonicalCommand::CreateOccurrence {
        id: OccurrenceId(7),
        definition_id: DefinitionId(1),
        name: "On top".to_owned(),
        transform: turn(30.0).compose(moved(0.0, 32.0, 40.0)),
        parent: None,
        tags: BTreeSet::new(),
        visible: true,
    };
    store.apply_batch(&CommandBatch::new(vec![on_top])).unwrap();
    for tool in [AppCommand::Move, AppCommand::Rotate] {
        let (_directory, mut shell) = opened(&store.current());
        let on_board = |shell: &Shell, y: f64| {
            let [x, y, z] = turn(30.0).transform_point([10.0, y, 40.0]);
            shell.app().viewport_position(Vec3::new(x, y, z)).unwrap()
        };
        let free = on_board(&shell, 10.0);
        shell.double_click_at(free);
        assert_eq!(shell.app().edit_context_depth(), 1);
        shell.click_at(free);
        let board = ketchup_model::document::InstancePath::root(OccurrenceId(1));
        assert_eq!(shell.app().selected_paths(), BTreeSet::from([board]));
        shell.click_command(tool);
        let edge = on_board(&shell, 31.5);
        shell.click_at(edge);
        tap_ctrl(&mut shell);
        assert!(
            shell.app().move_copy_mode_active() || shell.app().rotate_copy_mode_active(),
            "{tool:?}: {}",
            shell.app().action_digest()
        );
        enter(
            &mut shell,
            if tool == AppCommand::Move {
                "0;0;300"
            } else {
                "90"
            },
        );
        let after = shell.app().document_snapshot();
        assert_eq!(after.occurrences().count(), 8);
        let copy = after.occurrences().last().unwrap();
        assert_eq!(copy.parent(), Some(GroupId(11)), "{tool:?}");
    }
}

/// The layer that hides a board does not go to another document, so the board is hidden there
/// itself instead of turning up.
#[test]
fn a_board_hidden_by_its_layer_stays_hidden_in_another_document() {
    let mut store = document();
    let off = CanonicalCommand::SetTagVisibility {
        id: TagId(1),
        visible: false,
    };
    store.apply_batch(&CommandBatch::new(vec![off])).unwrap();
    let (_directory, mut shell) = opened(&store.current());
    pick(&mut shell, 1);
    let text = shell.native_copy();
    let mut other = Shell::new();
    other.native_paste_text(&text);
    other.click_at(other.top_face_centre(1));
    let after = other.app().document_snapshot();
    let hidden = |name: &str| {
        let part = after.occurrences().find(|part| part.name() == name);
        !part.unwrap().visible()
    };
    let boards = ["Board 1", "Board 2", "Board 3", "Board 4"].map(hidden);
    assert_eq!(boards, [false, false, true, true]);
}

/// Whatever keeps a part from being cut is said in the words of the window.
#[test]
fn a_cut_a_production_code_stands_in_the_way_of_names_the_part_and_the_code() {
    let mut store = document();
    let coded = CanonicalCommand::SetProductionCode {
        instance_path: ketchup_model::document::InstancePath::root(OccurrenceId(4)),
        code: Some("P-17".to_owned()),
    };
    store.apply_batch(&CommandBatch::new(vec![coded])).unwrap();
    let (_directory, mut shell) = opened(&store.current());
    let digest = shell.app().canonical_digest();
    pick(&mut shell, 1);
    shell.click_menu_command("menu-edit", AppCommand::Cut);
    assert_eq!(shell.app().canonical_digest(), digest);
    let holder = [
        ("part", "Board 4".to_owned()),
        ("holder", "P-17".to_owned()),
    ];
    let said = shell
        .catalog()
        .format("component-held-code", &holder.into());
    assert_eq!(shell.app().action_digest(), said);
}
