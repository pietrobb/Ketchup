//! Copies of parts and whole groups: where they stand, what they keep of the
//! original and where they go, for a copy in place and for a later paste.
use ketchup_application::copies::{CopiesPlan, CopyRoots, CopySource, plan_copies};
use ketchup_application::plan_assistant_cad_edit_program;
use ketchup_application::transforms::{
    world_axis_rotation_transform, world_plane_mirror_transform,
};
use ketchup_assistant::sidecar::*;
use ketchup_interaction::Vec3;
use ketchup_model::assembly_joint::{
    AssemblyJoint, AssemblyJointAxis, AssemblyJointId, AssemblyJointKind, AssemblyJointLimits,
};
use ketchup_model::document::{
    CanonicalCommand, CommandBatch, DefinitionId, Dimension, DocumentStore, FeatureKind,
    FeatureParameterTarget, GroupId, OccurrenceId, ParameterValueType, Snapshot, TagId, Transform,
};
use ketchup_model::exact_product::ExactResultRegistry;
use std::collections::{BTreeMap, BTreeSet};

const CABINET: GroupId = GroupId(10);
const DRAWER: GroupId = GroupId(11);
const MARKS: GroupId = GroupId(12);
const TIMBER: TagId = TagId(5);
const BOARD: OccurrenceId = OccurrenceId(1);

fn edit(document: &DocumentStore, operations: Vec<AssistantCadEditOperation>) -> CommandBatch {
    plan(document, operations).unwrap()
}

fn plan(
    document: &DocumentStore,
    operations: Vec<AssistantCadEditOperation>,
) -> Result<CommandBatch, Box<AssistantRejectionDiagnostic>> {
    plan_assistant_cad_edit_program(
        document,
        &BTreeSet::new(),
        &ExactResultRegistry::default(),
        &AssistantCadEditProgram { operations },
    )
}

fn shift(x: f64, y: f64, z: f64) -> Transform {
    Transform::from_translation(x, y, z).unwrap()
}

fn turn(axis: [f64; 3], degrees: f64) -> Transform {
    let [x, y, z] = axis;
    world_axis_rotation_transform(Vec3::new(10.0, 20.0, 0.0), Vec3::new(x, y, z), degrees).unwrap()
}

fn part(id: u64, transform: Transform, parent: Option<GroupId>) -> CanonicalCommand {
    CanonicalCommand::CreateOccurrence {
        id: OccurrenceId(id),
        definition_id: DefinitionId(1),
        name: format!("Board {id}"),
        transform,
        parent,
        tags: BTreeSet::new(),
        visible: true,
    }
}

fn group(id: GroupId, name: &str, at: Transform, parent: Option<GroupId>) -> CanonicalCommand {
    CanonicalCommand::CreateGroup {
        id,
        name: name.to_owned(),
        transform: at,
        parent,
    }
}

/// A loose board and a turned cabinet, stretched along its own height, with a
/// tagged and coloured board, a tilted drawer whose board is hidden, and a
/// logical group of marks.
fn cabinet() -> DocumentStore {
    let mut document = DocumentStore::new();
    let board = AssistantCadEditOperation::CreatePart {
        holes: Vec::new(),
        pockets: Vec::new(),
        name: "Board".into(),
        workplane: AssistantWorkplaneSpec::Principal {
            plane: AssistantPrincipalPlane::Xy,
        },
        entities: vec![AssistantSketchEntity::Circle {
            id: 1,
            center_mm: [0.0, 0.0],
            radius_mm: 12.0,
        }],
        constraints: Vec::new(),
        feature: AssistantCadPartFeature::Extrusion { distance_mm: 30.0 },
        translation_mm: [0.0; 3],
        rotation: None,
    };
    let batch = edit(&document, vec![board]);
    document.apply_batch(&batch).unwrap();
    let mut stretched = [0.0; 16];
    for (at, value) in [(0, 1.0), (5, 1.0), (10, 2.0), (15, 1.0)] {
        stretched[at] = value;
    }
    let stretched = Transform::from_matrix(stretched).unwrap();
    let turned = turn([0.0, 0.0, 1.0], 30.0);
    apply(
        &mut document,
        vec![
            CanonicalCommand::CreateTag {
                id: TIMBER,
                name: "timber".into(),
                visible: true,
            },
            group(CABINET, "Cabinet", turned.compose(stretched), None),
            group(DRAWER, "Drawer", turn([1.0, 0.0, 0.0], 15.0), Some(CABINET)),
            group(MARKS, "Marks", shift(0.0, 0.0, 90.0), Some(CABINET)),
            CanonicalCommand::SetGroupLogical {
                id: MARKS,
                logical: true,
            },
            part(2, shift(100.0, 0.0, 0.0), Some(CABINET)),
            CanonicalCommand::SetOccurrenceTags {
                id: OccurrenceId(2),
                tags: BTreeSet::from([TIMBER]),
            },
            CanonicalCommand::SetOccurrenceColor {
                id: OccurrenceId(2),
                color: Some([10, 20, 30]),
            },
            part(3, shift(0.0, 50.0, 5.0), Some(DRAWER)),
            CanonicalCommand::SetOccurrenceVisibility {
                id: OccurrenceId(3),
                visible: false,
            },
            part(4, Transform::identity(), Some(MARKS)),
        ],
    );
    document
}

fn apply(document: &mut DocumentStore, commands: Vec<CanonicalCommand>) {
    document.apply_batch(&CommandBatch::new(commands)).unwrap();
}

fn of_group(id: GroupId) -> CopyRoots {
    CopyRoots {
        parts: BTreeSet::new(),
        groups: BTreeSet::from([id]),
    }
}

fn of_part(id: OccurrenceId) -> CopyRoots {
    CopyRoots {
        parts: BTreeSet::from([id]),
        groups: BTreeSet::new(),
    }
}

fn source(document: &DocumentStore, roots: CopyRoots) -> CopySource {
    CopySource::new(&document.current(), roots).unwrap()
}

/// Commits the copies of `source` under `maps` with no group open.
fn copy(document: &mut DocumentStore, source: &CopySource, maps: &[Transform]) -> CopiesPlan {
    let plan = plan_copies(&document.current(), source, maps, None).unwrap();
    apply(document, plan.commands.clone());
    plan
}

/// `snapshot` with the copies of `plan`.
fn with(snapshot: &Snapshot, plan: &CopiesPlan) -> Snapshot {
    let batch = CommandBatch::new(plan.commands.clone());
    snapshot.preview_batch(&batch).unwrap()
}

/// The parts `plan` makes, in the order it makes them.
fn made_parts(plan: &CopiesPlan) -> Vec<OccurrenceId> {
    plan.commands
        .iter()
        .filter_map(|command| match command {
            CanonicalCommand::CreateOccurrence { id, .. } => Some(*id),
            _ => None,
        })
        .collect()
}

fn made_groups(plan: &CopiesPlan) -> Vec<GroupId> {
    plan.commands
        .iter()
        .filter_map(|command| match command {
            CanonicalCommand::CreateGroup { id, .. } => Some(*id),
            _ => None,
        })
        .collect()
}

fn assert_placed(actual: Transform, expected: Transform) {
    for (a, b) in actual.matrix().iter().zip(expected.matrix()) {
        assert!((a - b).abs() < 1.0e-9, "{actual:?} instead of {expected:?}");
    }
}

fn parent_name(snapshot: &Snapshot, id: OccurrenceId) -> Option<String> {
    let parent = snapshot.occurrence(id).unwrap().parent()?;
    Some(snapshot.group(parent).unwrap().name().to_owned())
}

/// Every copy of every member stands where its map takes the original.
fn assert_copies_stand(
    snapshot: &Snapshot,
    source: &CopySource,
    plan: &CopiesPlan,
    maps: &[Transform],
) {
    let made = made_parts(plan);
    assert_eq!(made.len(), source.part_count() * maps.len());
    for (copies, map) in made.chunks(source.part_count()).zip(maps) {
        for (copy, original) in copies.iter().zip(source.members()) {
            let was = source.snapshot().world_transform_for_occurrence(original);
            assert_placed(
                snapshot.world_transform_for_occurrence(*copy).unwrap(),
                map.compose(was.unwrap()),
            );
        }
    }
}

#[test]
fn a_nested_turned_and_stretched_group_is_copied_under_every_map() {
    let mut document = cabinet();
    let before = document.current();
    let picked = source(&document, of_group(CABINET));
    assert_eq!(picked.part_count(), 3);
    let maps = [shift(500.0, 0.0, 20.0), turn([0.0, 1.0, 1.0], 70.0)];
    let steps = document.visible_undo_steps();
    let plan = copy(&mut document, &picked, &maps);
    let after = document.current();
    assert_eq!(document.visible_undo_steps(), steps + 1);
    assert_copies_stand(&after, &picked, &plan, &maps);

    // Each map made one new group, the only thing it names.
    assert_eq!(plan.copies.len(), 2);
    for (made, name) in plan.copies.iter().zip(["Cabinet 2", "Cabinet 3"]) {
        assert!(made.parts.is_empty());
        let made = made.groups.iter().copied().collect::<Vec<_>>();
        assert_eq!(made.len(), 1);
        assert_eq!(after.group(made[0]).unwrap().name(), name);
        assert_eq!(after.group(made[0]).unwrap().parent(), None);
        let nested = after
            .groups()
            .filter(|group| group.parent() == Some(made[0]))
            .map(|group| (group.name().to_owned(), group.logical()))
            .collect::<Vec<_>>();
        let number = name.replace("Cabinet ", "");
        assert_eq!(
            nested,
            [
                (format!("Drawer {number}"), false),
                (format!("Marks {number}"), true)
            ]
        );
    }
    // What lies in the group keeps its place in it, its look and whether it is
    // shown.
    for copies in made_parts(&plan).chunks(3) {
        for (copy, original) in copies.iter().zip(picked.members()) {
            let copy = after.occurrence(*copy).unwrap();
            let original = before.occurrence(original).unwrap();
            assert_eq!(copy.transform(), original.transform());
            assert_eq!(copy.tags(), original.tags());
            assert_eq!(copy.color(), original.color());
            assert_eq!(copy.visible(), original.visible());
        }
    }
    let hidden = after.occurrences().filter(|part| !part.visible()).count();
    assert_eq!(hidden, 3);
    // The originals are as they were.
    for part in before.occurrences() {
        assert_eq!(after.occurrence(part.id()), Some(part));
    }
    // No two names or IDs alike, also between a part and a group.
    let names = after.groups().map(|group| group.name().to_owned());
    assert_eq!(names.collect::<BTreeSet<_>>().len(), after.groups().count());
    let names = after.occurrences().map(|part| part.name().to_owned());
    assert_eq!(
        names.collect::<BTreeSet<_>>().len(),
        after.occurrences().count()
    );
    let ids = (after.groups().map(|group| group.id().0))
        .chain(after.occurrences().map(|part| part.id().0))
        .collect::<BTreeSet<_>>();
    assert_eq!(
        ids.len(),
        after.groups().count() + after.occurrences().count()
    );

    // A copied group becomes a component like any other, which a member with the
    // ID of a group inside would prevent.
    let made = made_groups(&plan);
    let component = edit(
        &document,
        vec![AssistantCadEditOperation::Structure {
            change: AssistantStructureChange::MakeComponent {
                group_id: made[0].0,
                name: "Cabinet type".into(),
            },
        }],
    );
    document.apply_batch(&component).unwrap();
    assert!(document.current().group(made[0]).is_none());
}

#[test]
fn a_mirrored_group_mirrors_its_parts_and_not_its_frame() {
    let mut document = cabinet();
    apply(
        &mut document,
        vec![
            group(GroupId(20), "Shelf", shift(40.0, 7.0, 0.0), None),
            part(5, shift(3.0, 0.0, 0.0), Some(GroupId(20))),
        ],
    );
    let picked = source(
        &document,
        CopyRoots {
            parts: BTreeSet::from([BOARD]),
            groups: BTreeSet::from([CABINET, GroupId(20)]),
        },
    );
    let mirror =
        world_plane_mirror_transform(Vec3::new(-50.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0)).unwrap();
    let maps = [mirror];
    let plan = copy(&mut document, &picked, &maps);
    let after = document.current();
    assert_copies_stand(&after, &picked, &plan, &maps);
    for id in made_groups(&plan) {
        let world = after.world_transform_for_group(id).unwrap();
        assert!(world.affine().determinant() > 0.0, "{id:?} is mirrored");
    }
    // The copy of a group that is not turned is not turned either: it only
    // stands on the other side, 90 mm behind the plane.
    let shelf = after.groups().find(|group| group.name() == "Shelf 2");
    assert_placed(shelf.unwrap().transform(), shift(-140.0, 7.0, 0.0));
    let [made] = plan.copies.as_slice() else {
        panic!("one copy per map")
    };
    assert_eq!((made.parts.len(), made.groups.len()), (1, 2));
}

#[test]
fn a_root_in_another_root_is_copied_once() {
    let mut document = cabinet();
    let picked = source(
        &document,
        CopyRoots {
            parts: BTreeSet::from([BOARD, OccurrenceId(2), OccurrenceId(3)]),
            groups: BTreeSet::from([CABINET, DRAWER]),
        },
    );
    assert_eq!(picked.roots().parts, BTreeSet::from([BOARD]));
    assert_eq!(picked.roots().groups, BTreeSet::from([CABINET]));
    assert_eq!(picked.part_count(), 4);
    copy(&mut document, &picked, &[shift(0.0, 400.0, 0.0)]);
    assert_eq!(document.current().occurrences().count(), 8);
    assert_eq!(document.current().groups().count(), 6);
}

#[test]
fn a_group_of_groups_is_copied_and_an_empty_one_is_refused() {
    let mut document = cabinet();
    let (outer, inner, empty) = (GroupId(20), GroupId(21), GroupId(22));
    apply(
        &mut document,
        vec![
            group(outer, "Outer", shift(1.0, 0.0, 0.0), None),
            group(inner, "Inner", shift(0.0, 1.0, 0.0), Some(outer)),
            group(empty, "Empty", Transform::identity(), Some(outer)),
            part(5, Transform::identity(), Some(inner)),
        ],
    );
    let picked = source(&document, of_group(outer));
    let plan = copy(&mut document, &picked, &[shift(0.0, 0.0, 100.0)]);
    let after = document.current();
    assert_placed(
        after
            .world_transform_for_occurrence(made_parts(&plan)[0])
            .unwrap(),
        shift(1.0, 1.0, 100.0),
    );
    assert_eq!(made_groups(&plan).len(), 3);

    let refusal = CopySource::new(&after, of_group(empty)).err().unwrap();
    assert!(refusal.reason_text().contains("\"Empty\""), "{refusal}");
    assert!(!refusal.fix_hint_text().is_empty());
    for (roots, target) in [
        (of_group(GroupId(99)), "group:99"),
        (of_part(OccurrenceId(98)), "occurrence:98"),
        (CopyRoots::default(), "selection"),
    ] {
        let refusal = CopySource::new(&after, roots).err().unwrap();
        assert_eq!(refusal.target_name(), target);
        assert!(!refusal.fix_hint_text().is_empty(), "{refusal}");
    }
}

#[test]
fn a_copy_stays_in_the_open_group() {
    let document = cabinet();
    let current = document.current();
    let map = [turn([0.0, 0.0, 1.0], 45.0)];
    // (what is copied, the open group, the group the copy goes to)
    let cases = [
        (of_part(OccurrenceId(2)), None, Some(CABINET)),
        (of_part(OccurrenceId(2)), Some(CABINET), Some(CABINET)),
        // A part of a group in the open one stays there, also of a logical one.
        (of_part(OccurrenceId(4)), Some(CABINET), Some(MARKS)),
        // From elsewhere the copy comes to where the user works.
        (of_part(BOARD), Some(DRAWER), Some(DRAWER)),
        (of_part(OccurrenceId(2)), Some(DRAWER), Some(DRAWER)),
        (of_part(BOARD), None, None),
    ];
    for (roots, open, expected) in cases {
        let picked = CopySource::new(&current, roots.clone()).unwrap();
        let plan = plan_copies(&current, &picked, &map, open).unwrap();
        let after = with(&current, &plan);
        let made = made_parts(&plan)[0];
        assert_eq!(
            after.occurrence(made).unwrap().parent(),
            expected,
            "{roots:?} with {open:?} open"
        );
        assert_copies_stand(&after, &picked, &plan, &map);
    }
    let nested = CopySource::new(&current, of_group(DRAWER)).unwrap();
    let plan = plan_copies(&current, &nested, &map, Some(CABINET)).unwrap();
    let after = with(&current, &plan);
    let made = after.group(made_groups(&plan)[0]).unwrap();
    assert_eq!(made.parent(), Some(CABINET));
    assert_copies_stand(&after, &nested, &plan, &map);
    assert!(plan_copies(&current, &nested, &map, Some(GroupId(99))).is_err());
}

/// R1223og-MV-15: the ID of a deleted part goes to the next one drawn, and a
/// paste made a copy of that one.
#[test]
fn a_paste_makes_what_was_copied_after_its_id_went_to_another_part() {
    let mut document = cabinet();
    let newest = OccurrenceId(4);
    let picked = source(&document, of_part(newest));
    let was = document.current().world_transform_for_occurrence(newest);
    apply(
        &mut document,
        vec![
            CanonicalCommand::DeleteOccurrence { id: newest },
            CanonicalCommand::DeleteGroup { id: MARKS },
            part(4, shift(-900.0, 0.0, 0.0), None),
            group(MARKS, "Another", shift(0.0, -70.0, 0.0), None),
            part(5, Transform::identity(), Some(MARKS)),
        ],
    );
    let map = shift(0.0, 0.0, 250.0);
    let plan = copy(&mut document, &picked, &[map]);
    let after = document.current();
    let made = made_parts(&plan)[0];
    assert_placed(
        after.world_transform_for_occurrence(made).unwrap(),
        map.compose(was.unwrap()),
    );
    // Nor does it join the group that has the ID of its own one now.
    assert_eq!(parent_name(&after, made), None);
}

#[test]
fn a_cut_group_is_pasted_whole_after_it_and_its_parent_are_gone() {
    let mut document = cabinet();
    let room = GroupId(30);
    apply(
        &mut document,
        vec![
            group(room, "Room", shift(1000.0, 0.0, 0.0), None),
            CanonicalCommand::SetGroupParent {
                id: CABINET,
                parent: Some(room),
            },
        ],
    );
    let picked = source(&document, of_group(CABINET));
    let delete_part = |id| CanonicalCommand::DeleteOccurrence {
        id: OccurrenceId(id),
    };
    let delete_group = |id| CanonicalCommand::DeleteGroup { id };
    apply(
        &mut document,
        vec![
            delete_part(2),
            delete_part(3),
            delete_part(4),
            delete_group(MARKS),
            delete_group(DRAWER),
            delete_group(CABINET),
            delete_group(room),
            CanonicalCommand::DeleteTag { id: TIMBER },
        ],
    );
    let map = shift(0.0, 300.0, 0.0);
    let plan = copy(&mut document, &picked, &[map]);
    let after = document.current();
    assert_copies_stand(&after, &picked, &plan, &[map]);
    assert_eq!(after.groups().count(), 3);
    let whole = after
        .group(*plan.copies[0].groups.first().unwrap())
        .unwrap();
    assert_eq!(whole.parent(), None);
    assert_eq!(whole.name(), "Cabinet", "its name is free again");
    // The tag is gone from the model and so from the copy.
    assert!(after.occurrences().all(|part| part.tags().is_empty()));
}

#[test]
fn a_shape_changed_since_the_copy_is_refused_and_one_that_is_gone_is_made_again() {
    let map = [shift(0.0, 0.0, 90.0)];
    let mut document = cabinet();
    let picked = source(&document, of_part(BOARD));
    let feature = *document
        .current()
        .definition(DefinitionId(1))
        .unwrap()
        .feature_ids()
        .last()
        .unwrap();
    apply(
        &mut document,
        vec![CanonicalCommand::RenameDefinition {
            id: DefinitionId(1),
            name: "Plank".into(),
        }],
    );
    // A new name of the shape is no new shape; the copy is named after the part.
    let plan = plan_copies(&document.current(), &picked, &map, None).unwrap();
    let renamed = with(&document.current(), &plan);
    let name = renamed.occurrence(made_parts(&plan)[0]).unwrap().name();
    assert!(name.starts_with("Board "), "{name}");

    let target =
        FeatureParameterTarget::new(feature, "extent.distance", ParameterValueType::Length)
            .unwrap();
    let name = picked
        .snapshot()
        .definition(DefinitionId(1))
        .unwrap()
        .name();
    apply(
        &mut document,
        vec![
            CanonicalCommand::RenameDefinition {
                id: DefinitionId(1),
                name: name.to_owned(),
            },
            CanonicalCommand::SetFeatureParameter {
                target,
                dimension: Dimension::new("45", 45.0).unwrap(),
            },
        ],
    );
    let refusal = plan_copies(&document.current(), &picked, &map, None).err();
    let refusal = refusal.expect("the shape changed");
    assert!(refusal.reason_text().contains("changed"), "{refusal}");
    assert!(refusal.fix_hint_text().contains("Copy the part again"));

    // Two copies of a shape that is gone share the one made again.
    let elsewhere = DocumentStore::new().current();
    let twice = [map[0], shift(0.0, 0.0, 180.0)];
    let plan = plan_copies(&elsewhere, &picked, &twice, None).unwrap();
    let made = with(&elsewhere, &plan);
    assert_eq!(made.occurrences().count(), 2);
    assert_eq!(made.definitions().count(), 1);
    assert_same_shape(&made, picked.snapshot(), DefinitionId(1), DefinitionId(1));

    // Its IDs are another shape's by now.
    let mut other = DocumentStore::new();
    let mut commands = vec![CanonicalCommand::CreateDefinition {
        id: DefinitionId(1),
        name: "Other".into(),
    }];
    for id in picked
        .snapshot()
        .definition(DefinitionId(1))
        .unwrap()
        .feature_ids()
    {
        commands.push(CanonicalCommand::CreateFeature {
            id: *id,
            definition_id: DefinitionId(1),
            name: "Other".into(),
            kind: FeatureKind::polygon(&[[0.0, 0.0], [5.0, 0.0], [0.0, 5.0]]),
        });
    }
    apply(&mut other, commands);
    let plan = plan_copies(&other.current(), &picked, &map, None).unwrap();
    let made = with(&other.current(), &plan);
    let part = made.occurrence(made_parts(&plan)[0]).unwrap();
    assert_ne!(part.definition_id(), DefinitionId(1));
    assert_same_shape(
        &made,
        picked.snapshot(),
        part.definition_id(),
        DefinitionId(1),
    );
}

/// `made` of `left` has the features of `of` in `right`, whatever their IDs.
fn assert_same_shape(left: &Snapshot, right: &Snapshot, made: DefinitionId, of: DefinitionId) {
    let (made_ids, ids) = (
        left.definition(made).unwrap(),
        right.definition(of).unwrap(),
    );
    let (made_ids, ids) = (made_ids.feature_ids(), ids.feature_ids());
    assert_eq!(made_ids.len(), ids.len());
    let mapping: BTreeMap<_, _> = ids.iter().copied().zip(made_ids.iter().copied()).collect();
    for (was, now) in &mapping {
        let kind = right.feature(*was).unwrap().kind();
        assert_eq!(
            left.feature(*now).unwrap().kind(),
            &kind.for_copy(made, *now, &mapping).unwrap()
        );
    }
}

#[test]
fn a_part_of_a_group_scaled_flat_is_refused_with_the_group() {
    let mut document = cabinet();
    let mut flat = *Transform::identity().matrix();
    flat[10] = 0.0;
    apply(
        &mut document,
        vec![CanonicalCommand::SetGroupTransform {
            id: MARKS,
            transform: Transform::from_matrix(flat).unwrap(),
        }],
    );
    let picked = source(&document, of_part(OccurrenceId(4)));
    let refusal = plan_copies(&document.current(), &picked, &[shift(1.0, 0.0, 0.0)], None)
        .expect_err("nothing can be placed in a flat group");
    assert!(refusal.reason_text().contains("\"Marks\""), "{refusal}");
}

#[test]
fn joints_between_copied_parts_are_counted_and_stay_with_the_original() {
    let mut document = cabinet();
    let hinge = AssemblyJointKind::Revolute {
        axis: AssemblyJointAxis::new([0.0, 0.0, 1.0], [0.0; 3]),
        limits: Some(AssemblyJointLimits::new(-90.0, 90.0)),
        position_degrees: 0.0,
    };
    apply(
        &mut document,
        vec![
            CanonicalCommand::CreateAssemblyJoint(AssemblyJoint::new(
                AssemblyJointId(1),
                OccurrenceId(2),
                OccurrenceId(3),
                hinge,
            )),
            CanonicalCommand::CreateAssemblyJoint(AssemblyJoint::new(
                AssemblyJointId(2),
                BOARD,
                OccurrenceId(4),
                hinge,
            )),
        ],
    );
    let whole = source(&document, of_group(CABINET));
    // The second one leads out of the cabinet: nothing in the copy misses it.
    assert_eq!(whole.joints_left_with_original(), 1);
    assert_eq!(
        source(&document, of_part(BOARD)).joints_left_with_original(),
        0
    );
    copy(&mut document, &whole, &[shift(0.0, 0.0, 500.0)]);
    assert_eq!(document.current().assembly_joints().count(), 2);
}

/// The places in a component are the copy's own, so its joints are not in the copy either.
#[test]
fn a_joint_within_a_component_is_counted_and_stays_with_the_original() {
    let mut document = cabinet();
    let made = document
        .convert_group_to_component(CABINET, "Cabinet")
        .unwrap();
    let id = made.component_occurrence_id;
    let snapshot = document.current();
    let inside: Vec<_> = (snapshot.scene_query().into_iter())
        .map(|part| part.instance_path)
        .filter(|path| path.root_occurrence() == id && !path.is_root())
        .take(2)
        .collect();
    let joint = AssemblyJoint::new_at_paths(
        AssemblyJointId(1),
        inside[0].clone(),
        inside[1].clone(),
        AssemblyJointKind::Fixed,
    );
    apply(
        &mut document,
        vec![CanonicalCommand::CreateAssemblyJoint(joint)],
    );
    let picked = source(&document, of_part(id));
    assert_eq!(picked.joints_left_with_original(), 1);
    copy(&mut document, &picked, &[shift(0.0, 0.0, 900.0)]);
    assert_eq!(document.current().assembly_joints().count(), 1);
}

#[test]
fn a_copy_of_a_numbered_group_takes_the_next_free_number() {
    let mut document = cabinet();
    let named = |id, name: &str| group(GroupId(id), name, Transform::identity(), None);
    apply(
        &mut document,
        vec![
            named(20, "Cabinet 2"),
            part(5, Transform::identity(), Some(GroupId(20))),
            named(21, "Wall 40"),
            part(6, Transform::identity(), Some(GroupId(21))),
        ],
    );
    let picked = source(
        &document,
        CopyRoots {
            parts: BTreeSet::new(),
            groups: BTreeSet::from([GroupId(20), GroupId(21)]),
        },
    );
    let plan = copy(&mut document, &picked, &[shift(0.0, 0.0, 500.0)]);
    let after = document.current();
    let names = (made_groups(&plan).into_iter())
        .map(|id| after.group(id).unwrap().name().to_owned())
        .collect::<Vec<_>>();
    assert_eq!(names, ["Cabinet 3", "Wall 40 2"]);
}

fn roots(parts: &[u64], groups: &[u64]) -> AssistantCadEntitySelector {
    AssistantCadEntitySelector::Roots {
        occurrence_ids: parts.to_vec(),
        group_ids: groups.to_vec(),
    }
}

fn centres(snapshot: &Snapshot) -> BTreeMap<String, [f64; 3]> {
    snapshot
        .occurrences()
        .map(|part| {
            let world = snapshot.world_transform_for_occurrence(part.id()).unwrap();
            (part.name().to_owned(), world.transform_point([0.0; 3]))
        })
        .collect()
}

#[test]
fn the_typed_copies_take_whole_groups_and_parts_beside_them() {
    let axis = AssistantAxisSpec::OriginDirection {
        origin_mm: [-300.0, -300.0, 0.0],
        direction: [0.0, 0.0, 1.0],
    };
    let selector = roots(&[BOARD.0], &[CABINET.0]);
    let cases = [
        (
            AssistantCadEditOperation::Copy {
                selector: selector.clone(),
                translation_mm: [0.0, 0.0, 700.0],
            },
            1,
        ),
        (
            AssistantCadEditOperation::LinearPattern {
                selector: selector.clone(),
                instances: 3,
                step_mm: [600.0, 0.0, 0.0],
                secondary: Some(AssistantPatternDirection {
                    instances: 2,
                    step_mm: [0.0, 600.0, 0.0],
                }),
            },
            5,
        ),
        (
            AssistantCadEditOperation::CircularPattern {
                selector: selector.clone(),
                instances: 4,
                axis,
                angle_step_degrees: 90.0,
            },
            3,
        ),
        (
            AssistantCadEditOperation::Mirror {
                selector,
                plane_origin_mm: [0.0, -300.0, 0.0],
                plane_normal: [0.0, 1.0, 0.0],
            },
            1,
        ),
    ];
    for (operation, copies) in cases {
        let mut document = cabinet();
        let batch = edit(&document, vec![operation.clone()]);
        document.apply_batch(&batch).unwrap();
        let after = document.current();
        assert_eq!(
            after.occurrences().count(),
            4 * (1 + copies),
            "{operation:?}"
        );
        let cabinets = (after.groups())
            .filter(|group| group.name().starts_with("Cabinet") && group.parent().is_none());
        assert_eq!(cabinets.count(), 1 + copies);
        // Every place is taken once: nothing was copied onto itself or twice.
        let places = centres(&after)
            .into_values()
            .map(|place| place.map(|value| format!("{value:.3}")))
            .collect::<BTreeSet<_>>();
        assert_eq!(places.len(), 4 * (1 + copies), "{operation:?}");
    }
}

#[test]
fn whole_groups_are_refused_where_only_parts_are_taken() {
    let document = cabinet();
    let refusal = plan(
        &document,
        vec![AssistantCadEditOperation::SetColor {
            selector: roots(&[], &[CABINET.0]),
            color: None,
        }],
    )
    .unwrap_err();
    assert_eq!(refusal.target, "operation:0.selector");
    assert!(refusal.repair_hint.contains("occurrences"), "{refusal:?}");

    let copy = |selector| AssistantCadEditOperation::Copy {
        selector,
        translation_mm: [0.0, 0.0, 700.0],
    };
    let refusal = plan(&document, vec![copy(roots(&[], &[99]))]).unwrap_err();
    assert_eq!(refusal.target, "group:99");
    assert!(plan(&document, vec![copy(roots(&[], &[]))]).is_err());
    assert!(plan(&document, vec![copy(roots(&[], &[10, 10]))]).is_err());
}

/// The groups go with everything in them, the hidden board too; the ones around stay.
#[test]
fn a_typed_delete_takes_whole_groups_and_parts_beside_them() {
    let delete = |selector| AssistantCadEditOperation::Delete {
        selector,
        dependency_policy: AssistantCadDeletePolicy::RejectIfReferenced,
    };
    let left = |operations| {
        let mut document = cabinet();
        let batch = edit(&document, operations);
        document.apply_batch(&batch).unwrap();
        let left = document.current();
        let parts: Vec<_> = left.occurrences().map(|part| part.id().0).collect();
        let groups: Vec<_> = left.groups().map(|group| group.id()).collect();
        (parts, groups)
    };
    assert_eq!(
        left(vec![delete(roots(&[], &[CABINET.0]))]),
        (vec![1], Vec::new())
    );
    assert_eq!(
        left(vec![delete(roots(&[1, 4], &[DRAWER.0]))]),
        (vec![2], vec![CABINET, MARKS])
    );
    // The board named beside its group is deleted once.
    assert_eq!(
        left(vec![delete(roots(&[3], &[DRAWER.0, CABINET.0]))]),
        (vec![1], Vec::new())
    );
    let again = plan(
        &cabinet(),
        vec![
            delete(roots(&[], &[CABINET.0])),
            delete(roots(&[], &[DRAWER.0])),
        ],
    );
    let refusal = again.expect_err("the drawer went with the cabinet");
    assert_eq!(refusal.target, format!("group:{}", DRAWER.0), "{refusal:?}");
}

#[test]
fn the_limit_of_copies_counts_the_parts_inside_the_groups() {
    let mut document = cabinet();
    // 60 parts in the cabinet, copied nine times, are 540.
    apply(
        &mut document,
        (5..62)
            .map(|id| part(id, shift(0.0, 0.0, 1.0), Some(CABINET)))
            .collect(),
    );
    let row = |instances| AssistantCadEditOperation::LinearPattern {
        selector: roots(&[], &[CABINET.0]),
        instances,
        step_mm: [600.0, 0.0, 0.0],
        secondary: None,
    };
    assert!(plan(&document, vec![row(9)]).is_ok());
    let refusal = plan(&document, vec![row(10)]).unwrap_err();
    for number in ["9 copies", "60 parts", "540", "512"] {
        assert!(refusal.failed_invariant.contains(number), "{refusal:?}");
    }
    // The limit is the program's: eight and one more copies are over it too.
    let refusal = plan(&document, vec![row(9), row(2)]).unwrap_err();
    for number in ["480", "540", "512"] {
        assert!(refusal.failed_invariant.contains(number), "{refusal:?}");
    }
}

/// A program names the parts of the model it started from: a copy never takes
/// the ID of a part an earlier operation deleted, or a later one would move it.
#[test]
fn a_copy_after_a_delete_takes_no_id_the_program_still_names() {
    let mut document = cabinet();
    let newest = 4;
    let delete = AssistantCadEditOperation::Delete {
        selector: AssistantCadEntitySelector::Occurrences {
            occurrence_ids: vec![newest],
        },
        dependency_policy: AssistantCadDeletePolicy::RejectIfReferenced,
    };
    let copy = |selector| AssistantCadEditOperation::Copy {
        selector,
        translation_mm: [0.0, 0.0, 700.0],
    };
    let refusal = plan(
        &document,
        vec![
            delete.clone(),
            copy(roots(&[BOARD.0], &[])),
            copy(roots(&[newest], &[])),
        ],
    )
    .unwrap_err();
    assert_eq!(refusal.code, "planning.cad_target_deleted");
    let batch = edit(&document, vec![delete, copy(roots(&[BOARD.0], &[]))]);
    document.apply_batch(&batch).unwrap();
    assert!(
        document
            .current()
            .occurrence(OccurrenceId(newest))
            .is_none()
    );
    assert!(document.current().occurrence(OccurrenceId(5)).is_some());
}

/// The name the user gave a part goes with it; the shape's name and a number took its place.
#[test]
fn a_copy_is_named_after_its_part_and_keeps_the_name_after_a_cut() {
    let mut document = cabinet();
    let renamed = |id, name: &str| CanonicalCommand::RenameEntity {
        id: OccurrenceId(id),
        name: name.into(),
    };
    // The second is a number of the shape as well, as the window writes it.
    let given = ["Left door", "Board č. 1", "Board 7"];
    let commands = (2_u64..).zip(given).map(|(id, name)| renamed(id, name));
    apply(&mut document, commands.collect());
    let picked = source(&document, of_group(CABINET));
    let names = |snapshot: &Snapshot, plan: &CopiesPlan| {
        (made_parts(plan).into_iter())
            .map(|id| snapshot.occurrence(id).unwrap().name().to_owned())
            .collect::<BTreeSet<_>>()
    };
    let set = |names: [&str; 3]| names.map(str::to_owned).into();
    let map = [shift(0.0, 0.0, 500.0)];
    let plan = plan_copies(&document.current(), &picked, &map, None).unwrap();
    let copied = names(&with(&document.current(), &plan), &plan);
    assert_eq!(copied, set(["Left door 2", "Board 2", "Board 3"]));

    let gone = picked
        .members()
        .map(|id| CanonicalCommand::DeleteOccurrence { id });
    apply(&mut document, gone.collect());
    let plan = plan_copies(&document.current(), &picked, &map, None).unwrap();
    let pasted = names(&with(&document.current(), &plan), &plan);
    assert_eq!(pasted, set(given));
}

/// A door swung open in one copy of a component stands open in what is copied from that copy.
#[test]
fn a_part_moved_within_a_component_stands_so_in_its_copies() {
    let mut document = cabinet();
    let made = document
        .convert_group_to_component(CABINET, "Cabinet")
        .unwrap();
    let id = made.component_occurrence_id;
    let snapshot = document.current();
    let drawer_board = |snapshot: &Snapshot, id: OccurrenceId| {
        let mut parts = snapshot.scene_query().into_iter();
        let part = parts.find(|part| {
            part.instance_path.root_occurrence() == id && part.occurrence_name == "Board 3"
        });
        part.unwrap()
    };
    let path = drawer_board(&snapshot, id).instance_path;
    apply(
        &mut document,
        vec![CanonicalCommand::ApplyAssemblySolve {
            source_revision: snapshot.revision_id(),
            source_digest: snapshot.canonical_digest(),
            transforms: Vec::new(),
            instance_transforms: vec![(path, shift(0.0, 400.0, 5.0))],
        }],
    );
    let opened = drawer_board(&document.current(), id).transform;
    let picked = source(&document, of_part(id));
    let maps = [shift(0.0, 0.0, 900.0), turn([0.0, 0.0, 1.0], 90.0)];
    let plan = copy(&mut document, &picked, &maps);
    for (copy, map) in made_parts(&plan).into_iter().zip(maps) {
        let stands = drawer_board(&document.current(), copy).transform;
        assert_placed(stands, map.compose(opened));
    }

    // Cut and pasted, and by a typed edit after another operation of the same program.
    apply(
        &mut document,
        vec![CanonicalCommand::DeleteOccurrence { id }],
    );
    let plan = copy(&mut document, &picked, &maps[..1]);
    let pasted = made_parts(&plan)[0];
    let stands = drawer_board(&document.current(), pasted).transform;
    assert_placed(stands, maps[0].compose(opened));
    let by = |z| AssistantCadEditOperation::Copy {
        selector: roots(&[pasted.0], &[]),
        translation_mm: [0.0, 0.0, z],
    };
    let batch = edit(&document, vec![by(1000.0), by(2000.0)]);
    let before = document.current().occurrences().count();
    document.apply_batch(&batch).unwrap();
    let after = document.current();
    assert_eq!(after.occurrences().count(), before + 2);
    for (copy, z) in after.occurrences().skip(before).zip([1000.0, 2000.0]) {
        let moved = shift(0.0, 0.0, z).compose(stands);
        assert_placed(drawer_board(&after, copy.id()).transform, moved);
    }
}
