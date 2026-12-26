//! A selected group stands for everything in it: also for what a layer or Hide keeps out of
//! sight, for the joints that hold its parts, and after Undo and Redo.

use crate::assembly_ui::{confirm_preview, open_assembly_editor};
use crate::harness::{ctrl, ctrl_shift, shift};
use crate::object_selection_ui::{
    BOARD, CABINET, HOLDER, INNER, LOGICAL, OUTER, Scene, door, part, paths, root, side,
};
use eframe::egui::{Key, Modifiers, accesskit::Role};
use ketchup_app::AppCommand;
use ketchup_model::assembly_joint::{AssemblyJoint, AssemblyJointId, AssemblyJointKind};
use ketchup_model::document::{
    CanonicalCommand, CollectionId, GroupId, InstancePath, OccurrenceId, TagId,
};
use std::collections::{BTreeMap, BTreeSet};

const HARDWARE: TagId = TagId(1);

/// The scene with the board `id` on a layer that is off.
fn hardware_hidden(id: u64, more: Vec<CanonicalCommand>) -> Scene {
    let mut commands = vec![
        CanonicalCommand::CreateTag {
            id: HARDWARE,
            name: "Hardware".to_owned(),
            visible: false,
        },
        CanonicalCommand::SetOccurrenceTags {
            id: OccurrenceId(id),
            tags: BTreeSet::from([HARDWARE]),
        },
    ];
    commands.extend(more);
    Scene::with(true, commands)
}

fn fixed_joint(id: u64, parent: InstancePath, child: InstancePath) -> CanonicalCommand {
    CanonicalCommand::CreateAssemblyJoint(AssemblyJoint::new_at_paths(
        AssemblyJointId(id),
        parent,
        child,
        AssemblyJointKind::Fixed,
    ))
}

/// Drags the board `held` up with Move and checks that all of `boards` went the same way.
fn assert_move_takes(scene: &mut Scene, held: u64, boards: &[u64], what: &str) {
    let places = |scene: &Scene| {
        let place = |id: &u64| scene.place(&root(*id));
        boards.iter().map(place).collect::<Vec<_>>()
    };
    let before = places(scene);
    let digest = scene.app().canonical_digest();
    scene.click_command(AppCommand::Move);
    let (from, to) = (scene.top(&root(held)), scene.point(before[0][0], 85.0));
    scene.drag(from, to);
    let after = places(scene);
    let way = after[0][1] - before[0][1];
    assert!(way > 20.0, "{what}: {after:?}");
    for ((id, old), new) in boards.iter().zip(before).zip(after) {
        assert!((new[1] - old[1] - way).abs() < 1e-6, "{what}: board {id}");
    }
    scene.key(Key::Z, ctrl());
    assert_eq!(scene.app().canonical_digest(), digest);
    scene.click_command(AppCommand::Select);
}

/// What was inside a group that Undo takes away, or that Undo brings back, is selected as
/// the objects a click would pick, so the next Move leaves no hidden member behind.
#[test]
fn undo_and_redo_of_group_and_ungroup_leave_whole_objects_selected() {
    let mut scene = hardware_hidden(11, Vec::new());
    scene.click(&root(10), Modifiers::NONE);
    scene.click(&root(14), shift());
    scene.key(Key::G, ctrl());
    scene.key(Key::Z, ctrl());
    assert_eq!(scene.groups(), [OUTER], "after Undo of Group");
    assert_eq!(scene.selected(), paths([10, 12, 14]));
    assert_move_takes(&mut scene, 10, &[10, 11, 12, 14], "Undo of Group");

    scene.key(Key::Escape, Modifiers::NONE);
    scene.click(&root(12), Modifiers::NONE);
    scene.key(Key::G, ctrl_shift());
    assert_eq!(scene.groups(), [INNER]);
    scene.key(Key::Z, ctrl());
    assert_eq!(scene.groups(), [OUTER], "after Undo of Ungroup");
    assert_eq!(scene.selected(), paths([10, 12]));
    assert_move_takes(&mut scene, 12, &[10, 11, 12], "Undo of Ungroup");

    // Redo of Group takes what was selected into the group it brings back.
    scene.click(&root(10), Modifiers::NONE);
    scene.click(&root(14), shift());
    scene.key(Key::G, ctrl());
    let around = scene.groups();
    scene.key(Key::Z, ctrl());
    scene.key(Key::Y, ctrl());
    assert_eq!(scene.groups(), around, "after Redo of Group");
    assert_move_takes(&mut scene, 14, &[10, 11, 12, 14], "Redo of Group");
}

/// The Outliner is the way to one part of a closed group: Undo does not widen that choice.
#[test]
fn a_part_picked_alone_in_a_closed_group_stays_alone_through_undo() {
    let mut scene = Scene::new(true);
    scene.click(&root(14), Modifiers::NONE);
    scene.key(Key::Delete, Modifiers::NONE);
    scene.app_mut().headless_select_occurrence(OccurrenceId(12));
    assert_eq!((scene.groups(), scene.selected()), (vec![], paths([12])));
    scene.key(Key::Z, ctrl());
    assert_eq!((scene.groups(), scene.selected()), (vec![], paths([12])));
    scene.key(Key::Y, ctrl());
    assert_eq!((scene.groups(), scene.selected()), (vec![], paths([12])));
}

#[test]
fn a_group_is_deleted_with_the_joints_that_hold_its_parts() {
    let mut scene = Scene::with(true, vec![fixed_joint(1, root(10), root(14))]);
    let before = scene.app().canonical_digest();
    let steps = scene.app().undo_step_count();
    scene.click(&root(12), Modifiers::NONE);
    assert!(scene.app().command_is_enabled(AppCommand::Delete));
    scene.key(Key::Delete, Modifiers::NONE);
    let snapshot = scene.snapshot();
    assert_eq!(snapshot.assembly_joints().count(), 0);
    for id in [10, 11, 12] {
        assert!(snapshot.occurrence(OccurrenceId(id)).is_none(), "{id}");
    }
    assert!(snapshot.group(OUTER).is_none() && snapshot.group(INNER).is_none());
    assert!(snapshot.occurrence(OccurrenceId(14)).is_some());
    assert_eq!(scene.app().undo_step_count(), steps + 1);
    scene.key(Key::Z, ctrl());
    assert_eq!(scene.app().canonical_digest(), before);
}

/// The limit of one selector of a client is not one of what the user may delete.
#[test]
fn a_group_of_more_than_a_hundred_parts_is_deleted_with_a_joint_in_it() {
    let mut commands = (100..200)
        .map(|id| part(id, BOARD, [0.0, 0.0], Some(INNER)))
        .collect::<Vec<_>>();
    commands.push(fixed_joint(1, root(10), root(14)));
    let mut scene = Scene::with(false, commands);
    scene.click(&root(12), Modifiers::NONE);
    assert_eq!(scene.selected().len(), 103);
    scene.key(Key::Delete, Modifiers::NONE);
    let snapshot = scene.snapshot();
    let said = scene.app().action_digest();
    assert_eq!(snapshot.occurrences().count(), 4, "{said}");
    assert!(snapshot.group(OUTER).is_none() && snapshot.group(INNER).is_none());
    assert_eq!(snapshot.assembly_joints().count(), 0);
}

/// What Delete does not take is named, on the key and on the disabled button.
#[test]
fn delete_of_a_group_names_what_keeps_it() {
    let mut scene = hardware_hidden(11, Vec::new());
    scene.click(&root(10), Modifiers::NONE);
    let before = scene.app().canonical_digest();
    scene.key(Key::Delete, Modifiers::NONE);
    let hidden = scene.catalog().format(
        "digest-delete-hidden-selected",
        &BTreeMap::from([("count", "1".to_owned())]),
    );
    assert_eq!(scene.app().action_digest(), hidden);
    assert_eq!(scene.app().canonical_digest(), before);

    let collection = vec![
        CanonicalCommand::CreateCollection {
            id: CollectionId(1),
            name: "Delivery".to_owned(),
        },
        CanonicalCommand::SetCollectionOccurrences {
            id: CollectionId(1),
            occurrence_ids: vec![OccurrenceId(12)],
        },
    ];
    let mut scene = Scene::with(true, collection);
    scene.click(&root(10), Modifiers::NONE);
    let before = scene.app().canonical_digest();
    scene.key(Key::Delete, Modifiers::NONE);
    let said = scene.app().action_digest();
    assert!(
        said.contains("Part 12") && said.contains("Delivery"),
        "{said}"
    );
    assert_eq!(scene.app().canonical_digest(), before);
}

/// Colour, a layer and Hide reach the members nobody sees, and Hide others spares them.
#[test]
fn commands_on_a_group_take_its_hidden_members() {
    let mut scene = hardware_hidden(11, Vec::new());
    let hardware = OccurrenceId(11);
    scene.click(&root(10), Modifiers::NONE);
    assert!(
        scene
            .app_mut()
            .set_selected_occurrence_color(Some([200, 40, 40]))
    );
    assert_eq!(scene.color(&root(11)), Some([200, 40, 40]));

    scene.click_menu_command("menu-model", AppCommand::HideOthers);
    let own_flag = |scene: &Scene, id| scene.snapshot().occurrence(id).unwrap().visible();
    assert!(own_flag(&scene, hardware), "Hide others spares the group");
    assert!(!own_flag(&scene, OccurrenceId(14)));
    assert!(scene.app_mut().set_tag_visibility(HARDWARE, true));
    assert!(scene.visible(&root(11)));

    assert!(scene.app_mut().set_tag_visibility(HARDWARE, false));
    scene.click(&root(10), Modifiers::NONE);
    scene.click_menu_command("menu-view", AppCommand::Hide);
    assert!(scene.app_mut().set_tag_visibility(HARDWARE, true));
    assert!(!scene.visible(&root(11)), "the group is hidden whole");
    scene.click_menu_command("menu-view", AppCommand::Unhide);
    for id in [10, 11, 12] {
        assert!(scene.visible(&root(id)), "board {id}");
    }
}

/// Unhide takes back the Hide before it, and only then reaches what was hidden earlier.
#[test]
fn unhide_after_hide_leaves_what_was_hidden_on_its_own() {
    let hidden = CanonicalCommand::SetOccurrenceVisibility {
        id: OccurrenceId(11),
        visible: false,
    };
    let mut scene = Scene::with(true, vec![hidden]);
    scene.click(&root(10), Modifiers::NONE);
    assert_eq!(scene.groups(), [OUTER]);
    let shown = |scene: &Scene| [10, 11, 12].map(|id| scene.visible(&root(id)));
    scene.click_menu_command("menu-view", AppCommand::Hide);
    assert_eq!(shown(&scene), [false, false, false]);
    scene.click_menu_command("menu-view", AppCommand::Unhide);
    assert_eq!(shown(&scene), [true, false, true]);
    scene.click_menu_command("menu-view", AppCommand::Unhide);
    assert_eq!(shown(&scene), [true, true, true]);
}

/// A subgroup hidden in an open group stays selected, as one does at the top.
#[test]
fn unhide_reaches_what_was_just_hidden_in_an_open_group() {
    let mut scene = Scene::new(true);
    scene.open(&root(10));
    scene.click(&root(11), Modifiers::NONE);
    assert_eq!(scene.groups(), [INNER]);
    scene.click_menu_command("menu-view", AppCommand::Hide);
    assert!(!scene.visible(&root(10)) && !scene.visible(&root(11)));
    // The document changes and the selection is read again.
    scene.key(Key::Z, ctrl());
    scene.key(Key::Y, ctrl());
    assert_eq!(scene.groups(), [INNER]);
    scene.click_menu_command("menu-view", AppCommand::Unhide);
    assert!(scene.visible(&root(10)) && scene.visible(&root(11)));
    assert_eq!(scene.open_path(), "Outer");
}

/// A second click on a picked face takes its part away and nothing added beside it.
#[test]
fn shift_click_on_a_picked_face_leaves_the_component_added_to_it() {
    let mut scene = Scene::new(true);
    scene.click(&root(14), Modifiers::NONE);
    assert!(scene.app().selected_reference().is_some());
    scene.click(&side(20), shift());
    assert_eq!(scene.selected(), paths([14, 20]));
    scene.click(&root(14), shift());
    assert_eq!(scene.selected(), paths([20]));
}

/// Clicks see through a logical group, so its part looks like any other: the refusal says
/// where it lies.
#[test]
fn group_names_the_logical_group_that_keeps_two_objects_apart() {
    let mut scene = Scene::new(true);
    scene.click(&root(13), Modifiers::NONE);
    scene.click(&root(14), shift());
    let before = scene.app().canonical_digest();
    scene.key(Key::G, ctrl());
    let said = scene.app().action_digest();
    assert!(said.contains("Part 13") && said.contains("Pod"), "{said}");
    assert_eq!(scene.app().canonical_digest(), before);

    // Two parts of the logical group are grouped in it.
    let beside = CanonicalCommand::SetOccurrenceParent {
        id: OccurrenceId(14),
        parent: Some(LOGICAL),
    };
    let mut scene = Scene::with(true, vec![beside]);
    scene.click(&root(13), Modifiers::NONE);
    scene.click(&root(14), shift());
    scene.key(Key::G, ctrl());
    let made: Vec<GroupId> = scene.groups();
    assert_eq!(made.len(), 1);
    let parent = scene.snapshot().group(made[0]).unwrap().parent();
    assert_eq!(parent, Some(LOGICAL));
}

/// A part of an open component something else holds: the document's refusal is shown.
#[test]
fn a_refused_delete_in_an_open_component_says_why() {
    let mut scene = Scene::with(true, vec![fixed_joint(1, side(20), root(14))]);
    scene.open(&side(20));
    scene.click(&side(20), Modifiers::NONE);
    assert_eq!(scene.selected(), BTreeSet::from([side(20)]));
    let (before, said) = (
        scene.app().canonical_digest(),
        scene.app().action_digest().to_owned(),
    );
    scene.key(Key::Delete, Modifiers::NONE);
    assert_eq!(scene.app().canonical_digest(), before);
    let reason = scene.app().action_digest();
    assert_ne!(reason, said);
    assert!(reason.contains("joint"), "{reason}");
}

/// Nothing of the review's scenes moves a copy of a component apart.
#[test]
fn undo_of_group_of_a_component_and_a_part_keeps_the_component_whole() {
    let mut scene = Scene::new(true);
    scene.click(&door(20), Modifiers::NONE);
    scene.click(&door(21), shift());
    scene.key(Key::G, ctrl());
    scene.key(Key::Z, ctrl());
    assert_eq!(scene.groups(), [HOLDER]);
    assert_eq!(scene.selected(), paths([20, 21]));
}

/// A new layer for a group reaches the member that a layer which is off hides, and that
/// member stays hidden.
#[test]
fn a_layer_for_a_group_leaves_its_hidden_member_hidden() {
    let front = CanonicalCommand::CreateTag {
        id: TagId(2),
        name: "Front".to_owned(),
        visible: true,
    };
    let mut scene = hardware_hidden(11, vec![front]);
    scene.click(&root(10), Modifiers::NONE);
    scene.click_menu_command("menu-model", AppCommand::AssignTag);
    scene.click_role_and_label(Role::CheckBox, "Front");
    assert!(scene.app_mut().confirm_tag_assignment());
    let layers = |id| {
        scene
            .snapshot()
            .occurrence(OccurrenceId(id))
            .unwrap()
            .tags()
            .clone()
    };
    assert_eq!(layers(10), BTreeSet::from([TagId(2)]));
    assert_eq!(layers(11), BTreeSet::from([HARDWARE, TagId(2)]));
    assert!(!scene.visible(&root(11)));
}

/// The commands for the layers of the selection read what is seen of a group; only the one
/// that shows them reaches the layer of a hidden member.
#[test]
fn a_layer_of_a_hidden_member_is_not_isolated_with_its_group() {
    let layer = |id, name: &str| CanonicalCommand::CreateTag {
        id: TagId(id),
        name: name.to_owned(),
        visible: true,
    };
    let on = |id, tag| CanonicalCommand::SetOccurrenceTags {
        id: OccurrenceId(id),
        tags: BTreeSet::from([TagId(tag)]),
    };
    let more = vec![layer(2, "Front"), layer(3, "Rest"), on(10, 2), on(14, 3)];
    let mut scene = hardware_hidden(11, more);
    scene.click(&root(10), Modifiers::NONE);
    let on = |scene: &Scene| {
        let snapshot = scene.snapshot();
        [1, 2, 3].map(|id| snapshot.tag(TagId(id)).unwrap().visible())
    };
    assert!(scene.app_mut().isolate_selected_tags());
    assert_eq!(on(&scene), [false, true, false]);
    assert!(scene.app_mut().show_selected_tags());
    assert_eq!(on(&scene), [true, true, false]);
}

/// The two parts of a group that are seen are the two a joint and its motion study take.
#[test]
fn two_visible_parts_of_a_group_get_a_joint_and_a_motion_study() {
    let mut scene = hardware_hidden(11, Vec::new());
    scene.click(&root(10), Modifiers::NONE);
    assert_eq!(scene.selected(), paths([10, 12]));
    open_assembly_editor(&mut scene);
    for label in ["assembly-preview-joint", "assembly-preview-motion-study"] {
        let label = scene.catalog().text(label);
        scene.click_button_label(&label);
        confirm_preview(&mut scene);
    }
    let snapshot = scene.snapshot();
    let joint = snapshot.assembly_joints().next().unwrap();
    let held = [joint.parent_occurrence_id(), joint.child_occurrence_id()];
    assert_eq!(held, [10, 12].map(OccurrenceId));
    assert_eq!(snapshot.assembly_motion_studies().count(), 1);
}

#[test]
fn make_unique_leaves_the_selected_group_selected() {
    let mut scene = Scene::new(true);
    scene.click(&side(21), Modifiers::NONE);
    scene.click_menu_command("menu-model", AppCommand::MakeUnique);
    let made = |scene: &Scene| {
        scene
            .snapshot()
            .occurrence(OccurrenceId(21))
            .unwrap()
            .definition_id()
    };
    assert_ne!(made(&scene), CABINET);
    assert_eq!(scene.groups(), [HOLDER]);
}

/// The status line names the clicked object with its own members, and counts all that is
/// selected.
#[test]
fn a_click_tells_what_it_added_took_away_and_left_selected() {
    let mut scene = hardware_hidden(11, Vec::new());
    let said = |scene: &Scene| scene.app().action_digest().to_owned();
    scene.click(&root(10), Modifiers::NONE);
    assert_eq!(said(&scene), "Selected group “Outer” · 3 members");
    let status = format!("3 selected  ·  1 of them hidden  ·  {}", said(&scene));
    assert!(scene.paints_text(&status));
    scene.click(&side(21), shift());
    assert_eq!(said(&scene), "Selected group “Holder” · 1 member");
    scene.click(&root(10), shift());
    assert_eq!(said(&scene), "Selected 1 occurrence");
    scene.click(&side(21), shift());
    assert_eq!(said(&scene), "Selection cleared");
    scene.click(&root(14), Modifiers::NONE);
    assert!(said(&scene).starts_with("Selected occurrence of “Board”"));
}

/// A member that a layer brings into sight is selected with its group, as the click after it
/// would have it.
#[test]
fn a_member_a_layer_shows_joins_its_selected_group() {
    let mut scene = hardware_hidden(11, Vec::new());
    scene.click(&root(10), Modifiers::NONE);
    assert_eq!(scene.selected(), paths([10, 12]));
    assert!(scene.app_mut().set_tag_visibility(HARDWARE, true));
    assert_eq!(scene.selected(), paths([10, 11, 12]));
    assert_eq!(scene.groups(), [OUTER]);
}

/// Make Unique would not help, so the reason does not send the user there.
#[test]
fn scale_of_a_component_with_copies_says_to_ungroup_it() {
    let mut scene = Scene::new(true);
    scene.click(&side(20), Modifiers::NONE);
    scene.click_menu_command("menu-tools", AppCommand::Scale);
    scene.type_text("2");
    scene.press_key(Key::Enter);
    assert_eq!(
        scene.app().action_digest(),
        scene.catalog().text("digest-scale-refused-component")
    );
}

/// Make Unique does not work inside a component, so Scale changes the shape in every copy and
/// says how many there are.
#[test]
fn scale_in_an_open_component_changes_every_copy_and_says_so() {
    let mut scene = Scene::new(true);
    scene.open(&side(20));
    scene.click(&side(20), Modifiers::NONE);
    scene.click_menu_command("menu-tools", AppCommand::Scale);
    scene.type_text("2");
    scene.press_key(Key::Enter);
    let said = scene.app().action_digest().to_owned();
    assert!(said.contains("copies that changed: 9"), "{said}");
    let doubled = scene.wait_until(|shell| {
        shell.settle();
        let size = |[low, high]: [[f64; 3]; 2]| [0, 1, 2].map(|i| (high[i] - low[i]).round());
        let shown = shell.app().exact_render_bounds();
        !shown.is_empty()
            && shown
                .into_iter()
                .map(size)
                .all(|size| size == [40.0, 80.0, 60.0])
    });
    assert!(doubled, "{:?}", scene.app().exact_render_bounds());
    // A value typed after it scales the same shape again, in the same Undo step.
    scene.type_text("1.5");
    scene.press_key(Key::Enter);
    let said = scene.app().action_digest().to_owned();
    assert!(
        said.contains("1.5") && said.contains("copies that changed: 9"),
        "{said}"
    );
}

/// Two boards with their tops in one plane, one lying over the other: a drag begun on the
/// selected one moves it, whichever is found first.
#[test]
fn a_drag_moves_the_selected_part_and_not_one_flush_with_it() {
    for (selected, other) in [(14, 40), (40, 14)] {
        for exact in [false, true] {
            let flush = part(40, BOARD, [210.0, 10.0], None);
            let mut scene = Scene::with(exact, vec![flush]);
            let alone = |id: u64| {
                if id == 14 {
                    [203.0, 5.0]
                } else {
                    [227.0, 45.0]
                }
            };
            let [x, y] = alone(selected);
            let at = scene.point(x, y);
            scene.click_at(at);
            assert_eq!(scene.selected(), paths([selected]));
            let before = [selected, other].map(|id| scene.place(&root(id)));
            scene.click_command(AppCommand::Move);
            let (from, to) = (scene.point(215.0, 25.0), scene.point(215.0, 95.0));
            scene.drag(from, to);
            let after = [selected, other].map(|id| scene.place(&root(id)));
            assert!(after[0][1] - before[0][1] > 40.0, "{selected}: {after:?}");
            assert_eq!(after[1], before[1], "{selected}, exact {exact}");
            assert_eq!(scene.selected(), paths([selected]));
        }
    }
}
