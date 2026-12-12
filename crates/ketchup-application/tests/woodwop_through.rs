//! A hole or an opening cut through a part is milled by woodWOP with the
//! router as pocket macro 112 that leaves 1 mm at the far face, finished by
//! hand, so the vacuum table still holds the part (#2706), as JAF Holz milled
//! the holes of the studio table by hand.
use crate::operations_support::worker;
use crate::timber_btlx_program::{apply, fabrication, manufactured_worktop};
use ketchup_manufacturing::fabrication::{GeneralFabricationError, WoodwopMprOptions};

const ROUTER: WoodwopMprOptions = WoodwopMprOptions {
    vertical_pocket_tool_number: Some(101),
};

/// JAF P07: a D40 hole through a 29 mm board is a round pocket 28 deep.
#[test]
fn a_through_hole_is_a_round_pocket_leaving_one_millimetre() {
    let _turn = crate::integration_support::file_turn();
    let mut worker = worker();
    let snapshot = apply(
        "p = extrude('leg plate', profile = [[0, 0], [600, 0], [600, 400], [0, 400]], \
         distance = 29, material = 'oak', attributes = {FABRICATION_ROLE: MANUFACTURED_ITEM})\n\
         hole(p, 'end', at = (300, 100), diameter = 40, depth = 29, through = True)\n",
    );
    let projection = fabrication(&mut worker, &snapshot).unwrap_or_else(|error| panic!("{error}"));
    let mpr = projection
        .woodwop_mpr_4_0_machining_export(&snapshot, ROUTER)
        .unwrap_or_else(|error| panic!("{error}"));
    let mpr = String::from_utf8(mpr).unwrap().replace("\r\n", "\n");
    assert_eq!(mpr.matches("<112 \\Tasche\\").count(), 1, "{mpr}");
    assert!(
        mpr.contains("LA=\"40\"\nBR=\"40\"\nRD=\"20\"\nWI=\"0\"\nTI=\"28\"\n"),
        "{mpr}"
    );
    assert!(mpr.contains("T_=\"101\""), "{mpr}");
    assert!(
        mpr.contains("KM=\"through hole D40: depth 28, 1 mm left to finish by hand\""),
        "{mpr}"
    );
    // Without the router the hole is refused as before, naming the router.
    let GeneralFabricationError::CannotCarry { reason, .. } = projection
        .woodwop_mpr_4_0_machining_export(&snapshot, WoodwopMprOptions::default())
        .unwrap_err()
    else {
        panic!("a through hole without the router must be refused");
    };
    assert!(reason.contains("vertical pocket tool number"), "{reason}");
}

/// The openings of a 38 mm worktop, a round one D60 and a rectangle with
/// corners R20, are pockets 37 deep of their own size and corner radius.
#[test]
fn round_and_rounded_openings_of_a_worktop_are_pockets() {
    use ketchup_assistant::sidecar::AssistantSketchEntity;
    let _turn = crate::integration_support::file_turn();
    let mut worker = worker();
    let (snapshot, projection) = manufactured_worktop(
        &mut worker,
        vec![
            AssistantSketchEntity::Circle {
                id: 5,
                center_mm: [1000.0, 300.0],
                radius_mm: 30.0,
            },
            AssistantSketchEntity::RoundedRectangle {
                segment_ids: [6, 7, 8, 9, 10, 11, 12, 13],
                center_mm: [450.0, 300.0],
                width_mm: 400.0,
                height_mm: 300.0,
                corner_radius_mm: 20.0,
                rotation_degrees: 0.0,
            },
        ],
        2,
    );
    let mpr = projection
        .woodwop_mpr_4_0_machining_export(&snapshot, ROUTER)
        .unwrap_or_else(|error| panic!("{error}"));
    let mpr = String::from_utf8(mpr).unwrap().replace("\r\n", "\n");
    assert_eq!(mpr.matches("<112 \\Tasche\\").count(), 2, "{mpr}");
    assert!(
        mpr.contains("LA=\"60\"\nBR=\"60\"\nRD=\"30\"\nWI=\"0\"\nTI=\"37\"\n"),
        "{mpr}"
    );
    assert!(
        mpr.contains("LA=\"400\"\nBR=\"300\"\nRD=\"20\"\nWI=\"0\"\nTI=\"37\"\n"),
        "{mpr}"
    );
    assert!(
        mpr.contains("KM=\"through opening 400x300 R20: depth 37, 1 mm left"),
        "{mpr}"
    );
}

/// JAF P05: the monitor bay of a 2200 x 320 x 29 shelf, a notch 1016 x 150
/// at the front edge pocketed as deep as the shelf (a blind cut, not a cut
/// through), its two inner corners then rounded R20 by picked edges, is the
/// pocket JAF wrote by hand: 1016 x 180 R20, 28 deep, run 30 mm past the
/// front edge. Before, the rounding of the notch's corners left the shelf
/// undescribed and every export refused it. This notch sits at the Y=0 edge,
/// so the pocket lands at YA=60; on the real JAF model the notch is at the
/// far edge and the export gives JAF's YA=260.
#[test]
fn a_notch_with_rounded_inner_corners_is_a_pocket_past_the_edge() {
    use ketchup_application::DocumentSession;
    use ketchup_application::model_query::{EntityKind, ModelQuery, PageRequest};
    use ketchup_assistant::sidecar::*;
    use ketchup_manufacturing::fabrication::{
        FABRICATION_ROLE_DIMENSION_V1, MANUFACTURED_ITEM_ROLE_V1,
    };
    use ketchup_model::document::{
        CanonicalCommand, ClassificationCategoryId, ClassificationDimensionId, CommandBatch,
    };
    let _turn = crate::integration_support::file_turn();
    let mut worker = worker();
    let mut session = DocumentSession::default();
    let corners = [[0.0, 0.0], [2200.0, 0.0], [2200.0, 320.0], [0.0, 320.0]];
    session
        .apply_cad_program(
            &AssistantCadEditProgram {
                operations: vec![AssistantCadEditOperation::CreatePart {
                    holes: Vec::new(),
                    pockets: vec![AssistantPartPocket {
                        id: "monitor bay".into(),
                        min_local_mm: [592.0, 0.0, 0.0],
                        max_local_mm: [1608.0, 150.0, 29.0],
                        inward_unit_local: [0.0, 0.0, 1.0],
                    }],
                    name: "monitor shelf".into(),
                    workplane: AssistantWorkplaneSpec::Principal {
                        plane: AssistantPrincipalPlane::Xy,
                    },
                    entities: (0..4)
                        .map(|index| AssistantSketchEntity::Line {
                            id: 1 + index as u64,
                            start_mm: corners[index],
                            end_mm: corners[(index + 1) % 4],
                        })
                        .collect(),
                    constraints: vec![],
                    feature: AssistantCadPartFeature::Extrusion { distance_mm: 29.0 },
                    translation_mm: [0.0, 0.0, 0.0],
                    rotation: None,
                }],
            },
            &std::collections::BTreeSet::new(),
        )
        .unwrap();
    let report = session.evaluate().unwrap();
    assert!(report.complete && report.topology_complete, "{report:?}");
    let notched = session.snapshot();
    let page = ModelQuery::default()
        .page_with_topology(
            &notched,
            session.topology_results(),
            &PageRequest {
                kind: EntityKind::Edges,
                limit: 100,
                search: String::new(),
                definition_id: Some(1),
                tag_id: None,
                classification_dimension_id: None,
                classification_category_id: None,
                world_bounds_mm: None,
                cursor: None,
                compact: false,
                direction: None,
                min_draft_degrees: None,
            },
        )
        .unwrap();
    // The two upright edges at the inner corners of the notch.
    let inner_corners = page["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|edge| {
            let centroid = |axis: usize| edge["geometry"]["centroid_mm"][axis].as_f64().unwrap();
            [592.0, 1608.0].contains(&centroid(0))
                && centroid(1) == 150.0
                && (centroid(2) - 14.5).abs() < 1e-6
        })
        .map(|edge| edge["reference_id"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    assert_eq!(inner_corners.len(), 2, "{page:#}");
    let definition = notched
        .definition(ketchup_model::document::DefinitionId(1))
        .unwrap();
    session
        .apply_cad_program(
            &AssistantCadEditProgram {
                operations: vec![AssistantCadEditOperation::FilletEdges {
                    definition_id: 1,
                    name: "notch inner corners R20".into(),
                    target_feature_id: definition.feature_ids().last().unwrap().0,
                    edge_reference_ids: inner_corners,
                    radius_mm: 20.0,
                }],
            },
            &std::collections::BTreeSet::new(),
        )
        .unwrap();
    let shelf = session.snapshot();
    let occurrence = shelf.scene_query()[0].instance_path.root_occurrence();
    let (dimension, category) = (
        ClassificationDimensionId(900),
        ClassificationCategoryId(901),
    );
    let shelf = shelf
        .preview_batch(&CommandBatch::new(vec![
            CanonicalCommand::UpsertClassificationDimension {
                id: dimension,
                name: FABRICATION_ROLE_DIMENSION_V1.into(),
                categories: vec![(category, MANUFACTURED_ITEM_ROLE_V1.into())],
            },
            CanonicalCommand::SetOccurrenceClassification {
                occurrence_id: occurrence,
                dimension_id: dimension,
                category_id: Some(category),
            },
        ]))
        .unwrap();
    let projection = fabrication(&mut worker, &shelf).unwrap_or_else(|error| panic!("{error}"));
    let mpr = projection
        .woodwop_mpr_4_0_machining_export(&shelf, ROUTER)
        .unwrap_or_else(|error| panic!("{error}"));
    let mpr = String::from_utf8(mpr).unwrap().replace("\r\n", "\n");
    assert_eq!(mpr.matches("<112 \\Tasche\\").count(), 1, "{mpr}");
    assert!(!mpr.contains("<105 "), "{mpr}");
    assert!(
        mpr.contains(
            "XA=\"1100\"\nYA=\"60\"\nLA=\"1016\"\nBR=\"180\"\nRD=\"20\"\nWI=\"0\"\nTI=\"28\"\n"
        ),
        "{mpr}"
    );
    assert!(
        mpr.contains(
            "KM=\"through opening 1016x150 R20: depth 28, 1 mm left to finish by hand; \
             the pocket runs 30 mm past the edge\""
        ),
        "{mpr}"
    );
}

/// An opening the pocket macro cannot describe, a triangle, is refused by name.
#[test]
fn an_opening_the_pocket_cannot_describe_is_refused() {
    use ketchup_assistant::sidecar::AssistantSketchEntity;
    let _turn = crate::integration_support::file_turn();
    let mut worker = worker();
    let corners = [[400.0, 150.0], [800.0, 150.0], [400.0, 450.0]];
    let (snapshot, projection) = manufactured_worktop(
        &mut worker,
        (0..3)
            .map(|index| AssistantSketchEntity::Line {
                id: 5 + index as u64,
                start_mm: corners[index],
                end_mm: corners[(index + 1) % 3],
            })
            .collect(),
        1,
    );
    let GeneralFabricationError::CannotCarry { reason, .. } = projection
        .woodwop_mpr_4_0_machining_export(&snapshot, ROUTER)
        .unwrap_err()
    else {
        panic!("a triangular opening must be refused");
    };
    assert!(
        reason.contains("round or a rectangle along the part's edges"),
        "{reason}"
    );
}
