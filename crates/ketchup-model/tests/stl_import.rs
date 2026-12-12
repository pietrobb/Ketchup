use ketchup_model::document::{DocumentStore, FeatureKind, MeshAuthority, ProposalCommitError};
use ketchup_model::import::{
    ImportFormat, ImportLengthUnit, ImportUnitAuthority, ImportUnitDecision, StlImportError,
    StlImportPlanError, parse_stl, parse_stl_until, plan_stl_import,
};
use ketchup_model::persistence;

fn millimetres() -> ImportUnitDecision {
    ImportUnitDecision::new(
        ImportLengthUnit::Millimetre,
        ImportUnitAuthority::UserDeclared,
    )
}

fn tetrahedron_facets() -> [([[f32; 3]; 3], [f32; 3]); 4] {
    [
        (
            [[0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]],
            [0.0, 0.0, -1.0],
        ),
        (
            [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
            [0.0, -1.0, 0.0],
        ),
        (
            [[0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]],
            [-1.0, 0.0, 0.0],
        ),
        (
            [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            [1.0, 1.0, 1.0],
        ),
    ]
}

fn binary_tetrahedron() -> Vec<u8> {
    binary_stl(&tetrahedron_facets())
}

fn binary_stl(facets: &[([[f32; 3]; 3], [f32; 3])]) -> Vec<u8> {
    let facets = facets.to_vec();
    let mut bytes = vec![0_u8; 80];
    bytes[..21].copy_from_slice(b"deterministic binary ");
    bytes.extend_from_slice(&(facets.len() as u32).to_le_bytes());
    for (vertices, normal) in facets {
        for value in normal.into_iter().chain(vertices.into_iter().flatten()) {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes.extend_from_slice(&0_u16.to_le_bytes());
    }
    bytes
}

fn ascii_tetrahedron() -> Vec<u8> {
    let mut text = String::from("solid tetrahedron\n");
    for (vertices, normal) in tetrahedron_facets() {
        text.push_str(&format!(
            " facet normal {} {} {}\n  outer loop\n",
            normal[0], normal[1], normal[2]
        ));
        for vertex in vertices {
            text.push_str(&format!(
                "   vertex {} {} {}\n",
                vertex[0], vertex[1], vertex[2]
            ));
        }
        text.push_str("  endloop\n endfacet\n");
    }
    text.push_str("endsolid tetrahedron\n");
    text.into_bytes()
}

#[test]
fn binary_and_ascii_stl_normalize_to_the_same_canonical_mesh() {
    let binary = parse_stl(&binary_tetrahedron(), millimetres()).unwrap();
    let ascii_source = ascii_tetrahedron();
    let ascii = parse_stl(&ascii_source, millimetres()).unwrap();
    let crlf_source = String::from_utf8(ascii_source)
        .unwrap()
        .replace('\n', "\r\n");
    let crlf = parse_stl(crlf_source.as_bytes(), millimetres()).unwrap();

    assert_eq!(binary.vertices_mm(), ascii.vertices_mm());
    assert_eq!(ascii.vertices_mm(), crlf.vertices_mm());
    assert_eq!(ascii.triangles(), crlf.triangles());
    assert_eq!(binary.triangles(), ascii.triangles());
    assert_eq!(binary.vertices_mm().len(), 4);
    assert_eq!(binary.triangles().len(), 4);
    assert_eq!(binary.diagnostics()[0].code(), "stl.binary");
    assert_eq!(ascii.diagnostics()[0].code(), "stl.ascii");
}

#[test]
fn every_declared_unit_is_applied_before_canonical_validation() {
    for unit in [
        ImportLengthUnit::Millimetre,
        ImportLengthUnit::Centimetre,
        ImportLengthUnit::Metre,
        ImportLengthUnit::Inch,
        ImportLengthUnit::Foot,
    ] {
        let decision = ImportUnitDecision::new(unit, ImportUnitAuthority::UserDeclared);
        let mesh = parse_stl(&binary_tetrahedron(), decision).unwrap();
        let scale = unit.millimetres_per_unit();
        assert!(
            mesh.vertices_mm()
                .iter()
                .flatten()
                .all(|value| *value == 0.0 || *value == scale)
        );
    }
}

#[test]
fn empty_binary_and_unbounded_ascii_records_are_typed_refusals_without_panics() {
    let mut zero_facets = vec![0_u8; 80];
    zero_facets.extend_from_slice(&0_u32.to_le_bytes());
    assert_eq!(
        parse_stl(&zero_facets, millimetres()),
        Err(StlImportError::NoTriangles)
    );

    let overlong = format!("solid {}\nendsolid\n", "x".repeat(129));
    assert_eq!(
        parse_stl(overlong.as_bytes(), millimetres()),
        Err(StlImportError::InvalidAscii)
    );

    let too_many_blank_lines = format!(
        "solid\n{}endsolid\n",
        "\n".repeat(ketchup_tolerance::limits::MESH_TRIANGLES * 8 + 1)
    );
    assert_eq!(
        parse_stl(too_many_blank_lines.as_bytes(), millimetres()),
        Err(StlImportError::TooManyLines)
    );
}

/// Review 2026-12-02 R1202ac-STL-1302: a file of a large tetrahedron and a small one wound
/// inwards is refused when the small one lies beside it, a solid turned inside out, and
/// read as a solid with a cavity when it lies inside.
#[test]
fn an_inverted_shell_beside_a_sound_one_is_refused_and_inside_it_is_a_cavity() {
    let placed = |at: f32, size: f32, inwards: bool| {
        tetrahedron_facets().map(|(mut vertices, normal)| {
            for vertex in &mut vertices {
                *vertex = vertex.map(|value| at + size * value);
            }
            if inwards {
                vertices.swap(1, 2);
                (vertices, normal.map(|value| -value))
            } else {
                (vertices, normal)
            }
        })
    };
    let two = |small_at: f32| {
        let mut facets = placed(0.0, 10.0, false).to_vec();
        facets.extend(placed(small_at, 1.0, true));
        binary_stl(&facets)
    };
    assert_eq!(
        parse_stl(&two(20.0), millimetres()),
        Err(StlImportError::InvertedShell)
    );
    let cavity = parse_stl(&two(1.0), millimetres()).unwrap();
    assert_eq!(cavity.triangles().len(), 8);
}

/// Review 2026-12-02 R1202ac-STL-1300: a cancelled parse, binary or ASCII, stops with
/// `Cancelled` instead of parsing on; one not cancelled reads the mesh.
#[test]
fn a_cancelled_stl_parse_stops() {
    use std::sync::atomic::AtomicBool;
    for source in [binary_tetrahedron(), ascii_tetrahedron()] {
        assert_eq!(
            parse_stl_until(&source, millimetres(), &AtomicBool::new(true)),
            Err(StlImportError::Cancelled)
        );
        assert_eq!(
            parse_stl_until(&source, millimetres(), &AtomicBool::new(false)),
            parse_stl(&source, millimetres())
        );
    }
}

/// Review 2026-12-02 R1202ac §4 P3: a refused STL said what was wrong but not where, nor
/// how many bytes or triangles the file has.
#[test]
fn an_stl_refusal_names_the_place_and_the_counts() {
    let refusal = |source: &[u8]| parse_stl(source, millimetres()).unwrap_err().to_string();

    let mut truncated = binary_tetrahedron();
    truncated.pop();
    let message = refusal(&truncated);
    for count in ["4 triangles", "284 bytes", "283"] {
        assert!(message.contains(count), "{message}");
    }

    let mut open = tetrahedron_facets().to_vec();
    open.pop();
    let message = refusal(&binary_stl(&open));
    assert!(
        message.contains("edge from (") && message.contains(") mm"),
        "{message}"
    );

    let mut duplicated = tetrahedron_facets().to_vec();
    duplicated.push(duplicated[3]);
    let message = refusal(&binary_stl(&duplicated));
    assert!(message.contains("(1.000, 0.000, 0.000) mm"), "{message}");

    let mut repeated = tetrahedron_facets().to_vec();
    repeated[3].0[1] = repeated[3].0[0];
    let message = refusal(&binary_stl(&repeated));
    assert!(message.contains("(1.000, 0.000, 0.000) mm"), "{message}");

    let message = StlImportError::TooManyTriangles {
        triangles: Some(12_345_678),
    }
    .to_string();
    assert!(message.contains("12345678 triangles"), "{message}");
}

#[test]
fn invalid_topology_and_structure_are_actionable_refusals() {
    let mut open = ascii_tetrahedron();
    let start = std::str::from_utf8(&open)
        .unwrap()
        .find(" facet normal 1 1 1")
        .unwrap();
    open.truncate(start);
    open.extend_from_slice(b"endsolid tetrahedron\n");
    assert!(matches!(
        parse_stl(&open, millimetres()),
        Err(StlImportError::NonManifoldEdge { .. })
    ));

    let mut truncated = binary_tetrahedron();
    truncated.pop();
    assert_eq!(
        parse_stl(&truncated, millimetres()),
        Err(StlImportError::InvalidBinaryLength {
            triangles: 4,
            expected: 284,
            actual: 283
        })
    );

    let mut inverted = ascii_tetrahedron();
    let text = String::from_utf8(inverted).unwrap();
    inverted = text
        .replace(
            "vertex 0 1 0\n   vertex 1 0 0",
            "vertex 1 0 0\n   vertex 0 1 0",
        )
        .into_bytes();
    assert!(matches!(
        parse_stl(&inverted, millimetres()),
        Err(StlImportError::InconsistentOrientation { .. } | StlImportError::NonPositiveVolume)
    ));
}

/// What scanners and joined models give: separate closed shells in one file, and a
/// sliver of three points on one line. Both import as they are; the sliver is reported.
#[test]
fn separate_shells_and_a_zero_area_sliver_import_unrepaired() {
    let mut two = tetrahedron_facets().to_vec();
    two.extend(
        tetrahedron_facets()
            .map(|(vertices, normal)| (vertices.map(|[x, y, z]| [x + 5.0, y, z]), normal)),
    );
    let mesh = parse_stl(&binary_stl(&two), millimetres()).unwrap();
    assert_eq!((mesh.vertices_mm().len(), mesh.triangles().len()), (8, 8));

    // Edge 0-1 of the tetrahedron split at m on one side only, closed by the sliver 0-1-m.
    let [o, x, y, z, m] = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.5, 0.0, 0.0],
    ];
    let sliver = [
        [o, y, x],
        [o, m, z],
        [m, x, z],
        [o, z, y],
        [x, y, z],
        [o, x, m],
    ]
    .map(|vertices| (vertices, [0.0, 0.0, 0.0]));
    let mesh = parse_stl(&binary_stl(&sliver), millimetres()).unwrap();
    assert_eq!(mesh.triangles().len(), 6);
    let reported = mesh
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == "stl.zero-area-triangle")
        .expect("the sliver is reported");
    assert_eq!(reported.count(), 1);
}

#[test]
fn rejected_source_name_keeps_the_receipt_contract_reason() {
    let document = DocumentStore::new();
    let error = plan_stl_import(
        &document.current(),
        &binary_tetrahedron(),
        "",
        millimetres(),
    )
    .unwrap_err();
    let StlImportPlanError::InvalidSourceIdentity(cause) = error else {
        panic!("an empty source name must be refused by the receipt contract: {error:?}");
    };
    assert_eq!(
        error.to_string(),
        format!("STL source name or provenance is invalid: {cause}")
    );
}

#[test]
fn stl_plan_is_one_reviewed_persistent_undoable_transaction() {
    let source = binary_tetrahedron();
    let mut document = DocumentStore::new();
    let before = document.current().canonical_digest();
    let batch = plan_stl_import(
        &document.current(),
        &source,
        "tetrahedron.stl",
        millimetres(),
    )
    .unwrap();
    let repeated = plan_stl_import(
        &document.current(),
        &source,
        "tetrahedron.stl",
        millimetres(),
    )
    .unwrap();
    assert_eq!(batch.digest(), repeated.digest());

    let proposal = document.prepare_proposal(batch).unwrap();
    assert_eq!(document.current().canonical_digest(), before);
    document.commit_verified_proposal(&proposal).unwrap();
    let committed = document.current();
    assert_eq!(document.visible_undo_steps(), 1);
    assert_eq!(committed.import_receipts().count(), 1);
    let receipt = committed.import_receipts().next().unwrap();
    assert_eq!(receipt.format(), ImportFormat::Stl);
    let mesh = committed
        .features()
        .find_map(|feature| match feature.kind() {
            FeatureKind::MeshBody(spec) => Some(spec),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        mesh.authority,
        MeshAuthority::ImportedStl {
            import_id: receipt.id()
        }
    );
    assert_eq!(mesh.vertices_mm.len(), 4);
    assert_eq!(mesh.triangles.len(), 4);

    let committed_digest = committed.canonical_digest();
    let encoded = persistence::save(&committed);
    let reopened = persistence::load(&encoded).unwrap();
    assert_eq!(reopened.source_schema(), persistence::OLDEST_WRITTEN_SCHEMA);
    assert_eq!(reopened.snapshot().canonical_digest(), committed_digest);
    assert_eq!(document.undo().unwrap().canonical_digest(), before);
    assert_eq!(
        document.redo().unwrap().canonical_digest(),
        committed_digest
    );
}

#[test]
fn stl_proposal_staged_on_a_thread_publishes_as_a_direct_commit_only_on_an_unchanged_store() {
    let source = binary_tetrahedron();
    let mut document = DocumentStore::new();
    let batch = plan_stl_import(
        &document.current(),
        &source,
        "tetrahedron.stl",
        millimetres(),
    )
    .unwrap();
    let proposal = document.prepare_proposal(batch).unwrap();
    let mut direct = document.fork_for_planning();
    let mut changed = document.fork_for_planning();
    direct.commit_verified_proposal(&proposal).unwrap();

    let stage = document.proposal_stage();
    assert_eq!(
        stage.current().canonical_digest(),
        document.current().canonical_digest()
    );
    let staged = std::thread::scope(|scope| scope.spawn(|| stage.commit(&proposal)).join())
        .unwrap()
        .unwrap();
    let epoch = document.mutation_epoch();
    document.publish_staged_proposal(staged).unwrap();
    assert_ne!(document.mutation_epoch(), epoch);
    assert_eq!(document.history_digest(), direct.history_digest());
    assert_eq!(
        document.current().canonical_digest(),
        direct.current().canonical_digest()
    );
    assert_eq!(document.visible_undo_steps(), 1);

    // An edit between staging and publishing makes the staged revision stale.
    let staged = changed.proposal_stage().commit(&proposal).unwrap();
    changed.commit_verified_proposal(&proposal).unwrap();
    let history = changed.history_digest();
    assert!(matches!(
        changed.publish_staged_proposal(staged),
        Err(ProposalCommitError::Stale(_))
    ));
    assert_eq!(changed.history_digest(), history);
    assert_eq!(changed.visible_undo_steps(), 1);
}
