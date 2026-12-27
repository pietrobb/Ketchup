mod annotation_authoring;
mod hole_callouts;

use ketchup_model::document::{
    BodyId, CanonicalCommand, CommandBatch, DefinitionId, Dimension, DocumentStore, FeatureId,
    FeatureKind, OccurrenceId, ProposalCommitError, Transform,
};
use ketchup_model::drawing::{
    DrawingAngularDimension, DrawingAnnotations, DrawingAuthoringError, DrawingCircularDimension,
    DrawingCircularDimensionKind, DrawingDatumId, DrawingDatumReference, DrawingDatumSymbol,
    DrawingDimensionId, DrawingDimensionTolerance, DrawingError, DrawingFeatureControlFrame,
    DrawingFeatureControlFrameId, DrawingGeometricCharacteristic, DrawingLinearDimension,
    DrawingMargins, DrawingMaterialCondition, DrawingNote, DrawingNoteId, DrawingPageOrientation,
    DrawingPageSize, DrawingPageTemplate, DrawingScale, DrawingSheet, DrawingSheetId,
    DrawingSource, DrawingTitleBlock, OrthographicViewKind, prepare_create_drawing_sheet,
    prepare_delete_drawing_sheet, prepare_edit_drawing_sheet, project_orthographic_drawing,
};
use ketchup_model::drawing_export::{DrawingExportError, export_drawing, export_drawing_dxf};
use ketchup_model::exact_brep_graph::ExactBRepGraph;
use ketchup_model::exact_product::{
    ExactBRepGraphEdgeEvidence, ExactBRepGraphPackage, ExactBRepGraphWorkerEvidence,
    ExactBodyPackage, ExactFaceRole, ExactResultRegistry,
};
use ketchup_model::import::{StepImportMesh, StepMeshTriangle};
use ketchup_model::persistence;
use ketchup_model::testing::box_package;
use std::collections::BTreeSet;
use std::sync::Arc;

const DEFINITION: DefinitionId = DefinitionId(1);
const PROFILE: FeatureId = FeatureId(2);
const EXTRUSION: FeatureId = FeatureId(3);
const SHEET: DrawingSheetId = DrawingSheetId(10);

#[derive(Debug, Eq, PartialEq)]
struct StoreStamp {
    revision: u64,
    digest: String,
    revisions: usize,
    undo: usize,
    redo: usize,
}

fn stamp(document: &DocumentStore) -> StoreStamp {
    StoreStamp {
        revision: document.current().revision_id(),
        digest: document.current().canonical_digest(),
        revisions: document.revision_count(),
        undo: document.visible_undo_steps(),
        redo: document.visible_redo_steps(),
    }
}

fn seeded_document() -> DocumentStore {
    let mut document = DocumentStore::new();
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateDefinition {
                id: DEFINITION,
                name: "Drawing part".into(),
            },
            CanonicalCommand::CreateFeature {
                id: PROFILE,
                definition_id: DEFINITION,
                name: "Profile".into(),
                kind: FeatureKind::polygon(&[[0.0, 0.0], [20.0, 0.0], [20.0, 10.0], [0.0, 10.0]]),
            },
            CanonicalCommand::CreateFeature {
                id: EXTRUSION,
                definition_id: DEFINITION,
                name: "Extrusion".into(),
                kind: FeatureKind::extrusion(PROFILE, Dimension::from_decimal("30").unwrap()),
            },
        ]))
        .unwrap();
    document
}

fn exact_package_for(
    snapshot: &ketchup_model::document::Snapshot,
    producer_feature_id: FeatureId,
    fingerprint: &str,
    bounds: [[f64; 3]; 2],
) -> Arc<ExactBodyPackage> {
    let package = box_package(
        snapshot,
        DEFINITION,
        producer_feature_id,
        fingerprint,
        &[
            ExactFaceRole::Top,
            ExactFaceRole::Bottom,
            ExactFaceRole::LinearSide,
        ],
    )
    .unwrap();
    assert_eq!(package.bounds_mm(), bounds);
    Arc::new(package)
}

fn exact_package(
    snapshot: &ketchup_model::document::Snapshot,
    fingerprint: &str,
    bounds: [[f64; 3]; 2],
) -> Arc<ExactBodyPackage> {
    exact_package_for(snapshot, EXTRUSION, fingerprint, bounds)
}

fn registry(
    snapshot: &ketchup_model::document::Snapshot,
    fingerprint: &str,
    bounds: [[f64; 3]; 2],
) -> ExactResultRegistry {
    ExactResultRegistry::accept(snapshot, [exact_package(snapshot, fingerprint, bounds)]).unwrap()
}

fn graph_registry_with_circle(
    snapshot: &ketchup_model::document::Snapshot,
    fingerprint: &str,
    radius_mm: f64,
) -> ExactResultRegistry {
    let graph = ExactBRepGraph::from_snapshot(snapshot, DEFINITION, EXTRUSION).unwrap();
    let bounds_mm = graph.producer_bounds_mm().unwrap().unwrap();
    let [minimum, maximum] = bounds_mm;
    let center = [10.0, 0.0, (minimum[2] + maximum[2]) * 0.5];
    let mesh = StepImportMesh {
        vertices_mm: vec![
            [minimum[0], minimum[1], minimum[2]],
            [maximum[0], minimum[1], minimum[2]],
            [maximum[0], maximum[1], minimum[2]],
            [minimum[0], maximum[1], minimum[2]],
            [minimum[0], minimum[1], maximum[2]],
            [maximum[0], minimum[1], maximum[2]],
            [maximum[0], maximum[1], maximum[2]],
            [minimum[0], maximum[1], maximum[2]],
        ],
        triangles: [
            ([0, 2, 1], 0),
            ([0, 3, 2], 0),
            ([4, 5, 6], 1),
            ([4, 6, 7], 1),
            ([0, 1, 5], 2),
            ([0, 5, 4], 2),
            ([1, 2, 6], 3),
            ([1, 6, 5], 3),
            ([2, 3, 7], 4),
            ([2, 7, 6], 4),
            ([3, 0, 4], 5),
            ([3, 4, 7], 5),
        ]
        .into_iter()
        .map(|(vertex_indices, face_ordinal)| StepMeshTriangle {
            vertex_indices,
            face_ordinal,
        })
        .collect(),
        shading: Default::default(),
    };
    let package = ExactBRepGraphPackage::from_worker_evidence(
        &graph,
        ExactBRepGraphWorkerEvidence {
            mass: None,
            exact_input_digest: format!("typed-dimension-input:{fingerprint}"),
            result_fingerprint: fingerprint.into(),
            volume_mm3: (maximum[0] - minimum[0])
                * (maximum[1] - minimum[1])
                * (maximum[2] - minimum[2]),
            area_mm2: 0.0,
            topology_counts: [8, 12, 6, 1, 1],
            wire_count: None,
            bounds_mm,
            backend: "typed-dimension-exact".into(),
            tolerance: "1e-7-mm".into(),
            faces: Vec::new(),
            edges: vec![ExactBRepGraphEdgeEvidence {
                edge_ordinal: 0,
                curve_kind: "circle".into(),
                length_mm: std::f64::consts::TAU * radius_mm,
                centroid_mm: center,
                bounds_mm: [
                    [center[0] - radius_mm, center[1], center[2] - radius_mm],
                    [center[0] + radius_mm, center[1], center[2] + radius_mm],
                ],
                closed: true,
                circle_radius_mm: Some(radius_mm),
                axis_origin_mm: Some(center),
                unit_axis_direction: Some([0.0, -1.0, 0.0]),
                adjacent_face_ordinals: Vec::new(),
            }],
        },
        &mesh,
    )
    .unwrap();
    ExactResultRegistry::accept(snapshot, [Arc::new(ExactBodyPackage::from(package))]).unwrap()
}

fn sheet(name: &str) -> DrawingSheet {
    DrawingSheet::new(SHEET, name, DrawingSource::Definition(DEFINITION)).unwrap()
}

fn production_sheet(revision: &str) -> DrawingSheet {
    DrawingSheet::with_contract(
        SHEET,
        "Manufacturing sheet",
        DrawingSource::Definition(DEFINITION),
        DrawingPageTemplate::new(
            DrawingPageSize::A4,
            DrawingPageOrientation::Portrait,
            DrawingScale::new(1, 2).unwrap(),
            DrawingMargins::new(20, 10, 10, 10),
        )
        .unwrap(),
        DrawingTitleBlock::new("Drawing part", "DWG-001", revision, "Kečup").unwrap(),
    )
    .unwrap()
}

fn contract_digests(
    document: &DocumentStore,
    exact: &ExactResultRegistry,
    page: DrawingPageTemplate,
    title_block: DrawingTitleBlock,
) -> (String, String) {
    let sheet = DrawingSheet::with_contract(
        SHEET,
        "Digest sheet",
        DrawingSource::Definition(DEFINITION),
        page,
        title_block,
    )
    .unwrap();
    let layout_digest = project_orthographic_drawing(&document.current(), exact, &sheet)
        .unwrap()
        .layout
        .digest;
    let candidate = document
        .preview_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateDrawingSheet(sheet),
        ]))
        .unwrap();
    (layout_digest, candidate.canonical_digest())
}

fn matches_segment(
    line: &ketchup_model::drawing::ProjectedVisibleLine,
    first: [f64; 2],
    second: [f64; 2],
) -> bool {
    let close = |left: [f64; 2], right: [f64; 2]| {
        (left[0] - right[0]).abs() <= 1.0e-9 && (left[1] - right[1]).abs() <= 1.0e-9
    };
    (close(line.start_mm, first) && close(line.end_mm, second))
        || (close(line.start_mm, second) && close(line.end_mm, first))
}

fn rendered_svg_node_bounds(tree: &resvg::usvg::Tree, id: &str) -> [f32; 4] {
    let bounds = tree.node_by_id(id).unwrap().abs_stroke_bounding_box();
    [bounds.x(), bounds.y(), bounds.right(), bounds.bottom()]
}

fn overlapping_pair_document(
    rear_transform: Transform,
    front_transform: Transform,
) -> (DocumentStore, ExactResultRegistry) {
    let mut document = seeded_document();
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateOccurrence {
                id: OccurrenceId(20),
                definition_id: DEFINITION,
                name: "Rear".into(),
                transform: rear_transform,
                parent: None,
                tags: Default::default(),
                visible: true,
            },
            CanonicalCommand::CreateOccurrence {
                id: OccurrenceId(21),
                definition_id: DEFINITION,
                name: "Front".into(),
                transform: front_transform,
                parent: None,
                tags: Default::default(),
                visible: true,
            },
            CanonicalCommand::SetOccurrenceGrounded {
                id: OccurrenceId(20),
                grounded: true,
            },
            CanonicalCommand::SetOccurrenceGrounded {
                id: OccurrenceId(21),
                grounded: true,
            },
        ]))
        .unwrap();
    let exact = registry(
        &document.current(),
        "overlap",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]],
    );
    (document, exact)
}

fn overlapping_pair_with_views(
    rear_transform: Transform,
    front_transform: Transform,
    views: Vec<OrthographicViewKind>,
) -> ketchup_model::drawing::OrthographicDrawing {
    let (document, exact) = overlapping_pair_document(rear_transform, front_transform);
    let assembly_sheet = DrawingSheet::with_contract_and_views(
        SHEET,
        "Overlap",
        DrawingSource::RigidAssembly {
            occurrence_ids: vec![OccurrenceId(20), OccurrenceId(21)],
        },
        DrawingPageTemplate::default(),
        DrawingTitleBlock::new("Overlap", "", "", "").unwrap(),
        views,
    )
    .unwrap();
    project_orthographic_drawing(&document.current(), &exact, &assembly_sheet).unwrap()
}

fn overlapping_pair(
    rear_transform: Transform,
    front_transform: Transform,
) -> ketchup_model::drawing::OrthographicDrawing {
    overlapping_pair_with_views(
        rear_transform,
        front_transform,
        vec![
            OrthographicViewKind::Front,
            OrthographicViewKind::Top,
            OrthographicViewKind::Right,
        ],
    )
}

#[test]
fn canonical_sheet_create_edit_delete_is_reviewed_undoable_and_persisted() {
    let mut document = seeded_document();
    let exact = registry(
        &document.current(),
        "initial",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]],
    );
    let before_create = stamp(&document);
    let (create, drawing) = prepare_create_drawing_sheet(&document, &exact, sheet("A3")).unwrap();
    assert_eq!(stamp(&document), before_create);
    assert_eq!(
        drawing.schema,
        ketchup_model::drawing::ORTHOGRAPHIC_LINEWORK_SCHEMA_V2
    );
    assert_eq!(drawing.views.len(), 3);
    assert_eq!(
        drawing
            .views
            .iter()
            .map(|view| view.kind)
            .collect::<Vec<_>>(),
        vec![
            OrthographicViewKind::Front,
            OrthographicViewKind::Top,
            OrthographicViewKind::Right,
        ]
    );
    assert!(
        drawing
            .views
            .iter()
            .all(|view| !view.visible_lines.is_empty())
    );
    assert!(drawing.views.iter().all(|view| {
        view.visible_lines
            .iter()
            .chain(&view.hidden_lines)
            .all(|line| {
                let dx = line.end_mm[0] - line.start_mm[0];
                let dy = line.end_mm[1] - line.start_mm[1];
                dx * dx + dy * dy > 1.0e-12
            })
    }));
    assert!(drawing.views.iter().all(|view| {
        view.bounds_mm[0][0].is_finite()
            && view.bounds_mm[0][1].is_finite()
            && view.bounds_mm[1][0] > view.bounds_mm[0][0]
            && view.bounds_mm[1][1] > view.bounds_mm[0][1]
    }));
    document.commit_proposal(&create).unwrap();
    assert_eq!(document.visible_undo_steps(), before_create.undo + 1);
    assert_eq!(document.current().drawing_sheet(SHEET), Some(&sheet("A3")));

    let saved = persistence::save(&document.current());
    let mut reopened = persistence::load(&saved)
        .unwrap()
        .into_editable()
        .ok()
        .unwrap();
    assert_eq!(reopened.current().drawing_sheet(SHEET), Some(&sheet("A3")));
    let reopened_exact = registry(
        &reopened.current(),
        "reopened",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]],
    );
    let reopened_drawing = project_orthographic_drawing(
        &reopened.current(),
        &reopened_exact,
        reopened.current().drawing_sheet(SHEET).unwrap(),
    )
    .unwrap();
    assert_eq!(
        reopened_drawing.stable_source_identity,
        drawing.stable_source_identity
    );
    assert_eq!(reopened_drawing.views, drawing.views);

    let edit_before = reopened.visible_undo_steps();
    let (edit, edited_output) =
        prepare_edit_drawing_sheet(&reopened, &reopened_exact, sheet("A4")).unwrap();
    reopened.commit_proposal(&edit).unwrap();
    assert_eq!(reopened.visible_undo_steps(), edit_before + 1);
    assert_eq!(edited_output.views, reopened_drawing.views);
    assert_eq!(reopened.current().drawing_sheet(SHEET), Some(&sheet("A4")));
    reopened.undo().unwrap();
    assert_eq!(reopened.current().drawing_sheet(SHEET), Some(&sheet("A3")));
    reopened.redo().unwrap();
    assert_eq!(reopened.current().drawing_sheet(SHEET), Some(&sheet("A4")));

    let delete = prepare_delete_drawing_sheet(&reopened, SHEET).unwrap();
    let delete_before = reopened.visible_undo_steps();
    reopened.commit_proposal(&delete).unwrap();
    assert_eq!(reopened.visible_undo_steps(), delete_before + 1);
    assert!(reopened.current().drawing_sheet(SHEET).is_none());
    reopened.undo().unwrap();
    assert_eq!(reopened.current().drawing_sheet(SHEET), Some(&sheet("A4")));
}

#[test]
fn production_page_contract_is_deterministic_undoable_and_persisted() {
    let mut document = seeded_document();
    let exact = registry(
        &document.current(),
        "page-contract",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]],
    );
    let legacy_default =
        project_orthographic_drawing(&document.current(), &exact, &sheet("Default")).unwrap();
    let initial_sheet = production_sheet("A");
    let (create, initial) =
        prepare_create_drawing_sheet(&document, &exact, initial_sheet.clone()).unwrap();
    let repeated =
        project_orthographic_drawing(&document.current(), &exact, &initial_sheet).unwrap();

    assert_eq!(initial.views, legacy_default.views);
    assert_eq!(initial.result_digest, legacy_default.result_digest);
    assert_eq!(initial.layout, repeated.layout);
    assert_eq!(initial.layout.digest.len(), 64);
    assert_eq!(
        initial.layout.digest,
        "646863f6a6f0a0c40e440108f53ec02618cbc75ffb0cfd849fb92b1a674c11cd"
    );
    assert_eq!(initial.layout.page_size_mm, [210.0, 297.0]);
    assert_eq!(
        initial.layout.border_bounds_mm,
        [[20.0, 10.0], [200.0, 287.0]]
    );
    assert_eq!(
        initial.layout.title_block_bounds_mm,
        [[20.0, 10.0], [200.0, 46.0]]
    );
    assert_eq!(
        initial
            .layout
            .view_placements
            .iter()
            .map(|placement| placement.kind)
            .collect::<Vec<_>>(),
        vec![
            OrthographicViewKind::Front,
            OrthographicViewKind::Top,
            OrthographicViewKind::Right,
        ]
    );
    assert!(initial.layout.view_placements.iter().all(|placement| {
        placement.page_bounds_mm[0][0] >= initial.layout.border_bounds_mm[0][0]
            && placement.page_bounds_mm[0][1] >= initial.layout.title_block_bounds_mm[1][1]
            && placement.page_bounds_mm[1][0] <= initial.layout.border_bounds_mm[1][0]
            && placement.page_bounds_mm[1][1] <= initial.layout.border_bounds_mm[1][1]
    }));

    document.commit_proposal(&create).unwrap();
    let exact = ExactResultRegistry::carried_forward(&document.current(), &exact);
    let edited_sheet = production_sheet("B");
    let (edit, edited) =
        prepare_edit_drawing_sheet(&document, &exact, edited_sheet.clone()).unwrap();
    assert_eq!(edited.views, initial.views);
    assert_eq!(edited.result_digest, initial.result_digest);
    assert_ne!(edited.layout.digest, initial.layout.digest);
    document.commit_proposal(&edit).unwrap();
    assert_eq!(document.current().drawing_sheet(SHEET), Some(&edited_sheet));

    document.undo().unwrap();
    assert_eq!(
        document.current().drawing_sheet(SHEET),
        Some(&initial_sheet)
    );
    document.redo().unwrap();
    assert_eq!(document.current().drawing_sheet(SHEET), Some(&edited_sheet));

    let reopened = persistence::load(&persistence::save(&document.current()))
        .unwrap()
        .into_editable()
        .ok()
        .unwrap();
    assert_eq!(reopened.current().drawing_sheet(SHEET), Some(&edited_sheet));
    assert_eq!(
        reopened.current().canonical_digest(),
        document.current().canonical_digest()
    );
}

#[test]
fn every_page_and_title_field_changes_layout_and_canonical_digests() {
    let document = seeded_document();
    let exact = registry(
        &document.current(),
        "digest-fields",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]],
    );
    let page = |size, orientation, numerator, denominator, margins| {
        DrawingPageTemplate::new(
            size,
            orientation,
            DrawingScale::new(numerator, denominator).unwrap(),
            margins,
        )
        .unwrap()
    };
    let title = |name, number, revision, author| {
        DrawingTitleBlock::new(name, number, revision, author).unwrap()
    };
    let margins = DrawingMargins::new(20, 10, 10, 10);
    let baseline = contract_digests(
        &document,
        &exact,
        page(
            DrawingPageSize::A4,
            DrawingPageOrientation::Portrait,
            1,
            2,
            margins,
        ),
        title("Drawing part", "DWG-001", "A", "Kečup"),
    );
    let variants = [
        contract_digests(
            &document,
            &exact,
            page(
                DrawingPageSize::A3,
                DrawingPageOrientation::Portrait,
                1,
                2,
                margins,
            ),
            title("Drawing part", "DWG-001", "A", "Kečup"),
        ),
        contract_digests(
            &document,
            &exact,
            page(
                DrawingPageSize::A4,
                DrawingPageOrientation::Landscape,
                1,
                2,
                margins,
            ),
            title("Drawing part", "DWG-001", "A", "Kečup"),
        ),
        contract_digests(
            &document,
            &exact,
            page(
                DrawingPageSize::A4,
                DrawingPageOrientation::Portrait,
                1,
                3,
                margins,
            ),
            title("Drawing part", "DWG-001", "A", "Kečup"),
        ),
        contract_digests(
            &document,
            &exact,
            page(
                DrawingPageSize::A4,
                DrawingPageOrientation::Portrait,
                2,
                3,
                margins,
            ),
            title("Drawing part", "DWG-001", "A", "Kečup"),
        ),
        contract_digests(
            &document,
            &exact,
            page(
                DrawingPageSize::A4,
                DrawingPageOrientation::Portrait,
                1,
                2,
                DrawingMargins::new(21, 10, 10, 10),
            ),
            title("Drawing part", "DWG-001", "A", "Kečup"),
        ),
        contract_digests(
            &document,
            &exact,
            page(
                DrawingPageSize::A4,
                DrawingPageOrientation::Portrait,
                1,
                2,
                DrawingMargins::new(20, 11, 10, 10),
            ),
            title("Drawing part", "DWG-001", "A", "Kečup"),
        ),
        contract_digests(
            &document,
            &exact,
            page(
                DrawingPageSize::A4,
                DrawingPageOrientation::Portrait,
                1,
                2,
                DrawingMargins::new(20, 10, 11, 10),
            ),
            title("Drawing part", "DWG-001", "A", "Kečup"),
        ),
        contract_digests(
            &document,
            &exact,
            page(
                DrawingPageSize::A4,
                DrawingPageOrientation::Portrait,
                1,
                2,
                DrawingMargins::new(20, 10, 10, 11),
            ),
            title("Drawing part", "DWG-001", "A", "Kečup"),
        ),
        contract_digests(
            &document,
            &exact,
            page(
                DrawingPageSize::A4,
                DrawingPageOrientation::Portrait,
                1,
                2,
                margins,
            ),
            title("Changed title", "DWG-001", "A", "Kečup"),
        ),
        contract_digests(
            &document,
            &exact,
            page(
                DrawingPageSize::A4,
                DrawingPageOrientation::Portrait,
                1,
                2,
                margins,
            ),
            title("Drawing part", "DWG-002", "A", "Kečup"),
        ),
        contract_digests(
            &document,
            &exact,
            page(
                DrawingPageSize::A4,
                DrawingPageOrientation::Portrait,
                1,
                2,
                margins,
            ),
            title("Drawing part", "DWG-001", "B", "Kečup"),
        ),
        contract_digests(
            &document,
            &exact,
            page(
                DrawingPageSize::A4,
                DrawingPageOrientation::Portrait,
                1,
                2,
                margins,
            ),
            title("Drawing part", "DWG-001", "A", "Other"),
        ),
    ];
    assert!(variants.iter().all(|value| value.0 != baseline.0));
    assert!(variants.iter().all(|value| value.1 != baseline.1));
    assert_eq!(
        variants
            .iter()
            .map(|value| &value.0)
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        variants.len()
    );
    assert_eq!(
        variants
            .iter()
            .map(|value| &value.1)
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        variants.len()
    );
}

#[test]
fn invalid_page_scale_text_and_overflow_fail_closed() {
    assert_eq!(
        [
            DrawingPageSize::A0,
            DrawingPageSize::A1,
            DrawingPageSize::A2,
            DrawingPageSize::A3,
            DrawingPageSize::A4,
        ]
        .map(DrawingPageSize::portrait_dimensions_mm),
        [[841, 1189], [594, 841], [420, 594], [297, 420], [210, 297]]
    );
    assert_eq!(
        DrawingScale::new(2, 4).unwrap(),
        DrawingScale::new(1, 2).unwrap()
    );
    assert_eq!(DrawingScale::new(0, 1), Err(DrawingError::InvalidScale));
    assert_eq!(
        DrawingScale::new(1_000_001, 1),
        Err(DrawingError::InvalidScale)
    );
    assert_eq!(
        DrawingPageTemplate::new(
            DrawingPageSize::A4,
            DrawingPageOrientation::Portrait,
            DrawingScale::default(),
            DrawingMargins::new(100, 105, 10, 10),
        ),
        Err(DrawingError::InvalidPageTemplate)
    );
    assert_eq!(
        DrawingTitleBlock::new("Invalid\nTitle", "", "", ""),
        Err(DrawingError::InvalidTitleBlock)
    );
    assert_eq!(
        DrawingTitleBlock::new("x".repeat(257), "", "", ""),
        Err(DrawingError::InvalidTitleBlock)
    );

    let document = seeded_document();
    let exact = registry(
        &document.current(),
        "overflow",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]],
    );
    let oversized = DrawingSheet::with_contract(
        SHEET,
        "Overflow",
        DrawingSource::Definition(DEFINITION),
        DrawingPageTemplate::new(
            DrawingPageSize::A4,
            DrawingPageOrientation::Portrait,
            DrawingScale::new(1_000_000, 1).unwrap(),
            DrawingMargins::default(),
        )
        .unwrap(),
        DrawingTitleBlock::new("Overflow", "", "", "").unwrap(),
    )
    .unwrap();
    let before = stamp(&document);
    assert_eq!(
        project_orthographic_drawing(&document.current(), &exact, &oversized),
        Err(DrawingError::LayoutOverflow)
    );
    assert_eq!(stamp(&document), before);
}

#[test]
fn under_constrained_assembly_source_is_rejected_without_mutation() {
    let mut document = seeded_document();
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateOccurrence {
                id: OccurrenceId(20),
                definition_id: DEFINITION,
                name: "Fixed".into(),
                transform: Transform::identity(),
                parent: None,
                tags: Default::default(),
                visible: true,
            },
            CanonicalCommand::CreateOccurrence {
                id: OccurrenceId(21),
                definition_id: DEFINITION,
                name: "Free".into(),
                transform: Transform::from_translation(50.0, 0.0, 0.0).unwrap(),
                parent: None,
                tags: Default::default(),
                visible: true,
            },
            CanonicalCommand::SetOccurrenceGrounded {
                id: OccurrenceId(20),
                grounded: true,
            },
        ]))
        .unwrap();
    let exact = registry(
        &document.current(),
        "under-constrained",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]],
    );
    let assembly_sheet = DrawingSheet::new(
        SHEET,
        "Assembly",
        DrawingSource::RigidAssembly {
            occurrence_ids: vec![OccurrenceId(20), OccurrenceId(21)],
        },
    )
    .unwrap();
    let before = stamp(&document);
    assert!(matches!(
        prepare_create_drawing_sheet(&document, &exact, assembly_sheet),
        Err(DrawingAuthoringError::Drawing(
            DrawingError::SourceNotRigid(SHEET)
        ))
    ));
    assert_eq!(stamp(&document), before);
}

#[test]
fn rigid_assembly_source_projects_fixed_occurrences_in_world_space() {
    let mut document = seeded_document();
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateOccurrence {
                id: OccurrenceId(20),
                definition_id: DEFINITION,
                name: "Left".into(),
                transform: Transform::identity(),
                parent: None,
                tags: Default::default(),
                visible: true,
            },
            CanonicalCommand::CreateOccurrence {
                id: OccurrenceId(21),
                definition_id: DEFINITION,
                name: "Right".into(),
                transform: Transform::from_translation(50.0, 0.0, 0.0).unwrap(),
                parent: None,
                tags: Default::default(),
                visible: true,
            },
            CanonicalCommand::SetOccurrenceGrounded {
                id: OccurrenceId(20),
                grounded: true,
            },
            CanonicalCommand::SetOccurrenceGrounded {
                id: OccurrenceId(21),
                grounded: true,
            },
        ]))
        .unwrap();
    let exact = registry(
        &document.current(),
        "assembly",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]],
    );
    let assembly_sheet = DrawingSheet::new(
        SHEET,
        "Assembly",
        DrawingSource::RigidAssembly {
            occurrence_ids: vec![OccurrenceId(20), OccurrenceId(21)],
        },
    )
    .unwrap();
    let (proposal, drawing) =
        prepare_create_drawing_sheet(&document, &exact, assembly_sheet).unwrap();
    document.commit_proposal(&proposal).unwrap();
    assert!(drawing.is_current(&document.current()));
    assert!(
        drawing
            .stable_source_identity
            .starts_with("assembly:20,21/")
    );
    let front = drawing
        .views
        .iter()
        .find(|view| view.kind == OrthographicViewKind::Front)
        .unwrap();
    assert_eq!(front.bounds_mm[0][0], 0.0);
    assert_eq!(front.bounds_mm[1][0], 70.0);
}

#[test]
fn overlapping_bodies_split_and_classify_hidden_linework_deterministically() {
    let drawing = overlapping_pair(
        Transform::from_translation(0.0, 20.0, 0.0).unwrap(),
        Transform::from_translation(5.0, 0.0, 10.0).unwrap(),
    );
    let repeated = overlapping_pair(
        Transform::from_translation(0.0, 20.0, 0.0).unwrap(),
        Transform::from_translation(5.0, 0.0, 10.0).unwrap(),
    );
    assert_eq!(
        repeated.stable_source_identity,
        drawing.stable_source_identity
    );
    assert_eq!(repeated.result_digest, drawing.result_digest);
    assert_eq!(repeated.views, drawing.views);
    let front = drawing
        .views
        .iter()
        .find(|view| view.kind == OrthographicViewKind::Front)
        .unwrap();
    assert!(front.visible_lines.iter().any(|line| matches_segment(
        line,
        [20.0, 0.0],
        [20.0, 10.0]
    )));
    assert!(front.hidden_lines.iter().any(|line| matches_segment(
        line,
        [20.0, 10.0],
        [20.0, 30.0]
    )));
    assert!(
        front
            .visible_lines
            .iter()
            .chain(&front.hidden_lines)
            .all(|line| {
                let horizontal = (line.start_mm[1] - line.end_mm[1]).abs() <= 1.0e-9;
                let vertical = (line.start_mm[0] - line.end_mm[0]).abs() <= 1.0e-9;
                horizontal ^ vertical
            })
    );
}

/// Review 2026-10-17 P3: the front body hides the upper part of the rear
/// body's 30 mm edge at x = 20, so the edge is drawn as a visible 10 mm piece
/// and a hidden 20 mm piece. A dimension on either piece, or on the edge
/// itself, measures the whole 30 mm edge from end to end.
#[test]
fn dimension_on_a_partially_hidden_edge_measures_the_whole_edge() {
    let rear = Transform::from_translation(0.0, 20.0, 0.0).unwrap();
    let front = Transform::from_translation(5.0, 0.0, 10.0).unwrap();
    let (document, exact) = overlapping_pair_document(rear, front);
    let sheet_with = |line_id: &str| {
        DrawingSheet::with_contract_views_and_annotations(
            SHEET,
            "Overlap",
            DrawingSource::RigidAssembly {
                occurrence_ids: vec![OccurrenceId(20), OccurrenceId(21)],
            },
            DrawingPageTemplate::default(),
            DrawingTitleBlock::new("Overlap", "", "", "").unwrap(),
            vec![OrthographicViewKind::Front],
            DrawingAnnotations::new(
                vec![
                    DrawingLinearDimension::new(
                        DrawingDimensionId(1),
                        OrthographicViewKind::Front,
                        line_id,
                        8.0,
                    )
                    .unwrap(),
                ],
                vec![],
            ),
        )
        .unwrap()
    };
    let plain = overlapping_pair_with_views(rear, front, vec![OrthographicViewKind::Front]);
    let view = &plain.views[0];
    let visible_piece = view
        .visible_lines
        .iter()
        .find(|line| matches_segment(line, [20.0, 0.0], [20.0, 10.0]))
        .unwrap();
    let hidden_piece = view
        .hidden_lines
        .iter()
        .find(|line| matches_segment(line, [20.0, 10.0], [20.0, 30.0]))
        .unwrap();
    let (edge, _) = visible_piece
        .stable_line_id
        .rsplit_once("/segment-")
        .unwrap();
    assert_eq!(
        hidden_piece
            .stable_line_id
            .rsplit_once("/segment-")
            .unwrap()
            .0,
        edge
    );

    for line_id in [
        visible_piece.stable_line_id.as_str(),
        hidden_piece.stable_line_id.as_str(),
        edge,
    ] {
        let drawing =
            project_orthographic_drawing(&document.current(), &exact, &sheet_with(line_id))
                .unwrap_or_else(|error| panic!("{line_id}: {error:?}"));
        let dimension = &drawing.layout.linear_dimensions[0];
        assert_eq!(dimension.value_mm, 30.0, "{line_id}");
        assert_eq!(dimension.label, "30 mm", "{line_id}");
        let scale = DrawingPageTemplate::default().scale();
        let scale = f64::from(scale.numerator()) / f64::from(scale.denominator());
        let origin = drawing.layout.view_placements[0].origin_mm;
        let mut feet = dimension.extension_lines_mm.map(|line| line[0]);
        feet.sort_by(|left, right| left[1].total_cmp(&right[1]));
        for (foot, edge_end) in feet.into_iter().zip([[20.0, 0.0], [20.0, 30.0]]) {
            for axis in 0..2 {
                assert!(
                    (foot[axis] - (origin[axis] + edge_end[axis] * scale)).abs() <= 1.0e-9,
                    "{line_id}: {foot:?} is not the edge end {edge_end:?}"
                );
            }
        }
    }
}

#[test]
fn auxiliary_view_classifies_rotated_occluded_bodies_deterministically() {
    let auxiliary = OrthographicViewKind::auxiliary([1.0, -1.0, 1.0], [0.0, 0.0, 1.0]).unwrap();
    let rear = Transform::from_matrix([
        0.0, -1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ])
    .unwrap();
    let front = Transform::from_matrix([
        0.0, -1.0, 0.0, 12.0, 1.0, 0.0, 0.0, -8.0, 0.0, 0.0, 1.0, 10.0, 0.0, 0.0, 0.0, 1.0,
    ])
    .unwrap();
    let drawing = overlapping_pair_with_views(rear, front, vec![auxiliary]);
    let repeated = overlapping_pair_with_views(rear, front, vec![auxiliary]);

    assert_eq!(repeated.result_digest, drawing.result_digest);
    assert_eq!(repeated.views, drawing.views);
    let view = drawing.views.first().unwrap();
    assert_eq!(view.kind, auxiliary);
    assert!(!view.visible_lines.is_empty());
    assert!(!view.hidden_lines.is_empty());
    assert!(
        view.visible_lines
            .iter()
            .chain(&view.hidden_lines)
            .any(|line| {
                let delta = [
                    line.end_mm[0] - line.start_mm[0],
                    line.end_mm[1] - line.start_mm[1],
                ];
                delta[0].abs() > 1.0e-9 && delta[1].abs() > 1.0e-9
            })
    );
}

#[test]
fn section_view_clips_front_geometry_and_emits_deterministic_cut_contours() {
    let document = seeded_document();
    let exact = registry(
        &document.current(),
        "section",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]],
    );
    let section = OrthographicViewKind::section([0.0, -1.0, 0.0], [0.0, 0.0, 1.0], -5.0).unwrap();
    let section_sheet = DrawingSheet::with_contract_and_views(
        SHEET,
        "Section",
        DrawingSource::Definition(DEFINITION),
        DrawingPageTemplate::default(),
        DrawingTitleBlock::new("Section", "", "", "").unwrap(),
        vec![section],
    )
    .unwrap();

    let drawing =
        project_orthographic_drawing(&document.current(), &exact, &section_sheet).unwrap();
    let repeated =
        project_orthographic_drawing(&document.current(), &exact, &section_sheet).unwrap();
    assert_eq!(repeated.result_digest, drawing.result_digest);
    assert_eq!(repeated.views, drawing.views);
    let view = drawing.views.first().unwrap();
    let cut_lines = view
        .visible_lines
        .iter()
        .filter(|line| line.stable_line_id.contains("/section:"))
        .collect::<Vec<_>>();
    assert!(!cut_lines.is_empty());
    assert!(view.hidden_lines.is_empty());
    assert_eq!(view.bounds_mm, [[0.0, 0.0], [20.0, 30.0]]);
    assert!(cut_lines.iter().all(|line| {
        line.start_mm
            .into_iter()
            .chain(line.end_mm)
            .all(|coordinate| coordinate.is_finite())
    }));
}

#[test]
fn section_view_reveals_an_internal_opening_hidden_by_front_geometry() {
    let mut document = seeded_document();
    let transforms = [
        (0.0, 20.0, 0.0),
        (40.0, 20.0, 0.0),
        (20.0, 20.0, -20.0),
        (20.0, 20.0, 20.0),
        (0.0, 0.0, -10.0),
        (20.0, 0.0, -10.0),
        (40.0, 0.0, -10.0),
        (0.0, 0.0, 20.0),
        (20.0, 0.0, 20.0),
        (40.0, 0.0, 20.0),
    ];
    let mut commands = Vec::new();
    let mut occurrence_ids = Vec::new();
    for (offset, (x, y, z)) in transforms.into_iter().enumerate() {
        let id = OccurrenceId(100 + offset as u64);
        occurrence_ids.push(id);
        commands.push(CanonicalCommand::CreateOccurrence {
            id,
            definition_id: DEFINITION,
            name: format!("Opening member {offset}"),
            transform: Transform::from_translation(x, y, z).unwrap(),
            parent: None,
            tags: Default::default(),
            visible: true,
        });
        commands.push(CanonicalCommand::SetOccurrenceGrounded { id, grounded: true });
    }
    document.apply_batch(&CommandBatch::new(commands)).unwrap();
    let exact = registry(
        &document.current(),
        "internal-opening",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]],
    );
    let section = OrthographicViewKind::section([0.0, -1.0, 0.0], [0.0, 0.0, 1.0], -15.0).unwrap();
    let opening_sheet = DrawingSheet::with_contract_and_views(
        SHEET,
        "Internal opening",
        DrawingSource::RigidAssembly { occurrence_ids },
        DrawingPageTemplate::default(),
        DrawingTitleBlock::new("Internal opening", "", "", "").unwrap(),
        vec![OrthographicViewKind::Front, section],
    )
    .unwrap();

    let drawing =
        project_orthographic_drawing(&document.current(), &exact, &opening_sheet).unwrap();
    let front = &drawing.views[0];
    let cut = &drawing.views[1];
    assert!(front.hidden_lines.iter().any(|line| matches_segment(
        line,
        [20.0, 10.0],
        [40.0, 10.0]
    )));
    assert!(
        cut.visible_lines
            .iter()
            .any(|line| matches_segment(line, [20.0, 10.0], [40.0, 10.0]))
    );
}

#[test]
fn empty_section_fails_closed_without_preparing_a_mutation() {
    let document = seeded_document();
    let exact = registry(
        &document.current(),
        "empty-section",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]],
    );
    let section = OrthographicViewKind::section([0.0, -1.0, 0.0], [0.0, 0.0, 1.0], -100.0).unwrap();
    let section_sheet = DrawingSheet::with_contract_and_views(
        SHEET,
        "Empty section",
        DrawingSource::Definition(DEFINITION),
        DrawingPageTemplate::default(),
        DrawingTitleBlock::new("Empty section", "", "", "").unwrap(),
        vec![section],
    )
    .unwrap();
    let before = stamp(&document);

    assert!(matches!(
        prepare_create_drawing_sheet(&document, &exact, section_sheet),
        Err(DrawingAuthoringError::Drawing(DrawingError::SourceFailed))
    ));
    assert_eq!(stamp(&document), before);
}

#[test]
fn top_and_right_views_use_their_positive_camera_depth_direction() {
    let top_drawing = overlapping_pair(
        Transform::identity(),
        Transform::from_translation(5.0, 5.0, 40.0).unwrap(),
    );
    let top = top_drawing
        .views
        .iter()
        .find(|view| view.kind == OrthographicViewKind::Top)
        .unwrap();
    assert!(
        top.visible_lines
            .iter()
            .any(|line| matches_segment(line, [20.0, 0.0], [20.0, 5.0]))
    );
    assert!(
        top.hidden_lines
            .iter()
            .any(|line| matches_segment(line, [20.0, 5.0], [20.0, 10.0]))
    );

    let right_drawing = overlapping_pair(
        Transform::identity(),
        Transform::from_translation(40.0, 5.0, 10.0).unwrap(),
    );
    let right = right_drawing
        .views
        .iter()
        .find(|view| view.kind == OrthographicViewKind::Right)
        .unwrap();
    assert!(right.visible_lines.iter().any(|line| matches_segment(
        line,
        [10.0, 0.0],
        [10.0, 10.0]
    )));
    assert!(right.hidden_lines.iter().any(|line| matches_segment(
        line,
        [10.0, 10.0],
        [10.0, 30.0]
    )));
}

#[test]
fn custom_views_are_reviewed_undoable_and_persisted() {
    let mut document = seeded_document();
    let exact = registry(
        &document.current(),
        "custom-views",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]],
    );
    let initial_sheet = sheet("Default views");
    let (create, _) =
        prepare_create_drawing_sheet(&document, &exact, initial_sheet.clone()).unwrap();
    document.commit_proposal(&create).unwrap();
    let exact = ExactResultRegistry::carried_forward(&document.current(), &exact);
    let secondary_sheet = DrawingSheet::new(
        DrawingSheetId(11),
        "Secondary sheet",
        DrawingSource::Definition(DEFINITION),
    )
    .unwrap();
    let (create_secondary, _) =
        prepare_create_drawing_sheet(&document, &exact, secondary_sheet.clone()).unwrap();
    document.commit_proposal(&create_secondary).unwrap();
    let exact = ExactResultRegistry::carried_forward(&document.current(), &exact);
    let auxiliary = OrthographicViewKind::auxiliary([2.0, -3.0, 4.0], [0.0, 0.0, 1.0]).unwrap();
    let section = OrthographicViewKind::section([0.0, -1.0, 0.0], [0.0, 0.0, 1.0], -5.0).unwrap();
    let detail = OrthographicViewKind::detail(
        [0.0, -1.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0],
        8.0,
        DrawingScale::new(2, 1).unwrap(),
    )
    .unwrap();
    let custom_sheet = DrawingSheet::with_contract_and_views(
        SHEET,
        "Custom views",
        DrawingSource::Definition(DEFINITION),
        DrawingPageTemplate::default(),
        DrawingTitleBlock::new("Custom views", "", "", "").unwrap(),
        vec![
            OrthographicViewKind::Front,
            OrthographicViewKind::Top,
            OrthographicViewKind::Right,
            OrthographicViewKind::Isometric,
            auxiliary,
            section,
            detail,
        ],
    )
    .unwrap();
    let before_edit = stamp(&document);
    let (edit, projected) =
        prepare_edit_drawing_sheet(&document, &exact, custom_sheet.clone()).unwrap();
    assert_eq!(stamp(&document), before_edit);
    assert_eq!(projected.views.len(), 7);
    let isometric = projected
        .views
        .iter()
        .find(|view| view.kind == OrthographicViewKind::Isometric)
        .unwrap();
    assert!(isometric.visible_lines.iter().any(|line| {
        let delta = [
            line.end_mm[0] - line.start_mm[0],
            line.end_mm[1] - line.start_mm[1],
        ];
        delta[0].abs() > 1.0e-9 && delta[1].abs() > 1.0e-9
    }));
    let auxiliary_view = projected
        .views
        .iter()
        .find(|view| view.kind == auxiliary)
        .unwrap();
    assert!(auxiliary_view.stable_view_id.contains("view-auxiliary-"));
    assert_ne!(auxiliary_view.bounds_mm, isometric.bounds_mm);
    let section_view = projected
        .views
        .iter()
        .find(|view| view.kind == section)
        .unwrap();
    assert!(section_view.stable_view_id.contains("view-section-"));
    assert!(
        section_view
            .visible_lines
            .iter()
            .any(|line| line.stable_line_id.contains("/section:"))
    );
    let detail_view = projected
        .views
        .iter()
        .find(|view| view.kind == detail)
        .unwrap();
    assert_eq!(detail_view.bounds_mm, [[0.0, 0.0], [8.0, 8.0]]);
    let detail_placement = projected
        .layout
        .view_placements
        .iter()
        .find(|placement| placement.kind == detail)
        .unwrap();
    assert_eq!(
        detail_placement.page_bounds_mm[1][0] - detail_placement.page_bounds_mm[0][0],
        16.0
    );

    document.commit_proposal(&edit).unwrap();
    let committed_digest = document.current().canonical_digest();
    assert_eq!(document.current().drawing_sheet(SHEET), Some(&custom_sheet));
    document.undo().unwrap();
    assert_eq!(
        document.current().drawing_sheet(SHEET),
        Some(&initial_sheet)
    );
    document.redo().unwrap();
    assert_eq!(document.current().canonical_digest(), committed_digest);

    let saved = persistence::save(&document.current());
    let reopened = persistence::load(&saved)
        .unwrap()
        .into_editable()
        .ok()
        .unwrap();
    assert_eq!(reopened.current().drawing_sheet(SHEET), Some(&custom_sheet));
    assert_eq!(
        reopened.current().drawing_sheet(DrawingSheetId(11)),
        Some(&secondary_sheet)
    );
    assert_eq!(persistence::save(&reopened.current()), saved);
    let reopened_exact = registry(
        &reopened.current(),
        "custom-views",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]],
    );
    let repeated = project_orthographic_drawing(
        &reopened.current(),
        &reopened_exact,
        reopened.current().drawing_sheet(SHEET).unwrap(),
    )
    .unwrap();
    assert_eq!(repeated.result_digest, projected.result_digest);
    assert_eq!(repeated.views, projected.views);
}

#[test]
fn invalid_auxiliary_and_view_sets_fail_closed() {
    assert_eq!(
        OrthographicViewKind::auxiliary([0.0; 3], [0.0, 0.0, 1.0]),
        Err(DrawingError::InvalidView)
    );
    assert_eq!(
        OrthographicViewKind::auxiliary([1.0, 0.0, 0.0], [2.0, 0.0, 0.0]),
        Err(DrawingError::InvalidView)
    );
    assert_eq!(
        OrthographicViewKind::section([0.0, -1.0, 0.0], [0.0, 0.0, 1.0], f64::NAN),
        Err(DrawingError::InvalidView)
    );
    assert_eq!(
        OrthographicViewKind::section([0.0, -1.0, 0.0], [0.0, 0.0, 1.0], 1.0e12 + 1.0),
        Err(DrawingError::InvalidView)
    );
    assert_eq!(
        OrthographicViewKind::detail(
            [0.0, -1.0, 0.0],
            [0.0, 0.0, 1.0],
            [f64::NAN, 0.0],
            1.0,
            DrawingScale::default(),
        ),
        Err(DrawingError::InvalidView)
    );
    assert_eq!(
        OrthographicViewKind::detail(
            [0.0, -1.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.0, 0.0],
            0.0,
            DrawingScale::default(),
        ),
        Err(DrawingError::InvalidView)
    );
    let make_sheet = |views| {
        DrawingSheet::with_contract_and_views(
            SHEET,
            "Invalid views",
            DrawingSource::Definition(DEFINITION),
            DrawingPageTemplate::default(),
            DrawingTitleBlock::new("Invalid views", "", "", "").unwrap(),
            views,
        )
    };
    assert_eq!(make_sheet(Vec::new()), Err(DrawingError::InvalidView));
    assert_eq!(
        make_sheet(vec![
            OrthographicViewKind::Front,
            OrthographicViewKind::Front,
        ]),
        Err(DrawingError::InvalidView)
    );
    let excessive_views = (0..33)
        .map(|index| {
            OrthographicViewKind::detail(
                [0.0, -1.0, 0.0],
                [0.0, 0.0, 1.0],
                [f64::from(index), 0.0],
                1.0,
                DrawingScale::default(),
            )
            .unwrap()
        })
        .collect();
    assert_eq!(make_sheet(excessive_views), Err(DrawingError::InvalidView));
}

#[test]
fn empty_detail_crop_fails_without_mutation() {
    let document = seeded_document();
    let exact = registry(
        &document.current(),
        "empty-detail",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]],
    );
    let detail = OrthographicViewKind::detail(
        [0.0, -1.0, 0.0],
        [0.0, 0.0, 1.0],
        [100.0, 100.0],
        1.0,
        DrawingScale::new(2, 1).unwrap(),
    )
    .unwrap();
    let detail_sheet = DrawingSheet::with_contract_and_views(
        SHEET,
        "Empty detail",
        DrawingSource::Definition(DEFINITION),
        DrawingPageTemplate::default(),
        DrawingTitleBlock::new("Empty detail", "", "", "").unwrap(),
        vec![detail],
    )
    .unwrap();
    let before = stamp(&document);

    assert!(matches!(
        prepare_create_drawing_sheet(&document, &exact, detail_sheet),
        Err(DrawingAuthoringError::Drawing(DrawingError::SourceFailed))
    ));
    assert_eq!(stamp(&document), before);
}

#[test]
fn typed_dimensions_follow_exact_graph_model_change_undo_redo_and_save_open() {
    let mut document = seeded_document();
    let initial_registry = graph_registry_with_circle(&document.current(), "typed-initial", 5.0);
    let plain_sheet = DrawingSheet::with_contract_and_views(
        SHEET,
        "Typed exact dimensions",
        DrawingSource::Definition(DEFINITION),
        DrawingPageTemplate::default(),
        DrawingTitleBlock::new("Typed exact dimensions", "TD-001", "A", "Kečup").unwrap(),
        vec![OrthographicViewKind::Front],
    )
    .unwrap();
    let plain =
        project_orthographic_drawing(&document.current(), &initial_registry, &plain_sheet).unwrap();
    let circle_id = plain.views[0].circles[0].stable_circle_id.clone();
    let perpendicular = plain.views[0]
        .visible_lines
        .iter()
        .enumerate()
        .find_map(|(left_index, left)| {
            let left_delta = [
                left.end_mm[0] - left.start_mm[0],
                left.end_mm[1] - left.start_mm[1],
            ];
            plain.views[0]
                .visible_lines
                .iter()
                .skip(left_index + 1)
                .find_map(|right| {
                    let right_delta = [
                        right.end_mm[0] - right.start_mm[0],
                        right.end_mm[1] - right.start_mm[1],
                    ];
                    (ketchup_geometry::linalg::dot2(left_delta, right_delta).abs() <= 1.0e-9)
                        .then(|| [left.stable_line_id.clone(), right.stable_line_id.clone()])
                })
        })
        .unwrap();
    let typed_sheet = DrawingSheet::with_contract_views_and_annotations(
        SHEET,
        "Typed exact dimensions",
        DrawingSource::Definition(DEFINITION),
        DrawingPageTemplate::default(),
        DrawingTitleBlock::new("Typed exact dimensions", "TD-001", "A", "Kečup").unwrap(),
        vec![OrthographicViewKind::Front],
        DrawingAnnotations::with_typed_dimensions(
            Vec::new(),
            vec![
                DrawingAngularDimension::new(
                    DrawingDimensionId(1),
                    OrthographicViewKind::Front,
                    perpendicular,
                    8.0,
                    DrawingDimensionTolerance::None,
                )
                .unwrap(),
            ],
            vec![
                DrawingCircularDimension::new(
                    DrawingDimensionId(2),
                    OrthographicViewKind::Front,
                    circle_id.clone(),
                    DrawingCircularDimensionKind::Radius,
                    45.0,
                    6.0,
                    DrawingDimensionTolerance::None,
                )
                .unwrap(),
                DrawingCircularDimension::new(
                    DrawingDimensionId(3),
                    OrthographicViewKind::Front,
                    circle_id,
                    DrawingCircularDimensionKind::Diameter,
                    135.0,
                    6.0,
                    DrawingDimensionTolerance::symmetric(0.1).unwrap(),
                )
                .unwrap(),
            ],
            Vec::new(),
        ),
    )
    .unwrap();
    let (create, initial) =
        prepare_create_drawing_sheet(&document, &initial_registry, typed_sheet).unwrap();
    assert_eq!(initial.layout.angular_dimensions[0].label, "90°");
    assert_eq!(initial.layout.circular_dimensions[0].label, "R5 mm");
    assert_eq!(initial.layout.circular_dimensions[1].label, "⌀10 ±0.1 mm");
    document.commit_proposal(&create).unwrap();

    let edit = document
        .prepare_proposal(CommandBatch::new(vec![
            CanonicalCommand::SetFeatureDimension {
                id: EXTRUSION,
                dimension: Dimension::from_decimal("60").unwrap(),
            },
        ]))
        .unwrap();
    document.commit_proposal(&edit).unwrap();
    let edited_registry = graph_registry_with_circle(&document.current(), "typed-edited", 7.0);
    let edited = project_orthographic_drawing(
        &document.current(),
        &edited_registry,
        document.current().drawing_sheet(SHEET).unwrap(),
    )
    .unwrap();
    assert_eq!(edited.layout.angular_dimensions[0].label, "90°");
    assert_eq!(edited.layout.circular_dimensions[0].label, "R7 mm");
    assert_eq!(edited.layout.circular_dimensions[1].label, "⌀14 ±0.1 mm");
    assert_ne!(edited.layout.digest, initial.layout.digest);

    document.undo().unwrap();
    let undo_registry = graph_registry_with_circle(&document.current(), "typed-initial", 5.0);
    assert_eq!(
        project_orthographic_drawing(
            &document.current(),
            &undo_registry,
            document.current().drawing_sheet(SHEET).unwrap(),
        )
        .unwrap(),
        initial
    );
    document.redo().unwrap();
    let reopened = persistence::load(&persistence::save(&document.current()))
        .unwrap()
        .into_editable()
        .ok()
        .unwrap();
    let reopened_registry = graph_registry_with_circle(&reopened.current(), "typed-edited", 7.0);
    assert_eq!(
        project_orthographic_drawing(
            &reopened.current(),
            &reopened_registry,
            reopened.current().drawing_sheet(SHEET).unwrap(),
        )
        .unwrap(),
        edited
    );
}

#[test]
fn gdt_datums_follow_exact_model_change_consent_undo_and_save_open() {
    let mut document = seeded_document();
    let initial_registry = graph_registry_with_circle(&document.current(), "gdt-initial", 5.0);
    let plain_sheet = DrawingSheet::with_contract_and_views(
        SHEET,
        "GD&T exact",
        DrawingSource::Definition(DEFINITION),
        DrawingPageTemplate::default(),
        DrawingTitleBlock::new("GD&T exact", "GDT-001", "A", "Kečup").unwrap(),
        vec![OrthographicViewKind::Front],
    )
    .unwrap();
    let plain =
        project_orthographic_drawing(&document.current(), &initial_registry, &plain_sheet).unwrap();
    let source_line_id = plain.views[0].visible_lines[0].stable_line_id.clone();
    let make_sheet = |tolerance_mm| {
        DrawingSheet::with_contract_views_and_annotations(
            SHEET,
            "GD&T exact",
            DrawingSource::Definition(DEFINITION),
            DrawingPageTemplate::default(),
            DrawingTitleBlock::new("GD&T exact", "GDT-001", "A", "Kečup").unwrap(),
            vec![OrthographicViewKind::Front],
            DrawingAnnotations::with_manufacturing_annotations(
                Vec::new(),
                Vec::new(),
                Vec::new(),
                vec![
                    DrawingDatumSymbol::new(
                        DrawingDatumId(1),
                        OrthographicViewKind::Front,
                        source_line_id.clone(),
                        "A",
                        [15.0, 15.0],
                    )
                    .unwrap(),
                ],
                vec![
                    DrawingFeatureControlFrame::new(
                        DrawingFeatureControlFrameId(1),
                        OrthographicViewKind::Front,
                        source_line_id.clone(),
                        DrawingGeometricCharacteristic::Perpendicularity,
                        tolerance_mm,
                        false,
                        DrawingMaterialCondition::RegardlessOfFeatureSize,
                        vec![
                            DrawingDatumReference::new("A", DrawingMaterialCondition::None)
                                .unwrap(),
                        ],
                        [25.0, 25.0],
                    )
                    .unwrap(),
                ],
                Vec::new(),
            ),
        )
        .unwrap()
    };

    let before = stamp(&document);
    let (create, initial) =
        prepare_create_drawing_sheet(&document, &initial_registry, make_sheet(0.05)).unwrap();
    assert_eq!(
        stamp(&document),
        before,
        "preview must remain observational"
    );
    assert_eq!(initial.layout.datum_symbols[0].label, "A");
    assert_eq!(
        initial.layout.feature_control_frames[0].label,
        // ISO 8015: regardless of feature size is the default and has no sign.
        "PERPENDICULARITY | 0.05 | A"
    );
    document.commit_proposal(&create).unwrap();
    let committed_digest = document.current().canonical_digest();
    assert_eq!(document.visible_undo_steps(), before.undo + 1);
    document.undo().unwrap();
    assert!(document.current().drawing_sheet(SHEET).is_none());
    document.redo().unwrap();
    assert_eq!(document.current().canonical_digest(), committed_digest);

    let current_registry =
        ExactResultRegistry::carried_forward(&document.current(), &initial_registry);
    let stale_edit = prepare_edit_drawing_sheet(&document, &current_registry, make_sheet(0.1))
        .unwrap()
        .0;
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetFeatureDimension {
                id: EXTRUSION,
                dimension: Dimension::from_decimal("60").unwrap(),
            },
        ]))
        .unwrap();
    let before_stale_confirm = stamp(&document);
    assert!(matches!(
        document.commit_proposal(&stale_edit),
        Err(ProposalCommitError::Stale(_))
    ));
    assert_eq!(stamp(&document), before_stale_confirm);
    assert_eq!(
        document
            .current()
            .drawing_sheet(SHEET)
            .unwrap()
            .feature_control_frames()[0]
            .tolerance_mm(),
        0.05
    );

    let edited_registry = graph_registry_with_circle(&document.current(), "gdt-edited", 7.0);
    let edited = project_orthographic_drawing(
        &document.current(),
        &edited_registry,
        document.current().drawing_sheet(SHEET).unwrap(),
    )
    .unwrap();
    assert_eq!(
        edited.layout.datum_symbols[0].source_line_id,
        source_line_id
    );
    assert_eq!(edited.layout.feature_control_frames[0].tolerance_mm, 0.05);
    assert_ne!(edited.layout.digest, initial.layout.digest);

    let reopened = persistence::load(&persistence::save(&document.current()))
        .unwrap()
        .into_editable()
        .ok()
        .unwrap();
    let reopened_registry = graph_registry_with_circle(&reopened.current(), "gdt-edited", 7.0);
    assert_eq!(
        project_orthographic_drawing(
            &reopened.current(),
            &reopened_registry,
            reopened.current().drawing_sheet(SHEET).unwrap(),
        )
        .unwrap(),
        edited
    );
}

#[test]
fn associative_toleranced_dimensions_recompute_across_undo_redo_and_save_open() {
    let mut document = seeded_document();
    let initial_registry = registry(
        &document.current(),
        "dimension-initial",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]],
    );
    let plain_sheet = DrawingSheet::with_contract_and_views(
        SHEET,
        "Dimensioned",
        DrawingSource::Definition(DEFINITION),
        DrawingPageTemplate::default(),
        DrawingTitleBlock::new("Dimensioned", "DIM-001", "A", "Kečup").unwrap(),
        vec![OrthographicViewKind::Front],
    )
    .unwrap();
    let plain =
        project_orthographic_drawing(&document.current(), &initial_registry, &plain_sheet).unwrap();
    let source_line_id = plain.views[0]
        .visible_lines
        .iter()
        .find(|line| {
            let delta = [
                line.end_mm[0] - line.start_mm[0],
                line.end_mm[1] - line.start_mm[1],
            ];
            (ketchup_geometry::linalg::dot2(delta, delta) - 900.0).abs() <= 1.0e-9
        })
        .unwrap()
        .stable_line_id
        .clone();
    let symmetric_tolerance = DrawingDimensionTolerance::symmetric(0.2).unwrap();
    let bilateral_tolerance = DrawingDimensionTolerance::bilateral(0.3, 0.1).unwrap();
    let dimensions = vec![
        DrawingLinearDimension::with_tolerance(
            DrawingDimensionId(1),
            OrthographicViewKind::Front,
            source_line_id.clone(),
            8.0,
            symmetric_tolerance,
        )
        .unwrap(),
        DrawingLinearDimension::with_tolerance(
            DrawingDimensionId(2),
            OrthographicViewKind::Front,
            source_line_id.clone(),
            16.0,
            bilateral_tolerance,
        )
        .unwrap(),
    ];
    let dimensioned_sheet = DrawingSheet::with_contract_views_and_dimensions(
        SHEET,
        "Dimensioned",
        DrawingSource::Definition(DEFINITION),
        DrawingPageTemplate::default(),
        DrawingTitleBlock::new("Dimensioned", "DIM-001", "A", "Kečup").unwrap(),
        vec![OrthographicViewKind::Front],
        dimensions,
    )
    .unwrap();
    let digest_without_dimension = document
        .preview_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateDrawingSheet(plain_sheet),
        ]))
        .unwrap()
        .canonical_digest();
    let (create, initial) =
        prepare_create_drawing_sheet(&document, &initial_registry, dimensioned_sheet).unwrap();
    assert_ne!(create.intended_result_digest(), digest_without_dimension);
    assert_eq!(initial.layout.linear_dimensions.len(), 2);
    assert!(
        initial
            .layout
            .linear_dimensions
            .iter()
            .all(|dimension| dimension.source_line_id == source_line_id)
    );
    assert_eq!(initial.layout.linear_dimensions[0].value_mm, 30.0);
    assert_eq!(
        initial.layout.linear_dimensions[0].tolerance,
        symmetric_tolerance
    );
    assert_eq!(initial.layout.linear_dimensions[0].label, "30 ±0.2 mm");
    assert_eq!(initial.layout.linear_dimensions[1].value_mm, 30.0);
    assert_eq!(
        initial.layout.linear_dimensions[1].tolerance,
        bilateral_tolerance
    );
    assert_eq!(initial.layout.linear_dimensions[1].label, "30 +0.3/-0.1 mm");
    assert_ne!(initial.layout.digest, plain.layout.digest);
    document.commit_proposal(&create).unwrap();

    let edit = document
        .prepare_proposal(CommandBatch::new(vec![
            CanonicalCommand::SetFeatureDimension {
                id: EXTRUSION,
                dimension: Dimension::from_decimal("60").unwrap(),
            },
        ]))
        .unwrap();
    document.commit_proposal(&edit).unwrap();
    let edited_registry = registry(
        &document.current(),
        "dimension-edited",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 60.0]],
    );
    let edited = project_orthographic_drawing(
        &document.current(),
        &edited_registry,
        document.current().drawing_sheet(SHEET).unwrap(),
    )
    .unwrap();
    assert_eq!(edited.layout.linear_dimensions[0].value_mm, 60.0);
    assert_eq!(
        edited.layout.linear_dimensions[0].tolerance,
        symmetric_tolerance
    );
    assert_eq!(edited.layout.linear_dimensions[0].label, "60 ±0.2 mm");
    assert_eq!(edited.layout.linear_dimensions[1].value_mm, 60.0);
    assert_eq!(
        edited.layout.linear_dimensions[1].tolerance,
        bilateral_tolerance
    );
    assert_eq!(edited.layout.linear_dimensions[1].label, "60 +0.3/-0.1 mm");
    assert_eq!(
        edited.layout.linear_dimensions[0].source_line_id,
        initial.layout.linear_dimensions[0].source_line_id
    );

    document.undo().unwrap();
    let undo_registry = registry(
        &document.current(),
        "dimension-initial",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]],
    );
    assert_eq!(
        project_orthographic_drawing(
            &document.current(),
            &undo_registry,
            document.current().drawing_sheet(SHEET).unwrap(),
        )
        .unwrap(),
        initial
    );
    document.redo().unwrap();
    let redo_registry = registry(
        &document.current(),
        "dimension-edited",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 60.0]],
    );
    assert_eq!(
        project_orthographic_drawing(
            &document.current(),
            &redo_registry,
            document.current().drawing_sheet(SHEET).unwrap(),
        )
        .unwrap(),
        edited
    );

    let reopened = persistence::load(&persistence::save(&document.current()))
        .unwrap()
        .into_editable()
        .ok()
        .unwrap();
    let reopened_registry = registry(
        &reopened.current(),
        "dimension-edited",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 60.0]],
    );
    assert_eq!(
        project_orthographic_drawing(
            &reopened.current(),
            &reopened_registry,
            reopened.current().drawing_sheet(SHEET).unwrap(),
        )
        .unwrap(),
        edited
    );
}

#[test]
fn associative_notes_and_title_block_follow_source_metadata_across_undo_redo_and_save_open() {
    let mut document = seeded_document();
    let initial_registry = registry(
        &document.current(),
        "annotation-initial",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]],
    );
    let sheet = DrawingSheet::with_contract_views_and_annotations(
        SHEET,
        "Manufacturing",
        DrawingSource::Definition(DEFINITION),
        DrawingPageTemplate::default(),
        DrawingTitleBlock::parametric("{source_name}", "Sheet {sheet_name}", "A", "Kečup").unwrap(),
        vec![OrthographicViewKind::Front],
        DrawingAnnotations::new(
            Vec::new(),
            vec![
                DrawingNote::new(
                    DrawingNoteId(1),
                    [30.0, 60.0],
                    "Manufacture {source_name} from {sheet_name}",
                )
                .unwrap(),
            ],
        ),
    )
    .unwrap();
    let (create, initial) =
        prepare_create_drawing_sheet(&document, &initial_registry, sheet.clone()).unwrap();
    assert_eq!(initial.layout.title_block.title(), "Drawing part");
    assert_eq!(
        initial.layout.title_block.drawing_number(),
        "Sheet Manufacturing"
    );
    assert_eq!(
        initial.layout.notes[0].text,
        "Manufacture Drawing part from Manufacturing"
    );
    assert_eq!(initial.layout.notes[0].stable_note_id, "sheet-10/note-1");
    document.commit_proposal(&create).unwrap();

    let rename = document
        .prepare_proposal(CommandBatch::new(vec![
            CanonicalCommand::RenameDefinition {
                id: DEFINITION,
                name: "Renamed part".into(),
            },
        ]))
        .unwrap();
    document.commit_proposal(&rename).unwrap();
    let renamed_registry = registry(
        &document.current(),
        "annotation-renamed",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]],
    );
    let renamed = project_orthographic_drawing(
        &document.current(),
        &renamed_registry,
        document.current().drawing_sheet(SHEET).unwrap(),
    )
    .unwrap();
    assert_eq!(renamed.layout.title_block.title(), "Renamed part");
    assert_eq!(
        renamed.layout.notes[0].text,
        "Manufacture Renamed part from Manufacturing"
    );
    assert_ne!(renamed.layout.digest, initial.layout.digest);

    document.undo().unwrap();
    let undo_registry = registry(
        &document.current(),
        "annotation-initial",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]],
    );
    assert_eq!(
        project_orthographic_drawing(
            &document.current(),
            &undo_registry,
            document.current().drawing_sheet(SHEET).unwrap(),
        )
        .unwrap(),
        initial
    );
    document.redo().unwrap();
    let redo_registry = registry(
        &document.current(),
        "annotation-renamed",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]],
    );
    assert_eq!(
        project_orthographic_drawing(
            &document.current(),
            &redo_registry,
            document.current().drawing_sheet(SHEET).unwrap(),
        )
        .unwrap(),
        renamed
    );

    let saved = persistence::save(&document.current());
    let reopened = persistence::load(&saved)
        .unwrap()
        .into_editable()
        .ok()
        .unwrap();
    assert_eq!(reopened.current().drawing_sheet(SHEET), Some(&sheet));
    assert_eq!(persistence::save(&reopened.current()), saved);
    let reopened_registry = registry(
        &reopened.current(),
        "annotation-renamed",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]],
    );
    assert_eq!(
        project_orthographic_drawing(
            &reopened.current(),
            &reopened_registry,
            reopened.current().drawing_sheet(SHEET).unwrap(),
        )
        .unwrap(),
        renamed
    );
}

#[test]
fn svg_text_renders_at_viewbox_scale_without_annotation_collisions() {
    let mut document = seeded_document();
    let exact = registry(
        &document.current(),
        "svg-text-scale",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]],
    );
    let plain_sheet = DrawingSheet::with_contract_and_views(
        SHEET,
        "SVG text scale",
        DrawingSource::Definition(DEFINITION),
        DrawingPageTemplate::default(),
        DrawingTitleBlock::new("Title", "Number", "Revision", "Author").unwrap(),
        vec![OrthographicViewKind::Front],
    )
    .unwrap();
    let plain = project_orthographic_drawing(&document.current(), &exact, &plain_sheet).unwrap();
    let source_line_id = plain.views[0]
        .visible_lines
        .iter()
        .find(|line| {
            let delta = [
                line.end_mm[0] - line.start_mm[0],
                line.end_mm[1] - line.start_mm[1],
            ];
            (ketchup_geometry::linalg::dot2(delta, delta) - 900.0).abs() <= 1.0e-9
        })
        .unwrap()
        .stable_line_id
        .clone();
    let sheet = DrawingSheet::with_contract_views_and_annotations(
        SHEET,
        "SVG text scale",
        DrawingSource::Definition(DEFINITION),
        DrawingPageTemplate::default(),
        DrawingTitleBlock::new("Title", "Number", "Revision", "Author").unwrap(),
        vec![OrthographicViewKind::Front],
        DrawingAnnotations::new(
            vec![
                DrawingLinearDimension::new(
                    DrawingDimensionId(1),
                    OrthographicViewKind::Front,
                    source_line_id,
                    8.0,
                )
                .unwrap(),
            ],
            vec![],
        ),
    )
    .unwrap();
    let (create, drawing) = prepare_create_drawing_sheet(&document, &exact, sheet).unwrap();
    document.commit_proposal(&create).unwrap();
    let exported = export_drawing(&document.current(), &drawing).unwrap();

    let mut options = resvg::usvg::Options::default();
    options.fontdb_mut().load_system_fonts();
    let font_family = options
        .fontdb
        .faces()
        .next()
        .and_then(|face| face.families.first())
        .map(|(family, _)| family.clone())
        .unwrap();
    options.fontdb_mut().set_sans_serif_family(font_family);
    let tree = resvg::usvg::Tree::from_data(exported.svg(), &options).unwrap();
    let size = tree.size().to_int_size();
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size.width(), size.height()).unwrap();
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::identity(),
        &mut pixmap.as_mut(),
    );
    assert!(pixmap.data().chunks_exact(4).any(|pixel| pixel[3] != 0));

    let pixels_per_mm = tree.size().height() / drawing.layout.page_size_mm[1] as f32;
    let max_text_height = 5.0 * pixels_per_mm;
    let dimension = rendered_svg_node_bounds(&tree, "sheet-10/dimension-1");
    assert!(dimension[3] - dimension[1] < max_text_height);

    let title_border = rendered_svg_node_bounds(&tree, "title-block-2");
    let title_rows = [
        rendered_svg_node_bounds(&tree, "title-block/title"),
        rendered_svg_node_bounds(&tree, "title-block/drawing-number"),
        rendered_svg_node_bounds(&tree, "title-block/revision"),
        rendered_svg_node_bounds(&tree, "title-block/author"),
    ];
    assert!(title_rows[0][1] > title_border[3]);
    assert!(
        title_rows
            .iter()
            .all(|bounds| bounds[3] - bounds[1] < max_text_height)
    );
    assert!(title_rows.windows(2).all(|rows| rows[0][3] < rows[1][1]));
}

/// The seeded box with a sheet of its front view, a toleranced dimension, a
/// Slovak note and a parametric title block, and the drawing of that sheet.
fn annotated_sheet() -> (DocumentStore, ketchup_model::drawing::OrthographicDrawing) {
    let mut document = seeded_document();
    let initial_registry = registry(
        &document.current(),
        "export-initial",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]],
    );
    let plain_sheet = DrawingSheet::with_contract_and_views(
        SHEET,
        "Export",
        DrawingSource::Definition(DEFINITION),
        DrawingPageTemplate::default(),
        DrawingTitleBlock::new("Export", "", "", "").unwrap(),
        vec![OrthographicViewKind::Front],
    )
    .unwrap();
    let plain =
        project_orthographic_drawing(&document.current(), &initial_registry, &plain_sheet).unwrap();
    let source_line_id = plain.views[0]
        .visible_lines
        .iter()
        .find(|line| {
            let delta = [
                line.end_mm[0] - line.start_mm[0],
                line.end_mm[1] - line.start_mm[1],
            ];
            (ketchup_geometry::linalg::dot2(delta, delta) - 900.0).abs() <= 1.0e-9
        })
        .unwrap()
        .stable_line_id
        .clone();
    let sheet = DrawingSheet::with_contract_views_and_annotations(
        SHEET,
        "Export",
        DrawingSource::Definition(DEFINITION),
        DrawingPageTemplate::default(),
        DrawingTitleBlock::parametric("Výkres súčiastky", "ČV-⌀10", "Ž", "Kečup").unwrap(),
        vec![OrthographicViewKind::Front],
        DrawingAnnotations::new(
            vec![
                DrawingLinearDimension::with_tolerance(
                    DrawingDimensionId(1),
                    OrthographicViewKind::Front,
                    source_line_id,
                    8.0,
                    DrawingDimensionTolerance::symmetric(0.2).unwrap(),
                )
                .unwrap(),
            ],
            vec![
                DrawingNote::new(
                    DrawingNoteId(1),
                    [30.0, 60.0],
                    "Priemer ⌀10 mm; hĺbka 5 mm; tolerancia ±0.2 mm",
                )
                .unwrap(),
            ],
        ),
    )
    .unwrap();
    let (create, initial_drawing) =
        prepare_create_drawing_sheet(&document, &initial_registry, sheet).unwrap();
    document.commit_proposal(&create).unwrap();
    (document, initial_drawing)
}

#[test]
fn production_exports_are_stable_across_recompute_undo_redo_and_save_open() {
    let (mut document, initial_drawing) = annotated_sheet();
    let initial = export_drawing(&document.current(), &initial_drawing).unwrap();
    assert_eq!(
        export_drawing(&document.current(), &initial_drawing).unwrap(),
        initial
    );
    // A sheet written as DXF or DWG draws its DXF alone, the same one
    // (review 2026-11-02 MF-125).
    let dxf_only = export_drawing_dxf(&document.current(), &initial_drawing).unwrap();
    assert_eq!(
        (
            dxf_only.dxf(),
            dxf_only.dxf_curves(),
            dxf_only.annotations()
        ),
        (initial.dxf(), initial.dxf_curves(), initial.annotations())
    );
    let svg = std::str::from_utf8(initial.svg()).unwrap();
    assert!(svg.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>"));
    assert!(svg.contains("class=\"VISIBLE\""));
    assert!(svg.contains("class=\"HIDDEN\""));
    assert!(svg.contains("class=\"DIMENSION\""));
    assert!(svg.contains("30 ±0.2 mm"));
    assert!(svg.contains("Priemer ⌀10 mm; hĺbka 5 mm; tolerancia ±0.2 mm"));
    assert!(svg.contains(">Výkres súčiastky</text>"));
    let dxf = std::str::from_utf8(initial.dxf()).unwrap();
    assert!(dxf.contains("$INSUNITS\n70\n4"));
    assert!(dxf.contains("8\nVISIBLE"));
    assert!(dxf.contains("8\nHIDDEN\n6\nHIDDEN"));
    assert!(dxf.contains("8\nDIMENSION"));
    assert!(dxf.contains("0\nTABLE\n2\nAPPID\n70\n1\n0\nAPPID\n2\nKETCHUP\n70\n0\n0\nENDTAB"));
    let dxf_lines = dxf.lines().collect::<Vec<_>>();
    for (index, _) in dxf_lines
        .iter()
        .enumerate()
        .filter(|(_, line)| **line == "1000")
    {
        assert_eq!(&dxf_lines[index - 2..index], &["1001", "KETCHUP"]);
    }
    assert!(dxf.contains("30 \\U+00B10.2 mm"));
    let pdf = String::from_utf8_lossy(initial.pdf().unwrap());
    assert!(pdf.starts_with("%PDF-1.7"));
    assert!(pdf.contains("/Encoding /Identity-H"));
    let copied = pdf_copied_texts(initial.pdf().unwrap());
    for character in ['č', '±', '⌀'] {
        assert!(copied.contains(&character), "{character}: {copied:?}");
    }
    assert!(!copied.contains(&'?'), "{copied:?}");
    assert!(pdf.ends_with("%%EOF\n"));

    let edit = document
        .prepare_proposal(CommandBatch::new(vec![
            CanonicalCommand::SetFeatureDimension {
                id: EXTRUSION,
                dimension: Dimension::from_decimal("60").unwrap(),
            },
        ]))
        .unwrap();
    document.commit_proposal(&edit).unwrap();
    assert_eq!(
        export_drawing(&document.current(), &initial_drawing),
        Err(DrawingExportError::StaleDrawing)
    );
    assert_eq!(
        export_drawing_dxf(&document.current(), &initial_drawing),
        Err(DrawingExportError::StaleDrawing)
    );
    let edited_registry = registry(
        &document.current(),
        "export-edited",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 60.0]],
    );
    let edited_drawing = project_orthographic_drawing(
        &document.current(),
        &edited_registry,
        document.current().drawing_sheet(SHEET).unwrap(),
    )
    .unwrap();
    let edited = export_drawing(&document.current(), &edited_drawing).unwrap();
    assert_ne!(edited, initial);
    assert!(
        std::str::from_utf8(edited.svg())
            .unwrap()
            .contains("60 ±0.2 mm")
    );

    document.undo().unwrap();
    let undo_registry = registry(
        &document.current(),
        "export-initial",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]],
    );
    let undo_drawing = project_orthographic_drawing(
        &document.current(),
        &undo_registry,
        document.current().drawing_sheet(SHEET).unwrap(),
    )
    .unwrap();
    assert_eq!(
        export_drawing(&document.current(), &undo_drawing).unwrap(),
        initial
    );

    document.redo().unwrap();
    let redo_registry = registry(
        &document.current(),
        "export-edited",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 60.0]],
    );
    let redo_drawing = project_orthographic_drawing(
        &document.current(),
        &redo_registry,
        document.current().drawing_sheet(SHEET).unwrap(),
    )
    .unwrap();
    assert_eq!(
        export_drawing(&document.current(), &redo_drawing).unwrap(),
        edited
    );

    let reopened = persistence::load(&persistence::save(&document.current()))
        .unwrap()
        .into_editable()
        .ok()
        .unwrap();
    let reopened_registry = registry(
        &reopened.current(),
        "export-edited",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 60.0]],
    );
    let reopened_drawing = project_orthographic_drawing(
        &reopened.current(),
        &reopened_registry,
        reopened.current().drawing_sheet(SHEET).unwrap(),
    )
    .unwrap();
    assert_eq!(
        export_drawing(&reopened.current(), &reopened_drawing).unwrap(),
        edited
    );
}

/// Review 2026-11-01 MF-107: a character the sheet typeface cannot draw
/// (here the prime of 5′) refuses the PDF only; the SVG and DXF carry it.
#[test]
fn pdf_export_rejects_text_outside_its_declared_font_repertoire() {
    let mut document = seeded_document();
    let exact = registry(
        &document.current(),
        "unsupported-pdf-text",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]],
    );
    let sheet = DrawingSheet::with_contract_and_views(
        SHEET,
        "Unsupported PDF text",
        DrawingSource::Definition(DEFINITION),
        DrawingPageTemplate::default(),
        DrawingTitleBlock::new("Drawing 5′", "", "", "").unwrap(),
        vec![OrthographicViewKind::Front],
    )
    .unwrap();
    let (create, drawing) = prepare_create_drawing_sheet(&document, &exact, sheet).unwrap();
    document.commit_proposal(&create).unwrap();
    let before = stamp(&document);

    let exported = export_drawing(&document.current(), &drawing).unwrap();
    assert_eq!(
        exported.pdf(),
        Err(DrawingExportError::UnsupportedPdfText {
            character: '′',
            text: "Drawing 5′".to_owned(),
        })
    );
    assert!(String::from_utf8_lossy(exported.svg()).contains("Drawing 5′"));
    assert!(String::from_utf8_lossy(exported.dxf()).contains("Drawing 5\\U+2032"));
    assert_eq!(stamp(&document), before);
}

/// Review 2026-10-31 MF-84: the PDF font knew Slovak letters only, so a
/// Czech, German or Polish name on a sheet refused the SVG, DXF and PDF
/// together. The sheet typeface is embedded and draws them.
#[test]
fn czech_german_and_polish_text_is_drawn_into_every_format() {
    let mut document = seeded_document();
    let exact = registry(
        &document.current(),
        "central-european-text",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]],
    );
    let title = "Dvířka – Größe łů";
    let sheet = DrawingSheet::with_contract_and_views(
        SHEET,
        "Central European text",
        DrawingSource::Definition(DEFINITION),
        DrawingPageTemplate::default(),
        DrawingTitleBlock::new(title, "", "", "").unwrap(),
        vec![OrthographicViewKind::Front],
    )
    .unwrap();
    let (create, drawing) = prepare_create_drawing_sheet(&document, &exact, sheet).unwrap();
    document.commit_proposal(&create).unwrap();

    let bundle = export_drawing(&document.current(), &drawing).unwrap();
    assert!(std::str::from_utf8(bundle.svg()).unwrap().contains(title));
    assert!(!bundle.dxf().is_empty());
    let pdf = String::from_utf8_lossy(bundle.pdf().unwrap());
    assert!(pdf.contains("/Encoding /Identity-H"), "{pdf}");
    assert!(pdf.contains("/FontFile2"), "{pdf}");
    let copied = pdf_copied_texts(bundle.pdf().unwrap());
    for character in title.chars() {
        assert!(
            copied.contains(&character),
            "{character} copies from the PDF"
        );
    }
}

/// The characters the PDF's ToUnicode map gives its glyphs.
fn pdf_copied_texts(pdf: &[u8]) -> BTreeSet<char> {
    let mut copied = BTreeSet::new();
    let mut rest = pdf;
    while let Some(start) = rest
        .windows(b"stream\n".len())
        .position(|window| window == b"stream\n")
    {
        let body = &rest[start + b"stream\n".len()..];
        let end = body
            .windows(b"\nendstream".len())
            .position(|window| window == b"\nendstream")
            .unwrap();
        if let Ok(data) = miniz_oxide::inflate::decompress_to_vec_zlib(&body[..end]) {
            let text = String::from_utf8_lossy(&data);
            if text.contains("beginbfchar") {
                for line in text.lines() {
                    let parts = line.split(' ').collect::<Vec<_>>();
                    if let [glyph, target] = parts[..]
                        && glyph.len() == 6
                        && let Ok(code) = u32::from_str_radix(target.trim_matches(['<', '>']), 16)
                    {
                        copied.extend(char::from_u32(code));
                    }
                }
            }
        }
        rest = &body[end + b"\nendstream".len()..];
    }
    copied
}

/// The values of the R12 TEXT entities whose KETCHUP id is `id`, in file
/// order, with the `\U+XXXX` escapes decoded.
fn dxf_text_values(dxf: &str, id: &str) -> Vec<String> {
    let lines: Vec<&str> = dxf.lines().collect();
    let mut values = Vec::new();
    let mut entity = "";
    let mut value = String::new();
    for pair in lines.chunks(2) {
        let [code, data] = pair else { break };
        match code.trim() {
            "0" => entity = data,
            "1" if entity == "TEXT" => value = (*data).to_owned(),
            "1000" if entity == "TEXT" && *data == id => values.push(value.clone()),
            _ => {}
        }
    }
    values.iter().map(|escaped| dxf_decoded(escaped)).collect()
}

/// Every R12 TEXT entity of the title block as (KETCHUP id, baseline y, height).
fn dxf_title_block_rows(dxf: &str) -> Vec<(String, f64, f64)> {
    let lines: Vec<&str> = dxf.lines().collect();
    let mut rows = Vec::new();
    let (mut entity, mut y, mut height) = ("", 0.0, 0.0);
    for pair in lines.chunks(2) {
        let [code, data] = pair else { break };
        match code.trim() {
            "0" => entity = data,
            "20" if entity == "TEXT" => y = data.parse().unwrap(),
            "40" if entity == "TEXT" => height = data.parse().unwrap(),
            "1000" if entity == "TEXT" && data.starts_with("title-block/") => {
                rows.push(((*data).to_owned(), y, height));
            }
            _ => {}
        }
    }
    rows
}

fn dxf_decoded(escaped: &str) -> String {
    let mut decoded = String::new();
    let mut rest = escaped;
    while let Some(at) = rest.find("\\U+") {
        decoded.push_str(&rest[..at]);
        let code = u32::from_str_radix(&rest[at + 3..at + 7], 16).unwrap();
        decoded.push(char::from_u32(code).unwrap());
        rest = &rest[at + 7..];
    }
    decoded.push_str(rest);
    decoded
}

#[test]
fn dxf_export_carries_any_title_the_model_accepts_in_r12_strings() {
    let mut document = seeded_document();
    // 255 characters fit a group-1 string of R12; each non-ASCII letter is a
    // 7-character escape such as \U+010C. Every title here is accepted by the
    // model (at most 256 bytes) yet needs more than 255 characters escaped, so
    // the export splits it over several TEXT lines instead of refusing the sheet.
    let fitting = format!("{}{}", "Č".repeat(36), "x".repeat(3));
    let escaped_too_long = "Č".repeat(37);
    let ascii_too_long = "x".repeat(256);
    let slovak_note = "Lepené lamelové hranoly zo smreka, povrch brúsený zrnitosťou 120, \
        dvakrát olejovaný, tolerancia dĺžky 1 mm, šírky a hrúbky 0,5 mm, hrany zaoblené R2, \
        škáry tesné, bez trhlín a súkov väčších ako 20 mm";
    assert!(slovak_note.len() <= 256);
    assert!(
        slovak_note.chars().count() + 6 * slovak_note.chars().filter(|c| !c.is_ascii()).count()
            > 255
    );
    let longest = "Č".repeat(128);
    for (index, (title, fits)) in [
        (fitting.as_str(), true),
        (escaped_too_long.as_str(), false),
        (ascii_too_long.as_str(), false),
        (slovak_note, false),
        (longest.as_str(), false),
    ]
    .into_iter()
    .enumerate()
    {
        let exact = registry(
            &document.current(),
            "long-dxf-text",
            [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]],
        );
        let sheet = DrawingSheet::with_contract_and_views(
            DrawingSheetId(SHEET.0 + 100 + index as u64),
            "Long DXF text",
            DrawingSource::Definition(DEFINITION),
            DrawingPageTemplate::default(),
            DrawingTitleBlock::new(title, "DWG-001", "B", "Ing. Novák").unwrap(),
            vec![OrthographicViewKind::Front],
        )
        .unwrap();
        let (create, drawing) = prepare_create_drawing_sheet(&document, &exact, sheet).unwrap();
        document.commit_proposal(&create).unwrap();
        let before = stamp(&document);
        let exported = export_drawing(&document.current(), &drawing).unwrap();
        let dxf = String::from_utf8(exported.dxf().to_vec()).unwrap();
        assert!(
            dxf.lines().all(|line| line.chars().count() <= 255),
            "{title}"
        );
        let pieces = dxf_text_values(&dxf, "title-block/title");
        assert_eq!(pieces.len() == 1, fits, "{title}");
        assert_eq!(pieces.concat(), title);
        if fits {
            assert!(dxf.contains(&format!("{}xxx", "\\U+010C".repeat(36))));
        }
        assert_title_block_is_readable(&drawing, &exported, &dxf, title);
        assert_eq!(stamp(&document), before);
    }
}

/// Four fields of the longest text the model accepts need 16 lines, more than
/// the title block holds even at the smallest legible size: the export says so
/// instead of printing them over each other or outside the frame.
#[test]
fn a_title_block_that_cannot_fit_its_frame_refuses_the_export() {
    let mut document = seeded_document();
    let exact = registry(
        &document.current(),
        "overfull-title-block",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]],
    );
    let longest = "Č".repeat(128);
    let sheet = DrawingSheet::with_contract_and_views(
        SHEET,
        "Overfull title block",
        DrawingSource::Definition(DEFINITION),
        DrawingPageTemplate::default(),
        DrawingTitleBlock::new(&longest, &longest, &longest, &longest).unwrap(),
        vec![OrthographicViewKind::Front],
    )
    .unwrap();
    let (create, drawing) = prepare_create_drawing_sheet(&document, &exact, sheet).unwrap();
    document.commit_proposal(&create).unwrap();
    assert_eq!(
        export_drawing(&document.current(), &drawing),
        Err(DrawingExportError::TitleBlockTooLong)
    );
}

/// Every line of the title block, in the DXF and in the rendered SVG, lies
/// inside the title-block frame and clear of the lines above and below it.
fn assert_title_block_is_readable(
    drawing: &ketchup_model::drawing::OrthographicDrawing,
    exported: &ketchup_model::drawing_export::DrawingExportBundle,
    dxf: &str,
    title: &str,
) {
    let [[left, bottom], [right, top]] = drawing.layout.title_block_bounds_mm;
    let mut rows = dxf_title_block_rows(dxf);
    assert_eq!(
        rows.iter()
            .map(|(id, ..)| id.as_str())
            .filter(|id| *id != "title-block/title")
            .collect::<Vec<_>>(),
        [
            "title-block/drawing-number",
            "title-block/revision",
            "title-block/author"
        ]
    );
    rows.sort_by(|first, second| second.1.total_cmp(&first.1));
    for (id, y, height) in &rows {
        assert!(
            *y - 0.25 * height >= bottom && *y + height <= top,
            "{id} at {y} leaves the frame {bottom}..{top}: {title}"
        );
    }
    for pair in rows.windows(2) {
        let [
            (upper, upper_y, upper_height),
            (lower, lower_y, lower_height),
        ] = pair
        else {
            unreachable!()
        };
        assert!(
            lower_y + lower_height <= upper_y - 0.25 * upper_height,
            "{lower} at {lower_y} overlaps {upper} at {upper_y}: {title}"
        );
    }

    let mut options = resvg::usvg::Options::default();
    options.fontdb_mut().load_system_fonts();
    let font_family = options
        .fontdb
        .faces()
        .find(|face| face.families.iter().any(|(family, _)| family == "Arial"))
        .or_else(|| options.fontdb.faces().next())
        .and_then(|face| face.families.first())
        .map(|(family, _)| family.clone())
        .unwrap();
    options.fontdb_mut().set_sans_serif_family(font_family);
    let tree = resvg::usvg::Tree::from_data(exported.svg(), &options).unwrap();
    let pixels_per_mm = tree.size().height() / drawing.layout.page_size_mm[1] as f32;
    let page_height = drawing.layout.page_size_mm[1] as f32;
    let frame = [
        left as f32 * pixels_per_mm,
        (page_height - top as f32) * pixels_per_mm,
        right as f32 * pixels_per_mm,
        (page_height - bottom as f32) * pixels_per_mm,
    ];
    let svg_rows = [
        "title-block/title",
        "title-block/drawing-number",
        "title-block/revision",
        "title-block/author",
    ]
    .map(|id| rendered_svg_node_bounds(&tree, id));
    for bounds in &svg_rows {
        assert!(
            bounds[0] >= frame[0]
                && bounds[1] >= frame[1]
                && bounds[2] <= frame[2]
                && bounds[3] <= frame[3],
            "{bounds:?} outside the frame {frame:?}: {title}"
        );
    }
    assert!(
        svg_rows.windows(2).all(|rows| rows[0][3] < rows[1][1]),
        "{svg_rows:?}: {title}"
    );
}

#[test]
fn stale_malformed_and_excessive_exports_fail_without_mutation() {
    let mut document = seeded_document();
    let exact = registry(
        &document.current(),
        "export-negative",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]],
    );
    let (create, drawing) =
        prepare_create_drawing_sheet(&document, &exact, sheet("Export")).unwrap();
    document.commit_proposal(&create).unwrap();
    let before = stamp(&document);

    let mut malformed = drawing.clone();
    malformed.layout.digest = "corrupt".into();
    assert_eq!(
        export_drawing(&document.current(), &malformed),
        Err(DrawingExportError::InvalidDrawing)
    );

    let mut excessive = drawing.clone();
    let line = excessive.views[0].visible_lines[0].clone();
    excessive.views[0].visible_lines.resize(100_001, line);
    assert_eq!(
        export_drawing(&document.current(), &excessive),
        Err(DrawingExportError::ResourceLimit)
    );
    assert_eq!(stamp(&document), before);
}

#[test]
fn invalid_and_excessive_annotations_fail_without_mutation() {
    assert_eq!(
        DrawingTitleBlock::parametric("{unknown}", "", "", ""),
        Err(DrawingError::InvalidTitleBlock)
    );
    assert_eq!(
        DrawingNote::new(DrawingNoteId(0), [30.0, 60.0], "Note"),
        Err(DrawingError::InvalidAnnotation)
    );
    assert_eq!(
        DrawingNote::new(DrawingNoteId(1), [f64::NAN, 60.0], "Note"),
        Err(DrawingError::InvalidAnnotation)
    );
    assert_eq!(
        DrawingNote::new(DrawingNoteId(1), [30.0, 60.0], "{unknown}"),
        Err(DrawingError::InvalidAnnotation)
    );

    let document = seeded_document();
    let exact = registry(
        &document.current(),
        "annotation-errors",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]],
    );
    let outside = DrawingSheet::with_contract_views_and_annotations(
        SHEET,
        "Outside note",
        DrawingSource::Definition(DEFINITION),
        DrawingPageTemplate::default(),
        DrawingTitleBlock::new("Outside note", "", "", "").unwrap(),
        vec![OrthographicViewKind::Front],
        DrawingAnnotations::new(
            Vec::new(),
            vec![DrawingNote::new(DrawingNoteId(1), [1.0, 1.0], "Note").unwrap()],
        ),
    )
    .unwrap();
    let before = stamp(&document);
    assert_eq!(
        project_orthographic_drawing(&document.current(), &exact, &outside),
        Err(DrawingError::LayoutOverflow)
    );
    assert!(matches!(
        prepare_create_drawing_sheet(&document, &exact, outside),
        Err(DrawingAuthoringError::Drawing(DrawingError::LayoutOverflow))
    ));
    assert_eq!(stamp(&document), before);

    let notes = (1..=257)
        .map(|id| DrawingNote::new(DrawingNoteId(id), [30.0, 60.0], "Note").unwrap())
        .collect();
    assert_eq!(
        DrawingSheet::with_contract_views_and_annotations(
            SHEET,
            "Excessive notes",
            DrawingSource::Definition(DEFINITION),
            DrawingPageTemplate::default(),
            DrawingTitleBlock::new("Excessive notes", "", "", "").unwrap(),
            vec![OrthographicViewKind::Front],
            DrawingAnnotations::new(Vec::new(), notes),
        ),
        Err(DrawingError::InvalidAnnotation)
    );
    assert_eq!(stamp(&document), before);
}

#[test]
fn invalid_lost_and_excessive_linear_dimensions_fail_without_mutation() {
    let document = seeded_document();
    let exact = registry(
        &document.current(),
        "dimension-errors",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]],
    );
    assert_eq!(
        DrawingLinearDimension::new(
            DrawingDimensionId(1),
            OrthographicViewKind::Front,
            "sheet-10/view-front/edge",
            0.0,
        ),
        Err(DrawingError::InvalidDimension)
    );
    for tolerance in [
        DrawingDimensionTolerance::symmetric(0.0),
        DrawingDimensionTolerance::symmetric(f64::NAN),
        DrawingDimensionTolerance::symmetric(1.0e12 + 1.0),
        DrawingDimensionTolerance::bilateral(0.0, 0.0),
        DrawingDimensionTolerance::bilateral(0.1, -0.1),
    ] {
        assert_eq!(tolerance, Err(DrawingError::InvalidDimension));
    }
    let lost = DrawingLinearDimension::new(
        DrawingDimensionId(1),
        OrthographicViewKind::Front,
        "sheet-10/view-front/missing-edge",
        8.0,
    )
    .unwrap();
    let lost_sheet = DrawingSheet::with_contract_views_and_dimensions(
        SHEET,
        "Lost dimension",
        DrawingSource::Definition(DEFINITION),
        DrawingPageTemplate::default(),
        DrawingTitleBlock::new("Lost dimension", "", "", "").unwrap(),
        vec![OrthographicViewKind::Front],
        vec![lost],
    )
    .unwrap();
    let before = stamp(&document);
    assert_eq!(
        project_orthographic_drawing(&document.current(), &exact, &lost_sheet),
        Err(DrawingError::DimensionSourceLost)
    );
    assert!(matches!(
        prepare_create_drawing_sheet(&document, &exact, lost_sheet),
        Err(DrawingAuthoringError::Drawing(
            DrawingError::DimensionSourceLost
        ))
    ));
    assert_eq!(stamp(&document), before);

    let dimensions = (1..=257)
        .map(|id| {
            DrawingLinearDimension::new(
                DrawingDimensionId(id),
                OrthographicViewKind::Front,
                "sheet-10/view-front/missing-edge",
                8.0,
            )
            .unwrap()
        })
        .collect();
    assert_eq!(
        DrawingSheet::with_contract_views_and_dimensions(
            SHEET,
            "Excessive dimensions",
            DrawingSource::Definition(DEFINITION),
            DrawingPageTemplate::default(),
            DrawingTitleBlock::new("Excessive dimensions", "", "", "").unwrap(),
            vec![OrthographicViewKind::Front],
            dimensions,
        ),
        Err(DrawingError::InvalidDimension)
    );
    assert_eq!(stamp(&document), before);
}

/// Review 2026-10-17 MF-7: a line drawn shorter than its edge cannot carry
/// the edge's length. On the isometric view every edge of the 20 × 10 × 30 box
/// is foreshortened (the 30 mm edge is drawn 24.495 mm long) and every length
/// or angle dimension is refused by name; an auxiliary view the vertical edges
/// lie parallel to still dimensions them at their true 30 mm.
#[test]
fn dimensions_on_foreshortened_edges_are_refused_by_name() {
    let document = seeded_document();
    let exact = registry(
        &document.current(),
        "foreshortened-dimensions",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]],
    );
    let auxiliary = OrthographicViewKind::auxiliary([1.0, 1.0, 0.0], [0.0, 0.0, 1.0]).unwrap();
    let views = vec![OrthographicViewKind::Isometric, auxiliary];
    let sheet_with = |annotations| {
        DrawingSheet::with_contract_views_and_annotations(
            SHEET,
            "Foreshortened",
            DrawingSource::Definition(DEFINITION),
            DrawingPageTemplate::default(),
            DrawingTitleBlock::new("Foreshortened", "", "", "").unwrap(),
            views.clone(),
            annotations,
        )
        .unwrap()
    };
    let plain = project_orthographic_drawing(
        &document.current(),
        &exact,
        &sheet_with(DrawingAnnotations::new(vec![], vec![])),
    )
    .unwrap();
    let line_of_length = |view: usize, length: f64| {
        plain.views[view]
            .visible_lines
            .iter()
            .find(|line| {
                let delta = [
                    line.end_mm[0] - line.start_mm[0],
                    line.end_mm[1] - line.start_mm[1],
                ];
                (ketchup_geometry::linalg::dot2(delta, delta).sqrt() - length).abs() <= 1.0e-6
            })
            .unwrap_or_else(|| panic!("no {length} mm line in view {view}"))
            .stable_line_id
            .clone()
    };
    let linear = |view: OrthographicViewKind, line: String| {
        DrawingAnnotations::new(
            vec![DrawingLinearDimension::new(DrawingDimensionId(1), view, line, 8.0).unwrap()],
            vec![],
        )
    };
    let isometric_vertical = line_of_length(0, 30.0 * (2.0_f64 / 3.0).sqrt());
    let isometric_width = line_of_length(0, 20.0 * (2.0_f64 / 3.0).sqrt());
    let auxiliary_vertical = line_of_length(1, 30.0);
    let auxiliary_width = line_of_length(1, 20.0 / 2.0_f64.sqrt());

    for (view, line) in [
        (OrthographicViewKind::Isometric, isometric_vertical.clone()),
        (OrthographicViewKind::Isometric, isometric_width.clone()),
        (auxiliary, auxiliary_width),
    ] {
        assert_eq!(
            project_orthographic_drawing(
                &document.current(),
                &exact,
                &sheet_with(linear(view, line))
            ),
            Err(DrawingError::DimensionForeshortened)
        );
    }
    let right_angle = DrawingAnnotations::with_typed_dimensions(
        vec![],
        vec![
            DrawingAngularDimension::new(
                DrawingDimensionId(2),
                OrthographicViewKind::Isometric,
                [isometric_vertical, isometric_width],
                12.0,
                DrawingDimensionTolerance::None,
            )
            .unwrap(),
        ],
        vec![],
        vec![],
    );
    assert_eq!(
        project_orthographic_drawing(&document.current(), &exact, &sheet_with(right_angle)),
        Err(DrawingError::DimensionForeshortened)
    );

    let true_length = project_orthographic_drawing(
        &document.current(),
        &exact,
        &sheet_with(linear(auxiliary, auxiliary_vertical)),
    )
    .unwrap();
    assert!((true_length.layout.linear_dimensions[0].value_mm - 30.0).abs() <= 1.0e-9);
}

/// Review 2026-10-18 MF-10: a detail circle 12 mm across near the start of the
/// box's 20 mm edge shows 8.2 mm of it, and a length dimension there read 8.2 mm.
/// It is refused by name; the same edge inside a detail that holds all of it
/// still reads 20 mm.
#[test]
fn a_length_dimension_on_an_edge_cut_by_its_detail_circle_is_refused_by_name() {
    let document = seeded_document();
    let exact = registry(
        &document.current(),
        "clipped-detail-dimension",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]],
    );
    let sheet_with = |views: Vec<OrthographicViewKind>, annotations| {
        DrawingSheet::with_contract_views_and_annotations(
            SHEET,
            "Detail",
            DrawingSource::Definition(DEFINITION),
            DrawingPageTemplate::default(),
            DrawingTitleBlock::new("Detail", "", "", "").unwrap(),
            views,
            annotations,
        )
        .unwrap()
    };
    let front = project_orthographic_drawing(
        &document.current(),
        &exact,
        &sheet_with(
            vec![OrthographicViewKind::Front],
            DrawingAnnotations::new(vec![], vec![]),
        ),
    )
    .unwrap();
    let edge = front.views[0]
        .visible_lines
        .iter()
        .find(|line| {
            let delta = [
                line.end_mm[0] - line.start_mm[0],
                line.end_mm[1] - line.start_mm[1],
            ];
            (ketchup_geometry::linalg::dot2(delta, delta).sqrt() - 20.0).abs() <= 1.0e-6
        })
        .expect("the front view draws the 20 mm edge")
        .clone();
    // Near the edge's start, so the detail also holds a piece of the edge
    // that meets it there.
    let near_start = [edge.start_mm[0] + 3.0, edge.start_mm[1] + 3.0];
    let detail = |radius_mm| {
        OrthographicViewKind::detail(
            [0.0, -1.0, 0.0],
            [0.0, 0.0, 1.0],
            near_start,
            radius_mm,
            DrawingScale::new(2, 1).unwrap(),
        )
        .unwrap()
    };
    let dimension_on = |view: OrthographicViewKind| {
        project_orthographic_drawing(
            &document.current(),
            &exact,
            &sheet_with(
                vec![OrthographicViewKind::Front, view],
                DrawingAnnotations::new(
                    vec![
                        DrawingLinearDimension::new(
                            DrawingDimensionId(1),
                            view,
                            edge.stable_line_id.replacen(
                                "/view-front/",
                                &format!("/view-{}/", view.stable_name()),
                                1,
                            ),
                            8.0,
                        )
                        .unwrap(),
                    ],
                    vec![],
                ),
            ),
        )
    };
    assert_eq!(
        dimension_on(detail(6.0)),
        Err(DrawingError::DimensionClipped)
    );
    let whole = dimension_on(detail(40.0)).unwrap();
    assert!((whole.layout.linear_dimensions[0].value_mm - 20.0).abs() <= 1.0e-9);
}

#[test]
fn malformed_geometry_is_rejected_without_mutation() {
    let document = seeded_document();
    let snapshot = document.current();
    let mut malformed = (*exact_package(
        &snapshot,
        "malformed",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]],
    ))
    .clone();
    match &mut malformed {
        ExactBodyPackage::Graph(package) => {
            let mut triangles = package.triangles.to_vec();
            triangles[0].vertex_indices[0] = u32::MAX;
            package.triangles = triangles.into();
        }
        _ => unreachable!(),
    }
    let before = stamp(&document);
    let registry = ExactResultRegistry::accept(&snapshot, [Arc::new(malformed)]).unwrap();
    assert_eq!(
        project_orthographic_drawing(&snapshot, &registry, &sheet("Malformed")),
        Err(DrawingError::InvalidGeometry)
    );
    assert_eq!(stamp(&document), before);
}

#[test]
fn excessive_occlusion_work_is_rejected_without_mutation() {
    let mut document = seeded_document();
    let mut commands = Vec::new();
    let mut occurrence_ids = Vec::new();
    for offset in 0..170_u64 {
        let id = OccurrenceId(1_000 + offset);
        occurrence_ids.push(id);
        commands.push(CanonicalCommand::CreateOccurrence {
            id,
            definition_id: DEFINITION,
            name: format!("Bounded {offset}"),
            transform: Transform::from_translation(offset as f64 * 30.0, 0.0, 0.0).unwrap(),
            parent: None,
            tags: Default::default(),
            visible: true,
        });
        commands.push(CanonicalCommand::SetOccurrenceGrounded { id, grounded: true });
    }
    document.apply_batch(&CommandBatch::new(commands)).unwrap();
    let exact = registry(
        &document.current(),
        "bounded",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]],
    );
    let bounded_sheet = DrawingSheet::new(
        SHEET,
        "Bounded",
        DrawingSource::RigidAssembly { occurrence_ids },
    )
    .unwrap();
    let before = stamp(&document);
    assert_eq!(
        project_orthographic_drawing(&document.current(), &exact, &bounded_sheet),
        Err(DrawingError::ResourceLimit)
    );
    assert_eq!(stamp(&document), before);
}

#[test]
fn model_edit_recomputes_associative_output_with_stable_source_identity() {
    let mut document = seeded_document();
    let initial_registry = registry(
        &document.current(),
        "initial",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]],
    );
    let seven_view_sheet = DrawingSheet::with_contract_and_views(
        SHEET,
        "Seven-view associative sheet",
        DrawingSource::Definition(DEFINITION),
        DrawingPageTemplate::default(),
        DrawingTitleBlock::new("Seven-view associative sheet", "", "", "").unwrap(),
        vec![
            OrthographicViewKind::Front,
            OrthographicViewKind::Top,
            OrthographicViewKind::Right,
            OrthographicViewKind::Isometric,
            OrthographicViewKind::auxiliary([2.0, -3.0, 4.0], [0.0, 0.0, 1.0]).unwrap(),
            OrthographicViewKind::section([0.0, -1.0, 0.0], [0.0, 0.0, 1.0], -5.0).unwrap(),
            OrthographicViewKind::detail(
                [0.0, -1.0, 0.0],
                [0.0, 0.0, 1.0],
                [0.0, 0.0],
                8.0,
                DrawingScale::new(2, 1).unwrap(),
            )
            .unwrap(),
        ],
    )
    .unwrap();
    let (proposal, initial) =
        prepare_create_drawing_sheet(&document, &initial_registry, seven_view_sheet).unwrap();
    document.commit_proposal(&proposal).unwrap();
    assert_eq!(initial.views.len(), 7);

    let edit = document
        .prepare_proposal(CommandBatch::new(vec![
            CanonicalCommand::SetFeatureDimension {
                id: EXTRUSION,
                dimension: Dimension::from_decimal("60").unwrap(),
            },
        ]))
        .unwrap();
    document.commit_proposal(&edit).unwrap();
    assert!(!initial.is_current(&document.current()));
    assert_eq!(
        project_orthographic_drawing(
            &document.current(),
            &initial_registry,
            document.current().drawing_sheet(SHEET).unwrap(),
        ),
        Err(DrawingError::SourceStale)
    );

    let current_registry = registry(
        &document.current(),
        "edited",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 60.0]],
    );
    let recomputed = project_orthographic_drawing(
        &document.current(),
        &current_registry,
        document.current().drawing_sheet(SHEET).unwrap(),
    )
    .unwrap();
    assert_eq!(
        recomputed.stable_source_identity,
        initial.stable_source_identity
    );
    assert_ne!(recomputed.result_digest, initial.result_digest);
    assert_ne!(recomputed.views, initial.views);
}

#[test]
fn model_edit_recompute_is_deterministic_across_undo_redo_and_save_open() {
    let mut document = seeded_document();
    let initial_registry = registry(
        &document.current(),
        "initial",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]],
    );
    let (create, initial) =
        prepare_create_drawing_sheet(&document, &initial_registry, sheet("A3")).unwrap();
    document.commit_proposal(&create).unwrap();

    let initial_view_ids = initial
        .views
        .iter()
        .map(|view| view.stable_view_id.clone())
        .collect::<Vec<_>>();
    let initial_line_ids = initial
        .views
        .iter()
        .map(|view| {
            view.visible_lines
                .iter()
                .map(|line| line.stable_line_id.clone())
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    assert_eq!(
        initial_view_ids,
        vec![
            "sheet-10/view-front",
            "sheet-10/view-top",
            "sheet-10/view-right",
        ]
    );
    assert_eq!(
        initial
            .views
            .iter()
            .map(|view| view.bounds_mm)
            .collect::<Vec<_>>(),
        vec![
            [[0.0, 0.0], [20.0, 30.0]],
            [[0.0, 0.0], [20.0, 10.0]],
            [[0.0, 0.0], [10.0, 30.0]],
        ]
    );

    let edit = document
        .prepare_proposal(CommandBatch::new(vec![
            CanonicalCommand::SetFeatureDimension {
                id: EXTRUSION,
                dimension: Dimension::from_decimal("60").unwrap(),
            },
        ]))
        .unwrap();
    document.commit_proposal(&edit).unwrap();
    let edited_registry = registry(
        &document.current(),
        "edited",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 60.0]],
    );
    let edited = project_orthographic_drawing(
        &document.current(),
        &edited_registry,
        document.current().drawing_sheet(SHEET).unwrap(),
    )
    .unwrap();
    assert_eq!(
        project_orthographic_drawing(
            &document.current(),
            &edited_registry,
            document.current().drawing_sheet(SHEET).unwrap(),
        )
        .unwrap(),
        edited
    );
    assert_eq!(
        edited
            .views
            .iter()
            .map(|view| view.stable_view_id.clone())
            .collect::<Vec<_>>(),
        initial_view_ids
    );
    assert_eq!(
        edited
            .views
            .iter()
            .map(|view| {
                view.visible_lines
                    .iter()
                    .map(|line| line.stable_line_id.clone())
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>(),
        initial_line_ids
    );
    assert_eq!(
        edited
            .views
            .iter()
            .map(|view| view.bounds_mm)
            .collect::<Vec<_>>(),
        vec![
            [[0.0, 0.0], [20.0, 60.0]],
            [[0.0, 0.0], [20.0, 10.0]],
            [[0.0, 0.0], [10.0, 60.0]],
        ]
    );

    document.undo().unwrap();
    let undo_registry = registry(
        &document.current(),
        "initial",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]],
    );
    assert_eq!(
        project_orthographic_drawing(
            &document.current(),
            &undo_registry,
            document.current().drawing_sheet(SHEET).unwrap(),
        )
        .unwrap(),
        initial
    );

    document.redo().unwrap();
    let redo_registry = registry(
        &document.current(),
        "edited",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 60.0]],
    );
    assert_eq!(
        project_orthographic_drawing(
            &document.current(),
            &redo_registry,
            document.current().drawing_sheet(SHEET).unwrap(),
        )
        .unwrap(),
        edited
    );

    let saved = persistence::save(&document.current());
    let reopened = persistence::load(&saved)
        .unwrap()
        .into_editable()
        .ok()
        .unwrap();
    let reopened_registry = registry(
        &reopened.current(),
        "edited",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 60.0]],
    );
    assert_eq!(
        project_orthographic_drawing(
            &reopened.current(),
            &reopened_registry,
            reopened.current().drawing_sheet(SHEET).unwrap(),
        )
        .unwrap(),
        edited
    );
}

#[test]
fn stale_failed_ambiguous_lost_and_stale_confirmation_leave_state_unchanged() {
    let mut document = seeded_document();
    let initial_registry = registry(
        &document.current(),
        "initial",
        [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]],
    );
    let (create, accepted_output) =
        prepare_create_drawing_sheet(&document, &initial_registry, sheet("A3")).unwrap();
    document.commit_proposal(&create).unwrap();
    let post_create_registry =
        ExactResultRegistry::carried_forward(&document.current(), &initial_registry);

    let stale_edit = prepare_edit_drawing_sheet(&document, &post_create_registry, sheet("A4"))
        .unwrap()
        .0;
    let unrelated = document
        .prepare_proposal(CommandBatch::new(vec![
            CanonicalCommand::RenameDefinition {
                id: DEFINITION,
                name: "Renamed".into(),
            },
        ]))
        .unwrap();
    document.commit_proposal(&unrelated).unwrap();
    let before_stale_confirm = stamp(&document);
    assert!(matches!(
        document.commit_proposal(&stale_edit),
        Err(ProposalCommitError::Stale(_))
    ));
    assert_eq!(stamp(&document), before_stale_confirm);

    let current = document.current();
    let current_package =
        exact_package(&current, "current-a", [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]]);
    let current_registry =
        ExactResultRegistry::accept(&current, [Arc::clone(&current_package)]).unwrap();
    let accepted_current_output = project_orthographic_drawing(
        &current,
        &current_registry,
        current.drawing_sheet(SHEET).unwrap(),
    )
    .unwrap();
    let second_package =
        exact_package(&current, "current-b", [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]]);
    let conflicting =
        ExactResultRegistry::accept(&current, [current_package, second_package]).unwrap();
    let before_failures = stamp(&document);
    assert_eq!(
        project_orthographic_drawing(
            &current,
            &ExactResultRegistry::default(),
            current.drawing_sheet(SHEET).unwrap(),
        ),
        Err(DrawingError::SourceFailed)
    );
    assert_eq!(
        project_orthographic_drawing(
            &current,
            &conflicting,
            current.drawing_sheet(SHEET).unwrap(),
        ),
        Err(DrawingError::SourceStale)
    );

    let mut multibody = seeded_document();
    let create_body = multibody
        .plan_body_command(CanonicalCommand::CreateBody {
            definition_id: DEFINITION,
            id: BodyId(2),
            name: "Second body".into(),
            visible: true,
        })
        .unwrap();
    multibody.commit_proposal(&create_body).unwrap();
    let activate_body = multibody
        .plan_body_command(CanonicalCommand::SetActiveBody {
            definition_id: DEFINITION,
            id: BodyId(2),
        })
        .unwrap();
    multibody.commit_proposal(&activate_body).unwrap();
    let second_body_feature = multibody
        .prepare_proposal(CommandBatch::new(vec![
            CanonicalCommand::CreateFeature {
                id: FeatureId(4),
                definition_id: DEFINITION,
                name: "Second profile".into(),
                kind: FeatureKind::polygon(&[[0.0, 0.0], [5.0, 0.0], [5.0, 5.0], [0.0, 5.0]]),
            },
            CanonicalCommand::CreateFeature {
                id: FeatureId(5),
                definition_id: DEFINITION,
                name: "Second extrusion".into(),
                kind: FeatureKind::extrusion(FeatureId(4), Dimension::from_decimal("10").unwrap()),
            },
        ]))
        .unwrap();
    multibody.commit_proposal(&second_body_feature).unwrap();
    let multibody_snapshot = multibody.current();
    let multibody_registry = ExactResultRegistry::accept(
        &multibody_snapshot,
        [
            exact_package_for(
                &multibody_snapshot,
                EXTRUSION,
                "body-a",
                [[0.0, 0.0, 0.0], [20.0, 10.0, 30.0]],
            ),
            exact_package_for(
                &multibody_snapshot,
                FeatureId(5),
                "body-b",
                [[0.0, 0.0, 0.0], [5.0, 5.0, 10.0]],
            ),
        ],
    )
    .unwrap();
    let before_ambiguous = stamp(&multibody);
    assert_eq!(
        project_orthographic_drawing(
            &multibody_snapshot,
            &multibody_registry,
            &sheet("Ambiguous multi-body source"),
        ),
        Err(DrawingError::SourceAmbiguous)
    );
    assert_eq!(stamp(&multibody), before_ambiguous);

    let lost = DrawingSheet::new(
        DrawingSheetId(99),
        "Lost",
        DrawingSource::Definition(DefinitionId(999)),
    )
    .unwrap();
    assert_eq!(
        project_orthographic_drawing(&current, &conflicting, &lost),
        Err(DrawingError::SourceLost)
    );
    assert_eq!(stamp(&document), before_failures);
    assert_eq!(
        project_orthographic_drawing(
            &current,
            &current_registry,
            current.drawing_sheet(SHEET).unwrap(),
        )
        .unwrap(),
        accepted_current_output
    );
    assert_eq!(
        project_orthographic_drawing(
            &document.current(),
            &initial_registry,
            document.current().drawing_sheet(SHEET).unwrap(),
        ),
        Err(DrawingError::SourceStale)
    );
    assert!(!accepted_output.is_current(&document.current()));
}

/// The `\U+XXXX` escapes of an R12 string as the characters they stand for.
fn decode_dxf_unicode(value: &str) -> String {
    let mut units = Vec::new();
    let mut rest = value;
    while let Some(character) = rest.chars().next() {
        if let Some(hex) = rest.strip_prefix("\\U+").and_then(|tail| tail.get(..4)) {
            units.push(u16::from_str_radix(hex, 16).unwrap());
            rest = &rest[7..];
        } else {
            let mut buffer = [0; 2];
            units.extend_from_slice(character.encode_utf16(&mut buffer));
            rest = &rest[character.len_utf8()..];
        }
    }
    String::from_utf16(&units).unwrap()
}

/// Review 2026-10-17 F-3: the drawing DXF put the KETCHUP extended data of a
/// line and a text before their coordinates, where a strict reader takes the
/// coordinates for extended data, and announced AC1027 without the handles,
/// BLOCK_RECORD table and OBJECTS section that version needs. Read pair by pair
/// as the DXF reference demands, it is an ASCII R12 file without handles or
/// subclass markers, and every entity ends with its extended data.
#[test]
fn the_drawing_dxf_is_r12_and_every_entity_ends_with_its_extended_data() {
    let (document, drawing) = annotated_sheet();
    let export = export_drawing(&document.current(), &drawing).unwrap();
    assert!(
        export.dxf().is_ascii(),
        "an R12 file without a code page is ASCII"
    );
    let text = std::str::from_utf8(export.dxf()).unwrap();
    let lines = text.lines().collect::<Vec<_>>();
    assert_eq!(lines.len() % 2, 0, "the file is whole pairs");
    let pairs = lines
        .chunks(2)
        .map(|pair| (pair[0].trim().parse::<u16>().unwrap(), pair[1]))
        .collect::<Vec<_>>();
    let after = |pair: (u16, &str)| {
        let index = pairs
            .iter()
            .position(|candidate| *candidate == pair)
            .unwrap();
        pairs[index + 1]
    };
    assert_eq!(after((9, "$ACADVER")), (1, "AC1009"));
    let sections = pairs
        .windows(2)
        .filter(|window| window[0] == (0, "SECTION"))
        .map(|window| window[1])
        .collect::<Vec<_>>();
    assert_eq!(
        sections,
        [(2, "HEADER"), (2, "TABLES"), (2, "ENTITIES")],
        "R12 has no CLASSES, BLOCK_RECORD or OBJECTS"
    );
    assert!(
        pairs
            .iter()
            .all(|(code, _)| !matches!(code, 5 | 74 | 100 | 102 | 105 | 330 | 360)),
        "no handles, owners, subclass markers or R13 linetype flags"
    );

    let start = pairs
        .iter()
        .position(|pair| *pair == (2, "ENTITIES"))
        .unwrap()
        + 1;
    let end = start
        + pairs[start..]
            .iter()
            .position(|pair| *pair == (0, "ENDSEC"))
            .unwrap();
    let mut entities = Vec::<(&str, Vec<(u16, &str)>)>::new();
    for &(code, value) in &pairs[start..end] {
        if code == 0 {
            entities.push((value, Vec::new()));
        } else {
            entities.last_mut().unwrap().1.push((code, value));
        }
    }
    for kind in ["LINE", "TEXT"] {
        assert!(entities.iter().any(|(entity, _)| *entity == kind), "{kind}");
    }
    for (kind, groups) in &entities {
        let xdata = groups
            .iter()
            .position(|(code, _)| *code == 1001)
            .unwrap_or_else(|| panic!("{kind} has its KETCHUP id"));
        let (data, extended) = groups.split_at(xdata);
        assert_eq!(extended.len(), 2, "{kind}: {extended:?}");
        assert_eq!(extended[0], (1001, "KETCHUP"));
        assert_eq!(extended[1].0, 1000);
        let codes = data.iter().map(|(code, _)| *code).collect::<Vec<_>>();
        let required: &[u16] = match *kind {
            "LINE" => &[8, 10, 20, 30, 11, 21, 31],
            "TEXT" => &[8, 10, 20, 30, 40, 1],
            "ARC" => &[8, 10, 20, 30, 40, 50, 51],
            "CIRCLE" => &[8, 10, 20, 30, 40],
            other => panic!("unexpected entity {other}"),
        };
        assert!(
            required.iter().all(|code| codes.contains(code)),
            "{kind} keeps {required:?} before its extended data: {groups:?}"
        );
    }
    let notes = entities
        .iter()
        .filter(|(kind, _)| *kind == "TEXT")
        .flat_map(|(_, groups)| groups.iter().filter(|(code, _)| *code == 1))
        .map(|(_, value)| decode_dxf_unicode(value))
        .collect::<Vec<_>>();
    for expected in [
        "Priemer ⌀10 mm; hĺbka 5 mm; tolerancia ±0.2 mm",
        "Výkres súčiastky",
        "30 ±0.2 mm",
    ] {
        assert!(
            notes.iter().any(|note| note == expected),
            "{expected}: {notes:?}"
        );
    }
}
