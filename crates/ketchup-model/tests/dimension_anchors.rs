//! A dimension on the model follows the parts it measures: it moves, turns and grows with
//! them, and says that it measures nothing once what it measured is gone (R1223og-SN-2).
use ketchup_model::annotation::anchor::{DimensionAnchors, NoAnchor, Place, anchor_at};
use ketchup_model::annotation::follow::{
    DimensionEnd, DimensionState, FollowedAnnotations, LostWhy, UNKNOWN_VALUE, followed,
};
use ketchup_model::annotation::{Annotation, AnnotationMark, DecimalMark};
use ketchup_model::document::*;
use ketchup_model::drawing::{
    DrawingMargins, DrawingPageOrientation, DrawingPageSize, DrawingPageTemplate, DrawingScale,
    DrawingSheet, DrawingSheetId, DrawingSource, DrawingTitleBlock,
};
use ketchup_model::exact_product::{ExactFaceRole, ExactResultRegistry};
use ketchup_model::persistence;
use ketchup_model::testing::box_package;
use std::collections::BTreeSet;
use std::sync::Arc;

const BOARD: DefinitionId = DefinitionId(1);
const OUTLINE: FeatureId = FeatureId(10);
const SOLID: FeatureId = FeatureId(11);
const FIRST: OccurrenceId = OccurrenceId(1);
const SECOND: OccurrenceId = OccurrenceId(2);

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

fn apply(document: &mut DocumentStore, commands: Vec<CanonicalCommand>) {
    document.apply_batch(&CommandBatch::new(commands)).unwrap();
}

fn board(id: OccurrenceId, name: &str, transform: Transform) -> CanonicalCommand {
    CanonicalCommand::CreateOccurrence {
        id,
        definition_id: BOARD,
        name: name.into(),
        transform,
        parent: None,
        tags: BTreeSet::new(),
        visible: true,
    }
}

/// A board 300 × 100 × 18 at the origin and the same one 1000 further along X.
fn boards() -> DocumentStore {
    let mut document = DocumentStore::new();
    let outline = FeatureKind::polygon(&[[0., 0.], [300., 0.], [300., 100.], [0., 100.]]);
    apply(
        &mut document,
        vec![
            CanonicalCommand::CreateDefinition {
                id: BOARD,
                name: "Board".into(),
            },
            CanonicalCommand::CreateFeature {
                id: OUTLINE,
                definition_id: BOARD,
                name: "Outline".into(),
                kind: outline,
            },
            CanonicalCommand::CreateFeature {
                id: SOLID,
                definition_id: BOARD,
                name: "Solid".into(),
                kind: FeatureKind::extrusion(OUTLINE, Dimension::from_decimal("18").unwrap()),
            },
            board(FIRST, "Left", at(0.0, 0.0, 0.0)),
            board(SECOND, "Right", at(1000.0, 0.0, 0.0)),
        ],
    );
    document
}

/// Draws dimension `name` between two points, each on the part given with it.
fn draw(document: &mut DocumentStore, name: &str, ends: [(Option<&InstancePath>, [f64; 3]); 2]) {
    let snapshot = document.current();
    let registry = ExactResultRegistry::default();
    let [from, to] = ends.map(|(part, point)| {
        part.map(|part| anchor_at(&snapshot, &registry, part, point).expect("a point of the part"))
    });
    let mut annotations = snapshot.annotations().to_vec();
    annotations.push(Annotation {
        name: name.into(),
        tags: BTreeSet::new(),
        mark: AnnotationMark::Dimension {
            from_mm: ends[0].1,
            to_mm: ends[1].1,
            offset_mm: 40.0,
            height_mm: 2.5,
            across: None,
            anchors: Some(Box::new(DimensionAnchors { from, to })),
        },
    });
    apply(
        document,
        vec![CanonicalCommand::SetAnnotations { annotations }],
    );
}

fn now(document: &DocumentStore) -> FollowedAnnotations {
    followed(&document.current(), &ExactResultRegistry::default())
}

/// Where dimension `name` measures from and to, and the text it writes.
fn drawn(annotations: &FollowedAnnotations, name: &str) -> ([f64; 3], [f64; 3], String) {
    let annotation = annotations.get(name).unwrap();
    let AnnotationMark::Dimension { from_mm, to_mm, .. } = annotation.mark else {
        panic!("{name} is no dimension");
    };
    let text = annotations.text(annotation, DecimalMark::Point).unwrap();
    (from_mm, to_mm, text)
}

fn lost(annotations: &FollowedAnnotations, name: &str) -> (DimensionEnd, String, LostWhy, f64) {
    match annotations.state(name) {
        Some(DimensionState::Lost(lost)) => (
            lost.end,
            lost.part_name.clone(),
            lost.why,
            lost.drawn_mm.round(),
        ),
        state => panic!("{name} is not lost: {state:?}"),
    }
}

fn outline(points_mm: &[[f64; 2]]) -> CanonicalCommand {
    CanonicalCommand::SetProfilePoints {
        id: OUTLINE,
        points_mm: points_mm.to_vec(),
    }
}

/// The width of the first board, along its front bottom edge.
fn width(document: &mut DocumentStore) {
    let part = InstancePath::root(FIRST);
    draw(
        document,
        "width",
        [
            (Some(&part), [0.0, 0.0, 0.0]),
            (Some(&part), [300.0, 0.0, 0.0]),
        ],
    );
}

#[test]
fn it_moves_and_turns_with_its_part_and_nothing_is_written_back() {
    let mut document = boards();
    width(&mut document);
    let stored = document.current().annotations().to_vec();
    apply(
        &mut document,
        vec![CanonicalCommand::SetOccurrenceTransform {
            id: FIRST,
            transform: turned(50.0),
        }],
    );
    let annotations = now(&document);
    let (from, to, text) = drawn(&annotations, "width");
    assert_eq!(
        (from, to, text.as_str()),
        ([50.0, 0.0, 0.0], [50.0, 300.0, 0.0], "300")
    );
    assert_eq!(annotations.state("width"), Some(&DimensionState::Attached));
    assert_eq!(document.current().annotations(), stored);
}

#[test]
fn it_goes_with_either_end_of_a_board_made_longer_and_undo_brings_it_back() {
    for (from_x, to_x) in [(0.0, 420.0), (-120.0, 300.0), (-50.0, 500.0)] {
        let mut document = boards();
        width(&mut document);
        apply(
            &mut document,
            vec![outline(&[
                [from_x, 0.],
                [to_x, 0.],
                [to_x, 100.],
                [from_x, 100.],
            ])],
        );
        let (from, to, text) = drawn(&now(&document), "width");
        assert_eq!((from, to), ([from_x, 0.0, 0.0], [to_x, 0.0, 0.0]));
        assert_eq!(text, format!("{}", to_x - from_x));
        document.undo().unwrap();
        assert_eq!(drawn(&now(&document), "width").2, "300");
        document.redo().unwrap();
        assert_eq!(
            drawn(&now(&document), "width").2,
            format!("{}", to_x - from_x)
        );
    }
}

#[test]
fn a_height_follows_the_height_of_the_solid() {
    let mut document = boards();
    let part = InstancePath::root(FIRST);
    draw(
        &mut document,
        "height",
        [
            (Some(&part), [300.0, 100.0, 0.0]),
            (Some(&part), [300.0, 100.0, 18.0]),
        ],
    );
    apply(
        &mut document,
        vec![CanonicalCommand::SetFeatureDimension {
            id: SOLID,
            dimension: Dimension::from_decimal("25").unwrap(),
        }],
    );
    let (_, to, text) = drawn(&now(&document), "height");
    assert_eq!((to, text.as_str()), ([300.0, 100.0, 25.0], "25"));
}

/// One corner stays on the board, one is on neither end, as at a step cut in it.
#[test]
fn a_corner_on_no_end_keeps_its_place_until_it_is_gone() {
    let step = |x: f64| {
        [
            [0., 0.],
            [300., 0.],
            [300., 60.],
            [x, 60.],
            [x, 100.],
            [0., 100.],
        ]
    };
    let mut document = boards();
    apply(&mut document, vec![outline(&step(200.0))]);
    let part = InstancePath::root(FIRST);
    draw(
        &mut document,
        "step",
        [
            (Some(&part), [0.0, 100.0, 0.0]),
            (Some(&part), [200.0, 60.0, 0.0]),
        ],
    );
    apply(
        &mut document,
        vec![CanonicalCommand::SetFeatureDimension {
            id: SOLID,
            dimension: Dimension::from_decimal("30").unwrap(),
        }],
    );
    assert_eq!(
        now(&document).state("step"),
        Some(&DimensionState::Attached)
    );
    apply(&mut document, vec![outline(&step(150.0))]);
    let annotations = now(&document);
    assert_eq!(
        lost(&annotations, "step"),
        (
            DimensionEnd::Second,
            "Left".into(),
            LostWhy::PointGone,
            204.0
        )
    );
    assert_eq!(drawn(&annotations, "step").2, UNKNOWN_VALUE);
}

/// The nearest corner that is left is not the one it measured.
#[test]
fn a_corner_cut_off_or_rounded_is_lost_not_the_nearest_one() {
    let cut = vec![[0., 0.], [290., 0.], [300., 10.], [300., 100.], [0., 100.]];
    let mut round = vec![[0.0, 0.0]];
    round.extend((0..=8).map(|step| {
        let angle = std::f64::consts::FRAC_PI_2 * f64::from(step) / 8.0;
        [290.0 + 10.0 * angle.sin(), 10.0 - 10.0 * angle.cos()]
    }));
    round.extend([[300., 100.], [0., 100.]]);
    for points in [cut, round] {
        let mut document = boards();
        width(&mut document);
        apply(&mut document, vec![outline(&points)]);
        let annotations = now(&document);
        assert_eq!(
            lost(&annotations, "width"),
            (
                DimensionEnd::Second,
                "Left".into(),
                LostWhy::PointGone,
                300.0
            )
        );
        assert_eq!(drawn(&annotations, "width").1, [300.0, 0.0, 0.0]);
        document.undo().unwrap();
        assert_eq!(drawn(&now(&document), "width").2, "300");
    }
}

/// Nothing says which of two corners was meant when each went with one of the two sides the
/// point was on.
#[test]
fn two_corners_that_could_be_it_are_said_to_be_two() {
    let mut document = boards();
    let part = InstancePath::root(FIRST);
    // The corner at the right end, in the middle of the board's depth.
    apply(
        &mut document,
        vec![outline(&[
            [0., 0.],
            [300., 0.],
            [300., 50.],
            [300., 100.],
            [0., 100.],
        ])],
    );
    draw(
        &mut document,
        "half",
        [
            (Some(&part), [0.0, 0.0, 0.0]),
            (Some(&part), [300.0, 50.0, 0.0]),
        ],
    );
    // The end is at 320 and the middle of the depth at 80 now: one corner went with the end,
    // one with the middle, and none with both.
    apply(
        &mut document,
        vec![outline(&[
            [0., 0.],
            [320., 0.],
            [320., 50.],
            [300., 50.],
            [300., 80.],
            [310., 80.],
            [310., 160.],
            [0., 160.],
        ])],
    );
    let annotations = now(&document);
    assert_eq!(
        lost(&annotations, "half").2,
        LostWhy::Ambiguous,
        "{:?}",
        annotations.get("half")
    );
}

/// The middle of an edge is known before the body is evaluated: it goes with the middle of
/// the board, and is lost when the edge of a step moves away from it.
#[test]
fn the_middle_of_an_edge_is_followed_before_the_body_is_evaluated() {
    let part = InstancePath::root(FIRST);
    let mut document = boards();
    draw(
        &mut document,
        "half",
        [
            (Some(&part), [0.0, 0.0, 18.0]),
            (Some(&part), [150.0, 0.0, 18.0]),
        ],
    );
    let longer = [[0., 0.], [400., 0.], [400., 100.], [0., 100.]];
    apply(&mut document, vec![outline(&longer)]);
    assert_eq!(drawn(&now(&document), "half").2, "200");

    let step = |x: f64| {
        let corners = [[0., 0.], [300., 0.], [300., 60.], [x, 60.], [x, 100.]];
        outline(&[&corners[..], &[[0., 100.]]].concat())
    };
    apply(&mut document, vec![step(200.0)]);
    draw(
        &mut document,
        "step",
        [
            (Some(&part), [0.0, 0.0, 18.0]),
            (Some(&part), [200.0, 80.0, 18.0]),
        ],
    );
    apply(&mut document, vec![step(250.0)]);
    assert_eq!(lost(&now(&document), "step").2, LostWhy::PointGone);
}

/// Measured from end to end between the middles of the end edges, a board is still as long
/// once one of its corners is cut off, which moves the middle of that edge.
#[test]
fn a_length_from_middle_to_middle_outlives_a_corner_cut_off() {
    let part = InstancePath::root(FIRST);
    let mut document = boards();
    draw(
        &mut document,
        "length",
        [
            (Some(&part), [0.0, 50.0, 18.0]),
            (Some(&part), [300.0, 50.0, 18.0]),
        ],
    );
    let cut = [[10., 0.], [340., 0.], [340., 120.], [0., 120.], [0., 10.]];
    apply(&mut document, vec![outline(&cut)]);
    let annotations = now(&document);
    let (from, to, text) = drawn(&annotations, "length");
    assert_eq!(annotations.state("length"), Some(&DimensionState::Attached));
    assert_eq!(
        (from, to, text.as_str()),
        ([0.0, 60.0, 18.0], [340.0, 60.0, 18.0], "340")
    );
}

/// What is under a point in the middle of a face shows only once the body is evaluated.
#[test]
fn a_point_no_edge_tells_of_waits_for_the_body() {
    let document = boards();
    let snapshot = document.current();
    let nothing = ExactResultRegistry::default();
    let on = |id: u64, point| {
        let part = InstancePath::root(OccurrenceId(id));
        anchor_at(&snapshot, &nothing, &part, point)
    };
    assert_eq!(on(1, [100.0, 50.0, 18.0]), Err(NoAnchor::NotEvaluated));
    assert_eq!(on(9, [100.0, 50.0, 18.0]), Err(NoAnchor::Nothing));
    let edge = on(1, [100.0, 0.0, 18.0]).unwrap();
    assert_eq!(edge.place, Place::Edge);
}

/// A circle that is only drawn has its rim: a diameter follows it when it is drawn larger,
/// and a document keeps every kind of place as it is.
#[test]
fn a_diameter_of_a_drawn_circle_follows_it_and_reopens_as_saved() {
    let mut document = DocumentStore::new();
    let circle = |radius: f64| {
        let half = |from: f64| ProfileSegment::CircularArc {
            start_mm: [40.0 + from, 30.0],
            end_mm: [40.0 - from, 30.0],
            center_mm: [40.0, 30.0],
            clockwise: false,
        };
        CanonicalCommand::CreateFeature {
            id: OUTLINE,
            definition_id: BOARD,
            name: "Circle".into(),
            kind: FeatureKind::Profile {
                segments: vec![half(radius), half(-radius)],
                closed: true,
            },
        }
    };
    apply(
        &mut document,
        vec![
            CanonicalCommand::CreateDefinition {
                id: BOARD,
                name: "Disc".into(),
            },
            circle(50.0),
            board(FIRST, "Disc", turned(0.0)),
        ],
    );
    let part = InstancePath::root(FIRST);
    // 3-4-5 from the centre, which a quarter turn put at (-30, 40).
    draw(
        &mut document,
        "across",
        [
            (Some(&part), [0.0, 80.0, 0.0]),
            (Some(&part), [-60.0, 0.0, 0.0]),
        ],
    );
    draw(
        &mut document,
        "radius",
        [
            (Some(&part), [-30.0, 40.0, 0.0]),
            (Some(&part), [0.0, 80.0, 0.0]),
        ],
    );
    assert_eq!(drawn(&now(&document), "across").2, "100");
    apply(
        &mut document,
        vec![
            CanonicalCommand::DeleteFeature { id: OUTLINE },
            circle(60.0),
        ],
    );
    let annotations = now(&document);
    assert_eq!(drawn(&annotations, "across").2, "120");
    assert_eq!(drawn(&annotations, "radius").2, "60");
    let reopened = persistence::load(&persistence::save(&document.current())).unwrap();
    assert_eq!(
        reopened.snapshot().annotations(),
        document.current().annotations()
    );
    assert_eq!(
        followed(&reopened.snapshot(), &ExactResultRegistry::default()),
        annotations
    );
}

#[test]
fn it_measures_between_two_parts_whichever_of_them_moves() {
    let mut document = boards();
    let (left, right) = (InstancePath::root(FIRST), InstancePath::root(SECOND));
    draw(
        &mut document,
        "gap",
        [
            (Some(&left), [300.0, 0.0, 0.0]),
            (Some(&right), [1000.0, 0.0, 0.0]),
        ],
    );
    let place = |id, transform| CanonicalCommand::SetOccurrenceTransform { id, transform };
    apply(&mut document, vec![place(SECOND, at(900.0, 0.0, 0.0))]);
    assert_eq!(drawn(&now(&document), "gap").2, "600");
    apply(&mut document, vec![place(FIRST, at(100.0, 0.0, 0.0))]);
    assert_eq!(drawn(&now(&document), "gap").2, "500");
    apply(&mut document, vec![place(FIRST, at(600.0, 0.0, 0.0))]);
    let annotations = now(&document);
    assert_eq!(lost(&annotations, "gap").2, LostWhy::PointsMeet);
    // It is drawn as it was, not as a point.
    assert_ne!(
        drawn(&annotations, "gap").0,
        drawn(&annotations, "gap").1,
        "a dimension with no length cannot be drawn"
    );
}

#[test]
fn an_end_on_no_part_stays_where_it_is() {
    let mut document = boards();
    let left = InstancePath::root(FIRST);
    draw(
        &mut document,
        "to the wall",
        [(None, [-500.0, 0.0, 0.0]), (Some(&left), [0.0, 0.0, 0.0])],
    );
    apply(
        &mut document,
        vec![CanonicalCommand::SetOccurrenceTransform {
            id: FIRST,
            transform: at(100.0, 0.0, 0.0),
        }],
    );
    let annotations = now(&document);
    assert_eq!(drawn(&annotations, "to the wall").2, "600");
    assert_eq!(
        annotations.state("to the wall"),
        Some(&DimensionState::Fixed)
    );
}

#[test]
fn a_dimension_set_off_upright_stays_square_to_what_it_measures() {
    let mut document = boards();
    width(&mut document);
    let mut annotations = document.current().annotations().to_vec();
    let AnnotationMark::Dimension { across, .. } = &mut annotations[0].mark else {
        unreachable!("drawn above");
    };
    *across = Some([0.0, 1.0, 0.0]);
    apply(
        &mut document,
        vec![
            CanonicalCommand::SetAnnotations { annotations },
            outline(&[[0., 0.], [300., 40.], [300., 100.], [0., 100.]]),
        ],
    );
    let annotations = now(&document);
    let AnnotationMark::Dimension {
        from_mm,
        to_mm,
        across: Some(across),
        ..
    } = annotations.get("width").unwrap().mark
    else {
        panic!("it lost the way it is set off");
    };
    let along: Vec<_> = (0..3).map(|axis| to_mm[axis] - from_mm[axis]).collect();
    let dot: f64 = (0..3).map(|axis| along[axis] * across[axis]).sum();
    assert!(dot.abs() < 1e-9, "{across:?} is not square to {along:?}");
    assert!(across[1] > 0.0);
}

/// A part made in the same step with the number of the deleted one is another part.
#[test]
fn a_deleted_part_is_named_and_its_number_is_not_taken_for_it() {
    for again in [false, true] {
        let mut document = boards();
        width(&mut document);
        let mut commands = vec![
            CanonicalCommand::SetOccurrenceTransform {
                id: FIRST,
                transform: at(0.0, 70.0, 0.0),
            },
            CanonicalCommand::DeleteOccurrence { id: FIRST },
        ];
        if again {
            commands.push(board(FIRST, "Another", at(0.0, 500.0, 0.0)));
        }
        apply(&mut document, commands);
        let annotations = now(&document);
        assert_eq!(
            lost(&annotations, "width"),
            (
                DimensionEnd::First,
                "Left".into(),
                LostWhy::PartDeleted,
                300.0
            )
        );
        // Where it was last, not where it was clicked.
        let (from, to, text) = drawn(&annotations, "width");
        assert_eq!((from, to), ([0.0, 70.0, 0.0], [300.0, 70.0, 0.0]));
        assert_eq!(text, UNKNOWN_VALUE);
        assert_eq!(annotations.lost().count(), 1);
        document.undo().unwrap();
        assert_eq!(drawn(&now(&document), "width").2, "300");
    }
}

/// A round outline has no corner known before it is evaluated: nothing is said of it until
/// the bodies are there, and then what they have.
#[test]
fn a_part_that_is_not_evaluated_yet_is_said_to_be_unchecked() {
    let mut document = boards();
    width(&mut document);
    apply(
        &mut document,
        vec![CanonicalCommand::CreateFeature {
            id: FeatureId(12),
            definition_id: BOARD,
            name: "Rounded".into(),
            kind: FeatureKind::RigidTransform {
                target: SOLID,
                transform: at(0.0, 0.0, 0.0),
            },
        }],
    );
    let annotations = now(&document);
    assert_eq!(annotations.state("width"), Some(&DimensionState::Unchecked));
    assert_eq!(drawn(&annotations, "width").2, UNKNOWN_VALUE);
    assert_eq!(annotations.unchecked().count(), 1);

    document.undo().unwrap();
    let snapshot = document.current();
    let faces = [
        ExactFaceRole::Top,
        ExactFaceRole::Bottom,
        ExactFaceRole::LinearSide,
    ];
    let package = box_package(&snapshot, BOARD, SOLID, "board", &faces).unwrap();
    let registry = ExactResultRegistry::accept(&snapshot, [Arc::new(package)]).unwrap();
    let annotations = followed(&snapshot, &registry);
    assert_eq!(annotations.state("width"), Some(&DimensionState::Attached));
    assert_eq!(drawn(&annotations, "width").2, "300");
}

#[test]
fn a_part_in_a_component_is_followed_through_the_groups_it_lies_in() {
    const CABINET: DefinitionId = DefinitionId(5);
    const PLACED: OccurrenceId = OccurrenceId(9);
    let side = LocalOccurrenceKey {
        definition_id: CABINET,
        local_id: LocalOccurrenceId(3),
    };
    let mut document = boards();
    apply(
        &mut document,
        vec![
            CanonicalCommand::CreateDefinition {
                id: CABINET,
                name: "Cabinet".into(),
            },
            CanonicalCommand::CreateLocalOccurrence {
                key: side,
                definition_id: BOARD,
                name: "Side".into(),
                transform: at(0.0, 0.0, 200.0),
                parent: None,
                tags: BTreeSet::new(),
                visible: true,
            },
            CanonicalCommand::CreateOccurrence {
                id: PLACED,
                definition_id: CABINET,
                name: "Cabinet 1".into(),
                transform: at(0.0, 2000.0, 0.0),
                parent: None,
                tags: BTreeSet::new(),
                visible: true,
            },
        ],
    );
    let path = InstancePath::root(PLACED).with_step(InstancePathStep::Occurrence(side.local_id));
    draw(
        &mut document,
        "side",
        [
            (Some(&path), [0.0, 2000.0, 200.0]),
            (Some(&path), [300.0, 2000.0, 200.0]),
        ],
    );
    let group = LocalGroupId(4);
    apply(
        &mut document,
        vec![
            CanonicalCommand::CreateLocalGroup {
                key: LocalGroupKey {
                    definition_id: CABINET,
                    local_id: group,
                },
                name: "Carcass".into(),
                transform: at(0.0, 0.0, 50.0),
                parent: None,
            },
            CanonicalCommand::SetLocalOccurrenceParent {
                key: side,
                parent: Some(group),
            },
        ],
    );
    let annotations = now(&document);
    assert_eq!(annotations.state("side"), Some(&DimensionState::Attached));
    let place = document
        .current()
        .resolve_instance_path(
            &InstancePath::root(PLACED)
                .with_step(InstancePathStep::Group(group))
                .with_step(InstancePathStep::Occurrence(side.local_id)),
        )
        .unwrap();
    let from = place.world_transform.transform_point([0.0; 3]);
    assert_eq!(drawn(&annotations, "side").0, from);

    apply(
        &mut document,
        vec![CanonicalCommand::DeleteLocalOccurrence { key: side }],
    );
    let annotations = now(&document);
    let (_, part, why, _) = lost(&annotations, "side");
    assert_eq!((part.as_str(), why), ("Side", LostWhy::PartDeleted));
    assert_eq!(drawn(&annotations, "side").0, from);
}

#[test]
fn a_part_whose_group_becomes_a_component_is_still_the_one_measured() {
    const GROUP: GroupId = GroupId(7);
    let mut document = boards();
    let group = |id| CanonicalCommand::SetOccurrenceParent {
        id,
        parent: Some(GROUP),
    };
    apply(
        &mut document,
        vec![
            CanonicalCommand::CreateGroup {
                id: GROUP,
                name: "Pair".into(),
                transform: at(0.0, 30.0, 0.0),
                parent: None,
            },
            group(FIRST),
            group(SECOND),
        ],
    );
    let snapshot = document.current();
    let corner = |id, point| {
        let place = snapshot.resolve_instance_path(&InstancePath::root(id));
        place.unwrap().world_transform.transform_point(point)
    };
    let (from, to) = (corner(FIRST, [0.0; 3]), corner(SECOND, [300.0, 0.0, 0.0]));
    let (left, right) = (InstancePath::root(FIRST), InstancePath::root(SECOND));
    draw(
        &mut document,
        "pair",
        [(Some(&left), from), (Some(&right), to)],
    );
    let before = drawn(&now(&document), "pair");
    let made = document.convert_group_to_component(GROUP, "Pair").unwrap();
    let annotations = now(&document);
    assert_eq!(annotations.state("pair"), Some(&DimensionState::Attached));
    assert_eq!(drawn(&annotations, "pair"), before);
    apply(
        &mut document,
        vec![CanonicalCommand::SetOccurrenceTransform {
            id: made.component_occurrence_id,
            transform: at(0.0, 0.0, 400.0),
        }],
    );
    assert_eq!(drawn(&now(&document), "pair").0[2], from[2] + 400.0);
}

#[test]
fn it_reopens_as_it_was_saved() {
    let mut document = boards();
    width(&mut document);
    apply(
        &mut document,
        vec![outline(&[[0., 0.], [450., 0.], [450., 100.], [0., 100.]])],
    );
    let reopened = persistence::load(&persistence::save(&document.current())).unwrap();
    let annotations = followed(&reopened.snapshot(), &ExactResultRegistry::default());
    assert_eq!(annotations, now(&document));
    assert_eq!(drawn(&annotations, "width").2, "450");
}

/// A sheet prints the size of now, and `?` instead of the size of a part that is gone.
#[test]
fn a_sheet_prints_what_is_measured_now_and_names_what_is_lost() {
    use ketchup_model::drawing_export::export_drawing;
    const SHEET: DrawingSheetId = DrawingSheetId(20);
    let mut document = boards();
    width(&mut document);
    let page = DrawingPageTemplate::new(
        DrawingPageSize::A3,
        DrawingPageOrientation::Landscape,
        DrawingScale::new(1, 10).unwrap(),
        DrawingMargins::new(20, 10, 10, 10),
    )
    .unwrap();
    let title = DrawingTitleBlock::new("Boards", "B-1", "A", "Kečup").unwrap();
    // A part drawn where it lies, behind the one that is measured.
    let source = DrawingSource::RigidAssemblyInstances {
        instance_paths: vec![InstancePath::root(OccurrenceId(3))],
    };
    apply(
        &mut document,
        vec![
            board(OccurrenceId(3), "Behind", at(0.0, 300.0, 0.0)),
            outline(&[[0., 0.], [450., 0.], [450., 100.], [0., 100.]]),
            CanonicalCommand::CreateDrawingSheet(
                DrawingSheet::with_contract(SHEET, "Boards", source, page, title).unwrap(),
            ),
        ],
    );
    let texts = |document: &DocumentStore| {
        let snapshot = document.current();
        let faces = [
            ExactFaceRole::Top,
            ExactFaceRole::Bottom,
            ExactFaceRole::LinearSide,
        ];
        let package = box_package(&snapshot, BOARD, SOLID, "board", &faces).unwrap();
        let registry = ExactResultRegistry::accept(&snapshot, [Arc::new(package)]).unwrap();
        let drawing = ketchup_model::drawing::project_orthographic_drawing(
            &snapshot,
            &registry,
            snapshot.drawing_sheet(SHEET).unwrap(),
        )
        .unwrap();
        let exported = export_drawing(&snapshot, &drawing).unwrap();
        let svg = String::from_utf8(exported.svg().to_vec()).unwrap();
        (exported.annotations().clone(), svg)
    };
    let (counts, svg) = texts(&document);
    assert_eq!((counts.dimensions, counts.lost.len()), (1, 0), "{counts:?}");
    assert!(svg.contains(">450<"), "{svg}");
    apply(
        &mut document,
        vec![CanonicalCommand::DeleteOccurrence { id: FIRST }],
    );
    let (counts, svg) = texts(&document);
    assert_eq!(counts.lost, ["width"]);
    assert!(svg.contains(">?<") && !svg.contains(">300<"), "{svg}");
}
