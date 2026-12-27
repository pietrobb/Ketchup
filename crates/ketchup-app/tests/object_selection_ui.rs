//! Groups and components as objects in the window: a click picks the outermost one, a double
//! click opens one level, and every command takes the whole object.

use crate::harness;

use eframe::egui::{Key, Modifiers, Pos2};
use harness::{Shell, ctrl, ctrl_shift, shift};
use ketchup_app::AppCommand;
use ketchup_interaction::Vec3;
use ketchup_model::{
    document::{
        CanonicalCommand, CommandBatch, DefinitionId, Dimension, DocumentStore, FeatureId,
        FeatureKind, GroupId, InstancePath, InstancePathStep, LocalGroupId, LocalGroupKey,
        LocalOccurrenceId, LocalOccurrenceKey, OccurrenceId, Snapshot, Transform,
    },
    persistence,
};
use std::collections::BTreeSet;

pub(crate) const BOARD: DefinitionId = DefinitionId(1);
pub(crate) const CABINET: DefinitionId = DefinitionId(2);
pub(crate) const OUTER: GroupId = GroupId(1);
pub(crate) const INNER: GroupId = GroupId(2);
pub(crate) const LOGICAL: GroupId = GroupId(3);
pub(crate) const HOLDER: GroupId = GroupId(4);
/// The height of a board, which is 20 by 40 mm in plan.
pub(crate) const HEIGHT: f64 = 30.0;

pub(crate) fn root(id: u64) -> InstancePath {
    InstancePath::root(OccurrenceId(id))
}

/// The board of the cabinet `id` that stands loose in it.
pub(crate) fn side(id: u64) -> InstancePath {
    root(id).with_step(InstancePathStep::Occurrence(LocalOccurrenceId(1)))
}

/// The board of the cabinet `id` that stands in its group of doors.
pub(crate) fn door(id: u64) -> InstancePath {
    root(id)
        .with_step(InstancePathStep::Group(LocalGroupId(5)))
        .with_step(InstancePathStep::Occurrence(LocalOccurrenceId(2)))
}

pub(crate) fn shifted(x: f64, y: f64) -> Transform {
    Transform::from_translation(x, y, 0.0).unwrap()
}

pub(crate) fn part(
    id: u64,
    definition_id: DefinitionId,
    at: [f64; 2],
    parent: Option<GroupId>,
) -> CanonicalCommand {
    CanonicalCommand::CreateOccurrence {
        id: OccurrenceId(id),
        definition_id,
        name: format!("Part {id}"),
        transform: shifted(at[0], at[1]),
        parent,
        tags: Default::default(),
        visible: true,
    }
}

pub(crate) fn group(id: GroupId, name: &str, parent: Option<GroupId>) -> CanonicalCommand {
    CanonicalCommand::CreateGroup {
        id,
        name: name.to_owned(),
        transform: Transform::identity(),
        parent,
    }
}

/// Boards 10, 11 in the inner group and 12 beside it in the outer one, 13 in a logical
/// group, 14 loose, the cabinet 20 loose and its second copy 21 in a group.
fn scene() -> Vec<CanonicalCommand> {
    let outline = [[0.0, 0.0], [20.0, 0.0], [20.0, 40.0], [0.0, 40.0]];
    let local = |id, parent, x| CanonicalCommand::CreateLocalOccurrence {
        key: LocalOccurrenceKey {
            definition_id: CABINET,
            local_id: LocalOccurrenceId(id),
        },
        definition_id: BOARD,
        name: format!("Board {id}"),
        transform: shifted(x, 0.0),
        parent,
        tags: Default::default(),
        visible: true,
    };
    vec![
        CanonicalCommand::CreateDefinition {
            id: BOARD,
            name: "Board".to_owned(),
        },
        CanonicalCommand::CreateFeature {
            id: FeatureId(1),
            definition_id: BOARD,
            name: "Profile".to_owned(),
            kind: FeatureKind::polygon(&outline),
        },
        CanonicalCommand::CreateFeature {
            id: FeatureId(2),
            definition_id: BOARD,
            name: "Extrusion".to_owned(),
            kind: FeatureKind::extrusion(FeatureId(1), Dimension::new("30", HEIGHT).unwrap()),
        },
        CanonicalCommand::CreateDefinition {
            id: CABINET,
            name: "Cabinet".to_owned(),
        },
        CanonicalCommand::CreateLocalGroup {
            key: LocalGroupKey {
                definition_id: CABINET,
                local_id: LocalGroupId(5),
            },
            name: "Doors".to_owned(),
            transform: shifted(40.0, 0.0),
            parent: None,
        },
        local(1, None, 0.0),
        local(2, Some(LocalGroupId(5)), 0.0),
        group(OUTER, "Outer", None),
        group(INNER, "Inner", Some(OUTER)),
        group(LOGICAL, "Pod", None),
        CanonicalCommand::SetGroupLogical {
            id: LOGICAL,
            logical: true,
        },
        group(HOLDER, "Holder", None),
        part(10, BOARD, [0.0, 0.0], Some(INNER)),
        part(11, BOARD, [40.0, 0.0], Some(INNER)),
        part(12, BOARD, [80.0, 0.0], Some(OUTER)),
        part(13, BOARD, [140.0, 0.0], Some(LOGICAL)),
        part(14, BOARD, [200.0, 0.0], None),
        part(20, CABINET, [0.0, 100.0], None),
        part(21, CABINET, [140.0, 100.0], Some(HOLDER)),
    ]
}

pub(crate) struct Scene {
    pub(crate) shell: Shell,
    _directory: tempfile::TempDir,
}

impl std::ops::Deref for Scene {
    type Target = Shell;
    fn deref(&self) -> &Shell {
        &self.shell
    }
}

impl std::ops::DerefMut for Scene {
    fn deref_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
}

impl Scene {
    pub(crate) fn new(exact_faces: bool) -> Self {
        Self::with(exact_faces, Vec::new())
    }

    /// The scene after `more`.
    pub(crate) fn with(exact_faces: bool, more: Vec<CanonicalCommand>) -> Self {
        let mut store = DocumentStore::default();
        store.apply_batch(&CommandBatch::new(scene())).unwrap();
        if !more.is_empty() {
            store.apply_batch(&CommandBatch::new(more)).unwrap();
        }
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("objects.ketchup");
        persistence::save_atomic(&path, &store.current()).unwrap();
        let mut shell = Shell::new();
        assert!(shell.app_mut().open_document_path(&path));
        if exact_faces {
            shell.show_exact_parts(2);
        } else {
            shell.click_menu_command("menu-view", AppCommand::ZoomFit);
            shell.key(Key::Minus, ctrl());
            shell.key(Key::Minus, ctrl());
        }
        shell.click_menu_command("menu-view", AppCommand::ViewTop);
        Self {
            shell,
            _directory: directory,
        }
    }

    pub(crate) fn snapshot(&self) -> Snapshot {
        self.app().document_snapshot()
    }

    /// The middle of the top of the board at `path`.
    pub(crate) fn top(&self, path: &InstancePath) -> Pos2 {
        let placed = self.snapshot().resolve_instance_path(path).unwrap();
        let m = *placed.world_transform.matrix();
        self.point(m[3] + 10.0, m[7] + 20.0)
    }

    pub(crate) fn point(&self, x: f64, y: f64) -> Pos2 {
        let at = self
            .app()
            .viewport_position(Vec3::new(x, y, HEIGHT))
            .unwrap();
        assert!(
            self.viewport_rect().contains(at),
            "({x}, {y}) is out of view"
        );
        at
    }

    pub(crate) fn click(&mut self, path: &InstancePath, held: Modifiers) {
        let at = self.top(path);
        self.click_at_with(at, held);
    }

    pub(crate) fn open(&mut self, path: &InstancePath) {
        let at = self.top(path);
        self.double_click_at(at);
    }

    /// The names of the open groups and components, from the outside in.
    pub(crate) fn open_path(&self) -> String {
        self.app().edit_context_names().join(" › ")
    }

    pub(crate) fn groups(&self) -> Vec<GroupId> {
        self.app().selected_groups().into_iter().collect()
    }

    pub(crate) fn selected(&self) -> BTreeSet<InstancePath> {
        self.app().selected_paths()
    }

    /// Where the board at `path` stands.
    pub(crate) fn place(&self, path: &InstancePath) -> [f64; 2] {
        let placed = self.snapshot().resolve_instance_path(path).unwrap();
        let m = *placed.world_transform.matrix();
        [m[3], m[7]]
    }

    pub(crate) fn color(&self, path: &InstancePath) -> Option<[u8; 3]> {
        (self.snapshot().scene_query().into_iter())
            .find(|part| part.instance_path == *path)
            .unwrap()
            .color
    }

    pub(crate) fn visible(&self, path: &InstancePath) -> bool {
        (self.snapshot().scene_query().into_iter())
            .any(|part| part.instance_path == *path && part.visible)
    }
}

pub(crate) fn paths<const N: usize>(ids: [u64; N]) -> BTreeSet<InstancePath> {
    ids.into_iter().map(root).collect()
}

#[test]
fn a_click_picks_the_outermost_object_with_and_without_exact_faces() {
    for exact_faces in [false, true] {
        let mut scene = Scene::new(exact_faces);
        for part in [10, 12] {
            scene.click(&root(part), Modifiers::NONE);
            assert_eq!(scene.groups(), [OUTER], "exact faces {exact_faces}");
            assert_eq!(scene.selected(), paths([10, 11, 12]));
        }
        // Boards of the cabinet pick it as one part of the document.
        for board in [side(20), door(20)] {
            scene.click(&board, Modifiers::NONE);
            assert_eq!(scene.groups(), []);
            assert_eq!(scene.selected(), paths([20]), "exact faces {exact_faces}");
        }
        scene.click(&door(21), Modifiers::NONE);
        assert_eq!(scene.groups(), [HOLDER], "a component in a group");
        // A logical group is seen through; its Outliner row picks it.
        scene.click(&root(13), Modifiers::NONE);
        assert_eq!((scene.groups(), scene.selected()), (vec![], paths([13])));
        scene.click_row("▸ Pod    1 member");
        assert_eq!(scene.groups(), [LOGICAL]);
        let empty = scene.point(110.0, 70.0);
        scene.click_at(empty);
        assert!(scene.selected().is_empty() && scene.groups().is_empty());
    }
}

#[test]
fn shift_adds_and_takes_away_whole_objects() {
    for exact_faces in [false, true] {
        let mut scene = Scene::new(exact_faces);
        scene.click(&root(10), Modifiers::NONE);
        scene.click(&side(21), shift());
        scene.click(&root(14), shift());
        scene.click(&side(20), shift());
        assert_eq!(scene.groups(), [OUTER, HOLDER]);
        assert_eq!(scene.selected(), paths([10, 11, 12, 14, 20, 21]));
        // Another part of the same group takes the group away.
        scene.click(&root(12), shift());
        assert_eq!(scene.groups(), [HOLDER]);
        assert_eq!(scene.selected(), paths([14, 20, 21]));
        scene.click(&door(20), shift());
        assert_eq!(scene.selected(), paths([14, 21]));
        scene.click(&root(14), shift());
        assert_eq!(scene.selected(), paths([21]), "exact faces {exact_faces}");
    }
}

/// Review 2026-12-23 og, SE-12: Shift and a click on a second group of meshes keeps the first.
#[test]
fn shift_adds_a_second_group_of_meshes() {
    let mesh = DefinitionId(60);
    let (first, second) = (GroupId(60), GroupId(61));
    let mut more = crate::selection_window_ui::mesh_board();
    more.extend([
        group(first, "First", None),
        group(second, "Second", None),
        part(62, mesh, [300.0, 0.0], Some(first)),
        part(63, mesh, [340.0, 0.0], Some(first)),
        part(64, mesh, [300.0, 100.0], Some(second)),
        part(65, mesh, [340.0, 100.0], Some(second)),
    ]);
    for exact_faces in [false, true] {
        let mut scene = Scene::with(exact_faces, more.clone());
        scene.click(&root(62), Modifiers::NONE);
        assert_eq!(scene.groups(), [first]);
        scene.click(&root(65), shift());
        assert_eq!(scene.groups(), [first, second]);
        assert_eq!(scene.selected(), paths([62, 63, 64, 65]));
        scene.click(&root(63), shift());
        assert_eq!(scene.groups(), [second], "exact faces {exact_faces}");
    }
}

#[test]
fn a_double_click_opens_one_level_and_esc_leaves_one() {
    let mut scene = Scene::new(true);
    scene.open(&root(10));
    assert_eq!(scene.open_path(), "Outer");
    scene.click(&root(12), Modifiers::NONE);
    assert_eq!(scene.selected(), paths([12]), "a part of the open group");
    scene.click(&root(11), Modifiers::NONE);
    assert_eq!(scene.groups(), [INNER]);
    scene.open(&root(11));
    assert_eq!(scene.open_path(), "Outer › Inner");
    scene.click(&root(11), Modifiers::NONE);
    assert_eq!((scene.groups(), scene.selected()), (vec![], paths([11])));
    scene.open(&root(11));
    assert_eq!(scene.app().edit_context_depth(), 3, "the shape of the part");
    for depth in [2, 1, 0] {
        scene.key(Key::Escape, Modifiers::NONE);
        assert_eq!(scene.app().edit_context_depth(), depth);
    }

    // Group, component, its own group, the part in it.
    scene.open(&door(21));
    assert_eq!(scene.open_path(), "Holder");
    scene.click(&door(21), Modifiers::NONE);
    assert_eq!(scene.selected(), paths([21]));
    scene.open(&door(21));
    assert_eq!(scene.open_path(), "Holder › Cabinet");
    scene.click(&side(21), Modifiers::NONE);
    assert_eq!(scene.selected(), BTreeSet::from([side(21)]));
    scene.open(&door(21));
    assert_eq!(scene.open_path(), "Holder › Cabinet › Doors");
    scene.click(&door(21), Modifiers::NONE);
    assert_eq!(scene.selected(), BTreeSet::from([door(21)]));
    scene.open(&door(21));
    assert_eq!(scene.app().edit_context_depth(), 4);
}

#[test]
fn a_component_lights_up_and_is_named_under_the_pointer() {
    let mut scene = Scene::new(true);
    for (board, name) in [
        (door(20), "Component “Cabinet”"),
        (door(21), "Group “Holder”"),
        (root(10), "Group “Outer”"),
    ] {
        let at = scene.top(&board);
        scene.hover(at);
        assert!(scene.paints_text(name), "{name} is not named at {board:?}");
    }
    let at = scene.top(&root(14));
    scene.hover(at);
    assert!(!scene.paints_text("Group “Outer”"));
    scene.click(&door(20), Modifiers::NONE);
    assert_eq!(scene.app().selected_occurrence_count(), 1);
    // Both boards of the cabinet are lit, those of its other copy are not.
    assert_eq!(
        scene.app().lit_paths(),
        BTreeSet::from([root(20), side(20), door(20)])
    );
}

#[test]
fn a_window_takes_objects_from_the_left_whole_and_from_the_right_touched() {
    let mut scene = Scene::new(true);
    // Only two of the three boards of the outer group.
    let (low, high) = (scene.point(-5.0, -5.0), scene.point(65.0, 45.0));
    scene.drag(low, high);
    assert!(scene.selected().is_empty(), "{:?}", scene.selected());
    scene.drag(high, low);
    assert_eq!(scene.groups(), [OUTER]);
    // The cabinet whole, then touched at one board.
    let (low, high) = (scene.point(-5.0, 95.0), scene.point(65.0, 145.0));
    scene.drag(low, high);
    assert_eq!((scene.groups(), scene.selected()), (vec![], paths([20])));
    let (low, high) = (scene.point(-5.0, 95.0), scene.point(15.0, 145.0));
    scene.drag(low, high);
    assert!(scene.selected().is_empty());
    scene.drag(high, low);
    assert_eq!(scene.selected(), paths([20]));
    scene.key(Key::Escape, Modifiers::NONE);
    scene.key(Key::A, ctrl());
    assert_eq!(scene.groups(), [OUTER, HOLDER]);
    assert_eq!(scene.selected(), paths([10, 11, 12, 13, 14, 20, 21]));
}

#[test]
fn several_objects_move_together_with_a_preview_of_every_part() {
    let mut scene = Scene::new(true);
    scene.click(&root(10), Modifiers::NONE);
    scene.click(&door(20), shift());
    scene.click(&root(14), shift());
    let boards = [root(10), root(11), root(12), root(14), side(20), door(20)];
    let before = boards.clone().map(|board| scene.place(&board));
    let still = [root(13), side(21)].map(|board| scene.place(&board));
    let undo = scene.app().undo_step_count();
    scene.click_command(AppCommand::Move);
    let (from, to) = (scene.top(&door(20)), scene.point(70.0, 220.0));
    let mut previews = BTreeSet::new();
    scene.shell.drag_observing(from, to, |app| {
        previews.insert(app.previewed_paths().len());
    });
    assert!(
        previews.contains(&(boards.len() + 1)),
        "the boards and the cabinet itself are previewed: {previews:?}"
    );
    let after = boards.clone().map(|board| scene.place(&board));
    let moved: Vec<_> = (before.iter().zip(after))
        .map(|(old, new)| [new[0] - old[0], new[1] - old[1]])
        .collect();
    assert!(moved[0][1] > 50.0, "{moved:?}");
    assert!(
        moved
            .iter()
            .all(|way| (way[0] - moved[0][0]).abs() < 1e-6 && (way[1] - moved[0][1]).abs() < 1e-6),
        "{moved:?}"
    );
    assert_eq!([root(13), side(21)].map(|board| scene.place(&board)), still);
    assert_eq!(scene.groups(), [OUTER], "the selection stays");
    assert_eq!(scene.selected(), paths([10, 11, 12, 14, 20]));
    assert_eq!(scene.app().undo_step_count(), undo + 1);
    scene.key(Key::Z, ctrl());
    assert_eq!(boards.map(|board| scene.place(&board)), before);
}

/// Every command that takes the selection takes a component as one part.
#[test]
fn a_component_is_coloured_hidden_and_deleted_as_one_object() {
    let mut scene = Scene::new(true);
    scene.click(&door(20), Modifiers::NONE);
    assert!(
        scene
            .app_mut()
            .set_selected_occurrence_color(Some([200, 40, 40]))
    );
    assert_eq!(scene.color(&door(20)), Some([200, 40, 40]));
    assert_eq!(scene.color(&door(21)), None, "the other copy keeps its own");
    scene.click_menu_command("menu-view", AppCommand::Hide);
    assert!(!scene.visible(&side(20)) && !scene.visible(&door(20)));
    assert!(scene.visible(&door(21)));
    scene.click_menu_command("menu-view", AppCommand::Unhide);
    assert!(scene.visible(&door(20)));
    scene.key(Key::Delete, Modifiers::NONE);
    assert!(scene.snapshot().occurrence(OccurrenceId(20)).is_none());
    assert!(scene.snapshot().occurrence(OccurrenceId(21)).is_some());

    // A group goes with its subgroups.
    scene.click(&root(12), Modifiers::NONE);
    scene.key(Key::Delete, Modifiers::NONE);
    assert!(scene.snapshot().group(OUTER).is_none());
    assert!(scene.snapshot().group(INNER).is_none());
    scene.key(Key::Z, ctrl());
    assert_eq!(
        scene.snapshot().group(INNER).map(|inner| inner.parent()),
        Some(Some(OUTER))
    );
}

#[test]
fn group_nests_objects_and_undo_leaves_no_stale_selection() {
    let mut scene = Scene::new(true);
    scene.click(&root(10), Modifiers::NONE);
    scene.click(&door(20), shift());
    scene.key(Key::G, ctrl());
    let around = scene.groups();
    assert_eq!(around.len(), 1);
    assert_ne!(around, [OUTER]);
    let parent = |scene: &Scene, id| scene.snapshot().group(id).unwrap().parent();
    assert_eq!(
        parent(&scene, OUTER),
        Some(around[0]),
        "the group stays one"
    );
    assert_eq!(parent(&scene, INNER), Some(OUTER));
    assert_eq!(scene.selected(), paths([10, 11, 12, 20]));

    scene.key(Key::G, ctrl_shift());
    assert_eq!(scene.groups(), [OUTER], "what was inside stays selected");
    assert_eq!(scene.selected(), paths([10, 11, 12, 20]));
    assert_eq!(parent(&scene, OUTER), None);

    scene.key(Key::Z, ctrl());
    scene.key(Key::Z, ctrl());
    assert!(scene.snapshot().group(around[0]).is_none());
    for group in scene.groups() {
        assert!(scene.snapshot().group(group).is_some(), "{group:?} is gone");
    }
    scene.click(&root(11), Modifiers::NONE);
    assert_eq!(scene.groups(), [OUTER]);
}

#[test]
fn an_open_group_takes_delete_duplicate_and_group_inside_it() {
    let mut scene = Scene::new(true);
    scene.open(&root(10));
    scene.click(&root(12), Modifiers::NONE);
    scene.key(Key::D, ctrl());
    let copy = scene.selected();
    assert_eq!(copy.len(), 1);
    let copy = copy.first().unwrap().root_occurrence();
    let parent = |scene: &Scene, id| scene.snapshot().occurrence(id).unwrap().parent();
    assert_eq!(parent(&scene, copy), Some(OUTER));
    scene.click(&root(10), shift());
    scene.key(Key::G, ctrl());
    let nested = scene.groups();
    assert_eq!(nested.len(), 1);
    assert_eq!(
        scene.snapshot().group(nested[0]).unwrap().parent(),
        Some(OUTER)
    );
    assert_eq!(parent(&scene, copy), Some(nested[0]));
    scene.key(Key::Delete, Modifiers::NONE);
    assert!(scene.snapshot().occurrence(copy).is_none());
    assert!(scene.snapshot().group(INNER).is_none());
    assert_eq!(parent(&scene, OccurrenceId(12)), Some(OUTER));
    assert_eq!(scene.open_path(), "Outer");
}

/// The Outliner row picks one part of a closed group; its double click and that of a group
/// open every level on the way.
#[test]
fn outliner_rows_pick_and_open_exactly_what_they_name() {
    let mut scene = Scene::new(true);
    scene.click_row("▸ Inner    2 members");
    assert_eq!(scene.groups(), [INNER]);
    scene.click_row_with("▸ Holder    1 member", shift());
    assert_eq!(scene.groups(), [INNER, HOLDER]);
    scene.click_row_with("▸ Inner    2 members", shift());
    assert_eq!(scene.groups(), [HOLDER]);
    scene.double_click_row("▸ Inner    2 members");
    assert_eq!(scene.open_path(), "Outer › Inner");
}

/// The Outliner lists the parts of a closed component too. A click there takes the component,
/// as a click on the part in the view does; before, nothing happened.
#[test]
fn an_outliner_row_of_a_part_in_a_closed_component_takes_the_component() {
    let mut scene = Scene::new(true);
    let name = (scene.snapshot().scene_query().into_iter())
        .find(|part| part.instance_path == door(20))
        .unwrap()
        .occurrence_name;
    let boards = [
        ("name", "Board"),
        ("count", "9"),
        ("dimensions", "20 × 40 × 30"),
    ]
    .map(|(key, value)| (key, value.to_owned()));
    let boards = (scene.catalog()).format("outliner-component", &boards.into_iter().collect());
    let heading = scene.row_rects(&boards)[0].center();
    scene.click_at(heading);
    // The list opens by an animation, which ends while the pointer rests; the rows inside
    // the cabinets are at its end.
    scene.hover(heading);
    scene.scroll_to_end_at(heading);
    let rows = scene.row_rects(&name);
    let [inside, other] = [rows[0].center(), rows[1].center()];
    scene.click_at(inside);
    assert_eq!(scene.selected(), paths([20]));
    assert_eq!(scene.open_path(), "", "the component stays closed");
    scene.click_at_with(other, shift());
    assert_eq!(scene.selected(), paths([20, 21]));
    scene.double_click_at(inside);
    assert_eq!(scene.app().edit_context_depth(), 3, "every level opens");
}

/// MV-12: a face picked with Push/Pull in a closed group, then Move: the group moves.
#[test]
fn move_after_a_face_picked_in_a_closed_group_takes_the_group() {
    let mut scene = Scene::new(true);
    scene.click_command(AppCommand::PushPull);
    scene.click(&root(10), Modifiers::NONE);
    assert_eq!(scene.selected(), paths([10]), "Push/Pull takes the part");
    scene.click_command(AppCommand::Move);
    assert_eq!(scene.groups(), [OUTER]);
    let before = [10, 11, 12].map(|id| scene.place(&root(id)));
    let (from, to) = (scene.top(&root(10)), scene.point(40.0, 75.0));
    scene.drag(from, to);
    for (id, old) in [10, 11, 12].into_iter().zip(before) {
        assert!(scene.place(&root(id))[1] - old[1] > 20.0, "part {id}");
    }
}

/// Parts of an open component change in its definition, so every copy changes with them.
#[test]
fn parts_of_an_open_component_move_recolour_and_delete_in_every_copy() {
    let mut scene = Scene::new(true);
    scene.open(&side(20));
    scene.click(&side(20), Modifiers::NONE);
    let before = [side(20), side(21)].map(|board| scene.place(&board));
    scene.click_command(AppCommand::Move);
    let (from, to) = (scene.top(&side(20)), scene.point(10.0, 190.0));
    scene.drag(from, to);
    let after = [side(20), side(21)].map(|board| scene.place(&board));
    let way = |index: usize| after[index][1] - before[index][1];
    assert!(way(0) > 40.0 && (way(0) - way(1)).abs() < 1e-6, "{after:?}");
    let follow = "copies that changed: 2";
    assert!(
        scene.app().action_digest().contains(follow),
        "{}",
        scene.app().action_digest()
    );
    assert!(
        scene
            .app_mut()
            .set_selected_occurrence_color(Some([9, 90, 9]))
    );
    assert_eq!(scene.color(&side(21)), Some([9, 90, 9]));
    assert_eq!(scene.color(&door(21)), None);

    // What the definition cannot take is refused with the way out.
    scene.key(Key::D, ctrl());
    let refusal = scene.catalog().text("command-unavailable-open-component");
    assert_eq!(scene.app().action_digest(), refusal);

    scene.key(Key::Delete, Modifiers::NONE);
    assert!(scene.snapshot().resolve_instance_path(&side(21)).is_err());
    assert_eq!(scene.app().edit_context_depth(), 1);
    scene.click_command(AppCommand::Select);
    scene.click(&door(20), Modifiers::NONE);
    scene.key(Key::Delete, Modifiers::NONE);
    assert_eq!(
        scene.app().action_digest(),
        scene.catalog().text("digest-local-delete-would-empty")
    );
    assert!(scene.snapshot().resolve_instance_path(&door(20)).is_ok());
}

#[test]
fn push_pull_of_a_closed_component_says_to_open_it() {
    for exact_faces in [false, true] {
        let mut scene = Scene::new(exact_faces);
        let before = scene.app().canonical_digest();
        for part in [side(20), door(20), door(21)] {
            scene.key(Key::P, Modifiers::NONE);
            scene.click(&part, Modifiers::NONE);
            scene.type_text("5");
            scene.press_key(Key::Enter);
            let reason = scene.catalog().text("error-part-inside-component");
            assert_eq!(scene.app().action_digest(), reason);
        }
        assert_eq!(scene.app().canonical_digest(), before);
        // The face of a part of a closed group is pushed as before.
        scene.click(&root(10), Modifiers::NONE);
        scene.type_text("5");
        scene.press_key(Key::Enter);
        assert_ne!(scene.app().canonical_digest(), before);
    }
}

/// Hole and Draft follow the same rule as Push/Pull, and an edit of a shape that other
/// parts share says how many of them changed.
#[test]
fn hole_and_draft_of_a_closed_component_say_to_open_it() {
    let mut scene = Scene::new(true);
    let before = scene.app().canonical_digest();
    for (command, value) in [(AppCommand::Hole, "6"), (AppCommand::Draft, "5")] {
        scene.click_menu_command("menu-model", command);
        scene.type_text(value);
        scene.click(&side(20), Modifiers::NONE);
        let reason = scene.catalog().text("error-part-inside-component");
        assert_eq!(scene.app().action_digest(), reason);
        scene.key(Key::Escape, Modifiers::NONE);
    }
    assert_eq!(scene.app().canonical_digest(), before);

    scene.open(&side(20));
    scene.click_menu_command("menu-model", AppCommand::Hole);
    scene.type_text("6");
    // A part outside the open component names the way out.
    scene.click(&root(14), Modifiers::NONE);
    let outside = scene.catalog().text("error-part-outside-context");
    assert_eq!(scene.app().action_digest(), outside);
    assert_eq!(scene.app().canonical_digest(), before);
    scene.click(&side(20), Modifiers::NONE);
    assert!(scene.wait_until(|shell| {
        shell.step();
        shell.app().canonical_digest() != before
    }));
    let digest = scene.app().action_digest().to_owned();
    // Five boards by themselves and two in each cabinet are one shape.
    assert!(digest.ends_with("copies that changed: 9"), "{digest}");
}

/// Push/Pull of a face says the same, typed or dragged.
#[test]
fn push_pull_of_a_shared_shape_says_how_many_copies_changed() {
    for exact_faces in [false, true] {
        let mut scene = Scene::new(exact_faces);
        scene.key(Key::P, Modifiers::NONE);
        scene.click(&root(14), Modifiers::NONE);
        scene.type_text("5");
        scene.press_key(Key::Enter);
        let digest = scene.app().action_digest().to_owned();
        assert!(digest.ends_with("copies that changed: 9"), "{digest}");
    }
}
