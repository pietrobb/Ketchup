//! Peťo 2026-12-08, bod 6: lines of an underlay's drawing, read or drawn in Kečup, given a
//! lineweight from the list, one Undo step; drawn with it, kept in the document and in
//! its copies, and written back as the entity's group 370.
use std::collections::BTreeMap;

use ketchup_model::document::DocumentStore;
use ketchup_model::graph::sha256_bytes;
use ketchup_model::import::{
    DxfEditRefusal, DxfImportOptions, EditedDxfError, read_dxf_underlay, write_edited_dxf,
};
use ketchup_model::persistence;
use ketchup_model::underlay::drawn::DrawnShape;
use ketchup_model::underlay::edits::{
    ObjectTransform, UnderlayObjectError, plan_underlay_drawing, plan_underlay_edit_discard,
    plan_underlay_object_transform,
};
use ketchup_model::underlay::weights::{BY_LAYER, plan_underlay_lineweight};
use ketchup_model::underlay::{UnderlayId, UnderlayLines, plan_underlay};

/// A line, a line of its own weight 0.70 mm and a text of a drawing of version `version`,
/// written with subclass markers from DXF 13 on.
fn drawing(version: &str) -> String {
    let (entity, line, text) = if version >= "AC1012" {
        ("100\nAcDbEntity\n", "100\nAcDbLine\n", "100\nAcDbText\n")
    } else {
        ("", "", "")
    };
    format!(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\n{version}\n9\n$HANDSEED\n5\n100\n\
         9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
         0\nSECTION\n2\nENTITIES\n\
         0\nLINE\n5\n10\n{entity}8\nwalls\n{line}10\n0\n20\n0\n11\n100\n21\n0\n\
         0\nLINE\n5\n11\n{entity}8\nwalls\n370\n70\n{line}10\n0\n20\n50\n11\n100\n21\n50\n\
         0\nTEXT\n5\n30\n{entity}8\nwalls\n{text}10\n0\n20\n80\n40\n10\n1\nWC\n\
         0\nENDSEC\n0\nEOF\n"
    )
}

fn id_of(lines: &UnderlayLines, handle: u64) -> u32 {
    let index = (lines.objects().objects.iter())
        .position(|object| object.parent.is_none() && object.handle == handle)
        .unwrap();
    u32::try_from(index).unwrap()
}

/// The lineweight, in hundredths of a millimetre, each polyline of object `id` is drawn
/// with.
fn weights_of(lines: &UnderlayLines, id: u32) -> Vec<u16> {
    let object = &lines.objects().objects[usize::try_from(id).unwrap()];
    let mut weights = Vec::new();
    for part in &object.parts {
        let layer = &lines.layers()[usize::try_from(part.layer).unwrap()];
        let mut start = 0;
        for (end, style) in layer.polyline_ends().iter().zip(layer.polyline_styles()) {
            if start >= usize::try_from(part.points.start).unwrap()
                && *end <= usize::try_from(part.points.end).unwrap()
            {
                weights.push(lines.style(*style).weight_hmm);
            }
            start = *end;
        }
    }
    weights
}

fn document_of(lines: &UnderlayLines) -> (DocumentStore, UnderlayId) {
    let mut document = DocumentStore::new();
    let (batch, id) = plan_underlay(
        &document.current(),
        "plan",
        &["walls".into()],
        &[],
        sha256_bytes(&lines.encode()),
        [0.0, 0.0],
        None,
    )
    .unwrap();
    document.apply_batch(&batch).unwrap();
    (document, id)
}

/// Each pair's code and value of `written` without the spaces they are padded with.
fn trimmed(written: &[u8]) -> String {
    String::from_utf8(written.to_vec())
        .unwrap()
        .lines()
        .map(|line| format!("{}\n", line.trim()))
        .collect()
}

#[test]
fn lines_of_a_drawing_are_given_a_lineweight_one_undo_step() {
    let read = read_dxf_underlay(drawing("AC1015").as_bytes(), DxfImportOptions::new(None))
        .unwrap()
        .lines;
    let [wall, own, text] = [0x10, 0x11, 0x30].map(|handle| id_of(&read, handle));
    // Read as the drawing gives them: the default 0.25 mm, and its own 0.70 mm.
    assert_eq!(weights_of(&read, wall), vec![25]);
    assert_eq!(weights_of(&read, own), vec![70]);
    let (mut document, id) = document_of(&read);
    let drawn = |document: &DocumentStore| {
        let underlay = document.current().underlay(id).unwrap().clone();
        read.clone().edited(&underlay.edits, &underlay.layers)
    };
    let weigh = |document: &mut DocumentStore, ids: &[u32], weight: i16| {
        let batch =
            plan_underlay_lineweight(&document.current(), id, &drawn(document), ids, weight)?;
        document.apply_batch(&batch).unwrap();
        Ok::<_, UnderlayObjectError>(())
    };
    let weighted = |document: &DocumentStore| {
        (document.current().underlay(id).unwrap().edits)
            .weighted_objects
            .clone()
    };
    let steps = document.visible_undo_steps();
    let key = document.current().underlay(id).unwrap().lines_key();

    // A text takes none; with a line, the line alone takes it.
    assert_eq!(
        weigh(&mut document, &[text], 50).unwrap_err(),
        UnderlayObjectError::NoLineToWeigh
    );
    assert_eq!(
        weigh(&mut document, &[wall], 37).unwrap_err(),
        UnderlayObjectError::InvalidLineweight(37)
    );
    weigh(&mut document, &[wall, text], 50).unwrap();
    assert_eq!(weighted(&document), BTreeMap::from([(wall, 50)]));
    assert_eq!(document.visible_undo_steps(), steps + 1);
    assert_ne!(document.current().underlay(id).unwrap().lines_key(), key);
    let lines = drawn(&document);
    assert_eq!(weights_of(&lines, wall), vec![50]);
    assert_eq!(weights_of(&lines, own), vec![70]);
    // 0.00 is a weight too; ByLayer keeps the weight it was read with on screen.
    weigh(&mut document, &[own], 0).unwrap();
    assert_eq!(weights_of(&drawn(&document), own), vec![0]);
    weigh(&mut document, &[own], BY_LAYER).unwrap();
    assert_eq!(weights_of(&drawn(&document), own), vec![70]);
    assert_eq!(
        weighted(&document),
        BTreeMap::from([(wall, 50), (own, BY_LAYER)])
    );

    // A copy keeps the weight; a line drawn in Kečup takes one too.
    let snapshot = document.current();
    let lines = drawn(&document);
    let copy_id = u32::try_from(lines.objects().objects.len()).unwrap();
    let map = [[1.0, 0.0, 0.0], [0.0, 1.0, 300.0]];
    let batch = plan_underlay_object_transform(
        &snapshot,
        id,
        &lines,
        &[wall],
        &map,
        ObjectTransform::Copy { read: &read },
    )
    .unwrap();
    document.apply_batch(&batch).unwrap();
    assert_eq!(weighted(&document).get(&copy_id), Some(&50));
    assert_eq!(weights_of(&drawn(&document), copy_id), vec![50]);
    let shape = DrawnShape::Polyline {
        points_mm: vec![[0.0, 200.0], [100.0, 200.0]],
        closed: false,
    };
    let batch = plan_underlay_drawing(&document.current(), id, "walls", vec![shape]).unwrap();
    document.apply_batch(&batch).unwrap();
    let added = copy_id + 1;
    weigh(&mut document, &[added], 35).unwrap();
    assert_eq!(weights_of(&drawn(&document), added), vec![35]);

    // Saved and opened, the weights are there.
    let mut container = persistence::ContainerData::default();
    container.insert_blob(read.encode()).unwrap();
    let file = persistence::save_container(&document.current(), &container).unwrap();
    let opened = persistence::load(&file).unwrap();
    assert_eq!(
        opened
            .snapshot()
            .underlay(id)
            .unwrap()
            .edits
            .weighted_objects,
        weighted(&document)
    );

    // Discarded, the line is drawn as read again; undone, it has its weight back.
    let batch =
        plan_underlay_edit_discard(&document.current(), id, &drawn(&document), &[wall]).unwrap();
    document.apply_batch(&batch).unwrap();
    assert_eq!(weighted(&document).get(&wall), None);
    assert_eq!(weights_of(&drawn(&document), wall), vec![25]);
    document.undo().unwrap();
    assert_eq!(weights_of(&drawn(&document), wall), vec![50]);
}

/// Written back, each weight is the entity's 370: set where it has one, else put after its
/// layer; a line drawn in Kečup has one too. A drawing before DXF 2000 has no lineweights,
/// so a weight given in it is refused rather than lost.
#[test]
fn a_lineweight_is_written_back_as_group_370() {
    let source = drawing("AC1015");
    let options = || DxfImportOptions::new(None);
    let read = read_dxf_underlay(source.as_bytes(), options())
        .unwrap()
        .lines;
    let [wall, own] = [0x10, 0x11].map(|handle| id_of(&read, handle));
    let (mut document, id) = document_of(&read);
    let shape = DrawnShape::Polyline {
        points_mm: vec![[0.0, 200.0], [100.0, 200.0]],
        closed: false,
    };
    let batch = plan_underlay_drawing(&document.current(), id, "walls", vec![shape]).unwrap();
    document.apply_batch(&batch).unwrap();
    let added = u32::try_from(read.objects().objects.len()).unwrap();
    for (ids, weight) in [(vec![wall], 50), (vec![own], BY_LAYER), (vec![added], 35)] {
        let underlay = document.current().underlay(id).unwrap().clone();
        let lines = read.clone().edited(&underlay.edits, &underlay.layers);
        let batch =
            plan_underlay_lineweight(&document.current(), id, &lines, &ids, weight).unwrap();
        document.apply_batch(&batch).unwrap();
    }
    let edits = document.current().underlay(id).unwrap().edits.clone();
    let written = write_edited_dxf(source.as_bytes(), options(), &read, &edits)
        .unwrap_or_else(|error| panic!("{error}"))
        .dxf;
    let text_of = trimmed(&written);
    assert!(
        text_of.contains("0\nLINE\n5\n10\n100\nAcDbEntity\n8\nwalls\n370\n50\n100\nAcDbLine\n"),
        "{text_of}"
    );
    assert!(
        text_of.contains("0\nLINE\n5\n11\n100\nAcDbEntity\n8\nwalls\n370\n-1\n100\nAcDbLine\n"),
        "{text_of}"
    );
    assert!(
        text_of.contains("8\nwalls\n370\n35\n100\nAcDbLine\n10\n0\n20\n200\n"),
        "{text_of}"
    );
    // Read again, the drawing draws them so: ByLayer of a layer the table does not name
    // is the default 0.25 mm.
    let again = read_dxf_underlay(&written, options()).unwrap().lines;
    assert_eq!(weights_of(&again, id_of(&again, 0x10)), vec![50]);
    assert_eq!(weights_of(&again, id_of(&again, 0x11)), vec![25]);

    let old = drawing("AC1009");
    let read = read_dxf_underlay(old.as_bytes(), options()).unwrap().lines;
    let wall = id_of(&read, 0x10);
    let (mut document, id) = document_of(&read);
    let batch = plan_underlay_lineweight(&document.current(), id, &read, &[wall], 50).unwrap();
    document.apply_batch(&batch).unwrap();
    let edits = document.current().underlay(id).unwrap().edits.clone();
    assert!(matches!(
        write_edited_dxf(old.as_bytes(), options(), &read, &edits),
        Err(EditedDxfError::Refused(DxfEditRefusal::LineweightBeforeDxf2000 { object }))
            if object == wall
    ));
}
