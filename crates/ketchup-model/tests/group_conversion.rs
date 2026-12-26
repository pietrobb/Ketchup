//! A group becomes a component without moving, renaming or losing anything in it, and a
//! group that cannot is refused by name instead of losing what the document says about its
//! parts.
use ketchup_geometry::prismatic::{Aabb, CanonicalJoint, JointId};
use ketchup_model::assembly_joint::{AssemblyJoint, AssemblyJointId, AssemblyJointKind};
use ketchup_model::assembly_spring::{
    AssemblySpring, AssemblySpringCharacteristic, AssemblySpringEnd, AssemblySpringId,
    AssemblySpringInstallation,
};
use ketchup_model::document::*;
use ketchup_model::drawing::{DrawingSheet, DrawingSheetId, DrawingSource};

const PLATE: DefinitionId = DefinitionId(1);
const OUTER: GroupId = GroupId(50);
const CABINET: GroupId = GroupId(1);
const DRAWER: GroupId = GroupId(2);
const HARDWARE: GroupId = GroupId(3);
const SIDE: OccurrenceId = OccurrenceId(1);
const FRONT: OccurrenceId = OccurrenceId(2);
const SCREW: OccurrenceId = OccurrenceId(3);
const LOOSE: OccurrenceId = OccurrenceId(4);

fn at(x: f64, y: f64, z: f64) -> Transform {
    Transform::from_translation(x, y, z).unwrap()
}

/// A quarter turn about Z, then `x` along X.
fn turned(x: f64) -> Transform {
    Transform::from_matrix([
        0.0, -1.0, 0.0, x, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ])
    .unwrap()
}

fn group(
    id: GroupId,
    name: &str,
    parent: Option<GroupId>,
    transform: Transform,
) -> CanonicalCommand {
    CanonicalCommand::CreateGroup {
        id,
        name: name.into(),
        transform,
        parent,
    }
}

fn plate(id: OccurrenceId, name: &str, parent: Option<GroupId>, x: f64) -> CanonicalCommand {
    CanonicalCommand::CreateOccurrence {
        id,
        definition_id: PLATE,
        name: name.into(),
        transform: at(x, 0.0, 0.0),
        parent,
        tags: Default::default(),
        visible: true,
    }
}

fn apply(document: &mut DocumentStore, commands: Vec<CanonicalCommand>) {
    document.apply_batch(&CommandBatch::new(commands)).unwrap();
}

/// Outer { Cabinet { Side, Drawer { Front, Hardware (logical) { Screw } } } } and a loose
/// part. The groups and the parts are numbered from 1 each, as a window numbers them.
fn kitchen() -> DocumentStore {
    let mut document = DocumentStore::new();
    apply(
        &mut document,
        vec![
            CanonicalCommand::CreateDefinition {
                id: PLATE,
                name: "Plate".into(),
            },
            CanonicalCommand::CreateFeature {
                id: FeatureId(10),
                definition_id: PLATE,
                name: "Profile".into(),
                kind: FeatureKind::polygon(&[[0., 0.], [50., 0.], [50., 30.], [0., 30.]]),
            },
            CanonicalCommand::CreateFeature {
                id: FeatureId(11),
                definition_id: PLATE,
                name: "Solid".into(),
                kind: FeatureKind::extrusion(FeatureId(10), Dimension::from_decimal("10").unwrap()),
            },
            CanonicalCommand::CreateTag {
                id: TagId(7),
                name: "Fronts".into(),
                visible: true,
            },
            group(OUTER, "Kitchen", None, at(1000.0, 0.0, 0.0)),
            group(CABINET, "Cabinet", Some(OUTER), turned(100.0)),
            group(DRAWER, "Drawer", Some(CABINET), at(0.0, 0.0, 200.0)),
            group(HARDWARE, "Hardware", Some(DRAWER), at(0.0, 7.0, 0.0)),
            CanonicalCommand::SetGroupLogical {
                id: HARDWARE,
                logical: true,
            },
            plate(SIDE, "Side", Some(CABINET), 5.0),
            plate(FRONT, "Front", Some(DRAWER), 6.0),
            plate(SCREW, "Screw", Some(HARDWARE), 8.0),
            plate(LOOSE, "Loose", None, 0.0),
            CanonicalCommand::SetOccurrenceColor {
                id: FRONT,
                color: Some([10, 20, 30]),
            },
            CanonicalCommand::SetOccurrenceTags {
                id: FRONT,
                tags: [TagId(7)].into(),
            },
            CanonicalCommand::SetOccurrenceVisibility {
                id: SCREW,
                visible: false,
            },
        ],
    );
    document
}

/// Every part that has a shape: its name, place, colour and visibility.
fn parts(snapshot: &Snapshot) -> Vec<(String, Transform, Option<[u8; 3]>, bool)> {
    let mut parts = snapshot
        .scene_query()
        .into_iter()
        .filter(|part| part.definition_id == PLATE)
        .map(|part| {
            (
                part.occurrence_name,
                part.transform,
                part.color,
                part.visible,
            )
        })
        .collect::<Vec<_>>();
    parts.sort_by(|left, right| left.0.cmp(&right.0));
    parts
}

#[test]
fn a_nested_group_with_the_numbers_of_its_parts_becomes_a_component_in_place() {
    let mut document = kitchen();
    let before = parts(&document.current());
    let digest = document.current().canonical_digest();

    let converted = document
        .convert_group_to_component(CABINET, "Cabinet")
        .unwrap();

    let snapshot = document.current();
    assert_eq!(parts(&snapshot), before);
    let component = snapshot
        .occurrence(converted.component_occurrence_id)
        .unwrap();
    assert_eq!(component.parent(), Some(OUTER));
    let groups = snapshot.local_groups().collect::<Vec<_>>();
    let [drawer] = groups[..] else {
        panic!("only the drawer is a group of the component: {groups:?}")
    };
    assert_eq!(drawer.name(), "Drawer");
    assert_eq!(drawer.parent(), None);
    let member = |name: &str| {
        snapshot
            .local_occurrences()
            .find(|part| part.name() == name)
            .unwrap()
    };
    assert_eq!(member("Side").parent(), None);
    assert_eq!(member("Front").parent(), Some(drawer.key().local_id));
    assert_eq!(*member("Front").tags(), [TagId(7)].into());
    // The logical group around the screw is gone; the screw is in the drawer, where it was.
    assert_eq!(member("Screw").parent(), Some(drawer.key().local_id));
    assert!(snapshot.group(HARDWARE).is_none());

    // The mapping names the same places as the document.
    let screw = converted.resolve_old_path(&WorldEntityPath {
        groups: vec![OUTER, CABINET, DRAWER, HARDWARE],
        occurrence: Some(SCREW),
    });
    let MappingResolution::Resolved { new_path, .. } = screw else {
        panic!("{screw:?}")
    };
    assert_eq!(
        snapshot
            .resolve_instance_path(&new_path)
            .unwrap()
            .world_transform,
        before[2].1
    );

    document.undo().unwrap();
    assert_eq!(document.current().canonical_digest(), digest);
}

#[test]
fn a_component_stands_on_the_ground_when_all_its_parts_did() {
    let mut document = kitchen();
    let grounded = |ids: &[OccurrenceId]| {
        ids.iter()
            .map(|id| CanonicalCommand::SetOccurrenceGrounded {
                id: *id,
                grounded: true,
            })
            .collect::<Vec<_>>()
    };
    apply(&mut document, grounded(&[SIDE, FRONT]));
    let error = document
        .convert_group_to_component(CABINET, "Cabinet")
        .err();
    assert!(
        matches!(
            &error,
            Some(CanonicalError::PartHeld(held))
                if held.name == "Side" && held.holder == PartHolder::Grounding
        ),
        "{error:?}"
    );

    apply(&mut document, grounded(&[SCREW]));
    let converted = document
        .convert_group_to_component(CABINET, "Cabinet")
        .unwrap();
    assert!(
        document
            .current()
            .occurrence_is_grounded(converted.component_occurrence_id)
    );
}

#[test]
fn what_the_document_says_about_a_part_refuses_the_conversion_and_is_kept() {
    let front = || InstancePath::root(FRONT);
    let loose = || InstancePath::root(LOOSE);
    let volume = Aabb::new([0.0; 3], [5.0; 3]).unwrap();
    let cases: Vec<(&str, Vec<CanonicalCommand>)> = vec![
        (
            "canonical.part_in_collection",
            vec![
                CanonicalCommand::CreateCollection {
                    id: CollectionId(1),
                    name: "Order 7".into(),
                },
                CanonicalCommand::SetCollectionOccurrences {
                    id: CollectionId(1),
                    occurrence_ids: vec![FRONT, LOOSE],
                },
            ],
        ),
        (
            "canonical.part_in_assembly_joint",
            vec![CanonicalCommand::CreateAssemblyJoint(AssemblyJoint::new(
                AssemblyJointId(1),
                LOOSE,
                FRONT,
                AssemblyJointKind::Fixed,
            ))],
        ),
        (
            "canonical.part_in_assembly_spring",
            vec![CanonicalCommand::CreateAssemblySpring(AssemblySpring::new(
                AssemblySpringId(1),
                AssemblySpringEnd::on_occurrence(LOOSE, [0.0; 3]),
                AssemblySpringEnd::on_occurrence(FRONT, [0.0; 3]),
                AssemblySpringCharacteristic {
                    stiffness_n_per_mm: 25.0,
                    free_length_mm: 120.0,
                    allowed_compression_mm: 40.0,
                    allowed_extension_mm: 40.0,
                },
                AssemblySpringInstallation::PreloadN(0.0),
            ))],
        ),
        (
            "canonical.part_in_joint",
            vec![CanonicalCommand::UpsertJoint(
                CanonicalJoint::new(JointId(1), front().into(), loose().into(), volume).unwrap(),
            )],
        ),
        (
            "canonical.part_in_contact_joint",
            vec![CanonicalCommand::SetContactJoints {
                joints: vec![ContactJoint {
                    name: "dowel".into(),
                    parts: [front(), loose()],
                    max_gap_mm: 0.5,
                    fastens: true,
                }],
            }],
        ),
        (
            "canonical.part_grounded_alone",
            vec![CanonicalCommand::SetGroundedInstances {
                paths: [front()].into(),
            }],
        ),
        (
            "canonical.part_has_production_code",
            vec![CanonicalCommand::SetProductionCode {
                instance_path: front(),
                code: Some("F-01".into()),
            }],
        ),
        (
            "canonical.part_in_drawing_sheet",
            vec![CanonicalCommand::CreateDrawingSheet(
                DrawingSheet::new(
                    DrawingSheetId(1),
                    "Fronts",
                    DrawingSource::RigidAssembly {
                        occurrence_ids: vec![FRONT, LOOSE],
                    },
                )
                .unwrap(),
            )],
        ),
    ];
    for (code, commands) in cases {
        let mut document = kitchen();
        apply(&mut document, commands);
        let before = document.current().canonical_digest();
        let refused = document
            .current()
            .check_component_parts(&[SIDE, FRONT, SCREW].into());
        let error = document
            .convert_group_to_component(CABINET, "Cabinet")
            .err()
            .unwrap_or_else(|| panic!("{code}: the group was converted"));
        assert_eq!(error.code(), code, "{error}");
        assert!(error.to_string().contains("\"Front\""), "{error}");
        assert_eq!(refused, Err(error));
        assert_eq!(document.current().canonical_digest(), before);
    }
}

/// A component has one category in each classification, so the one of a single part would be
/// lost.
#[test]
fn a_category_only_some_parts_have_refuses_the_conversion_by_name() {
    let mut document = kitchen();
    let material = ClassificationDimensionId(1);
    let (oak, pine) = (ClassificationCategoryId(1), ClassificationCategoryId(2));
    let set = |id, category| CanonicalCommand::SetOccurrenceClassification {
        occurrence_id: id,
        dimension_id: material,
        category_id: Some(category),
    };
    apply(
        &mut document,
        vec![
            CanonicalCommand::UpsertClassificationDimension {
                id: material,
                name: "Material".into(),
                categories: vec![(oak, "Oak".into()), (pine, "Pine".into())],
            },
            set(SIDE, oak),
            set(FRONT, oak),
            set(SCREW, pine),
        ],
    );
    let refused = document
        .convert_group_to_component(CABINET, "Cabinet")
        .err()
        .unwrap();
    assert_eq!(refused.code(), "canonical.part_category_alone");
    let said = refused.to_string();
    assert!(
        said.contains("\"Side\"") && said.contains("\"Material: Oak\""),
        "{said}"
    );

    apply(&mut document, vec![set(SCREW, oak)]);
    let converted = document
        .convert_group_to_component(CABINET, "Cabinet")
        .unwrap();
    let kept = document
        .current()
        .occurrence_classification(converted.component_occurrence_id, material);
    assert_eq!(kept, Some(oak));
}

/// A part moved within its copy of a component stands there when that copy goes into another
/// component.
#[test]
fn a_nested_component_keeps_the_places_of_its_parts_in_this_copy() {
    let mut document = kitchen();
    let drawer = document
        .convert_group_to_component(DRAWER, "Drawer")
        .unwrap()
        .component_occurrence_id;
    let snapshot = document.current();
    let front = snapshot
        .scene_query()
        .into_iter()
        .find(|part| part.occurrence_name == "Front")
        .unwrap();
    assert_eq!(front.instance_path.root_occurrence(), drawer);
    apply(
        &mut document,
        vec![CanonicalCommand::ApplyAssemblySolve {
            source_revision: snapshot.revision_id(),
            source_digest: snapshot.canonical_digest(),
            transforms: Vec::new(),
            instance_transforms: vec![(front.instance_path, at(6.0, -300.0, 0.0))],
        }],
    );
    let before = parts(&document.current());
    document
        .convert_group_to_component(CABINET, "Cabinet")
        .unwrap();
    assert_eq!(parts(&document.current()), before);
}
