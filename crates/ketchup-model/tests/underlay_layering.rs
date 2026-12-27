//! Peťo 2026-12-08, bod 8: objects of an underlay's drawing, read or drawn in Kečup, moved
//! to another of its layers, one Undo step; drawn on it, so hidden with it, kept in the
//! document and in its copies, and written back as the entity's group 8.
use ketchup_model::document::DocumentStore;
use ketchup_model::graph::sha256_bytes;
use ketchup_model::import::{DxfImportOptions, read_dxf_underlay, write_edited_dxf};
use ketchup_model::persistence;
use ketchup_model::underlay::drawn::DrawnShape;
use ketchup_model::underlay::edits::{
    ObjectTransform, UnderlayObjectError, plan_underlay_drawing, plan_underlay_edit_discard,
    plan_underlay_object_transform,
};
use ketchup_model::underlay::layering::plan_underlay_layer;
use ketchup_model::underlay::{UnderlayId, UnderlayLines, plan_underlay};

/// A line and a text on layer walls and a line on layer doors, DXF 2004.
const DRAWING: &str = "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1018\n9\n$HANDSEED\n5\n100\n\
     9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
     0\nSECTION\n2\nENTITIES\n\
     0\nLINE\n5\n10\n100\nAcDbEntity\n8\nwalls\n100\nAcDbLine\n10\n0\n20\n0\n11\n100\n21\n0\n\
     0\nLINE\n5\n11\n100\nAcDbEntity\n8\ndoors\n100\nAcDbLine\n10\n0\n20\n50\n11\n100\n21\n50\n\
     0\nTEXT\n5\n30\n100\nAcDbEntity\n8\nwalls\n100\nAcDbText\n10\n0\n20\n80\n40\n10\n1\nWC\n\
     0\nENDSEC\n0\nEOF\n";

fn id_of(lines: &UnderlayLines, handle: u64) -> u32 {
    let index = (lines.objects().objects.iter())
        .position(|object| object.parent.is_none() && object.handle == handle)
        .unwrap();
    u32::try_from(index).unwrap()
}

/// The name of the layer of the lines each piece of object `id` is drawn on, and of the
/// object's own layer.
fn layers_of(lines: &UnderlayLines, names: &[String], id: u32) -> (Vec<String>, String) {
    let object = &lines.objects().objects[usize::try_from(id).unwrap()];
    let drawn = (object.parts.iter())
        .map(|part| names[usize::try_from(part.layer).unwrap()].clone())
        .collect();
    (drawn, lines.objects().layer_name(object).to_owned())
}

fn trimmed(written: &[u8]) -> String {
    String::from_utf8(written.to_vec())
        .unwrap()
        .lines()
        .map(|line| format!("{}\n", line.trim()))
        .collect()
}

#[test]
fn objects_of_a_drawing_move_to_another_layer_one_undo_step_and_are_written_as_group_8() {
    let options = || DxfImportOptions::new(None);
    let read = read_dxf_underlay(DRAWING.as_bytes(), options()).unwrap();
    let names = read.layers.clone();
    let read = read.lines;
    let [wall, door, text] = [0x10, 0x11, 0x30].map(|handle| id_of(&read, handle));
    let mut document = DocumentStore::new();
    let (batch, id): (_, UnderlayId) = plan_underlay(
        &document.current(),
        "plan",
        &names,
        &[],
        sha256_bytes(&read.encode()),
        [0.0, 0.0],
        None,
    )
    .unwrap();
    document.apply_batch(&batch).unwrap();
    let drawn = |document: &DocumentStore| {
        let underlay = document.current().underlay(id).unwrap().clone();
        read.clone().edited(&underlay.edits, &underlay.layers)
    };
    let relayer = |document: &mut DocumentStore, ids: &[u32], layer: &str| {
        let batch = plan_underlay_layer(&document.current(), id, &drawn(document), ids, layer)?;
        document.apply_batch(&batch).unwrap();
        Ok::<_, UnderlayObjectError>(())
    };
    let on = |layer: &str| (vec![layer.to_owned()], layer.to_owned());
    assert_eq!(layers_of(&read, &names, wall), on("walls"));
    let steps = document.visible_undo_steps();

    assert_eq!(
        relayer(&mut document, &[wall], "roof").unwrap_err(),
        UnderlayObjectError::UnknownLayer("roof".into())
    );
    relayer(&mut document, &[wall, text], "doors").unwrap();
    assert_eq!(document.visible_undo_steps(), steps + 1);
    let now = drawn(&document);
    assert_eq!(layers_of(&now, &names, wall), on("doors"));
    assert_eq!(layers_of(&now, &names, text), on("doors"));
    assert_eq!(layers_of(&now, &names, door), on("doors"));
    // The walls layer holds nothing now; the line is still where it was.
    let walls = names.iter().position(|name| name == "walls").unwrap();
    assert!(now.layers()[walls].points_mm().is_empty());
    assert!(now.layers()[walls].texts().is_empty());
    assert_eq!(now.bounds_mm(), read.bounds_mm());

    // A copy lies on the layer too; a line drawn in Kečup moves as well.
    let copy_id = u32::try_from(now.objects().objects.len()).unwrap();
    let map = [[1.0, 0.0, 0.0], [0.0, 1.0, 300.0]];
    let batch = plan_underlay_object_transform(
        &document.current(),
        id,
        &now,
        &[wall],
        &map,
        ObjectTransform::Copy { read: &read },
    )
    .unwrap();
    document.apply_batch(&batch).unwrap();
    assert_eq!(layers_of(&drawn(&document), &names, copy_id), on("doors"));
    let shape = DrawnShape::Polyline {
        points_mm: vec![[0.0, 200.0], [100.0, 200.0]],
        closed: false,
    };
    let batch = plan_underlay_drawing(&document.current(), id, "walls", vec![shape]).unwrap();
    document.apply_batch(&batch).unwrap();
    let added = copy_id + 1;
    relayer(&mut document, &[added], "doors").unwrap();
    assert_eq!(layers_of(&drawn(&document), &names, added), on("doors"));

    // Saved and opened, the layers are there.
    let mut container = persistence::ContainerData::default();
    container.insert_blob(read.encode()).unwrap();
    let file = persistence::save_container(&document.current(), &container).unwrap();
    let opened = persistence::load(&file).unwrap();
    let layered = |snapshot: &ketchup_model::document::Snapshot| {
        snapshot.underlay(id).unwrap().edits.layered_objects.clone()
    };
    assert_eq!(layered(&opened.snapshot()), layered(&document.current()));

    // Written back, each is its group 8; read again, on doors.
    let underlay = document.current().underlay(id).unwrap().clone();
    let written = write_edited_dxf(DRAWING.as_bytes(), options(), &read, &underlay.edits)
        .unwrap()
        .dxf;
    let text_out = trimmed(&written);
    assert!(
        text_out.contains("0\nLINE\n5\n10\n100\nAcDbEntity\n8\ndoors\n"),
        "{text_out}"
    );
    assert!(
        text_out.contains("0\nTEXT\n5\n30\n100\nAcDbEntity\n8\ndoors\n"),
        "{text_out}"
    );
    assert!(!text_out.contains("8\nwalls\n"), "{text_out}");
    let again = read_dxf_underlay(&written, options()).unwrap();
    let last = u32::try_from(again.lines.objects().objects.len() - 1).unwrap();
    assert_eq!(layers_of(&again.lines, &again.layers, last), on("doors"));

    // Discarded, the line is on walls again; undone, on doors.
    let batch =
        plan_underlay_edit_discard(&document.current(), id, &drawn(&document), &[wall]).unwrap();
    document.apply_batch(&batch).unwrap();
    assert_eq!(layers_of(&drawn(&document), &names, wall), on("walls"));
    document.undo().unwrap();
    assert_eq!(layers_of(&drawn(&document), &names, wall), on("doors"));
}
