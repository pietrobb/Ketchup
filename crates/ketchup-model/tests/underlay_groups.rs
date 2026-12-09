//! Peťo 2026-12-08, bod 15: objects of an underlay's drawing, read or drawn in Kečup, made
//! one group and ungrouped again, one Undo step each; kept in the document, and written
//! back as a GROUP of the drawing.
use std::collections::BTreeSet;

use ketchup_model::document::DocumentStore;
use ketchup_model::graph::sha256_bytes;
use ketchup_model::import::{DxfImportOptions, read_dxf_underlay, write_edited_dxf};
use ketchup_model::persistence;
use ketchup_model::underlay::drawn::DrawnShape;
use ketchup_model::underlay::edits::{UnderlayObjectError, plan_underlay_drawing};
use ketchup_model::underlay::groups::{
    ReadGroup, plan_underlay_grouping, plan_underlay_ungrouping,
};
use ketchup_model::underlay::{UnderlayId, UnderlayLines, plan_underlay};

/// Two lines and a text of a DXF 2000 drawing whose root dictionary holds `root_entries`,
/// with `objects` after it.
fn drawing(root_entries: &str, objects: &str) -> String {
    format!(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$HANDSEED\n5\n100\n\
         9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
         0\nSECTION\n2\nENTITIES\n\
         0\nLINE\n5\n10\n100\nAcDbEntity\n8\nwalls\n100\nAcDbLine\n10\n0\n20\n0\n11\n100\n21\n0\n\
         0\nLINE\n5\n11\n100\nAcDbEntity\n8\nwalls\n100\nAcDbLine\n10\n0\n20\n50\n11\n100\n21\n50\n\
         0\nTEXT\n5\n30\n100\nAcDbEntity\n8\nwalls\n100\nAcDbText\n10\n0\n20\n80\n40\n10\n1\nWC\n\
         0\nENDSEC\n\
         0\nSECTION\n2\nOBJECTS\n\
         0\nDICTIONARY\n5\nC\n330\n0\n100\nAcDbDictionary\n281\n1\n{root_entries}{objects}\
         0\nENDSEC\n0\nEOF\n"
    )
}

fn id_of(lines: &UnderlayLines, handle: u64) -> u32 {
    let index = (lines.objects().objects.iter())
        .position(|object| object.parent.is_none() && object.handle == handle)
        .unwrap();
    u32::try_from(index).unwrap()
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

#[test]
fn objects_of_a_drawing_are_grouped_and_ungrouped_one_undo_step_each() {
    let source = drawing("", "");
    let read = read_dxf_underlay(source.as_bytes(), DxfImportOptions::new(None))
        .unwrap()
        .lines;
    let [wall, other, text] = [0x10, 0x11, 0x30].map(|handle| id_of(&read, handle));
    let (mut document, id) = document_of(&read);
    let drawn = |document: &DocumentStore| {
        let underlay = document.current().underlay(id).unwrap().clone();
        read.clone().edited(&underlay.edits, &underlay.layers)
    };
    let group = |document: &mut DocumentStore, ids: &[u32]| {
        let batch = plan_underlay_grouping(&document.current(), id, &drawn(document), ids)?;
        document.apply_batch(&batch).unwrap();
        Ok::<_, UnderlayObjectError>(())
    };
    let edits = |document: &DocumentStore| document.current().underlay(id).unwrap().edits.clone();
    let steps = document.visible_undo_steps();
    let key = document.current().underlay(id).unwrap().lines_key();

    group(&mut document, &[wall, text]).unwrap();
    assert_eq!(edits(&document).groups, vec![BTreeSet::from([wall, text])]);
    let named = &read.objects().groups;
    assert!(named.is_empty());
    assert_eq!(
        edits(&document).group_of(named, text),
        Some(BTreeSet::from([wall, text]))
    );
    assert_eq!(edits(&document).group_of(named, other), None);
    assert_eq!(
        group(&mut document, &[other]).unwrap_err(),
        UnderlayObjectError::TooFewToGroup
    );
    // A group changes no line: the lines drawn are those read.
    assert_eq!(document.current().underlay(id).unwrap().lines_key(), key);
    assert_eq!(drawn(&document), read);

    // A line drawn in Kečup and the other line make a second group; one of them grouped
    // with a member of the first makes all four one group.
    let snapshot = document.current();
    let shape = DrawnShape::Polyline {
        points_mm: vec![[0.0, 200.0], [100.0, 200.0]],
        closed: false,
    };
    let batch = plan_underlay_drawing(&snapshot, id, "walls", vec![shape]).unwrap();
    document.apply_batch(&batch).unwrap();
    let added = u32::try_from(read.objects().objects.len()).unwrap();
    group(&mut document, &[other, added]).unwrap();
    assert_eq!(edits(&document).groups.len(), 2);
    group(&mut document, &[wall, other]).unwrap();
    assert_eq!(
        edits(&document).groups,
        vec![BTreeSet::from([wall, other, text, added])]
    );
    assert_eq!(document.visible_undo_steps(), steps + 4);

    // Saved and opened, the group is there.
    let mut container = persistence::ContainerData::default();
    container.insert_blob(read.encode()).unwrap();
    let file = persistence::save_container(&document.current(), &container).unwrap();
    let opened = persistence::load(&file).unwrap();
    assert_eq!(
        opened.snapshot().underlay(id).unwrap().edits.groups,
        edits(&document).groups
    );

    // Ungrouped by any member.
    let batch =
        plan_underlay_ungrouping(&document.current(), id, &drawn(&document), &[added]).unwrap();
    document.apply_batch(&batch).unwrap();
    assert!(edits(&document).groups.is_empty());
    assert_eq!(
        plan_underlay_ungrouping(&document.current(), id, &drawn(&document), &[added]).unwrap_err(),
        UnderlayObjectError::NotGrouped
    );
    document.undo().unwrap();
    assert_eq!(edits(&document).groups.len(), 1);
}

/// The drawing's own `ACAD_GROUP` dictionary: group `E` of a line and the text, `F` of
/// nothing (as the 1527 of a drawing of Peťo's), `G` of the other line alone.
const NAMED_GROUPS: &str = "0\nDICTIONARY\n5\nD\n102\n{ACAD_REACTORS\n330\nC\n102\n}\n330\nC\n\
    100\nAcDbDictionary\n281\n1\n3\n*A1\n350\nE\n3\n*A2\n350\nF\n3\n*A3\n350\n20\n\
    0\nGROUP\n5\nE\n102\n{ACAD_REACTORS\n330\nD\n102\n}\n330\nD\n\
    100\nAcDbGroup\n300\n\n70\n1\n71\n1\n340\n10\n340\n30\n\
    0\nGROUP\n5\nF\n102\n{ACAD_REACTORS\n330\nD\n102\n}\n330\nD\n\
    100\nAcDbGroup\n300\n\n70\n1\n71\n1\n\
    0\nGROUP\n5\n20\n102\n{ACAD_REACTORS\n330\nD\n102\n}\n330\nD\n\
    100\nAcDbGroup\n300\n\n70\n1\n71\n1\n340\n11\n";

/// Each pair's code and value of `written` without the spaces they are padded with.
fn trimmed(written: &[u8]) -> String {
    String::from_utf8(written.to_vec())
        .unwrap()
        .lines()
        .map(|line| format!("{}\n", line.trim()))
        .collect()
}

/// A group the drawing names itself (an AutoCAD GROUP) is read with it, kept in its blob,
/// and picked as one; ended in Kečup, one Undo step, it is written back without members.
/// Empty groups and one of a single object are no group.
#[test]
fn a_group_the_drawing_names_is_read_and_ended_in_kecup() {
    let source = drawing("3\nACAD_GROUP\n350\nD\n", NAMED_GROUPS);
    let options = || DxfImportOptions::new(None);
    let read = read_dxf_underlay(source.as_bytes(), options())
        .unwrap()
        .lines;
    let [wall, other, text] = [0x10, 0x11, 0x30].map(|handle| id_of(&read, handle));
    let named = read.objects().groups.clone();
    assert_eq!(
        named,
        vec![ReadGroup {
            handle: 0xE,
            members: vec![wall, text],
        }]
    );
    // The blob keeps them, as version 9.
    let blob = read.encode();
    assert!(blob.starts_with(b"KUNDRLY9"));
    assert!(UnderlayLines::newer_than_0_5_draws(&blob));
    assert_eq!(UnderlayLines::decode(&blob, 1).unwrap(), read);

    let (mut document, id) = document_of(&read);
    let edits = |document: &DocumentStore| document.current().underlay(id).unwrap().edits.clone();
    let drawn = |document: &DocumentStore| {
        let underlay = document.current().underlay(id).unwrap().clone();
        read.clone().edited(&underlay.edits, &underlay.layers)
    };
    assert_eq!(
        edits(&document).group_of(&named, wall),
        Some(BTreeSet::from([wall, text]))
    );
    assert_eq!(edits(&document).group_of(&named, other), None);

    // Ended by a member: one Undo step; saved and opened, it stays ended.
    let steps = document.visible_undo_steps();
    let batch =
        plan_underlay_ungrouping(&document.current(), id, &drawn(&document), &[text]).unwrap();
    document.apply_batch(&batch).unwrap();
    assert_eq!(document.visible_undo_steps(), steps + 1);
    assert_eq!(edits(&document).ungrouped, BTreeSet::from([0xE]));
    assert_eq!(edits(&document).group_of(&named, wall), None);
    assert_eq!(
        plan_underlay_ungrouping(&document.current(), id, &drawn(&document), &[wall]).unwrap_err(),
        UnderlayObjectError::NotGrouped
    );
    let mut container = persistence::ContainerData::default();
    container.insert_blob(blob.clone()).unwrap();
    let file = persistence::save_container(&document.current(), &container).unwrap();
    let opened = persistence::load(&file).unwrap();
    assert_eq!(
        opened.snapshot().underlay(id).unwrap().edits.ungrouped,
        BTreeSet::from([0xE])
    );

    // Written back, group E is there without members, the others as they were.
    let written = write_edited_dxf(source.as_bytes(), options(), &read, &edits(&document))
        .unwrap_or_else(|error| panic!("{error}"))
        .dxf;
    let text_of = trimmed(&written);
    assert!(
        text_of.contains(
            "0\nGROUP\n5\nE\n102\n{ACAD_REACTORS\n330\nD\n102\n}\n330\nD\n\
             100\nAcDbGroup\n300\n\n70\n1\n71\n1\n0\nGROUP\n5\nF\n"
        ),
        "{text_of}"
    );
    assert!(text_of.contains("71\n1\n340\n11\n"), "{text_of}");
    let again = read_dxf_underlay(&written, options()).unwrap().lines;
    assert!(again.objects().groups.is_empty());

    // Undone, it is a group again; grouped with the other line, it joins the new group
    // and ends as the drawing's, so the drawing written back names the members once.
    document.undo().unwrap();
    assert_eq!(
        edits(&document).group_of(&named, text),
        Some(BTreeSet::from([wall, text]))
    );
    let batch =
        plan_underlay_grouping(&document.current(), id, &drawn(&document), &[wall, other]).unwrap();
    document.apply_batch(&batch).unwrap();
    assert_eq!(
        edits(&document).groups,
        vec![BTreeSet::from([wall, other, text])]
    );
    assert_eq!(edits(&document).ungrouped, BTreeSet::from([0xE]));
    let written = write_edited_dxf(source.as_bytes(), options(), &read, &edits(&document))
        .unwrap_or_else(|error| panic!("{error}"))
        .dxf;
    let text_of = trimmed(&written);
    assert_eq!(text_of.matches("340\n10\n").count(), 1, "{text_of}");
    assert!(text_of.contains("340\n10\n340\n11\n340\n30\n"), "{text_of}");
}

/// The objects grouped, read and drawn, are written as a GROUP of their handles in the
/// `ACAD_GROUP` dictionary: one written under the root dictionary when the drawing has
/// none, or the drawing's own, named past its groups.
#[test]
fn a_group_is_written_back_as_a_group_of_the_drawing() {
    let existing = "0\nDICTIONARY\n5\nD\n102\n{ACAD_REACTORS\n330\nC\n102\n}\n330\nC\n\
                    100\nAcDbDictionary\n281\n1\n3\n*A3\n350\nE\n\
                    0\nGROUP\n5\nE\n102\n{ACAD_REACTORS\n330\nD\n102\n}\n330\nD\n\
                    100\nAcDbGroup\n300\n\n70\n1\n71\n1\n340\n11\n";
    for (root_entries, objects) in [("", ""), ("3\nACAD_GROUP\n350\nD\n", existing)] {
        let source = drawing(root_entries, objects);
        let options = || DxfImportOptions::new(None);
        let read = read_dxf_underlay(source.as_bytes(), options())
            .unwrap()
            .lines;
        let [wall, text] = [0x10, 0x30].map(|handle| id_of(&read, handle));
        let (mut document, id) = document_of(&read);
        let shape = DrawnShape::Polyline {
            points_mm: vec![[0.0, 200.0], [100.0, 200.0]],
            closed: false,
        };
        let batch = plan_underlay_drawing(&document.current(), id, "walls", vec![shape]).unwrap();
        document.apply_batch(&batch).unwrap();
        let added = u32::try_from(read.objects().objects.len()).unwrap();
        let underlay = document.current().underlay(id).unwrap().clone();
        let lines = read.clone().edited(&underlay.edits, &underlay.layers);
        let batch =
            plan_underlay_grouping(&document.current(), id, &lines, &[wall, text, added]).unwrap();
        document.apply_batch(&batch).unwrap();
        let edits = document.current().underlay(id).unwrap().edits.clone();

        let written = write_edited_dxf(source.as_bytes(), options(), &read, &edits)
            .unwrap_or_else(|error| panic!("{error}"))
            .dxf;
        // Each pair's code and value without the spaces they are padded with.
        let text_of = String::from_utf8(written.clone())
            .unwrap()
            .lines()
            .map(|line| format!("{}\n", line.trim()))
            .collect::<String>();
        // It reads again as a drawing; the line drawn has the handle after the drawing's,
        // and the dictionary, where written, and the group the next.
        let again = read_dxf_underlay(&written, options()).unwrap().lines;
        let line = (again.objects().objects.iter())
            .map(|object| object.handle)
            .find(|handle| *handle >= 0x100)
            .unwrap();
        let (dictionary, group, name) = if objects.is_empty() {
            let dictionary = format!("{:X}", line + 1);
            assert!(
                text_of.contains(&format!("3\nACAD_GROUP\n350\n{dictionary}\n")),
                "{text_of}"
            );
            assert!(text_of.contains(&format!(
                "0\nDICTIONARY\n5\n{dictionary}\n102\n{{ACAD_REACTORS\n330\nC\n102\n}}\n330\nC\n"
            )));
            (dictionary, line + 2, "*A1")
        } else {
            assert!(text_of.contains("3\n*A3\n350\nE\n"));
            ("D".to_owned(), line + 1, "*A4")
        };
        assert!(
            text_of.contains(&format!("3\n{name}\n350\n{group:X}\n")),
            "{text_of}"
        );
        let record = format!(
            "0\nGROUP\n5\n{group:X}\n102\n{{ACAD_REACTORS\n330\n{dictionary}\n102\n}}\n\
             330\n{dictionary}\n100\nAcDbGroup\n300\n\n70\n1\n71\n1\n340\n10\n340\n30\n340\n{line:X}\n"
        );
        assert!(text_of.contains(&record), "{text_of}");
        assert!(text_of.contains(&format!("$HANDSEED\n5\n{:X}\n", group + 1)));
    }
}
