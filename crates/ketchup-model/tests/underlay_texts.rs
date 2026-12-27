//! Peťo 2026-12-08, bod 10: a text of an underlay's drawing, read or drawn in Kečup, given
//! new letters, height, angle, font, bold or italic in one Undo step; drawn so, moved and
//! copied with its change, and kept in the document.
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
use ketchup_model::underlay::retext::{
    DrawingFont, TextEdit, TextFace, TextFont, plan_underlay_text_edit, plan_underlay_text_font,
    text_edit_of,
};
use ketchup_model::underlay::text::UnderlayText;
use ketchup_model::underlay::{UnderlayId, UnderlayLines, plan_underlay};

/// A line and a text 10 high on layer `walls`.
const DRAWING: &str = "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1018\n9\n$HANDSEED\n5\n100\n\
     9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
     0\nSECTION\n2\nENTITIES\n\
     0\nLINE\n5\n10\n100\nAcDbEntity\n8\nwalls\n100\nAcDbLine\n10\n0\n20\n0\n11\n100\n21\n0\n\
     0\nTEXT\n5\n30\n100\nAcDbEntity\n8\nwalls\n100\nAcDbText\n10\n0\n20\n80\n40\n10\n1\nWC\n\
     0\nENDSEC\n0\nEOF\n";

fn id_of(lines: &UnderlayLines, handle: u64) -> u32 {
    let index = (lines.objects().objects.iter())
        .position(|object| object.parent.is_none() && object.handle == handle)
        .unwrap();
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

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn a_text_of_a_drawing_is_changed_in_one_undo_step_and_moves_with_its_change() {
    let read = read_dxf_underlay(DRAWING.as_bytes(), DxfImportOptions::new(None))
        .unwrap()
        .lines;
    let [line, text] = [0x10, 0x30].map(|handle| id_of(&read, handle));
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

    // As read: what the drawing says, in its own font.
    let as_read = text_edit_of(&read, &Default::default(), text).unwrap();
    assert_eq!(as_read.text, "WC");
    assert!(close(as_read.height_mm, 10.0));
    assert_eq!(as_read.font, TextFont::AsRead);
    assert_eq!(text_edit_of(&read, &Default::default(), line), None);

    let edit = TextEdit {
        text: "WC\nkúpeľňa".into(),
        height_mm: 25.0,
        rotation_deg: 90.0,
        font: TextFont::Technical,
        bold: true,
        italic: false,
    };
    // Only a text takes one, and one a drawing can hold.
    assert_eq!(
        retext(&mut document, line, edit.clone()).unwrap_err(),
        UnderlayObjectError::NotAText(line)
    );
    for invalid in [
        TextEdit {
            text: " ".into(),
            ..edit.clone()
        },
        TextEdit {
            text: "a\u{7}b".into(),
            ..edit.clone()
        },
        TextEdit {
            height_mm: 0.0,
            ..edit.clone()
        },
        TextEdit {
            rotation_deg: f64::NAN,
            ..edit.clone()
        },
        // Bold is a font's: the drawing's own may have none.
        TextEdit {
            font: TextFont::AsRead,
            ..edit.clone()
        },
    ] {
        assert_eq!(
            retext(&mut document, text, invalid).unwrap_err(),
            UnderlayObjectError::InvalidText
        );
    }

    let steps = document.visible_undo_steps();
    retext(&mut document, text, edit.clone()).unwrap();
    assert_eq!(document.visible_undo_steps(), steps + 1);
    let [changed] = texts_of(&drawn(&document), text).try_into().unwrap();
    assert_eq!(changed.text, "WC\nkúpeľňa");
    assert!(close(changed.height_mm, 25.0));
    assert!(close(changed.rotation_rad, std::f64::consts::FRAC_PI_2));
    // Its anchor stays, its lines keep their spacing per height.
    assert_eq!(changed.anchor_mm, [0.0, 80.0]);
    let [original] = texts_of(&read, text).try_into().unwrap();
    assert!(close(
        changed.line_pitch_mm / changed.height_mm,
        original.line_pitch_mm / original.height_mm
    ));
    assert_eq!(
        text_edit_of(
            &drawn(&document),
            &document.current().underlay(id).unwrap().edits,
            text
        ),
        Some(edit.clone())
    );

    // Moved and scaled twice, the text is twice as high; a copy turned a quarter takes the
    // change turned with it.
    let scale = [[2.0, 0.0, 100.0], [0.0, 2.0, 0.0]];
    let batch = plan_underlay_object_transform(
        &document.current(),
        id,
        &drawn(&document),
        &[text],
        &scale,
        ObjectTransform::Move { known: &[] },
    )
    .unwrap();
    document.apply_batch(&batch).unwrap();
    let [moved] = texts_of(&drawn(&document), text).try_into().unwrap();
    assert!(close(moved.height_mm, 50.0));
    assert_eq!(moved.anchor_mm, [100.0, 160.0]);
    assert_eq!(moved.text, "WC\nkúpeľňa");
    let turn = [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0]];
    let batch = plan_underlay_object_transform(
        &document.current(),
        id,
        &drawn(&document),
        &[text],
        &turn,
        ObjectTransform::Copy { read: &read },
    )
    .unwrap();
    document.apply_batch(&batch).unwrap();
    let copy = u32::try_from(read.objects().objects.len()).unwrap();
    let [copied] = texts_of(&drawn(&document), copy).try_into().unwrap();
    assert_eq!(copied.text, "WC\nkúpeľňa");
    assert!(close(copied.height_mm, 50.0));
    assert!(close(copied.rotation_rad.cos(), -1.0));

    // A text drawn in Kečup takes one as well.
    let shape = DrawnShape::Text {
        anchor_mm: [0.0, 300.0],
        height_mm: 5.0,
        rotation_deg: 0.0,
        text: "A".into(),
    };
    let batch = plan_underlay_drawing(&document.current(), id, "walls", vec![shape]).unwrap();
    document.apply_batch(&batch).unwrap();
    let added = copy + 1;
    let serif = TextEdit {
        text: "B".into(),
        height_mm: 7.0,
        rotation_deg: 0.0,
        font: TextFont::Serif,
        bold: false,
        italic: true,
    };
    retext(&mut document, added, serif).unwrap();
    let [drawn_text] = texts_of(&drawn(&document), added).try_into().unwrap();
    assert_eq!(drawn_text.text, "B");
    assert!(close(drawn_text.height_mm, 7.0));

    // Saved and opened, the changes are there.
    let retexted = |document: &DocumentStore| {
        (document.current().underlay(id).unwrap().edits)
            .retexted_objects
            .clone()
    };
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
            .retexted_objects,
        retexted(&document)
    );
    assert_eq!(retexted(&document).len(), 3);

    // Discarded, the text is as read again; undone, it is changed again.
    let batch =
        plan_underlay_edit_discard(&document.current(), id, &drawn(&document), &[text]).unwrap();
    document.apply_batch(&batch).unwrap();
    let [discarded] = texts_of(&drawn(&document), text).try_into().unwrap();
    assert_eq!(discarded, original);
    document.undo().unwrap();
    let [again] = texts_of(&drawn(&document), text).try_into().unwrap();
    assert_eq!(again.text, "WC\nkúpeľňa");
}

/// A DXF 2000 drawing with a STYLE table, two TEXTs and an MTEXT on layer `walls`.
const DXF_2000: &str = "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$HANDSEED\n5\n100\n\
     9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
     0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nSTYLE\n5\n3\n100\nAcDbSymbolTable\n70\n1\n\
     0\nSTYLE\n5\n11\n330\n3\n100\nAcDbSymbolTableRecord\n100\nAcDbTextStyleTableRecord\n\
     2\nStandard\n70\n0\n40\n0\n41\n1\n50\n0\n71\n0\n42\n2.5\n3\ntxt\n4\n\n0\nENDTAB\n0\nENDSEC\n\
     0\nSECTION\n2\nENTITIES\n\
     0\nTEXT\n5\n30\n100\nAcDbEntity\n8\nwalls\n100\nAcDbText\n10\n0\n20\n80\n40\n10\n1\nWC\n\
     100\nAcDbText\n\
     0\nTEXT\n5\n31\n100\nAcDbEntity\n8\nwalls\n100\nAcDbText\n10\n0\n20\n40\n40\n10\n1\nLine\n\
     100\nAcDbText\n\
     0\nMTEXT\n5\n40\n100\nAcDbEntity\n8\nwalls\n100\nAcDbMText\n10\n200\n20\n0\n30\n0\n40\n5\n\
     42\n30\n43\n5\n71\n1\n72\n1\n3\nOl\n1\nd\n\
     0\nENDSEC\n0\nEOF\n";

fn edit(text: &str, height_mm: f64, rotation_deg: f64, font: TextFont, italic: bool) -> TextEdit {
    TextEdit {
        text: text.into(),
        height_mm,
        rotation_deg,
        font,
        bold: font == TextFont::Sans,
        italic,
    }
}

/// `source` written with a text drawn in Kečup and the texts of `changes` changed, each
/// told by its handle, by its index where that is below the count of objects read (a
/// drawing without handles), or by `u64::MAX` for the one drawn.
fn written_with(source: &str, changes: &[(u64, TextEdit)]) -> Result<Vec<u8>, EditedDxfError> {
    let read = read_dxf_underlay(source.as_bytes(), DxfImportOptions::new(None))
        .unwrap()
        .lines;
    let (mut document, id) = document_of(&read);
    let shape = DrawnShape::Text {
        anchor_mm: [0.0, 300.0],
        height_mm: 5.0,
        rotation_deg: 0.0,
        text: "A".into(),
    };
    let batch = plan_underlay_drawing(&document.current(), id, "walls", vec![shape]).unwrap();
    document.apply_batch(&batch).unwrap();
    let count = read.objects().objects.len();
    for (handle, change) in changes {
        let object = match usize::try_from(*handle).unwrap() {
            drawn if drawn < count => u32::try_from(drawn).unwrap(),
            _ if *handle == u64::MAX => u32::try_from(count).unwrap(),
            _ => id_of(&read, *handle),
        };
        let underlay = document.current().underlay(id).unwrap().clone();
        let lines = read.clone().edited(&underlay.edits, &underlay.layers);
        let batch =
            plan_underlay_text_edit(&document.current(), id, &lines, object, change.clone())
                .unwrap();
        document.apply_batch(&batch).unwrap();
    }
    let edits = document.current().underlay(id).unwrap().edits.clone();
    write_edited_dxf(
        source.as_bytes(),
        DxfImportOptions::new(None),
        &read,
        &edits,
    )
    .map(|written| written.dxf)
}

/// The text written, each line without the spaces its group codes are padded with.
fn trimmed(written: &[u8]) -> String {
    String::from_utf8(written.to_vec())
        .unwrap()
        .lines()
        .map(|line| format!("{}\n", line.trim()))
        .collect()
}

#[test]
fn changed_texts_are_written_back_in_their_fonts_and_read_again() {
    let written = written_with(
        DXF_2000,
        &[
            (0x30, edit("Kupelna", 25.0, 90.0, TextFont::Sans, false)),
            (0x31, edit("WC\nsprcha", 10.0, 0.0, TextFont::AsRead, false)),
            (0x40, edit("A\nB", 7.0, 30.0, TextFont::Technical, true)),
            (u64::MAX, edit("B", 7.0, 0.0, TextFont::Serif, false)),
        ],
    )
    .unwrap();
    let text = trimmed(&written);
    // A TEXT keeps its point and takes its letters, height, angle and style.
    assert!(
        text.contains(
            "0\nTEXT\n5\n30\n100\nAcDbEntity\n8\nwalls\n100\nAcDbText\n10\n0\n20\n80\n40\n25\n\
             1\nKupelna\n50\n90\n7\nKECUP_ARIAL_BOLD\n100\nAcDbText\n"
        ),
        "{text}"
    );
    // Given two lines it is an MTEXT whose last line stands where its baseline was.
    assert!(
        text.contains(
            "0\nMTEXT\n5\n31\n100\nAcDbEntity\n8\nwalls\n100\nAcDbMText\n10\n0\n20\n40\n30\n0\n\
             40\n10\n71\n7\n72\n1\n1\nWC\\Psprcha\n50\n0\n0\n"
        ),
        "{text}"
    );
    // An MTEXT takes all its letters in one group, the ISO 3098 italic leaning, and lets go
    // of the size its old letters measured.
    assert!(
        text.contains(
            "0\nMTEXT\n5\n40\n100\nAcDbEntity\n8\nwalls\n100\nAcDbMText\n10\n200\n20\n0\n30\n0\n\
             40\n7\n71\n1\n72\n1\n1\n\\Q15;A\\PB\n7\nKECUP_ISO3098\n50\n30\n"
        ),
        "{text}"
    );
    // So does a text drawn in Kečup.
    assert!(
        text.contains("40\n7\n1\nB\n50\n0\n7\nKECUP_TIMES\n100\nAcDbText\n"),
        "{text}"
    );
    // Each style named is added to the STYLE table, in its font's file.
    let endtab = text.find("0\nENDTAB\n").unwrap();
    for (name, file) in [
        ("KECUP_ARIAL_BOLD", "arialbd.ttf"),
        ("KECUP_ISO3098", "isocp.shx"),
        ("KECUP_TIMES", "times.ttf"),
    ] {
        let record = format!(
            "100\nAcDbTextStyleTableRecord\n2\n{name}\n70\n0\n40\n0\n41\n1\n50\n0\n71\n0\n\
             42\n2.5\n3\n{file}\n4\n\n"
        );
        let at = text
            .find(&record)
            .unwrap_or_else(|| panic!("{name}: {text}"));
        assert!(at < endtab, "{text}");
    }

    // Read again, each is as it was made.
    let again = read_dxf_underlay(&written, DxfImportOptions::new(None))
        .unwrap()
        .lines;
    let text_of = |handle| {
        let [text] = texts_of(&again, id_of(&again, handle)).try_into().unwrap();
        text
    };
    let one = text_of(0x30);
    assert_eq!(one.text, "Kupelna");
    assert!(close(one.height_mm, 25.0));
    assert!(close(one.rotation_rad, std::f64::consts::FRAC_PI_2));
    // Its style's font is Arial bold, so it is drawn so (capability review 1462).
    assert_eq!(
        one.face,
        TextFace {
            font: TextFont::Sans,
            bold: true,
            italic: false
        }
    );
    let two = text_of(0x31);
    assert_eq!(two.text, "WC\nsprcha");
    assert_eq!(two.anchor_mm, [0.0, 40.0]);
    let mtext = text_of(0x40);
    assert_eq!(mtext.text, "A\nB");
    assert!(close(mtext.height_mm, 7.0));
    assert!(close(mtext.rotation_rad, 30f64.to_radians()));
    assert_eq!(mtext.fit, ketchup_model::underlay::text::TextFit::None);
    assert_eq!(mtext.face.font, TextFont::Technical);

    // Written again with no change, the styles added are the drawing's: none is added twice.
    let twice = trimmed(
        &written_with(
            std::str::from_utf8(&written).unwrap(),
            &[(0x30, edit("Kupelna", 20.0, 0.0, TextFont::Sans, false))],
        )
        .unwrap(),
    );
    assert_eq!(twice.matches("2\nKECUP_ARIAL_BOLD\n").count(), 1, "{twice}");
}

/// Capability review 1462: a text its drawing sets in Arial (Peťo's Revit DWG) is drawn in
/// Arial, as one changed to Arial in Kečup, and its Text card says Arial; bold and italic
/// of an MTEXT's font are kept; a font Kečup does not draw stays as read.
#[test]
fn texts_of_a_drawing_in_arial_or_times_are_drawn_in_that_face() {
    let source = "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$HANDSEED\n5\n100\n\
         9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
         0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nSTYLE\n5\n3\n100\nAcDbSymbolTable\n70\n2\n\
         0\nSTYLE\n5\n11\n330\n3\n100\nAcDbSymbolTableRecord\n100\nAcDbTextStyleTableRecord\n\
         2\nStandard\n70\n0\n40\n0\n41\n1\n50\n0\n71\n0\n42\n2.5\n3\ntxt\n4\n\n\
         0\nSTYLE\n5\n12\n330\n3\n100\nAcDbSymbolTableRecord\n100\nAcDbTextStyleTableRecord\n\
         2\nARIAL_2.5\n70\n0\n40\n0\n41\n1\n50\n0\n71\n0\n42\n2.5\n3\narial.ttf\n4\n\n\
         0\nENDTAB\n0\nENDSEC\n\
         0\nSECTION\n2\nENTITIES\n\
         0\nTEXT\n5\n30\n100\nAcDbEntity\n8\nwalls\n100\nAcDbText\n10\n0\n20\n80\n40\n10\n\
         1\nWC\n7\nARIAL_2.5\n100\nAcDbText\n\
         0\nTEXT\n5\n31\n100\nAcDbEntity\n8\nwalls\n100\nAcDbText\n10\n0\n20\n40\n40\n10\n\
         1\nLine\n100\nAcDbText\n\
         0\nMTEXT\n5\n40\n100\nAcDbEntity\n8\nwalls\n100\nAcDbMText\n10\n200\n20\n0\n30\n0\n\
         40\n5\n71\n1\n72\n1\n1\n\\fArial|b1|i0|c238|p34;TEPELNÁ IZOLÁCIA\n\
         0\nMTEXT\n5\n41\n100\nAcDbEntity\n8\nwalls\n100\nAcDbMText\n10\n200\n20\n50\n30\n0\n\
         40\n5\n71\n1\n72\n1\n1\n{\\fTimes New Roman|b0|i1|c238|p18;Rez A}\n\
         0\nENDSEC\n0\nEOF\n";
    let read = read_dxf_underlay(source.as_bytes(), DxfImportOptions::new(None))
        .unwrap()
        .lines;
    let face_of = |lines: &UnderlayLines, handle| {
        let [text] = texts_of(lines, id_of(lines, handle)).try_into().unwrap();
        text.face
    };
    let face = |font, bold, italic| TextFace { font, bold, italic };
    let expected = [
        (0x30, face(TextFont::Sans, false, false)),
        (0x31, face(TextFont::AsRead, false, false)),
        (0x40, face(TextFont::Sans, true, false)),
        (0x41, face(TextFont::Serif, false, true)),
    ];
    // Saved and opened again, the lines are read back so.
    let reopened = UnderlayLines::decode(&read.encode(), read.layers().len()).unwrap();
    for (handle, expected) in expected {
        assert_eq!(face_of(&read, handle), expected, "{handle:x}");
        assert_eq!(face_of(&reopened, handle), expected, "{handle:x}");
    }

    // Its Text card says Arial, so Arial given to it changes nothing of how it looks.
    let text = id_of(&read, 0x30);
    let as_read = text_edit_of(&read, &Default::default(), text).unwrap();
    assert_eq!((as_read.font, as_read.bold), (TextFont::Sans, false));
    let (mut document, id) = document_of(&read);
    let drawn = |document: &DocumentStore| {
        let underlay = document.current().underlay(id).unwrap().clone();
        read.clone().edited(&underlay.edits, &underlay.layers)
    };
    for edit in [
        as_read.clone(),
        TextEdit {
            font: TextFont::AsRead,
            ..as_read.clone()
        },
    ] {
        let batch = plan_underlay_text_edit(&document.current(), id, &drawn(&document), text, edit)
            .unwrap();
        document.apply_batch(&batch).unwrap();
        assert_eq!(
            face_of(&drawn(&document), 0x30),
            face(TextFont::Sans, false, false)
        );
    }
    // Italic as read is its Arial leaning.
    let batch = plan_underlay_text_edit(
        &document.current(),
        id,
        &drawn(&document),
        text,
        TextEdit {
            font: TextFont::AsRead,
            italic: true,
            ..as_read
        },
    )
    .unwrap();
    document.apply_batch(&batch).unwrap();
    assert_eq!(
        face_of(&drawn(&document), 0x30),
        face(TextFont::Sans, false, true)
    );
}

/// Capability review 1488: a text made italic in ISO 3098 or in its drawing's font is saved
/// leaning (TEXT group 51, MTEXT `\Q15;`) and, opened again, is italic: drawn so and so on
/// its Text card. So is one its drawing's style slants (STYLE group 50), as AutoCAD's ISOCP.
#[test]
fn texts_saved_leaning_are_read_again_italic() {
    let face_of = |lines: &UnderlayLines, handle| {
        let [text] = texts_of(lines, id_of(lines, handle)).try_into().unwrap();
        text.face
    };
    for font in [TextFont::Technical, TextFont::AsRead] {
        let written = written_with(
            DXF_2000,
            &[
                (0x30, edit("A", 7.0, 0.0, font, true)),
                (0x40, edit("A\nB", 7.0, 0.0, font, true)),
            ],
        )
        .unwrap();
        let again = read_dxf_underlay(&written, DxfImportOptions::new(None)).unwrap();
        let oblique = again
            .diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.code() == "dxf.text-oblique-ignored")
            .count();
        assert_eq!(oblique, 0, "{:?}", again.diagnostics);
        let reopened =
            UnderlayLines::decode(&again.lines.encode(), again.lines.layers().len()).unwrap();
        let expected = TextFace {
            font,
            bold: false,
            italic: true,
        };
        for handle in [0x30, 0x40] {
            assert_eq!(
                face_of(&again.lines, handle),
                expected,
                "{font:?} {handle:x}"
            );
            assert_eq!(face_of(&reopened, handle), expected, "{font:?} {handle:x}");
            let edit = text_edit_of(
                &again.lines,
                &Default::default(),
                id_of(&again.lines, handle),
            )
            .unwrap();
            assert_eq!((edit.font, edit.italic), (font, true), "{handle:x}");
        }
    }

    let slanted = DXF_2000.replace(
        "0\nENDTAB\n",
        "0\nSTYLE\n5\n12\n330\n3\n100\nAcDbSymbolTableRecord\n100\nAcDbTextStyleTableRecord\n\
         2\nISO_SLANT\n70\n0\n40\n0\n41\n1\n50\n15\n71\n0\n42\n2.5\n3\nisocp.shx\n4\n\n0\nENDTAB\n",
    );
    let slanted = slanted.replace("1\nWC\n", "1\nWC\n7\nISO_SLANT\n");
    let read = read_dxf_underlay(slanted.as_bytes(), DxfImportOptions::new(None))
        .unwrap()
        .lines;
    assert_eq!(
        face_of(&read, 0x30),
        TextFace {
            font: TextFont::Technical,
            bold: false,
            italic: true
        }
    );
    // Its neighbour in the style without a slant stays upright.
    assert!(!face_of(&read, 0x31).italic);
}

/// Capability review 1489: a text in its drawing's font read italic, leaning of its own
/// (TEXT group 51, MTEXT `\Q`) or in a slanted style (STYLE group 50), made upright on its
/// Text card is drawn upright, says so on its card and is written upright: opened again it
/// is upright.
#[test]
fn texts_read_leaning_made_upright_are_saved_upright() {
    let face_of = |lines: &UnderlayLines, handle| {
        let [text] = texts_of(lines, id_of(lines, handle)).try_into().unwrap();
        text.face
    };
    let leaning = String::from_utf8(
        written_with(
            DXF_2000,
            &[
                (0x30, edit("A", 7.0, 0.0, TextFont::AsRead, true)),
                (0x40, edit("A\nB", 7.0, 0.0, TextFont::AsRead, true)),
            ],
        )
        .unwrap(),
    )
    .unwrap();
    let styled = DXF_2000
        .replace(
            "0\nENDTAB\n",
            "0\nSTYLE\n5\n12\n330\n3\n100\nAcDbSymbolTableRecord\n100\nAcDbTextStyleTableRecord\n\
             2\nROMANS_SLANT\n70\n0\n40\n0\n41\n1\n50\n15\n71\n0\n42\n2.5\n3\nromans.shx\n4\n\n\
             0\nENDTAB\n",
        )
        .replace("1\nWC\n", "1\nWC\n7\nROMANS_SLANT\n")
        .replace("1\nd\n", "1\nd\n7\nROMANS_SLANT\n");
    for (name, source) in [("leaning", leaning), ("styled", styled)] {
        let read = read_dxf_underlay(source.as_bytes(), DxfImportOptions::new(None))
            .unwrap()
            .lines;
        let (mut document, id) = document_of(&read);
        let drawn = |document: &DocumentStore| {
            let underlay = document.current().underlay(id).unwrap().clone();
            (
                read.clone().edited(&underlay.edits, &underlay.layers),
                underlay.edits,
            )
        };
        for handle in [0x30, 0x40] {
            let face = face_of(&read, handle);
            assert_eq!(
                (face.font, face.italic),
                (TextFont::AsRead, true),
                "{name} {handle:x}"
            );
            let object = id_of(&read, handle);
            let (lines, edits) = drawn(&document);
            let upright = TextEdit {
                italic: false,
                ..text_edit_of(&lines, &edits, object).unwrap()
            };
            assert_eq!(upright.font, TextFont::AsRead, "{name} {handle:x}");
            let batch =
                plan_underlay_text_edit(&document.current(), id, &lines, object, upright).unwrap();
            document.apply_batch(&batch).unwrap();
            let (lines, edits) = drawn(&document);
            assert!(!face_of(&lines, handle).italic, "{name} {handle:x} drawn");
            assert!(
                !text_edit_of(&lines, &edits, object).unwrap().italic,
                "{name} {handle:x} card"
            );
        }
        let (_, edits) = drawn(&document);
        let written = write_edited_dxf(
            source.as_bytes(),
            DxfImportOptions::new(None),
            &read,
            &edits,
        )
        .unwrap()
        .dxf;
        let again = read_dxf_underlay(&written, DxfImportOptions::new(None))
            .unwrap()
            .lines;
        for handle in [0x30, 0x40] {
            assert_eq!(
                face_of(&again, handle),
                TextFace {
                    font: TextFont::AsRead,
                    bold: false,
                    italic: false
                },
                "{name} {handle:x} opened again"
            );
        }
    }
}

/// A text whose drawing sets it in a font file italic of its own (`ariali.ttf`), made
/// upright as read on its Text card, is drawn upright Arial, says so on its card and is
/// written upright: opened again it is upright Arial, not italic again from its file.
#[test]
fn texts_in_an_italic_font_file_made_upright_as_read_are_saved_upright() {
    let face_of = |lines: &UnderlayLines, handle| {
        let [text] = texts_of(lines, id_of(lines, handle)).try_into().unwrap();
        text.face
    };
    let upright_arial = TextFace {
        font: TextFont::Sans,
        bold: false,
        italic: false,
    };
    let source = DXF_2000
        .replace(
            "0\nENDTAB\n",
            "0\nSTYLE\n5\n12\n330\n3\n100\nAcDbSymbolTableRecord\n100\nAcDbTextStyleTableRecord\n\
             2\nARIAL_ITALIC\n70\n0\n40\n0\n41\n1\n50\n0\n71\n0\n42\n2.5\n3\nariali.ttf\n4\n\n\
             0\nENDTAB\n",
        )
        .replace("1\nWC\n", "1\nWC\n7\nARIAL_ITALIC\n")
        .replace("1\nd\n", "1\nd\n7\nARIAL_ITALIC\n");
    let read = read_dxf_underlay(source.as_bytes(), DxfImportOptions::new(None))
        .unwrap()
        .lines;
    let (mut document, id) = document_of(&read);
    let drawn = |document: &DocumentStore| {
        let underlay = document.current().underlay(id).unwrap().clone();
        (
            read.clone().edited(&underlay.edits, &underlay.layers),
            underlay.edits,
        )
    };
    for handle in [0x30, 0x40] {
        let face = face_of(&read, handle);
        assert_eq!(
            (face.font, face.italic),
            (TextFont::Sans, true),
            "{handle:x}"
        );
        let object = id_of(&read, handle);
        let (lines, edits) = drawn(&document);
        let upright = TextEdit {
            font: TextFont::AsRead,
            italic: false,
            ..text_edit_of(&lines, &edits, object).unwrap()
        };
        let batch =
            plan_underlay_text_edit(&document.current(), id, &lines, object, upright).unwrap();
        document.apply_batch(&batch).unwrap();
        let (lines, edits) = drawn(&document);
        assert_eq!(face_of(&lines, handle), upright_arial, "{handle:x} drawn");
        let card = text_edit_of(&lines, &edits, object).unwrap();
        assert_eq!(
            (card.font, card.bold, card.italic),
            (TextFont::Sans, false, false),
            "{handle:x} card"
        );
    }
    let (_, edits) = drawn(&document);
    let written = write_edited_dxf(
        source.as_bytes(),
        DxfImportOptions::new(None),
        &read,
        &edits,
    )
    .unwrap()
    .dxf;
    let again = read_dxf_underlay(&written, DxfImportOptions::new(None))
        .unwrap()
        .lines;
    for handle in [0x30, 0x40] {
        assert_eq!(
            face_of(&again, handle),
            upright_arial,
            "{handle:x} opened again"
        );
    }
}

#[test]
fn a_one_line_text_of_a_dxf_12_drawing_given_more_lines_is_refused() {
    let dxf_12 = "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1009\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
         0\nSECTION\n2\nENTITIES\n0\nTEXT\n8\nwalls\n10\n0\n20\n80\n40\n10\n1\nWC\n\
         0\nENDSEC\n0\nEOF\n";
    let more = edit("WC\nsprcha", 10.0, 0.0, TextFont::AsRead, false);
    let refused = written_with(dxf_12, &[(0, more)]).unwrap_err();
    assert!(
        matches!(
            refused,
            EditedDxfError::Refused(DxfEditRefusal::TextLinesInDxf12 { object: 0 })
        ),
        "{refused:?}"
    );
    // On one line it is written, leaning when italic in the drawing's font.
    let one = edit("WC sprcha", 10.0, 0.0, TextFont::AsRead, true);
    let text = trimmed(&written_with(dxf_12, &[(0, one)]).unwrap());
    assert!(text.contains("1\nWC sprcha\n50\n0\n51\n15\n"), "{text}");
}

/// Peťo k44420: the texts of a DWG legend all set in ISO 3098 and written back. An MTEXT
/// with a tab is taken, not refused; one keeping its letters keeps its heights (scaled with
/// it), underline, fractions and `%%C` but not its font switch; ⌀ is written as `%%c`, a
/// tab of new letters as `^I`.
#[test]
fn texts_set_in_iso_3098_keep_their_tabs_formatting_and_diameter_codes() {
    let source = "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$HANDSEED\n5\n100\n\
         9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
         0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nSTYLE\n5\n3\n100\nAcDbSymbolTable\n70\n1\n\
         0\nSTYLE\n5\n11\n330\n3\n100\nAcDbSymbolTableRecord\n100\nAcDbTextStyleTableRecord\n\
         2\nStandard\n70\n0\n40\n0\n41\n1\n50\n0\n71\n0\n42\n2.5\n3\ntxt\n4\n\n0\nENDTAB\n0\nENDSEC\n\
         0\nSECTION\n2\nENTITIES\n\
         0\nMTEXT\n5\n50\n100\nAcDbEntity\n8\nwalls\n100\nAcDbMText\n10\n0\n20\n0\n30\n0\n\
         40\n5\n71\n1\n72\n1\n1\n{\\fArial|b1;\\H2.5;\\LLEGENDA:}\\P\\S1/2;%%C20\n\
         0\nMTEXT\n5\n51\n100\nAcDbEntity\n8\nwalls\n100\nAcDbMText\n10\n0\n20\n50\n30\n0\n\
         40\n5\n71\n1\n72\n1\n1\n{\\fArial|b1;\\H2.5;\\LLEGENDA:}\\P\\S1/2;%%C20\n\
         0\nMTEXT\n5\n52\n100\nAcDbEntity\n8\nwalls\n100\nAcDbMText\n10\n0\n20\n100\n30\n0\n\
         40\n5\n71\n1\n72\n1\n1\nExistujuce\tsiete\n\
         0\nMTEXT\n5\n53\n100\nAcDbEntity\n8\nwalls\n100\nAcDbMText\n10\n0\n20\n150\n30\n0\n\
         40\n5\n71\n1\n72\n1\n1\nx\n\
         0\nTEXT\n5\n54\n100\nAcDbEntity\n8\nwalls\n100\nAcDbText\n10\n0\n20\n200\n40\n5\n\
         1\n%%C20 5%\n100\nAcDbText\n\
         0\nENDSEC\n0\nEOF\n";
    let legend = "LEGENDA:\n1/2\u{2300}20";
    let iso = |text: &str, height_mm| edit(text, height_mm, 0.0, TextFont::Technical, false);
    let written = written_with(
        source,
        &[
            (0x50, iso(legend, 5.0)),
            (0x51, iso(legend, 10.0)),
            (0x52, iso("Existujuce\tsiete", 5.0)),
            (0x53, iso("A\tB\n\u{2300}10", 5.0)),
            (0x54, iso("\u{2300}20 5%", 5.0)),
        ],
    )
    .unwrap();
    let text = trimmed(&written);
    for kept in [
        "1\n{\\H2.5;\\LLEGENDA:}\\P\\S1/2;%%C20\n7\nKECUP_ISO3098\n",
        "1\n{\\H5;\\LLEGENDA:}\\P\\S1/2;%%C20\n7\nKECUP_ISO3098\n",
        "1\nExistujuce\tsiete\n7\nKECUP_ISO3098\n",
        "1\nA^IB\\P%%c10\n7\nKECUP_ISO3098\n",
        "1\n%%c20 5%%%\n",
    ] {
        assert!(text.contains(kept), "{kept:?} in {text}");
    }

    // Read again, each has the letters it was given; a tab written `^I` reads as a space.
    let again = read_dxf_underlay(&written, DxfImportOptions::new(None))
        .unwrap()
        .lines;
    for (handle, letters) in [
        (0x50, legend),
        (0x51, legend),
        (0x52, "Existujuce\tsiete"),
        (0x53, "A B\n\u{2300}10"),
        (0x54, "\u{2300}20 5%"),
    ] {
        let [read] = texts_of(&again, id_of(&again, handle)).try_into().unwrap();
        assert_eq!(read.text, letters, "{handle:x}");
        assert_eq!(read.face.font, TextFont::Technical, "{handle:x}");
    }
}

/// Peťo k44420, point 4: every text of a drawing set in ISO 3098 at once, one Undo step,
/// those of its blocks and dimensions too. Drawn so and kept in the document; written back
/// as its text styles in `isocp.shx` (a TrueType family named by ACAD's data left out, a
/// shape style kept) and its MTEXTs, in blocks too, a dimension's own text and an attribute
/// of many lines without their font switches (capability review 1536).
#[test]
fn every_text_of_a_drawing_is_set_in_one_font_and_written_as_its_styles() {
    let source = "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$HANDSEED\n5\n100\n\
         9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
         0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nSTYLE\n5\n3\n100\nAcDbSymbolTable\n70\n3\n\
         0\nSTYLE\n5\n11\n330\n3\n100\nAcDbSymbolTableRecord\n100\nAcDbTextStyleTableRecord\n\
         2\nStandard\n70\n0\n40\n0\n41\n1\n50\n0\n71\n0\n42\n2.5\n3\ntxt\n4\n\n\
         0\nSTYLE\n5\n12\n330\n3\n100\nAcDbSymbolTableRecord\n100\nAcDbTextStyleTableRecord\n\
         2\nARIAL\n70\n0\n40\n0\n41\n1\n50\n0\n71\n0\n42\n2.5\n3\narial.ttf\n4\n\n\
         1001\nACAD\n1000\nArial\n1071\n34\n\
         0\nSTYLE\n5\n13\n330\n3\n100\nAcDbSymbolTableRecord\n100\nAcDbTextStyleTableRecord\n\
         2\n\n70\n1\n40\n0\n41\n1\n50\n0\n71\n0\n42\n2.5\n3\nltypeshp.shx\n4\n\n\
         0\nENDTAB\n0\nENDSEC\n\
         0\nSECTION\n2\nBLOCKS\n\
         0\nBLOCK\n5\n20\n100\nAcDbEntity\n8\n0\n100\nAcDbBlockBegin\n2\nLEGEND\n70\n0\n\
         10\n0\n20\n0\n30\n0\n3\nLEGEND\n1\n\n\
         0\nMTEXT\n5\n21\n100\nAcDbEntity\n8\nwalls\n100\nAcDbMText\n10\n0\n20\n0\n30\n0\n\
         40\n5\n71\n1\n72\n1\n1\n{\\fArial|b1;Popis}\n\
         0\nENDBLK\n5\n22\n100\nAcDbEntity\n8\n0\n100\nAcDbBlockEnd\n\
         0\nBLOCK\n5\n24\n100\nAcDbEntity\n8\n0\n100\nAcDbBlockBegin\n2\n*D1\n70\n1\n\
         10\n0\n20\n0\n30\n0\n3\n*D1\n1\n\n\
         0\nMTEXT\n5\n25\n100\nAcDbEntity\n8\n0\n100\nAcDbMText\n10\n1750\n20\n-900\n30\n0\n\
         40\n2.5\n71\n8\n72\n1\n1\n{\\fArial|b1;3500}\n\
         0\nENDBLK\n5\n26\n100\nAcDbEntity\n8\n0\n100\nAcDbBlockEnd\n\
         0\nENDSEC\n\
         0\nSECTION\n2\nENTITIES\n\
         0\nTEXT\n5\n30\n100\nAcDbEntity\n8\nwalls\n100\nAcDbText\n10\n0\n20\n80\n40\n10\n\
         1\nWC\n7\nARIAL\n100\nAcDbText\n\
         0\nTEXT\n5\n31\n100\nAcDbEntity\n8\nwalls\n100\nAcDbText\n10\n0\n20\n40\n40\n10\n\
         1\nLine\n100\nAcDbText\n\
         0\nMTEXT\n5\n40\n100\nAcDbEntity\n8\nwalls\n100\nAcDbMText\n10\n200\n20\n0\n30\n0\n\
         40\n5\n71\n1\n72\n1\n1\n{\\fArial|b1;\\H2.5;\\LNadpis}\n\
         0\nINSERT\n5\n60\n100\nAcDbEntity\n8\nwalls\n100\nAcDbBlockReference\n2\nLEGEND\n\
         10\n0\n20\n500\n30\n0\n\
         0\nDIMENSION\n5\n70\n100\nAcDbEntity\n8\nwalls\n100\nAcDbDimension\n2\n*D1\n\
         10\n3500\n20\n-1000\n30\n0\n11\n1750\n21\n-900\n31\n0\n70\n33\n\
         1\n{\\fArial|b1;<>}\n3\nStandard\n42\n3500\n\
         100\nAcDbAlignedDimension\n13\n0\n23\n0\n33\n0\n14\n3500\n24\n0\n34\n0\n\
         0\nINSERT\n5\n80\n100\nAcDbEntity\n8\nwalls\n66\n1\n100\nAcDbBlockReference\n\
         2\nLEGEND\n10\n0\n20\n900\n30\n0\n\
         0\nATTRIB\n5\n81\n330\n80\n100\nAcDbEntity\n8\nwalls\n100\nAcDbText\n\
         10\n0\n20\n900\n30\n0\n40\n5\n1\n{\\fArial|b1;Riadok\\PDruhy}\n7\nARIAL\n\
         100\nAcDbAttribute\n2\nPOZN\n70\n0\n101\nEmbedded Object\n\
         10\n0\n20\n900\n30\n0\n40\n5\n41\n100\n46\n0\n71\n1\n72\n5\n11\n1\n21\n0\n31\n0\n\
         1\n{\\fArial|b1;Riadok\\PDruhy}\n\
         0\nSEQEND\n5\n82\n330\n80\n100\nAcDbEntity\n8\nwalls\n\
         0\nENDSEC\n0\nEOF\n";
    let read = read_dxf_underlay(source.as_bytes(), DxfImportOptions::new(None))
        .unwrap()
        .lines;
    let (mut document, id) = document_of(&read);
    let drawn = |document: &DocumentStore| {
        let underlay = document.current().underlay(id).unwrap().clone();
        read.clone().edited(&underlay.edits, &underlay.layers)
    };
    // A text changed before takes the font as well.
    let arial = edit("WC", 10.0, 0.0, TextFont::Sans, false);
    let wc = id_of(&read, 0x30);
    let batch =
        plan_underlay_text_edit(&document.current(), id, &drawn(&document), wc, arial).unwrap();
    document.apply_batch(&batch).unwrap();
    let iso = DrawingFont {
        font: TextFont::Technical,
        bold: false,
    };
    let as_read = DrawingFont {
        font: TextFont::AsRead,
        bold: false,
    };
    assert!(plan_underlay_text_font(&document.current(), id, as_read).is_err());
    let batch = plan_underlay_text_font(&document.current(), id, iso).unwrap();
    document.apply_batch(&batch).unwrap();

    let faces = |lines: &UnderlayLines| {
        (lines.layers().iter())
            .flat_map(|layer| {
                layer
                    .texts()
                    .iter()
                    .map(|text| (text.text.clone(), text.face))
            })
            .collect::<Vec<_>>()
    };
    let now = faces(&drawn(&document));
    // The dimension's text and the attribute of many lines (capability review 1536) too.
    for shown in ["3500", "Riadok"] {
        assert!(
            (now.iter()).any(|(letters, _)| letters.contains(shown)),
            "{shown} in {now:?}"
        );
    }
    for (letters, face) in &now {
        assert_eq!(face.font, TextFont::Technical, "{letters}");
        assert!(!face.bold, "{letters}");
    }
    let edits = document.current().underlay(id).unwrap().edits.clone();
    assert_eq!(edits.retexted_objects[&wc].font, TextFont::Technical);

    // Kept in the document; one Undo step takes it back.
    let mut container = persistence::ContainerData::default();
    container.insert_blob(read.encode()).unwrap();
    let file = persistence::save_container(&document.current(), &container).unwrap();
    let opened = persistence::load(&file).unwrap();
    assert_eq!(opened.snapshot().underlay(id).unwrap().edits, edits);
    document.undo().unwrap();
    assert!((faces(&drawn(&document)).iter()).any(|(_, face)| face.font != TextFont::Technical));
    document.redo().unwrap();

    let written = write_edited_dxf(
        source.as_bytes(),
        DxfImportOptions::new(None),
        &read,
        &edits,
    )
    .unwrap()
    .dxf;
    let text = trimmed(&written);
    for kept in [
        "2\nStandard\n70\n0\n40\n0\n41\n1\n50\n0\n71\n0\n42\n2.5\n3\nisocp.shx\n4\n\n0\nSTYLE\n",
        "2\nARIAL\n70\n0\n40\n0\n41\n1\n50\n0\n71\n0\n42\n2.5\n3\nisocp.shx\n4\n\n0\nSTYLE\n",
        "3\nltypeshp.shx\n",
        "1\n{\\H2.5;\\LNadpis}\n",
        "1\n{Popis}\n",
        "1\nWC\n50\n0\n7\nKECUP_ISO3098\n",
    ] {
        assert!(text.contains(kept), "{kept:?} in {text}");
    }
    assert!(!text.contains("1001\nACAD"), "{text}");
    // No font switch is left: not in the dimension's own text, its block's MTEXT, or the
    // attribute of many lines, its value and the MTEXT it embeds.
    assert!(!text.contains("\\f"), "{text}");
    for kept in [
        "1\n{<>}\n3\nStandard\n",
        "1\n{3500}\n",
        "1\n{Riadok\\PDruhy}\n7\nARIAL\n",
        "101\nEmbedded Object\n",
    ] {
        assert!(text.contains(kept), "{kept:?} in {text}");
    }
    assert_eq!(text.matches("1\n{Riadok\\PDruhy}\n").count(), 2, "{text}");

    // Read again, every text is in ISO 3098, the dimension's and the attribute's too.
    let again = faces(
        &read_dxf_underlay(&written, DxfImportOptions::new(None))
            .unwrap()
            .lines,
    );
    for shown in ["3500", "Riadok"] {
        assert!(
            (again.iter()).any(|(letters, _)| letters.contains(shown)),
            "{shown}"
        );
    }
    for (letters, face) in again {
        assert_eq!(face.font, TextFont::Technical, "{letters}");
    }
}
