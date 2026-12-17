use ketchup_view_format::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub(crate) fn path(root_occurrence_id: u64) -> InstancePath {
    InstancePath {
        root_occurrence_id,
        steps: vec![],
    }
}

pub(crate) fn camera() -> Camera {
    Camera {
        eye_mm: [200.0, -300.0, 200.0],
        target_mm: [0.0; 3],
        up: [0.0, 0.0, 1.0],
        projection: Projection::Orthographic {
            short_span_mm: 400.0,
        },
    }
}

fn manifest(digest: String, document_id: u64, revision: u64) -> Manifest {
    Manifest {
        source: Source {
            document_id,
            revision,
            canonical_digest: digest,
        },
        definitions: vec![Definition {
            id: 1,
            name: "Shared component".into(),
            note: Some("Author's definition note — mäkčeň".into()),
            material: Some("HPL".into()),
            color_srgb: Some([128, 80, 90]),
            local_dimensions: Some(LocalDimensions::AuthoredAxes { size_mm: [10.0; 3] }),
        }],
        occurrences: vec![10, 11]
            .into_iter()
            .enumerate()
            .map(|(glb_node, root)| Occurrence {
                name: format!("Occurrence {root}"),
                path: path(root),
                definition_id: 1,
                glb_node,
                note: (root == 11).then(|| "Instance note".into()),
                material: None,
                color_srgb: None,
                attributes: std::collections::BTreeMap::from([("texture_axis".into(), "x".into())]),
            })
            .collect(),
        scenes: vec![Scene {
            id: 1,
            name: "Detail".into(),
            camera: camera(),
            hidden: vec![path(11)],
            style: DisplayStyle::ShadedEdges,
            section: Some(Section {
                normal: [0.0, 0.0, 1.0],
                offset_mm: 8.0,
            }),
            visible_dimensions: vec![4],
        }],
        dimensions: vec![Dimension {
            id: 4,
            from: Anchor {
                occurrence: Some(path(10)),
                point_mm: [0.0; 3],
            },
            to: Anchor {
                occurrence: Some(path(10)),
                point_mm: [10.0, 0.0, 0.0],
            },
            label_offset_mm: [0.0, 3.0, 0.0],
            value_mm: 10.0,
            display_unit: LengthUnit::Inch,
        }],
        start_scene: Some(1),
        fitted_projection: None,
    }
}

pub(crate) fn encode_glb(doc: &Value, binary: &[u8]) -> Vec<u8> {
    let mut json = serde_json::to_vec(doc).expect("json");
    while !json.len().is_multiple_of(4) {
        json.push(b' ');
    }
    let mut data = b"glTF".to_vec();
    data.extend_from_slice(&2_u32.to_le_bytes());
    data.extend_from_slice(
        &u32::try_from(28 + json.len() + binary.len())
            .expect("length")
            .to_le_bytes(),
    );
    data.extend_from_slice(
        &u32::try_from(json.len())
            .expect("json length")
            .to_le_bytes(),
    );
    data.extend_from_slice(b"JSON");
    data.extend(json);
    data.extend_from_slice(
        &u32::try_from(binary.len())
            .expect("binary length")
            .to_le_bytes(),
    );
    data.extend_from_slice(b"BIN\0");
    data.extend_from_slice(binary);
    data
}

pub(crate) fn fixture() -> (Manifest, Value, Vec<u8>) {
    let digest = "a".repeat(16);
    let identity = [
        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ];
    let doc = json!({
        "asset": {"version":"2.0","generator":"Ketchup","extras":{
            "ketchupSourceDigest":digest,"ketchupSourceUnit":"millimetre","unit":"metre","upAxis":"Y"}},
        "scene":0,"scenes":[{"name":"Ketchup model","nodes":[0,1]}],
        "nodes":[{"name":"First","matrix":identity,"mesh":0,"extras":{"ketchupEntity":"occurrence","ketchupDefinitionId":1,"ketchupInstancePath":"occurrence:10"}},
                 {"name":"Second","matrix":identity,"mesh":0,"extras":{"ketchupEntity":"occurrence","ketchupDefinitionId":1,"ketchupInstancePath":"occurrence:11"}}],
        "meshes":[{"name":"Shared","primitives":[{"attributes":{"POSITION":0},"indices":1,"mode":4}]}],
        "buffers":[{"byteLength":48}],
        "bufferViews":[{"buffer":0,"byteOffset":0,"byteLength":36,"target":34962},
                       {"buffer":0,"byteOffset":36,"byteLength":12,"target":34963}],
        "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"},
                     {"bufferView":1,"componentType":5125,"count":3,"type":"SCALAR"}]
    });
    let mut binary = Vec::new();
    for v in [0.0_f32, 0.0, 0.0, 0.01, 0.0, 0.0, 0.0, 0.01, 0.0] {
        binary.extend_from_slice(&v.to_le_bytes());
    }
    for index in [0_u32, 1, 2] {
        binary.extend_from_slice(&index.to_le_bytes());
    }
    (manifest(digest, 22, 5), doc, binary)
}

fn raw_package(manifest: &[u8], glb: &[u8]) -> Vec<u8> {
    let mut bytes = b"KETCHUPVIEW".to_vec();
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(
        &u32::try_from(manifest.len())
            .expect("manifest length")
            .to_le_bytes(),
    );
    bytes.extend_from_slice(&u32::try_from(glb.len()).expect("glb length").to_le_bytes());
    let mut checksum = Sha256::new();
    checksum.update(manifest);
    checksum.update(glb);
    bytes.extend_from_slice(&checksum.finalize());
    bytes.extend_from_slice(manifest);
    bytes.extend_from_slice(glb);
    bytes
}

fn bytes(package: &Package) -> Vec<u8> {
    let mut bytes = Vec::new();
    package.write(&mut bytes).expect("write");
    bytes
}

#[test]
fn renderer_decode_borrows_shared_buffers_and_composes_out_of_order_nodes() {
    let (mut manifest, mut doc, mut binary) = fixture();
    let mut first = doc["nodes"][0].clone();
    let mut second = doc["nodes"][1].clone();
    first["children"] = json!([0]);
    first["matrix"] = json!([
        0.0, 0.0, -1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.1, 0.2, 0.3, 1.0
    ]);
    second["children"] = json!([2]);
    first.as_object_mut().unwrap().remove("mesh");
    second.as_object_mut().unwrap().remove("mesh");
    let body = json!({"matrix":[1.0,0.0,0.0,0.0, 0.0,1.0,0.0,0.0,
        0.0,0.0,1.0,0.0, 0.002,0.003,0.004,1.0],"mesh":0});
    doc["nodes"] = json!([body, first, body, second]);
    doc["scenes"][0]["nodes"] = json!([1, 3]);
    manifest.occurrences[0].glb_node = 1;
    manifest.occurrences[1].glb_node = 3;
    for index in [0_u32, 1] {
        binary.extend_from_slice(&index.to_le_bytes());
    }
    doc["buffers"][0]["byteLength"] = json!(56);
    doc["bufferViews"].as_array_mut().unwrap().push(json!({
        "buffer":0,"byteOffset":48,"byteLength":8,"target":34963}));
    doc["accessors"].as_array_mut().unwrap().push(json!({
        "bufferView":2,"componentType":5125,"count":2,"type":"SCALAR"}));
    doc["meshes"][0]["primitives"]
        .as_array_mut()
        .unwrap()
        .push(json!({
        "attributes":{"POSITION":0},"indices":2,"mode":1}));
    let package = Package {
        manifest,
        glb: encode_glb(&doc, &binary),
    };
    let saved = bytes(&package);
    let package = Package::read(saved.as_slice()).expect("package");
    let geometry = package.geometry().expect("renderer data");
    assert_eq!(geometry.nodes[0].mesh, geometry.nodes[2].mesh);
    assert_eq!(geometry.nodes[0].parent, Some(1));
    assert_eq!(geometry.traversal, [1, 3, 0, 2]);
    for (actual, expected) in geometry.nodes[0].world_matrix[12..15]
        .iter()
        .zip([0.104, 0.203, 0.298])
    {
        assert!((actual - expected).abs() < 1e-12);
    }
    let triangle = &geometry.meshes[0][0];
    let edge = &geometry.meshes[0][1];
    assert_eq!(triangle.topology, PrimitiveTopology::Triangles);
    assert_eq!(edge.topology, PrimitiveTopology::Lines);
    assert_eq!(
        triangle.position_bytes().as_ptr(),
        edge.position_bytes().as_ptr()
    );
    let start = package.glb.as_ptr() as usize;
    let data = triangle.position_bytes().as_ptr() as usize;
    assert!(data >= start && data + triangle.position_bytes().len() <= start + package.glb.len());
    assert_eq!(
        triangle.positions().collect::<Vec<_>>(),
        [[0.0, 0.0, 0.0], [0.01, 0.0, 0.0], [0.0, 0.01, 0.0]]
    );
    assert_eq!(triangle.indices().collect::<Vec<_>>(), [0, 1, 2]);
    assert_eq!(edge.indices().collect::<Vec<_>>(), [0, 1]);
}

/// Asserts that `result` is refused by the check it is meant to reach: the
/// rejection names `target`, and `detail` appears in its reason or causes.
/// A bare `is_err()` would also pass when an earlier, unrelated check refuses.
#[track_caller]
fn assert_refused<T>(result: Result<T, ketchup_rejection::Rejection>, target: &str, detail: &str) {
    let Err(rejection) = result else {
        panic!("accepted; expected a refusal at {target} ({detail})");
    };
    let explanation = format!(
        "{} {}",
        rejection.reason_text(),
        rejection.causes().join(" ")
    );
    assert!(
        rejection.code() == "viewer.package.invalid"
            && rejection.target_name() == target
            && explanation.contains(detail),
        "expected {target} ({detail}), got {} at {}: {explanation}",
        rejection.code(),
        rejection.target_name()
    );
}

#[test]
fn renderer_decode_revalidates_mutated_public_package_fields() {
    let (mut manifest, mut doc, binary) = fixture();
    manifest.occurrences[0].glb_node = usize::MAX;
    let package = Package {
        manifest,
        glb: encode_glb(&doc, &binary),
    };
    assert_refused(
        package.geometry(),
        "occurrences.glb_node",
        "Missing geometry node",
    );
    let (manifest, _, _) = fixture();
    doc["buffers"][0]["uri"] = json!("file:///private/model.bin");
    let package = Package {
        manifest: manifest.clone(),
        glb: encode_glb(&doc, &binary),
    };
    assert_refused(package.geometry(), "glb.json", "`uri`");
    doc["buffers"][0].as_object_mut().unwrap().remove("uri");
    doc["accessors"][0]["count"] = json!(u32::MAX);
    let package = Package {
        manifest: manifest.clone(),
        glb: encode_glb(&doc, &binary),
    };
    assert_refused(package.geometry(), "glb.accessors", "processing limit");
    doc["accessors"][0]["count"] = json!(3);
    let mut invalid = binary;
    invalid[..4].copy_from_slice(&f32::NAN.to_le_bytes());
    let package = Package {
        manifest,
        glb: encode_glb(&doc, &invalid),
    };
    assert_refused(package.geometry(), "glb.positions", "Non-finite");
}

#[test]
fn offline_roundtrip_preserves_scenes_notes_units_and_shared_occurrences() {
    let (manifest, doc, binary) = fixture();
    let package = Package {
        manifest,
        glb: encode_glb(&doc, &binary),
    };
    let saved = bytes(&package);
    assert!(Package::has_signature(&saved));
    assert!(!Package::has_signature(
        b"{\"format\": \"ketchup-comments\"}"
    ));
    assert!(!Package::has_signature(&saved[..5]));
    let reopened = Package::read(saved.as_slice()).expect("read");
    assert_eq!(reopened, package);
    assert_eq!(
        reopened.manifest.occurrences[1].note.as_deref(),
        Some("Instance note")
    );
    assert_eq!(
        reopened.manifest.dimensions[0].display_unit,
        LengthUnit::Inch
    );
    assert_eq!(reopened.manifest.scenes[0].hidden, vec![path(11)]);
    assert_eq!(
        reopened.manifest.definitions[0].local_dimensions,
        Some(LocalDimensions::AuthoredAxes { size_mm: [10.0; 3] })
    );
}

#[test]
fn real_export_dimensions_and_camera_roundtrip_without_float_drift() {
    let (mut manifest, doc, binary) = fixture();
    manifest.definitions[0].local_dimensions = Some(LocalDimensions::AuthoredAxes {
        size_mm: [654.3767280093307, 1528.9853375461387, 12.0],
    });
    manifest.scenes[0].camera.target_mm[1] = 3970.2126872349427;
    manifest.scenes[0].camera.projection = Projection::Orthographic {
        short_span_mm: 21490.237817102257,
    };
    let package = Package {
        manifest,
        glb: encode_glb(&doc, &binary),
    };
    assert_eq!(Package::read(bytes(&package).as_slice()).unwrap(), package);
}

/// VW-10: an opened package keeps the identity it was read with: the
/// verified checksum when the manifest is stored as Kečup encodes it, hashed
/// again when another writer stored it otherwise. Written again, it is the
/// same file, and comments bind to it as to the package.
#[test]
fn an_identified_package_keeps_the_export_identity_it_was_read_with() {
    let (manifest, doc, binary) = fixture();
    let package = Package {
        manifest,
        glb: encode_glb(&doc, &binary),
    };
    let expected = package.payload_sha256().unwrap();
    let saved = bytes(&package);
    let (identified, none) = IdentifiedPackage::read_with_comments(saved.as_slice()).unwrap();
    assert!(none.is_none());
    assert_eq!(identified.payload_sha256(), expected);
    assert_eq!(identified.package(), &package);
    let mut again = Vec::new();
    identified.write(&mut again).unwrap();
    assert_eq!(again, saved);

    // The same manifest indented: another file checksum, the same identity.
    let indented = serde_json::to_vec_pretty(&package.manifest).unwrap();
    let raw = raw_package(&indented, &package.glb);
    assert_ne!(raw[21..53], saved[21..53]);
    let (identified, _) = IdentifiedPackage::read_with_comments(raw.as_slice()).unwrap();
    assert_eq!(identified.payload_sha256(), expected);
    assert_eq!(IdentifiedPackage::new(package.clone()).unwrap(), identified);

    let comments = Comments::new(&identified).unwrap();
    assert_eq!(comments.export.package_sha256, expected);
    let mut copy = Vec::new();
    identified
        .write_with_comments(&mut copy, &comments)
        .unwrap();
    let mut plain_copy = Vec::new();
    package
        .write_with_comments(&mut plain_copy, &comments)
        .unwrap();
    assert_eq!(copy, plain_copy);
    assert!(copy.starts_with(&saved));
    let (_, carried) = Package::read_with_comments(copy.as_slice()).unwrap();
    assert_eq!(carried, Some(comments));
}

#[test]
fn aspect_changes_preserve_short_axis_framing_without_pixel_state() {
    let mut camera = camera();
    assert_eq!(camera.framing(2.0).expect("wide"), [800.0, 400.0]);
    assert_eq!(camera.framing(0.5).expect("phone"), [400.0, 800.0]);
    camera.projection = Projection::Perspective {
        short_fov_radians: 1.0,
        lens_shift_short: [0.0; 2],
    };
    let wide = camera.framing(2.0).expect("wide");
    let phone = camera.framing(0.5).expect("phone");
    assert_eq!(wide[1], phone[0]);
    assert_eq!(wide[0], phone[1]);
    assert!(camera.framing(f64::NAN).is_err());
}

#[test]
fn corrupt_truncated_oversized_and_unknown_envelopes_are_refused() {
    let (manifest, doc, binary) = fixture();
    let original = bytes(&Package {
        manifest,
        glb: encode_glb(&doc, &binary),
    });
    // The 53-byte header: magic and version, the manifest and GLB lengths, the checksum.
    for len in 0..original.len() {
        let (target, detail) = if len < 53 {
            ("header", "header is incomplete")
        } else {
            ("payload", "payload is truncated")
        };
        assert_refused(Package::read(&original[..len]), target, detail);
    }
    for (index, target, detail) in [
        (0, "version", "magic or version"),
        (11, "version", "magic or version"),
        (21, "checksum", "damaged"),
        (original.len() - 1, "checksum", "damaged"),
    ] {
        let mut damaged = original.clone();
        damaged[index] ^= 0x80;
        assert_refused(Package::read(damaged.as_slice()), target, detail);
    }
    // Shorter than the header but not the start of a package: another format.
    for foreign in [&b"not a package"[..], b"PK\x03\x04", b"glTF", b"X"] {
        assert_refused(Package::read(foreign), "version", "magic or version");
    }
    let mut trailing = original.clone();
    trailing.push(0);
    assert_refused(
        Package::read(trailing.as_slice()),
        "trailing",
        "Trailing data",
    );
    let mut oversized = original[..53].to_vec();
    oversized[13..17].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_refused(
        Package::read(oversized.as_slice()),
        "manifest",
        "package limit",
    );
    oversized = original[..53].to_vec();
    oversized[17..21].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_refused(Package::read(oversized.as_slice()), "glb", "package limit");
}

#[test]
fn source_references_finite_numbers_and_program_fields_are_checked() {
    let (manifest, doc, binary) = fixture();
    let glb = encode_glb(&doc, &binary);
    // Each mutation names the check that must refuse it. JSON cannot carry NaN
    // (serde writes null), so a read refuses NaN as a malformed manifest while
    // a write reaches the finite-number check.
    let unchecked = ("", "");
    for (mutate, (read_target, read_detail), (write_target, write_detail)) in [
        (
            (|m: &mut Manifest| m.occurrences[0].definition_id = 99) as fn(&mut Manifest),
            ("occurrences", "missing definition"),
            unchecked,
        ),
        (
            |m| m.occurrences[0].glb_node = 99,
            ("occurrences.glb_node", "Missing geometry node"),
            unchecked,
        ),
        (
            |m| {
                m.occurrences[0]
                    .attributes
                    .insert("bad\0key".into(), "value".into());
            },
            ("text", "NUL"),
            unchecked,
        ),
        (
            |m| {
                m.occurrences[0]
                    .attributes
                    .insert("key".into(), "v".repeat(65_537));
            },
            ("text", "length limit"),
            unchecked,
        ),
        (
            |m| {
                m.occurrences[0].attributes = (0..1_025)
                    .map(|i| (format!("key{i}"), "v".into()))
                    .collect();
            },
            ("attributes", "too many attributes"),
            unchecked,
        ),
        (
            |m| m.occurrences[0].path.root_occurrence_id = 99,
            ("occurrences.path", "GLB ancestry"),
            unchecked,
        ),
        (
            |m| m.scenes[0].hidden = vec![path(99)],
            ("scenes.references", "missing occurrence"),
            unchecked,
        ),
        (
            |m| m.scenes[0].visible_dimensions = vec![99],
            ("scenes.references", "dimension"),
            unchecked,
        ),
        (
            |m| m.start_scene = Some(99),
            ("start_scene", "starting scene is missing"),
            unchecked,
        ),
        (
            |m| m.dimensions[0].from.occurrence = Some(path(99)),
            ("dimensions.anchor", "missing occurrence"),
            unchecked,
        ),
        (
            |m| m.scenes[0].camera.eye_mm[0] = f64::NAN,
            ("manifest", "null"),
            ("number", "finite"),
        ),
        (
            |m| {
                m.scenes[0].camera.projection = Projection::Perspective {
                    short_fov_radians: 0.8,
                    lens_shift_short: [f64::NAN, 0.0],
                }
            },
            ("manifest", "null"),
            ("number", "finite"),
        ),
        (
            |m| {
                m.scenes[0].camera.projection = Projection::Perspective {
                    short_fov_radians: 0.8,
                    lens_shift_short: [0.0, 1e10],
                }
            },
            ("number", "±1e9 mm"),
            unchecked,
        ),
        (
            |m| m.source.canonical_digest = "b".repeat(16),
            ("source", "does not match the geometry"),
            unchecked,
        ),
        (
            |m| m.definitions.push(m.definitions[0].clone()),
            ("definitions", "unique"),
            unchecked,
        ),
        (
            // A second definition under the same name does not stand in for the
            // one the GLB node was exported from.
            |m| {
                let mut same_name = m.definitions[0].clone();
                same_name.id = 2;
                m.definitions.push(same_name);
                m.occurrences[0].definition_id = 2;
            },
            (
                "occurrences.definition_id",
                "does not match its GLB occurrence",
            ),
            unchecked,
        ),
    ] {
        let mut invalid = manifest.clone();
        mutate(&mut invalid);
        let wire = raw_package(
            &serde_json::to_vec(&invalid).expect("hostile manifest"),
            &glb,
        );
        assert_refused(Package::read(wire.as_slice()), read_target, read_detail);
        let (write_target, write_detail) = if write_target.is_empty() {
            (read_target, read_detail)
        } else {
            (write_target, write_detail)
        };
        let package = Package {
            manifest: invalid,
            glb: glb.clone(),
        };
        assert_refused(package.write(Vec::new()), write_target, write_detail);
    }
    let mut json = serde_json::to_value(&manifest).expect("manifest");
    json["program"] = json!("load external file");
    let invalid = raw_package(&serde_json::to_vec(&json).expect("json"), &glb);
    assert_refused(Package::read(invalid.as_slice()), "manifest", "`program`");
}

#[test]
fn glb_rejects_external_resources_overflow_indices_nan_and_hierarchy_cycles() {
    let (manifest, doc, binary) = fixture();
    let json = serde_json::to_vec(&manifest).expect("manifest");
    for (mutate, target, detail) in [
        (
            (|v: &mut Value| v["buffers"][0]["uri"] = json!("file:///private.bin"))
                as fn(&mut Value),
            "glb.json",
            "`uri`",
        ),
        (
            |v| v["images"] = json!([{"uri":"https://example.invalid/image"}]),
            "glb.json",
            "`images`",
        ),
        (
            |v| v["extensionsRequired"] = json!(["unknown"]),
            "glb.json",
            "`extensionsRequired`",
        ),
        (
            |v| v["asset"]["extras"]["program"] = json!("executable input"),
            "glb.asset.extras",
            "source identity and units",
        ),
        (
            |v| v["nodes"][0]["extras"]["uri"] = json!("file:///private.bin"),
            "glb.nodes.extras",
            "source metadata",
        ),
        (
            |v| v["accessors"][0]["count"] = json!(u64::MAX),
            "glb.accessors",
            "processing limit",
        ),
        (
            |v| v["bufferViews"][0]["byteOffset"] = json!(u64::MAX),
            "glb.bufferViews",
            "buffer range",
        ),
        (
            |v| v["meshes"][0]["primitives"][0]["indices"] = json!(99),
            "glb.primitive",
            "index accessor",
        ),
        (
            |v| {
                v["nodes"][0]["children"] = json!([1]);
                v["nodes"][1]["children"] = json!([0]);
                v["scenes"][0]["nodes"] = json!([]);
            },
            "glb.nodes",
            "cycle",
        ),
    ] {
        let mut invalid = doc.clone();
        mutate(&mut invalid);
        let encoded = raw_package(&json, &encode_glb(&invalid, &binary));
        assert_refused(Package::read(encoded.as_slice()), target, detail);
    }
    for (offset, value, target, detail) in [
        (0, f32::NAN.to_le_bytes(), "glb.positions", "Non-finite"),
        (36, 99_u32.to_le_bytes(), "glb.indices", "missing vertex"),
    ] {
        let mut invalid = binary.clone();
        invalid[offset..offset + 4].copy_from_slice(&value);
        let encoded = raw_package(&json, &encode_glb(&doc, &invalid));
        assert_refused(Package::read(encoded.as_slice()), target, detail);
    }
}

/// Review 2026-11-22 R1122ac-VW-1100: tens of thousands of nodes placing one
/// large mesh passed every byte limit and froze the Viewer drawing and
/// picking each copy. Every copy draws its mesh again: past 48 M indices
/// drawn the package is refused, saying so; at the limit it is not.
#[test]
fn copies_of_a_mesh_count_towards_what_the_viewer_draws() {
    let (manifest, mut doc, mut binary) = fixture();
    let json = serde_json::to_vec(&manifest).expect("manifest");
    // One mesh of 1 000 triangles.
    let indices = 3_000;
    binary.truncate(36);
    for _ in 0..indices / 3 {
        for index in [0_u32, 1, 2] {
            binary.extend_from_slice(&index.to_le_bytes());
        }
    }
    doc["buffers"][0]["byteLength"] = json!(binary.len());
    doc["bufferViews"][1]["byteLength"] = json!(indices * 4);
    doc["accessors"][1]["count"] = json!(indices);
    let copies = |count: usize| {
        let mut many = doc.clone();
        let identity = doc["nodes"][0]["matrix"].clone();
        let nodes = many["nodes"].as_array_mut().expect("nodes");
        nodes.extend((2..count).map(|_| json!({"matrix": identity, "mesh": 0})));
        many["scenes"][0]["nodes"] = json!((0..count).collect::<Vec<_>>());
        Package::read(raw_package(&json, &encode_glb(&many, &binary)).as_slice())
    };
    assert_refused(copies(16_001), "glb.nodes", "copies of its meshes");
    copies(16_000).expect("at the limit the package is read");
}

#[test]
fn existing_model_glb_export_is_accepted_without_flattening_or_new_identity() {
    use ketchup_manufacturing::blender_export::{ExactGlbInstance, exact_model_glb_export};
    use ketchup_model::document::{
        CanonicalCommand, CommandBatch, DefinitionId, DocumentStore, FeatureId, FeatureKind,
        GroupId, OccurrenceId, Transform,
    };
    use ketchup_model::testing::box_package;
    let mut document = DocumentStore::new();
    let mut commands = vec![
        CanonicalCommand::CreateDefinition {
            id: DefinitionId(1),
            name: "Shared component".into(),
        },
        CanonicalCommand::CreateFeature {
            id: FeatureId(2),
            definition_id: DefinitionId(1),
            name: "Profile".into(),
            kind: FeatureKind::polygon(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]),
        },
        CanonicalCommand::CreateFeature {
            id: FeatureId(3),
            definition_id: DefinitionId(1),
            name: "Solid".into(),
            kind: FeatureKind::extrusion(
                FeatureId(2),
                ketchup_model::document::Dimension::from_decimal("10").expect("dimension"),
            ),
        },
    ];
    commands.push(CanonicalCommand::CreateGroup {
        id: GroupId(20),
        name: "Container".into(),
        transform: Transform::identity(),
        parent: None,
    });
    for (id, x) in [(10, 0.0), (11, 20.0)] {
        commands.push(CanonicalCommand::CreateOccurrence {
            id: OccurrenceId(id),
            definition_id: DefinitionId(1),
            name: "Same occurrence name".into(),
            transform: Transform::from_translation(x, 0.0, 0.0).expect("transform"),
            parent: (id == 10).then_some(GroupId(20)),
            tags: Default::default(),
            visible: true,
        });
    }
    document
        .apply_batch(&CommandBatch::new(commands))
        .expect("document");
    let snapshot = document.current();
    let body = box_package(
        &snapshot,
        DefinitionId(1),
        FeatureId(3),
        "existing-test-result",
        &[],
    )
    .expect("mesh");
    let occurrences = snapshot.scene_query();
    let instances: Vec<_> = occurrences
        .iter()
        .map(|occurrence| ExactGlbInstance {
            package: &body,
            occurrence,
        })
        .collect();
    let export = exact_model_glb_export(&snapshot, &instances).expect("existing exporter");
    let mut manifest = manifest(
        snapshot.canonical_digest(),
        snapshot.document_id().0,
        snapshot.revision_id(),
    );
    for occurrence in &mut manifest.occurrences {
        let source = occurrences
            .iter()
            .find(|item| item.occurrence_id.0 == occurrence.path.root_occurrence_id)
            .expect("source occurrence");
        occurrence.glb_node = export.occurrence_nodes[&source.instance_path];
        occurrence.definition_id = source.definition_id.0;
    }
    let package = Package {
        manifest,
        glb: export.glb,
    };
    let saved = bytes(&package);
    let reopened = Package::read(saved.as_slice()).expect("existing GLB accepted");
    assert_eq!(reopened, package);
    let json_len = usize::try_from(u32::from_le_bytes(
        reopened.glb[12..16].try_into().expect("json length"),
    ))
    .expect("length");
    let json: Value = serde_json::from_slice(&reopened.glb[20..20 + json_len]).expect("glb JSON");
    assert_eq!(json["meshes"].as_array().expect("meshes").len(), 1);
    let first = reopened.manifest.occurrences[0].glb_node;
    let second = reopened.manifest.occurrences[1].glb_node;
    assert_eq!(first, 1);
    assert_eq!(second, 2);
    assert_eq!(json["nodes"][first]["name"], json["nodes"][second]["name"]);
    assert_eq!(json["nodes"][first]["mesh"], json["nodes"][second]["mesh"]);
    assert_eq!(json["nodes"][second]["matrix"][12], json!(0.02));
}

#[test]
fn nested_transforms_paths_and_line_primitives_roundtrip_without_flattening() {
    let (mut manifest, mut doc, binary) = fixture();
    let nested = InstancePath {
        root_occurrence_id: 10,
        steps: vec![
            PathStep::Group {
                owner_definition_id: 5,
                local_id: 6,
            },
            PathStep::Occurrence {
                owner_definition_id: 5,
                local_id: 7,
            },
        ],
    };
    let mut child = doc["nodes"][0].clone();
    child["extras"]["ketchupInstancePath"] = json!(nested.glb_key());
    child["extras"]["ketchupOwnerDefinitionId"] = json!(5);
    doc["nodes"][0]["extras"]["ketchupDefinitionId"] = json!(5);
    let mut owner = manifest.definitions[0].clone();
    owner.id = 5;
    owner.local_dimensions = None;
    manifest.definitions.push(owner);
    child["matrix"][12] = json!(0.05);
    doc["nodes"][0]
        .as_object_mut()
        .expect("node")
        .remove("mesh");
    let mut group = doc["nodes"][0].clone();
    group["children"] = json!([2]);
    group["extras"] = json!({
        "ketchupEntity":"group", "ketchupOwnerDefinitionId":5,
        "ketchupInstancePath":"occurrence:10/group:6"
    });
    doc["nodes"][0]["children"] = json!([3]);
    doc["nodes"]
        .as_array_mut()
        .expect("nodes")
        .extend([child, group]);
    manifest.occurrences[0].glb_node = 2;
    manifest.occurrences[0].path = nested.clone();
    manifest.dimensions[0].from.occurrence = Some(nested.clone());
    manifest.dimensions[0].to.occurrence = Some(nested.clone());
    doc["accessors"]
        .as_array_mut()
        .expect("accessors")
        .push(json!({"bufferView":1,"componentType":5125,"count":2,"type":"SCALAR"}));
    doc["meshes"][0]["primitives"]
        .as_array_mut()
        .expect("primitives")
        .push(json!({"attributes":{"POSITION":0},"indices":2,"mode":1}));
    let mut perspective = manifest.scenes[0].clone();
    perspective.id = 2;
    perspective.camera.projection = Projection::Perspective {
        short_fov_radians: 0.8,
        lens_shift_short: [0.25, -0.1],
    };
    manifest.scenes.push(perspective);
    let package = Package {
        manifest,
        glb: encode_glb(&doc, &binary),
    };
    let encoded = bytes(&package);
    let reopened = Package::read(encoded.as_slice()).expect("nested lines");
    assert_eq!(reopened, package);
    assert_eq!(
        reopened.manifest.dimensions[0].from.occurrence,
        Some(nested)
    );
    assert_eq!(
        reopened.manifest.definitions[0].local_dimensions,
        Some(LocalDimensions::AuthoredAxes { size_mm: [10.0; 3] })
    );
    assert_eq!(reopened.manifest.scenes.len(), 2);
    // Review 2026-10-24 (§3.7): each mutation must be refused by the check
    // it is meant to reach, not merely refused.
    for (mutate, target, detail) in [
        (
            (|v: &mut Value| v["nodes"][2]["extras"]["ketchupDefinitionId"] = json!(5))
                as fn(&mut Value),
            "occurrences.definition_id",
            "does not match its GLB occurrence",
        ),
        (
            |v| v["nodes"][2]["extras"]["ketchupOwnerDefinitionId"] = json!(1),
            "occurrences.path",
            "incorrect owning definition",
        ),
        (
            |v| v["accessors"][2]["count"] = json!(3),
            "glb.primitive",
            "Invalid primitive count",
        ),
        (
            |v| v["meshes"][0]["primitives"][1]["indices"] = json!(99),
            "glb.primitive",
            "Missing index accessor",
        ),
        (
            |v| v["meshes"][0]["primitives"][1]["attributes"]["POSITION"] = json!(2),
            "glb.primitive",
            "Missing position accessor",
        ),
        (
            |v| v["nodes"][0]["extras"]["ketchupDefinitionId"] = json!(1),
            "occurrences.definition_id",
            "does not match its GLB occurrence",
        ),
        (
            |v| {
                v["nodes"][0]["children"] = json!([]);
                v["nodes"][1]["children"] = json!([3]);
            },
            "occurrences.path",
            "does not match its GLB ancestry",
        ),
    ] {
        let mut changed = doc.clone();
        mutate(&mut changed);
        let invalid = raw_package(
            &serde_json::to_vec(&package.manifest).expect("manifest"),
            &encode_glb(&changed, &binary),
        );
        assert_refused(Package::read(invalid.as_slice()), target, detail);
    }
    let mut wrong_owner = package.manifest.clone();
    if let PathStep::Occurrence {
        owner_definition_id,
        ..
    } = &mut wrong_owner.occurrences[0].path.steps[1]
    {
        *owner_definition_id = 1;
    }
    let invalid = raw_package(
        &serde_json::to_vec(&wrong_owner).expect("manifest"),
        &package.glb,
    );
    assert_refused(
        Package::read(invalid.as_slice()),
        "occurrences.path",
        "incorrect owning definition",
    );
    doc["nodes"][0]["matrix"][0] = json!(1e200);
    doc["nodes"][2]["matrix"][0] = json!(1e200);
    let overflow = raw_package(
        &serde_json::to_vec(&package.manifest).expect("manifest"),
        &encode_glb(&doc, &binary),
    );
    assert_refused(
        Package::read(overflow.as_slice()),
        "glb.nodes",
        "overflow world coordinates",
    );
}
