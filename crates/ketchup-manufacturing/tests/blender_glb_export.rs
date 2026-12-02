use ketchup_manufacturing::blender_export::{ExactGlbInstance, exact_model_glb_export};
use ketchup_model::document::{
    CanonicalCommand, CommandBatch, DefinitionId, Dimension, DocumentStore, FeatureId, FeatureKind,
    GroupId, MeshAuthority, OccurrenceId, ProposalBudget, Transform,
};
use ketchup_model::exact_product::{
    ExactBodyPackage, ExactFaceRole, ExactProductError, exact_model_stl_export,
};
use ketchup_model::import::{
    GlbExcess, GlbImportError, GlbMeasure, ImportFormat, ImportLengthUnit,
    MAX_IMPORT_RECEIPT_OUTPUTS, inspect_glb, plan_glb_import,
};
use ketchup_model::mesh_recognition::{
    MeshRecognition, MeshRecognitionCandidate, RecognizedMeshKind, recognize_mesh_body,
};
use ketchup_model::persistence;
use ketchup_model::testing::box_package;
use ketchup_model::tolerance::limits;
use serde_json::Value;

const DEFINITION: DefinitionId = DefinitionId(1);
const PROFILE: FeatureId = FeatureId(2);
const EXTRUSION: FeatureId = FeatureId(3);
const FIRST: OccurrenceId = OccurrenceId(10);
const SECOND: OccurrenceId = OccurrenceId(11);

pub(super) fn seeded_document(
    first_color: Option<[u8; 3]>,
    second_color: Option<[u8; 3]>,
) -> DocumentStore {
    let mut commands = vec![
        CanonicalCommand::CreateDefinition {
            id: DEFINITION,
            name: "Reusable beam".into(),
        },
        CanonicalCommand::CreateFeature {
            id: PROFILE,
            definition_id: DEFINITION,
            name: "Profile".into(),
            kind: FeatureKind::polygon(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]),
        },
        CanonicalCommand::CreateFeature {
            id: EXTRUSION,
            definition_id: DEFINITION,
            name: "Extrusion".into(),
            kind: FeatureKind::extrusion(PROFILE, Dimension::from_decimal("10").unwrap()),
        },
        CanonicalCommand::CreateOccurrence {
            id: FIRST,
            definition_id: DEFINITION,
            name: "Beam A".into(),
            transform: Transform::identity(),
            parent: None,
            tags: Default::default(),
            visible: true,
        },
        CanonicalCommand::CreateOccurrence {
            id: SECOND,
            definition_id: DEFINITION,
            name: "Beam B".into(),
            transform: Transform::from_translation(20.0, 30.0, 40.0).unwrap(),
            parent: None,
            tags: Default::default(),
            visible: true,
        },
    ];
    if let Some(color) = first_color {
        commands.push(CanonicalCommand::SetOccurrenceColor {
            id: FIRST,
            color: Some(color),
        });
    }
    if let Some(color) = second_color {
        commands.push(CanonicalCommand::SetOccurrenceColor {
            id: SECOND,
            color: Some(color),
        });
    }
    let mut document = DocumentStore::new();
    document.apply_batch(&CommandBatch::new(commands)).unwrap();
    document
}

pub(super) fn current_package(snapshot: &ketchup_model::document::Snapshot) -> ExactBodyPackage {
    box_package(
        snapshot,
        DEFINITION,
        EXTRUSION,
        "shared-result",
        &[
            ExactFaceRole::Top,
            ExactFaceRole::Bottom,
            ExactFaceRole::LinearSide,
        ],
    )
    .unwrap()
}

fn sample_glb() -> Vec<u8> {
    let document = seeded_document(None, None);
    let snapshot = document.current();
    let package = current_package(&snapshot);
    let occurrences = snapshot.scene_query();
    let instances = occurrences
        .iter()
        .map(|occurrence| ExactGlbInstance {
            package: &package,
            occurrence,
        })
        .collect::<Vec<_>>();
    exact_model_glb_export(&snapshot, &instances).unwrap().glb
}

pub(super) fn glb_json(glb: &[u8]) -> Value {
    assert_eq!(&glb[0..4], b"glTF");
    assert_eq!(u32::from_le_bytes(glb[4..8].try_into().unwrap()), 2);
    assert_eq!(
        u32::from_le_bytes(glb[8..12].try_into().unwrap()) as usize,
        glb.len()
    );
    let json_length = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
    assert_eq!(&glb[16..20], b"JSON");
    serde_json::from_slice(&glb[20..20 + json_length]).unwrap()
}

fn rewrite_glb_json(glb: &[u8], mutate: impl FnOnce(&mut Value)) -> Vec<u8> {
    let json_length = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
    let binary_header = 20 + json_length;
    let binary_length =
        u32::from_le_bytes(glb[binary_header..binary_header + 4].try_into().unwrap()) as usize;
    assert_eq!(&glb[binary_header + 4..binary_header + 8], b"BIN\0");
    let binary = &glb[binary_header + 8..binary_header + 8 + binary_length];
    let mut json = glb_json(glb);
    mutate(&mut json);
    let mut json = serde_json::to_vec(&json).unwrap();
    while !json.len().is_multiple_of(4) {
        json.push(b' ');
    }
    let mut binary = binary.to_vec();
    while !binary.len().is_multiple_of(4) {
        binary.push(0);
    }
    let total_length = 12 + 8 + json.len() + 8 + binary.len();
    let mut encoded = Vec::with_capacity(total_length);
    encoded.extend_from_slice(b"glTF");
    encoded.extend_from_slice(&2_u32.to_le_bytes());
    encoded.extend_from_slice(&(total_length as u32).to_le_bytes());
    encoded.extend_from_slice(&(json.len() as u32).to_le_bytes());
    encoded.extend_from_slice(b"JSON");
    encoded.extend_from_slice(&json);
    encoded.extend_from_slice(&(binary.len() as u32).to_le_bytes());
    encoded.extend_from_slice(b"BIN\0");
    encoded.extend_from_slice(&binary);
    encoded
}

#[test]
fn model_exports_reject_stale_scene_occurrences_with_current_geometry() {
    use ketchup_manufacturing::three_mf_export::{
        ExactThreeMfInstance, exact_model_three_mf_export,
    };

    for change in [
        CanonicalCommand::SetOccurrenceVisibility {
            id: FIRST,
            visible: false,
        },
        CanonicalCommand::SetOccurrenceColor {
            id: FIRST,
            color: Some([0, 255, 0]),
        },
        CanonicalCommand::SetOccurrenceTransform {
            id: FIRST,
            transform: Transform::from_translation(17.0, -23.0, 31.0).unwrap(),
        },
    ] {
        let mut document = seeded_document(Some([255, 0, 0]), None);
        let stale_occurrence = document
            .current()
            .scene_query()
            .into_iter()
            .find(|occurrence| occurrence.occurrence_id == FIRST)
            .unwrap();
        document
            .apply_batch(&CommandBatch::new(vec![change]))
            .unwrap();
        let snapshot = document.current();
        let digest = snapshot.canonical_digest();
        let package = current_package(&snapshot);
        assert!(package.is_current(&snapshot));
        let glb = exact_model_glb_export(
            &snapshot,
            &[ExactGlbInstance {
                package: &package,
                occurrence: &stale_occurrence,
            }],
        );
        let three_mf = exact_model_three_mf_export(
            &snapshot,
            &[ExactThreeMfInstance {
                package: &package,
                occurrence: &stale_occurrence,
            }],
        );
        assert_eq!(
            (glb.err(), three_mf.err()),
            (
                Some(ExactProductError::StaleResult),
                Some(ExactProductError::StaleResult)
            ),
            "current geometry must not authorize stale scene visibility or color"
        );
        assert_eq!(document.current().canonical_digest(), digest);
    }
}

#[test]
fn model_exports_bind_nested_instances_and_inherited_appearance() {
    use ketchup_manufacturing::three_mf_export::{
        ExactThreeMfInstance, exact_model_three_mf_export,
    };

    for mutation in 0..3 {
        let mut document = seeded_document(Some([255, 0, 0]), None);
        document
            .apply_batch(&CommandBatch::new(vec![
                CanonicalCommand::CreateGroup {
                    id: GroupId(20),
                    name: "Assembly".into(),
                    transform: Transform::from_translation(11.0, 13.0, 17.0).unwrap(),
                    parent: None,
                },
                CanonicalCommand::CreateGroup {
                    id: GroupId(21),
                    name: "Nested group".into(),
                    transform: Transform::from_translation(2.0, 3.0, 5.0).unwrap(),
                    parent: Some(GroupId(20)),
                },
                CanonicalCommand::SetOccurrenceParent {
                    id: FIRST,
                    parent: Some(GroupId(21)),
                },
            ]))
            .unwrap();
        let converted = document
            .convert_group_to_component(GroupId(20), "Component")
            .unwrap();
        let root = converted.component_occurrence_id;
        let snapshot = document.current();
        let package = current_package(&snapshot);
        let occurrence = snapshot
            .scene_query()
            .into_iter()
            .find(|item| item.definition_id == DEFINITION && !item.instance_path.steps().is_empty())
            .unwrap();
        let export_errors =
            |snapshot: &ketchup_model::document::Snapshot,
             package: &ExactBodyPackage,
             occurrence: &ketchup_model::document::SceneOccurrence| {
                (
                    exact_model_glb_export(
                        snapshot,
                        &[ExactGlbInstance {
                            package,
                            occurrence,
                        }],
                    )
                    .err(),
                    exact_model_three_mf_export(
                        snapshot,
                        &[ExactThreeMfInstance {
                            package,
                            occurrence,
                        }],
                    )
                    .err(),
                )
            };
        assert_eq!(
            export_errors(&snapshot, &package, &occurrence),
            (None, None)
        );
        let command = match mutation {
            0 => CanonicalCommand::SetOccurrenceVisibility {
                id: root,
                visible: false,
            },
            1 => CanonicalCommand::SetOccurrenceColor {
                id: root,
                color: Some([0, 255, 0]),
            },
            _ => CanonicalCommand::SetOccurrenceTransform {
                id: root,
                transform: Transform::from_translation(-31.0, 37.0, 41.0).unwrap(),
            },
        };
        document
            .apply_batch(&CommandBatch::new(vec![command]))
            .unwrap();
        let snapshot = document.current();
        let digest = snapshot.canonical_digest();
        let package = current_package(&snapshot);
        assert_eq!(
            export_errors(&snapshot, &package, &occurrence),
            (
                Some(ExactProductError::StaleResult),
                Some(ExactProductError::StaleResult)
            )
        );
        let current = snapshot
            .scene_query()
            .into_iter()
            .find(|item| item.instance_path == occurrence.instance_path)
            .unwrap();
        if current.visible {
            assert_eq!(export_errors(&snapshot, &package, &current), (None, None));
            let mut tampered = current.clone();
            tampered.occurrence_id = SECOND;
            assert_eq!(
                export_errors(&snapshot, &package, &tampered),
                (
                    Some(ExactProductError::StaleResult),
                    Some(ExactProductError::StaleResult)
                )
            );
        }
        assert_eq!(document.current().canonical_digest(), digest);
    }
}

#[test]
fn glb_preserves_named_transformed_instances_and_reuses_geometry() {
    let document = seeded_document(None, None);
    let snapshot = document.current();
    let package = current_package(&snapshot);
    let occurrences = snapshot.scene_query();
    let instances = occurrences
        .iter()
        .map(|occurrence| ExactGlbInstance {
            package: &package,
            occurrence,
        })
        .collect::<Vec<_>>();

    let first = exact_model_glb_export(&snapshot, &instances).unwrap();
    let second = exact_model_glb_export(&snapshot, &instances).unwrap();
    assert_eq!(first, second);
    let gltf = glb_json(&first.glb);

    assert_eq!(gltf["asset"]["version"], "2.0");
    assert_eq!(gltf["asset"]["extras"]["unit"], "metre");
    assert_eq!(gltf["asset"]["extras"]["upAxis"], "Y");
    assert_eq!(gltf["nodes"].as_array().unwrap().len(), 2);
    assert_eq!(gltf["meshes"].as_array().unwrap().len(), 1);
    assert_eq!(gltf["accessors"].as_array().unwrap().len(), 2);
    assert_eq!(gltf["nodes"][0]["name"], "Beam A");
    assert_eq!(gltf["nodes"][1]["name"], "Beam B");
    assert_eq!(gltf["nodes"][0]["mesh"], 0);
    assert_eq!(gltf["nodes"][1]["mesh"], 0);
    assert_eq!(gltf["nodes"][1]["matrix"][12], 0.02);
    assert_eq!(gltf["nodes"][1]["matrix"][13], 0.04);
    assert_eq!(gltf["nodes"][1]["matrix"][14], -0.03);
    let minimum = gltf["accessors"][0]["min"].as_array().unwrap();
    let maximum = gltf["accessors"][0]["max"].as_array().unwrap();
    assert!((minimum[2].as_f64().unwrap() + 0.01).abs() < 1.0e-8);
    assert!((maximum[0].as_f64().unwrap() - 0.01).abs() < 1.0e-8);
    assert!((maximum[1].as_f64().unwrap() - 0.01).abs() < 1.0e-8);
    assert!(first.loss_report.contains("unique_geometry_count=1"));
    assert!(first.loss_report.contains("occurrence_body_count=2"));
}

#[test]
fn glb_preserves_group_hierarchy_with_local_transforms() {
    let mut document = seeded_document(None, None);
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateGroup {
                id: GroupId(20),
                name: "Frame".into(),
                transform: Transform::from_translation(100.0, 0.0, 0.0).unwrap(),
                parent: None,
            },
            CanonicalCommand::SetOccurrenceParent {
                id: FIRST,
                parent: Some(GroupId(20)),
            },
            CanonicalCommand::SetOccurrenceParent {
                id: SECOND,
                parent: Some(GroupId(20)),
            },
        ]))
        .unwrap();
    let snapshot = document.current();
    let package = current_package(&snapshot);
    let occurrences = snapshot.scene_query();
    let instances = occurrences
        .iter()
        .map(|occurrence| ExactGlbInstance {
            package: &package,
            occurrence,
        })
        .collect::<Vec<_>>();

    let export = exact_model_glb_export(&snapshot, &instances).unwrap();
    let gltf = glb_json(&export.glb);
    assert_eq!(gltf["scenes"][0]["nodes"], serde_json::json!([0]));
    assert_eq!(gltf["nodes"][0]["name"], "Frame");
    assert_eq!(gltf["nodes"][0]["children"], serde_json::json!([1, 2]));
    assert_eq!(gltf["nodes"][0]["matrix"][12], 0.1);
    assert_eq!(gltf["nodes"][1]["name"], "Beam A");
    assert_eq!(gltf["nodes"][1]["matrix"][12], 0.0);
    assert_eq!(gltf["nodes"][2]["name"], "Beam B");
    assert_eq!(gltf["nodes"][2]["matrix"][12], 0.02);
    assert!(
        export
            .loss_report
            .contains("hierarchy=canonical global groups")
    );
}

#[test]
fn glb_preserves_occurrence_colors_without_duplicating_geometry_buffers() {
    let document = seeded_document(Some([255, 0, 0]), Some([0, 0, 255]));
    let snapshot = document.current();
    let package = current_package(&snapshot);
    let occurrences = snapshot.scene_query();
    let instances = occurrences
        .iter()
        .map(|occurrence| ExactGlbInstance {
            package: &package,
            occurrence,
        })
        .collect::<Vec<_>>();

    let export = exact_model_glb_export(&snapshot, &instances).unwrap();
    let gltf = glb_json(&export.glb);
    assert_eq!(gltf["materials"].as_array().unwrap().len(), 2);
    assert_eq!(gltf["meshes"].as_array().unwrap().len(), 2);
    assert_eq!(gltf["accessors"].as_array().unwrap().len(), 2);
    assert_eq!(
        gltf["meshes"][0]["primitives"][0]["attributes"],
        gltf["meshes"][1]["primitives"][0]["attributes"]
    );
    assert_eq!(gltf["materials"][0]["name"], "Ketchup #FF0000");
    assert_eq!(gltf["materials"][1]["name"], "Ketchup #0000FF");
}

#[test]
fn exported_glb_imports_as_one_persistent_undoable_mesh_scene() {
    let source_document = seeded_document(None, None);
    let source_snapshot = source_document.current();
    let package = current_package(&source_snapshot);
    let scene = source_snapshot.scene_query();
    let instances = scene
        .iter()
        .map(|occurrence| ExactGlbInstance {
            package: &package,
            occurrence,
        })
        .collect::<Vec<_>>();
    let export = exact_model_glb_export(&source_snapshot, &instances).unwrap();

    let inspection = inspect_glb(&export.glb).unwrap();
    assert_eq!(inspection.mesh_primitive_count(), 1);
    assert_eq!(inspection.node_count(), 2);
    assert_eq!(inspection.instance_count(), 2);
    assert_eq!(inspection.triangle_count(), package.triangles().len());

    let mut imported = DocumentStore::new();
    let before = imported.current().canonical_digest();
    let batch = plan_glb_import(&imported.current(), &export.glb, "round-trip.glb").unwrap();
    let repeated = plan_glb_import(&imported.current(), &export.glb, "round-trip.glb").unwrap();
    assert_eq!(batch.digest(), repeated.digest());
    let proposal = imported.prepare_proposal(batch).unwrap();
    assert_eq!(imported.current().canonical_digest(), before);
    imported.commit_verified_proposal(&proposal).unwrap();

    let committed = imported.current();
    assert_eq!(imported.visible_undo_steps(), 1);
    assert_eq!(committed.definitions().count(), 1);
    assert_eq!(committed.features().count(), 1);
    assert_eq!(committed.groups().count(), 2);
    assert_eq!(committed.occurrences().count(), 2);
    let receipt = committed.import_receipts().next().unwrap();
    assert_eq!(receipt.format(), ImportFormat::Glb);
    assert_eq!(receipt.units().source_unit(), ImportLengthUnit::Metre);
    let mesh = committed
        .features()
        .find_map(|feature| match feature.kind() {
            FeatureKind::MeshBody(spec) => Some(spec),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        mesh.authority,
        MeshAuthority::ImportedGlb {
            import_id: receipt.id()
        }
    );
    assert_eq!(mesh.triangles.len(), package.triangles().len());
    assert!(matches!(
        recognize_mesh_body(mesh, 1.0e-6),
        MeshRecognition::Candidate {
            candidate: MeshRecognitionCandidate {
                kind: RecognizedMeshKind::Box,
                ..
            },
            ..
        }
    ));
    assert!(
        mesh.vertices_mm
            .iter()
            .flatten()
            .all(|value| { value.is_finite() && *value >= -1.0e-6 && *value <= 10.0 + 1.0e-6 })
    );
    let translated = committed
        .groups()
        .find(|group| group.name() == "Beam B")
        .unwrap();
    assert!((translated.transform().matrix()[3] - 20.0).abs() < 1.0e-6);
    assert!((translated.transform().matrix()[7] - 30.0).abs() < 1.0e-6);
    assert!((translated.transform().matrix()[11] - 40.0).abs() < 1.0e-6);

    let committed_digest = committed.canonical_digest();
    let encoded = persistence::save(&committed);
    let reopened = persistence::load(&encoded).unwrap();
    assert_eq!(reopened.source_schema(), persistence::OLDEST_WRITTEN_SCHEMA);
    assert_eq!(reopened.snapshot().canonical_digest(), committed_digest);
    assert_eq!(imported.undo().unwrap().canonical_digest(), before);
    assert_eq!(
        imported.redo().unwrap().canonical_digest(),
        committed_digest
    );
}

#[test]
fn glb_accepts_ignored_blender_attributes_and_isolates_the_selected_scene() {
    let source = rewrite_glb_json(&sample_glb(), |document| {
        let position = document["meshes"][0]["primitives"][0]["attributes"]["POSITION"]
            .as_u64()
            .unwrap() as usize;
        document["meshes"][0]["primitives"][0]["attributes"]["NORMAL"] =
            serde_json::json!(position);
        let mut texcoords = document["accessors"][position].clone();
        texcoords["type"] = serde_json::json!("VEC2");
        texcoords.as_object_mut().unwrap().remove("min");
        texcoords.as_object_mut().unwrap().remove("max");
        let texcoords_index = document["accessors"].as_array().unwrap().len();
        document["accessors"]
            .as_array_mut()
            .unwrap()
            .push(texcoords);
        document["meshes"][0]["primitives"][0]["attributes"]["TEXCOORD_0"] =
            serde_json::json!(texcoords_index);

        let mut ignored_mesh = document["meshes"][0].clone();
        ignored_mesh["name"] = serde_json::json!("Unselected unsupported lines");
        ignored_mesh["primitives"][0]["mode"] = serde_json::json!(1);
        let ignored_mesh_index = document["meshes"].as_array().unwrap().len();
        document["meshes"]
            .as_array_mut()
            .unwrap()
            .push(ignored_mesh);
        document["nodes"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({
                "name": "Unselected unsupported node",
                "mesh": ignored_mesh_index
            }));
    });

    let inspection = inspect_glb(&source).unwrap();
    let codes = inspection
        .diagnostics()
        .iter()
        .map(|diagnostic| diagnostic.code())
        .collect::<Vec<_>>();
    assert!(codes.contains(&"glb_vertex_attributes_ignored"));
    assert!(codes.contains(&"glb_unselected_meshes_ignored"));
    assert!(codes.contains(&"glb_unselected_nodes_ignored"));
}

/// Review 2026-10-09 (GLB-1): Blender writes one primitive per material, so a
/// box with two materials came as two open halves, and one pane of glass (an
/// open surface) refused the whole scene with a confusing document error.
#[test]
fn glb_joins_material_pieces_and_leaves_out_an_open_surface() {
    let source = rewrite_glb_json(&sample_glb(), |document| {
        let primitive = document["meshes"][0]["primitives"][0].clone();
        let indices = primitive["indices"].as_u64().unwrap() as usize;
        let accessor = document["accessors"][indices].clone();
        let count = accessor["count"].as_u64().unwrap();
        let size = match accessor["componentType"].as_u64().unwrap() {
            5121 => 1,
            5123 => 2,
            _ => 4,
        };
        let offset = accessor["byteOffset"].as_u64().unwrap_or(0);
        let half = count / 6 * 3;
        let piece = |first: u64, count: u64| {
            let mut piece = accessor.clone();
            piece["byteOffset"] = serde_json::json!(offset + first * size);
            piece["count"] = serde_json::json!(count);
            piece.as_object_mut().unwrap().remove("min");
            piece.as_object_mut().unwrap().remove("max");
            piece
        };
        let accessors = document["accessors"].as_array_mut().unwrap();
        let first = accessors.len();
        accessors.push(piece(0, half));
        accessors.push(piece(half, count - half));
        accessors.push(piece(0, 6));
        document["materials"] = serde_json::json!([
            {"name": "wood", "pbrMetallicRoughness": {"baseColorFactor": [0.5, 0.3, 0.1, 1.0]}},
            {"name": "paint", "pbrMetallicRoughness": {"baseColorFactor": [0.9, 0.9, 0.9, 1.0]}}
        ]);
        let with = |accessor: usize, material: usize| {
            let mut split = primitive.clone();
            split["indices"] = serde_json::json!(accessor);
            split["material"] = serde_json::json!(material);
            split
        };
        document["meshes"][0]["primitives"] =
            serde_json::json!([with(first, 0), with(first + 1, 1)]);
        let glass = document["meshes"].as_array().unwrap().len();
        document["meshes"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({"name": "glass", "primitives": [with(first + 2, 1)]}));
        let node = document["nodes"].as_array().unwrap().len();
        document["nodes"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({"name": "pane", "mesh": glass}));
        document["scenes"][0]["nodes"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!(node));
    });

    // The box comes as one solid and the pane as an open sheet (U4c), not left out.
    let inspection = inspect_glb(&source).unwrap();
    assert_eq!(inspection.mesh_primitive_count(), 2);
    let codes = inspection
        .diagnostics()
        .iter()
        .map(|diagnostic| diagnostic.code())
        .collect::<Vec<_>>();
    assert!(codes.contains(&"glb_material_pieces_joined"), "{codes:?}");
    assert!(codes.contains(&"glb_open_surfaces_imported"), "{codes:?}");
    assert!(
        !codes.contains(&"glb_non_solid_pieces_skipped"),
        "{codes:?}"
    );
    // The painted half keeps its colour, as a picture of one pixel (review 2026-11-12 P3:
    // the box came all in wood).
    let pictures = inspection.shown_images();
    assert_eq!(pictures.len(), 1);
    let paint =
        ketchup_manufacturing::presentation::PresentationTexture::decode(&pictures[0], "image/png")
            .unwrap();
    assert_eq!(paint.size(), [1, 1]);
    assert_eq!(paint.rgba(), [243, 243, 243, 255]);
    let imported = DocumentStore::new();
    plan_glb_import(&imported.current(), &source, "two-materials.glb").unwrap();
}

/// Review 2026-10-09 (P3): a transparent material, even an unused one, and a
/// chunk of an unknown type (which readers must skip) refused the whole file.
#[test]
fn glb_imports_transparent_materials_and_skips_unknown_chunks() {
    let mut source = rewrite_glb_json(&sample_glb(), |document| {
        document["materials"] = serde_json::json!([
            {"name": "glass", "alphaMode": "BLEND",
             "pbrMetallicRoughness": {"baseColorFactor": [1.0, 1.0, 1.0, 0.4]}},
            {"name": "leaves", "alphaMode": "MASK"}
        ]);
    });
    let extra = b"XTRA\0\0\0\0";
    source.extend_from_slice(&4_u32.to_le_bytes());
    source.extend_from_slice(&extra[..4]);
    source.extend_from_slice(&extra[4..]);
    let total = source.len() as u32;
    source[8..12].copy_from_slice(&total.to_le_bytes());

    let inspection = inspect_glb(&source).unwrap();
    let codes = inspection
        .diagnostics()
        .iter()
        .map(|diagnostic| diagnostic.code())
        .collect::<Vec<_>>();
    assert!(
        codes.contains(&"glb_material_transparency_ignored"),
        "{codes:?}"
    );
    let imported = DocumentStore::new();
    plan_glb_import(&imported.current(), &source, "glass.glb").unwrap();

    let unknown_mode = rewrite_glb_json(&sample_glb(), |document| {
        document["materials"] = serde_json::json!([{"alphaMode": "GLOW"}]);
    });
    assert_eq!(
        inspect_glb(&unknown_mode),
        Err(GlbImportError::UnsupportedFeature)
    );
}

#[test]
fn glb_rejects_future_minimum_versions_numerically() {
    let source = rewrite_glb_json(&sample_glb(), |document| {
        document["asset"]["minVersion"] = serde_json::json!("10.0");
    });
    assert_eq!(
        inspect_glb(&source),
        Err(GlbImportError::UnsupportedVersion)
    );
}

#[test]
fn glb_malformed_json_reports_the_parser_reason() {
    let mut source = sample_glb();
    // The JSON chunk data starts after the 12-byte header and the 8-byte chunk header.
    source[20] = b'x';
    let error = inspect_glb(&source).unwrap_err();
    let GlbImportError::MalformedJson(reason) = &error else {
        panic!("unexpected error {error:?}");
    };
    assert!(reason.contains("line 1 column 1"), "{reason}");
    assert!(error.to_string().ends_with(reason.as_str()), "{error}");
}

/// The sample GLB rewritten as a SketchUp model is laid out: a root holding `groups`
/// groups, each placing the sample mesh, whose one primitive is repeated `primitives`
/// times.
fn grouped_scene(groups: usize, primitives: usize) -> Vec<u8> {
    rewrite_glb_json(&sample_glb(), |document| {
        let placement = document["nodes"][0].clone();
        let primitive = document["meshes"][0]["primitives"][0].clone();
        document["meshes"][0]["primitives"] = Value::Array(vec![primitive; primitives]);
        let mut nodes = vec![serde_json::json!({
            "name": "Building",
            "children": (0..groups).map(|group| 1 + 2 * group).collect::<Vec<_>>(),
        })];
        for group in 0..groups {
            nodes.push(serde_json::json!({
                "name": format!("Group {group}"),
                "translation": [group as f64 * 0.01, 0.0, 0.0],
                "children": [2 + 2 * group],
            }));
            let mut node = placement.clone();
            node["name"] = serde_json::json!(format!("Part {group}"));
            nodes.push(node);
        }
        document["nodes"] = Value::Array(nodes);
        document["scenes"][0]["nodes"] = serde_json::json!([0]);
    })
}

/// A chain of `depth` nodes, each the only child of the one above, the last placing
/// the sample mesh.
fn nested_scene(depth: usize) -> Vec<u8> {
    rewrite_glb_json(&sample_glb(), |document| {
        let mut placement = document["nodes"][0].clone();
        placement["name"] = serde_json::json!("Part");
        let mut nodes = (1..depth)
            .map(|level| serde_json::json!({ "name": format!("Level {level}"), "children": [level] }))
            .collect::<Vec<_>>();
        nodes.push(placement);
        document["nodes"] = Value::Array(nodes);
        document["scenes"][0]["nodes"] = serde_json::json!([0]);
    })
}

#[test]
fn glb_of_more_groups_than_one_edit_imports_in_one_undo_step() {
    // A SketchUp terrace: 1,075 nodes and 82,000 triangles. The count of groups is no
    // load; the geometry and the commands are.
    let groups = 1_100;
    let source = grouped_scene(groups, 1);
    let inspection = inspect_glb(&source).unwrap();
    assert_eq!(inspection.node_count(), 2 * groups + 1);
    assert_eq!(inspection.instance_count(), groups);

    let mut document = DocumentStore::new();
    let batch = plan_glb_import(&document.current(), &source, "terrace.glb").unwrap();
    document.apply_batch(&batch).unwrap();
    let committed = document.current();
    assert_eq!(document.visible_undo_steps(), 1);
    assert_eq!(committed.definitions().count(), 1);
    assert_eq!(committed.groups().count(), 2 * groups + 1);
    assert_eq!(committed.occurrences().count(), groups);
}

#[test]
fn glb_placing_more_triangles_than_an_export_writes_is_refused() {
    // Enough mesh parts per group that the groups crossing the triangle limit stay far
    // under the node limit, which would otherwise refuse the scene first.
    let primitives = 512;
    let placed_per_group = primitives * inspect_glb(&sample_glb()).unwrap().triangle_count();
    let groups = limits::EXPORT_TRIANGLES / placed_per_group + 1;
    let error = inspect_glb(&grouped_scene(groups, primitives)).unwrap_err();
    assert_eq!(
        error,
        GlbImportError::TooLarge(GlbExcess {
            measure: GlbMeasure::PlacedTriangles,
            at_least: groups * placed_per_group,
            limit: limits::EXPORT_TRIANGLES,
        })
    );
    // R1110-SKP-401: the refusal names what is too many, how many and the most, and
    // what to do (§2).
    assert_names_count_limit_and_advice(
        &error,
        "placed triangles",
        groups * placed_per_group,
        limits::EXPORT_TRIANGLES,
    );
}

#[test]
fn glb_expanding_beyond_the_commands_of_one_import_is_refused() {
    let primitives = 64;
    let groups = ProposalBudget::DRAWING_IMPORT.max_commands / primitives + 1;
    let error = inspect_glb(&grouped_scene(groups, primitives)).unwrap_err();
    // Each mesh part makes a mesh and a body, each node a group, each placed part an
    // occurrence.
    let outputs = 2 * primitives + (2 * groups + 1) + groups * primitives;
    assert_eq!(
        error,
        GlbImportError::TooLarge(GlbExcess {
            measure: GlbMeasure::Outputs,
            at_least: outputs,
            limit: MAX_IMPORT_RECEIPT_OUTPUTS,
        })
    );
    assert_names_count_limit_and_advice(
        &error,
        "objects to create",
        outputs,
        MAX_IMPORT_RECEIPT_OUTPUTS,
    );
}

#[test]
fn glb_nested_deeper_than_an_instance_path_is_refused() {
    assert!(inspect_glb(&nested_scene(limits::INSTANCE_PATH_STEPS)).is_ok());
    let error = inspect_glb(&nested_scene(limits::INSTANCE_PATH_STEPS + 1)).unwrap_err();
    assert_eq!(
        error,
        GlbImportError::TooLarge(GlbExcess {
            measure: GlbMeasure::Nesting,
            at_least: limits::INSTANCE_PATH_STEPS + 1,
            limit: limits::INSTANCE_PATH_STEPS,
        })
    );
    assert_names_count_limit_and_advice(
        &error,
        "levels of nested groups",
        limits::INSTANCE_PATH_STEPS + 1,
        limits::INSTANCE_PATH_STEPS,
    );
}

#[test]
fn three_hundred_coloured_components_import() {
    // R1110-SKP-401: 300 painted cubes, each a node placing a coloured mesh, were
    // refused as beyond the output envelope.
    let source = rewrite_glb_json(&grouped_scene(300, 1), |document| {
        document["materials"] = serde_json::json!([{
            "pbrMetallicRoughness": { "baseColorFactor": [0.8, 0.2, 0.1, 1.0] }
        }]);
        document["meshes"][0]["primitives"][0]["material"] = serde_json::json!(0);
    });
    let mut document = DocumentStore::new();
    let batch = plan_glb_import(&document.current(), &source, "cubes.glb").unwrap();
    document.apply_batch(&batch).unwrap();
    assert_eq!(document.current().occurrences().count(), 300);
}

fn assert_names_count_limit_and_advice(
    error: &GlbImportError,
    measure: &str,
    found: usize,
    limit: usize,
) {
    let message = error.to_string();
    for part in [measure, &found.to_string(), &limit.to_string()] {
        assert!(message.contains(part), "{message:?} does not name {part:?}");
    }
    assert!(
        message.contains(" then import "),
        "{message:?} gives no advice"
    );
}

#[test]
fn committed_blender_compatible_house_glb_is_importable() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../artifacts/blender/garden-studio-colored.glb");
    let source = std::fs::read(path).unwrap();
    let inspection = inspect_glb(&source).unwrap();
    assert!(inspection.mesh_primitive_count() >= 100);
    assert_eq!(inspection.instance_count(), 140);
    assert!(inspection.triangle_count() > 1_000);

    let mut document = DocumentStore::new();
    let batch = plan_glb_import(&document.current(), &source, "garden-studio-colored.glb").unwrap();
    document.apply_batch(&batch).unwrap();
    assert_eq!(document.current().occurrences().count(), 140);
}

#[test]
fn glb_rejects_exact_results_from_an_older_snapshot() {
    let mut document = seeded_document(None, None);
    let old_snapshot = document.current();
    let package = current_package(&old_snapshot);
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::RenameDefinition {
                id: DEFINITION,
                name: "Changed beam".into(),
            },
        ]))
        .unwrap();
    let current = document.current();
    let occurrences = current.scene_query();
    let instances = occurrences
        .iter()
        .map(|occurrence| ExactGlbInstance {
            package: &package,
            occurrence,
        })
        .collect::<Vec<_>>();

    assert_eq!(
        exact_model_glb_export(&current, &instances),
        Err(ExactProductError::StaleResult)
    );
}

#[test]
fn mesh_exports_reject_instance_expansion_beyond_bounded_limits() {
    let document = seeded_document(None, None);
    let snapshot = document.current();
    let package = current_package(&snapshot);
    let occurrence = snapshot.scene_query().remove(0);
    let glb_instances = vec![
        ExactGlbInstance {
            package: &package,
            occurrence: &occurrence,
        };
        limits::EXPORT_INSTANCES + 1
    ];
    assert_eq!(
        exact_model_glb_export(&snapshot, &glb_instances),
        Err(ExactProductError::ExportResourceLimit)
    );

    let stl_bodies = vec![(&package, Transform::identity()); limits::EXPORT_INSTANCES + 1];
    assert_eq!(
        exact_model_stl_export(&snapshot, &stl_bodies),
        Err(ExactProductError::ExportResourceLimit)
    );
}
