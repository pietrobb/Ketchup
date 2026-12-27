//! Peťo 2026-12-08, bod 8: lines of an underlay's drawing, read or drawn in Kečup, given a
//! color, one Undo step; drawn in it, kept in the document and in its copies, and written
//! back as the entity's groups 62 and 420.
use std::collections::BTreeMap;

use ketchup_model::document::DocumentStore;
use ketchup_model::graph::sha256_bytes;
use ketchup_model::import::{DxfImportOptions, read_dxf_underlay, write_edited_dxf};
use ketchup_model::persistence;
use ketchup_model::underlay::colors::{ObjectColor, nearest_index, plan_underlay_color};
use ketchup_model::underlay::drawn::DrawnShape;
use ketchup_model::underlay::edits::{
    ObjectTransform, UnderlayObjectError, plan_underlay_drawing, plan_underlay_edit_discard,
    plan_underlay_object_transform,
};
use ketchup_model::underlay::{UnderlayId, UnderlayLines, plan_underlay};

/// A line, a line of its own color (index 1, red) and a text of a drawing of version
/// `version`, written with subclass markers from DXF 13 on.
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
         0\nLINE\n5\n11\n{entity}8\nwalls\n62\n1\n{line}10\n0\n20\n50\n11\n100\n21\n50\n\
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

/// The color each polyline of object `id` is drawn in.
fn colors_of(lines: &UnderlayLines, id: u32) -> Vec<Option<[u8; 3]>> {
    let object = &lines.objects().objects[usize::try_from(id).unwrap()];
    let mut colors = Vec::new();
    for part in &object.parts {
        let layer = &lines.layers()[usize::try_from(part.layer).unwrap()];
        let mut start = 0;
        for (end, style) in layer.polyline_ends().iter().zip(layer.polyline_styles()) {
            if start >= usize::try_from(part.points.start).unwrap()
                && *end <= usize::try_from(part.points.end).unwrap()
            {
                colors.push(lines.style(*style).color);
            }
            start = *end;
        }
    }
    colors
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

fn trimmed(written: &[u8]) -> String {
    String::from_utf8(written.to_vec())
        .unwrap()
        .lines()
        .map(|line| format!("{}\n", line.trim()))
        .collect()
}

const RED: Option<[u8; 3]> = Some([255, 0, 0]);
const ORANGE: [u8; 3] = [255, 128, 0];

#[test]
fn lines_of_a_drawing_are_given_a_color_one_undo_step() {
    let read = read_dxf_underlay(drawing("AC1018").as_bytes(), DxfImportOptions::new(None))
        .unwrap()
        .lines;
    let [wall, own, text] = [0x10, 0x11, 0x30].map(|handle| id_of(&read, handle));
    // Read as the drawing gives them: the foreground, and its own red.
    assert_eq!(colors_of(&read, wall), vec![None]);
    assert_eq!(colors_of(&read, own), vec![RED]);
    let (mut document, id) = document_of(&read);
    let drawn = |document: &DocumentStore| {
        let underlay = document.current().underlay(id).unwrap().clone();
        read.clone().edited(&underlay.edits, &underlay.layers)
    };
    let color = |document: &mut DocumentStore, ids: &[u32], color: ObjectColor| {
        let batch = plan_underlay_color(&document.current(), id, &drawn(document), ids, color)?;
        document.apply_batch(&batch).unwrap();
        Ok::<_, UnderlayObjectError>(())
    };
    let colored = |document: &DocumentStore| {
        (document.current().underlay(id).unwrap().edits)
            .colored_objects
            .clone()
    };
    let steps = document.visible_undo_steps();

    assert_eq!(
        color(&mut document, &[text], ObjectColor::Index(3)).unwrap_err(),
        UnderlayObjectError::NoLineToColor
    );
    assert_eq!(
        color(&mut document, &[wall], ObjectColor::Index(0)).unwrap_err(),
        UnderlayObjectError::InvalidColor
    );
    color(&mut document, &[wall, text], ObjectColor::Index(3)).unwrap();
    assert_eq!(
        colored(&document),
        BTreeMap::from([(wall, ObjectColor::Index(3))])
    );
    assert_eq!(document.visible_undo_steps(), steps + 1);
    assert_eq!(colors_of(&drawn(&document), wall), vec![Some([0, 255, 0])]);
    // A true color is drawn as given; ByLayer keeps the color it was read with; 7 is the
    // foreground.
    color(&mut document, &[own], ObjectColor::True(ORANGE)).unwrap();
    assert_eq!(colors_of(&drawn(&document), own), vec![Some(ORANGE)]);
    color(&mut document, &[own], ObjectColor::ByLayer).unwrap();
    assert_eq!(colors_of(&drawn(&document), own), vec![RED]);
    color(&mut document, &[own], ObjectColor::Index(7)).unwrap();
    assert_eq!(colors_of(&drawn(&document), own), vec![None]);

    // A copy keeps the color; a line drawn in Kečup takes one too.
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
        colored(&document).get(&copy_id),
        Some(&ObjectColor::Index(3))
    );
    assert_eq!(
        colors_of(&drawn(&document), copy_id),
        vec![Some([0, 255, 0])]
    );
    let shape = DrawnShape::Polyline {
        points_mm: vec![[0.0, 200.0], [100.0, 200.0]],
        closed: false,
    };
    let batch = plan_underlay_drawing(&document.current(), id, "walls", vec![shape]).unwrap();
    document.apply_batch(&batch).unwrap();
    let added = copy_id + 1;
    color(&mut document, &[added], ObjectColor::Index(5)).unwrap();
    assert_eq!(colors_of(&drawn(&document), added), vec![Some([0, 0, 255])]);

    // Saved and opened, the colors are there.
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
            .colored_objects,
        colored(&document)
    );

    // Discarded, the line is drawn as read again; undone, it has its color back.
    let batch =
        plan_underlay_edit_discard(&document.current(), id, &drawn(&document), &[wall]).unwrap();
    document.apply_batch(&batch).unwrap();
    assert_eq!(colored(&document).get(&wall), None);
    assert_eq!(colors_of(&drawn(&document), wall), vec![None]);
    document.undo().unwrap();
    assert_eq!(colors_of(&drawn(&document), wall), vec![Some([0, 255, 0])]);
}

/// The nearest index of a true color: its own where the palette has it, 7 for black and
/// white.
#[test]
fn a_true_color_has_the_nearest_index() {
    assert_eq!(nearest_index([255, 0, 0]), 1);
    assert_eq!(nearest_index([0, 0, 250]), 5);
    assert_eq!(nearest_index([0, 0, 0]), 7);
    assert_eq!(nearest_index([255, 255, 255]), 7);
    assert_eq!(ObjectColor::True([255, 0, 0]).index(), 1);
    assert_eq!(ObjectColor::ByLayer.index(), 256);
}

/// Written back, a color is the entity's 62, and a true color its 420 too, from DXF 2004
/// on; ByLayer is 62 `256` and drops a 420 the entity had. Read again, each line is drawn
/// as it was in Kečup.
#[test]
fn a_color_is_written_back_as_groups_62_and_420() {
    for version in ["AC1018", "AC1015", "AC1009"] {
        let source = drawing(version);
        let source = source.replace(
            "62\n1\n",
            if version == "AC1018" {
                "62\n1\n420\n16711680\n"
            } else {
                "62\n1\n"
            },
        );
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
        for (ids, color) in [
            (vec![wall], ObjectColor::True(ORANGE)),
            (vec![own], ObjectColor::ByLayer),
            (vec![added], ObjectColor::Index(5)),
        ] {
            let underlay = document.current().underlay(id).unwrap().clone();
            let lines = read.clone().edited(&underlay.edits, &underlay.layers);
            let batch = plan_underlay_color(&document.current(), id, &lines, &ids, color).unwrap();
            document.apply_batch(&batch).unwrap();
        }
        let underlay = document.current().underlay(id).unwrap().clone();
        let drawn = read.clone().edited(&underlay.edits, &underlay.layers);
        let written = write_edited_dxf(source.as_bytes(), options(), &read, &underlay.edits)
            .unwrap_or_else(|error| panic!("{version}: {error}"))
            .dxf;
        let text = trimmed(&written);
        let orange_index = nearest_index(ORANGE);
        if version == "AC1018" {
            assert!(
                text.contains(&format!(
                    "0\nLINE\n5\n10\n100\nAcDbEntity\n8\nwalls\n62\n{orange_index}\n420\n16744448\n100\nAcDbLine\n"
                )),
                "{text}"
            );
        } else {
            assert!(
                text.contains(&format!(
                    "5\n10\n{}8\nwalls\n62\n{orange_index}\n",
                    if version >= "AC1012" {
                        "100\nAcDbEntity\n"
                    } else {
                        ""
                    }
                )),
                "{version}: {text}"
            );
            assert!(!text.contains("420\n"), "{version}: {text}");
        }
        assert!(text.contains("8\nwalls\n62\n256\n"), "{version}: {text}");
        assert!(!text.contains("420\n16711680\n"), "{version}: {text}");
        assert!(text.contains("62\n5\n"), "{version}: {text}");

        let again = read_dxf_underlay(&written, options()).unwrap().lines;
        let last = u32::try_from(again.objects().objects.len() - 1).unwrap();
        assert_eq!(colors_of(&again, last), colors_of(&drawn, added));
        if version == "AC1018" {
            assert_eq!(
                colors_of(&again, id_of(&again, 0x10)),
                colors_of(&drawn, wall)
            );
        }
    }
}
