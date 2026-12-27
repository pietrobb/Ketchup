//! Peťo 2026-12-08, bod 7b: lines of an underlay's drawing, read or drawn in Kečup, given a
//! linetype (continuous, dashed, dash-dot, divide, one of an AutoCAD `.LIN` file) and a
//! linetype scale, one Undo step; drawn dashed as AutoCAD draws them (by the drawing's
//! `$LTSCALE` and unit), kept in the document and in its copies.
use std::collections::BTreeMap;

use ketchup_model::document::DocumentStore;
use ketchup_model::graph::sha256_bytes;
use ketchup_model::import::{DxfImportOptions, read_dxf_underlay};
use ketchup_model::persistence;
use ketchup_model::underlay::drawn::DrawnShape;
use ketchup_model::underlay::edits::{
    ObjectTransform, UnderlayObjectError, plan_underlay_drawing, plan_underlay_edit_discard,
    plan_underlay_object_transform,
};
use ketchup_model::underlay::linetypes::{
    BY_LAYER, CONTINUOUS, GivenLinetype, LinError, Linetype, ObjectLinetype, parse_lin,
    plan_underlay_linetype, standard_linetypes,
};
use ketchup_model::underlay::{UnderlayId, UnderlayLines, plan_underlay};

/// A drawing in millimetres at `$LTSCALE` 10: a line, a line of linetype HIDDEN (5, -2.5)
/// and a text.
const DRAWING: &str = "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$HANDSEED\n5\n100\n\
     9\n$INSUNITS\n70\n4\n9\n$LTSCALE\n40\n10\n0\nENDSEC\n\
     0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLTYPE\n70\n1\n\
     0\nLTYPE\n2\nHIDDEN\n70\n0\n3\nHidden\n72\n65\n73\n2\n40\n7.5\n49\n5\n74\n0\n49\n-2.5\n74\n0\n\
     0\nENDTAB\n0\nENDSEC\n\
     0\nSECTION\n2\nENTITIES\n\
     0\nLINE\n5\n10\n100\nAcDbEntity\n8\nwalls\n100\nAcDbLine\n10\n0\n20\n0\n11\n1000\n21\n0\n\
     0\nLINE\n5\n11\n100\nAcDbEntity\n8\nwalls\n6\nHIDDEN\n100\nAcDbLine\n10\n0\n20\n500\n11\n1000\n21\n500\n\
     0\nTEXT\n5\n30\n100\nAcDbEntity\n8\nwalls\n100\nAcDbText\n10\n0\n20\n800\n40\n10\n1\nWC\n\
     0\nENDSEC\n0\nEOF\n";

fn id_of(lines: &UnderlayLines, handle: u64) -> u32 {
    let index = (lines.objects().objects.iter())
        .position(|object| object.parent.is_none() && object.handle == handle)
        .unwrap();
    u32::try_from(index).unwrap()
}

/// The dash pattern, in millimetres, of each polyline of object `id`.
fn patterns_of(lines: &UnderlayLines, id: u32) -> Vec<Vec<f64>> {
    let object = &lines.objects().objects[usize::try_from(id).unwrap()];
    let mut patterns = Vec::new();
    for part in &object.parts {
        let layer = &lines.layers()[usize::try_from(part.layer).unwrap()];
        let mut start = 0;
        for (end, style) in layer.polyline_ends().iter().zip(layer.polyline_styles()) {
            if start >= usize::try_from(part.points.start).unwrap()
                && *end <= usize::try_from(part.points.end).unwrap()
            {
                patterns.push(lines.style(*style).pattern_mm.clone());
            }
            start = *end;
        }
    }
    patterns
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

fn standard(name: &str) -> Linetype {
    standard_linetypes()
        .into_iter()
        .find(|(known, _)| *known == name)
        .unwrap()
        .1
}

fn given(name: &str, scale: Option<f64>) -> GivenLinetype {
    GivenLinetype {
        name: Some(name.to_owned()),
        definition: standard_linetypes()
            .into_iter()
            .find(|(known, _)| *known == name.to_ascii_uppercase())
            .map(|(_, linetype)| linetype),
        scale,
    }
}

#[test]
fn the_drawing_keeps_how_long_a_pattern_unit_draws() {
    let read = read_dxf_underlay(DRAWING.as_bytes(), DxfImportOptions::new(None))
        .unwrap()
        .lines;
    assert_eq!(read.pattern_unit_mm(), 10.0);
    // As the drawing draws its own: HIDDEN at $LTSCALE 10.
    let hidden = id_of(&read, 0x11);
    assert_eq!(patterns_of(&read, hidden), vec![vec![50.0, -25.0]]);
    // The named HIDDEN definition and the LINE's own type require version 14 at either scale.
    let plain = DRAWING.replace("$LTSCALE\n40\n10\n", "$LTSCALE\n40\n1\n");
    let plain = read_dxf_underlay(plain.as_bytes(), DxfImportOptions::new(None))
        .unwrap()
        .lines;
    for (lines, unit, pattern) in [(read, 10.0, [50.0, -25.0]), (plain, 1.0, [5.0, -2.5])] {
        assert_eq!(lines.pattern_unit_mm(), unit);
        let blob = lines.encode();
        assert_eq!(&blob[..8], b"KUNDRLYE");
        let (document, id) = document_of(&lines);
        let mut container = persistence::ContainerData::default();
        container.insert_blob(blob).unwrap();
        let file = persistence::save_container(&document.current(), &container).unwrap();
        let opened = persistence::load(&file).unwrap();
        assert!(opened.is_editable());
        let key = opened.snapshot().underlay(id).unwrap().lines_blob();
        let saved = &opened.container_data().blobs()[&key];
        let decoded = UnderlayLines::decode(saved, 1).unwrap();
        assert_eq!(decoded, lines);
        assert_eq!(decoded.pattern_unit_mm(), unit);
        let hidden = id_of(&decoded, 0x11);
        assert_eq!(patterns_of(&decoded, hidden), vec![pattern.to_vec()]);
        let style = decoded.read_linetype(hidden).unwrap();
        assert_eq!(style.name.as_deref(), Some("HIDDEN"));
        assert_eq!(style.scale, 1.0);
        let definition = decoded.read_linetype_definition("HIDDEN").unwrap();
        assert_eq!(definition.pattern, [5.0, -2.5]);
    }
}

#[test]
fn a_pattern_unit_alone_still_uses_the_older_blob_formats() {
    let mut drawing = DRAWING.replace("6\nHIDDEN\n", "");
    let table = drawing.find("0\nSECTION\n2\nTABLES\n").unwrap();
    let entities = drawing.find("0\nSECTION\n2\nENTITIES\n").unwrap();
    drawing.replace_range(table..entities, "");
    let mut lines = read_dxf_underlay(drawing.as_bytes(), DxfImportOptions::new(None))
        .unwrap()
        .lines;
    assert_eq!(lines.pattern_unit_mm(), 10.0);
    for (unit, header) in [(10.0, b"KUNDRLYA"), (1.0, b"KUNDRLY6")] {
        lines.set_pattern_unit_mm(unit);
        let blob = lines.encode();
        assert_eq!(&blob[..8], header);
        let decoded = UnderlayLines::decode(&blob, 1).unwrap();
        assert_eq!(decoded.pattern_unit_mm(), unit);
        assert_eq!(decoded, lines);
    }
}

#[test]
fn lines_of_a_drawing_are_given_a_linetype_one_undo_step() {
    let read = read_dxf_underlay(DRAWING.as_bytes(), DxfImportOptions::new(None))
        .unwrap()
        .lines;
    let [wall, hidden, text] = [0x10, 0x11, 0x30].map(|handle| id_of(&read, handle));
    assert_eq!(patterns_of(&read, wall), vec![Vec::<f64>::new()]);
    let (mut document, id) = document_of(&read);
    let drawn = |document: &DocumentStore| {
        let underlay = document.current().underlay(id).unwrap().clone();
        read.clone().edited(&underlay.edits, &underlay.layers)
    };
    let give = |document: &mut DocumentStore, ids: &[u32], given: GivenLinetype| {
        let batch = plan_underlay_linetype(&document.current(), id, &drawn(document), ids, &given)?;
        document.apply_batch(&batch).unwrap();
        Ok::<_, UnderlayObjectError>(())
    };
    let edits = |document: &DocumentStore| document.current().underlay(id).unwrap().edits.clone();
    let steps = document.visible_undo_steps();
    let key = document.current().underlay(id).unwrap().lines_key();

    // A text takes none; a name a drawing cannot hold, or one without its definition, is
    // refused; so is a scale of 0.
    assert_eq!(
        give(&mut document, &[text], given("DASHED", None)).unwrap_err(),
        UnderlayObjectError::NoLineForLinetype
    );
    assert_eq!(
        give(&mut document, &[wall], given("MINE", None)).unwrap_err(),
        UnderlayObjectError::InvalidLinetype("MINE".into())
    );
    assert_eq!(
        give(&mut document, &[wall], given("A;B", None)).unwrap_err(),
        UnderlayObjectError::InvalidLinetype("A;B".into())
    );
    assert_eq!(
        give(&mut document, &[wall], given("DASHED", Some(0.0))).unwrap_err(),
        UnderlayObjectError::InvalidLinetypeScale
    );
    assert_eq!(document.visible_undo_steps(), steps);

    // Dashed, in any case: 12.7 and 6.35 pattern units, 10 mm each at $LTSCALE 10.
    give(&mut document, &[wall, text], given("dashed", None)).unwrap();
    assert_eq!(document.visible_undo_steps(), steps + 1);
    assert_ne!(document.current().underlay(id).unwrap().lines_key(), key);
    assert_eq!(
        edits(&document).linetyped_objects,
        BTreeMap::from([(
            wall,
            ObjectLinetype {
                name: Some("DASHED".into()),
                scale: 1.0
            }
        )])
    );
    assert_eq!(
        edits(&document).linetypes,
        BTreeMap::from([("DASHED".to_owned(), standard("DASHED"))])
    );
    assert_eq!(
        patterns_of(&drawn(&document), wall),
        vec![vec![127.0, -63.5]]
    );
    // Its scale alone: half as long; the name stays.
    give(
        &mut document,
        &[wall],
        GivenLinetype {
            name: None,
            definition: None,
            scale: Some(0.5),
        },
    )
    .unwrap();
    assert_eq!(
        patterns_of(&drawn(&document), wall),
        vec![vec![63.5, -31.75]]
    );
    // Dash-dot and divide keep their dots.
    give(&mut document, &[wall], given("DASHDOT", Some(1.0))).unwrap();
    assert_eq!(
        patterns_of(&drawn(&document), wall),
        vec![vec![127.0, -63.5, 0.0, -63.5]]
    );

    // The scale of a line read with its own linetype scales that; continuous takes it off;
    // ByLayer keeps on screen what it was read with.
    let scaled = GivenLinetype {
        name: None,
        definition: None,
        scale: Some(2.0),
    };
    give(&mut document, &[hidden], scaled).unwrap();
    assert_eq!(
        patterns_of(&drawn(&document), hidden),
        vec![vec![100.0, -50.0]]
    );
    give(&mut document, &[hidden], given(CONTINUOUS, None)).unwrap();
    assert_eq!(
        patterns_of(&drawn(&document), hidden),
        vec![Vec::<f64>::new()]
    );
    give(&mut document, &[hidden], given(BY_LAYER, Some(1.0))).unwrap();
    assert_eq!(
        patterns_of(&drawn(&document), hidden),
        vec![vec![50.0, -25.0]]
    );

    // A copy keeps the linetype; a line drawn in Kečup takes one too, here one of a .LIN
    // file.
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
    assert_eq!(
        edits(&document).linetyped_objects.get(&copy_id),
        edits(&document).linetyped_objects.get(&wall)
    );
    assert_eq!(
        patterns_of(&drawn(&document), copy_id),
        vec![vec![127.0, -63.5, 0.0, -63.5]]
    );
    let shape = DrawnShape::Polyline {
        points_mm: vec![[0.0, 200.0], [100.0, 200.0]],
        closed: false,
    };
    let batch = plan_underlay_drawing(&document.current(), id, "walls", vec![shape]).unwrap();
    document.apply_batch(&batch).unwrap();
    let added = copy_id + 1;
    let file = parse_lin("*FENCE,Fence ---x---\nA,2,-1\n").unwrap();
    let (name, definition) = file.linetypes[0].clone();
    give(
        &mut document,
        &[added],
        GivenLinetype {
            name: Some(name),
            definition: Some(definition),
            scale: None,
        },
    )
    .unwrap();
    assert_eq!(
        patterns_of(&drawn(&document), added),
        vec![vec![20.0, -10.0]]
    );

    // Saved and opened, the linetypes are there.
    let mut container = persistence::ContainerData::default();
    container.insert_blob(read.encode()).unwrap();
    let file = persistence::save_container(&document.current(), &container).unwrap();
    let opened = persistence::load(&file).unwrap();
    let reopened = opened.snapshot().underlay(id).unwrap().edits.clone();
    assert_eq!(reopened, edits(&document));
    assert!(reopened.is_valid());

    // Discarded, the line is drawn as read again; undone, it has its linetype back.
    let batch =
        plan_underlay_edit_discard(&document.current(), id, &drawn(&document), &[wall]).unwrap();
    document.apply_batch(&batch).unwrap();
    assert_eq!(edits(&document).linetyped_objects.get(&wall), None);
    assert_eq!(
        patterns_of(&drawn(&document), wall),
        vec![Vec::<f64>::new()]
    );
    document.undo().unwrap();
    assert_eq!(
        patterns_of(&drawn(&document), wall),
        vec![vec![127.0, -63.5, 0.0, -63.5]]
    );
}

/// Each pair's code and value of `written` without the spaces they are padded with.
fn trimmed(written: &[u8]) -> String {
    String::from_utf8(written.to_vec())
        .unwrap()
        .lines()
        .map(|line| format!("{}\n", line.trim()))
        .collect()
}

/// The edits of `source` read with `given` given, in order, to the objects named.
fn edits_given(
    source: &str,
    given: Vec<(Vec<u64>, GivenLinetype)>,
    drawn: bool,
) -> (UnderlayLines, ketchup_model::underlay::Underlay) {
    let read = read_dxf_underlay(source.as_bytes(), DxfImportOptions::new(None))
        .unwrap()
        .lines;
    let (mut document, id) = document_of(&read);
    if drawn {
        let shape = DrawnShape::Polyline {
            points_mm: vec![[0.0, 200.0], [1000.0, 200.0]],
            closed: false,
        };
        let batch = plan_underlay_drawing(&document.current(), id, "walls", vec![shape]).unwrap();
        document.apply_batch(&batch).unwrap();
    }
    let added = u32::try_from(read.objects().objects.len()).unwrap();
    for (handles, given) in given {
        let underlay = document.current().underlay(id).unwrap().clone();
        let lines = read.clone().edited(&underlay.edits, &underlay.layers);
        let ids = handles
            .iter()
            .map(|handle| {
                if *handle == 0 {
                    added
                } else {
                    id_of(&read, *handle)
                }
            })
            .collect::<Vec<_>>();
        let batch = plan_underlay_linetype(&document.current(), id, &lines, &ids, &given).unwrap();
        document.apply_batch(&batch).unwrap();
    }
    let underlay = document.current().underlay(id).unwrap().clone();
    (read, underlay)
}

/// Written back, a linetype is the entity's 6 and its scale its 48, set so AutoCAD draws
/// the line as Kečup does; a linetype the drawing lacks is added to its LTYPE table, and
/// one it defines with other lengths is scaled to Kečup's. Read again, each line is drawn
/// as it was in Kečup.
#[test]
fn a_linetype_is_written_back_as_groups_6_and_48() {
    let hidden = GivenLinetype {
        name: Some("HIDDEN".into()),
        definition: Some(Linetype {
            description: "Hidden".into(),
            pattern: vec![10.0, -5.0],
        }),
        scale: None,
    };
    let scale_only = GivenLinetype {
        name: None,
        definition: None,
        scale: Some(3.0),
    };
    let (read, underlay) = edits_given(
        DRAWING,
        vec![
            (vec![0x10], given("DASHED", Some(2.0))),
            (vec![0x11], scale_only),
            (vec![0], hidden),
        ],
        true,
    );
    let edits = underlay.edits.clone();
    let drawn = read.clone().edited(&edits, &underlay.layers);
    let written = ketchup_model::import::write_edited_dxf(
        DRAWING.as_bytes(),
        DxfImportOptions::new(None),
        &read,
        &edits,
    )
    .unwrap_or_else(|error| panic!("{error}"))
    .dxf;
    let text = trimmed(&written);
    assert!(
        text.contains(
            "0\nLINE\n5\n10\n100\nAcDbEntity\n8\nwalls\n6\nDASHED\n48\n2\n100\nAcDbLine\n"
        ),
        "{text}"
    );
    assert!(
        text.contains(
            "0\nLINE\n5\n11\n100\nAcDbEntity\n8\nwalls\n6\nHIDDEN\n48\n3\n100\nAcDbLine\n"
        ),
        "{text}"
    );
    // HIDDEN is twice as long in Kečup as the drawing defines it: scale 2.
    assert!(text.contains("6\nHIDDEN\n48\n2\n"), "{text}");
    assert!(
        text.contains(
            "100\nAcDbLinetypeTableRecord\n2\nDASHED\n70\n0\n3\nDashed __ __ __ __ __ __ __ __ __ __ __ __ __ _\n72\n65\n73\n2\n"
        ),
        "{text}"
    );
    assert!(
        text.contains("49\n12.7\n74\n0\n49\n-6.35\n74\n0\n0\nENDTAB\n"),
        "{text}"
    );
    assert_eq!(text.matches("2\nHIDDEN\n70").count(), 1, "{text}");

    let again = read_dxf_underlay(&written, DxfImportOptions::new(None))
        .unwrap()
        .lines;
    let last = u32::try_from(again.objects().objects.len() - 1).unwrap();
    let added = u32::try_from(read.objects().objects.len()).unwrap();
    for (now, then) in [
        (id_of(&again, 0x10), id_of(&read, 0x10)),
        (id_of(&again, 0x11), id_of(&read, 0x11)),
        (last, added),
    ] {
        assert_eq!(patterns_of(&again, now), patterns_of(&drawn, then));
    }
    assert_eq!(
        patterns_of(&again, id_of(&again, 0x10)),
        vec![vec![254.0, -127.0]]
    );
}

/// A drawing without a TABLES section gets one holding the LTYPE table; a DXF 12 drawing
/// takes a linetype, but no linetype scale, which it has no group for.
#[test]
fn a_linetype_is_written_into_a_drawing_without_its_table() {
    let plain = "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$HANDSEED\n5\n100\n\
                 9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
                 0\nSECTION\n2\nENTITIES\n\
                 0\nLINE\n5\n10\n100\nAcDbEntity\n8\nwalls\n100\nAcDbLine\n10\n0\n20\n0\n11\n1000\n21\n0\n\
                 0\nENDSEC\n0\nEOF\n";
    let (read, underlay) = edits_given(plain, vec![(vec![0x10], given("DASHDOT", None))], false);
    let edits = underlay.edits;
    let written = ketchup_model::import::write_edited_dxf(
        plain.as_bytes(),
        DxfImportOptions::new(None),
        &read,
        &edits,
    )
    .unwrap_or_else(|error| panic!("{error}"))
    .dxf;
    let text = trimmed(&written);
    let table = "0\nENDSEC\n0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLTYPE\n5\n";
    let at = text.find(table).unwrap_or_else(|| panic!("{text}")) + table.len();
    let handle = text[at..].lines().next().unwrap();
    // The record is the table's.
    assert!(
        text.contains(&format!(
            "0\nLTYPE\n5\n{:X}\n330\n{handle}\n",
            u64::from_str_radix(handle, 16).unwrap() + 1
        )),
        "{text}"
    );
    assert!(
        text.contains("0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n"),
        "{text}"
    );
    let again = read_dxf_underlay(&written, DxfImportOptions::new(None))
        .unwrap()
        .lines;
    assert_eq!(
        patterns_of(&again, id_of(&again, 0x10)),
        vec![vec![12.7, -6.35, 0.0, -6.35]]
    );

    let r12 = "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1009\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
               0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLTYPE\n70\n1\n\
               0\nLTYPE\n2\nCONTINUOUS\n70\n0\n3\nSolid line\n72\n65\n73\n0\n40\n0\n\
               0\nENDTAB\n0\nENDSEC\n\
               0\nSECTION\n2\nENTITIES\n\
               0\nLINE\n5\n10\n8\nwalls\n10\n0\n20\n0\n11\n1000\n21\n0\n\
               0\nENDSEC\n0\nEOF\n";
    let (read, underlay) = edits_given(r12, vec![(vec![0x10], given("DASHED", None))], false);
    let edits = underlay.edits;
    let written = ketchup_model::import::write_edited_dxf(
        r12.as_bytes(),
        DxfImportOptions::new(None),
        &read,
        &edits,
    )
    .unwrap_or_else(|error| panic!("{error}"))
    .dxf;
    let text = trimmed(&written);
    assert!(
        text.contains("0\nLINE\n5\n10\n8\nwalls\n6\nDASHED\n10\n"),
        "{text}"
    );
    // Without subclass markers or owner, as DXF 12 writes a record.
    let record = (text.find("\n2\nDASHED\n70\n0\n3\nDashed")).unwrap_or_else(|| panic!("{text}"));
    let before = text[..record].lines().rev().take(3).collect::<Vec<_>>();
    assert_eq!(before[1..], ["5", "LTYPE"], "{text}");
    assert!(text.contains("49\n12.7\n49\n-6.35\n0\nENDTAB\n"), "{text}");
    let (read, underlay) = edits_given(r12, vec![(vec![0x10], given("DASHED", Some(2.0)))], false);
    let edits = underlay.edits;
    let line = id_of(&read, 0x10);
    assert!(matches!(
        ketchup_model::import::write_edited_dxf(r12.as_bytes(), DxfImportOptions::new(None), &read, &edits),
        Err(ketchup_model::import::EditedDxfError::Refused(
            ketchup_model::import::DxfEditRefusal::LinetypeScaleInDxf12 { object }
        )) if object == line
    ));
}

/// A `.LIN` file as AutoCAD writes one: comments, the `A` alignment, a name defined twice
/// (the first is kept), and linetypes with shapes or texts, which are named, not read.
#[test]
fn an_autocad_lin_file_is_read() {
    let text = "\u{feff};;  AutoCAD linetypes\n;;\n\
                *BORDER,Border __ __ . __ __ . __ __ . __ __ . __ __ .\n\
                A,12.7,-6.35,12.7,-6.35,0,-6.35\n\
                \n\
                *GAS_LINE,Gas line ----GAS----GAS----GAS----\n\
                A,12.7,-5.08,[\"GAS\",STANDARD,S=2.54,U=0.0,X=-2.54,Y=-1.27],-6.35\n\
                *dots ,Dot . . . . . .\n\
                0,-3.175\n\
                *BORDER,Another\n\
                A,1,-1\n";
    let file = parse_lin(text).unwrap();
    assert_eq!(
        file.linetypes,
        vec![
            (
                "BORDER".to_owned(),
                Linetype {
                    description: "Border __ __ . __ __ . __ __ . __ __ . __ __ .".into(),
                    pattern: vec![12.7, -6.35, 12.7, -6.35, 0.0, -6.35],
                }
            ),
            (
                "DOTS".to_owned(),
                Linetype {
                    description: "Dot . . . . . .".into(),
                    pattern: vec![0.0, -3.175],
                }
            ),
        ]
    );
    assert_eq!(file.complex, vec!["GAS_LINE".to_owned()]);

    assert_eq!(parse_lin(";; nothing\n"), Err(LinError::NoLinetype));
    assert!(matches!(
        parse_lin("*A,a\nA,1,x\n"),
        Err(LinError::NotANumber { line: 2, .. })
    ));
    assert_eq!(parse_lin("A,1,-1\n"), Err(LinError::Malformed { line: 1 }));
    assert_eq!(
        parse_lin("*A,a\n*B,b\nA,1\n"),
        Err(LinError::Malformed { line: 1 })
    );
    assert_eq!(parse_lin("*A,a\n"), Err(LinError::Malformed { line: 1 }));
    assert_eq!(
        parse_lin("*ZERO,z\nA,0,0\n"),
        Err(LinError::InvalidPattern {
            name: "ZERO".into()
        })
    );
    assert_eq!(
        parse_lin(&format!("*LONG,l\nA{}\n", ",1".repeat(13))),
        Err(LinError::InvalidPattern {
            name: "LONG".into()
        })
    );
}
