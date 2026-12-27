//! Capability review 1496 (Peťo 2026-12-08, bod 10): the texts of a drawing's block
//! attributes — a title block's fields, room names, door tags — are texts one changes as
//! any other: each attribute of an insert is an object of its own the insert placed, takes
//! a text change in one Undo step, moves and is copied with its insert, and is written
//! back into its ATTRIB, the insert's other attributes and its SEQEND as they were.
use ketchup_model::document::DocumentStore;
use ketchup_model::graph::sha256_bytes;
use ketchup_model::import::{DxfImportOptions, read_dxf_underlay, write_edited_dxf};
use ketchup_model::underlay::edits::{
    ObjectTransform, UnderlayObjectError, plan_underlay_edit_discard,
    plan_underlay_object_transform,
};
use ketchup_model::underlay::retext::{
    TextEdit, TextFont, attribute_texts, plan_underlay_text_edit, text_edit_of,
};
use ketchup_model::underlay::text::UnderlayText;
use ketchup_model::underlay::{UnderlayId, UnderlayLines, plan_underlay};

/// A title block `PECIATKA` with a line and an attribute definition, placed once with its
/// attributes NAZOV and MIESTO 2.5 high and an invisible one; and a text.
const DRAWING: &str = "0\nSECTION\n2\nHEADER\n9\n$HANDSEED\n5\n100\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
     0\nSECTION\n2\nBLOCKS\n\
     0\nBLOCK\n8\n0\n2\nPECIATKA\n70\n2\n10\n0\n20\n0\n\
     0\nLINE\n5\nA2\n8\n0\n10\n0\n20\n0\n11\n100\n21\n0\n\
     0\nATTDEF\n5\nA1\n8\n0\n10\n0\n20\n10\n40\n2.5\n1\n\n3\nNazov\n2\nNAZOV\n70\n0\n\
     0\nENDBLK\n0\nENDSEC\n\
     0\nSECTION\n2\nENTITIES\n\
     0\nINSERT\n5\n20\n8\nrazitko\n66\n1\n2\nPECIATKA\n10\n100\n20\n50\n\
     0\nATTRIB\n5\n21\n8\nrazitko\n10\n100\n20\n60\n40\n2.5\n1\nRodinny dom\n2\nNAZOV\n70\n0\n\
     0\nATTRIB\n5\n24\n8\nrazitko\n10\n100\n20\n65\n40\n2.5\n1\nskryte\n2\nKOD\n70\n1\n\
     0\nATTRIB\n5\n22\n8\nrazitko\n10\n100\n20\n55\n40\n2.5\n1\nBratislava\n2\nMIESTO\n70\n0\n\
     0\nSEQEND\n5\n23\n8\nrazitko\n\
     0\nTEXT\n5\n30\n8\nrazitko\n10\n0\n20\n80\n40\n10\n1\nWC\n\
     0\nENDSEC\n0\nEOF\n";

fn lines_of(source: &[u8]) -> UnderlayLines {
    read_dxf_underlay(source, DxfImportOptions::new(None))
        .unwrap()
        .lines
}

/// The id of the object of handle `handle`.
fn id_of(lines: &UnderlayLines, handle: u64) -> u32 {
    let index = (lines.objects().objects.iter())
        .position(|object| object.handle == handle)
        .unwrap_or_else(|| panic!("no object {handle:X}"));
    u32::try_from(index).unwrap()
}

/// The texts object `id` draws.
fn texts_of(lines: &UnderlayLines, id: u32) -> Vec<UnderlayText> {
    let object = &lines.objects().objects[usize::try_from(id).unwrap()];
    let mut texts = Vec::new();
    for part in &object.parts {
        let layer = &lines.layers()[usize::try_from(part.layer).unwrap()];
        let range =
            usize::try_from(part.texts.start).unwrap()..usize::try_from(part.texts.end).unwrap();
        texts.extend_from_slice(&layer.texts()[range]);
    }
    texts
}

fn document_of(lines: &UnderlayLines) -> (DocumentStore, UnderlayId) {
    let mut document = DocumentStore::new();
    let (batch, id) = plan_underlay(
        &document.current(),
        "plan",
        &["razitko".into()],
        &[],
        sha256_bytes(&lines.encode()),
        [0.0, 0.0],
        None,
    )
    .unwrap();
    document.apply_batch(&batch).unwrap();
    (document, id)
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

fn retyped(text: &str, height_mm: f64) -> TextEdit {
    TextEdit {
        text: text.into(),
        height_mm,
        rotation_deg: 0.0,
        font: TextFont::AsRead,
        bold: false,
        italic: false,
    }
}

#[test]
fn an_attribute_of_an_insert_is_a_text_changed_moved_copied_and_written_back() {
    let read = lines_of(DRAWING.as_bytes());
    let insert = id_of(&read, 0x20);
    let [nazov, hidden, miesto] = [0x21, 0x24, 0x22].map(|handle| id_of(&read, handle));
    // Each ATTRIB is an object the insert placed; the visible ones draw their own text.
    for attribute in [nazov, hidden, miesto] {
        let object = &read.objects().objects[usize::try_from(attribute).unwrap()];
        assert_eq!(object.kind.name(), "ATTRIB");
        assert_eq!(object.parent, Some(insert));
    }
    assert_eq!(texts_of(&read, insert), []);
    assert_eq!(texts_of(&read, hidden), []);
    // The Text card of the insert offers its attributes that draw a text, by tag.
    assert_eq!(
        attribute_texts(&read, insert),
        [(nazov, "NAZOV".to_owned()), (miesto, "MIESTO".to_owned())]
    );
    assert_eq!(text_edit_of(&read, &Default::default(), insert), None);
    let as_read = text_edit_of(&read, &Default::default(), nazov).unwrap();
    assert_eq!(as_read.text, "Rodinny dom");
    assert!(close(as_read.height_mm, 2.5));

    let (mut document, id) = document_of(&read);
    let drawn = |document: &DocumentStore| {
        let underlay = document.current().underlay(id).unwrap().clone();
        read.clone().edited(&underlay.edits, &underlay.layers)
    };
    let retext = |document: &mut DocumentStore, object: u32, edit: TextEdit| {
        let batch =
            plan_underlay_text_edit(&document.current(), id, &drawn(document), object, edit)?;
        document.apply_batch(&batch).unwrap();
        Ok::<_, UnderlayObjectError>(())
    };
    // An attribute is written as one line.
    assert_eq!(
        retext(&mut document, nazov, retyped("Bytovy\ndom", 2.5)).unwrap_err(),
        UnderlayObjectError::InvalidText
    );
    let steps = document.visible_undo_steps();
    retext(&mut document, nazov, retyped("Bytovy dom", 3.5)).unwrap();
    assert_eq!(document.visible_undo_steps(), steps + 1);
    let [changed] = texts_of(&drawn(&document), nazov).try_into().unwrap();
    assert_eq!(changed.text, "Bytovy dom");
    assert!(close(changed.height_mm, 3.5));
    let [kept] = texts_of(&drawn(&document), miesto).try_into().unwrap();
    assert_eq!(kept.text, "Bratislava");

    // Its insert moved and scaled twice, the change goes with it; a copy has it too.
    let scale = [[2.0, 0.0, 10.0], [0.0, 2.0, 0.0]];
    let move_insert = |document: &mut DocumentStore, map, copy| {
        let batch = plan_underlay_object_transform(
            &document.current(),
            id,
            &drawn(document),
            &[insert],
            &map,
            if copy {
                ObjectTransform::Copy { read: &read }
            } else {
                ObjectTransform::Move { known: &[] }
            },
        )
        .unwrap();
        document.apply_batch(&batch).unwrap();
    };
    move_insert(&mut document, scale, false);
    let [moved] = texts_of(&drawn(&document), nazov).try_into().unwrap();
    assert_eq!(moved.text, "Bytovy dom");
    assert!(close(moved.height_mm, 7.0));
    assert_eq!(moved.anchor_mm, [210.0, 120.0]);
    let shift = [[1.0, 0.0, 0.0], [0.0, 1.0, 500.0]];
    move_insert(&mut document, shift, true);
    let copy = u32::try_from(read.objects().objects.len()).unwrap();
    let copied_nazov = copy + (nazov - insert);
    let [copied] = texts_of(&drawn(&document), copied_nazov)
        .try_into()
        .unwrap();
    assert_eq!(copied.text, "Bytovy dom");
    assert!(close(copied.height_mm, 7.0));
    assert_eq!(copied.anchor_mm, [210.0, 620.0]);
    // The copy's own attribute takes a change of its own.
    retext(&mut document, copied_nazov, retyped("Garaz", 7.0)).unwrap();

    // Written back, each ATTRIB keeps its tag, the others and the SEQEND are as they were.
    let edits = document.current().underlay(id).unwrap().edits.clone();
    let written = write_edited_dxf(
        DRAWING.as_bytes(),
        DxfImportOptions::new(None),
        &read,
        &edits,
    )
    .unwrap()
    .dxf;
    let text = String::from_utf8(written.clone())
        .unwrap()
        .lines()
        .map(|line| format!("{}\n", line.trim()))
        .collect::<String>();
    assert!(text.contains("1\nBytovy dom\n2\nNAZOV\n"), "{text}");
    assert!(text.contains("0\nATTRIB\n5\n22\n"), "{text}");
    assert!(text.contains("1\nBratislava\n2\nMIESTO\n"), "{text}");
    assert!(text.contains("1\nskryte\n2\nKOD\n"), "{text}");
    assert!(text.contains("1\nGaraz\n"), "{text}");
    assert!(!text.contains("Rodinny dom"), "{text}");
    assert_eq!(text.matches("0\nSEQEND\n").count(), 2, "{text}");
    // Read again, the attributes are as they were made.
    let again = lines_of(&written);
    let [reread] = texts_of(&again, id_of(&again, 0x21)).try_into().unwrap();
    assert_eq!(reread.text, "Bytovy dom");
    assert!(close(reread.height_mm, 7.0));
    let [other] = texts_of(&again, id_of(&again, 0x22)).try_into().unwrap();
    assert_eq!(other.text, "Bratislava");

    // Its insert's edits discarded, the attribute is as read again.
    let batch =
        plan_underlay_edit_discard(&document.current(), id, &drawn(&document), &[insert]).unwrap();
    document.apply_batch(&batch).unwrap();
    let [discarded] = texts_of(&drawn(&document), nazov).try_into().unwrap();
    assert_eq!(discarded.text, "Rodinny dom");
}
