use crate::btlx_blank::{
    HOUSE_CUTTER_MARGIN_MM, assert_btlx_machining_lies_in_its_blank,
    assert_btlx_machining_lies_in_its_blank_within, btlx_machining_overshoots,
};
use ketchup_geometry::prismatic::Aabb;
use ketchup_geometry::tapping::TappedHoleMismatch;
use ketchup_manufacturing::fabrication::{
    BTLX_2_3_1_SCHEMA_SHA256, BTLX_2_3_1_SCHEMA_URL, BTLX_2_3_1_VERSION, BtlxExportOptions,
    BtlxProfileProcessingRequest, Carriage, ExportBlock, FABRICATION_ROLE_DIMENSION_V1,
    GENERAL_BOM_EXPORT_V3, GeneralBomItemKind, GeneralFabricationError,
    GeneralFabricationProjection, GeneralMachiningFrame, GeneralMachiningGeometry,
    GeneralManufacturingKind, MANUFACTURED_ITEM_ROLE_V1, MATERIAL_DIMENSION_V1,
    PURCHASED_ITEM_ROLE_V1, ProjectionStatus, SITE_BUILT_ITEM_ROLE_V1, ShopElement, ShopFormat,
    TIMBER_MATERIAL_V1, TIMBER_MEMBER_ROLE_V1, carriage, project_general_fabrication, shown_parts,
};
use ketchup_model::document::{
    BooleanOperation, CanonicalCommand, ClassificationCategoryId, ClassificationDimensionId,
    ClassificationError, CommandBatch, DefinitionId, Dimension, DocumentStore, FeatureId,
    FeatureKind, GroupId, HoleThread, InstancePath, MESH_BODY_SCHEMA_V1, MeshAuthority,
    MeshBodySpec, NodeId, OccurrenceId, ProfileSegment, ScaledPlacement, Snapshot, Transform,
};
use ketchup_model::exact_brep_graph::ExactBRepGraph;
use ketchup_model::exact_product::{
    ExactBRepGraphPackage, ExactBRepGraphWorkerEvidence, ExactBodyPackage, ExactFaceRole,
    ExactResultRegistry,
};
use ketchup_model::exact_validation::{
    BuiltinGeneralBodyValidator, GeneralBodyParticipant, GeneralBodySource,
    GeneralBodyValidationError, GeneralClearanceCase, general_body_input_bytes,
    general_body_validation_policy,
};
use ketchup_model::graph::{DerivedIdentity, PortSpec, RuleOutput, SlotPath, SlotSegment};
use ketchup_model::import::{StepImportMesh, StepMeshTriangle};
use ketchup_model::persistence;
use ketchup_model::space::{
    CanonicalClearanceVolume, CanonicalSpace, ClearanceOwner, ClearanceSeverity,
    ClearanceValidationError, ClearanceVolumeId, SpaceId, validate_clearance_occupancy,
};
use ketchup_model::testing::box_package;
use ketchup_model::tolerance::TolerancePolicy;
use ketchup_model::validation::{
    EvidenceClass, EvidenceCounts, HostNeutralValidator, VALIDATOR_ROLE_DIMENSION_V1,
    ValidationExecution, ValidationInvocation, ValidationState, ValidatorRoleError,
    ValidatorRoleIndex,
};
use std::sync::Arc;

const EXACT_DEFINITION: DefinitionId = DefinitionId(10);
const EXACT_PROFILE: FeatureId = FeatureId(11);
const EXACT_BODY: FeatureId = FeatureId(12);
const EXACT_LEFT: OccurrenceId = OccurrenceId(13);
const EXACT_RIGHT: OccurrenceId = OccurrenceId(14);
const EXACT_THIRD: OccurrenceId = OccurrenceId(15);
const NESTED_GROUP: GroupId = GroupId(30);
const MESH_DEFINITION: DefinitionId = DefinitionId(20);
const MESH_BODY: FeatureId = FeatureId(21);
const MESH_CLEAR: OccurrenceId = OccurrenceId(22);
const MESH_COLLIDING: OccurrenceId = OccurrenceId(23);
pub(crate) const GRAPH_DEFINITION: DefinitionId = DefinitionId(40);
pub(crate) const GRAPH_BASE_PROFILE: FeatureId = FeatureId(41);
pub(crate) const GRAPH_BASE_BODY: FeatureId = FeatureId(42);
const GRAPH_TOOL_PROFILE: FeatureId = FeatureId(43);
const GRAPH_TOOL_BODY: FeatureId = FeatureId(44);
pub(crate) const GRAPH_BOOLEAN: FeatureId = FeatureId(45);
pub(crate) const GRAPH_LEFT: OccurrenceId = OccurrenceId(46);
pub(crate) const GRAPH_RIGHT: OccurrenceId = OccurrenceId(47);
const SPACE_LEFT: SpaceId = SpaceId(30);
const SPACE_RIGHT: SpaceId = SpaceId(31);
const CLEARANCE: ClearanceVolumeId = ClearanceVolumeId(32);
const SPACE_RULE: NodeId = NodeId(33);
const ROLE_DIMENSION: ClassificationDimensionId = ClassificationDimensionId(900);
const ROLE_CATEGORY_SUBJECT: ClassificationCategoryId = ClassificationCategoryId(901);
const ROLE_CATEGORY_SUPPORT: ClassificationCategoryId = ClassificationCategoryId(902);
pub(crate) const FABRICATION_ROLE_DIMENSION: ClassificationDimensionId =
    ClassificationDimensionId(920);
const TIMBER_MEMBER_CATEGORY: ClassificationCategoryId = ClassificationCategoryId(921);
pub(crate) const MANUFACTURED_ITEM_CATEGORY: ClassificationCategoryId =
    ClassificationCategoryId(922);
const PURCHASED_ITEM_CATEGORY: ClassificationCategoryId = ClassificationCategoryId(923);
const MATERIAL_DIMENSION: ClassificationDimensionId = ClassificationDimensionId(940);
const STEEL_MATERIAL_CATEGORY: ClassificationCategoryId = ClassificationCategoryId(941);
const BEARING_MATERIAL_CATEGORY: ClassificationCategoryId = ClassificationCategoryId(942);
const C24_MATERIAL_CATEGORY: ClassificationCategoryId = ClassificationCategoryId(943);
/// A material name with characters that SVG text must escape.
const BEARING_6202_2RS: &str = "bearing 6202 <2RS> & seal";

#[test]
fn format_99_validator_roles_load_under_their_function_names() {
    let categories = [
        (901, "furniture.shelf.xy", "physics.beam.xy"),
        (902, "furniture.case.z", "physics.freestanding.z"),
        (
            903,
            "manufacturing.hinge-cup.z:door",
            "manufacturing.cup-bore.z:door",
        ),
        (904, "spatial.furniture:kitchen", "spatial.occupant:kitchen"),
        (905, "structure.support", "structure.support"),
        // The new name is already taken, so this category keeps its old name.
        (906, "furniture.shelf.yz", "furniture.shelf.yz"),
        (907, "physics.beam.yz", "physics.beam.yz"),
        (908, "furniture.shelves", "furniture.shelves"),
    ];
    let mut document = exact_only_document();
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::UpsertClassificationDimension {
                id: ROLE_DIMENSION,
                name: VALIDATOR_ROLE_DIMENSION_V1.to_owned(),
                categories: categories
                    .iter()
                    .map(|(id, old, _)| (ClassificationCategoryId(*id), (*old).to_owned()))
                    .collect(),
            },
            CanonicalCommand::SetOccurrenceClassification {
                occurrence_id: EXACT_LEFT,
                dimension_id: ROLE_DIMENSION,
                category_id: Some(ClassificationCategoryId(901)),
            },
            CanonicalCommand::SetOccurrenceClassification {
                occurrence_id: EXACT_RIGHT,
                dimension_id: ROLE_DIMENSION,
                category_id: Some(ClassificationCategoryId(903)),
            },
        ]))
        .unwrap();
    let written = document.current();
    let names = |snapshot: &Snapshot| {
        snapshot
            .classification_dimensions()
            .find(|dimension| dimension.id() == ROLE_DIMENSION)
            .unwrap()
            .categories()
            .map(|category| (category.id().0, category.name().to_owned()))
            .collect::<Vec<_>>()
    };

    // Format 102 stores what a format-99 writer did except that an occurrence's `tag`
    // became the set `tags`, which the loader reads either way; the format number sits
    // outside the checksummed payload.
    let mut bytes = persistence::save(&written);
    assert!(bytes.starts_with(b"KETCHUPDOC"));
    assert_eq!(
        bytes[10..12],
        persistence::OLDEST_WRITTEN_SCHEMA.to_le_bytes()
    );
    let mut as_101 = bytes.clone();
    as_101[10..12].copy_from_slice(&101_u16.to_le_bytes());
    bytes[10..12].copy_from_slice(&99_u16.to_le_bytes());

    let loaded = persistence::load(&bytes).unwrap();
    assert_eq!(loaded.source_schema(), 99);
    let migrated = loaded.snapshot();
    assert_eq!(
        names(&migrated),
        categories
            .iter()
            .map(|(id, _, new)| (*id, (*new).to_owned()))
            .collect::<Vec<_>>()
    );
    let roles = ValidatorRoleIndex::from_snapshot(&migrated).unwrap();
    assert_eq!(roles.role(EXACT_LEFT).unwrap().as_str(), "physics.beam.xy");
    assert_eq!(
        roles.role(EXACT_RIGHT).unwrap().as_str(),
        "manufacturing.cup-bore.z:door"
    );
    // The digest its writer computed, so releases that recorded it still verify: the
    // pre-102 form with one optional `tag`, which formats 99 to 101 share.
    let writer_digest = &loaded.audit().source_canonical_digest;
    assert_eq!(
        writer_digest,
        &persistence::load(&as_101)
            .unwrap()
            .audit()
            .source_canonical_digest
    );
    assert_ne!(writer_digest, &written.canonical_digest());
    assert_ne!(migrated.canonical_digest(), written.canonical_digest());

    // Only older formats are renamed: the current format keeps names as written.
    let current = persistence::load(&persistence::save(&written)).unwrap();
    assert_eq!(names(&current.snapshot()), names(&written));
    let resaved = persistence::load(&persistence::save(&migrated)).unwrap();
    assert_eq!(resaved.source_schema(), persistence::OLDEST_WRITTEN_SCHEMA);
    assert_eq!(names(&resaved.snapshot()), names(&migrated));
}

#[test]
fn validator_roles_are_explicit_name_invariant_and_deterministic() {
    let mut document = exact_only_document();
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::UpsertClassificationDimension {
                id: ROLE_DIMENSION,
                name: VALIDATOR_ROLE_DIMENSION_V1.to_owned(),
                categories: vec![
                    (ROLE_CATEGORY_SUBJECT, "structure.loaded-subject".to_owned()),
                    (ROLE_CATEGORY_SUPPORT, "structure.support".to_owned()),
                ],
            },
            CanonicalCommand::SetOccurrenceClassification {
                occurrence_id: EXACT_LEFT,
                dimension_id: ROLE_DIMENSION,
                category_id: Some(ROLE_CATEGORY_SUBJECT),
            },
            CanonicalCommand::SetOccurrenceClassification {
                occurrence_id: EXACT_RIGHT,
                dimension_id: ROLE_DIMENSION,
                category_id: Some(ROLE_CATEGORY_SUPPORT),
            },
        ]))
        .unwrap();

    let before = ValidatorRoleIndex::from_snapshot(&document.current()).unwrap();
    assert_eq!(before.dimension_id(), ROLE_DIMENSION);
    assert_eq!(
        before.role(EXACT_LEFT).unwrap().as_str(),
        "structure.loaded-subject"
    );
    assert_eq!(
        before.role(EXACT_RIGHT).unwrap().as_str(),
        "structure.support"
    );
    assert_eq!(before.assignments().count(), 2);
    let input_before_rename = before.input_bytes();

    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::RenameEntity {
                id: EXACT_LEFT,
                name: "support-looking shelf room passage".to_owned(),
            },
            CanonicalCommand::RenameEntity {
                id: EXACT_RIGHT,
                name: "unrelated opaque name".to_owned(),
            },
        ]))
        .unwrap();
    let after = ValidatorRoleIndex::from_snapshot(&document.current()).unwrap();
    assert_eq!(after, before);
    assert_eq!(after.input_bytes(), input_before_rename);

    let reopened = persistence::load(&persistence::save(&document.current())).unwrap();
    let reopened_index = ValidatorRoleIndex::from_snapshot(&reopened.snapshot()).unwrap();
    assert_eq!(reopened_index, after);
    assert_eq!(reopened_index.input_bytes(), input_before_rename);
}

#[test]
fn validator_role_schema_fails_closed_when_missing_ambiguous_or_invalid() {
    let missing = exact_only_document();
    assert_eq!(
        ValidatorRoleIndex::from_snapshot(&missing.current()),
        Err(ValidatorRoleError::Classification(
            ClassificationError::DimensionMissing {
                name: VALIDATOR_ROLE_DIMENSION_V1.to_owned()
            }
        ))
    );

    let mut invalid = exact_only_document();
    invalid
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::UpsertClassificationDimension {
                id: ROLE_DIMENSION,
                name: VALIDATOR_ROLE_DIMENSION_V1.to_owned(),
                categories: vec![(ROLE_CATEGORY_SUBJECT, "invalid role with spaces".to_owned())],
            },
        ]))
        .unwrap();
    assert_eq!(
        ValidatorRoleIndex::from_snapshot(&invalid.current()),
        Err(ValidatorRoleError::InvalidRole(
            "invalid role with spaces".to_owned()
        ))
    );

    let mut ambiguous = exact_only_document();
    ambiguous
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::UpsertClassificationDimension {
                id: ROLE_DIMENSION,
                name: VALIDATOR_ROLE_DIMENSION_V1.to_owned(),
                categories: vec![(ROLE_CATEGORY_SUBJECT, "structure.subject".to_owned())],
            },
            CanonicalCommand::UpsertClassificationDimension {
                id: ClassificationDimensionId(910),
                name: VALIDATOR_ROLE_DIMENSION_V1.to_owned(),
                categories: vec![(
                    ClassificationCategoryId(911),
                    "structure.support".to_owned(),
                )],
            },
        ]))
        .unwrap();
    assert_eq!(
        ValidatorRoleIndex::from_snapshot(&ambiguous.current()),
        Err(ValidatorRoleError::Classification(
            ClassificationError::DimensionAmbiguous {
                name: VALIDATOR_ROLE_DIMENSION_V1.to_owned()
            }
        ))
    );
}

#[test]
fn general_collision_and_clearance_bind_current_exact_and_mesh_occurrences() {
    let mut document = mixed_document();
    let snapshot = document.current();
    let package = exact_package(&snapshot);
    let registry = ExactResultRegistry::accept(&snapshot, [Arc::new(package)]).unwrap();
    let tolerance = TolerancePolicy::default();

    let exact_left = GeneralBodyParticipant::accept(
        &snapshot,
        &registry,
        InstancePath::root(EXACT_LEFT),
        tolerance,
    )
    .unwrap();
    let exact_right = GeneralBodyParticipant::accept(
        &snapshot,
        &registry,
        InstancePath::root(EXACT_RIGHT),
        tolerance,
    )
    .unwrap();
    let mesh_clear = GeneralBodyParticipant::accept(
        &snapshot,
        &registry,
        InstancePath::root(MESH_CLEAR),
        tolerance,
    )
    .unwrap();
    let mesh_colliding = GeneralBodyParticipant::accept(
        &snapshot,
        &registry,
        InstancePath::root(MESH_COLLIDING),
        tolerance,
    )
    .unwrap();
    assert_eq!(exact_left.evidence_class(), &EvidenceClass::Exact);
    assert!(matches!(
        mesh_clear.evidence_class(),
        EvidenceClass::Tolerant(_)
    ));

    let passing_cases = vec![
        GeneralClearanceCase::new(exact_left.clone(), exact_right.clone(), 10.0).unwrap(),
        GeneralClearanceCase::new(exact_right, mesh_clear.clone(), 10.0).unwrap(),
    ];
    let validator = BuiltinGeneralBodyValidator::new(tolerance);
    let policy = general_body_validation_policy();
    let input = general_body_input_bytes(&passing_cases);
    let invocation =
        ValidationInvocation::bind(&snapshot, validator.descriptor(), &policy, vec![], &input);
    let report = validator.invoke(ValidationExecution {
        snapshot: &snapshot,
        invocation: invocation.clone(),
        policy: &policy,
        input: &passing_cases,
    });
    assert_eq!(report.state, ValidationState::Passed);
    assert_eq!(
        report.evidence_counts,
        EvidenceCounts {
            exact: 1,
            tolerant: 1,
        }
    );
    assert_eq!(report.diagnostics[0].code, "clearance.minimum-satisfied");
    assert_eq!(report.diagnostics[1].code, "clearance.minimum-satisfied");
    assert!(
        report.diagnostics[1]
            .evidence
            .contains("right=occurrence:22")
    );

    let colliding_cases = vec![GeneralClearanceCase::new(mesh_clear, mesh_colliding, 0.0).unwrap()];
    let collision_input = general_body_input_bytes(&colliding_cases);
    let collision_invocation = ValidationInvocation::bind(
        &snapshot,
        validator.descriptor(),
        &policy,
        vec![],
        &collision_input,
    );
    let collision_report = validator.invoke(ValidationExecution {
        snapshot: &snapshot,
        invocation: collision_invocation,
        policy: &policy,
        input: &colliding_cases,
    });
    assert_eq!(collision_report.state, ValidationState::Failed);
    assert_eq!(collision_report.diagnostics[0].code, "collision.detected");
    assert_eq!(
        collision_report.evidence_counts,
        EvidenceCounts {
            exact: 0,
            tolerant: 1,
        }
    );

    let canonical_extrusion = GeneralBodyParticipant::accept(
        &snapshot,
        &ExactResultRegistry::default(),
        InstancePath::root(EXACT_LEFT),
        tolerance,
    )
    .unwrap();
    assert!(matches!(
        canonical_extrusion.source(),
        GeneralBodySource::CanonicalExtrusion {
            definition_id: EXACT_DEFINITION,
            profile_id: EXACT_PROFILE,
            extrusion_id: EXACT_BODY,
            ..
        }
    ));
    assert_eq!(canonical_extrusion.evidence_class(), &EvidenceClass::Exact);
    assert_eq!(
        canonical_extrusion.bounds(),
        Aabb::bounded_volume([0.0, 0.0, 0.0], [10.0, 10.0, 10.0]).unwrap()
    );

    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetOccurrenceTransform {
                id: EXACT_RIGHT,
                transform: Transform::from_translation(21.0, 0.0, 0.0).unwrap(),
            },
        ]))
        .unwrap();
    let current = document.current();
    let stale_report = validator.invoke(ValidationExecution {
        snapshot: &current,
        invocation,
        policy: &policy,
        input: &passing_cases,
    });
    assert_eq!(stale_report.state, ValidationState::NotEvaluated);
    assert_eq!(
        stale_report.diagnostics[0].evidence,
        "snapshot binding is stale or mismatched"
    );
    assert_eq!(
        GeneralBodyParticipant::accept(
            &current,
            &registry,
            InstancePath::root(EXACT_LEFT),
            tolerance,
        ),
        Err(GeneralBodyValidationError::StaleExactResult)
    );
}

#[test]
fn general_fabrication_regenerates_deterministically_and_exports_fail_closed() {
    let mut document = exact_only_document();
    let snapshot = document.current();
    let package = exact_package(&snapshot);
    let registry = ExactResultRegistry::accept(&snapshot, [Arc::new(package)]).unwrap();
    let tolerance = TolerancePolicy::default();
    let left = GeneralBodyParticipant::accept(
        &snapshot,
        &registry,
        InstancePath::root(EXACT_LEFT),
        tolerance,
    )
    .unwrap();
    let right = GeneralBodyParticipant::accept(
        &snapshot,
        &registry,
        InstancePath::root(EXACT_RIGHT),
        tolerance,
    )
    .unwrap();
    let cases = vec![GeneralClearanceCase::new(left, right, 10.0).unwrap()];
    let report = general_report(&snapshot, &cases, tolerance);
    assert_eq!(report.state, ValidationState::Passed);

    let projection = project_shown(&snapshot, &registry, &cases, &report, tolerance).unwrap();
    let regenerated = project_shown(&snapshot, &registry, &cases, &report, tolerance).unwrap();
    assert_eq!(projection, regenerated);
    assert_eq!(projection.bom.envelope.status, ProjectionStatus::Complete);
    assert_eq!(projection.bom.rows.len(), 1);
    assert_eq!(projection.bom.rows[0].quantity, 2);
    assert_eq!(projection.bom.rows[0].dimensions.length_mm, 10.0);
    assert_eq!(projection.drawings.drawings.len(), 1);
    assert_eq!(projection.drawings.drawings[0].views.len(), 3);
    assert_eq!(projection.drawings.drawings[0].dimensions.len(), 3);
    assert_eq!(projection.manufacturing.operations.len(), 1);
    assert_eq!(
        projection.manufacturing.operations[0].kind,
        GeneralManufacturingKind::Stock
    );
    assert!(projection.manufacturing.unresolved_sources.is_empty());
    assert!(
        String::from_utf8(projection.bom_export(&snapshot).unwrap())
            .unwrap()
            .contains("quantity=2;length_mm=10;width_mm=10;height_mm=10")
    );
    assert!(
        String::from_utf8(projection.drawing_svg(&snapshot).unwrap())
            .unwrap()
            .contains("ketchup.general-drawing-svg.v3")
    );
    assert!(
        String::from_utf8(projection.manufacturing_export(&snapshot).unwrap())
            .unwrap()
            .contains("kind=stock;frame=definition-local")
    );

    let mut tampered = projection.clone();
    tampered.bom.rows[0].quantity = 3;
    assert_eq!(
        tampered.bom_export(&snapshot),
        Err(GeneralFabricationError::ExportBlocked(
            ExportBlock::ResultMismatch
        ))
    );
    let mut wrong_evaluator = projection.clone();
    wrong_evaluator.drawings.envelope.evaluator_id = "ketchup.tampered-evaluator.v1";
    assert_eq!(
        wrong_evaluator.drawing_svg(&snapshot),
        Err(GeneralFabricationError::ExportBlocked(
            ExportBlock::AnotherState
        ))
    );

    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetOccurrenceTransform {
                id: EXACT_RIGHT,
                transform: Transform::from_translation(21.0, 0.0, 0.0).unwrap(),
            },
        ]))
        .unwrap();
    let current = document.current();
    assert_eq!(
        projection.bom_export(&current),
        Err(GeneralFabricationError::ExportBlocked(
            ExportBlock::AnotherState
        ))
    );
    assert_eq!(
        projection.drawing_svg(&current),
        Err(GeneralFabricationError::ExportBlocked(
            ExportBlock::AnotherState
        ))
    );
    assert_eq!(
        projection.manufacturing_export(&current),
        Err(GeneralFabricationError::ExportBlocked(
            ExportBlock::AnotherState
        ))
    );

    let mut scaled = exact_only_document();
    scaled
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetOccurrenceTransform {
                id: EXACT_LEFT,
                transform: Transform::from_matrix([
                    2.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
                ])
                .unwrap(),
            },
        ]))
        .unwrap();
    let scaled_snapshot = scaled.current();
    let scaled_registry = ExactResultRegistry::accept(
        &scaled_snapshot,
        [Arc::new(exact_package(&scaled_snapshot))],
    )
    .unwrap();
    let scaled_left = GeneralBodyParticipant::accept(
        &scaled_snapshot,
        &scaled_registry,
        InstancePath::root(EXACT_LEFT),
        tolerance,
    )
    .unwrap();
    let scaled_right = GeneralBodyParticipant::accept(
        &scaled_snapshot,
        &scaled_registry,
        InstancePath::root(EXACT_RIGHT),
        tolerance,
    )
    .unwrap();
    let scaled_cases = vec![GeneralClearanceCase::new(scaled_left, scaled_right, 0.0).unwrap()];
    let scaled_report = general_report(&scaled_snapshot, &scaled_cases, tolerance);
    assert_eq!(
        project_shown(
            &scaled_snapshot,
            &scaled_registry,
            &scaled_cases,
            &scaled_report,
            tolerance,
        ),
        Err(GeneralFabricationError::ScaledPlacement(ScaledPlacement {
            occurrence_id: EXACT_LEFT,
        }))
    );
}

/// The bill of materials gives a member built 3000 mm along z the length BTLx
/// gives it: it said length 60, width 140, height 3000 (x, y, z), so the
/// carpenter's list and the machine file named different lengths (review
/// 2026-10-18 MF-9).
#[test]
fn bom_length_of_a_member_built_along_z_is_the_btlx_length() {
    let document = drilled_stock_document(
        &[[0.0, 0.0], [60.0, 0.0], [60.0, 140.0], [0.0, 140.0]],
        "3000",
        [30.0, 70.0],
    );
    let (snapshot, projection) = exact_graph_document_fabrication_projection(
        document,
        "mf9-60x140x3000-member",
        GRAPH_BOOLEAN,
    );
    let bom = String::from_utf8(projection.bom_export(&snapshot).unwrap()).unwrap();
    assert!(bom.starts_with(GENERAL_BOM_EXPORT_V3), "{bom}");
    assert!(
        bom.contains(";length_mm=3000;width_mm=60;height_mm=140;"),
        "{bom}"
    );
    let btlx = String::from_utf8(projection.btlx_2_3_1_export(&snapshot).unwrap()).unwrap();
    assert!(
        btlx.contains("Length=\"3000\" Width=\"60\" Height=\"140\""),
        "{btlx}"
    );
}

/// Review 2026-10-21 P3 (manufacturing): the BOM measured a part over the vertices
/// of its display mesh, so a part with curved faces came out smaller by the chord
/// error. It is measured over the exact body's bounds.
#[test]
fn bom_dimensions_are_the_exact_bounds_not_the_display_mesh() {
    let document = drilled_stock_document(
        &[[0.0, 0.0], [60.0, 0.0], [60.0, 140.0], [0.0, 140.0]],
        "3000",
        [30.0, 70.0],
    );
    let (snapshot, projection) = tessellated_graph_document_fabrication_projection(
        document,
        "p3-chord-member",
        GRAPH_BOOLEAN,
        0.05,
    );
    let bom = String::from_utf8(projection.bom_export(&snapshot).unwrap()).unwrap();
    assert!(
        bom.contains(";length_mm=3000;width_mm=60;height_mm=140;"),
        "{bom}"
    );
}

#[test]
fn btlx_of_a_member_lying_along_x_or_y_is_a_golden_the_xsd_checks() {
    // A 2000 x 100 profile extruded 60 mm, so the member's length runs along
    // definition x or y, not z, with a 50 mm hole into its face. Goldens, so
    // tests/test_btlx_schema.py validates them (review 2026-10-24 MF-25).
    for (stock, center, golden) in [
        (
            [[0.0, 0.0], [2000.0, 0.0], [2000.0, 100.0], [0.0, 100.0]],
            [500.0, 40.0],
            "along-x-drilling-2.3.1.btlx",
        ),
        (
            [[0.0, 0.0], [100.0, 0.0], [100.0, 2000.0], [0.0, 2000.0]],
            [40.0, 500.0],
            "along-y-drilling-2.3.1.btlx",
        ),
    ] {
        let mut document = drilled_stock_document(&stock, "60", center);
        // The second member above the first, clear of it whichever way it lies.
        document
            .apply_batch(&CommandBatch::new(vec![
                CanonicalCommand::SetOccurrenceTransform {
                    id: GRAPH_RIGHT,
                    transform: Transform::from_translation(0.0, 0.0, 200.0).unwrap(),
                },
            ]))
            .unwrap();
        let (snapshot, projection) =
            exact_graph_document_fabrication_projection(document, golden, GRAPH_BOOLEAN);
        let export = projection.btlx_2_3_1_export(&snapshot).unwrap();
        assert_btlx_golden(&export, golden);
        let xml = String::from_utf8(export).unwrap();
        assert!(xml.contains("Length=\"2000\""), "{golden}\n{xml}");
    }
}

#[test]
fn btlx_of_a_60_by_140_member_centred_on_its_axis_maps_width_height_and_corner() {
    // Profile (-30, -70) .. (30, 70), 2000 mm long, a hole into the start face
    // at (15, 40): 45 mm across the 60 mm width and 110 mm up the 140 mm
    // height from the blank's corner. A swapped Width/Height, a profile not
    // moved to its corner or an outward plane normal each change the golden or
    // leave the blank.
    let document = drilled_stock_document(
        &[[-30.0, -70.0], [30.0, -70.0], [30.0, 70.0], [-30.0, 70.0]],
        "2000",
        [15.0, 40.0],
    );
    let (snapshot, projection) = exact_graph_document_fabrication_projection(
        document,
        "cr7-centred-60x140-drilling",
        GRAPH_BOOLEAN,
    );
    let export = projection.btlx_2_3_1_export(&snapshot).unwrap();
    assert_btlx_golden(&export, "centred-60x140-drilling-2.3.1.btlx");
    let xml = String::from_utf8(export).unwrap();
    assert!(
        xml.contains("Length=\"2000\" Width=\"60\" Height=\"140\""),
        "{xml}"
    );
    // With the plane normal pointing out of the material the hole leaves the
    // blank, and the blank check says so.
    let outward = xml.replace(
        "<YVector X=\"0\" Y=\"0\" Z=\"-1\"/>",
        "<YVector X=\"0\" Y=\"0\" Z=\"1\"/>",
    );
    assert!(
        std::panic::catch_unwind(|| assert_btlx_machining_lies_in_its_blank(&outward, "outward"))
            .is_err()
    );
    // The house check with its cutter margin still sees the outward hole.
    assert!(
        std::panic::catch_unwind(|| assert_btlx_machining_lies_in_its_blank_within(
            &outward,
            "outward",
            HOUSE_CUTTER_MARGIN_MM
        ))
        .is_err()
    );
}

#[test]
fn the_house_blank_check_catches_a_processing_half_a_member_out_of_its_frame() {
    // A contour run 1 mm past both end faces passes within the cutter margin.
    // Its frame moved by half the length (a corner placed at the member's
    // centre, MF-2) still overlaps the blank, yet leaves it by 500 mm;
    // mirrored across the width it leaves the blank by 30 mm.
    let exact = std::str::from_utf8(include_bytes!(
        "fixtures/btlx/rectangular-through-cut-2.3.1.btlx"
    ))
    .unwrap();
    let overrun = exact
        .replace("<ReferencePoint X=\"0\"", "<ReferencePoint X=\"-1\"")
        .replace("Depth=\"1000\"", "Depth=\"1002\"");
    let xml = overrun.as_str();
    assert_btlx_machining_lies_in_its_blank_within(xml, "through cut", HOUSE_CUTTER_MARGIN_MM);
    let overshoots = btlx_machining_overshoots(xml);
    assert_eq!(overshoots.len(), 1);
    assert!((overshoots[0].2 - 1.0).abs() < 1e-9, "{overshoots:?}");
    for (name, from, to) in [
        (
            "half a length",
            "<ReferencePoint X=\"-1\"",
            "<ReferencePoint X=\"-501\"",
        ),
        (
            "mirrored width",
            "<XVector X=\"0\" Y=\"1\"",
            "<XVector X=\"0\" Y=\"-1\"",
        ),
    ] {
        let shifted = xml.replace(from, to);
        assert_ne!(shifted, xml, "{name}");
        let caught = std::panic::catch_unwind(|| {
            assert_btlx_machining_lies_in_its_blank_within(&shifted, name, HOUSE_CUTTER_MARGIN_MM)
        });
        assert!(caught.is_err(), "{name} passes the house blank check");
    }
}

#[test]
fn btlx_names_the_part_and_carries_its_timber_grade() {
    // The operator matches a BTLx part to the model by its name, and the
    // strength class travels with it instead of an unspecified-timber constant.
    let mut document = circular_drill_document_at([20.0, 15.0]);
    document
        .apply_batch(&CommandBatch::new(
            std::iter::once(CanonicalCommand::UpsertClassificationDimension {
                id: MATERIAL_DIMENSION,
                name: MATERIAL_DIMENSION_V1.to_owned(),
                categories: vec![(C24_MATERIAL_CATEGORY, "C24 & S10".to_owned())],
            })
            .chain([GRAPH_LEFT, GRAPH_RIGHT].map(|occurrence_id| {
                CanonicalCommand::SetOccurrenceClassification {
                    occurrence_id,
                    dimension_id: MATERIAL_DIMENSION,
                    category_id: Some(C24_MATERIAL_CATEGORY),
                }
            }))
            .collect(),
        ))
        .unwrap();
    let (snapshot, projection) =
        exact_graph_document_fabrication_projection(document, "cr7-timber-grade", GRAPH_BOOLEAN);
    assert_eq!(projection.bom.rows[0].material_key, "C24 & S10");
    let xml = String::from_utf8(projection.btlx_2_3_1_export(&snapshot).unwrap()).unwrap();
    assert!(
        xml.contains("Designation=\"Timber with circular drilling\" Material=\"C24 &amp; S10\""),
        "{xml}"
    );
}

#[test]
fn btlx_2_3_1_straight_timber_export_is_pinned_deterministic_and_fail_closed() {
    assert_eq!(BTLX_2_3_1_VERSION, "2.3.1");
    assert_eq!(
        BTLX_2_3_1_SCHEMA_URL,
        "https://www.design2machine.com/btlx/BTLx_2_3_1.xsd"
    );
    assert_eq!(
        BTLX_2_3_1_SCHEMA_SHA256,
        "208848116af3b43c189156610d3b82f6f86ea2afa7d09bc85a15876cc91cf1c6"
    );

    let document = straight_timber_document();
    let snapshot = document.current();
    let projection = exact_document_fabrication_projection(&document).unwrap();
    assert!(projection.weldment.is_none());
    let export = projection.btlx_2_3_1_export(&snapshot).unwrap();
    assert_btlx_golden(&export, "straight-timber-2.3.1.btlx");
    assert_eq!(export, projection.btlx_2_3_1_export(&snapshot).unwrap());

    let (machined_snapshot, machined) = circular_drill_fabrication_projection();
    let machined_export = machined.btlx_2_3_1_export(&machined_snapshot).unwrap();
    assert_btlx_golden(&machined_export, "circular-drilling-2.3.1.btlx");
    assert_eq!(
        machined_export,
        machined.btlx_2_3_1_export(&machined_snapshot).unwrap()
    );

    let (profile_cut_snapshot, profile_cut) = rectangular_profile_cut_fabrication_projection();
    let profile_cut_export = profile_cut
        .btlx_2_3_1_export(&profile_cut_snapshot)
        .unwrap();
    assert_btlx_golden(&profile_cut_export, "rectangular-profile-cut-2.3.1.btlx");
    assert_eq!(
        profile_cut_export,
        profile_cut
            .btlx_2_3_1_export(&profile_cut_snapshot)
            .unwrap()
    );
    let saw_then_mill_export = profile_cut
        .btlx_2_3_1_export_with_options(&profile_cut_snapshot, BtlxExportOptions::default())
        .unwrap();
    assert_btlx_golden(
        &saw_then_mill_export,
        "rectangular-groove-saw-then-mill-2.3.1.btlx",
    );
    let intermediate_saw_export = profile_cut
        .btlx_2_3_1_export_with_options(
            &profile_cut_snapshot,
            BtlxExportOptions {
                profile_processing_request:
                    BtlxProfileProcessingRequest::EdgeSawCutsThenMillContour {
                        intermediate_saw_cuts: 2,
                    },
                ..Default::default()
            },
        )
        .unwrap();
    let intermediate_saw_xml = String::from_utf8(intermediate_saw_export).unwrap();
    assert_eq!(intermediate_saw_xml.matches("<SawContour ").count(), 4);
    assert!(intermediate_saw_xml.contains(
        "<StartPoint X=\"10\" Y=\"-15\" Z=\"0\"/>\n              <Line><EndPoint X=\"30\" Y=\"-15\" Z=\"0\"/></Line>"
    ));
    assert!(intermediate_saw_xml.contains(
        "<StartPoint X=\"10\" Y=\"-20\" Z=\"0\"/>\n              <Line><EndPoint X=\"30\" Y=\"-20\" Z=\"0\"/></Line>"
    ));
    assert!(
        intermediate_saw_xml.rfind("</SawContour>").unwrap()
            < intermediate_saw_xml.find("<MillContour ").unwrap()
    );
    assert_eq!(
        profile_cut.btlx_2_3_1_export_with_options(
            &profile_cut_snapshot,
            BtlxExportOptions {
                profile_processing_request:
                    BtlxProfileProcessingRequest::EdgeSawCutsThenMillContour {
                        intermediate_saw_cuts: 33,
                    },
                ..Default::default()
            },
        ),
        Err(GeneralFabricationError::BtlxProfileRequestUnsupported {
            part: "Timber with rectangular profile cut".to_owned(),
        })
    );

    let (arc_cut_snapshot, arc_cut) = arc_profile_cut_fabrication_projection();
    let arc_cut_export = arc_cut.btlx_2_3_1_export(&arc_cut_snapshot).unwrap();
    assert_btlx_golden(&arc_cut_export, "arc-profile-cut-2.3.1.btlx");
    // Review 2026-11-08 MF-245: a contour with an arc needs a mill for the
    // arc anyway, so the default saw-then-mill strategy mills it whole, as it
    // mills a round opening, instead of refusing the whole BTLx.
    let arc_cut_default = String::from_utf8(
        arc_cut
            .btlx_2_3_1_export_with_options(&arc_cut_snapshot, BtlxExportOptions::default())
            .unwrap_or_else(|error| panic!("{error}")),
    )
    .unwrap();
    assert!(
        !arc_cut_default.contains("<SawContour"),
        "{arc_cut_default}"
    );
    assert!(
        !arc_cut_default.contains("<FreeContour"),
        "{arc_cut_default}"
    );
    assert_eq!(
        arc_cut_default.matches("<MillContour ").count(),
        1,
        "{arc_cut_default}"
    );
    assert!(
        arc_cut_default.contains(
            "<Arc><EndPoint X=\"30\" Y=\"-30\" Z=\"0\"/><PointOnArc X=\"40\" Y=\"-20\" Z=\"0\"/></Arc>"
        ),
        "{arc_cut_default}"
    );
    let (irregular_cut_snapshot, irregular_cut) = irregular_profile_cut_fabrication_projection();
    let irregular_cut_export = irregular_cut
        .btlx_2_3_1_export(&irregular_cut_snapshot)
        .unwrap();
    assert_btlx_golden(&irregular_cut_export, "irregular-profile-cut-2.3.1.btlx");
    assert_eq!(
        irregular_cut_export,
        irregular_cut
            .btlx_2_3_1_export(&irregular_cut_snapshot)
            .unwrap()
    );
    // The default edge saw-then-mill strategy cannot cut an irregular contour
    // (like a bevelled rafter end); the message names the part and the way out.
    let message = irregular_cut
        .btlx_2_3_1_export_with_options(&irregular_cut_snapshot, BtlxExportOptions::default())
        .unwrap_err()
        .to_string();
    assert!(
        message.contains("part \"Timber with irregular profile cut\"")
            && message.contains("choose the portable FreeContour strategy"),
        "{message}"
    );

    let mut tampered = projection;
    tampered.bom.rows[0].quantity = 3;
    assert_eq!(
        tampered.btlx_2_3_1_export(&snapshot),
        Err(GeneralFabricationError::ExportBlocked(
            ExportBlock::ResultMismatch
        ))
    );

    let mut tampered_drill = machined;
    let GeneralMachiningGeometry::CircularDrill { diameter_mm, .. } =
        &mut tampered_drill.manufacturing.operations[1].machining
    else {
        unreachable!()
    };
    *diameter_mm = 12.0;
    assert_eq!(
        tampered_drill.btlx_2_3_1_export(&machined_snapshot),
        Err(GeneralFabricationError::ExportBlocked(
            ExportBlock::ResultMismatch
        ))
    );

    // Review 2026-10-31 MF-82: a profile cut through all is machined from end
    // face to end face of the 1 000 mm part, not 1 mm past each, and its depth
    // is not bounded.
    let (through_cut_snapshot, through_cut) = rectangular_through_cut_fabrication_projection();
    let through_xml = through_cut
        .btlx_2_3_1_export(&through_cut_snapshot)
        .unwrap();
    assert_btlx_golden(&through_xml, "rectangular-through-cut-2.3.1.btlx");
    let through_xml = String::from_utf8(through_xml).unwrap();
    assert!(
        through_xml.contains("<ReferencePoint X=\"0\" Y=\"0\" Z=\"0\"/>")
            && through_xml.contains("<Contour DepthBounded=\"no\" Depth=\"1000\""),
        "{through_xml}"
    );
    assert_btlx_machining_lies_in_its_blank(&through_xml, "through cut");
    // Review 2026-11-01 MF-104: with the default saw-then-mill strategy the saw
    // and mill contours of the same cut are not bounded either.
    let through_xml = String::from_utf8(
        through_cut
            .btlx_2_3_1_export_with_options(&through_cut_snapshot, BtlxExportOptions::default())
            .unwrap(),
    )
    .unwrap();
    assert!(
        through_xml.contains("<SawContour")
            && through_xml.contains("<MillContour")
            && !through_xml.contains("DepthBounded=\"yes\"")
            && through_xml.contains("<Contour DepthBounded=\"no\" Depth=\"1000\""),
        "{through_xml}"
    );

    let (boolean_cut_snapshot, boolean_cut) =
        graph_fabrication_projection(BooleanOperation::Cut, true, "m17-btlx-boolean-cut");
    assert_eq!(
        boolean_cut
            .btlx_2_3_1_export(&boolean_cut_snapshot)
            .unwrap(),
        include_bytes!("fixtures/btlx/boolean-cut-2.3.1.btlx")
    );
}

#[test]
fn a_boolean_tool_longer_than_the_stock_is_machined_only_through_the_stock() {
    // The same 10 mm cut as boolean-cut-2.3.1.btlx, by a tool 15 mm long: the
    // contour is 10 mm deep, not 15 mm past the end of the part.
    let (snapshot, projection) = exact_graph_document_fabrication_projection(
        graph_boolean_document_with_tool_length(BooleanOperation::Cut, "15"),
        "cr7-overshooting-boolean-cut",
        GRAPH_BOOLEAN,
    );
    assert_btlx_golden(
        &projection.btlx_2_3_1_export(&snapshot).unwrap(),
        "boolean-cut-2.3.1.btlx",
    );
}

#[test]
fn general_fabrication_requires_explicit_unambiguous_timber_marking() {
    let mut selectively_marked = exact_only_document();
    selectively_marked
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetOccurrenceClassification {
                occurrence_id: EXACT_RIGHT,
                dimension_id: FABRICATION_ROLE_DIMENSION,
                category_id: None,
            },
        ]))
        .unwrap();
    // MF-8: a shown part left unmarked is named, not silently left out.
    assert_eq!(
        exact_document_fabrication_projection(&selectively_marked).map(|_| ()),
        Err(GeneralFabricationError::PartWithoutFabricationRole {
            part: "Occurrence 14".to_owned(),
        })
    );
    // A production scope of the marked part alone makes it.
    let snapshot = selectively_marked.current();
    let registry =
        ExactResultRegistry::accept(&snapshot, [Arc::new(exact_package(&snapshot))]).unwrap();
    let tolerance = TolerancePolicy::default();
    let report = general_report(&snapshot, &[], tolerance);
    let projection = project_general_fabrication(
        &snapshot,
        &registry,
        &[],
        &report,
        tolerance,
        &[InstancePath::root(EXACT_LEFT)].into(),
    )
    .unwrap();
    assert_eq!(projection.bom.rows.len(), 1);
    assert_eq!(projection.bom.rows[0].quantity, 1);
    assert_eq!(projection.bom.rows[0].material_key, TIMBER_MATERIAL_V1);
    assert_eq!(
        projection.bom.rows[0].instances,
        vec![InstancePath::root(EXACT_LEFT)]
    );
    assert_eq!(projection.manufacturing.operations.len(), 1);

    let mut missing_dimension = exact_only_document();
    missing_dimension
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::UpsertClassificationDimension {
                id: FABRICATION_ROLE_DIMENSION,
                name: "unrelated.fabrication-role.v1".to_owned(),
                categories: vec![(TIMBER_MEMBER_CATEGORY, TIMBER_MEMBER_ROLE_V1.to_owned())],
            },
        ]))
        .unwrap();
    // Without the role dimension no part has a role: the made part is named,
    // with how to give it one (operator kitchen 2026-11-28).
    let refused = exact_document_fabrication_projection(&missing_dimension);
    assert_eq!(
        refused,
        Err(GeneralFabricationError::PartWithoutFabricationRole {
            part: "Occurrence 13".to_owned()
        })
    );
    assert!(
        refused
            .unwrap_err()
            .to_string()
            .contains("attributes={FABRICATION_ROLE: MANUFACTURED_ITEM}")
    );

    let mut ambiguous_dimension = exact_only_document();
    ambiguous_dimension
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::UpsertClassificationDimension {
                id: ClassificationDimensionId(930),
                name: FABRICATION_ROLE_DIMENSION_V1.to_owned(),
                categories: vec![(
                    ClassificationCategoryId(931),
                    TIMBER_MEMBER_ROLE_V1.to_owned(),
                )],
            },
        ]))
        .unwrap();
    assert_eq!(
        exact_document_fabrication_projection(&ambiguous_dimension),
        Err(GeneralFabricationError::Classification(
            ClassificationError::DimensionAmbiguous {
                name: FABRICATION_ROLE_DIMENSION_V1.to_owned()
            }
        ))
    );

    let mut ambiguous_material = exact_only_document();
    ambiguous_material
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::UpsertClassificationDimension {
                id: MATERIAL_DIMENSION,
                name: MATERIAL_DIMENSION_V1.to_owned(),
                categories: vec![(
                    STEEL_MATERIAL_CATEGORY,
                    "ketchup.material.steel.s355.v1".to_owned(),
                )],
            },
            CanonicalCommand::UpsertClassificationDimension {
                id: ClassificationDimensionId(950),
                name: MATERIAL_DIMENSION_V1.to_owned(),
                categories: vec![(
                    ClassificationCategoryId(951),
                    "ketchup.material.aluminium.6082.v1".to_owned(),
                )],
            },
        ]))
        .unwrap();
    assert_eq!(
        exact_document_fabrication_projection(&ambiguous_material),
        Err(GeneralFabricationError::Classification(
            ClassificationError::DimensionAmbiguous {
                name: MATERIAL_DIMENSION_V1.to_owned()
            }
        ))
    );
}

#[test]
fn mixed_mechanical_bom_keeps_make_buy_materials_positions_and_timber_export_boundary() {
    let (snapshot, projection) = mixed_mechanical_projection(None);
    assert_eq!(projection.bom.rows.len(), 3);
    assert_eq!(projection.bom.rows[0].position, 1);
    assert_eq!(projection.bom.rows[0].item_kind, GeneralBomItemKind::Timber);
    assert_eq!(projection.bom.rows[0].material_key, TIMBER_MATERIAL_V1);
    assert_eq!(
        projection.bom.rows[0].instances,
        vec![InstancePath::root(EXACT_LEFT)]
    );
    assert_eq!(projection.bom.rows[1].position, 2);
    assert_eq!(
        projection.bom.rows[1].item_kind,
        GeneralBomItemKind::Manufactured
    );
    assert_eq!(
        projection.bom.rows[1].material_key,
        "ketchup.material.steel.s355.v1"
    );
    assert_eq!(
        projection.bom.rows[1].instances,
        vec![InstancePath::root(EXACT_THIRD)]
    );
    assert_eq!(projection.bom.rows[2].position, 3);
    assert_eq!(
        projection.bom.rows[2].item_kind,
        GeneralBomItemKind::Purchased
    );
    assert_eq!(
        projection.bom.rows[2].material_key,
        "ketchup.material.bearing.6202.v1"
    );
    assert_eq!(
        projection.bom.rows[2].instances,
        vec![InstancePath::root(EXACT_RIGHT)]
    );
    assert_eq!(
        projection.drawings.drawings.len(),
        projection.bom.rows.len()
    );
    assert_eq!(
        projection
            .drawings
            .drawings
            .iter()
            .map(|drawing| drawing.machining_operations.len())
            .collect::<Vec<_>>(),
        // Both made rows of the body show its stock; the bought one nothing (MF-20).
        vec![1, 1, 0]
    );
    assert_eq!(projection.manufacturing.operations.len(), 1);
    assert!(projection.manufacturing.unresolved_sources.is_empty());
    let export = String::from_utf8(projection.bom_export(&snapshot).unwrap()).unwrap();
    assert!(export.starts_with(GENERAL_BOM_EXPORT_V3));
    assert!(export.contains("position=1;definition=10;kind=manufactured-timber;quantity=1"));
    assert!(export.contains("position=2;definition=10;kind=manufactured;quantity=1"));
    assert!(export.contains("position=3;definition=10;kind=purchased;quantity=1"));
    let btlx = String::from_utf8(projection.btlx_2_3_1_export(&snapshot).unwrap()).unwrap();
    assert_eq!(btlx.matches("<Part ").count(), 1);

    let mut tampered = projection;
    tampered.bom.rows[0].item_kind = GeneralBomItemKind::Purchased;
    assert_eq!(
        tampered.bom_export(&snapshot),
        Err(GeneralFabricationError::ExportBlocked(
            ExportBlock::ResultMismatch
        ))
    );
}

/// BTLx writes timber members only, so its gate checks only them: a
/// manufactured part placed mirrored beside a timber member neither blocks
/// the BTLx nor appears in it, while the production job, which makes it,
/// refuses its mirrored copy by name.
#[test]
fn btlx_admits_only_the_timber_it_writes_beside_a_mirrored_manufactured_part() {
    let mirrored = Transform::from_matrix([
        -1.0, 0.0, 0.0, 1000.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ])
    .unwrap();
    let (snapshot, projection) = mixed_mechanical_projection(Some(mirrored));
    let manufactured = projection
        .bom
        .rows
        .iter()
        .find(|row| row.item_kind == GeneralBomItemKind::Manufactured)
        .unwrap();
    assert!(manufactured.mirrored, "{:#?}", projection.bom.rows);
    let btlx = String::from_utf8(projection.btlx_2_3_1_export(&snapshot).unwrap()).unwrap();
    assert_eq!(btlx.matches("<Part ").count(), 1, "{btlx}");
    assert_eq!(
        projection.admit(&snapshot, ShopFormat::Btlx),
        Ok(Vec::new())
    );
    assert_eq!(
        projection.btlx_loss_report(&snapshot),
        Ok("tapped_drillings=0\nunmade_pin_holes=0\n".to_owned())
    );
    let part = snapshot
        .definition(EXACT_DEFINITION)
        .unwrap()
        .name()
        .to_owned();
    assert!(matches!(
        projection.admit(&snapshot, ShopFormat::ProductionJob),
        Err(GeneralFabricationError::CannotCarry { part: refused, element: ShopElement::MirroredCopy, .. })
            if refused == part
    ));
}

#[test]
fn nested_repeated_assemblies_roll_up_leaf_quantities_and_inherit_root_bom_metadata() {
    let mut document = exact_only_document();
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateGroup {
                id: NESTED_GROUP,
                name: "Two-part subassembly".to_owned(),
                transform: Transform::identity(),
                parent: None,
            },
            CanonicalCommand::SetOccurrenceParent {
                id: EXACT_LEFT,
                parent: Some(NESTED_GROUP),
            },
            CanonicalCommand::SetOccurrenceParent {
                id: EXACT_RIGHT,
                parent: Some(NESTED_GROUP),
            },
        ]))
        .unwrap();
    let assembly = document
        .convert_group_to_component(NESTED_GROUP, "Reusable two-part subassembly")
        .unwrap();
    let assembly_copy = OccurrenceId(assembly.component_occurrence_id.0 + 1);
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateOccurrence {
                id: assembly_copy,
                definition_id: assembly.component_definition_id,
                name: "Purchased subassembly copy".to_owned(),
                transform: Transform::from_translation(100.0, 0.0, 0.0).unwrap(),
                parent: None,
                tags: Default::default(),
                visible: true,
            },
            CanonicalCommand::UpsertClassificationDimension {
                id: FABRICATION_ROLE_DIMENSION,
                name: FABRICATION_ROLE_DIMENSION_V1.to_owned(),
                categories: vec![
                    (TIMBER_MEMBER_CATEGORY, TIMBER_MEMBER_ROLE_V1.to_owned()),
                    (
                        MANUFACTURED_ITEM_CATEGORY,
                        MANUFACTURED_ITEM_ROLE_V1.to_owned(),
                    ),
                    (PURCHASED_ITEM_CATEGORY, PURCHASED_ITEM_ROLE_V1.to_owned()),
                ],
            },
            CanonicalCommand::UpsertClassificationDimension {
                id: MATERIAL_DIMENSION,
                name: MATERIAL_DIMENSION_V1.to_owned(),
                categories: vec![
                    (
                        STEEL_MATERIAL_CATEGORY,
                        "ketchup.material.steel.s355.v1".to_owned(),
                    ),
                    (BEARING_MATERIAL_CATEGORY, BEARING_6202_2RS.to_owned()),
                ],
            },
            CanonicalCommand::SetOccurrenceClassification {
                occurrence_id: assembly.component_occurrence_id,
                dimension_id: FABRICATION_ROLE_DIMENSION,
                category_id: Some(MANUFACTURED_ITEM_CATEGORY),
            },
            CanonicalCommand::SetOccurrenceClassification {
                occurrence_id: assembly.component_occurrence_id,
                dimension_id: MATERIAL_DIMENSION,
                category_id: Some(STEEL_MATERIAL_CATEGORY),
            },
            CanonicalCommand::SetOccurrenceClassification {
                occurrence_id: assembly_copy,
                dimension_id: FABRICATION_ROLE_DIMENSION,
                category_id: Some(PURCHASED_ITEM_CATEGORY),
            },
            CanonicalCommand::SetOccurrenceClassification {
                occurrence_id: assembly_copy,
                dimension_id: MATERIAL_DIMENSION,
                category_id: Some(BEARING_MATERIAL_CATEGORY),
            },
        ]))
        .unwrap();

    let snapshot = document.current();
    let package = exact_package(&snapshot);
    let registry = ExactResultRegistry::accept(&snapshot, [Arc::new(package)]).unwrap();
    let tolerance = TolerancePolicy::default();
    let mut participants = snapshot
        .scene_query()
        .into_iter()
        .filter(|occurrence| occurrence.definition_id == EXACT_DEFINITION)
        .map(|occurrence| {
            GeneralBodyParticipant::accept(
                &snapshot,
                &registry,
                occurrence.instance_path,
                tolerance,
            )
            .unwrap()
        })
        .collect::<Vec<_>>();
    participants.sort_by(|left, right| left.instance_path().cmp(right.instance_path()));
    assert_eq!(participants.len(), 4);
    let cases = vec![
        GeneralClearanceCase::new(participants[0].clone(), participants[1].clone(), 10.0).unwrap(),
        GeneralClearanceCase::new(participants[1].clone(), participants[2].clone(), 70.0).unwrap(),
        GeneralClearanceCase::new(participants[2].clone(), participants[3].clone(), 10.0).unwrap(),
    ];
    let report = general_report(&snapshot, &cases, tolerance);
    assert_eq!(report.state, ValidationState::Passed);

    let projection = project_shown(&snapshot, &registry, &cases, &report, tolerance).unwrap();
    assert_eq!(projection.bom.rows.len(), 2);
    assert_eq!(projection.bom.rows[0].position, 1);
    assert_eq!(
        projection.bom.rows[0].item_kind,
        GeneralBomItemKind::Manufactured
    );
    assert_eq!(
        projection.bom.rows[0].material_key,
        "ketchup.material.steel.s355.v1"
    );
    assert_eq!(projection.bom.rows[0].quantity, 2);
    assert!(projection.bom.rows[0].instances.iter().all(|path| {
        path.root_occurrence() == assembly.component_occurrence_id && !path.is_root()
    }));
    assert_eq!(projection.bom.rows[1].position, 2);
    assert_eq!(
        projection.bom.rows[1].item_kind,
        GeneralBomItemKind::Purchased
    );
    assert_eq!(projection.bom.rows[1].material_key, BEARING_6202_2RS);
    assert_eq!(projection.bom.rows[1].quantity, 2);
    assert!(
        projection.bom.rows[1]
            .instances
            .iter()
            .all(|path| path.root_occurrence() == assembly_copy && !path.is_root())
    );
    // The manufactured item is machined from its stock (woodWOP, job) and its
    // drawing lists it; the purchased copy of the same body lists nothing.
    assert_eq!(
        projection
            .manufacturing
            .operations
            .iter()
            .map(|operation| operation.kind)
            .collect::<Vec<_>>(),
        vec![GeneralManufacturingKind::Stock]
    );
    assert_eq!(
        projection
            .drawings
            .drawings
            .iter()
            .map(|drawing| drawing.machining_operations.len())
            .collect::<Vec<_>>(),
        vec![1, 0]
    );
    let bom_export = projection.bom_export(&snapshot).unwrap();
    let export = String::from_utf8(bom_export.clone()).unwrap();
    assert!(export.contains("position=1;definition=10;kind=manufactured;quantity=2"));
    assert!(export.contains("position=2;definition=10;kind=purchased;quantity=2"));
    let drawing_export = projection.drawing_svg(&snapshot).unwrap();
    let drawing = String::from_utf8(drawing_export.clone()).unwrap();
    assert!(drawing.contains("ketchup.general-drawing-svg.v3"));
    assert!(drawing.contains(
        "position: 1, quantity: 2, kind: manufactured, material: ketchup.material.steel.s355.v1"
    ));
    assert!(drawing.contains(
        "position: 2, quantity: 2, kind: purchased, material: bearing 6202 &lt;2RS&gt; &amp; seal"
    ));
    assert!(!drawing.contains("<2RS>"), "{drawing}");
    for (row, drawing) in projection
        .bom
        .rows
        .iter()
        .zip(&projection.drawings.drawings)
    {
        assert_eq!(drawing.bom_row_id, row.stable_row_id);
        assert_eq!(drawing.position, row.position);
        assert_eq!(drawing.item_kind, row.item_kind);
        assert_eq!(drawing.material_key, row.material_key);
        assert_eq!(drawing.quantity, row.quantity);
        assert_eq!(drawing.instances, row.instances);
    }

    let mut tampered_drawing = projection.clone();
    tampered_drawing.drawings.drawings[0].quantity += 1;
    assert_eq!(
        tampered_drawing.drawing_svg(&snapshot),
        Err(GeneralFabricationError::ExportBlocked(
            ExportBlock::ResultMismatch
        ))
    );
    let mut mismatched_bom = projection.clone();
    mismatched_bom.bom.rows.swap(0, 1);
    assert_eq!(
        mismatched_bom.drawing_svg(&snapshot),
        Err(GeneralFabricationError::ExportBlocked(
            ExportBlock::ResultMismatch
        ))
    );

    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetOccurrenceClassification {
                occurrence_id: assembly.component_occurrence_id,
                dimension_id: MATERIAL_DIMENSION,
                category_id: Some(BEARING_MATERIAL_CATEGORY),
            },
        ]))
        .unwrap();
    let changed = document.current();
    assert_eq!(
        projection.bom_export(&changed),
        Err(GeneralFabricationError::ExportBlocked(
            ExportBlock::AnotherState
        ))
    );
    assert_eq!(
        projection.drawing_svg(&changed),
        Err(GeneralFabricationError::ExportBlocked(
            ExportBlock::AnotherState
        ))
    );
    let undone = document.undo().unwrap();
    assert_eq!(projection.bom_export(&undone).unwrap(), bom_export);
    assert_eq!(projection.drawing_svg(&undone).unwrap(), drawing_export);
    let redone = document.redo().unwrap();
    assert_eq!(
        projection.drawing_svg(&redone),
        Err(GeneralFabricationError::ExportBlocked(
            ExportBlock::AnotherState
        ))
    );
    let restored = document.undo().unwrap();
    let reopened = persistence::load(&persistence::save(&restored)).unwrap();
    assert_eq!(
        projection.bom_export(&reopened.snapshot()).unwrap(),
        bom_export
    );
    assert_eq!(
        projection.drawing_svg(&reopened.snapshot()).unwrap(),
        drawing_export
    );
    assert_eq!(
        projection.btlx_2_3_1_export(&snapshot),
        Err(GeneralFabricationError::ExportBlocked(
            ExportBlock::NothingToWrite
        ))
    );
}

#[test]
fn exact_brep_graph_boolean_cut_emits_host_neutral_manufacturing_evidence() {
    let (snapshot, projection) =
        graph_fabrication_projection(BooleanOperation::Cut, true, "m17-graph-result");
    assert_eq!(projection.bom.rows.len(), 1);
    assert_eq!(projection.bom.rows[0].quantity, 2);
    assert_eq!(projection.drawings.drawings.len(), 1);
    assert_eq!(
        projection.manufacturing.envelope.status,
        ProjectionStatus::Complete
    );
    assert!(projection.manufacturing.unresolved_sources.is_empty());
    assert_eq!(projection.manufacturing.operations.len(), 2);
    assert_eq!(
        projection
            .manufacturing
            .operations
            .iter()
            .map(|operation| operation.kind)
            .collect::<Vec<_>>(),
        vec![
            GeneralManufacturingKind::Stock,
            GeneralManufacturingKind::BooleanCut,
        ]
    );
    let stock = projection
        .manufacturing
        .operations
        .iter()
        .find(|operation| operation.kind == GeneralManufacturingKind::Stock)
        .unwrap();
    assert_eq!(stock.producer_feature_id, GRAPH_BASE_BODY);
    assert!(stock.semantic_inputs.is_empty());
    assert_eq!(stock.bounds.length_mm, 10.0);
    let cut = projection
        .manufacturing
        .operations
        .iter()
        .find(|operation| operation.kind == GeneralManufacturingKind::BooleanCut)
        .unwrap();
    assert_eq!(cut.producer_feature_id, GRAPH_BOOLEAN);
    assert_eq!(cut.semantic_inputs, vec![GRAPH_BASE_BODY, GRAPH_TOOL_BODY]);
    assert_eq!(cut.bounds.length_mm, 8.0);
    let GeneralMachiningGeometry::ProfileCut {
        frame,
        segments,
        start_mm,
        end_mm,
    } = &cut.machining
    else {
        panic!("expected the boolean tool extrusion as a profile cut")
    };
    assert_eq!(frame.origin_mm, [0.0, 0.0, 0.0]);
    assert_eq!(frame.normal, [0.0, 0.0, 1.0]);
    assert_eq!(segments.len(), 4);
    assert_eq!((*start_mm, *end_mm), (0.0, 10.0));
    assert!(
        projection
            .manufacturing
            .operations
            .iter()
            .all(|operation| operation.frame == "definition-local"
                && operation.source.result_fingerprint == "m17-graph-result")
    );
    let export = String::from_utf8(projection.manufacturing_export(&snapshot).unwrap()).unwrap();
    let stock_position = export
        .find("producer=42;kind=stock;frame=definition-local;inputs=")
        .unwrap();
    let cut_position = export
        .find("producer=45;kind=boolean-cut;frame=definition-local;inputs=42,44")
        .unwrap();
    assert!(stock_position < cut_position);

    let drawing = String::from_utf8(projection.drawing_svg(&snapshot).unwrap()).unwrap();
    assert!(drawing.contains("data-kind=\"boolean-cut\""));
    assert!(drawing.contains("<path"));
    assert!(drawing.contains("boolean-cut: width=2 mm, height=10 mm, depth=10 mm"));
}

fn transformed_production_fixture(
    linear: [f64; 9],
    inherited: bool,
) -> (Snapshot, GeneralFabricationProjection) {
    let mut document = circular_drill_document_at([20.0, 15.0]);
    let transform = Transform::from_matrix([
        linear[0], linear[1], linear[2], 5000.0, linear[3], linear[4], linear[5], 0.0, linear[6],
        linear[7], linear[8], 0.0, 0.0, 0.0, 0.0, 1.0,
    ])
    .unwrap();
    let mut commands = vec![
        CanonicalCommand::SetProductionCode {
            instance_path: InstancePath::root(GRAPH_LEFT),
            code: Some("000000000046".into()),
        },
        CanonicalCommand::SetProductionCode {
            instance_path: InstancePath::root(GRAPH_RIGHT),
            code: Some("000000000047".into()),
        },
    ];
    if inherited {
        commands.extend([
            CanonicalCommand::CreateGroup {
                id: NESTED_GROUP,
                name: "Transformed parent".into(),
                transform,
                parent: None,
            },
            CanonicalCommand::SetOccurrenceParent {
                id: GRAPH_RIGHT,
                parent: Some(NESTED_GROUP),
            },
        ]);
    } else {
        commands.push(CanonicalCommand::SetOccurrenceTransform {
            id: GRAPH_RIGHT,
            transform,
        });
    }
    document.apply_batch(&CommandBatch::new(commands)).unwrap();
    exact_graph_document_fabrication_projection(
        document,
        "production-transform-result",
        GRAPH_BOOLEAN,
    )
}
/// The refusal `format` gives for `element` of `part` by the capability table.
fn cannot_carry(format: ShopFormat, part: &str, element: ShopElement) -> GeneralFabricationError {
    let Carriage::Refuses(reason) = carriage(format, &element) else {
        panic!("{format} carries {element}")
    };
    GeneralFabricationError::CannotCarry {
        format,
        part: part.to_owned(),
        element,
        reason,
    }
}

/// Every shop format that cannot carry a mirrored copy refuses it by the
/// part's name and the capability table's reason, directly placed or
/// inherited from a group, about each axis; the drawing carries it.
#[test]
fn every_shop_format_refuses_a_mirrored_copy_by_name_from_one_table() {
    let part = "Timber with circular drilling";
    let woodwop = ShopFormat::Woodwop {
        vertical_pocket_tool: false,
    };
    for axis in 0..3 {
        for inherited in [false, true] {
            let mut linear = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
            linear[axis * 4] = -1.0;
            let (snapshot, projection) = transformed_production_fixture(linear, inherited);
            let case = format!("axis={axis}, inherited={inherited}");
            assert!(projection.bom_export(&snapshot).is_ok(), "{case}");
            assert!(projection.manufacturing_export(&snapshot).is_ok(), "{case}");
            assert!(projection.drawing_svg(&snapshot).is_ok(), "{case}");
            let refused = |format| Some(cannot_carry(format, part, ShopElement::MirroredCopy));
            assert_eq!(
                projection.production_job(&snapshot, &[]).err(),
                refused(ShopFormat::ProductionJob),
                "{case}"
            );
            assert_eq!(
                projection.btlx_2_3_1_export(&snapshot).err(),
                refused(ShopFormat::Btlx),
                "{case}"
            );
            // One woodWOP program machines both copies of the part (MF-N1).
            assert_eq!(
                projection.woodwop_mpr_4_0_drill_export(&snapshot).err(),
                refused(woodwop),
                "{case}"
            );
            assert_eq!(
                projection
                    .woodwop_mpr_4_0_production_package(&snapshot, Default::default())
                    .err(),
                refused(woodwop),
                "{case}"
            );
        }
    }
    let (snapshot, projection) =
        transformed_production_fixture([0.0, -1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0], false);
    let btlx = String::from_utf8(projection.btlx_2_3_1_export(&snapshot).unwrap()).unwrap();
    assert!(btlx.contains("Count=\"2\""), "{btlx}");
    let mpr =
        String::from_utf8(projection.woodwop_mpr_4_0_drill_export(&snapshot).unwrap()).unwrap();
    assert!(mpr.contains("\\Bohr"), "{mpr}");
}
#[test]
fn a_mirrored_copy_is_a_bom_row_and_drawing_of_its_own_with_mirrored_machining() {
    let (snapshot, projection) =
        transformed_production_fixture([-1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], false);
    let rows = &projection.bom.rows;
    assert_eq!(rows.len(), 2, "{rows:#?}");
    assert_eq!(
        rows.iter()
            .map(|row| (row.mirrored, row.quantity, row.instances.clone()))
            .collect::<Vec<_>>(),
        [
            (false, 1, vec![InstancePath::root(GRAPH_LEFT)]),
            (true, 1, vec![InstancePath::root(GRAPH_RIGHT)]),
        ]
    );
    assert_ne!(rows[0].stable_row_id, rows[1].stable_row_id);
    let bom = String::from_utf8(projection.bom_export(&snapshot).unwrap()).unwrap();
    assert_eq!(bom.matches(";hand=mirrored\n").count(), 1, "{bom}");

    let drawings = &projection.drawings.drawings;
    let drill = |index: usize| {
        let operations = &drawings[index].machining_operations;
        let [_, drill] = operations.as_slice() else {
            panic!("expected stock and one drilling: {operations:#?}")
        };
        let GeneralMachiningGeometry::CircularDrill {
            frame, center_mm, ..
        } = drill.machining
        else {
            panic!("expected a drilling: {drill:#?}")
        };
        (drill.frame, frame, center_mm)
    };
    let (original_frame_name, original, original_center) = drill(0);
    let (mirrored_frame_name, mirrored, mirrored_center) = drill(1);
    assert_eq!(
        (original_frame_name, mirrored_frame_name),
        ("definition-local", "definition-local-mirrored")
    );
    let flip = |[x, y, z]: [f64; 3]| [if x == 0.0 { 0.0 } else { -x }, y, z];
    assert_eq!(mirrored.origin_mm, flip(original.origin_mm));
    assert_eq!(mirrored.normal, flip(original.normal));
    // The hole sits on the other side of the part, not where the original has it.
    let world = |frame: GeneralMachiningFrame, [u, v]: [f64; 2]| {
        std::array::from_fn::<f64, 3, _>(|axis| {
            frame.origin_mm[axis] + frame.x_axis[axis] * u + frame.y_axis[axis] * v
        })
    };
    assert_eq!(
        world(mirrored, mirrored_center),
        flip(world(original, original_center))
    );
    let mut operation_ids = projection
        .manufacturing
        .operations
        .iter()
        .map(|operation| &operation.stable_operation_id)
        .collect::<Vec<_>>();
    operation_ids.sort();
    operation_ids.dedup();
    assert_eq!(
        operation_ids.len(),
        projection.manufacturing.operations.len()
    );
    let svg = String::from_utf8(projection.drawing_svg(&snapshot).unwrap()).unwrap();
    assert_eq!(
        svg.matches("mirrored: opposite hand of the part").count(),
        1
    );
}
/// Two copies of one drilled part in different materials are two BOM rows; the
/// shop makes each row from its own drawing, so both show the drilling (MF-20).
#[test]
fn each_row_of_one_drilled_part_in_two_materials_draws_the_drilling() {
    let mut document = circular_drill_document_at([20.0, 15.0]);
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::UpsertClassificationDimension {
                id: MATERIAL_DIMENSION,
                name: MATERIAL_DIMENSION_V1.to_owned(),
                categories: vec![
                    (STEEL_MATERIAL_CATEGORY, "C30".to_owned()),
                    (C24_MATERIAL_CATEGORY, "C24".to_owned()),
                ],
            },
            CanonicalCommand::SetOccurrenceClassification {
                occurrence_id: GRAPH_LEFT,
                dimension_id: MATERIAL_DIMENSION,
                category_id: Some(C24_MATERIAL_CATEGORY),
            },
            CanonicalCommand::SetOccurrenceClassification {
                occurrence_id: GRAPH_RIGHT,
                dimension_id: MATERIAL_DIMENSION,
                category_id: Some(STEEL_MATERIAL_CATEGORY),
            },
        ]))
        .unwrap();
    let (snapshot, projection) =
        exact_graph_document_fabrication_projection(document, "mf20-two-materials", GRAPH_BOOLEAN);
    let drawings = &projection.drawings.drawings;
    assert_eq!(
        drawings
            .iter()
            .map(|drawing| drawing.material_key.as_str())
            .collect::<Vec<_>>(),
        ["C24", "C30"]
    );
    for drawing in drawings {
        assert_eq!(
            drawing
                .machining_operations
                .iter()
                .map(|operation| operation.kind)
                .collect::<Vec<_>>(),
            [
                GeneralManufacturingKind::Stock,
                GeneralManufacturingKind::CircularDrill
            ],
            "{}",
            drawing.material_key
        );
    }
    let svg = String::from_utf8(projection.drawing_svg(&snapshot).unwrap()).unwrap();
    assert_eq!(
        svg.matches("data-kind=\"circular-drill\"").count(),
        2,
        "{svg}"
    );
    // A drawing missing the drilling another row of its body shows is refused.
    let mut stripped = projection.clone();
    stripped.drawings.drawings[1]
        .machining_operations
        .truncate(1);
    assert_eq!(
        stripped.drawing_svg(&snapshot),
        Err(GeneralFabricationError::ExportBlocked(
            ExportBlock::ResultMismatch
        ))
    );
}
#[test]
fn a_part_placed_scaled_is_refused_by_name_instead_of_a_generic_geometry_error() {
    let mut document = circular_drill_document_at([20.0, 15.0]);
    let stretched = Transform::from_matrix([
        2.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ])
    .unwrap();
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetOccurrenceTransform {
                id: GRAPH_LEFT,
                transform: stretched,
            },
        ]))
        .unwrap();
    let snapshot = document.current();
    let registry = ExactResultRegistry::accept(
        &snapshot,
        [Arc::new(ExactBodyPackage::from(graph_package_for(
            &snapshot,
            "scaled-result",
            GRAPH_BOOLEAN,
        )))],
    )
    .unwrap();
    let tolerance = TolerancePolicy::default();
    let report = general_report(&snapshot, &[], tolerance);
    let error = project_shown(&snapshot, &registry, &[], &report, tolerance).unwrap_err();
    assert_eq!(
        error,
        GeneralFabricationError::ScaledPlacement(ScaledPlacement {
            occurrence_id: GRAPH_LEFT
        })
    );
    assert!(
        error
            .to_string()
            .contains("scales or shears the part; placements may only move and rotate"),
        "{error}"
    );
}
/// The drilled timber of `circular_drill_document` scaled last by `factors`
/// about the origin.
fn scaled_drill_projection(factors: [f64; 3]) -> (Snapshot, GeneralFabricationProjection) {
    const SCALE: FeatureId = FeatureId(48);
    let mut document = circular_drill_document();
    document
        .apply_batch(&CommandBatch::new(vec![CanonicalCommand::CreateFeature {
            id: SCALE,
            definition_id: GRAPH_DEFINITION,
            name: "Scale".to_owned(),
            kind: FeatureKind::Scale {
                target: GRAPH_BOOLEAN,
                origin_mm: [0.0; 3],
                factors,
            },
        }]))
        .unwrap();
    exact_graph_document_fabrication_projection(document, "scaled-drill-result", SCALE)
}

#[test]
fn an_evenly_scaled_part_is_machined_with_the_scaled_hole_and_stock() {
    let (snapshot, projection) = scaled_drill_projection([1.5; 3]);
    assert!(projection.manufacturing.unresolved_sources.is_empty());
    let [stock, drill] = projection.manufacturing.operations.as_slice() else {
        panic!("{:?}", projection.manufacturing.operations)
    };
    let GeneralMachiningGeometry::PrismaticStock {
        length_mm,
        cross_section_width_mm,
        cross_section_height_mm,
        ..
    } = &stock.machining
    else {
        panic!("expected timber stock geometry")
    };
    assert_eq!(
        (
            *length_mm,
            *cross_section_width_mm,
            *cross_section_height_mm
        ),
        (1500.0, 150.0, 75.0)
    );
    let GeneralMachiningGeometry::CircularDrill {
        center_mm,
        diameter_mm,
        start_mm,
        end_mm,
        ..
    } = &drill.machining
    else {
        panic!("expected circular drilling geometry")
    };
    // The 10 mm hole is 15 mm now, 75 mm deep from the far end at z = 1500.
    assert_eq!(*diameter_mm, 15.0);
    assert_eq!(*center_mm, [75.0, -37.5]);
    assert_eq!((*start_mm, *end_mm), (-1500.0, -1425.0));
    let export = String::from_utf8(projection.manufacturing_export(&snapshot).unwrap()).unwrap();
    assert!(export.contains(":diameter(15):"), "{export}");
    assert!(!export.contains(":diameter(10):"), "{export}");
}

#[test]
fn an_unevenly_scaled_part_with_a_hole_claims_no_drilling_and_blocks_the_export() {
    let (snapshot, projection) = scaled_drill_projection([1.0, 1.5, 1.0]);
    assert!(
        projection
            .manufacturing
            .operations
            .iter()
            .all(|operation| operation.kind != GeneralManufacturingKind::CircularDrill),
        "{:?}",
        projection.manufacturing.operations
    );
    assert_eq!(projection.manufacturing.unresolved_sources.len(), 1);
    assert_eq!(
        projection.manufacturing_export(&snapshot),
        Err(
            GeneralFabricationError::ExportBlocked(ExportBlock::UndescribedCuts)
                .at_part("Timber with circular drilling")
        )
    );
}

/// Review 2026-10-09 MF-N2/MF-N3: a hidden part is left out of the shown
/// parts' export instead of blocking it, and a production scope makes its
/// parts whether they are shown or hidden.
#[test]
fn a_hidden_part_is_left_out_of_the_shown_parts_and_made_in_a_production_scope() {
    let mut document = circular_drill_document();
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetOccurrenceVisibility {
                id: GRAPH_RIGHT,
                visible: false,
            },
        ]))
        .unwrap();
    let snapshot = document.current();
    let registry = ExactResultRegistry::accept(
        &snapshot,
        [Arc::new(ExactBodyPackage::from(graph_package_for(
            &snapshot,
            "m17-circular-drill-result",
            GRAPH_BOOLEAN,
        )))],
    )
    .unwrap();
    let tolerance = TolerancePolicy::default();
    let report = general_report(&snapshot, &[], tolerance);
    let shown = project_shown(&snapshot, &registry, &[], &report, tolerance).unwrap();
    assert_eq!(shown.bom.rows.len(), 1);
    assert_eq!(
        shown.bom.rows[0].instances,
        [InstancePath::root(GRAPH_LEFT)]
    );
    let btlx = String::from_utf8(shown.btlx_2_3_1_export(&snapshot).unwrap()).unwrap();
    assert!(btlx.contains("Count=\"1\""), "{btlx}");

    let participant = |id| {
        GeneralBodyParticipant::accept_made(&snapshot, &registry, InstancePath::root(id), tolerance)
            .unwrap()
    };
    let cases = vec![
        GeneralClearanceCase::new(participant(GRAPH_LEFT), participant(GRAPH_RIGHT), 10.0).unwrap(),
    ];
    let report = general_report(&snapshot, &cases, tolerance);
    let scope = [GRAPH_LEFT, GRAPH_RIGHT].map(InstancePath::root).into();
    let made =
        project_general_fabrication(&snapshot, &registry, &cases, &report, tolerance, &scope)
            .unwrap();
    assert_eq!(made.bom.rows.len(), 1);
    assert_eq!(made.bom.rows[0].quantity, 2);
    let btlx = String::from_utf8(made.btlx_2_3_1_export(&snapshot).unwrap()).unwrap();
    assert!(btlx.contains("Count=\"2\""), "{btlx}");
}

/// Review 2026-10-18 MF-8: a made part with a body but no fabrication role,
/// or with a role name no fabrication knows, is named instead of being left
/// out of the BOM and every machine file without a word.
#[test]
fn a_made_part_without_a_known_fabrication_role_is_named_not_left_out() {
    let project = |document: &DocumentStore| {
        let snapshot = document.current();
        let registry = ExactResultRegistry::accept(
            &snapshot,
            [Arc::new(ExactBodyPackage::from(graph_package_for(
                &snapshot,
                "m17-circular-drill-result",
                GRAPH_BOOLEAN,
            )))],
        )
        .unwrap();
        let tolerance = TolerancePolicy::default();
        let report = general_report(&snapshot, &[], tolerance);
        project_shown(&snapshot, &registry, &[], &report, tolerance).map(|_| ())
    };

    let mut unclassified = circular_drill_document();
    unclassified
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetOccurrenceClassification {
                occurrence_id: GRAPH_RIGHT,
                dimension_id: FABRICATION_ROLE_DIMENSION,
                category_id: None,
            },
        ]))
        .unwrap();
    assert_eq!(
        project(&unclassified),
        Err(GeneralFabricationError::PartWithoutFabricationRole {
            part: "Occurrence 47".to_owned(),
        })
    );
    // Hiding the part, as for another floor, leaves it out again.
    unclassified
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetOccurrenceVisibility {
                id: GRAPH_RIGHT,
                visible: false,
            },
        ]))
        .unwrap();
    assert_eq!(project(&unclassified), Ok(()));

    let misspelt_category = ClassificationCategoryId(924);
    let mut misspelt = circular_drill_document();
    misspelt
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::UpsertClassificationDimension {
                id: FABRICATION_ROLE_DIMENSION,
                name: FABRICATION_ROLE_DIMENSION_V1.to_owned(),
                categories: vec![
                    (TIMBER_MEMBER_CATEGORY, TIMBER_MEMBER_ROLE_V1.to_owned()),
                    (misspelt_category, "fabrication.timber-membr.v1".to_owned()),
                ],
            },
            CanonicalCommand::SetOccurrenceClassification {
                occurrence_id: GRAPH_RIGHT,
                dimension_id: FABRICATION_ROLE_DIMENSION,
                category_id: Some(misspelt_category),
            },
        ]))
        .unwrap();
    assert_eq!(
        project(&misspelt),
        Err(GeneralFabricationError::UnknownFabricationRole {
            part: "Occurrence 47".to_owned(),
            role: "fabrication.timber-membr.v1".to_owned(),
        })
    );
}

/// Review 2026-10-19 P3: a shown part that is only a sketch has no body, so
/// there is nothing to make of it. It used to be refused as a part with a body
/// but no fabrication role.
#[test]
fn a_shown_sketch_without_a_fabrication_role_is_not_refused() {
    const SKETCH_DEFINITION: DefinitionId = DefinitionId(990);
    const SKETCH_PROFILE: FeatureId = FeatureId(991);
    const SKETCH_OCCURRENCE: OccurrenceId = OccurrenceId(992);
    let mut document = circular_drill_document();
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateDefinition {
                id: SKETCH_DEFINITION,
                name: "Layout sketch".to_owned(),
            },
            CanonicalCommand::CreateFeature {
                id: SKETCH_PROFILE,
                definition_id: SKETCH_DEFINITION,
                name: "outline".to_owned(),
                kind: FeatureKind::polygon(&[[0.0, 0.0], [300.0, 0.0], [300.0, 200.0]]),
            },
            occurrence(SKETCH_OCCURRENCE, SKETCH_DEFINITION, 500.0),
            // One made part needs no clearance case.
            CanonicalCommand::SetOccurrenceVisibility {
                id: GRAPH_RIGHT,
                visible: false,
            },
        ]))
        .unwrap();
    let snapshot = document.current();
    let registry = ExactResultRegistry::accept(
        &snapshot,
        [Arc::new(ExactBodyPackage::from(graph_package_for(
            &snapshot,
            "m17-circular-drill-result",
            GRAPH_BOOLEAN,
        )))],
    )
    .unwrap();
    let tolerance = TolerancePolicy::default();
    let report = general_report(&snapshot, &[], tolerance);
    let shown = project_shown(&snapshot, &registry, &[], &report, tolerance).unwrap();
    assert_eq!(shown.bom.rows.len(), 1);
    assert_eq!(
        shown.bom.rows[0].instances,
        [InstancePath::root(GRAPH_LEFT)]
    );
}

#[test]
fn production_preserves_proper_rotations_and_translations() {
    for linear in [
        [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
        [0.0, -1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0],
        [-1.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 1.0],
    ] {
        for inherited in [false, true] {
            let (snapshot, projection) = transformed_production_fixture(linear, inherited);
            let job = projection.production_job(&snapshot, &[]).unwrap();
            assert_eq!(job["parts"][0]["operations"], job["parts"][1]["operations"]);
            assert_eq!(
                projection
                    .woodwop_mpr_4_0_production_package(&snapshot, Default::default())
                    .unwrap()
                    .len(),
                2
            );
        }
    }
}
/// Review 2026-10-19 MF-15: a part built on site, such as a cast footing, is
/// in the bill of materials and on the drawings but in no machine file. Made
/// a manufactured item, the house's footings went to woodWOP and the job.
#[test]
fn a_site_built_part_is_listed_but_never_machined() {
    const SITE_BUILT_CATEGORY: ClassificationCategoryId = ClassificationCategoryId(924);
    let mut document = circular_drill_document_at([20.0, 15.0]);
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::UpsertClassificationDimension {
                id: FABRICATION_ROLE_DIMENSION,
                name: FABRICATION_ROLE_DIMENSION_V1.to_owned(),
                categories: vec![
                    (TIMBER_MEMBER_CATEGORY, TIMBER_MEMBER_ROLE_V1.to_owned()),
                    (SITE_BUILT_CATEGORY, SITE_BUILT_ITEM_ROLE_V1.to_owned()),
                ],
            },
            CanonicalCommand::SetOccurrenceClassification {
                occurrence_id: GRAPH_RIGHT,
                dimension_id: FABRICATION_ROLE_DIMENSION,
                category_id: Some(SITE_BUILT_CATEGORY),
            },
            // The footing has no production code: the job does not ask for one.
            CanonicalCommand::SetProductionCode {
                instance_path: InstancePath::root(GRAPH_LEFT),
                code: Some("000000000046".into()),
            },
        ]))
        .unwrap();
    let (snapshot, projection) =
        exact_graph_document_fabrication_projection(document, "mf-15-site-built", GRAPH_BOOLEAN);

    assert_eq!(
        projection
            .bom
            .rows
            .iter()
            .map(|row| (row.item_kind, row.instances.clone()))
            .collect::<Vec<_>>(),
        [
            (
                GeneralBomItemKind::Timber,
                vec![InstancePath::root(GRAPH_LEFT)]
            ),
            (
                GeneralBomItemKind::SiteBuilt,
                vec![InstancePath::root(GRAPH_RIGHT)]
            ),
        ]
    );
    let bom = String::from_utf8(projection.bom_export(&snapshot).unwrap()).unwrap();
    assert!(bom.contains("site-built"), "{bom}");
    assert_eq!(projection.drawings.drawings.len(), 2);

    let job = projection.production_job(&snapshot, &[]).unwrap();
    let codes = job["parts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|part| part["code"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(codes, ["000000000046"]);
    assert_eq!(
        projection
            .woodwop_mpr_4_0_production_package(&snapshot, Default::default())
            .unwrap()
            .len(),
        1
    );
    for format in [
        ShopFormat::ProductionJob,
        ShopFormat::Woodwop {
            vertical_pocket_tool: true,
        },
        ShopFormat::Btlx,
    ] {
        assert!(!format.writes(GeneralBomItemKind::SiteBuilt), "{format}");
    }
    assert!(ShopFormat::Drawing.writes(GeneralBomItemKind::SiteBuilt));
}

#[test]
fn the_production_job_stock_frame_is_right_handed_and_the_woodwop_frame() {
    use ketchup_manufacturing::fabrication::production::{HomagWoodwopAdapter, ProductionAdapter};
    // 50 wide, 100 high and 1000 long: sorting the axes by size reverses them.
    let mut document = drilled_stock_document(
        &[[0.0, 0.0], [50.0, 0.0], [50.0, 100.0], [0.0, 100.0]],
        "1000",
        [20.0, 30.0],
    );
    document
        .apply_batch(&CommandBatch::new(
            [(GRAPH_LEFT, "000000000046"), (GRAPH_RIGHT, "000000000047")]
                .map(|(id, code)| CanonicalCommand::SetProductionCode {
                    instance_path: InstancePath::root(id),
                    code: Some(code.to_owned()),
                })
                .into(),
        ))
        .unwrap();
    let (snapshot, projection) =
        exact_graph_document_fabrication_projection(document, "mf-n6-stock-frame", GRAPH_BOOLEAN);
    let homag = HomagWoodwopAdapter {
        options: Default::default(),
    };
    let job = projection.production_job(&snapshot, &[&homag]).unwrap();
    let part = &job["parts"][0];
    assert_eq!(
        part["dimensions_mm"],
        serde_json::json!([1000.0, 100.0, 50.0])
    );
    let vector = |value: &serde_json::Value| -> [f64; 3] {
        std::array::from_fn(|axis| value[axis].as_f64().unwrap())
    };
    let origin = vector(&part["stock_frame"]["origin_mm"]);
    let [x, y, z] = std::array::from_fn(|axis| vector(&part["stock_frame"]["axes"][axis]));
    let handedness = ketchup_geometry::linalg::dot(x, ketchup_geometry::linalg::cross(y, z));
    assert_eq!(handedness, 1.0, "{}", part["stock_frame"]);
    // The hole's entry, in stock-frame coordinates, is where the woodWOP program drills.
    let entry = [20.0, 30.0, 1000.0];
    let [xa, ya, za] = [x, y, z].map(|axis| {
        (0..3)
            .map(|index| (entry[index] - origin[index]) * axis[index])
            .sum::<f64>()
    });
    let mpr = job["outputs"][homag.id()][0]["content"].as_str().unwrap();
    assert!(
        mpr.contains(&format!("XA=\"{xa}\"\r\nYA=\"{ya}\"\r\nZA=\"{za}\"")),
        "XA={xa} YA={ya} ZA={za}\n{mpr}"
    );
}
/// Review 2026-11-01 MF-102: one MPR program machines one cut-list row, so a
/// single program of several parts says how many and where to export them;
/// the package ZIP holds a program and a barcode label per coded piece.
#[test]
fn several_parts_are_counted_for_one_program_and_packaged_one_program_per_piece() {
    // One drilled part in two materials: two cut-list rows.
    let mut document = circular_drill_document_at([20.0, 15.0]);
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::UpsertClassificationDimension {
                id: MATERIAL_DIMENSION,
                name: MATERIAL_DIMENSION_V1.to_owned(),
                categories: vec![
                    (STEEL_MATERIAL_CATEGORY, "C30".to_owned()),
                    (C24_MATERIAL_CATEGORY, "C24".to_owned()),
                ],
            },
            CanonicalCommand::SetOccurrenceClassification {
                occurrence_id: GRAPH_LEFT,
                dimension_id: MATERIAL_DIMENSION,
                category_id: Some(C24_MATERIAL_CATEGORY),
            },
            CanonicalCommand::SetOccurrenceClassification {
                occurrence_id: GRAPH_RIGHT,
                dimension_id: MATERIAL_DIMENSION,
                category_id: Some(STEEL_MATERIAL_CATEGORY),
            },
            CanonicalCommand::SetProductionCode {
                instance_path: InstancePath::root(GRAPH_LEFT),
                code: Some("000000000046".to_owned()),
            },
            CanonicalCommand::SetProductionCode {
                instance_path: InstancePath::root(GRAPH_RIGHT),
                code: Some("000000000047".to_owned()),
            },
        ]))
        .unwrap();
    let (snapshot, projection) =
        exact_graph_document_fabrication_projection(document, "mf-102-rows", GRAPH_BOOLEAN);
    let parts = projection
        .bom
        .rows
        .iter()
        .filter(|row| row.item_kind.is_shop_made())
        .count();
    assert!(parts > 1, "{parts}");
    let refused = projection
        .woodwop_mpr_4_0_drill_export(&snapshot)
        .unwrap_err();
    assert_eq!(
        refused,
        GeneralFabricationError::OneProgramPerPart { parts }
    );
    assert!(refused.to_string().contains(".zip"), "{refused}");
    let package = projection
        .woodwop_mpr_4_0_production_package(&snapshot, Default::default())
        .unwrap();
    assert!(!package.is_empty());
    let zip = projection
        .woodwop_mpr_4_0_production_zip(&snapshot, Default::default())
        .unwrap();
    assert!(zip.starts_with(b"PK\x03\x04"));
    let contains = |needle: &[u8]| zip.windows(needle.len()).any(|window| window == needle);
    for program in &package {
        assert!(contains(format!("{}.mpr", program.program_name).as_bytes()));
        assert!(contains(format!("{}.svg", program.program_name).as_bytes()));
        assert!(contains(&program.mpr));
    }
}

#[test]
fn production_adapters_share_saved_codes_and_are_opt_in() {
    use ketchup_manufacturing::fabrication::production::{HomagWoodwopAdapter, ProductionAdapter};
    let (snapshot, projection) = circular_drill_fabrication_projection();
    let neutral = projection.production_job(&snapshot, &[]).unwrap();
    assert_eq!(neutral["outputs"], serde_json::json!({}));
    assert_eq!(neutral["parts"].as_array().unwrap().len(), 2);
    assert_eq!(
        neutral["parts"][0]["dimensions_mm"],
        serde_json::json!([1000.0, 100.0, 50.0])
    );
    assert_eq!(
        neutral["parts"][0]["operations"][1]["geometry"]["kind"],
        "circular_drill"
    );
    let homag = HomagWoodwopAdapter {
        options: Default::default(),
    };
    let job = projection.production_job(&snapshot, &[&homag]).unwrap();
    for (part, output) in job["parts"]
        .as_array()
        .unwrap()
        .iter()
        .zip(job["outputs"][homag.id()].as_array().unwrap())
    {
        assert_eq!(part["code"], output["code"]);
        assert_eq!(
            output["filename"],
            format!("{}.mpr", part["code"].as_str().unwrap())
        );
    }
    assert!(
        projection
            .production_job(&snapshot, &[&homag, &homag])
            .is_err()
    );
    struct OtherMachine;
    impl ProductionAdapter for OtherMachine {
        fn id(&self) -> &str {
            "other-machine"
        }
        fn render(
            &self,
            _: &GeneralFabricationProjection,
            snapshot: &Snapshot,
        ) -> Result<serde_json::Value, GeneralFabricationError> {
            Ok(
                serde_json::json!({"codes": snapshot.production_codes().map(|(_, code)| code).collect::<Vec<_>>()}),
            )
        }
    }
    let other = projection
        .production_job(&snapshot, &[&OtherMachine])
        .unwrap();
    assert!(other["outputs"].get("homag-woodwop4").is_none());
    assert_eq!(
        other["outputs"]["other-machine"]["codes"][0],
        "000000000046"
    );
    let (missing_snapshot, missing_projection) = exact_graph_document_fabrication_projection(
        circular_drill_document(),
        "m17-circular-drill-result",
        GRAPH_BOOLEAN,
    );
    // A piece without a code is named, not refused as a blocked export.
    assert_eq!(
        missing_projection
            .production_job(&missing_snapshot, &[])
            .err(),
        Some(GeneralFabricationError::PartWithoutProductionCode {
            part: "Timber with circular drilling".to_owned()
        })
    );
    assert!(
        missing_projection
            .woodwop_mpr_4_0_production_package(&missing_snapshot, Default::default())
            .is_err()
    );
    let mut changed = persistence::load(&persistence::save(&snapshot))
        .unwrap()
        .into_editable()
        .ok()
        .unwrap();
    changed
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetProductionCode {
                instance_path: InstancePath::root(GRAPH_LEFT),
                code: Some("ANOTHER-CODE".to_owned()),
            },
        ]))
        .unwrap();
    assert!(projection.production_job(&changed.current(), &[]).is_err());
}

#[test]
fn exact_profile_cut_projects_btl_ready_timber_stock_and_circular_drilling() {
    let (snapshot, projection) = circular_drill_fabrication_projection();
    assert_eq!(projection.manufacturing.operations.len(), 2);

    let stock = &projection.manufacturing.operations[0];
    assert_eq!(stock.kind, GeneralManufacturingKind::Stock);
    let GeneralMachiningGeometry::PrismaticStock {
        frame,
        cross_section,
        start_mm,
        length_axis,
        length_mm,
        cross_section_width_mm,
        cross_section_height_mm,
    } = &stock.machining
    else {
        panic!("expected timber stock geometry")
    };
    assert_eq!(frame.origin_mm, [0.0, 0.0, 0.0]);
    assert_eq!(frame.normal, [0.0, 0.0, 1.0]);
    assert_eq!(cross_section.len(), 4);
    assert_eq!(*start_mm, [0.0, 0.0, 0.0]);
    assert_eq!(*length_axis, [0.0, 0.0, 1.0]);
    assert_eq!(*length_mm, 1000.0);
    assert_eq!(*cross_section_width_mm, 100.0);
    assert_eq!(*cross_section_height_mm, 50.0);

    let drill = &projection.manufacturing.operations[1];
    assert_eq!(drill.kind, GeneralManufacturingKind::CircularDrill);
    let GeneralMachiningGeometry::CircularDrill {
        frame,
        center_mm,
        diameter_mm,
        start_mm,
        end_mm,
        through,
    } = &drill.machining
    else {
        panic!("expected circular drilling geometry")
    };
    // The 50 mm pocket is cut down from the far end (z = 1000), so the drill
    // enters there: the frame turns around and the interval is negative.
    assert_eq!(frame.origin_mm, [0.0, 0.0, 0.0]);
    assert_eq!(frame.normal, [0.0, 0.0, -1.0]);
    assert_eq!(frame.y_axis, [0.0, -1.0, 0.0]);
    assert_eq!(*center_mm, [50.0, -25.0]);
    assert_eq!(*diameter_mm, 10.0);
    assert!(!through);
    assert_eq!((*start_mm, *end_mm), (-1000.0, -950.0));

    let export = String::from_utf8(projection.manufacturing_export(&snapshot).unwrap()).unwrap();
    assert!(export.starts_with("ketchup.general-manufacturing-export.v2\n"));
    assert!(export.contains(
        "machining=timber-stock:frame(0,0,0/1,0,0/0,1,0/0,0,1):section(line(0,0,100,0)|line(100,0,100,50)|line(100,50,0,50)|line(0,50,0,0)):start(0,0,0):axis(0,0,1):length(1000):cross(100,50)"
    ));
    assert!(export.contains(
        "kind=circular-drill;frame=definition-local;inputs=42,43;length_mm=100;width_mm=50;height_mm=1000;machining=circular-drill:frame(0,0,0/1,0,0/0,-1,0/0,0,-1):center(50,-25):diameter(10):interval(-1000,-950)"
    ));
    let mpr =
        String::from_utf8(projection.woodwop_mpr_4_0_drill_export(&snapshot).unwrap()).unwrap();
    assert_woodwop_reads_it_as_jaf_writes_it(&mpr);
    let mpr = mpr.replace("\r\n", "\n");
    assert!(mpr.starts_with("[H\nVERSION=\"4.0\"\n"));
    assert!(mpr.contains(
        "_BSX=1000\n_BSY=100\n_BSZ=50\n<100 \\WerkStck\\\nLA=\"1000\"\nBR=\"100\"\nDI=\"50\"\n"
    ));
    assert!(mpr.contains(
        "<103 \\BohrHoriz\\\nXA=\"1000\"\nYA=\"50\"\nZA=\"25\"\nBM=\"XM\"\nTI=\"50\"\nDU=\"10\"\n"
    ));
    assert_eq!(mpr.matches("<103 \\BohrHoriz\\").count(), 1);
    assert!(mpr.ends_with("!\n"));

    let package = projection
        .woodwop_mpr_4_0_production_package(
            &snapshot,
            ketchup_manufacturing::fabrication::WoodwopMprOptions::default(),
        )
        .unwrap();
    assert_eq!(
        package.len(),
        2,
        "expected one program per physical instance"
    );
    assert_ne!(package[0].program_name, package[1].program_name);
    for program in &package {
        assert_eq!(program.program_name.len(), 12);
        assert!(
            program
                .program_name
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit())
        );
        let mpr = String::from_utf8(program.mpr.clone()).unwrap();
        assert_eq!(program.schema, "ketchup.homag-bhx-production-package.v1");
        assert_woodwop_reads_it_as_jaf_writes_it(&mpr);
        let label = String::from_utf8(program.barcode_svg.clone()).unwrap();
        assert!(label.contains("ketchup.homag-code128-label.v1"));
        assert!(label.contains(&format!(">{}</text>", program.program_name)));
    }

    assert_eq!(
        projection.drawings.drawings[0].machining_operations,
        projection.manufacturing.operations
    );
    let drawing = String::from_utf8(projection.drawing_svg(&snapshot).unwrap()).unwrap();
    assert!(drawing.contains("ketchup.general-drawing-svg.v3"));
    assert!(drawing.contains(&format!(
        "manufacturing={}",
        projection.manufacturing.envelope.result_digest
    )));
    assert!(drawing.contains("data-kind=\"circular-drill\""));
    assert!(drawing.contains("<circle"));
    // Drill centres are given in the drill's own frame, which enters from the
    // far end of the timber.
    assert!(drawing.contains("circular-drill: center=(50, -25) mm, diameter=10 mm, depth=50 mm"));
    assert!(drawing.contains("overall: x=100 mm, y=50 mm, z=1000 mm"));

    let mut tampered_drawing = projection.clone();
    let GeneralMachiningGeometry::CircularDrill { diameter_mm, .. } =
        &mut tampered_drawing.drawings.drawings[0].machining_operations[1].machining
    else {
        unreachable!()
    };
    *diameter_mm = 12.0;
    assert_eq!(
        tampered_drawing.drawing_svg(&snapshot),
        Err(GeneralFabricationError::ExportBlocked(
            ExportBlock::ResultMismatch
        ))
    );

    let mut tampered = projection.clone();
    let GeneralMachiningGeometry::CircularDrill { diameter_mm, .. } =
        &mut tampered.manufacturing.operations[1].machining
    else {
        unreachable!()
    };
    *diameter_mm = 12.0;
    assert_eq!(
        tampered.manufacturing_export(&snapshot),
        Err(GeneralFabricationError::ExportBlocked(
            ExportBlock::ResultMismatch
        ))
    );
    assert_eq!(
        tampered.drawing_svg(&snapshot),
        Err(GeneralFabricationError::ExportBlocked(
            ExportBlock::ResultMismatch
        ))
    );

    let mut sub_text_precision_tamper = projection.clone();
    let GeneralMachiningGeometry::CircularDrill { diameter_mm, .. } =
        &mut sub_text_precision_tamper.manufacturing.operations[1].machining
    else {
        unreachable!()
    };
    *diameter_mm += 1.0e-10;
    assert_eq!(
        sub_text_precision_tamper.manufacturing_export(&snapshot),
        Err(GeneralFabricationError::ExportBlocked(
            ExportBlock::ResultMismatch
        ))
    );
}

/// The drilled timbers, coded for woodWOP, with an M12 thread in the hole.
fn tapped_drill_fabrication_projection() -> (Snapshot, GeneralFabricationProjection) {
    let mut document = tap_drill_document();
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetProductionCode {
                instance_path: InstancePath::root(GRAPH_LEFT),
                code: Some("000000000046".to_owned()),
            },
            CanonicalCommand::SetProductionCode {
                instance_path: InstancePath::root(GRAPH_RIGHT),
                code: Some("000000000047".to_owned()),
            },
            CanonicalCommand::SetHoleThread {
                id: GRAPH_BOOLEAN,
                thread: Some(HoleThread {
                    size: "M12".to_owned(),
                    pitch_mm: 1.75,
                    depth_mm: 40.0,
                    modeled: None,
                }),
            },
        ]))
        .unwrap();
    exact_graph_document_fabrication_projection(
        document,
        "m17-circular-drill-result",
        GRAPH_BOOLEAN,
    )
}

#[test]
fn a_tapped_hole_takes_its_thread_into_btlx_the_production_job_and_the_drawing_and_woodwop_refuses_it()
 {
    let (snapshot, projection) = tapped_drill_fabrication_projection();
    let drill = &projection.manufacturing.operations[1];
    assert_eq!(drill.kind, GeneralManufacturingKind::CircularDrill);
    assert_eq!(
        drill.thread.as_ref().map(HoleThread::label),
        Some("M12×1.75 depth 40".to_owned())
    );

    let job = projection.production_job(&snapshot, &[]).unwrap();
    for part in job["parts"].as_array().unwrap() {
        let operation = &part["operations"][1];
        assert_eq!(operation["kind"], "circular-drill");
        assert_eq!(
            operation["thread"],
            serde_json::json!({"size": "M12", "pitch_mm": 1.75, "depth_mm": 40.0})
        );
    }

    let btlx = String::from_utf8(projection.btlx_2_3_1_export(&snapshot).unwrap()).unwrap();
    assert_btlx_golden(btlx.as_bytes(), "tapped-drilling-2.3.1.btlx");
    assert_eq!(
        btlx.matches("<UserAttribute Name=\"ThreadSize\" Value=\"M12\"/>")
            .count(),
        1
    );
    assert!(btlx.contains("<UserAttribute Name=\"ThreadPitch\" Value=\"1.75\" Type=\"real\"/>"));
    assert!(btlx.contains("<UserAttribute Name=\"ThreadDepth\" Value=\"40\" Type=\"real\"/>"));
    assert!(btlx.contains("Name=\"Ketchup tapped drilling\" Comment=\"M12×1.75 depth 40\""));
    // BTLx has no tapping processing: its support report says the thread may be lost.
    let loss = projection.btlx_loss_report(&snapshot).unwrap();
    assert!(
        loss.starts_with("tapped_drillings=1\nthread_loss=BTLx 2.3.1 has no tapping processing;"),
        "{loss}"
    );
    assert!(
        loss.ends_with(": Timber with circular drilling: M12×1.75 depth 40\nunmade_pin_holes=0\n"),
        "{loss}"
    );

    let export = String::from_utf8(projection.manufacturing_export(&snapshot).unwrap()).unwrap();
    assert!(export.contains(":interval(-1000,-950):through(false);result_fingerprint=m17-circular-drill-result;thread=M12×1.75 depth 40\n"), "{export}");
    let drawing = String::from_utf8(projection.drawing_svg(&snapshot).unwrap()).unwrap();
    assert!(
        drawing.contains("depth=50 mm, thread M12×1.75 depth 40</text>"),
        "{drawing}"
    );

    let refused = Some(cannot_carry(
        ShopFormat::Woodwop {
            vertical_pocket_tool: false,
        },
        "Timber with circular drilling",
        ShopElement::Thread("M12×1.75 depth 40".to_owned()),
    ));
    assert_eq!(
        projection.woodwop_mpr_4_0_drill_export(&snapshot).err(),
        refused
    );
    assert_eq!(
        projection
            .woodwop_mpr_4_0_setup_a_programs(&snapshot, Default::default())
            .err(),
        refused
    );
}

/// `document` with the production codes of both its timbers.
fn coded(mut document: DocumentStore) -> Snapshot {
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetProductionCode {
                instance_path: InstancePath::root(GRAPH_LEFT),
                code: Some("000000000046".to_owned()),
            },
            CanonicalCommand::SetProductionCode {
                instance_path: InstancePath::root(GRAPH_RIGHT),
                code: Some("000000000047".to_owned()),
            },
        ]))
        .unwrap();
    document.current()
}

fn m12(pitch_mm: f64, depth_mm: f64) -> HoleThread {
    HoleThread {
        size: "M12".to_owned(),
        pitch_mm,
        depth_mm,
        modeled: None,
    }
}

/// A thread its hole does not take is refused when it is set: the size and
/// its coarse pitch, the tap drill and no deeper than the blind cut runs.
/// Whether the tap's runout fits below a thread in a blind cut, the export
/// tells on the exact body.
#[test]
fn a_thread_the_hole_does_not_take_is_refused_when_it_is_set() {
    let set = |document: &mut DocumentStore, thread: HoleThread| {
        document
            .apply_batch(&CommandBatch::new(vec![CanonicalCommand::SetHoleThread {
                id: GRAPH_BOOLEAN,
                thread: Some(thread),
            }]))
            .err()
    };
    let refused = |mismatch| {
        Some(
            ketchup_model::document::CanonicalError::HoleThreadMismatch {
                id: GRAPH_BOOLEAN,
                mismatch,
            },
        )
    };
    let mut ten = circular_drill_document();
    assert_eq!(
        set(&mut ten, m12(1.75, 40.0)),
        refused(TappedHoleMismatch::Drill {
            tap_drill_mm: 10.2,
            hole_diameter_mm: 10.0,
        })
    );
    let mut tap_drill = tap_drill_document();
    for (thread, mismatch) in [
        (
            m12(1.5, 40.0),
            TappedHoleMismatch::Pitch {
                coarse_pitch_mm: 1.75,
            },
        ),
        (
            HoleThread {
                size: "M11".to_owned(),
                ..m12(1.75, 40.0)
            },
            TappedHoleMismatch::UnknownSize,
        ),
        (
            m12(1.75, 55.0),
            TappedHoleMismatch::TooDeep {
                deepest_thread_mm: 50.0,
                hole_depth_mm: 50.0,
            },
        ),
    ] {
        assert_eq!(set(&mut tap_drill, thread), refused(mismatch));
    }
    assert_eq!(tap_drill.current().hole_threads().count(), 0);
    assert_eq!(set(&mut tap_drill, m12(1.75, 40.0)), None);
    assert_eq!(tap_drill.current().hole_threads().count(), 1);
}

/// A thread recorded on a hole that does not take it (in a file from before
/// the rule, or left from before the hole changed) is refused by name wherever
/// it would reach the shop: machine files, the production job and the drawing.
#[test]
fn a_hole_that_does_not_take_its_thread_is_refused_by_name_at_every_export() {
    for (document, thread, mismatch) in [
        // The 10 mm hole is not the M12 tap drill.
        (
            coded(circular_drill_document()),
            m12(1.75, 40.0),
            TappedHoleMismatch::Drill {
                tap_drill_mm: 10.2,
                hole_diameter_mm: 10.0,
            },
        ),
        // A 50 mm blind hole leaves the tap 8.3 mm below a 41.7 mm thread.
        (
            coded(tap_drill_document()),
            m12(1.75, 45.0),
            TappedHoleMismatch::TooDeep {
                deepest_thread_mm: 50.0 - 8.3,
                hole_depth_mm: 50.0,
            },
        ),
        // M12 is coarse 1.75; an older file recorded another pitch.
        (
            coded(tap_drill_document()),
            m12(1.5, 40.0),
            TappedHoleMismatch::Pitch {
                coarse_pitch_mm: 1.75,
            },
        ),
    ] {
        let label = thread.label();
        let (snapshot, projection) = exact_graph_document_fabrication_projection(
            ketchup_model::testing::with_recorded_hole_thread(&document, GRAPH_BOOLEAN, thread),
            "m17-circular-drill-result",
            GRAPH_BOOLEAN,
        );
        let refused = GeneralFabricationError::TappedHoleInvalid {
            part: "Timber with circular drilling".to_owned(),
            thread: label.clone(),
            mismatch,
        };
        assert_eq!(
            projection.manufacturing_export(&snapshot).err(),
            Some(refused.clone()),
            "{label}"
        );
        assert_eq!(
            projection.btlx_2_3_1_export(&snapshot).err(),
            Some(refused.clone())
        );
        assert_eq!(
            projection.production_job(&snapshot, &[]).err(),
            Some(refused.clone())
        );
        assert_eq!(projection.drawing_svg(&snapshot).err(), Some(refused));
    }
}

#[test]
fn circular_through_all_survives_reopen_but_never_exports_boolean_padding_as_machine_depth() {
    let mut document = circular_drill_document();
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::DeleteFeature { id: GRAPH_BOOLEAN },
            CanonicalCommand::CreateFeature {
                id: GRAPH_BOOLEAN,
                definition_id: GRAPH_DEFINITION,
                name: "Through bore".into(),
                kind: FeatureKind::through_cut(GRAPH_BASE_BODY, GRAPH_TOOL_PROFILE),
            },
            CanonicalCommand::SetProductionCode {
                instance_path: InstancePath::root(GRAPH_LEFT),
                code: Some("000000000046".to_owned()),
            },
            CanonicalCommand::SetProductionCode {
                instance_path: InstancePath::root(GRAPH_RIGHT),
                code: Some("000000000047".to_owned()),
            },
        ]))
        .unwrap();
    let saved = persistence::save(&document.current());
    let reopened = persistence::load(&saved)
        .unwrap()
        .into_editable()
        .ok()
        .unwrap();
    for document in [document, reopened] {
        let (snapshot, projection) = exact_graph_document_fabrication_projection(
            document,
            "through-drill-result",
            GRAPH_BOOLEAN,
        );
        let drill = &projection.manufacturing.operations[1].machining;
        let GeneralMachiningGeometry::CircularDrill {
            through,
            start_mm,
            end_mm,
            ..
        } = drill
        else {
            panic!("expected circular drilling")
        };
        assert!(*through);
        assert!(
            *start_mm < 0.0 && *end_mm > 1000.0,
            "Boolean cutter is padded"
        );
        assert_eq!(serde_json::to_value(drill).unwrap()["through"], true);
        let neutral =
            String::from_utf8(projection.manufacturing_export(&snapshot).unwrap()).unwrap();
        assert!(neutral.contains("through(true)"));
        let drawing = String::from_utf8(projection.drawing_svg(&snapshot).unwrap()).unwrap();
        assert!(drawing.contains("through-all (Boolean cutter interval, not machine depth)"));
        assert_eq!(projection.production_job(&snapshot, &[]).err(), None);
        // BTLx drills the hole through the 1000 mm the bore runs in the stock,
        // not the padded cutter (review 2026-10-19 MF-17). The through cut
        // enters the end the blind drilling leaves by.
        let btlx = projection.btlx_2_3_1_export(&snapshot).unwrap();
        // A golden, so tests/test_btlx_schema.py checks DepthLimited no
        // against the XSD (review 2026-10-24 MF-25).
        assert_btlx_golden(&btlx, "through-drilling-2.3.1.btlx");
        let blind_golden = include_str!("fixtures/btlx/circular-drilling-2.3.1.btlx");
        assert_eq!(
            String::from_utf8(btlx.clone()).unwrap(),
            blind_golden
                .replace(
                    "<ReferencePoint X=\"1000\" Y=\"0\" Z=\"0\"/>",
                    "<ReferencePoint X=\"0\" Y=\"0\" Z=\"0\"/>"
                )
                .replace(
                    "<YVector X=\"0\" Y=\"0\" Z=\"-1\"/>",
                    "<YVector X=\"0\" Y=\"0\" Z=\"1\"/>"
                )
                .replace("<StartY>-25</StartY>", "<StartY>25</StartY>")
                .replace(
                    "<DepthLimited>yes</DepthLimited>",
                    "<DepthLimited>no</DepthLimited>"
                )
                .replace("<Depth>50</Depth>", "<Depth>1000</Depth>")
        );
        // Review 2026-11-08 MF-240: the Ø10 hole cut through all is milled
        // through when the largest drill is Ø8, as a blind one is, and the
        // support report says so.
        assert!(
            projection
                .btlx_drill_report(&snapshot, Some(10.0))
                .ends_with("largest_drill_mm=10\nround_holes_milled=0\n")
        );
        let past_drill = BtlxExportOptions {
            largest_drill_mm: Some(8.0),
            ..BtlxExportOptions::default()
        };
        let milled = String::from_utf8(
            projection
                .btlx_2_3_1_export_with_options(&snapshot, past_drill)
                .unwrap(),
        )
        .unwrap();
        assert!(
            !milled.contains("<Drilling") && milled.contains("DepthBounded=\"no\""),
            "{milled}"
        );
        assert_eq!(
            projection.btlx_drill_report(&snapshot, Some(8.0)),
            "largest_drill_mm=8\nround_holes_milled=1\nmilled_round_holes=Timber with circular drilling Ø10\n"
        );
        // Review 2026-10-17 P3: the capability table names the through hole
        // the machine files refuse, rather than a generic block.
        let part = "Timber with circular drilling";
        let refused = |format| Some(cannot_carry(format, part, ShopElement::ThroughHole));
        let woodwop = ShopFormat::Woodwop {
            vertical_pocket_tool: false,
        };
        assert_eq!(
            projection.woodwop_mpr_4_0_drill_export(&snapshot).err(),
            refused(woodwop)
        );
        assert_eq!(
            projection
                .woodwop_mpr_4_0_production_package(&snapshot, Default::default())
                .err(),
            refused(woodwop)
        );
        for format in [ShopFormat::Btlx, woodwop] {
            assert_eq!(
                carriage(
                    format,
                    &ShopElement::Operation(GeneralManufacturingKind::CircularDrill)
                ),
                Carriage::Carries
            );
        }
        let mut tampered = projection;
        let GeneralMachiningGeometry::CircularDrill { through, .. } =
            &mut tampered.manufacturing.operations[1].machining
        else {
            panic!("expected circular drilling")
        };
        *through = false;
        assert_eq!(
            tampered.btlx_2_3_1_export(&snapshot),
            Err(GeneralFabricationError::ExportBlocked(
                ExportBlock::ResultMismatch
            ))
        );
    }
}

#[test]
fn blind_drilling_at_or_beyond_stock_depth_is_drilled_through_after_reopen() {
    use ketchup_geometry::sketch::{
        CutStart, FeatureDirection, FeatureExtent, PadOperation, PadProfile, PadSpec,
    };
    for depth in ["50", "1000", "1022"] {
        let mut document = circular_drill_document();
        if depth != "50" {
            document
                .apply_batch(&CommandBatch::new(vec![
                    CanonicalCommand::DeleteFeature { id: GRAPH_BOOLEAN },
                    CanonicalCommand::CreateFeature {
                        id: GRAPH_BOOLEAN,
                        definition_id: GRAPH_DEFINITION,
                        name: "Numeric blind drilling".into(),
                        kind: FeatureKind::Pad(PadSpec {
                            profile: PadProfile::Feature(GRAPH_TOOL_PROFILE),
                            direction: FeatureDirection::AlongNormal,
                            extent: FeatureExtent::Blind(Dimension::from_decimal(depth).unwrap()),
                            operation: PadOperation::Cut {
                                target: GRAPH_BASE_BODY,
                                start: CutStart::ProfilePlane,
                            },
                        }),
                    },
                ]))
                .unwrap();
        }
        let reopened = persistence::load(&persistence::save(&document.current()))
            .unwrap()
            .into_editable()
            .ok()
            .unwrap();
        for document in [document, reopened] {
            let (snapshot, projection) = exact_graph_document_fabrication_projection(
                document,
                "blind-depth-result",
                GRAPH_BOOLEAN,
            );
            let GeneralMachiningGeometry::CircularDrill {
                through,
                start_mm,
                end_mm,
                ..
            } = &projection.manufacturing.operations[1].machining
            else {
                panic!("expected preserved blind drilling")
            };
            assert!(!through);
            assert_eq!(end_mm - start_mm, depth.parse::<f64>().unwrap());
            let export = String::from_utf8(projection.btlx_2_3_1_export(&snapshot).unwrap());
            if depth == "50" {
                assert_btlx_golden(export.unwrap().as_bytes(), "circular-drilling-2.3.1.btlx");
            } else {
                // Reaching the far face, the hole is drilled through the 1000 mm
                // stock, however deep the cut (review 2026-10-19 MF-17).
                let export = export.unwrap();
                assert!(
                    export.contains("<DepthLimited>no</DepthLimited>"),
                    "{export}"
                );
                assert!(export.contains("<Depth>1000</Depth>"), "{export}");
                // woodWOP drills only holes that stop inside the part; one as
                // deep as the part is refused by name (review 2026-10-31 P3 MF).
                let woodwop = ShopFormat::Woodwop {
                    vertical_pocket_tool: false,
                };
                let refused = Some(cannot_carry(
                    woodwop,
                    "Timber with circular drilling",
                    ShopElement::HoleToFarFace,
                ));
                assert_eq!(
                    projection.woodwop_mpr_4_0_drill_export(&snapshot).err(),
                    refused
                );
                assert_eq!(
                    projection
                        .woodwop_mpr_4_0_production_package(&snapshot, Default::default())
                        .err(),
                    refused
                );
                assert_eq!(
                    projection.admit(&snapshot, ShopFormat::Btlx),
                    Ok(Vec::new())
                );
            }
        }
    }
}

#[test]
fn circular_boolean_tools_are_not_promoted_to_manufacturing_drilling() {
    let mut document = circular_drill_document();
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::DeleteFeature { id: GRAPH_BOOLEAN },
            CanonicalCommand::CreateFeature {
                id: GRAPH_TOOL_BODY,
                definition_id: GRAPH_DEFINITION,
                name: "Circular Boolean tool".into(),
                kind: FeatureKind::extrusion(
                    GRAPH_TOOL_PROFILE,
                    Dimension::from_decimal("1000").unwrap(),
                ),
            },
            CanonicalCommand::CreateFeature {
                id: GRAPH_BOOLEAN,
                definition_id: GRAPH_DEFINITION,
                name: "Boolean removal".into(),
                kind: FeatureKind::Boolean {
                    operation: BooleanOperation::Cut,
                    target: GRAPH_BASE_BODY,
                    tool: GRAPH_TOOL_BODY,
                },
            },
        ]))
        .unwrap();
    let (snapshot, projection) = exact_graph_document_fabrication_projection(
        document,
        "boolean-drill-result",
        GRAPH_BOOLEAN,
    );
    assert!(projection.manufacturing.operations.is_empty());
    assert_eq!(projection.manufacturing.unresolved_sources.len(), 1);
    assert_eq!(
        projection.manufacturing_export(&snapshot),
        Err(
            GeneralFabricationError::ExportBlocked(ExportBlock::UndescribedCuts)
                .at_part("Timber with circular drilling")
        )
    );
    assert_eq!(
        projection.btlx_2_3_1_export(&snapshot),
        Err(
            GeneralFabricationError::ExportBlocked(ExportBlock::UndescribedCuts)
                .at_part("Timber with circular drilling")
        )
    );
    assert_eq!(
        projection.woodwop_mpr_4_0_drill_export(&snapshot),
        Err(
            GeneralFabricationError::ExportBlocked(ExportBlock::UndescribedCuts)
                .at_part("Timber with circular drilling")
        )
    );
}

#[test]
fn unsupported_or_unverified_exact_graph_manufacturing_fails_closed_atomically() {
    for operation in [
        BooleanOperation::Union,
        BooleanOperation::Intersect,
        BooleanOperation::Split,
    ] {
        let (snapshot, projection) =
            graph_fabrication_projection(operation, true, "m17-graph-result");
        assert_eq!(projection.bom.rows.len(), 1);
        assert_eq!(projection.drawings.drawings.len(), 1);
        assert!(projection.bom_export(&snapshot).is_ok());
        assert!(projection.drawing_svg(&snapshot).is_ok());
        assert_eq!(
            projection.manufacturing.envelope.status,
            ProjectionStatus::Incomplete
        );
        assert!(projection.manufacturing.operations.is_empty());
        assert_eq!(projection.manufacturing.unresolved_sources.len(), 1);
        assert_eq!(
            projection.manufacturing_export(&snapshot),
            Err(
                GeneralFabricationError::ExportBlocked(ExportBlock::UndescribedCuts)
                    .at_part("Graph fabrication")
            )
        );
    }

    let (snapshot, projection) =
        graph_fabrication_projection(BooleanOperation::Cut, false, "m17-graph-result");
    assert!(matches!(
        projection.bom.rows[0].source,
        GeneralBodySource::CanonicalExactGraph { .. }
    ));
    assert!(projection.manufacturing.operations.is_empty());
    assert_eq!(projection.manufacturing.unresolved_sources.len(), 1);
    assert_eq!(
        projection.manufacturing_export(&snapshot),
        Err(
            GeneralFabricationError::ExportBlocked(ExportBlock::NotExactBody)
                .at_part("Graph fabrication")
        )
    );

    let (snapshot, projection) = graph_fabrication_projection(
        BooleanOperation::Cut,
        true,
        "safe\noperation=forged;kind=stock",
    );
    assert_eq!(
        projection.manufacturing.envelope.status,
        ProjectionStatus::Incomplete
    );
    assert!(projection.manufacturing.operations.is_empty());
    assert_eq!(projection.manufacturing.unresolved_sources.len(), 1);
    assert_eq!(
        projection.manufacturing_export(&snapshot),
        Err(
            GeneralFabricationError::ExportBlocked(ExportBlock::UndescribedCuts)
                .at_part("Graph fabrication")
        )
    );
}

/// Review 2026-10-31 MF-80: a manufactured item whose cuts cannot be described
/// lost all its machining while the drawing printed its outline as if it had
/// none and the job refused it without a name. Its drawing now says the
/// machining is not described, and the machine files refuse the part by name.
#[test]
fn a_manufactured_part_with_undescribed_machining_is_never_shown_as_fully_machined() {
    let mut document = graph_boolean_document(BooleanOperation::Union);
    let mut commands = vec![CanonicalCommand::UpsertClassificationDimension {
        id: FABRICATION_ROLE_DIMENSION,
        name: FABRICATION_ROLE_DIMENSION_V1.to_owned(),
        categories: vec![
            (TIMBER_MEMBER_CATEGORY, TIMBER_MEMBER_ROLE_V1.to_owned()),
            (
                MANUFACTURED_ITEM_CATEGORY,
                MANUFACTURED_ITEM_ROLE_V1.to_owned(),
            ),
        ],
    }];
    for (occurrence_id, code) in [(GRAPH_LEFT, "000000000046"), (GRAPH_RIGHT, "000000000047")] {
        commands.push(CanonicalCommand::SetOccurrenceClassification {
            occurrence_id,
            dimension_id: FABRICATION_ROLE_DIMENSION,
            category_id: Some(MANUFACTURED_ITEM_CATEGORY),
        });
        commands.push(CanonicalCommand::SetProductionCode {
            instance_path: InstancePath::root(occurrence_id),
            code: Some(code.to_owned()),
        });
    }
    document.apply_batch(&CommandBatch::new(commands)).unwrap();
    let (snapshot, projection) =
        graph_document_fabrication_projection(document, true, "mf-80-graph-result");
    assert_eq!(
        projection.bom.rows[0].item_kind,
        GeneralBomItemKind::Manufactured
    );
    assert!(projection.manufacturing.operations.is_empty());
    assert_eq!(projection.manufacturing.undescribed_sources.len(), 1);

    let drawing = String::from_utf8(projection.drawing_svg(&snapshot).unwrap()).unwrap();
    assert!(
        drawing.contains("machining not described"),
        "the drawing must not pass for the whole part: {drawing}"
    );
    let refused = |format| {
        cannot_carry(
            format,
            "Graph fabrication",
            ShopElement::UndescribedMachining,
        )
    };
    assert_eq!(
        projection.production_job(&snapshot, &[]).err(),
        Some(refused(ShopFormat::ProductionJob))
    );
    let woodwop = ShopFormat::Woodwop {
        vertical_pocket_tool: true,
    };
    assert_eq!(
        projection
            .woodwop_mpr_4_0_production_package(
                &snapshot,
                ketchup_manufacturing::fabrication::WoodwopMprOptions {
                    vertical_pocket_tool_number: Some(1),
                },
            )
            .err(),
        Some(refused(woodwop))
    );
}

#[test]
fn canonical_mesh_keeps_bom_and_drawings_but_blocks_manufacturing_export() {
    let document = mixed_document();
    let snapshot = document.current();
    let package = exact_package(&snapshot);
    let registry = ExactResultRegistry::accept(&snapshot, [Arc::new(package)]).unwrap();
    let tolerance = TolerancePolicy::default();
    let exact_left = GeneralBodyParticipant::accept(
        &snapshot,
        &registry,
        InstancePath::root(EXACT_LEFT),
        tolerance,
    )
    .unwrap();
    let exact_right = GeneralBodyParticipant::accept(
        &snapshot,
        &registry,
        InstancePath::root(EXACT_RIGHT),
        tolerance,
    )
    .unwrap();
    let mesh_clear = GeneralBodyParticipant::accept(
        &snapshot,
        &registry,
        InstancePath::root(MESH_CLEAR),
        tolerance,
    )
    .unwrap();
    let mesh_colliding = GeneralBodyParticipant::accept(
        &snapshot,
        &registry,
        InstancePath::root(MESH_COLLIDING),
        tolerance,
    )
    .unwrap();
    let cases = vec![
        GeneralClearanceCase::new(exact_left.clone(), exact_right.clone(), 10.0).unwrap(),
        GeneralClearanceCase::new(exact_right, mesh_clear, 10.0).unwrap(),
        GeneralClearanceCase::new(exact_left, mesh_colliding, 30.0).unwrap(),
    ];
    let report = general_report(&snapshot, &cases, tolerance);
    assert_eq!(report.state, ValidationState::Passed);

    let projection = project_shown(&snapshot, &registry, &cases, &report, tolerance).unwrap();
    assert_eq!(projection.bom.rows.len(), 2);
    assert_eq!(projection.bom.evidence_counts.exact, 2);
    assert_eq!(projection.bom.evidence_counts.tolerant, 2);
    assert_eq!(projection.drawings.drawings.len(), 2);
    assert!(projection.bom_export(&snapshot).is_ok());
    assert!(projection.drawing_svg(&snapshot).is_ok());
    assert_eq!(
        projection.manufacturing.envelope.status,
        ProjectionStatus::Incomplete
    );
    assert_eq!(projection.manufacturing.operations.len(), 1);
    assert_eq!(projection.manufacturing.unresolved_sources.len(), 1);
    assert_eq!(
        projection.manufacturing_export(&snapshot),
        Err(
            GeneralFabricationError::ExportBlocked(ExportBlock::NotExactBody)
                .at_part("Canonical mesh")
        )
    );
}

/// Review 2026-11-04 r19 P3: a blocked export says why it is blocked, instead
/// of one text for every cause ("incomplete, stale, invalid, or lacks
/// manufacturing semantics"), and a scope or package with nothing in it is not
/// told that the document "contains no supported visible body geometry".
#[test]
fn a_blocked_export_says_why_it_is_blocked() {
    let refusal =
        |result: Result<Vec<u8>, GeneralFabricationError>| result.unwrap_err().to_string();
    let document = straight_timber_document();
    let snapshot = document.current();
    let straight = exact_document_fabrication_projection(&document).unwrap();
    let (machined_snapshot, machined) = circular_drill_fabrication_projection();

    // Made from another state of the document.
    let message = refusal(straight.bom_export(&machined_snapshot));
    assert!(
        message.contains("was made from another state of the document")
            && message.contains("evaluate the model again"),
        "{message}"
    );
    // A result that no longer matches what the projection records.
    let mut tampered = machined.clone();
    tampered.bom.rows[0].quantity = 3;
    let message = refusal(tampered.btlx_2_3_1_export(&machined_snapshot));
    assert!(
        message.contains("no longer matches the model it was made from"),
        "{message}"
    );

    // A part whose drilling could not be described names the part and that cause.
    let (scaled_snapshot, scaled) = scaled_drill_projection([1.0, 1.5, 1.0]);
    let message = refusal(scaled.manufacturing_export(&scaled_snapshot));
    assert!(
        message.contains("part \"Timber with circular drilling\"")
            && message.contains("could not be described as machining")
            && !message.contains("stock is not a rectangular box"),
        "{message}"
    );

    // Nothing in the production scope to make.
    let registry =
        ExactResultRegistry::accept(&snapshot, [Arc::new(exact_package(&snapshot))]).unwrap();
    let tolerance = TolerancePolicy::default();
    let report = general_report(&snapshot, &[], tolerance);
    let message = project_general_fabrication(
        &snapshot,
        &registry,
        &[],
        &report,
        tolerance,
        &Default::default(),
    )
    .unwrap_err()
    .to_string();
    assert!(
        message.contains("no part to make") && !message.contains("supported visible body geometry"),
        "{message}"
    );

    // A package of parts none of which is drilled or pocketed has no program.
    let message = straight
        .woodwop_mpr_4_0_production_package(&snapshot, Default::default())
        .unwrap_err()
        .to_string();
    assert!(
        message.contains("no piece to program")
            && !message.contains("supported visible body geometry"),
        "{message}"
    );
}

#[test]
fn canonical_space_and_rule_clearance_round_trip_and_fail_closed_when_slot_is_lost() {
    let tolerance = TolerancePolicy::default();
    let slot = SlotSegment::new(SPACE_RULE, "clearances", "door-swing").unwrap();
    let identity =
        DerivedIdentity::new(SPACE_RULE, SlotPath::new(vec![slot.clone()]).unwrap()).unwrap();
    let mut document = exact_only_document();
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateRuleNode {
                id: SPACE_RULE,
                name: "clearance rule".to_owned(),
                expression: "1".to_owned(),
                input_ports: vec![],
                output_ports: vec![PortSpec::number("clearances").unwrap()],
                outputs: vec![RuleOutput::new(slot, vec![]).unwrap()],
                override_parameters: vec![],
            },
            CanonicalCommand::UpsertSpace(
                CanonicalSpace::new(
                    SPACE_LEFT,
                    "bedroom",
                    Aabb::bounded_volume([-5.0, -5.0, -5.0], [15.0, 15.0, 15.0]).unwrap(),
                    vec![SPACE_RIGHT],
                    vec![SPACE_RIGHT],
                )
                .unwrap(),
            ),
            CanonicalCommand::UpsertSpace(
                CanonicalSpace::new(
                    SPACE_RIGHT,
                    "corridor",
                    Aabb::bounded_volume([15.0, -5.0, -5.0], [35.0, 15.0, 15.0]).unwrap(),
                    vec![SPACE_LEFT],
                    vec![],
                )
                .unwrap(),
            ),
            CanonicalCommand::UpsertClearanceVolume(
                CanonicalClearanceVolume::new(
                    CLEARANCE,
                    ClearanceOwner::Space(SPACE_RIGHT),
                    "door swing",
                    Aabb::bounded_volume([19.0, 0.0, 0.0], [31.0, 10.0, 10.0]).unwrap(),
                    tolerance,
                    ClearanceSeverity::Required,
                    Some(identity),
                )
                .unwrap(),
            ),
        ]))
        .unwrap();
    let snapshot = document.current();
    let registry =
        ExactResultRegistry::accept(&snapshot, [Arc::new(exact_package(&snapshot))]).unwrap();
    let result = validate_clearance_occupancy(
        &snapshot,
        &registry,
        CLEARANCE,
        [
            InstancePath::root(EXACT_RIGHT),
            InstancePath::root(EXACT_LEFT),
        ],
    )
    .unwrap();
    assert_eq!(result.occupants, vec![InstancePath::root(EXACT_RIGHT)]);
    assert_eq!(
        result.evidence_counts,
        EvidenceCounts {
            exact: 2,
            tolerant: 0,
        }
    );

    let saved_digest = snapshot.canonical_digest();
    let reopened = persistence::load(&persistence::save(&snapshot)).unwrap();
    assert_eq!(reopened.source_schema(), persistence::OLDEST_WRITTEN_SCHEMA);
    assert_eq!(reopened.snapshot().canonical_digest(), saved_digest);
    assert_eq!(
        reopened.snapshot().space(SPACE_LEFT).unwrap().purpose(),
        "bedroom"
    );
    assert_eq!(
        reopened
            .snapshot()
            .clearance_volume(CLEARANCE)
            .unwrap()
            .derived_from(),
        snapshot.clearance_volume(CLEARANCE).unwrap().derived_from()
    );

    document
        .apply_batch(&CommandBatch::new(vec![CanonicalCommand::SetRuleOutputs {
            id: SPACE_RULE,
            outputs: vec![
                RuleOutput::new(
                    SlotSegment::new(SPACE_RULE, "clearances", "window-swing").unwrap(),
                    vec![],
                )
                .unwrap(),
            ],
        }]))
        .unwrap();
    assert_eq!(
        validate_clearance_occupancy(
            &document.current(),
            &registry,
            CLEARANCE,
            [InstancePath::root(EXACT_RIGHT)],
        ),
        Err(ClearanceValidationError::UnresolvedDerivedIdentity)
    );

    let mut invalid = DocumentStore::new();
    let before = invalid.current();
    let asymmetric = CanonicalSpace::new(
        SPACE_LEFT,
        "invalid",
        Aabb::bounded_volume([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]).unwrap(),
        vec![SPACE_RIGHT],
        vec![],
    )
    .unwrap();
    assert!(
        invalid
            .apply_batch(&CommandBatch::new(vec![CanonicalCommand::UpsertSpace(
                asymmetric,
            )]))
            .is_err()
    );
    assert_eq!(invalid.current().revision_id(), before.revision_id());
    assert_eq!(
        invalid.current().canonical_digest(),
        before.canonical_digest()
    );
    assert_eq!(invalid.current().spaces().count(), 0);
}

fn exact_document_fabrication_projection(
    document: &DocumentStore,
) -> Result<GeneralFabricationProjection, GeneralFabricationError> {
    let snapshot = document.current();
    let registry =
        ExactResultRegistry::accept(&snapshot, [Arc::new(exact_package(&snapshot))]).unwrap();
    let tolerance = TolerancePolicy::default();
    let left = GeneralBodyParticipant::accept(
        &snapshot,
        &registry,
        InstancePath::root(EXACT_LEFT),
        tolerance,
    )
    .unwrap();
    let right = GeneralBodyParticipant::accept(
        &snapshot,
        &registry,
        InstancePath::root(EXACT_RIGHT),
        tolerance,
    )
    .unwrap();
    let cases = vec![GeneralClearanceCase::new(left, right, 10.0).unwrap()];
    let report = general_report(&snapshot, &cases, tolerance);
    project_shown(&snapshot, &registry, &cases, &report, tolerance)
}

/// The fabrication of the shown parts, as without a production scope.
pub(crate) fn project_shown(
    snapshot: &Snapshot,
    registry: &ExactResultRegistry,
    cases: &[GeneralClearanceCase],
    report: &ketchup_model::validation::ValidationReport,
    tolerance: TolerancePolicy,
) -> Result<GeneralFabricationProjection, GeneralFabricationError> {
    project_general_fabrication(
        snapshot,
        registry,
        cases,
        report,
        tolerance,
        &shown_parts(snapshot),
    )
}

pub(crate) fn general_report(
    snapshot: &ketchup_model::document::Snapshot,
    cases: &[GeneralClearanceCase],
    tolerance: TolerancePolicy,
) -> ketchup_model::validation::ValidationReport {
    let validator = BuiltinGeneralBodyValidator::new(tolerance);
    let policy = general_body_validation_policy();
    let input = general_body_input_bytes(cases);
    let invocation =
        ValidationInvocation::bind(snapshot, validator.descriptor(), &policy, vec![], &input);
    validator.invoke(ValidationExecution {
        snapshot,
        invocation,
        policy: &policy,
        input: cases,
    })
}

fn graph_fabrication_projection(
    operation: BooleanOperation,
    verified: bool,
    result_fingerprint: &str,
) -> (Snapshot, GeneralFabricationProjection) {
    graph_document_fabrication_projection(
        graph_boolean_document(operation),
        verified,
        result_fingerprint,
    )
}

fn graph_document_fabrication_projection(
    document: DocumentStore,
    verified: bool,
    result_fingerprint: &str,
) -> (Snapshot, GeneralFabricationProjection) {
    let snapshot = document.current();
    let registry = if verified {
        ExactResultRegistry::accept(
            &snapshot,
            [Arc::new(ExactBodyPackage::from(graph_package(
                &snapshot,
                result_fingerprint,
            )))],
        )
        .unwrap()
    } else {
        ExactResultRegistry::default()
    };
    let tolerance = TolerancePolicy::default();
    let left = GeneralBodyParticipant::accept(
        &snapshot,
        &registry,
        InstancePath::root(GRAPH_LEFT),
        tolerance,
    )
    .unwrap();
    let right = GeneralBodyParticipant::accept(
        &snapshot,
        &registry,
        InstancePath::root(GRAPH_RIGHT),
        tolerance,
    )
    .unwrap();
    let cases = vec![GeneralClearanceCase::new(left, right, 5.0).unwrap()];
    let report = general_report(&snapshot, &cases, tolerance);
    assert_eq!(report.state, ValidationState::Passed);
    let projection = project_shown(&snapshot, &registry, &cases, &report, tolerance).unwrap();
    assert_eq!(
        projection,
        project_shown(&snapshot, &registry, &cases, &report, tolerance).unwrap()
    );
    (snapshot, projection)
}

fn circular_drill_fabrication_projection() -> (Snapshot, GeneralFabricationProjection) {
    let mut document = circular_drill_document();
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetProductionCode {
                instance_path: InstancePath::root(GRAPH_LEFT),
                code: Some("000000000046".to_owned()),
            },
            CanonicalCommand::SetProductionCode {
                instance_path: InstancePath::root(GRAPH_RIGHT),
                code: Some("000000000047".to_owned()),
            },
        ]))
        .unwrap();
    exact_graph_document_fabrication_projection(
        document,
        "m17-circular-drill-result",
        GRAPH_BOOLEAN,
    )
}

pub(crate) fn rectangular_profile_cut_fabrication_projection()
-> (Snapshot, GeneralFabricationProjection) {
    exact_graph_document_fabrication_projection(
        rectangular_profile_cut_document(),
        "m17-rectangular-profile-cut-result",
        GRAPH_BOOLEAN,
    )
}

fn rectangular_through_cut_fabrication_projection() -> (Snapshot, GeneralFabricationProjection) {
    exact_graph_document_fabrication_projection(
        rectangular_through_cut_document(),
        "m17-rectangular-through-cut-result",
        GRAPH_BOOLEAN,
    )
}

fn irregular_profile_cut_fabrication_projection() -> (Snapshot, GeneralFabricationProjection) {
    exact_graph_document_fabrication_projection(
        irregular_profile_cut_document(),
        "m17-irregular-profile-cut-result",
        GRAPH_BOOLEAN,
    )
}

fn arc_profile_cut_fabrication_projection() -> (Snapshot, GeneralFabricationProjection) {
    exact_graph_document_fabrication_projection(
        arc_profile_cut_document(),
        "m17-arc-profile-cut-result",
        GRAPH_BOOLEAN,
    )
}

pub(crate) fn exact_graph_document_fabrication_projection(
    document: DocumentStore,
    result_fingerprint: &str,
    producer_feature_id: FeatureId,
) -> (Snapshot, GeneralFabricationProjection) {
    tessellated_graph_document_fabrication_projection(
        document,
        result_fingerprint,
        producer_feature_id,
        0.0,
    )
}

fn tessellated_graph_document_fabrication_projection(
    document: DocumentStore,
    result_fingerprint: &str,
    producer_feature_id: FeatureId,
    chord_mm: f64,
) -> (Snapshot, GeneralFabricationProjection) {
    let snapshot = document.current();
    let registry = ExactResultRegistry::accept(
        &snapshot,
        [Arc::new(ExactBodyPackage::from(graph_package_with_chord(
            &snapshot,
            result_fingerprint,
            producer_feature_id,
            chord_mm,
        )))],
    )
    .unwrap();
    let tolerance = TolerancePolicy::default();
    let left = GeneralBodyParticipant::accept(
        &snapshot,
        &registry,
        InstancePath::root(GRAPH_LEFT),
        tolerance,
    )
    .unwrap();
    let right = GeneralBodyParticipant::accept(
        &snapshot,
        &registry,
        InstancePath::root(GRAPH_RIGHT),
        tolerance,
    )
    .unwrap();
    let cases = vec![GeneralClearanceCase::new(left, right, 5.0).unwrap()];
    let report = general_report(&snapshot, &cases, tolerance);
    assert_eq!(report.state, ValidationState::Passed);
    let projection = project_shown(&snapshot, &registry, &cases, &report, tolerance).unwrap();
    assert_eq!(
        projection,
        project_shown(&snapshot, &registry, &cases, &report, tolerance).unwrap(),
        "machining IR must regenerate deterministically"
    );
    (snapshot, projection)
}

pub(crate) fn circular_drill_document() -> DocumentStore {
    circular_drill_document_at([50.0, 25.0])
}
fn circular_drill_document_at(center: [f64; 2]) -> DocumentStore {
    drilled_stock_document(
        &[[0.0, 0.0], [100.0, 0.0], [100.0, 50.0], [0.0, 50.0]],
        "1000",
        center,
    )
}

/// Timber stock of the given profile and length with one 10 mm hole, 50 mm
/// deep, drilled into its start face at center.
fn drilled_stock_document(stock: &[[f64; 2]], length_mm: &str, center: [f64; 2]) -> DocumentStore {
    drilled_stock_document_with_radius(stock, length_mm, center, 5.0)
}

/// The circular drilling document with the 10.2 mm tap drill of an M12 thread.
fn tap_drill_document() -> DocumentStore {
    drilled_stock_document_with_radius(
        &[[0.0, 0.0], [100.0, 0.0], [100.0, 50.0], [0.0, 50.0]],
        "1000",
        [50.0, 25.0],
        5.1,
    )
}

fn drilled_stock_document_with_radius(
    stock: &[[f64; 2]],
    length_mm: &str,
    center: [f64; 2],
    radius: f64,
) -> DocumentStore {
    let east = [center[0] + radius, center[1]];
    let north = [center[0], center[1] + radius];
    let west = [center[0] - radius, center[1]];
    let south = [center[0], center[1] - radius];
    let arc = |start_mm, end_mm| ProfileSegment::CircularArc {
        start_mm,
        end_mm,
        center_mm: center,
        clockwise: false,
    };
    let mut document = DocumentStore::new();
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateDefinition {
                id: GRAPH_DEFINITION,
                name: "Timber with circular drilling".to_owned(),
            },
            CanonicalCommand::CreateFeature {
                id: GRAPH_BASE_PROFILE,
                definition_id: GRAPH_DEFINITION,
                name: "timber profile".to_owned(),
                kind: FeatureKind::polygon(stock),
            },
            CanonicalCommand::CreateFeature {
                id: GRAPH_BASE_BODY,
                definition_id: GRAPH_DEFINITION,
                name: "timber stock".to_owned(),
                kind: FeatureKind::extrusion(
                    GRAPH_BASE_PROFILE,
                    Dimension::from_decimal(length_mm).unwrap(),
                ),
            },
            CanonicalCommand::CreateFeature {
                id: GRAPH_TOOL_PROFILE,
                definition_id: GRAPH_DEFINITION,
                name: "10 mm drilling profile".to_owned(),
                kind: FeatureKind::Profile {
                    segments: vec![
                        arc(east, north),
                        arc(north, west),
                        arc(west, south),
                        arc(south, east),
                    ],
                    closed: true,
                },
            },
            CanonicalCommand::CreateFeature {
                id: GRAPH_BOOLEAN,
                definition_id: GRAPH_DEFINITION,
                name: "50 mm circular drilling".to_owned(),
                kind: FeatureKind::pocket(
                    GRAPH_BASE_BODY,
                    GRAPH_TOOL_PROFILE,
                    Dimension::from_decimal("50").unwrap(),
                ),
            },
            occurrence(GRAPH_LEFT, GRAPH_DEFINITION, 0.0),
            occurrence(GRAPH_RIGHT, GRAPH_DEFINITION, 200.0),
        ]))
        .unwrap();
    mark_timber_members(&mut document, &[GRAPH_LEFT, GRAPH_RIGHT]);
    document.discard_history_before_current();
    document
}

fn rectangular_profile_cut_document() -> DocumentStore {
    rectangular_profile_removal_document(false)
}

fn rectangular_through_cut_document() -> DocumentStore {
    rectangular_profile_removal_document(true)
}

fn rectangular_profile_removal_document(through: bool) -> DocumentStore {
    rectangular_removal_document(
        through,
        &[[10.0, 10.0], [30.0, 10.0], [30.0, 25.0], [10.0, 25.0]],
    )
}

/// A 100 x 50 x 1000 timber with the rectangle `tool` cut from it, through or
/// 20 mm deep.
fn rectangular_removal_document(through: bool, tool: &[[f64; 2]]) -> DocumentStore {
    let mut document = DocumentStore::new();
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateDefinition {
                id: GRAPH_DEFINITION,
                name: "Timber with rectangular profile cut".to_owned(),
            },
            CanonicalCommand::CreateFeature {
                id: GRAPH_BASE_PROFILE,
                definition_id: GRAPH_DEFINITION,
                name: "100 x 50 timber profile".to_owned(),
                kind: FeatureKind::polygon(&[[0.0, 0.0], [100.0, 0.0], [100.0, 50.0], [0.0, 50.0]]),
            },
            CanonicalCommand::CreateFeature {
                id: GRAPH_BASE_BODY,
                definition_id: GRAPH_DEFINITION,
                name: "1000 mm timber stock".to_owned(),
                kind: FeatureKind::extrusion(
                    GRAPH_BASE_PROFILE,
                    Dimension::from_decimal("1000").unwrap(),
                ),
            },
            CanonicalCommand::CreateFeature {
                id: GRAPH_TOOL_PROFILE,
                definition_id: GRAPH_DEFINITION,
                name: "20 x 15 rectangular profile cut".to_owned(),
                kind: FeatureKind::polygon(tool),
            },
            CanonicalCommand::CreateFeature {
                id: GRAPH_BOOLEAN,
                definition_id: GRAPH_DEFINITION,
                name: "20 mm rectangular profile cut".to_owned(),
                kind: if through {
                    FeatureKind::through_cut(GRAPH_BASE_BODY, GRAPH_TOOL_PROFILE)
                } else {
                    FeatureKind::pocket(
                        GRAPH_BASE_BODY,
                        GRAPH_TOOL_PROFILE,
                        Dimension::from_decimal("20").unwrap(),
                    )
                },
            },
            occurrence(GRAPH_LEFT, GRAPH_DEFINITION, 0.0),
            occurrence(GRAPH_RIGHT, GRAPH_DEFINITION, 200.0),
        ]))
        .unwrap();
    mark_timber_members(&mut document, &[GRAPH_LEFT, GRAPH_RIGHT]);
    document.discard_history_before_current();
    document
}

fn arc_profile_cut_document() -> DocumentStore {
    let mut document = DocumentStore::new();
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateDefinition {
                id: GRAPH_DEFINITION,
                name: "Timber with arc profile cut".to_owned(),
            },
            CanonicalCommand::CreateFeature {
                id: GRAPH_BASE_PROFILE,
                definition_id: GRAPH_DEFINITION,
                name: "100 x 50 timber profile".to_owned(),
                kind: FeatureKind::polygon(&[[0.0, 0.0], [100.0, 0.0], [100.0, 50.0], [0.0, 50.0]]),
            },
            CanonicalCommand::CreateFeature {
                id: GRAPH_BASE_BODY,
                definition_id: GRAPH_DEFINITION,
                name: "1000 mm timber stock".to_owned(),
                kind: FeatureKind::extrusion(
                    GRAPH_BASE_PROFILE,
                    Dimension::from_decimal("1000").unwrap(),
                ),
            },
            CanonicalCommand::CreateFeature {
                id: GRAPH_TOOL_PROFILE,
                definition_id: GRAPH_DEFINITION,
                name: "Arc profile cut".to_owned(),
                kind: FeatureKind::Profile {
                    segments: vec![
                        ProfileSegment::Line {
                            start_mm: [10.0, 10.0],
                            end_mm: [30.0, 10.0],
                        },
                        ProfileSegment::CircularArc {
                            start_mm: [30.0, 10.0],
                            end_mm: [30.0, 30.0],
                            center_mm: [30.0, 20.0],
                            clockwise: false,
                        },
                        ProfileSegment::Line {
                            start_mm: [30.0, 30.0],
                            end_mm: [10.0, 30.0],
                        },
                        ProfileSegment::Line {
                            start_mm: [10.0, 30.0],
                            end_mm: [10.0, 10.0],
                        },
                    ],
                    closed: true,
                },
            },
            CanonicalCommand::CreateFeature {
                id: GRAPH_BOOLEAN,
                definition_id: GRAPH_DEFINITION,
                name: "18 mm arc profile cut".to_owned(),
                kind: FeatureKind::pocket(
                    GRAPH_BASE_BODY,
                    GRAPH_TOOL_PROFILE,
                    Dimension::from_decimal("18").unwrap(),
                ),
            },
            occurrence(GRAPH_LEFT, GRAPH_DEFINITION, 0.0),
            occurrence(GRAPH_RIGHT, GRAPH_DEFINITION, 200.0),
        ]))
        .unwrap();
    mark_timber_members(&mut document, &[GRAPH_LEFT, GRAPH_RIGHT]);
    document.discard_history_before_current();
    document
}

fn irregular_profile_cut_document() -> DocumentStore {
    let mut document = DocumentStore::new();
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateDefinition {
                id: GRAPH_DEFINITION,
                name: "Timber with irregular profile cut".to_owned(),
            },
            CanonicalCommand::CreateFeature {
                id: GRAPH_BASE_PROFILE,
                definition_id: GRAPH_DEFINITION,
                name: "100 x 50 timber profile".to_owned(),
                kind: FeatureKind::polygon(&[[0.0, 0.0], [100.0, 0.0], [100.0, 50.0], [0.0, 50.0]]),
            },
            CanonicalCommand::CreateFeature {
                id: GRAPH_BASE_BODY,
                definition_id: GRAPH_DEFINITION,
                name: "1000 mm timber stock".to_owned(),
                kind: FeatureKind::extrusion(
                    GRAPH_BASE_PROFILE,
                    Dimension::from_decimal("1000").unwrap(),
                ),
            },
            CanonicalCommand::CreateFeature {
                id: GRAPH_TOOL_PROFILE,
                definition_id: GRAPH_DEFINITION,
                name: "Irregular profile cut".to_owned(),
                kind: FeatureKind::polygon(&[
                    [10.0, 10.0],
                    [40.0, 10.0],
                    [40.0, 20.0],
                    [25.0, 30.0],
                    [10.0, 20.0],
                ]),
            },
            CanonicalCommand::CreateFeature {
                id: GRAPH_BOOLEAN,
                definition_id: GRAPH_DEFINITION,
                name: "18 mm irregular profile cut".to_owned(),
                kind: FeatureKind::pocket(
                    GRAPH_BASE_BODY,
                    GRAPH_TOOL_PROFILE,
                    Dimension::from_decimal("18").unwrap(),
                ),
            },
            occurrence(GRAPH_LEFT, GRAPH_DEFINITION, 0.0),
            occurrence(GRAPH_RIGHT, GRAPH_DEFINITION, 200.0),
        ]))
        .unwrap();
    mark_timber_members(&mut document, &[GRAPH_LEFT, GRAPH_RIGHT]);
    document.discard_history_before_current();
    document
}

fn graph_boolean_document(operation: BooleanOperation) -> DocumentStore {
    graph_boolean_document_with_tool_length(operation, "10")
}

/// A 10 mm cube and a 2 x 10 mm prism tool on its x = 8..10 edge, extruded
/// from the same base plane by `tool_length_mm`.
fn graph_boolean_document_with_tool_length(
    operation: BooleanOperation,
    tool_length_mm: &str,
) -> DocumentStore {
    let mut document = DocumentStore::new();
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateDefinition {
                id: GRAPH_DEFINITION,
                name: "Graph fabrication".to_owned(),
            },
            CanonicalCommand::CreateFeature {
                id: GRAPH_BASE_PROFILE,
                definition_id: GRAPH_DEFINITION,
                name: "Base profile".to_owned(),
                kind: FeatureKind::polygon(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]),
            },
            CanonicalCommand::CreateFeature {
                id: GRAPH_BASE_BODY,
                definition_id: GRAPH_DEFINITION,
                name: "Base extrusion".to_owned(),
                kind: FeatureKind::extrusion(
                    GRAPH_BASE_PROFILE,
                    Dimension::from_decimal("10").unwrap(),
                ),
            },
            CanonicalCommand::CreateFeature {
                id: GRAPH_TOOL_PROFILE,
                definition_id: GRAPH_DEFINITION,
                name: "Tool profile".to_owned(),
                kind: FeatureKind::polygon(&[[8.0, 0.0], [10.0, 0.0], [10.0, 10.0], [8.0, 10.0]]),
            },
            CanonicalCommand::CreateFeature {
                id: GRAPH_TOOL_BODY,
                definition_id: GRAPH_DEFINITION,
                name: "Tool extrusion".to_owned(),
                kind: FeatureKind::extrusion(
                    GRAPH_TOOL_PROFILE,
                    Dimension::from_decimal(tool_length_mm).unwrap(),
                ),
            },
            CanonicalCommand::CreateFeature {
                id: GRAPH_BOOLEAN,
                definition_id: GRAPH_DEFINITION,
                name: "Boolean result".to_owned(),
                kind: FeatureKind::Boolean {
                    operation,
                    target: GRAPH_BASE_BODY,
                    tool: GRAPH_TOOL_BODY,
                },
            },
            occurrence(GRAPH_LEFT, GRAPH_DEFINITION, 0.0),
            occurrence(GRAPH_RIGHT, GRAPH_DEFINITION, 20.0),
        ]))
        .unwrap();
    mark_timber_members(&mut document, &[GRAPH_LEFT, GRAPH_RIGHT]);
    document.discard_history_before_current();
    document
}

fn graph_package(snapshot: &Snapshot, result_fingerprint: &str) -> ExactBRepGraphPackage {
    graph_package_for(snapshot, result_fingerprint, GRAPH_BOOLEAN)
}

fn graph_package_for(
    snapshot: &Snapshot,
    result_fingerprint: &str,
    producer_feature_id: FeatureId,
) -> ExactBRepGraphPackage {
    graph_package_with_chord(snapshot, result_fingerprint, producer_feature_id, 0.0)
}

/// The package of the producer whose display mesh lies `chord_mm` inside its exact
/// bounds on every side, as a tessellation of curved faces does.
fn graph_package_with_chord(
    snapshot: &Snapshot,
    result_fingerprint: &str,
    producer_feature_id: FeatureId,
    chord_mm: f64,
) -> ExactBRepGraphPackage {
    let graph =
        ExactBRepGraph::from_snapshot(snapshot, GRAPH_DEFINITION, producer_feature_id).unwrap();
    let mut bounds_mm = graph.producer_bounds_mm().unwrap().unwrap();
    if matches!(
        snapshot
            .feature(producer_feature_id)
            .map(|feature| feature.kind()),
        Some(FeatureKind::Boolean {
            operation: BooleanOperation::Cut,
            ..
        })
    ) {
        bounds_mm[1][0] = 8.0;
    }
    let minimum = bounds_mm[0].map(|value| value + chord_mm);
    let maximum = bounds_mm[1].map(|value| value - chord_mm);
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
        triangles: vec![StepMeshTriangle {
            vertex_indices: [0, 1, 2],
            face_ordinal: 0,
        }],
        shading: Default::default(),
    };
    ExactBRepGraphPackage::from_worker_evidence(
        &graph,
        ExactBRepGraphWorkerEvidence {
            mass: None,
            exact_input_digest: "m17-graph-input".to_owned(),
            result_fingerprint: result_fingerprint.to_owned(),
            volume_mm3: (0..3)
                .map(|axis| bounds_mm[1][axis] - bounds_mm[0][axis])
                .product(),
            area_mm2: 0.0,
            topology_counts: [8, 12, 6, 1, 1],
            wire_count: None,
            bounds_mm,
            backend: "m17-graph-backend".to_owned(),
            tolerance: "m17-graph-tolerance".to_owned(),
            faces: Vec::new(),
            edges: Vec::new(),
        },
        &mesh,
    )
    .unwrap()
}

fn mark_timber_members(document: &mut DocumentStore, occurrence_ids: &[OccurrenceId]) {
    let mut commands = vec![CanonicalCommand::UpsertClassificationDimension {
        id: FABRICATION_ROLE_DIMENSION,
        name: FABRICATION_ROLE_DIMENSION_V1.to_owned(),
        categories: vec![(TIMBER_MEMBER_CATEGORY, TIMBER_MEMBER_ROLE_V1.to_owned())],
    }];
    commands.extend(occurrence_ids.iter().map(|occurrence_id| {
        CanonicalCommand::SetOccurrenceClassification {
            occurrence_id: *occurrence_id,
            dimension_id: FABRICATION_ROLE_DIMENSION,
            category_id: Some(TIMBER_MEMBER_CATEGORY),
        }
    }));
    document.apply_batch(&CommandBatch::new(commands)).unwrap();
}

fn straight_timber_document() -> DocumentStore {
    let mut document = DocumentStore::new();
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateDefinition {
                id: EXACT_DEFINITION,
                name: "Straight timber".to_owned(),
            },
            CanonicalCommand::CreateFeature {
                id: EXACT_PROFILE,
                definition_id: EXACT_DEFINITION,
                name: "100 x 50 profile".to_owned(),
                kind: FeatureKind::polygon(&[[0.0, 0.0], [100.0, 0.0], [100.0, 50.0], [0.0, 50.0]]),
            },
            CanonicalCommand::CreateFeature {
                id: EXACT_BODY,
                definition_id: EXACT_DEFINITION,
                name: "1000 mm stock".to_owned(),
                kind: FeatureKind::extrusion(
                    EXACT_PROFILE,
                    Dimension::from_decimal("1000").unwrap(),
                ),
            },
            occurrence(EXACT_LEFT, EXACT_DEFINITION, 0.0),
            occurrence(EXACT_RIGHT, EXACT_DEFINITION, 200.0),
        ]))
        .unwrap();
    mark_timber_members(&mut document, &[EXACT_LEFT, EXACT_RIGHT]);
    document.discard_history_before_current();
    document
}

fn exact_only_document() -> DocumentStore {
    let mut document = DocumentStore::new();
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateDefinition {
                id: EXACT_DEFINITION,
                name: "Exact box".to_owned(),
            },
            CanonicalCommand::CreateFeature {
                id: EXACT_PROFILE,
                definition_id: EXACT_DEFINITION,
                name: "Exact profile".to_owned(),
                kind: FeatureKind::polygon(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]),
            },
            CanonicalCommand::CreateFeature {
                id: EXACT_BODY,
                definition_id: EXACT_DEFINITION,
                name: "Exact body".to_owned(),
                kind: FeatureKind::extrusion(EXACT_PROFILE, Dimension::from_decimal("10").unwrap()),
            },
            occurrence(EXACT_LEFT, EXACT_DEFINITION, 0.0),
            occurrence(EXACT_RIGHT, EXACT_DEFINITION, 20.0),
        ]))
        .unwrap();
    mark_timber_members(&mut document, &[EXACT_LEFT, EXACT_RIGHT]);
    document.discard_history_before_current();
    document
}

fn mixed_document() -> DocumentStore {
    let mesh = MeshBodySpec {
        look: None,
        schema: MESH_BODY_SCHEMA_V1.to_owned(),
        vertices_mm: vec![
            [0.0, 0.0, 0.0],
            [10.0, 0.0, 0.0],
            [0.0, 10.0, 0.0],
            [0.0, 0.0, 10.0],
        ],
        triangles: vec![[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]],
        authority: MeshAuthority::Authored {
            provenance: "m17-general-validation-fixture".to_owned(),
        },
    };
    let mut document = DocumentStore::new();
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateDefinition {
                id: EXACT_DEFINITION,
                name: "Exact box".to_owned(),
            },
            CanonicalCommand::CreateFeature {
                id: EXACT_PROFILE,
                definition_id: EXACT_DEFINITION,
                name: "Exact profile".to_owned(),
                kind: FeatureKind::polygon(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]),
            },
            CanonicalCommand::CreateFeature {
                id: EXACT_BODY,
                definition_id: EXACT_DEFINITION,
                name: "Exact body".to_owned(),
                kind: FeatureKind::extrusion(EXACT_PROFILE, Dimension::from_decimal("10").unwrap()),
            },
            occurrence(EXACT_LEFT, EXACT_DEFINITION, 0.0),
            occurrence(EXACT_RIGHT, EXACT_DEFINITION, 20.0),
            CanonicalCommand::CreateDefinition {
                id: MESH_DEFINITION,
                name: "Canonical mesh".to_owned(),
            },
            CanonicalCommand::CreateFeature {
                id: MESH_BODY,
                definition_id: MESH_DEFINITION,
                name: "Mesh body".to_owned(),
                kind: FeatureKind::MeshBody(mesh),
            },
            occurrence(MESH_CLEAR, MESH_DEFINITION, 40.0),
            occurrence(MESH_COLLIDING, MESH_DEFINITION, 45.0),
        ]))
        .unwrap();
    mark_timber_members(
        &mut document,
        &[EXACT_LEFT, EXACT_RIGHT, MESH_CLEAR, MESH_COLLIDING],
    );
    document.discard_history_before_current();
    document
}

fn occurrence(id: OccurrenceId, definition_id: DefinitionId, x_mm: f64) -> CanonicalCommand {
    CanonicalCommand::CreateOccurrence {
        id,
        definition_id,
        name: format!("Occurrence {}", id.0),
        transform: Transform::from_translation(x_mm, 0.0, 0.0).unwrap(),
        parent: None,
        tags: Default::default(),
        visible: true,
    }
}

fn exact_package(snapshot: &ketchup_model::document::Snapshot) -> ExactBodyPackage {
    box_package(
        snapshot,
        EXACT_DEFINITION,
        EXACT_BODY,
        "m17-exact-result",
        &[
            ExactFaceRole::Top,
            ExactFaceRole::Bottom,
            ExactFaceRole::LinearSide,
        ],
    )
    .unwrap()
}

/// Compares an export with its golden file; `KETCHUP_UPDATE_GOLDEN=1`
/// rewrites the golden instead (review the diff before committing).
fn assert_btlx_golden(actual: &[u8], name: &str) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/btlx")
        .join(name);
    assert_btlx_machining_lies_in_its_blank(std::str::from_utf8(actual).unwrap(), name);
    if ketchup_test_env::update_golden() {
        std::fs::write(&path, actual).unwrap();
    }
    assert_eq!(actual, std::fs::read(&path).unwrap().as_slice(), "{name}");
}

/// The first 30 lines and the closing `!` of 107b0001.mpr, a program the
/// woodWOP of JAF Holz runs.
const JAF_WOODWOP_HEADER: &str = include_str!("fixtures/woodwop/jaf-107b0001-header.mpr");

/// woodWOP at JAF Holz opened programs with bare LF line ends as an empty
/// 1500 x 120 x 19 part. A program must be laid out as theirs is: CRLF on every
/// line, the `[H` header naming version 4.0, the workpiece macro with its keys
/// in their order, and a closing `!`.
fn assert_woodwop_reads_it_as_jaf_writes_it(mpr: &str) {
    for program in [JAF_WOODWOP_HEADER, mpr] {
        assert_eq!(
            program.matches('\n').count(),
            program.matches("\r\n").count(),
            "a line ends in a bare LF\n{program}"
        );
        assert!(program.ends_with("\r\n!\r\n"), "{program}");
    }
    let reference = JAF_WOODWOP_HEADER.split("\r\n").collect::<Vec<_>>();
    let program = mpr.split("\r\n").collect::<Vec<_>>();
    for lines in [&reference, &program] {
        assert_eq!(lines[0], "[H");
        assert!(lines[1].starts_with("VERSION=\"4.0"), "{}", lines[1]);
    }
    let ours = workpiece(&program);
    assert_eq!(
        ours.iter().map(|(key, _)| *key).collect::<Vec<_>>(),
        workpiece(&reference)
            .iter()
            .map(|(key, _)| *key)
            .collect::<Vec<_>>()
    );
    // woodWOP names the workpiece size _BSX, _BSY and _BSZ (107b0001 drills
    // at ZA="_BSZ*0.5"); the header sets them to the workpiece's LA, BR and DI.
    let header = &program[..program
        .iter()
        .position(|line| line.starts_with('<'))
        .unwrap()];
    // No line of a program JAF Holz loaded is free text in backslashes
    // (capability review 1592); a macro names itself after its number.
    for lines in [&reference, &program] {
        assert!(!lines.iter().any(|line| line.starts_with('\\')), "{mpr}");
    }
    for (variable, key) in [("_BSX", "LA"), ("_BSY", "BR"), ("_BSZ", "DI")] {
        let size = ours.iter().find(|(name, _)| *name == key).unwrap().1;
        assert!(
            header.contains(&format!("{variable}={}", size.trim_matches('"')).as_str()),
            "{variable} is not {key}={size}\n{mpr}"
        );
    }
}

/// The key/value lines of a program's `<100 \WerkStck\` macro.
fn workpiece<'a>(lines: &[&'a str]) -> Vec<(&'a str, &'a str)> {
    let start = lines
        .iter()
        .position(|line| *line == "<100 \\WerkStck\\")
        .expect("a workpiece macro");
    lines[start + 1..]
        .iter()
        .take_while(|line| !line.starts_with(['<', '!', '[', '\\']))
        .map(|line| line.split_once('=').expect("a key=value line"))
        .collect()
}

/// A timber member, a manufactured part (placed by `third_transform`) and a
/// purchased part, all of one definition.
fn mixed_mechanical_projection(
    third_transform: Option<Transform>,
) -> (Snapshot, GeneralFabricationProjection) {
    let mut document = exact_only_document();
    document
        .apply_batch(&CommandBatch::new(vec![
            occurrence(EXACT_THIRD, EXACT_DEFINITION, 40.0),
            CanonicalCommand::UpsertClassificationDimension {
                id: FABRICATION_ROLE_DIMENSION,
                name: FABRICATION_ROLE_DIMENSION_V1.to_owned(),
                categories: vec![
                    (TIMBER_MEMBER_CATEGORY, TIMBER_MEMBER_ROLE_V1.to_owned()),
                    (
                        MANUFACTURED_ITEM_CATEGORY,
                        MANUFACTURED_ITEM_ROLE_V1.to_owned(),
                    ),
                    (PURCHASED_ITEM_CATEGORY, PURCHASED_ITEM_ROLE_V1.to_owned()),
                ],
            },
            CanonicalCommand::UpsertClassificationDimension {
                id: MATERIAL_DIMENSION,
                name: MATERIAL_DIMENSION_V1.to_owned(),
                categories: vec![
                    (
                        STEEL_MATERIAL_CATEGORY,
                        "ketchup.material.steel.s355.v1".to_owned(),
                    ),
                    (
                        BEARING_MATERIAL_CATEGORY,
                        "ketchup.material.bearing.6202.v1".to_owned(),
                    ),
                ],
            },
            CanonicalCommand::SetOccurrenceClassification {
                occurrence_id: EXACT_LEFT,
                dimension_id: FABRICATION_ROLE_DIMENSION,
                category_id: Some(TIMBER_MEMBER_CATEGORY),
            },
            CanonicalCommand::SetOccurrenceClassification {
                occurrence_id: EXACT_RIGHT,
                dimension_id: FABRICATION_ROLE_DIMENSION,
                category_id: Some(PURCHASED_ITEM_CATEGORY),
            },
            CanonicalCommand::SetOccurrenceClassification {
                occurrence_id: EXACT_THIRD,
                dimension_id: FABRICATION_ROLE_DIMENSION,
                category_id: Some(MANUFACTURED_ITEM_CATEGORY),
            },
            CanonicalCommand::SetOccurrenceClassification {
                occurrence_id: EXACT_RIGHT,
                dimension_id: MATERIAL_DIMENSION,
                category_id: Some(BEARING_MATERIAL_CATEGORY),
            },
            CanonicalCommand::SetOccurrenceClassification {
                occurrence_id: EXACT_THIRD,
                dimension_id: MATERIAL_DIMENSION,
                category_id: Some(STEEL_MATERIAL_CATEGORY),
            },
        ]))
        .unwrap();
    if let Some(transform) = third_transform {
        document
            .apply_batch(&CommandBatch::new(vec![
                CanonicalCommand::SetOccurrenceTransform {
                    id: EXACT_THIRD,
                    transform,
                },
            ]))
            .unwrap();
    }
    let snapshot = document.current();
    let package = exact_package(&snapshot);
    let registry = ExactResultRegistry::accept(&snapshot, [Arc::new(package)]).unwrap();
    let tolerance = TolerancePolicy::default();
    let left = GeneralBodyParticipant::accept(
        &snapshot,
        &registry,
        InstancePath::root(EXACT_LEFT),
        tolerance,
    )
    .unwrap();
    let right = GeneralBodyParticipant::accept(
        &snapshot,
        &registry,
        InstancePath::root(EXACT_RIGHT),
        tolerance,
    )
    .unwrap();
    let third = GeneralBodyParticipant::accept(
        &snapshot,
        &registry,
        InstancePath::root(EXACT_THIRD),
        tolerance,
    )
    .unwrap();
    let cases = vec![
        GeneralClearanceCase::new(left, right.clone(), 10.0).unwrap(),
        GeneralClearanceCase::new(right, third, 10.0).unwrap(),
    ];
    let report = general_report(&snapshot, &cases, tolerance);

    let projection = project_shown(&snapshot, &registry, &cases, &report, tolerance).unwrap();
    (snapshot, projection)
}

/// Review 2026-11-01 MF-105: a cut whose tool lies beside the part, through it
/// or 20 mm deep, removes nothing; it is not machined, not written to the
/// machine file as a cut beside the part. A cut over the part's edge is.
#[test]
fn a_cut_beside_its_part_is_not_machined() {
    let beside = [[110.0, 10.0], [130.0, 10.0], [130.0, 25.0], [110.0, 25.0]];
    let over_the_edge = [[90.0, 10.0], [110.0, 10.0], [110.0, 25.0], [90.0, 25.0]];
    for through in [true, false] {
        let (snapshot, projection) = exact_graph_document_fabrication_projection(
            rectangular_removal_document(through, &beside),
            "mf-105-beside",
            GRAPH_BOOLEAN,
        );
        let kinds = (projection.manufacturing.operations.iter())
            .map(|operation| operation.kind)
            .collect::<Vec<_>>();
        assert_eq!(
            kinds,
            [GeneralManufacturingKind::Stock],
            "through {through}"
        );
        let xml = String::from_utf8(projection.btlx_2_3_1_export(&snapshot).unwrap()).unwrap();
        assert!(!xml.contains("<FreeContour"), "{xml}");
        let (_, projection) = exact_graph_document_fabrication_projection(
            rectangular_removal_document(through, &over_the_edge),
            "mf-105-edge",
            GRAPH_BOOLEAN,
        );
        assert_eq!(
            projection.manufacturing.operations.len(),
            2,
            "through {through}"
        );
    }
}

#[test]
fn the_workshop_package_holds_every_shop_file_and_says_why_one_was_not_made() {
    use ketchup_manufacturing::fabrication::WoodwopMprOptions;
    use ketchup_manufacturing::workshop_package::{
        WORKSHOP_LOSSES, WORKSHOP_REPORT, WORKSHOP_SUMS, WorkshopPackageError,
        WorkshopPackageOptions, check_workshop_package,
    };
    let (snapshot, projection) = circular_drill_fabrication_projection();
    let package = projection.workshop_package(&snapshot, WorkshopPackageOptions::default());
    assert!(package.not_made.is_empty(), "{:?}", package.not_made);
    let names = package
        .files
        .iter()
        .map(|(name, _)| name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        names,
        [
            "parts.csv",
            "drawings.svg",
            "btlx/model.btlx",
            "btlx/model.btlx.support.txt",
            "woodwop/000000000046.mpr",
            "woodwop/000000000046.svg",
            "woodwop/000000000047.mpr",
            "woodwop/000000000047.svg",
        ]
    );
    // Each file is the one its own export writes.
    assert_eq!(
        package.files[0].1,
        projection.bom_export(&snapshot).unwrap()
    );
    assert_eq!(
        package.files[2].1,
        projection
            .btlx_2_3_1_export_with_options(&snapshot, BtlxExportOptions::default())
            .unwrap()
    );
    let accepted = check_workshop_package(&package.zip().unwrap()).unwrap();
    // The files, the report of what was not made and the list of what was lost.
    assert_eq!(accepted.files.len(), names.len() + 2);
    assert!(accepted.files.iter().any(|file| file == WORKSHOP_LOSSES));
    assert!(!accepted.files.iter().any(|file| file == WORKSHOP_SUMS));
    assert_eq!(accepted.not_made, "Every output was made.\n");

    // One output that cannot be made does not stop the others.
    let package = projection.workshop_package(
        &snapshot,
        WorkshopPackageOptions {
            woodwop: WoodwopMprOptions {
                vertical_pocket_tool_number: Some(0),
            },
            ..WorkshopPackageOptions::default()
        },
    );
    assert_eq!(package.files.len(), 4);
    assert_eq!(package.not_made.len(), 1);
    assert_eq!(package.not_made[0].output, "woodWOP");
    let accepted = check_workshop_package(&package.zip().unwrap()).unwrap();
    assert!(accepted.files.iter().any(|file| file == WORKSHOP_REPORT));
    assert!(
        accepted.not_made.starts_with("Not made:\n- woodWOP: ")
            && accepted
                .not_made
                .contains(&package.not_made[0].reason.to_string()),
        "{}",
        accepted.not_made
    );

    // Nothing is made from another state of the document, so there is
    // nothing to send, and the refusal says why (review 2026-11-10 MF-406).
    let (other, _) = rectangular_through_cut_fabrication_projection();
    let package = projection.workshop_package(&other, WorkshopPackageOptions::default());
    assert_eq!(package.files, []);
    assert_eq!(package.not_made.len(), 4);
    assert!(
        package.not_made.iter().all(|item| item
            .reason
            .to_string()
            .contains("another state of the document")),
        "{:?}",
        package.not_made
    );
    let Err(WorkshopPackageError::NothingMade(reasons)) = package.zip() else {
        panic!("a package of nothing was made");
    };
    assert_eq!(reasons.len(), 4, "{reasons:?}");
    assert!(
        reasons
            .iter()
            .all(|reason| reason.contains("another state of the document")),
        "{reasons:?}"
    );
}

/// Review 2026-11-10 MF-400, MF-401: the package held BTLx without the
/// support report its own export writes, so a machine drilled the core hole
/// of a thread with no word of it. The package now has the report and lists
/// each loss with its part in `losses.csv`, a milled round hole too.
#[test]
fn the_workshop_package_carries_the_btlx_support_report_and_lists_its_losses() {
    use ketchup_manufacturing::workshop_package::{
        WORKSHOP_LOSSES, WorkshopPackageOptions, check_workshop_package,
    };
    let (snapshot, projection) = tapped_drill_fabrication_projection();
    let package = projection.workshop_package(&snapshot, WorkshopPackageOptions::default());
    let support = package
        .files
        .iter()
        .find(|(name, _)| name == "btlx/model.btlx.support.txt")
        .map(|(_, bytes)| String::from_utf8(bytes.clone()).unwrap())
        .expect("the package holds the BTLx support report");
    assert_eq!(
        support,
        projection
            .btlx_support_report(&snapshot, BtlxExportOptions::default())
            .unwrap()
    );
    assert!(
        support.contains("\ntapped_drillings=1\nthread_loss="),
        "{support}"
    );
    let threads = package
        .losses
        .iter()
        .filter(|lost| lost.element == "a tapped hole (M12×1.75 depth 40)")
        .collect::<Vec<_>>();
    assert_eq!(threads.len(), 1, "{:?}", package.losses);
    assert_eq!(threads[0].output, "BTLx");
    assert_eq!(threads[0].part, "Timber with circular drilling");
    assert!(
        threads[0]
            .reason
            .starts_with("BTLx 2.3.1 has no tapping processing")
    );
    let accepted = check_workshop_package(&package.zip().unwrap()).unwrap();
    assert!(accepted.files.iter().any(|file| file == WORKSHOP_LOSSES));

    let (snapshot, projection) = circular_drill_fabrication_projection();
    let options = WorkshopPackageOptions {
        btlx: BtlxExportOptions {
            largest_drill_mm: Some(8.0),
            ..BtlxExportOptions::default()
        },
        ..WorkshopPackageOptions::default()
    };
    let package = projection.workshop_package(&snapshot, options);
    let milled = package
        .losses
        .iter()
        .map(|lost| (lost.part.as_str(), lost.element.as_str()))
        .collect::<Vec<_>>();
    assert_eq!(
        milled,
        [("Timber with circular drilling", "a round hole Ø10")],
        "{:?}",
        package.losses
    );
    assert!(package.losses[0].reason.contains("Ø8"));
}
