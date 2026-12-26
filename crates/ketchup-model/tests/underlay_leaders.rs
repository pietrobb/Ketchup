//! Leaders of a drawing (K4 "odkaz s popisom", T4.5): a line from the point it points at,
//! marked there with an arrow, a dot or a tick, through its bends to its text; its points
//! are grips, it is kept in the document and written to a DXF as a LEADER and an MTEXT, in
//! DXF 12 as a polyline, a SOLID and TEXTs.

use ketchup_model::document::DocumentStore;
use ketchup_model::graph::sha256_bytes;
use ketchup_model::import::{DxfImportOptions, read_dxf_underlay, write_edited_dxf};
use ketchup_model::persistence;
use ketchup_model::underlay::drawn::AddedObject;
use ketchup_model::underlay::edits::UnderlayEdits;
use ketchup_model::underlay::leader::{
    Leader, LeaderMark, MAX_LEADER_POINTS, plan_underlay_leader, plan_underlay_leader_edit,
};
use ketchup_model::underlay::read_dimension::ReadDimension;
use ketchup_model::underlay::retext::{TextEdit, TextFont, plan_underlay_text_edit, text_edit_of};
use ketchup_model::underlay::text::TextHorizontal;
use ketchup_model::underlay::{UnderlayId, plan_underlay};

fn close(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6
}

/// From (0, 0) up right to (300, 300), then right to (800, 300): arrow 100, text 50 high.
fn leader() -> Leader {
    Leader::new(
        vec![[0.0, 0.0], [300.0, 300.0], [800.0, 300.0]],
        "Omietka\nvapenna",
        100.0,
        50.0,
    )
}

#[test]
fn its_arrow_points_at_its_tip_and_its_text_begins_beside_its_last_point() {
    let leader = leader();
    assert!(leader.is_valid());
    let drawing = leader.drawing();
    assert_eq!(drawing.lines, vec![leader.points_mm.clone()]);
    // The arrow 100 long along the first piece, at 45°, a third as wide as long.
    assert_eq!(drawing.fills.len(), 1);
    let [tip, side, other] = drawing.fills[0];
    assert!(close(tip, [0.0, 0.0]));
    let base = 100.0 / 2.0_f64.sqrt();
    let half = 100.0 / 6.0 / 2.0_f64.sqrt();
    assert!(close(side, [base - half, base + half]), "{side:?}");
    assert!(close(other, [base + half, base - half]), "{other:?}");
    // The text 25 (half its height) right of (800, 300), its lines' middle level with it.
    assert!(close(drawing.text.anchor_mm, [825.0, 300.0]));
    assert_eq!(drawing.text.horizontal, TextHorizontal::Left);
    assert_eq!(drawing.text.text, "Omietka\nvapenna");
    assert!((drawing.text.height_mm - 50.0).abs() < 1e-12);
    // Its last piece running left, the text ends left of its last point.
    let mut left = leader.clone();
    left.points_mm = vec![[0.0, 0.0], [-300.0, 300.0], [-800.0, 300.0]];
    assert!(left.text_on_the_left());
    let text = left.drawing().text;
    assert!(close(text.anchor_mm, [-825.0, 300.0]));
    assert_eq!(text.horizontal, TextHorizontal::Right);
}

#[test]
fn a_tick_slants_45_degrees_through_its_tip_and_a_dot_is_filled_round_it() {
    let mut ticked = Leader::new(vec![[0.0, 0.0], [100.0, 0.0]], "A", 100.0, 50.0);
    ticked.mark = LeaderMark::Tick;
    let drawing = ticked.drawing();
    assert!(drawing.fills.is_empty());
    assert_eq!(drawing.lines.len(), 2);
    let slant = 50.0 / 2.0_f64.sqrt();
    let tick = &drawing.lines[1];
    assert!(close(tick[0], [-slant, -slant]), "{tick:?}");
    assert!(close(tick[1], [slant, slant]), "{tick:?}");
    let mut dotted = ticked;
    dotted.mark = LeaderMark::Dot;
    let drawing = dotted.drawing();
    assert_eq!(drawing.lines.len(), 1);
    // A 16-corner polygon of radius 25 (a quarter of the mark size), as a fan of 14.
    assert_eq!(drawing.fills.len(), 14);
    for corner in drawing.fills.iter().flatten() {
        assert!(
            (corner[0].hypot(corner[1]) - 25.0).abs() < 1e-9,
            "{corner:?}"
        );
    }
}

#[test]
fn a_leader_without_two_points_apart_sizes_or_letters_is_not_valid() {
    let valid = leader();
    let with = |change: fn(&mut Leader)| {
        let mut changed = valid.clone();
        change(&mut changed);
        changed.is_valid()
    };
    assert!(!with(|leader| leader.points_mm.truncate(1)));
    assert!(!with(|leader| leader.points_mm[1] = [0.0, 0.0]));
    assert!(!with(|leader| leader.points_mm[2][0] = f64::NAN));
    assert!(!with(|leader| leader
        .points_mm
        .resize(MAX_LEADER_POINTS + 1, [5.0, 5.0])));
    assert!(with(|leader| leader
        .points_mm
        .resize(MAX_LEADER_POINTS, [5.0, 5.0])));
    assert!(!with(|leader| leader.mark_size_mm = 0.0));
    assert!(!with(|leader| leader.text_height_mm = f64::INFINITY));
    assert!(!with(|leader| leader.text = " \n ".into()));
    assert!(!with(|leader| leader.text = "a\u{7}b".into()));
    // A tab is kept: DWG writes it as ^I.
    assert!(with(|leader| leader.text = "a\tb".into()));
}

/// One wall line on layer `walls`, as AutoCAD 2000 writes it.
const WALL_2000: &str = concat!(
    "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n4\n",
    "9\n$HANDSEED\n5\n200\n0\nENDSEC\n",
    "0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n5\n2\n70\n1\n",
    "0\nLAYER\n5\n11\n100\nAcDbSymbolTableRecord\n100\nAcDbLayerTableRecord\n2\nwalls\n70\n0\n62\n1\n6\nCONTINUOUS\n",
    "0\nENDTAB\n",
    "0\nTABLE\n2\nDIMSTYLE\n5\nA\n70\n1\n",
    "0\nDIMSTYLE\n105\n27\n100\nAcDbSymbolTableRecord\n100\nAcDbDimStyleTableRecord\n2\nStandard\n70\n0\n",
    "0\nENDTAB\n",
    "0\nTABLE\n2\nBLOCK_RECORD\n5\n1\n70\n1\n",
    "0\nBLOCK_RECORD\n5\n1F\n330\n1\n100\nAcDbSymbolTableRecord\n100\nAcDbBlockTableRecord\n2\n*Model_Space\n",
    "0\nENDTAB\n0\nENDSEC\n",
    "0\nSECTION\n2\nBLOCKS\n0\nENDSEC\n",
    "0\nSECTION\n2\nENTITIES\n",
    "0\nLINE\n5\n10\n330\n1F\n100\nAcDbEntity\n8\nwalls\n100\nAcDbLine\n",
    "10\n0\n20\n0\n30\n0\n11\n6000\n21\n0\n31\n0\n",
    "0\nENDSEC\n0\nEOF\n",
);

/// The same wall as AutoCAD R12 writes it.
const WALL_12: &str = concat!(
    "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1009\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n",
    "0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n1\n",
    "0\nLAYER\n2\nwalls\n70\n0\n62\n1\n6\nCONTINUOUS\n0\nENDTAB\n0\nENDSEC\n",
    "0\nSECTION\n2\nENTITIES\n",
    "0\nLINE\n8\nwalls\n10\n0\n20\n0\n30\n0\n11\n6000\n21\n0\n31\n0\n",
    "0\nENDSEC\n0\nEOF\n",
);

/// `dxf` with each line trimmed, so its pairs can be looked for.
fn pairs(dxf: &[u8]) -> String {
    String::from_utf8(dxf.to_vec())
        .unwrap()
        .lines()
        .map(|line| format!("{}\n", line.trim()))
        .collect()
}

/// Every text `dxf` reads back with.
fn texts(dxf: &[u8]) -> Vec<String> {
    let read = read_dxf_underlay(dxf, DxfImportOptions::new(None)).unwrap();
    (read.lines.layers().iter())
        .flat_map(|layer| layer.texts().iter().map(|text| text.text.clone()))
        .collect()
}

#[test]
fn a_leader_is_kept_as_format_132_moved_by_its_grips_in_one_step_and_written_as_a_leader() {
    let read = read_dxf_underlay(WALL_2000.as_bytes(), DxfImportOptions::new(None)).unwrap();
    let mut document = DocumentStore::new();
    let (batch, id) = plan_underlay(
        &document.current(),
        "pudorys",
        &read.layers,
        &[],
        sha256_bytes(&read.lines.encode()),
        [0.0, 0.0],
        None,
    )
    .unwrap();
    document.apply_batch(&batch).unwrap();
    let leader = leader();
    let batch = plan_underlay_leader(&document.current(), id, "walls", leader.clone()).unwrap();
    document.apply_batch(&batch).unwrap();
    assert!(plan_underlay_leader(&document.current(), id, "none", leader.clone()).is_err());
    let mut broken = leader.clone();
    broken.text.clear();
    assert!(plan_underlay_leader(&document.current(), id, "walls", broken).is_err());

    let underlay = document.current().underlay(id).unwrap().clone();
    assert_eq!(
        underlay.edits.added,
        vec![AddedObject::Leader {
            layer: "walls".into(),
            leader: leader.clone(),
        }]
    );
    // One object of kind LEADER after the wall: the leader it was drawn as.
    let lines = read.lines.clone().edited(&underlay.edits, &underlay.layers);
    let objects = &lines.objects().objects;
    assert_eq!(objects.len(), 2);
    assert_eq!(objects[1].kind.name(), "LEADER");
    assert_eq!(lines.leader(&underlay.edits, 1), Some(leader.clone()));
    assert_eq!(lines.leader(&underlay.edits, 0), None);
    let drawn: Vec<_> = (lines.layers().iter())
        .flat_map(|layer| layer.texts().iter().map(|text| text.text.clone()))
        .collect();
    assert_eq!(drawn, vec!["Omietka\nvapenna".to_owned()]);

    // Its last bend dragged down: one step, the leader changed in place.
    let moved = leader.with_grip_at(2, [900.0, 200.0]);
    assert!(close(moved.text_anchor(), [925.0, 200.0]));
    let batch =
        plan_underlay_leader_edit(&document.current(), id, &lines, 1, moved.clone()).unwrap();
    document.apply_batch(&batch).unwrap();
    let edited = document.current().underlay(id).unwrap().clone();
    assert_eq!(
        edited.edits.added,
        vec![AddedObject::Leader {
            layer: "walls".into(),
            leader: moved.clone(),
        }]
    );
    assert!(plan_underlay_leader_edit(&document.current(), id, &lines, 0, moved.clone()).is_err());
    document.undo().unwrap();
    assert_eq!(
        document.current().underlay(id).unwrap().edits,
        underlay.edits
    );
    document.redo().unwrap();

    // Saved and opened: the same, as 132.
    let saved = persistence::save(&document.current());
    assert_eq!(u16::from_le_bytes([saved[10], saved[11]]), 132);
    let mut container = persistence::ContainerData::default();
    container.insert_blob(read.lines.encode()).unwrap();
    let file = persistence::save_container(&document.current(), &container).unwrap();
    let opened = persistence::load(&file).unwrap();
    assert_eq!(opened.snapshot().underlay(id).unwrap().edits, edited.edits);

    // Written as a LEADER of three points with an arrow and an MTEXT, and read again.
    let written = write_edited_dxf(
        WALL_2000.as_bytes(),
        DxfImportOptions::new(None),
        &read.lines,
        &edited.edits,
    )
    .unwrap()
    .dxf;
    let text = pairs(&written);
    assert!(text.contains("0\nLEADER\n"), "{text}");
    assert!(
        text.contains("100\nAcDbLeader\n3\nStandard\n71\n1\n"),
        "{text}"
    );
    assert!(
        text.contains("76\n3\n10\n0\n20\n0\n30\n0\n10\n300\n20\n300\n"),
        "{text}"
    );
    assert!(text.contains("10\n900\n20\n200\n"), "{text}");
    // The sizes of its arrow and text, whatever the drawing's dimension style has
    // (R1223og-AN-12).
    assert!(
        text.contains(
            "1001\nACAD\n1000\nDSTYLE\n1002\n{\n1070\n40\n1040\n1\n1070\n41\n1040\n100\n\
             1070\n140\n1040\n50\n1070\n341\n1005\n0\n1002\n}\n"
        ),
        "{text}"
    );
    assert!(text.contains("2\nACAD\n70\n0\n"), "{text}");
    assert!(text.contains("0\nMTEXT\n"), "{text}");
    assert!(
        text.contains("10\n925\n20\n200\n30\n0\n40\n50\n71\n4\n"),
        "{text}"
    );
    assert!(text.contains("1\nOmietka\\Pvapenna\n"), "{text}");
    let again = read_dxf_underlay(&written, DxfImportOptions::new(None)).unwrap();
    let kinds: Vec<_> = (again.lines.objects().objects.iter())
        .filter(|object| object.parent.is_none())
        .map(|object| object.kind.name())
        .collect();
    assert_eq!(kinds, vec!["LINE", "LEADER", "MTEXT"]);
    assert_eq!(texts(&written), vec!["Omietka\nvapenna".to_owned()]);
    edited_again_as_read(&written, &moved);
    hooked_as_read(&written, &moved);
}

/// The same LEADER marked as ending in a hook line (75 1), as AutoCAD's QLEADER writes its
/// landing: that is the last of its points, so it is a leader as read, its lines drawn;
/// moved by a grip it is written back with its hook (74 1, 75 1) kept.
fn hooked_as_read(written: &[u8], drawn: &Leader) {
    let plain = pairs(written);
    let hooked = plain.replacen("74\n0\n75\n0\n", "74\n1\n75\n1\n", 1);
    assert_ne!(hooked, plain);
    let read = read_dxf_underlay(hooked.as_bytes(), DxfImportOptions::new(None)).unwrap();
    let objects = &read.lines.objects().objects;
    let at = (objects.iter()).position(|object| object.kind.name() == "LEADER");
    let leader_id = u32::try_from(at.unwrap()).unwrap();
    let leader = (read.lines)
        .leader(&UnderlayEdits::default(), leader_id)
        .unwrap();
    assert_eq!(leader.points_mm, drawn.points_mm);
    assert_eq!(leader.text, "Omietka\nvapenna");

    let mut document = DocumentStore::new();
    let (batch, id) = plan_underlay(
        &document.current(),
        "hak",
        &read.layers,
        &[],
        sha256_bytes(&read.lines.encode()),
        [0.0, 0.0],
        None,
    )
    .unwrap();
    document.apply_batch(&batch).unwrap();
    let moved = leader.with_grip_at(0, [-100.0, 50.0]);
    let batch =
        plan_underlay_leader_edit(&document.current(), id, &read.lines, leader_id, moved).unwrap();
    document.apply_batch(&batch).unwrap();
    let edits = document.current().underlay(id).unwrap().edits.clone();
    let options = DxfImportOptions::new(None);
    let back = write_edited_dxf(hooked.as_bytes(), options, &read.lines, &edits).unwrap();
    let back = pairs(&back.dxf);
    assert!(back.contains("74\n1\n75\n1\n"), "{back}");
    assert!(back.contains("10\n-100\n20\n50\n"), "{back}");
}

/// The leader `written` to a DXF as `drawn`, opened again (capability review 1477): the
/// LEADER names its MTEXT and is a leader again, a grip moves it in one step, kept as 132,
/// and it is written back into the same LEADER and MTEXT.
fn edited_again_as_read(written: &[u8], drawn: &Leader) {
    let text = pairs(written);
    assert!(text.contains("73\n0\n"), "{text}");
    assert!(text.contains("102\n{ACAD_REACTORS\n330\n"), "{text}");
    let again = read_dxf_underlay(written, DxfImportOptions::new(None)).unwrap();
    let objects = &again.lines.objects().objects;
    let at = |kind: &str| (objects.iter()).position(|object| object.kind.name() == kind);
    let (leader_id, text_id) = (at("LEADER").unwrap(), at("MTEXT").unwrap());
    assert!(
        text.contains(&format!("340\n{:X}\n", objects[text_id].handle)),
        "{text}"
    );
    let leader_id = u32::try_from(leader_id).unwrap();
    let none = UnderlayEdits::default();
    let read = again.lines.leader(&none, leader_id).unwrap();
    assert_eq!(read.points_mm, drawn.points_mm);
    assert_eq!(read.text, "Omietka\nvapenna");
    assert_eq!(read.mark, LeaderMark::Arrow);
    assert!((read.text_height_mm - 50.0).abs() < 1e-9);
    assert!(again.lines.encode().starts_with(b"KUNDRLYC"));

    let mut document = DocumentStore::new();
    let (batch, id) = plan_underlay(
        &document.current(),
        "znova",
        &again.layers,
        &[],
        sha256_bytes(&again.lines.encode()),
        [0.0, 0.0],
        None,
    )
    .unwrap();
    document.apply_batch(&batch).unwrap();
    let lines = again.lines.clone();
    let moved = read.with_grip_at(0, [-100.0, 50.0]);
    let batch =
        plan_underlay_leader_edit(&document.current(), id, &lines, leader_id, moved.clone())
            .unwrap();
    document.apply_batch(&batch).unwrap();
    let edits = document.current().underlay(id).unwrap().edits.clone();
    assert_eq!(
        edits.redimensioned_objects.get(&leader_id),
        Some(&ReadDimension::Leader(moved.clone()))
    );
    document.undo().unwrap();
    assert_eq!(document.current().underlay(id).unwrap().edits, none);
    document.redo().unwrap();
    // Drawn with its text; the MTEXT it carried is gone.
    let underlay = document.current().underlay(id).unwrap().clone();
    let drawn_now = again.lines.clone().edited(&edits, &underlay.layers);
    assert_eq!(drawn_now.leader(&edits, leader_id), Some(moved.clone()));
    assert!(drawn_now.objects().objects[text_id].removed);
    let shown: Vec<_> = (drawn_now.layers().iter())
        .flat_map(|layer| layer.texts().iter().map(|text| text.text.clone()))
        .collect();
    assert_eq!(shown, vec!["Omietka\nvapenna".to_owned()]);

    let mut container = persistence::ContainerData::default();
    container.insert_blob(again.lines.encode()).unwrap();
    let saved = persistence::save(&document.current());
    assert_eq!(u16::from_le_bytes([saved[10], saved[11]]), 132);
    let file = persistence::save_container(&document.current(), &container).unwrap();
    let opened = persistence::load(&file).unwrap();
    assert_eq!(opened.snapshot().underlay(id).unwrap().edits, edits);

    // Written back into its own LEADER and MTEXT, none added.
    let rewritten = write_edited_dxf(written, DxfImportOptions::new(None), &again.lines, &edits)
        .unwrap()
        .dxf;
    let third = read_dxf_underlay(&rewritten, DxfImportOptions::new(None)).unwrap();
    let tops: Vec<_> = (third.lines.objects().objects.iter())
        .filter(|object| object.parent.is_none())
        .map(|object| (object.kind.name(), object.handle))
        .collect();
    let before: Vec<_> = (objects.iter())
        .filter(|object| object.parent.is_none())
        .map(|object| (object.kind.name(), object.handle))
        .collect();
    assert_eq!(tops, before);
    let back = third.lines.leader(&none, leader_id).unwrap();
    assert_eq!(back.points_mm, moved.points_mm);
    assert_eq!(back.text, "Omietka\nvapenna");
}

/// Underlay `name` of the drawing read as `read`, placed in a new document.
fn placed(read: &ketchup_model::import::DxfUnderlay, name: &str) -> (DocumentStore, UnderlayId) {
    let mut document = DocumentStore::new();
    let (batch, id) = plan_underlay(
        &document.current(),
        name,
        &read.layers,
        &[],
        sha256_bytes(&read.lines.encode()),
        [0.0, 0.0],
        None,
    )
    .unwrap();
    document.apply_batch(&batch).unwrap();
    (document, id)
}

/// Capability review 1481: a leader's text is changed as a text is, on the Text card, in
/// one Undo step: its letters, height and font, its points and mark kept, its text level;
/// kept in the document and written into its MTEXT in that font. Opened again, the leader
/// read keeps that font, moved by a grip too, and its text is changed again the same way.
#[test]
fn a_leaders_text_is_changed_as_a_text_is_and_keeps_its_font_read_and_moved() {
    let read = read_dxf_underlay(WALL_2000.as_bytes(), DxfImportOptions::new(None)).unwrap();
    let (mut document, id) = placed(&read, "pudorys");
    let batch = plan_underlay_leader(&document.current(), id, "walls", leader()).unwrap();
    document.apply_batch(&batch).unwrap();
    let underlay = document.current().underlay(id).unwrap().clone();
    let lines = read.lines.clone().edited(&underlay.edits, &underlay.layers);
    assert_eq!(
        text_edit_of(&lines, &underlay.edits, 1),
        Some(leader().text_edit())
    );

    let change = TextEdit {
        text: "Omietka\nMVC 20 mm".into(),
        height_mm: 60.0,
        rotation_deg: 30.0,
        font: TextFont::Sans,
        bold: true,
        italic: false,
    };
    let batch = plan_underlay_text_edit(&document.current(), id, &lines, 1, change).unwrap();
    document.apply_batch(&batch).unwrap();
    let edits = document.current().underlay(id).unwrap().edits.clone();
    let [
        AddedObject::Leader {
            leader: changed, ..
        },
    ] = &edits.added[..]
    else {
        panic!("{:?}", edits.added);
    };
    assert_eq!(changed.text, "Omietka\nMVC 20 mm");
    assert!((changed.text_height_mm - 60.0).abs() < 1e-12);
    assert_eq!(
        (changed.font, changed.bold, changed.italic),
        (TextFont::Sans, true, false)
    );
    assert_eq!(changed.points_mm, leader().points_mm);
    assert_eq!(changed.mark, LeaderMark::Arrow);
    let shown = read.lines.clone().edited(&edits, &underlay.layers);
    let text = &shown
        .layers()
        .iter()
        .flat_map(|layer| layer.texts())
        .next()
        .unwrap();
    assert_eq!(text.text, "Omietka\nMVC 20 mm");
    assert!(text.rotation_rad.abs() < 1e-12);
    assert_eq!(text.face.font, TextFont::Sans);
    assert!(text.face.bold);
    document.undo().unwrap();
    assert_eq!(
        document.current().underlay(id).unwrap().edits,
        underlay.edits
    );
    document.redo().unwrap();

    let mut container = persistence::ContainerData::default();
    container.insert_blob(read.lines.encode()).unwrap();
    let file = persistence::save_container(&document.current(), &container).unwrap();
    let opened = persistence::load(&file).unwrap();
    assert_eq!(opened.snapshot().underlay(id).unwrap().edits, edits);

    let options = DxfImportOptions::new(None);
    let written = write_edited_dxf(WALL_2000.as_bytes(), options, &read.lines, &edits)
        .unwrap()
        .dxf;
    let text = pairs(&written);
    assert!(
        text.contains("1\nOmietka\\PMVC 20 mm\n7\nKECUP_ARIAL_BOLD\n"),
        "{text}"
    );
    assert!(text.contains("2\nKECUP_ARIAL_BOLD\n"), "{text}");

    // Opened again: the leader read is in Arial bold, as its MTEXT; moved by its tip, then
    // its text changed, it stays so.
    let again = read_dxf_underlay(&written, options).unwrap();
    let objects = &again.lines.objects().objects;
    let at = objects
        .iter()
        .position(|object| object.kind.name() == "LEADER");
    let leader_id = u32::try_from(at.unwrap()).unwrap();
    let as_read = again
        .lines
        .leader(&UnderlayEdits::default(), leader_id)
        .unwrap();
    assert_eq!(as_read.text, "Omietka\nMVC 20 mm");
    assert_eq!((as_read.font, as_read.bold), (TextFont::Sans, true));
    let (mut document, id) = placed(&again, "znova");
    let moved = as_read.with_grip_at(0, [-100.0, 50.0]);
    let batch =
        plan_underlay_leader_edit(&document.current(), id, &again.lines, leader_id, moved).unwrap();
    document.apply_batch(&batch).unwrap();
    let underlay = document.current().underlay(id).unwrap().clone();
    let lines = again
        .lines
        .clone()
        .edited(&underlay.edits, &underlay.layers);
    let shown = text_edit_of(&lines, &underlay.edits, leader_id).unwrap();
    assert_eq!((shown.font, shown.bold), (TextFont::Sans, true));
    let retyped = TextEdit {
        text: "Omietka\nMVC 25 mm".into(),
        ..shown
    };
    let batch =
        plan_underlay_text_edit(&document.current(), id, &lines, leader_id, retyped).unwrap();
    document.apply_batch(&batch).unwrap();
    let edits = document.current().underlay(id).unwrap().edits.clone();
    let Some(ReadDimension::Leader(now)) = edits.redimensioned_objects.get(&leader_id) else {
        panic!("{edits:?}");
    };
    assert_eq!(now.text, "Omietka\nMVC 25 mm");
    assert_eq!(now.points_mm[0], [-100.0, 50.0]);
    assert_eq!((now.font, now.bold), (TextFont::Sans, true));
    document.undo().unwrap();
    assert_eq!(
        document.current().underlay(id).unwrap().edits,
        underlay.edits
    );
    let back = write_edited_dxf(&written, options, &again.lines, &edits)
        .unwrap()
        .dxf;
    let back_text = pairs(&back);
    assert!(
        back_text.contains("1\nOmietka\\PMVC 25 mm\n7\nKECUP_ARIAL_BOLD\n"),
        "{back_text}"
    );
    assert_eq!(texts(&back), vec!["Omietka\nMVC 25 mm".to_owned()]);
}

#[test]
fn in_dxf_12_a_leader_is_a_polyline_a_solid_arrow_and_a_text_for_each_line() {
    let read = read_dxf_underlay(WALL_12.as_bytes(), DxfImportOptions::new(None)).unwrap();
    let mut edits = ketchup_model::underlay::edits::UnderlayEdits::default();
    edits.added.push(AddedObject::Leader {
        layer: "walls".into(),
        leader: leader(),
    });
    let written = write_edited_dxf(
        WALL_12.as_bytes(),
        DxfImportOptions::new(None),
        &read.lines,
        &edits,
    )
    .unwrap()
    .dxf;
    let text = pairs(&written);
    assert!(!text.contains("LEADER"), "{text}");
    assert!(!text.contains("MTEXT"), "{text}");
    assert!(text.contains("0\nPOLYLINE\n"), "{text}");
    assert!(text.contains("0\nSOLID\n"), "{text}");
    // Two lines, left of (825, 300), 50 high, their middles a line pitch apart about it.
    assert!(text.contains("1\nOmietka\n72\n0\n"), "{text}");
    assert!(text.contains("1\nvapenna\n72\n0\n"), "{text}");
    assert_eq!(
        texts(&written),
        vec!["Omietka".to_owned(), "vapenna".to_owned()]
    );
}

#[test]
fn a_dot_is_written_as_a_donut_and_a_tick_as_a_line() {
    let read = read_dxf_underlay(WALL_2000.as_bytes(), DxfImportOptions::new(None)).unwrap();
    let write = |mark: LeaderMark| {
        let mut marked = leader();
        marked.mark = mark;
        let mut edits = ketchup_model::underlay::edits::UnderlayEdits::default();
        edits.added.push(AddedObject::Leader {
            layer: "walls".into(),
            leader: marked,
        });
        let written = write_edited_dxf(
            WALL_2000.as_bytes(),
            DxfImportOptions::new(None),
            &read.lines,
            &edits,
        )
        .unwrap()
        .dxf;
        pairs(&written)
    };
    let dotted = write(LeaderMark::Dot);
    // No arrow by the style, and a closed polyline of two half circles 25 wide.
    assert!(
        dotted.contains("100\nAcDbLeader\n3\nStandard\n71\n0\n"),
        "{dotted}"
    );
    assert!(
        dotted.contains("90\n2\n70\n1\n43\n25\n10\n-12.5\n20\n0\n42\n1\n10\n12.5\n20\n0\n42\n1\n"),
        "{dotted}"
    );
    let ticked = write(LeaderMark::Tick);
    assert!(ticked.contains("71\n0\n"), "{ticked}");
    // The wall and the tick.
    assert_eq!(ticked.matches("0\nLINE\n").count(), 2, "{ticked}");
}
