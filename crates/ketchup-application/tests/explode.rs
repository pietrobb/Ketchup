//! Explode undoes Make component: the parts stand and look as before, in groups again, and
//! a component whose explosion would lose something is refused by name.
use ketchup_application::explode::{ExplodePlan, plan_explode, plan_explode_all};
use ketchup_application::unused_definitions::unused_definitions;
use ketchup_model::document::*;
use ketchup_model::drawing::{DrawingSheet, DrawingSheetId, DrawingSource};
use std::collections::BTreeSet;

const PLATE: DefinitionId = DefinitionId(1);
const KITCHEN: GroupId = GroupId(1);
const CABINET: GroupId = GroupId(2);
const DRAWER: GroupId = GroupId(3);
const SIDE: OccurrenceId = OccurrenceId(1);
const FRONT: OccurrenceId = OccurrenceId(2);
const FRONTS: TagId = TagId(7);
const UNIT: TagId = TagId(8);

fn at(x: f64, y: f64, z: f64) -> Transform {
    Transform::from_translation(x, y, z).unwrap()
}

/// Mirrored across X, twice as long along Y and moved: no rigid placement.
fn mirrored_and_scaled() -> Transform {
    Transform::from_matrix([
        -1.0, 0.0, 0.0, 700.0, 0.0, 2.0, 0.0, 30.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ])
    .unwrap()
}

fn apply(document: &mut DocumentStore, commands: Vec<CanonicalCommand>) {
    document.apply_batch(&CommandBatch::new(commands)).unwrap();
}

fn part(id: OccurrenceId, definition_id: DefinitionId, name: &str, x: f64) -> CanonicalCommand {
    CanonicalCommand::CreateOccurrence {
        id,
        definition_id,
        name: name.into(),
        transform: at(x, 0.0, 0.0),
        parent: None,
        tags: Default::default(),
        visible: true,
    }
}

/// Kitchen { Cabinet { Side, Drawer { Front } } }: a cabinet mirrored in the kitchen, with a
/// coloured, tagged front in a drawer.
fn kitchen() -> DocumentStore {
    let mut document = DocumentStore::new();
    let group = |id, name: &str, parent, transform| CanonicalCommand::CreateGroup {
        id,
        name: name.into(),
        transform,
        parent,
    };
    let tag = |id, name: &str| CanonicalCommand::CreateTag {
        id,
        name: name.into(),
        visible: true,
    };
    let into = |id, parent| CanonicalCommand::SetOccurrenceParent {
        id,
        parent: Some(parent),
    };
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
            tag(FRONTS, "Fronts"),
            tag(UNIT, "Unit"),
            group(KITCHEN, "Kitchen", None, at(1000.0, 0.0, 0.0)),
            group(CABINET, "Cabinet", Some(KITCHEN), mirrored_and_scaled()),
            group(DRAWER, "Drawer", Some(CABINET), at(0.0, 0.0, 200.0)),
            part(SIDE, PLATE, "Side", 5.0),
            part(FRONT, PLATE, "Front", 6.0),
            into(SIDE, CABINET),
            into(FRONT, DRAWER),
            CanonicalCommand::SetOccurrenceColor {
                id: FRONT,
                color: Some([10, 20, 30]),
            },
            CanonicalCommand::SetOccurrenceTags {
                id: FRONT,
                tags: [FRONTS].into(),
            },
        ],
    );
    document
}

/// The kitchen with its cabinet made a component.
fn with_component() -> (DocumentStore, OccurrenceId, DefinitionId) {
    let mut document = kitchen();
    let made = document
        .convert_group_to_component(CABINET, "Cabinet")
        .unwrap();
    (
        document,
        made.component_occurrence_id,
        made.component_definition_id,
    )
}

/// One plate as the user meets it.
#[derive(Clone, Debug, PartialEq)]
struct Seen {
    name: String,
    /// The names of what it is in, the outermost first.
    inside: Vec<String>,
    world: Transform,
    color: Option<[u8; 3]>,
    visible: bool,
    tags: BTreeSet<TagId>,
}

fn seen(snapshot: &Snapshot) -> Vec<Seen> {
    let mut seen = snapshot
        .scene_query()
        .into_iter()
        .filter(|leaf| leaf.definition_id == PLATE)
        .map(|leaf| {
            let root = snapshot
                .occurrence(leaf.instance_path.root_occurrence())
                .unwrap();
            let mut inside = Vec::new();
            let mut parent = root.parent();
            while let Some(id) = parent {
                let group = snapshot.group(id).unwrap();
                inside.insert(0, group.name().to_owned());
                parent = group.parent();
            }
            inside.push(root.name().to_owned());
            let mut tags = root.tags().clone();
            let mut definition_id = root.definition_id();
            for step in leaf.instance_path.steps() {
                match *step {
                    InstancePathStep::Group(local_id) => {
                        let key = LocalGroupKey {
                            definition_id,
                            local_id,
                        };
                        inside.push(snapshot.local_group(key).unwrap().name().to_owned());
                    }
                    InstancePathStep::Occurrence(local_id) => {
                        let key = LocalOccurrenceKey {
                            definition_id,
                            local_id,
                        };
                        let part = snapshot.local_occurrence(key).unwrap();
                        inside.push(part.name().to_owned());
                        tags.extend(part.tags());
                        definition_id = part.definition_id();
                    }
                }
            }
            inside.pop();
            Seen {
                name: leaf.occurrence_name,
                inside,
                world: leaf.transform,
                color: leaf.color,
                visible: leaf.visible,
                tags,
            }
        })
        .collect::<Vec<_>>();
    seen.sort_by(|left, right| (&left.inside, &left.name).cmp(&(&right.inside, &right.name)));
    seen
}

fn explode(document: &mut DocumentStore, id: OccurrenceId) -> ExplodePlan {
    let plan = plan_explode(&document.current(), id, None, None).unwrap();
    apply(document, plan.commands.clone());
    plan
}

#[test]
fn a_group_made_a_component_and_exploded_stands_and_looks_as_before() {
    let mut document = kitchen();
    let before = seen(&document.current());
    let made = document
        .convert_group_to_component(CABINET, "Cabinet")
        .unwrap();
    assert_eq!(seen(&document.current()), before);
    let component = document.current().canonical_digest();

    let plan = explode(&mut document, made.component_occurrence_id);

    let snapshot = document.current();
    assert_eq!(seen(&snapshot), before);
    let cabinet = snapshot.group(plan.group_id).unwrap();
    assert_eq!(cabinet.parent(), Some(KITCHEN));
    assert_eq!(cabinet.transform(), mirrored_and_scaled());
    assert_eq!(plan.occurrence_ids.len(), 2);
    // The last copy took the component's definition with it.
    assert!(snapshot.definition(made.component_definition_id).is_none());
    // The exploded group can be made a component again, and one Undo restores this one.
    document
        .convert_group_to_component(plan.group_id, "Again")
        .unwrap();
    document.undo().unwrap();
    document.undo().unwrap();
    assert_eq!(document.current().canonical_digest(), component);
}

#[test]
fn exploding_one_of_two_copies_leaves_the_other_and_what_the_copy_had_goes_to_its_parts() {
    let (mut document, original, definition) = with_component();
    const COPY: OccurrenceId = OccurrenceId(90);
    const MATERIAL: ClassificationDimensionId = ClassificationDimensionId(1);
    const OAK: ClassificationCategoryId = ClassificationCategoryId(1);
    apply(
        &mut document,
        vec![
            part(COPY, definition, "Cabinet 2", -400.0),
            CanonicalCommand::SetOccurrenceColor {
                id: COPY,
                color: Some([200, 0, 0]),
            },
            CanonicalCommand::SetOccurrenceTags {
                id: COPY,
                tags: [UNIT].into(),
            },
            CanonicalCommand::SetOccurrenceVisibility {
                id: COPY,
                visible: false,
            },
            CanonicalCommand::UpsertClassificationDimension {
                id: MATERIAL,
                name: "Material".into(),
                categories: vec![(OAK, "Oak".into())],
            },
            CanonicalCommand::SetOccurrenceClassification {
                occurrence_id: COPY,
                dimension_id: MATERIAL,
                category_id: Some(OAK),
            },
            CanonicalCommand::SetOccurrenceGrounded {
                id: COPY,
                grounded: true,
            },
        ],
    );
    let before = seen(&document.current());

    let plan = explode(&mut document, COPY);

    let snapshot = document.current();
    let after = seen(&snapshot);
    assert_eq!(after, before);
    let front = after
        .iter()
        .find(|part| part.name == "Front" && part.inside[0] == "Cabinet 2")
        .unwrap();
    assert_eq!(front.color, Some([200, 0, 0]));
    assert_eq!(front.tags, [FRONTS, UNIT].into());
    assert!(!front.visible);
    for id in &plan.occurrence_ids {
        assert_eq!(snapshot.occurrence_classification(*id, MATERIAL), Some(OAK));
        assert!(snapshot.occurrence_is_grounded(*id));
    }
    assert_eq!(
        snapshot.occurrence(original).unwrap().definition_id(),
        definition
    );
    assert!(snapshot.definition(definition).is_some());
}

#[test]
fn a_component_inside_the_component_stays_one_shared_component() {
    let (mut document, cabinet, definition) = with_component();
    const ROW: DefinitionId = DefinitionId(60);
    const ROW_PLACED: OccurrenceId = OccurrenceId(61);
    let nested = |local_id, name: &str, x| CanonicalCommand::CreateLocalOccurrence {
        key: LocalOccurrenceKey {
            definition_id: ROW,
            local_id: LocalOccurrenceId(local_id),
        },
        definition_id: definition,
        name: name.into(),
        transform: at(x, 0.0, 0.0),
        parent: None,
        tags: Default::default(),
        visible: true,
    };
    apply(
        &mut document,
        vec![
            CanonicalCommand::CreateDefinition {
                id: ROW,
                name: "Row".into(),
            },
            nested(1, "Left", 0.0),
            nested(2, "Right", 800.0),
            part(ROW_PLACED, ROW, "Row", 0.0),
            // Its last placed copy goes; the row still holds the component.
            CanonicalCommand::DeleteOccurrence { id: cabinet },
        ],
    );
    let before = seen(&document.current());

    let plan = explode(&mut document, ROW_PLACED);

    let snapshot = document.current();
    assert_eq!(seen(&snapshot), before);
    let names = plan
        .occurrence_ids
        .iter()
        .map(|id| {
            let part = snapshot.occurrence(*id).unwrap();
            assert_eq!(part.definition_id(), definition);
            part.name()
        })
        .collect::<Vec<_>>();
    assert_eq!(names, ["Left", "Right"]);
    assert!(snapshot.definition(ROW).is_none());
}

/// The path of the front in the drawer of `component`.
fn front_of(snapshot: &Snapshot, component: OccurrenceId) -> InstancePath {
    snapshot
        .scene_query()
        .into_iter()
        .find(|leaf| {
            leaf.occurrence_name == "Front" && leaf.instance_path.root_occurrence() == component
        })
        .unwrap()
        .instance_path
}

fn pose(document: &mut DocumentStore, path: InstancePath, transform: Transform) {
    let snapshot = document.current();
    apply(
        document,
        vec![CanonicalCommand::ApplyAssemblySolve {
            source_revision: snapshot.revision_id(),
            source_digest: snapshot.canonical_digest(),
            transforms: Vec::new(),
            instance_transforms: vec![(path, transform)],
        }],
    );
}

#[test]
fn a_part_with_a_place_of_its_own_in_this_copy_stays_there() {
    let (mut document, component, _) = with_component();
    let front = front_of(&document.current(), component);
    pose(&mut document, front, at(6.0, -300.0, 0.0));
    let before = seen(&document.current());

    explode(&mut document, component);

    assert_eq!(seen(&document.current()), before);
}

#[test]
fn a_drawn_component_keeps_its_definition_and_purge_takes_an_unused_one_with_its_parts() {
    let (mut document, component, definition) = with_component();
    apply(
        &mut document,
        vec![CanonicalCommand::CreateDrawingSheet(
            DrawingSheet::new(
                DrawingSheetId(1),
                "Cabinet",
                DrawingSource::Definition(definition),
            )
            .unwrap(),
        )],
    );
    let plan = explode(&mut document, component);
    let snapshot = document.current();
    assert!(snapshot.definition(definition).is_some());
    assert!(unused_definitions(&snapshot).is_empty());

    let mut commands = plan
        .occurrence_ids
        .iter()
        .map(|id| CanonicalCommand::DeleteOccurrence { id: *id })
        .collect::<Vec<_>>();
    commands.push(CanonicalCommand::DeleteDrawingSheet {
        id: DrawingSheetId(1),
    });
    apply(&mut document, commands);
    let unused = unused_definitions(&document.current());
    assert_eq!(unused, [definition, PLATE]);
    let purge = unused
        .into_iter()
        .map(|id| CanonicalCommand::DeleteDefinition { id })
        .collect();
    apply(&mut document, purge);
    assert_eq!(document.current().definitions().count(), 0);
}

#[test]
fn an_explosion_that_would_lose_something_is_refused_and_says_what_to_do() {
    const LOOSE: OccurrenceId = OccurrenceId(70);
    type Setup = fn(OccurrenceId, InstancePath) -> Vec<CanonicalCommand>;
    let cases: Vec<(&str, &str, Setup)> = vec![
        ("canonical.part_in_collection", "Order 7", |component, _| {
            vec![
                CanonicalCommand::CreateCollection {
                    id: CollectionId(1),
                    name: "Order 7".into(),
                },
                CanonicalCommand::SetCollectionOccurrences {
                    id: CollectionId(1),
                    occurrence_ids: vec![component],
                },
            ]
        }),
        ("canonical.part_in_contact_joint", "dowel", |_, front| {
            vec![CanonicalCommand::SetContactJoints {
                joints: vec![ContactJoint {
                    name: "dowel".into(),
                    parts: [front, InstancePath::root(LOOSE)],
                    max_gap_mm: 0.5,
                    fastens: true,
                }],
            }]
        }),
        ("canonical.part_grounded_alone", "Front", |_, front| {
            vec![CanonicalCommand::SetGroundedInstances {
                paths: [front].into(),
            }]
        }),
        ("canonical.part_has_production_code", "F-01", |_, front| {
            vec![CanonicalCommand::SetProductionCode {
                instance_path: front,
                code: Some("F-01".into()),
            }]
        }),
        (
            "canonical.part_in_drawing_sheet",
            "Views",
            |component, _| {
                vec![CanonicalCommand::CreateDrawingSheet(
                    DrawingSheet::new(
                        DrawingSheetId(1),
                        "Views",
                        DrawingSource::RigidAssembly {
                            occurrence_ids: vec![component],
                        },
                    )
                    .unwrap(),
                )]
            },
        ),
        ("explode.own_shape", "Cabinet", |_, _| {
            vec![CanonicalCommand::CreateFeature {
                id: FeatureId(30),
                definition_id: DefinitionId(2),
                name: "Own shape".into(),
                kind: FeatureKind::polygon(&[[0., 0.], [5., 0.], [5., 3.], [0., 3.]]),
            }]
        }),
    ];
    let refused = |document: &DocumentStore, id, code: &str, named: &str| {
        let refusal = plan_explode(&document.current(), id, None, None).unwrap_err();
        assert_eq!(refusal.code(), code, "{refusal}");
        assert!(refusal.reason_text().contains(named), "{refusal}");
        assert!(!refusal.fix_hint_text().is_empty(), "{refusal}");
    };
    for (code, named, setup) in cases {
        let (mut document, component, _) = with_component();
        apply(&mut document, vec![part(LOOSE, PLATE, "Loose", 0.0)]);
        let front = front_of(&document.current(), component);
        apply(&mut document, setup(component, front));
        refused(&document, component, code, named);
    }

    let (mut document, _, _) = with_component();
    apply(&mut document, vec![part(LOOSE, PLATE, "Loose", 0.0)]);
    refused(&document, LOOSE, "explode.not_a_component", "Loose");
    refused(
        &document,
        OccurrenceId(999),
        "explode.occurrence_not_found",
        "999",
    );
}

/// A posed part two components deep: its place goes to the component that is left.
#[test]
fn a_part_moved_in_a_nested_component_stays_there() {
    const HOLDER: OccurrenceId = OccurrenceId(81);
    let (mut document, _, definition) = with_component();
    apply(
        &mut document,
        vec![
            CanonicalCommand::CreateDefinition {
                id: DefinitionId(80),
                name: "Holder".into(),
            },
            CanonicalCommand::CreateLocalOccurrence {
                key: LocalOccurrenceKey {
                    definition_id: DefinitionId(80),
                    local_id: LocalOccurrenceId(1),
                },
                definition_id: definition,
                name: "Inner cabinet".into(),
                transform: Transform::identity(),
                parent: None,
                tags: Default::default(),
                visible: true,
            },
            part(HOLDER, DefinitionId(80), "Holder", 0.0),
        ],
    );
    let front = front_of(&document.current(), HOLDER);
    pose(&mut document, front, at(0.0, 50.0, 0.0));
    let before = seen(&document.current());
    explode(&mut document, HOLDER);
    assert_eq!(seen(&document.current()), before);
}

/// Every copy at once: the definition they share goes with the last, and no two new parts
/// or groups get one number.
#[test]
fn all_copies_of_a_component_explode_in_one_step() {
    let (mut document, original, definition) = with_component();
    const COPY: OccurrenceId = OccurrenceId(90);
    apply(
        &mut document,
        vec![part(COPY, definition, "Cabinet 2", -400.0)],
    );
    let before = seen(&document.current());

    let ids = BTreeSet::from([original, COPY]);
    let plans = plan_explode_all(&document.current(), &ids).unwrap();
    let commands = plans.iter().flat_map(|plan| plan.commands.clone());
    apply(&mut document, commands.collect());

    let snapshot = document.current();
    assert_eq!(seen(&snapshot), before);
    assert!(snapshot.definition(definition).is_none());
    let cabinets = plans.iter().map(|plan| {
        let cabinet = snapshot.group(plan.group_id).unwrap();
        (cabinet.name(), cabinet.parent())
    });
    let cabinets = cabinets.collect::<Vec<_>>();
    assert_eq!(cabinets, [("Cabinet", Some(KITCHEN)), ("Cabinet 2", None)]);
}

/// A dimension on a part goes with it into the component and out of it again, in one step
/// with several components as with one, and still follows it afterwards.
#[test]
fn a_dimension_on_a_part_of_an_exploded_component_still_follows_it() {
    use ketchup_model::annotation::anchor::{DimensionAnchors, anchor_at};
    use ketchup_model::annotation::follow::{DimensionState, followed};
    use ketchup_model::annotation::{Annotation, AnnotationMark};
    let nothing = Default::default();
    let mut document = kitchen();
    let snapshot = document.current();
    let corners = [(SIDE, [0.0, 0.0, 0.0]), (FRONT, [50.0, 30.0, 10.0])].map(|(id, local)| {
        let path = InstancePath::root(id);
        let place = snapshot.resolve_instance_path(&path).unwrap();
        let world = place.world_transform.transform_point(local);
        (world, anchor_at(&snapshot, &nothing, &path, world).ok())
    });
    let [(from_mm, from), (to_mm, to)] = corners;
    assert!(from.is_some() && to.is_some());
    let annotations = vec![Annotation {
        name: "across".into(),
        tags: BTreeSet::new(),
        mark: AnnotationMark::Dimension {
            from_mm,
            to_mm,
            offset_mm: 40.0,
            height_mm: 2.5,
            across: None,
            anchors: Some(Box::new(DimensionAnchors { from, to })),
        },
    }];
    apply(
        &mut document,
        vec![CanonicalCommand::SetAnnotations { annotations }],
    );
    let measured = |document: &DocumentStore| {
        let followed = followed(&document.current(), &nothing);
        assert_eq!(followed.state("across"), Some(&DimensionState::Attached));
        let AnnotationMark::Dimension { from_mm, to_mm, .. } = followed.get("across").unwrap().mark
        else {
            panic!("no dimension");
        };
        [from_mm, to_mm].map(|point| point.map(f64::round))
    };
    let drawn = measured(&document);
    let made = document
        .convert_group_to_component(CABINET, "Cabinet")
        .unwrap();
    assert_eq!(measured(&document), drawn);
    let component = made.component_occurrence_id;
    let copy = OccurrenceId(90);
    apply(
        &mut document,
        vec![part(copy, made.component_definition_id, "Copy", 5000.0)],
    );
    for ids in [vec![component], vec![component, copy]] {
        let ids: BTreeSet<_> = ids.into_iter().collect();
        let plans = plan_explode_all(&document.current(), &ids).unwrap();
        let side = plans[0].occurrence_ids[0];
        let commands = plans.into_iter().flat_map(|plan| plan.commands).collect();
        apply(&mut document, commands);
        assert_eq!(measured(&document), drawn);
        apply(
            &mut document,
            vec![CanonicalCommand::SetOccurrenceTransform {
                id: side,
                transform: at(0.0, 0.0, 77.0),
            }],
        );
        assert_ne!(measured(&document), drawn, "it follows the part it is now");
        document.undo().unwrap();
        document.undo().unwrap();
    }
    let plan = plan_explode(&document.current(), component, None, None).unwrap();
    apply(&mut document, plan.commands);
    assert_eq!(measured(&document), drawn);
}
