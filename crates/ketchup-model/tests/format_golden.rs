//! Snapshot formats, committed as written (MD-3).
//!
//! The saved serde form of the product model is the file format. A file of any format,
//! including one an older Kečup wrote with its Undo history, must open at its current
//! revision with the digest it was written with and no Undo steps. Saving the current
//! format must give the bytes of its golden. When that test fails because the bytes
//! changed, the change altered the format: give it a new number and its conversion in
//! `snapshot_codec::decode`, keep the golden as the fixture of its format and add a
//! golden of the new format. Regenerate only for a new format with
//! `KETCHUP_UPDATE_GOLDEN=1`.
use ketchup_model::annotation::{Annotation, AnnotationMark};
use ketchup_model::document::{
    CanonicalCommand, CommandBatch, DefinitionId, DocumentStore, FeatureId, FeatureKind, GroupId,
    MESH_SHEET_SCHEMA_V1, MeshAuthority, MeshBodySpec, MeshImage, MeshLook, OccurrenceId, TagId,
    TexturedTriangle, Transform,
};
use ketchup_model::import::DxfCodePage;
use ketchup_model::persistence::{self, ContainerData, LoadNotice, LoadOutcome};
use ketchup_model::underlay::drawn::{AddedObject, DrawnShape};
use std::collections::BTreeSet;

const FIXTURE_102: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/persistence/history-format102.bin"
);

const FIXTURE_103: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/persistence/history-format103.bin"
);

const FIXTURE_104: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/persistence/history-format104.bin"
);

/// Format 104 as Save wrote it: the current revision alone.
const SAVED_104: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/persistence/format104.bin"
);

/// Format 103 as Save in the released Kečup 0.2.0 wrote it, for a document a program
/// owns (`width` overridden to 800, variant `1000`). Written by 0.2.0's own code.
const RELEASE_0_2_0: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/persistence/release-0.2.0.bin"
);

/// Format 106 as Save in the released Kečup 0.3.0 wrote it, written by 0.3.0's own code:
/// the format 105 file with its drawing edited, a polyline, an arc, a circle and a text
/// drawn on it and a copy added, standing as a front view 250 mm out.
const RELEASE_0_3_0: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/persistence/release-0.3.0.bin"
);

/// Format 105 as Save wrote it: an underlay and annotations.
const SAVED_105: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/persistence/format105.bin"
);

/// Format 106 as Save wrote it: an underlay whose drawing was edited, and annotations.
const SAVED_106: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/persistence/format106.bin"
);

/// Format 107 as Save wrote it: the format 106 file with a stretched line.
const SAVED_107: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/persistence/format107.bin"
);

/// Format 108 as Save wrote it: the format 107 file with a logical group.
const SAVED_108: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/persistence/format108.bin"
);

/// Format 109 as Save wrote it: the format 108 file with a room's fill drawn.
const SAVED_109: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/persistence/format109.bin"
);

/// Format 110 as Save wrote it: the format 109 file with its drawing read in a code
/// page the user chose.
const SAVED_110: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/persistence/format110.bin"
);

/// Format 111 as Save wrote it: the format 110 file with one mesh sheet placed.
const SAVED_111: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/persistence/format111.bin"
);

/// The current format as Save writes it: the current revision alone.
const GOLDEN: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/persistence/format112.bin"
);

/// Canonical digest of the current revision each fixture was written with.
const DIGEST_102: &str = "32004c2fb9d7739d";
const DIGEST_103: &str = "695c01140f69ddb9";
const DIGEST_104: &str = "36c397ed20d2ec76";
const DIGEST_105: &str = "fdcd5e8c616c1323";
const DIGEST_106: &str = "29680d90129178f6";
const DIGEST_107: &str = "294cafaafcee8159";
const DIGEST_108: &str = "e83d7833a1941e55";
const DIGEST_109: &str = "64387e679e6cc938";
const DIGEST_110: &str = "78f4d25425866c66";
const DIGEST_111: &str = "fd8ea7b25e0aaff5";
const DIGEST_112: &str = "a14ed23015b00aba";
const DIGEST_RELEASE_0_3_0: &str = "3e767c0ebaf2d5b1";

/// The document of a fixture, checked to open at `digest` with no Undo steps.
fn opened(path: &str, schema: u16, digest: &str) -> (DocumentStore, ContainerData) {
    let LoadOutcome::Editable {
        document,
        audit,
        container_data,
        ..
    } = persistence::load(&std::fs::read(path).unwrap()).unwrap()
    else {
        panic!("the fixture is editable")
    };
    assert_eq!(audit.source_schema, schema);
    // A release recorded under this digest must still verify (FMT-1).
    assert_eq!(audit.source_canonical_digest, digest);
    assert_eq!(document.current().canonical_digest(), digest);
    assert_eq!(document.visible_undo_steps(), 0);
    (document, container_data)
}

#[test]
fn format_102_to_104_files_open_at_their_current_revision() {
    opened(FIXTURE_102, 102, DIGEST_102);
    opened(FIXTURE_103, 103, DIGEST_103);
    for path in [FIXTURE_104, SAVED_104] {
        let (document, _) = opened(path, 104, DIGEST_104);
        assert_eq!(document.current().underlays().count(), 1);
        assert!(document.current().annotations().is_empty());
    }
}

/// A file an earlier Kečup saved with its Undo steps opens without them, as every file
/// does, and says so; a file saved now holds none and says nothing (review 2026-10-21 P3).
#[test]
fn a_file_saved_with_undo_steps_opens_without_them_and_says_so() {
    let audit = |path: &str| {
        let LoadOutcome::Editable {
            document, audit, ..
        } = persistence::load(&std::fs::read(path).unwrap()).unwrap()
        else {
            panic!("the fixture is editable")
        };
        assert_eq!(document.visible_undo_steps(), 0);
        audit
    };
    let opened = audit(FIXTURE_104);
    assert!(
        matches!(
            opened.notices[..],
            [LoadNotice::UndoStepsNotRestored { steps }] if steps > 0
        ),
        "{:?}",
        opened.notices
    );
    assert_eq!(opened.history_discarded(), None);
    assert!(audit(SAVED_104).notices.is_empty());
}

#[test]
fn a_file_saved_by_the_previous_release_opens_with_its_program_and_variants() {
    let (document, _) = opened(RELEASE_0_2_0, 103, DIGEST_103);
    let program = document
        .current_rule_program()
        .expect("the program owns it");
    assert_eq!(program.file_name, "cabinet.star");
    assert_eq!(program.source, "w = param('width', 600)\n");
    assert_eq!(program.overrides.get("width"), Some(&800.0));
    assert_eq!(program.variants.len(), 1);
    assert_eq!(program.variants["1000"].get("width"), Some(&1000.0));
}

/// Review 2026-10-29 CD-73: a drawn text and a drawing standing as a view came after
/// format 106 was first written on `main`, without a new number, but before Kečup 0.3.0
/// shipped 106, so format 106 is what 0.3.0 saves, these included. The file 0.3.0 saved
/// opens with its text and view, and Save writes its very bytes again: a change to how
/// they are saved fails here and needs a new format number.
#[test]
fn a_file_saved_by_kecup_0_3_0_opens_with_its_text_and_view_and_saves_the_same() {
    let (document, container) = opened(RELEASE_0_3_0, 106, DIGEST_RELEASE_0_3_0);
    let snapshot = document.current();
    let underlay = snapshot.underlays().next().unwrap();
    assert!(underlay.edits.added.iter().any(|added| matches!(
        added,
        AddedObject::Drawn {
            shape: DrawnShape::Text { text, rotation_deg, .. },
            ..
        } if text == "1.01 Kuchyňa" && *rotation_deg == 30.0
    )));
    assert_eq!(underlay.edits.added.len(), 5);
    assert!(!underlay.view.is_ground());
    assert_eq!(underlay.view.at_mm, 250.0);
    assert_eq!(
        persistence::save_document_store_current_snapshot(&document, &container).unwrap(),
        std::fs::read(RELEASE_0_3_0).unwrap()
    );
}

/// Review 2026-10-21 P3: Save wrote the newest format for every document, so Kečup 0.1.0
/// and 0.2.0, which read format 103, refused every file saved since. A document is saved
/// in the oldest format that holds it: without underlays and annotations as format 103,
/// the very snapshot bytes 0.2.0 itself saved, with an underlay as format 104; with
/// annotations 105; with an edited underlay 106; with a stretched line 107; with a
/// logical group 108; with a fill drawn into a drawing 109; with a drawing read in a code
/// page the user chose 110; with a mesh sheet 111; with a mesh that shows a picture 112
/// (the golden).
#[test]
fn a_document_is_saved_in_the_oldest_format_that_holds_it() {
    for (path, schema, digest) in [
        (RELEASE_0_2_0, 103, DIGEST_103),
        (FIXTURE_103, 103, DIGEST_103),
        (SAVED_104, 104, DIGEST_104),
        (SAVED_105, 105, DIGEST_105),
        (SAVED_106, 106, DIGEST_106),
        (SAVED_107, 107, DIGEST_107),
        (SAVED_108, 108, DIGEST_108),
        (SAVED_109, 109, DIGEST_109),
        (SAVED_110, 110, DIGEST_110),
        (SAVED_111, 111, DIGEST_111),
    ] {
        let (document, _) = opened(path, schema, digest);
        let snapshot = persistence::save(&document.current());
        assert_eq!(snapshot[10..12], schema.to_le_bytes(), "{path}");
        let file = std::fs::read(path).unwrap();
        assert!(
            file.windows(snapshot.len())
                .any(|stored| stored == snapshot),
            "{path} does not hold the snapshot saved now"
        );
    }
}

/// The format Save writes for a document with one DXF import of `lines` lines,
/// its source padded with comments to `padding` more bytes.
fn saved_format_of_a_dxf_import(lines: usize, padding: usize) -> u16 {
    saved_format_of_a_dxf_import_in(4, 100.0, lines, padding)
}

/// [`saved_format_of_a_dxf_import`] of lines `length` long in the `$INSUNITS` unit `insunits`.
fn saved_format_of_a_dxf_import_in(
    insunits: u16,
    length: f64,
    lines: usize,
    padding: usize,
) -> u16 {
    let document = dxf_import(insunits, length, lines, padding);
    let snapshot = persistence::save(&document.current());
    u16::from_le_bytes([snapshot[10], snapshot[11]])
}

/// A document with one DXF import of `lines` lines `length` long in the `$INSUNITS` unit
/// `insunits`, its source padded with comments to `padding` more bytes.
fn dxf_import(insunits: u16, length: f64, lines: usize, padding: usize) -> DocumentStore {
    use ketchup_model::import::{DxfImportOptions, plan_dxf_import};
    let entities = (0..lines)
        .map(|line| {
            let y = length / 10.0 * line as f64;
            format!("0\nLINE\n8\n0\n10\n0\n20\n{y}\n11\n{length}\n21\n{y}\n")
        })
        .collect::<String>();
    let comment = format!("999\n{}\n", "x".repeat(200));
    let comments = comment.repeat(padding.div_ceil(comment.len()));
    let source = format!(
        "{comments}0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n{insunits}\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n"
    );
    let mut document = DocumentStore::new();
    let batch = plan_dxf_import(
        &document.current(),
        source.as_bytes(),
        "lines.dxf",
        DxfImportOptions::new(None),
    )
    .unwrap();
    document.apply_batch(&batch).unwrap();
    document
}

/// Review 2026-10-24 MD-20: format 103 was chosen for any document without underlays
/// and annotations, so a DXF import of more than 341 profiles (a receipt of more than
/// 1 024 outputs) or of a source over 8 MiB was written as 103, which Kečup 0.2.0
/// refuses as damaged and opens its older `.recovery` instead. Such a document is
/// written as 104, which it refuses cleanly as newer; one within its limits stays 103.
#[test]
fn a_document_beyond_what_kecup_0_2_0_reads_is_not_written_as_format_103() {
    assert_eq!(saved_format_of_a_dxf_import(3, 0), 103);
    assert_eq!(saved_format_of_a_dxf_import(341, 0), 103);
    assert_eq!(saved_format_of_a_dxf_import(400, 0), 104);
    assert_eq!(saved_format_of_a_dxf_import(3, 9 * 1024 * 1024), 104);
}

/// Review 2026-10-29 MD-60: a DXF import in decimetres, kilometres, yards or miles was
/// written as 103 with a unit Kečup 0.2.0 does not know (`unknown variant Decimetre`), so
/// 0.2.0 took the file for damaged and opened its older `.recovery`. A unit outside the
/// five 0.2.0 reads makes the file 104; the five stay 103.
#[test]
fn a_dxf_import_in_a_unit_kecup_0_2_0_does_not_know_is_not_written_as_format_103() {
    // $INSUNITS and a line about a metre long in that unit.
    for (insunits, length) in [(4, 1000.0), (5, 100.0), (6, 1.0), (1, 40.0), (2, 3.0)] {
        assert_eq!(
            saved_format_of_a_dxf_import_in(insunits, length, 3, 0),
            103,
            "$INSUNITS {insunits}"
        );
    }
    for (insunits, length) in [(14, 10.0), (7, 0.001), (10, 1.0), (3, 0.0005)] {
        assert_eq!(
            saved_format_of_a_dxf_import_in(insunits, length, 3, 0),
            104,
            "$INSUNITS {insunits}"
        );
    }
}

/// A document with one part drawn alone on a shop drawing, the part `grounded` or not.
fn a_part_drawn_alone(grounded: bool) -> DocumentStore {
    use ketchup_model::document::{DefinitionId, OccurrenceId, Transform};
    use ketchup_model::drawing::{DrawingSheet, DrawingSheetId, DrawingSource};
    let mut document = DocumentStore::new();
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateDefinition {
                id: DefinitionId(1),
                name: "Stud".into(),
            },
            CanonicalCommand::CreateOccurrence {
                id: OccurrenceId(2),
                definition_id: DefinitionId(1),
                name: "stud".into(),
                transform: Transform::identity(),
                parent: None,
                tags: Default::default(),
                visible: true,
            },
            CanonicalCommand::SetOccurrenceGrounded {
                id: OccurrenceId(2),
                grounded,
            },
            CanonicalCommand::CreateDrawingSheet(
                DrawingSheet::new(
                    DrawingSheetId(3),
                    "stud",
                    DrawingSource::RigidAssembly {
                        occurrence_ids: vec![OccurrenceId(2)],
                    },
                )
                .unwrap(),
            ),
        ]))
        .unwrap();
    document
}

/// Review 2026-10-26 MD-41: one part is drawn alone on a shop drawing without being
/// grounded (MF-21), which Kečup 0.2.0 refuses on opening as `SourceNotRigid`, so it
/// took the format 103 file for damaged and opened its older `.recovery`. Such a sheet
/// makes the file 104; a sheet of grounded parts mated to nothing outside stays 103.
#[test]
fn a_sheet_kecup_0_2_0_refuses_is_not_written_as_format_103() {
    let format = |document: DocumentStore| {
        let snapshot = persistence::save(&document.current());
        u16::from_le_bytes([snapshot[10], snapshot[11]])
    };
    assert_eq!(format(a_part_drawn_alone(false)), 104);
    assert_eq!(format(a_part_drawn_alone(true)), 103);
}

/// The files of these tests as Save writes them now, each in the format its document
/// needs (review 2026-10-29 proposal 5.4); with `KETCHUP_TEST_REPORT_DIR` set they are
/// written there as `saved-<format>-<name>`. `scripts/release_reads.py` opens these
/// with the persistence of each released tag among every file the tests save.
#[test]
fn files_for_released_versions_are_in_the_format_their_document_needs() {
    let mut files = vec![(
        "empty".to_owned(),
        DocumentStore::new(),
        ContainerData::default(),
        103,
    )];
    for (name, path, schema, digest) in [
        ("release-0.2.0", RELEASE_0_2_0, 103, DIGEST_103),
        ("history-103", FIXTURE_103, 103, DIGEST_103),
        ("underlay", SAVED_104, 104, DIGEST_104),
        ("annotations", SAVED_105, 105, DIGEST_105),
        ("edited-underlay", SAVED_106, 106, DIGEST_106),
        ("release-0.3.0", RELEASE_0_3_0, 106, DIGEST_RELEASE_0_3_0),
        ("stretched-line", SAVED_107, 107, DIGEST_107),
        ("logical-group", SAVED_108, 108, DIGEST_108),
        ("drawn-fill", SAVED_109, 109, DIGEST_109),
        ("chosen-code-page", SAVED_110, 110, DIGEST_110),
        ("mesh-sheet", SAVED_111, 111, DIGEST_111),
        ("textured-mesh", GOLDEN, 112, DIGEST_112),
    ] {
        let (document, container) = opened(path, schema, digest);
        files.push((name.to_owned(), document, container, schema));
    }
    // $INSUNITS, a line about a metre long in that unit, and the format it needs.
    for (insunits, length, schema) in [
        (4, 1000.0, 103),
        (5, 100.0, 103),
        (6, 1.0, 103),
        (1, 40.0, 103),
        (2, 3.0, 103),
        (14, 10.0, 104),
        (7, 0.001, 104),
        (10, 1.0, 104),
        (3, 0.0005, 104),
    ] {
        files.push((
            format!("dxf-insunits-{insunits}"),
            dxf_import(insunits, length, 3, 0),
            ContainerData::default(),
            schema,
        ));
    }
    files.push((
        "dxf-400-lines".to_owned(),
        dxf_import(4, 100.0, 400, 0),
        ContainerData::default(),
        104,
    ));
    for (grounded, schema) in [(true, 103), (false, 104)] {
        files.push((
            format!("part-drawn-alone-grounded-{grounded}"),
            a_part_drawn_alone(grounded),
            ContainerData::default(),
            schema,
        ));
    }
    for (name, document, container, schema) in files {
        let saved =
            persistence::save_document_store_current_snapshot(&document, &container).unwrap();
        let LoadOutcome::Editable { audit, .. } = persistence::load(&saved).unwrap() else {
            panic!("{name} reopens editable")
        };
        assert_eq!(audit.source_schema, schema, "{name}");
        if let Some(path) = ketchup_test_env::report_path(&format!("saved-{schema}-{name}.ketchup"))
        {
            std::fs::write(path, saved).unwrap();
        }
    }
}

/// One annotation of each kind, shown by the tag [`ANNOTATION_TAG`].
fn annotations() -> Vec<Annotation> {
    let tags = BTreeSet::from([TagId(ANNOTATION_TAG)]);
    let annotation = |name: &str, mark| Annotation {
        name: name.to_owned(),
        tags: tags.clone(),
        mark,
    };
    vec![
        annotation(
            "S-01",
            AnnotationMark::Text {
                at_mm: [100.0, 200.0, 5.0],
                text: "S-01".to_owned(),
                height_mm: 3.5,
            },
        ),
        annotation(
            "S-01..S-02",
            AnnotationMark::Dimension {
                from_mm: [0.0, 0.0, 5.0],
                to_mm: [1944.4, 0.0, 5.0],
                offset_mm: -800.0,
                height_mm: 2.5,
                across: None,
                anchors: None,
            },
        ),
        annotation(
            "anchor",
            AnnotationMark::Leader {
                point_mm: [0.0, 0.0, 5.0],
                at_mm: [-500.0, -500.0, 5.0],
                text: "M24 anchor".to_owned(),
                height_mm: 2.5,
            },
        ),
        annotation(
            "outline",
            AnnotationMark::Line {
                points_mm: vec![[0.0; 3], [1944.4, 0.0, 0.0], [1944.4, 900.0, 0.0]],
                closed: true,
            },
        ),
    ]
}

const ANNOTATION_TAG: u64 = 1_000;

/// Format 105 adds annotations: the format 104 fixture with them saves as the format 105
/// file.
#[test]
fn a_format_104_document_with_annotations_saves_the_format_105_file() {
    let (mut document, container) = opened(FIXTURE_104, 104, DIGEST_104);
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateTag {
                id: TagId(ANNOTATION_TAG),
                name: "annotations".to_owned(),
                visible: true,
            },
            CanonicalCommand::SetAnnotations {
                annotations: annotations(),
            },
        ]))
        .unwrap();
    assert_eq!(document.current().canonical_digest(), DIGEST_105);
    let saved = persistence::save_document_store_current_snapshot(&document, &container).unwrap();
    assert_eq!(saved, std::fs::read(SAVED_105).unwrap());
    let (reopened, _) = opened(SAVED_105, 105, DIGEST_105);
    assert_eq!(reopened.current().annotations(), annotations());
}

/// Format 106 adds the edits of an underlay's drawing: the format 105 file with object 0
/// of its drawing removed, object 1 moved, a line drawn and a copy of object 1 added.
#[test]
fn a_format_105_document_with_an_edited_underlay_saves_the_format_106_file() {
    let (mut document, container) = opened(SAVED_105, 105, DIGEST_105);
    let mut underlay = document.current().underlays().next().unwrap().clone();
    let moved = [[0.0, -1.0, 10.0], [1.0, 0.0, 20.0]];
    underlay.edits.removed_objects.insert(0);
    underlay.edits.moved_objects.insert(1, moved);
    underlay.edits.added = vec![
        AddedObject::Drawn {
            layer: underlay.layers[0].name.clone(),
            shape: DrawnShape::Polyline {
                points_mm: vec![[0.0, 0.0], [250.0, 0.0]],
                closed: false,
            },
        },
        AddedObject::Copy { of: 1, map: moved },
    ];
    document
        .apply_batch(&CommandBatch::new(vec![CanonicalCommand::upsert_underlay(
            underlay.clone(),
        )]))
        .unwrap();
    assert_eq!(document.current().canonical_digest(), DIGEST_106);
    let saved = persistence::save_document_store_current_snapshot(&document, &container).unwrap();
    assert_eq!(saved, std::fs::read(SAVED_106).unwrap());
    let (reopened, _) = opened(SAVED_106, 106, DIGEST_106);
    assert_eq!(reopened.current().underlays().next(), Some(&underlay));
    assert_eq!(reopened.current().annotations(), annotations());
}

/// Format 107 adds the stretched lines of an underlay's drawing (review 2026-10-29
/// CD-61): the format 106 file with object 2 of its drawing made shorter and a longer
/// copy of it added.
#[test]
fn a_format_106_document_with_a_stretched_line_saves_the_format_107_file() {
    let (mut document, container) = opened(SAVED_106, 106, DIGEST_106);
    let mut underlay = document.current().underlays().next().unwrap().clone();
    let shorter = [[0.5, 0.0, 0.0], [0.0, 0.5, 0.0]];
    let longer = [[2.0, 0.0, 0.0], [0.0, 2.0, 500.0]];
    underlay.edits.stretched_objects.insert(2, shorter);
    underlay
        .edits
        .added
        .push(AddedObject::Stretched { of: 2, map: longer });
    document
        .apply_batch(&CommandBatch::new(vec![CanonicalCommand::upsert_underlay(
            underlay.clone(),
        )]))
        .unwrap();
    assert_eq!(document.current().canonical_digest(), DIGEST_107);
    let saved = persistence::save_document_store_current_snapshot(&document, &container).unwrap();
    assert_eq!(saved, std::fs::read(SAVED_107).unwrap());
    let (reopened, _) = opened(SAVED_107, 107, DIGEST_107);
    assert_eq!(reopened.current().underlays().next(), Some(&underlay));
    assert_eq!(reopened.current().annotations(), annotations());
}

/// The group of the format 108 file, logical.
const LOGICAL_GROUP: GroupId = GroupId(900);

/// Format 108 adds logical groups (Měchenice MECH-8): Kečup 0.3.1 reads 107 and would
/// drop the mark, so the group would be checked for contact again after its next Save.
/// The format 107 file with a logical group of kerbs.
#[test]
fn a_format_107_document_with_a_logical_group_saves_the_format_108_file() {
    let (mut document, container) = opened(SAVED_107, 107, DIGEST_107);
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateGroup {
                id: LOGICAL_GROUP,
                name: "kerbs".to_owned(),
                transform: Transform::identity(),
                parent: None,
            },
            CanonicalCommand::SetGroupLogical {
                id: LOGICAL_GROUP,
                logical: true,
            },
        ]))
        .unwrap();
    assert_eq!(document.current().canonical_digest(), DIGEST_108);
    let saved = persistence::save_document_store_current_snapshot(&document, &container).unwrap();
    assert_eq!(saved, std::fs::read(SAVED_108).unwrap());
    let (reopened, _) = opened(SAVED_108, 108, DIGEST_108);
    assert!(reopened.current().group(LOGICAL_GROUP).unwrap().logical());
    assert_eq!(reopened.current().annotations(), annotations());
}

/// The fill of a room drawn into the format 108 file's drawing.
fn drawn_fill(layer: &str) -> AddedObject {
    AddedObject::Drawn {
        layer: layer.to_owned(),
        shape: DrawnShape::Hatch {
            rings_mm: vec![
                vec![[0.0, 0.0], [4000.0, 0.0], [4000.0, 3000.0], [0.0, 3000.0]],
                vec![
                    [1000.0, 1000.0],
                    [1000.0, 1500.0],
                    [1500.0, 1500.0],
                    [1500.0, 1000.0],
                ],
            ],
        },
    }
}

/// Format 109 adds solid fills drawn into a drawing, the areas of rooms (review
/// 2026-11-08 §5.3): Kečup 0.3.2 reads 108 and does not know the shape. The format 108
/// file with a room's fill drawn, a column left out of it.
#[test]
fn a_format_108_document_with_a_drawn_fill_saves_the_format_109_file() {
    let (mut document, container) = opened(SAVED_108, 108, DIGEST_108);
    let mut underlay = document.current().underlays().next().unwrap().clone();
    underlay
        .edits
        .added
        .push(drawn_fill(&underlay.layers[0].name));
    document
        .apply_batch(&CommandBatch::new(vec![CanonicalCommand::upsert_underlay(
            underlay.clone(),
        )]))
        .unwrap();
    let saved = persistence::save_document_store_current_snapshot(&document, &container).unwrap();
    assert_eq!(document.current().canonical_digest(), DIGEST_109);
    assert_eq!(saved, std::fs::read(SAVED_109).unwrap());
    let (reopened, _) = opened(SAVED_109, 109, DIGEST_109);
    assert_eq!(reopened.current().underlays().next(), Some(&underlay));
    assert!(reopened.current().group(LOGICAL_GROUP).unwrap().logical());
}

/// Format 110 adds the code page the user chose to read an underlay's drawing in (review
/// 2026-11-09 UL-303): Kečup 0.3.2 reads 109 and would drop it, so the drawing would be
/// read and written back in the code page its header names again. The format 109 file
/// with its drawing read in Central European.
#[test]
fn a_format_109_document_with_a_chosen_code_page_saves_the_format_110_file() {
    let (mut document, container) = opened(SAVED_109, 109, DIGEST_109);
    let mut underlay = document.current().underlays().next().unwrap().clone();
    underlay.code_page = DxfCodePage::parse("ANSI_1250");
    document
        .apply_batch(&CommandBatch::new(vec![CanonicalCommand::upsert_underlay(
            underlay.clone(),
        )]))
        .unwrap();
    let saved = persistence::save_document_store_current_snapshot(&document, &container).unwrap();
    assert_eq!(document.current().canonical_digest(), DIGEST_110);
    assert_eq!(saved, std::fs::read(SAVED_110).unwrap());
    let (reopened, _) = opened(SAVED_110, 110, DIGEST_110);
    assert_eq!(reopened.current().underlays().next(), Some(&underlay));
    assert!(reopened.current().group(LOGICAL_GROUP).unwrap().logical());
}

/// The commands placing one mesh sheet, a single open triangle, in a document.
fn sheet_commands() -> Vec<CanonicalCommand> {
    let definition_id = DefinitionId(9_001);
    vec![
        CanonicalCommand::CreateDefinition {
            id: definition_id,
            name: "Pane".to_owned(),
        },
        CanonicalCommand::CreateFeature {
            id: FeatureId(9_001),
            definition_id,
            name: "Pane".to_owned(),
            kind: FeatureKind::MeshBody(MeshBodySpec {
                look: None,
                schema: MESH_SHEET_SCHEMA_V1.to_owned(),
                vertices_mm: vec![[0.0, 0.0, 0.0], [600.0, 0.0, 0.0], [0.0, 400.0, 0.0]],
                triangles: vec![[0, 1, 2]],
                authority: MeshAuthority::Authored {
                    provenance: "format golden".to_owned(),
                },
            }),
        },
        CanonicalCommand::CreateOccurrence {
            id: OccurrenceId(9_001),
            definition_id,
            name: "Pane".to_owned(),
            transform: Transform::identity(),
            parent: None,
            tags: BTreeSet::new(),
            visible: true,
        },
    ]
}

/// Format 111 adds the mesh sheet, an open mesh such as an imported SketchUp face (U4c):
/// Kečup 0.3.2 reads 110 and refuses the whole file as an invalid mesh body. The format
/// 110 file with one sheet placed.
#[test]
fn a_format_110_document_with_a_mesh_sheet_saves_the_format_111_file() {
    let (mut document, container) = opened(SAVED_110, 110, DIGEST_110);
    document
        .apply_batch(&CommandBatch::new(sheet_commands()))
        .unwrap();
    let saved = persistence::save_document_store_current_snapshot(&document, &container).unwrap();
    assert_eq!(document.current().canonical_digest(), DIGEST_111);
    assert_eq!(saved, std::fs::read(SAVED_111).unwrap());
    let (reopened, _) = opened(SAVED_111, 111, DIGEST_111);
    assert!(matches!(
        reopened.current().feature(FeatureId(9_001)).unwrap().kind(),
        FeatureKind::MeshBody(mesh) if mesh.is_sheet()
    ));
    assert!(reopened.current().group(LOGICAL_GROUP).unwrap().logical());
}

/// A 1 × 1 PNG, the picture of the textured golden.
const PICTURE_PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0d, 0x0a, 0x2d, 0xb4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae,
    0x42, 0x60, 0x82,
];

/// The commands placing one mesh sheet that shows the picture of blob `blob`.
fn textured_commands(blob: String) -> Vec<CanonicalCommand> {
    let definition_id = DefinitionId(9_002);
    vec![
        CanonicalCommand::CreateDefinition {
            id: definition_id,
            name: "Painted pane".to_owned(),
        },
        CanonicalCommand::CreateFeature {
            id: FeatureId(9_002),
            definition_id,
            name: "Painted pane".to_owned(),
            kind: FeatureKind::MeshBody(MeshBodySpec {
                look: Some(MeshLook {
                    images: vec![MeshImage {
                        blob,
                        mime_type: "image/png".to_owned(),
                    }],
                    triangles: vec![Some(TexturedTriangle {
                        image: 0,
                        uv: [[0.0, 0.0], [2.0, 0.0], [0.0, 1.5]],
                    })],
                }),
                schema: MESH_SHEET_SCHEMA_V1.to_owned(),
                vertices_mm: vec![[0.0, 0.0, 0.0], [600.0, 0.0, 0.0], [0.0, 400.0, 0.0]],
                triangles: vec![[0, 1, 2]],
                authority: MeshAuthority::Authored {
                    provenance: "format golden".to_owned(),
                },
            }),
        },
        CanonicalCommand::CreateOccurrence {
            id: OccurrenceId(9_002),
            definition_id,
            name: "Painted pane".to_owned(),
            transform: Transform::identity(),
            parent: None,
            tags: BTreeSet::new(),
            visible: true,
        },
    ]
}

/// Format 112 adds the picture a mesh shows, an imported SketchUp texture (U4e): Kečup
/// writing 111 would drop it. The format 111 file with one textured sheet placed, its
/// picture saved with it.
#[test]
fn a_format_111_document_with_a_textured_mesh_saves_the_golden() {
    let (mut document, mut container) = opened(SAVED_111, 111, DIGEST_111);
    let blob = container.insert_blob(PICTURE_PNG.to_vec()).unwrap();
    document
        .apply_batch(&CommandBatch::new(textured_commands(blob.clone())))
        .unwrap();
    let saved = persistence::save_document_store_current_snapshot(&document, &container).unwrap();
    if ketchup_test_env::update_golden() {
        std::fs::write(GOLDEN, saved).unwrap();
        panic!("wrote {GOLDEN}");
    }
    assert_eq!(document.current().canonical_digest(), DIGEST_112);
    let golden = std::fs::read(GOLDEN).unwrap();
    assert_eq!(
        saved, golden,
        "the saved form changed; see the module comment"
    );
    let (reopened, container) = opened(GOLDEN, 112, DIGEST_112);
    let current = reopened.current();
    let FeatureKind::MeshBody(mesh) = current.feature(FeatureId(9_002)).unwrap().kind() else {
        panic!("the textured sheet is a mesh body")
    };
    let look = mesh.look.as_ref().expect("the sheet keeps its picture");
    assert_eq!(look.images[0].blob, blob);
    assert_eq!(look.triangles[0].unwrap().uv[1], [2.0, 0.0]);
    assert_eq!(
        container.blobs().get(&blob).map(|bytes| bytes.as_slice()),
        Some(PICTURE_PNG)
    );
    assert_eq!(
        persistence::save_document_store_current_snapshot(&reopened, &container).unwrap(),
        golden
    );
}

/// Only a mesh that shows a picture needs format 112: the format 111 file stays 111
/// until one is placed.
#[test]
fn a_textured_mesh_needs_format_112() {
    let (mut document, mut container) = opened(SAVED_111, 111, DIGEST_111);
    let format = |document: &DocumentStore| {
        let snapshot = persistence::save(&document.current());
        u16::from_le_bytes([snapshot[10], snapshot[11]])
    };
    assert_eq!(format(&document), 111);
    let blob = container.insert_blob(PICTURE_PNG.to_vec()).unwrap();
    document
        .apply_batch(&CommandBatch::new(textured_commands(blob)))
        .unwrap();
    assert_eq!(format(&document), 112);
}

/// The file of an image underlay. Persistence keeps the bytes as they are and never
/// decodes them, so a PNG signature and a few bytes stand for it.
const ORTHOPHOTO: &[u8] = b"\x89PNG\r\n\x1a\nformat 122 image underlay";

/// Format 122 adds the image of an underlay, an orthophoto laid out by its world file
/// (Měchenice MECH-10(a)): a Kečup writing 121 would drop it and keep an underlay with
/// no lines. The golden stays 112 until a 2 × 2 pixel orthophoto of one metre a pixel is
/// added; then the file is 122, keeps the image beside the snapshot and saves the same
/// bytes again after it is reopened.
#[test]
fn an_image_underlay_needs_format_122_and_keeps_its_file() {
    use ketchup_model::graph::sha256_bytes;
    use ketchup_model::underlay::raster::{RasterFormat, UnderlayRaster};
    use ketchup_model::underlay::{UnderlayLines, plan_raster_underlay};
    let (mut document, mut container) = opened(GOLDEN, 112, DIGEST_112);
    let format = |bytes: &[u8]| u16::from_le_bytes([bytes[10], bytes[11]]);
    assert_eq!(format(&persistence::save(&document.current())), 112);
    let lines = UnderlayLines::default().encode();
    let raster = UnderlayRaster {
        image_sha256: sha256_bytes(ORTHOPHOTO),
        format: RasterFormat::Png,
        width_px: 2,
        height_px: 2,
        origin_mm: [0.0, 2000.0],
        column_mm: [1000.0, 0.0],
        row_mm: [0.0, -1000.0],
    };
    let (batch, id) = plan_raster_underlay(
        &document.current(),
        "ortofoto",
        raster.clone(),
        sha256_bytes(&lines),
        [0.0, 0.0],
    )
    .unwrap();
    container.insert_import_blob(lines).unwrap();
    container.insert_import_blob(ORTHOPHOTO.to_vec()).unwrap();
    document.apply_batch(&batch).unwrap();
    assert_eq!(format(&persistence::save(&document.current())), 122);
    let saved = persistence::save_document_store_current_snapshot(&document, &container).unwrap();
    let LoadOutcome::Editable {
        document: reopened,
        audit,
        container_data,
        ..
    } = persistence::load(&saved).unwrap()
    else {
        panic!("the saved file is editable")
    };
    assert_eq!(audit.source_schema, 122);
    assert_eq!(
        reopened.current().underlay(id).unwrap().raster.as_ref(),
        Some(&raster)
    );
    assert_eq!(
        &container_data.blobs()[&raster.image_blob()][..],
        ORTHOPHOTO
    );
    assert_eq!(
        persistence::save_document_store_current_snapshot(&reopened, &container_data).unwrap(),
        saved
    );
}

/// Only a mesh sheet needs format 111: the format 110 file stays 110 until one is placed.
#[test]
fn a_mesh_sheet_needs_format_111() {
    let (mut document, _) = opened(SAVED_110, 110, DIGEST_110);
    let format = |document: &DocumentStore| {
        let snapshot = persistence::save(&document.current());
        u16::from_le_bytes([snapshot[10], snapshot[11]])
    };
    assert_eq!(format(&document), 110);
    document
        .apply_batch(&CommandBatch::new(sheet_commands()))
        .unwrap();
    assert_eq!(format(&document), 111);
}

/// Only a chosen code page needs format 110: the format 109 file stays 109 until one is.
#[test]
fn a_chosen_code_page_needs_format_110() {
    let (mut document, _) = opened(SAVED_109, 109, DIGEST_109);
    let mut underlay = document.current().underlays().next().unwrap().clone();
    let mut saved_format = |code_page: Option<DxfCodePage>| {
        underlay.code_page = code_page;
        document
            .apply_batch(&CommandBatch::new(vec![CanonicalCommand::upsert_underlay(
                underlay.clone(),
            )]))
            .unwrap();
        let snapshot = persistence::save(&document.current());
        u16::from_le_bytes([snapshot[10], snapshot[11]])
    };
    assert_eq!(saved_format(DxfCodePage::parse("DOS852")), 110);
    assert_eq!(saved_format(None), 109);
}

/// Only a drawn fill needs format 109: a drawn line keeps the format 108 file at 108.
#[test]
fn a_drawn_fill_needs_format_109_and_a_drawn_line_does_not() {
    let (mut document, _) = opened(SAVED_108, 108, DIGEST_108);
    let mut underlay = document.current().underlays().next().unwrap().clone();
    let layer = underlay.layers[0].name.clone();
    let mut saved_format = |added: AddedObject| {
        underlay.edits.added.push(added);
        document
            .apply_batch(&CommandBatch::new(vec![CanonicalCommand::upsert_underlay(
                underlay.clone(),
            )]))
            .unwrap();
        let snapshot = persistence::save(&document.current());
        u16::from_le_bytes([snapshot[10], snapshot[11]])
    };
    let line = AddedObject::Drawn {
        layer: layer.clone(),
        shape: DrawnShape::Polyline {
            points_mm: vec![[0.0, 0.0], [100.0, 0.0]],
            closed: false,
        },
    };
    assert_eq!(saved_format(line), 108);
    assert_eq!(saved_format(drawn_fill(&layer)), 109);
}

/// Only a logical group needs format 108: the format 107 file with a group saves as 107,
/// and with the group made logical as 108, which Kečup 0.3.1 refuses as newer instead
/// of dropping the mark.
#[test]
fn a_logical_group_needs_format_108_and_a_plain_one_does_not() {
    let (mut document, container) = opened(SAVED_107, 107, DIGEST_107);
    let saved_format = |document: &DocumentStore| {
        let saved =
            persistence::save_document_store_current_snapshot(document, &container).unwrap();
        let LoadOutcome::Editable {
            audit, document, ..
        } = persistence::load(&saved).unwrap()
        else {
            panic!("the document reopens editable")
        };
        (
            audit.source_schema,
            document.current().group(LOGICAL_GROUP).unwrap().logical(),
        )
    };
    document
        .apply_batch(&CommandBatch::new(vec![CanonicalCommand::CreateGroup {
            id: LOGICAL_GROUP,
            name: "kerbs".to_owned(),
            transform: Transform::identity(),
            parent: None,
        }]))
        .unwrap();
    assert_eq!(saved_format(&document), (107, false));
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetGroupLogical {
                id: LOGICAL_GROUP,
                logical: true,
            },
        ]))
        .unwrap();
    assert_eq!(saved_format(&document), (108, true));
}

/// A drawing stood up as a view, its lines unedited, needs 106 as well: written as 104,
/// a reader of 104 would not know the plane it stands on.
#[test]
fn a_drawing_standing_as_a_view_is_saved_as_format_106() {
    use ketchup_model::underlay::view::{UnderlayView, ViewPlane};
    let (mut document, container) = opened(SAVED_105, 105, DIGEST_105);
    let mut underlay = document.current().underlays().next().unwrap().clone();
    assert!(underlay.edits.is_empty());
    underlay.view = UnderlayView {
        plane: ViewPlane::from_name("front").unwrap(),
        at_mm: 250.0,
    };
    document
        .apply_batch(&CommandBatch::new(vec![CanonicalCommand::upsert_underlay(
            underlay.clone(),
        )]))
        .unwrap();
    let saved = persistence::save_document_store_current_snapshot(&document, &container).unwrap();
    let path = std::env::temp_dir().join(format!("ketchup-view-{}.ketchup", std::process::id()));
    std::fs::write(&path, &saved).unwrap();
    let digest = document.current().canonical_digest();
    let (reopened, _) = opened(path.to_str().unwrap(), 106, &digest);
    std::fs::remove_file(&path).unwrap();
    assert_eq!(reopened.current().underlays().next(), Some(&underlay));
}

/// Every field of the model that is left out of the file while it has its default, as
/// `file: field` under `src/`. Format 103 shipped in Kečup 0.1.0, which drops a field it
/// does not know and loses it at its next Save, so a new optional field of the saved
/// document needs a new format number like any other new field (PS-4): `underlays` and an
/// underlay's `placement` came with format 104, `annotations` with 105, an underlay's
/// `edits` and `view` with 106, its `stretched_objects` with 107, a group's `logical`
/// with 108; a drawn fill is a new shape, not a field, and came with 109; an underlay's
/// `code_page` with 110.
const OPTIONAL_FIELDS: &[&str] = &[
    "annotation.rs: across",                   // Format 135.
    "annotation.rs: anchors",                  // Format 138.
    "assembly_spring.rs: catalogue_reference", // Format 134, with the spring.
    "cam.rs: point_angle_deg",                 // Format 120.
    // CncPart is a generated DXF export, not part of the saved ProductModel.
    "cnc_dxf.rs: setup_notes",
    "document.rs: annotations",
    "document.rs: assembly_ground_contacts", // Format 134.
    "document.rs: assembly_springs",         // Format 134.
    "document.rs: contact_joints",
    "document.rs: floor_z_mm",
    "document.rs: grounded_instances",
    "document.rs: guides", // Format 139.
    "document.rs: hole_threads",
    "document.rs: modeled_threads",
    "document.rs: saved_views",
    "document.rs: shaft_threads",
    "document.rs: tolerance",
    "document.rs: underlays",
    "document/contact_joint.rs: fastens", // Format 123.
    "document/entities.rs: inner",        // Format 117.
    "document/entities.rs: keep",         // Format 119.
    "document/entities.rs: logical",
    "document/entities.rs: look",
    "document/entities.rs: modeled",
    "document/entities.rs: rail",    // Format 116.
    "document/entities.rs: rail",    // Format 116.
    "document/entities.rs: repairs", // Format 124.
    "document/entities.rs: section",
    "document/entities.rs: source_placement", // Format 121.
    "document/entities.rs: up",
    "document/entities.rs: viewport", // Format 137.
    "document/entities.rs: weight",   // Format 119.
    "document/revision.rs: variants",
    "drawing.rs: generated_hole_callout", // Format 113.
    "exact_brep_graph.rs: chamfer_edge_sides",
    "exact_brep_graph.rs: crest_bits",
    "exact_brep_graph.rs: fillet_radius_stations",
    "exact_brep_graph.rs: guide",
    "exact_brep_graph.rs: guide",
    "exact_brep_graph.rs: inner",
    "exact_brep_graph.rs: keep",
    "exact_brep_graph.rs: name",
    "exact_brep_graph.rs: profile_edges",
    "exact_brep_graph.rs: profile_faces",
    "exact_brep_graph.rs: rail",
    "exact_brep_graph.rs: rail",
    "exact_brep_graph.rs: segment_entity_ids",
    "exact_brep_graph.rs: source_format",
    "exact_brep_graph.rs: source_part_index",
    "exact_brep_graph.rs: tolerance",
    "exact_brep_graph.rs: tolerance",
    "exact_brep_graph.rs: tool_name",
    "exact_brep_graph.rs: tool_name",
    "exact_brep_graph.rs: trim_bits",
    "exact_brep_graph.rs: up_bits",
    "exact_brep_graph.rs: weight_bits",
    // A refusal is sent to the AI and the window, never saved in the document.
    "import/dxf/rewrite/refusal.rs: written",
    // The comparison of two revisions answers the AI; it is never saved.
    "import/dxf/rewrite/revisions.rs: difference",
    "underlay.rs: code_page",
    "underlay.rs: edits",
    "underlay.rs: placement",
    "underlay.rs: raster", // Format 122.
    "underlay.rs: view",
    "underlay/angular_dimension.rs: text_override", // Format 130.
    "underlay/dimension.rs: font",                  // Format 133.
    "underlay/dimension.rs: text_override",         // Format 130.
    "underlay/dimension.rs: value",                 // Format 136.
    "underlay/edits.rs: added",
    "underlay/edits.rs: colored_objects",   // Format 129.
    "underlay/edits.rs: groups",            // Format 126.
    "underlay/edits.rs: layered_objects",   // Format 129.
    "underlay/edits.rs: linetyped_objects", // Format 128.
    "underlay/edits.rs: linetypes",         // Format 128.
    "underlay/edits.rs: moved_objects",
    "underlay/edits.rs: redimensioned_objects", // Format 130.
    "underlay/edits.rs: rehatched_objects",     // Format 132.
    "underlay/edits.rs: removed_objects",
    "underlay/edits.rs: reshaped_objects", // Format 125.
    "underlay/edits.rs: retexted_objects", // Format 131.
    "underlay/edits.rs: stretched_objects",
    "underlay/edits.rs: text_font",                // Format 133.
    "underlay/edits.rs: ungrouped",                // Format 126.
    "underlay/edits.rs: weighted_objects",         // Format 127.
    "underlay/elevation_mark.rs: text_override",   // Format 130.
    "underlay/hatch_pattern.rs: dashes_mm",        // Format 132.
    "underlay/hatch_pattern.rs: description",      // Format 132.
    "underlay/leader.rs: bold",                    // Format 132, with the leader.
    "underlay/leader.rs: font",                    // Format 132, with the leader.
    "underlay/leader.rs: italic",                  // Format 132, with the leader.
    "underlay/linetypes.rs: name",                 // Format 128.
    "underlay/radial_dimension.rs: text_override", // Format 130.
    "underlay/rehatch.rs: pattern",                // Format 132.
];

#[test]
fn no_optional_field_is_added_without_a_new_format_number() {
    fn scan(directory: &std::path::Path, root: &std::path::Path, found: &mut Vec<String>) {
        let mut entries = std::fs::read_dir(directory)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect::<Vec<_>>();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                scan(&path, root, found);
                continue;
            }
            if path.extension().is_none_or(|extension| extension != "rs") {
                continue;
            }
            let file = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            let source = std::fs::read_to_string(&path).unwrap();
            let lines = source.lines().collect::<Vec<_>>();
            for (index, line) in lines.iter().enumerate() {
                if !line.contains("skip_serializing_if") || line.trim_start().starts_with("//") {
                    continue;
                }
                let field = lines[index + 1..]
                    .iter()
                    .map(|line| line.trim_start())
                    .filter(|line| !line.starts_with('#'))
                    .find_map(field_name)
                    .unwrap_or_else(|| panic!("no field after {file}:{}", index + 1));
                found.push(format!("{file}: {field}"));
            }
        }
    }
    /// The name of the field `line` declares, as in `pub(crate) name: Type`.
    fn field_name(line: &str) -> Option<&str> {
        let line = line
            .strip_prefix("pub(crate) ")
            .or_else(|| line.strip_prefix("pub "))
            .unwrap_or(line);
        let line = line.strip_prefix("r#").unwrap_or(line);
        let (name, _) = line.split_once(':')?;
        let name = name.trim_end();
        let identifier = name.chars().all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || character == '_'
        });
        (!name.is_empty() && identifier).then_some(name)
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found = Vec::new();
    scan(&root, &root, &mut found);
    found.sort();
    assert_eq!(
        found, OPTIONAL_FIELDS,
        "the optional fields of the model changed. A field of the saved document left out \
         at its default still needs a new format number, because Kečup 0.1.0 would drop it \
         (see the snapshot_codec module comment); list a field outside the document here"
    );
}

/// The format Save writes for a document with one sketch of `entities` and `constraints`.
fn saved_format_of_a_sketch(
    entities: Vec<ketchup_geometry::sketch::SketchEntity>,
    constraints: Vec<ketchup_geometry::sketch::SketchConstraint>,
) -> u16 {
    use ketchup_geometry::sketch::{PrincipalPlane, SketchSpec, WorkplaneSpec};
    let mut document = DocumentStore::new();
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateDefinition {
                id: DefinitionId(1),
                name: "Sketch".into(),
            },
            CanonicalCommand::CreateFeature {
                id: FeatureId(1),
                definition_id: DefinitionId(1),
                name: "XY".into(),
                kind: FeatureKind::Workplane(WorkplaneSpec::principal(PrincipalPlane::Xy)),
            },
            CanonicalCommand::CreateFeature {
                id: FeatureId(2),
                definition_id: DefinitionId(1),
                name: "Sketch".into(),
                kind: FeatureKind::Sketch(SketchSpec {
                    workplane: FeatureId(1),
                    entities,
                    constraints,
                }),
            },
        ]))
        .unwrap();
    let snapshot = persistence::save(&document.current());
    u16::from_le_bytes([snapshot[10], snapshot[11]])
}

/// PR #109 CI (release reads): Kečup 0.3.3 and every release before it took a sketch
/// for damaged when it had no constraints and more than 512 unknowns, or two arcs of
/// one circle, both of which a standard part's profile now draws; it opened its older
/// `.recovery` instead and overwrote the file at its next Save. Such a sketch makes the
/// file 114, which they refuse as newer; one they read stays 103.
#[test]
fn a_sketch_released_versions_take_for_damaged_needs_format_114() {
    use ketchup_geometry::sketch::{
        SketchConstraint, SketchConstraintId, SketchConstraintKind, SketchEntity, SketchEntityId,
    };
    let lines = |count: u64| {
        (1..=count)
            .map(|index| SketchEntity::Line {
                id: SketchEntityId(index),
                start_mm: [0.0, index as f64],
                end_mm: [10.0, index as f64],
            })
            .collect::<Vec<_>>()
    };
    // Four unknowns a line: 128 lines are 512, the most a released version solves.
    assert_eq!(saved_format_of_a_sketch(lines(128), Vec::new()), 103);
    assert_eq!(saved_format_of_a_sketch(lines(129), Vec::new()), 114);
    let horizontal = |entity| SketchConstraint {
        id: SketchConstraintId(1),
        kind: SketchConstraintKind::Horizontal {
            entity: SketchEntityId(entity),
        },
    };
    assert_eq!(saved_format_of_a_sketch(lines(3), vec![horizontal(1)]), 103);

    let arc = |id, start_mm, end_mm| SketchEntity::Arc {
        id: SketchEntityId(id),
        start_mm,
        end_mm,
        center_mm: [0.0, 0.0],
        clockwise: false,
    };
    assert_eq!(
        saved_format_of_a_sketch(vec![arc(1, [10.0, 0.0], [0.0, 10.0])], Vec::new()),
        103
    );
    assert_eq!(
        saved_format_of_a_sketch(
            vec![
                arc(1, [10.0, 0.0], [0.0, 10.0]),
                arc(2, [-10.0, 0.0], [0.0, -10.0]),
            ],
            Vec::new()
        ),
        114
    );
    // Two halves of one circle follow each other, and a released version reads them
    // (examples/wardrobe-chair-table.ketchup).
    assert_eq!(
        saved_format_of_a_sketch(
            vec![
                arc(1, [10.0, 0.0], [-10.0, 0.0]),
                arc(2, [-10.0, 0.0], [10.0, 0.0]),
            ],
            Vec::new()
        ),
        103
    );
}

/// No released Kečup knows a surface spanning boundary curves, so a document with one
/// saves as 115, which they refuse as newer instead of taking it for damaged, and
/// reopens as saved.
#[test]
fn a_boundary_surface_needs_format_115_and_reopens_as_saved() {
    use ketchup_model::document::{SpatialPathSegment, SurfaceBodySpec};
    let line = |start_mm, end_mm| SpatialPathSegment::Line { start_mm, end_mm };
    let mut document = DocumentStore::new();
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateDefinition {
                id: DefinitionId(1),
                name: "Patch".into(),
            },
            CanonicalCommand::CreateFeature {
                id: FeatureId(1),
                definition_id: DefinitionId(1),
                name: "Boundary surface".into(),
                kind: FeatureKind::SurfaceBody(SurfaceBodySpec::Boundary {
                    segments: vec![
                        line([0.0, 0.0, 0.0], [40.0, 0.0, 10.0]),
                        line([40.0, 0.0, 10.0], [40.0, 30.0, 0.0]),
                        line([40.0, 30.0, 0.0], [0.0, 30.0, 10.0]),
                        line([0.0, 30.0, 10.0], [0.0, 0.0, 0.0]),
                    ],
                    inner: Vec::new(),
                }),
            },
        ]))
        .unwrap();
    let bytes = persistence::save(&document.current());
    assert_eq!(u16::from_le_bytes([bytes[10], bytes[11]]), 115);
    let reopened = persistence::load(&bytes).unwrap().snapshot();
    assert_eq!(
        reopened.canonical_digest(),
        document.current().canonical_digest()
    );
}

/// A Kečup that writes 134 would drop the way a dimension drawn in an elevation is set off,
/// so such a document saves as 135 and reopens as saved; one without it stays 105.
#[test]
fn a_dimension_set_off_upright_needs_format_135_and_reopens_as_saved() {
    for (across, format) in [(None, 105), (Some([0.0, 0.0, 1.0]), 135)] {
        let mut document = DocumentStore::new();
        let annotations = vec![Annotation {
            name: "width".to_owned(),
            tags: BTreeSet::new(),
            mark: AnnotationMark::Dimension {
                from_mm: [0.0; 3],
                to_mm: [300.0, 0.0, 0.0],
                offset_mm: 40.0,
                height_mm: 2.5,
                across,
                anchors: None,
            },
        }];
        document
            .apply_batch(&CommandBatch::new(vec![CanonicalCommand::SetAnnotations {
                annotations: annotations.clone(),
            }]))
            .unwrap();
        let bytes = persistence::save(&document.current());
        assert_eq!(u16::from_le_bytes([bytes[10], bytes[11]]), format);
        let reopened = persistence::load(&bytes).unwrap().snapshot();
        assert_eq!(reopened.annotations(), annotations);
        assert_eq!(
            reopened.canonical_digest(),
            document.current().canonical_digest()
        );
    }
}

/// Every Kečup that writes 139 takes a path with a sharp corner for damaged, so a document with
/// one saves as 140, which it refuses as newer; a smooth path keeps the format it had.
#[test]
fn a_path_that_turns_sharply_needs_format_140_and_reopens_as_saved() {
    use ketchup_model::document::SpatialPathSegment::{CircularArc, Line};
    let line = |start_mm, end_mm| Line { start_mm, end_mm };
    let run = line([0.0; 3], [100.0, 0.0, 0.0]);
    let bend = CircularArc {
        start_mm: [100.0, 0.0, 0.0],
        end_mm: [150.0, 50.0, 0.0],
        center_mm: [100.0, 50.0, 0.0],
        normal: [0.0, 0.0, 1.0],
        clockwise: false,
    };
    let corner = line([100.0, 0.0, 0.0], [100.0, 50.0, 0.0]);
    for (next, format) in [(bend, 103), (corner, 140)] {
        let mut document = DocumentStore::new();
        let kind = FeatureKind::SpatialPath {
            segments: vec![run.clone(), next],
        };
        document
            .apply_batch(&CommandBatch::new(vec![
                CanonicalCommand::CreateDefinition {
                    id: DefinitionId(1),
                    name: "Path".into(),
                },
                CanonicalCommand::CreateFeature {
                    id: FeatureId(1),
                    definition_id: DefinitionId(1),
                    name: "Path".into(),
                    kind: kind.clone(),
                },
            ]))
            .unwrap();
        let bytes = persistence::save(&document.current());
        assert_eq!(u16::from_le_bytes([bytes[10], bytes[11]]), format);
        let reopened = persistence::load(&bytes).unwrap().snapshot();
        assert_eq!(reopened.feature(FeatureId(1)).unwrap().kind(), &kind);
        assert_eq!(
            reopened.canonical_digest(),
            document.current().canonical_digest()
        );
    }
}

/// A Kečup that writes 138 does not know guides, so a document with them saves as 139 and
/// reopens as saved. Once they are deleted it is the document, and the format, it was before.
#[test]
fn guides_need_format_139_until_they_are_deleted() {
    use ketchup_model::guide::Guide;
    let guides = vec![
        Guide::line([0.0, 600.0, 18.0], [3.0, 0.0, 4.0]).unwrap(),
        Guide::Point {
            at_mm: [300.0, 0.25, -7.0],
        },
    ];
    let (mut document, container) = opened(SAVED_105, 105, DIGEST_105);
    let path = std::env::temp_dir().join(format!("ketchup-guides-{}.ketchup", std::process::id()));
    let mut saved_as = |guides: &[Guide], format: u16| {
        document
            .apply_batch(&CommandBatch::new(vec![CanonicalCommand::SetGuides {
                guides: guides.to_vec(),
            }]))
            .unwrap();
        let saved =
            persistence::save_document_store_current_snapshot(&document, &container).unwrap();
        std::fs::write(&path, &saved).unwrap();
        let digest = document.current().canonical_digest();
        let (reopened, _) = opened(path.to_str().unwrap(), format, &digest);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(reopened.current().guides(), guides);
        digest
    };
    saved_as(&guides, 139);
    assert_eq!(saved_as(&[], 105), DIGEST_105);
}

/// A Kečup that writes 137 would drop the parts a dimension follows, so such a document saves
/// as 138 and reopens as saved; one that follows nothing keeps the format it had.
#[test]
fn a_dimension_that_follows_a_part_needs_format_138_and_reopens_as_saved() {
    use ketchup_model::annotation::anchor::{DimensionAnchors, Place, PointAnchor, Side};
    use ketchup_model::document::{BodyId, InstancePath};
    let corner = PointAnchor {
        part: Some(InstancePath::root(OccurrenceId(1))),
        part_name: "Board".to_owned(),
        body: Some(BodyId(1)),
        local_mm: [300.0, 0.0, 0.0],
        sides: [Side::High, Side::Low, Side::Low],
        place: Place::Corner,
    };
    let anchors = DimensionAnchors {
        from: None,
        to: Some(corner),
    };
    for (anchors, format) in [(None, 105), (Some(Box::new(anchors)), 138)] {
        let mut document = DocumentStore::new();
        let annotations = vec![Annotation {
            name: "width".to_owned(),
            tags: BTreeSet::new(),
            mark: AnnotationMark::Dimension {
                from_mm: [0.0; 3],
                to_mm: [300.0, 0.0, 0.0],
                offset_mm: 40.0,
                height_mm: 2.5,
                across: None,
                anchors,
            },
        }];
        document
            .apply_batch(&CommandBatch::new(vec![CanonicalCommand::SetAnnotations {
                annotations: annotations.clone(),
            }]))
            .unwrap();
        let bytes = persistence::save(&document.current());
        assert_eq!(u16::from_le_bytes([bytes[10], bytes[11]]), format);
        let reopened = persistence::load(&bytes).unwrap().snapshot();
        assert_eq!(reopened.annotations(), annotations);
        assert_eq!(
            reopened.canonical_digest(),
            document.current().canonical_digest()
        );
    }
}

/// A Kečup that writes 136 would drop the window a view was saved in, and show the view moved
/// off the model in another one, so such a document saves as 137 and reopens as saved; a view
/// of an older file keeps the format it had.
#[test]
fn a_view_that_knows_its_window_needs_format_137_and_reopens_as_saved() {
    use ketchup_model::document::{SavedCamera, SavedView, SavedViewId};
    for (viewport, format) in [(None, 103), (Some([1200.0, 700.0]), 137)] {
        let view = SavedView {
            id: SavedViewId(1),
            name: "Front".to_owned(),
            camera: SavedCamera {
                parallel: true,
                yaw_rad: 0.0,
                pitch_rad: -1.5,
                target_z_mm: 10.0,
                zoom: 2.0,
                pan: [30.0, -40.0],
                viewport,
            },
            style: BTreeSet::new(),
            hidden_tags: BTreeSet::new(),
            section: None,
        };
        let mut document = DocumentStore::new();
        document
            .apply_batch(&CommandBatch::new(vec![CanonicalCommand::UpsertSavedView(
                view.clone(),
            )]))
            .unwrap();
        let bytes = persistence::save(&document.current());
        assert_eq!(u16::from_le_bytes([bytes[10], bytes[11]]), format);
        let reopened = persistence::load(&bytes).unwrap().snapshot();
        assert_eq!(reopened.saved_view(SavedViewId(1)), Some(&view));
        assert_eq!(
            reopened.canonical_digest(),
            document.current().canonical_digest()
        );
    }
}
