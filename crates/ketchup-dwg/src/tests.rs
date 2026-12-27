use std::io::Cursor;

use acadrust::types::Vector3;
use acadrust::{Arc, CadDocument, Circle, DxfReader, DxfWriter, EntityType, Line};

use super::*;

/// A drawing of two lines, a circle and an arc, as acadrust's DXF text.
fn drawing_dxf() -> Vec<u8> {
    let mut document = CadDocument::new();
    for entity in [
        EntityType::Line(Line::from_coords(0.0, 0.0, 0.0, 600.0, 0.0, 0.0)),
        EntityType::Line(Line::from_coords(600.0, 0.0, 0.0, 600.0, 400.0, 0.0)),
        EntityType::Circle(Circle::from_coords(300.0, 200.0, 0.0, 17.5)),
        EntityType::Arc(Arc::from_coords(0.0, 400.0, 0.0, 42.25, 0.0, 90.0)),
    ] {
        document.add_entity(entity).expect("the entity is added");
    }
    DxfWriter::new(&document)
        .write_to_vec()
        .expect("the drawing is written")
}

/// Kind and radius (0 for a line) of every entity of a DXF text, in drawing order.
fn entities(dxf: &[u8]) -> Vec<(&'static str, f64)> {
    let document = DxfReader::from_reader(Cursor::new(dxf.to_vec()))
        .and_then(DxfReader::read)
        .expect("the DXF reads");
    document
        .entities()
        .map(|entity| match entity {
            EntityType::Line(_) => ("LINE", 0.0),
            EntityType::Circle(circle) => ("CIRCLE", circle.radius),
            EntityType::Arc(arc) => ("ARC", arc.radius),
            _ => ("OTHER", 0.0),
        })
        .collect()
}

#[test]
fn an_arc_on_an_undeclared_dxf_layer_keeps_its_layer_in_dwg() {
    let dxf = concat!(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1027\n0\nENDSEC\n",
        "0\nSECTION\n2\nENTITIES\n0\nARC\n5\nA3\n8\nrim\n62\n1\n370\n50\n6\nCONTINUOUS\n",
        "10\n150\n20\n100\n40\n50\n50\n90\n51\n270\n0\nENDSEC\n0\nEOF\n",
    );
    let input = read_dxf(dxf.as_bytes()).unwrap();
    let arc = input.entities().next().unwrap();
    assert_eq!(arc.common().layer, "rim");
    assert!(input.layers.contains("rim"));
    let bytes = dxf_to_dwg(dxf.as_bytes()).unwrap();
    let output =
        DwgReader::from_stream_with_options(Cursor::new(bytes), DwgReadOptions::failsafe())
            .read_with_stats()
            .unwrap()
            .document;
    let arc = output.entities().next().unwrap();
    assert_ne!(
        arc.common().layer_handle,
        Some(output.layers.get("0").unwrap().handle)
    );
    assert_eq!(arc.common().layer, "rim");
    assert_eq!(
        arc.common().layer_handle,
        Some(output.layers.get("rim").unwrap().handle)
    );
}

#[test]
fn a_dxf_drawing_written_as_dwg_reads_back_with_the_same_lines_circle_and_arc() {
    let dxf = drawing_dxf();
    let dwg = dxf_to_dwg(&dxf).expect("the drawing is written as DWG");
    assert!(dwg.starts_with(WRITTEN_VERSION.as_bytes()));

    let read = dwg_to_dxf(&dwg, 64 * 1024 * 1024).expect("the DWG reads");
    assert_eq!(read.version, WRITTEN_VERSION);
    assert!(read.skipped.is_empty(), "{:?}", read.skipped);
    assert_eq!(
        entities(&read.dxf),
        [
            ("LINE", 0.0),
            ("LINE", 0.0),
            ("CIRCLE", 17.5),
            ("ARC", 42.25)
        ]
    );
}

/// The shape of a drawing sheet's DXF (review 2026-10-17 F-3): ASCII R12, the
/// KETCHUP id at the end of each entity and a character outside ASCII as its
/// `\U+XXXX` escape.
const R12_SHEET: &str = "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1009\n9\n$DWGCODEPAGE\n3\nANSI_1252\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nAPPID\n70\n1\n0\nAPPID\n2\nKETCHUP\n70\n0\n0\nENDTAB\n0\nENDSEC\n\
0\nSECTION\n2\nENTITIES\n\
0\nLINE\n8\nVISIBLE\n6\nCONTINUOUS\n10\n20\n20\n10\n30\n0\n11\n410\n21\n10\n31\n0\n1001\nKETCHUP\n1000\nsheet-border-0\n\
0\nTEXT\n8\nANNOTATION\n10\n30\n20\n60\n30\n0\n40\n3.5\n1\nKe\\U+010Dup \\U+230010 \\U+00B10.2 mm\n1001\nKETCHUP\n1000\ntitle-block/author\n\
0\nENDSEC\n0\nEOF\n";

#[test]
fn an_r12_sheet_written_as_dwg_keeps_its_line_and_its_text_with_the_escaped_characters() {
    let dwg = dxf_to_dwg(R12_SHEET.as_bytes()).expect("the R12 sheet is written as DWG");
    let read = dwg_to_dxf(&dwg, 64 * 1024 * 1024).expect("the DWG reads");
    let document = DxfReader::from_reader(Cursor::new(read.dxf))
        .and_then(DxfReader::read)
        .expect("the DXF of the DWG reads");
    let entities = document.entities().collect::<Vec<_>>();
    let [EntityType::Line(line), EntityType::Text(text)] = entities.as_slice() else {
        panic!("a line and a text: {entities:?}");
    };
    assert_eq!(line.start, Vector3::new(20.0, 10.0, 0.0));
    assert_eq!(line.end, Vector3::new(410.0, 10.0, 0.0));
    assert_eq!(text.value, "Kečup ⌀10 ±0.2 mm");
    assert_eq!(text.insertion_point, Vector3::new(30.0, 60.0, 0.0));
}

/// R1223og-AN-12: the style a dimension is drawn in, kept with its entity as Kečup writes it,
/// is in the DWG too, so AutoCAD draws the dimension the same after an edit.
#[test]
fn a_dimension_written_as_dwg_keeps_the_style_it_is_drawn_in() {
    let style = [
        (3, "1000", ""),
        (40, "1040", "1"),
        (140, "1040", "125"),
        (144, "1040", "50"),
        (278, "1070", "44"),
        (342, "1005", "0"),
    ];
    let pairs = (style.iter())
        .map(|(variable, code, value)| format!("1070\n{variable}\n{code}\n{value}\n"))
        .collect::<String>();
    let dxf = format!(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
         0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nAPPID\n5\n9\n70\n1\n0\nAPPID\n5\n12\n\
         100\nAcDbSymbolTableRecord\n100\nAcDbRegAppTableRecord\n2\nACAD\n70\n0\n\
         0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n\
         0\nDIMENSION\n5\n40\n100\nAcDbEntity\n8\n0\n100\nAcDbDimension\n10\n20\n20\n-10\n\
         30\n0\n11\n10\n21\n-8\n31\n0\n70\n160\n3\nStandard\n42\n20\n\
         100\nAcDbAlignedDimension\n13\n0\n23\n0\n33\n0\n14\n20\n24\n0\n34\n0\n50\n0\n\
         100\nAcDbRotatedDimension\n1001\nACAD\n1000\nDSTYLE\n1002\n{{\n{pairs}1002\n}}\n\
         0\nENDSEC\n0\nEOF\n"
    );
    let dwg = dxf_to_dwg(dxf.as_bytes()).expect("the dimension is written as DWG");
    let read = dwg_to_dxf(&dwg, 64 * 1024 * 1024).expect("the DWG reads");
    let read = String::from_utf8(read.dxf).unwrap();
    let mut lines = read.lines().map(str::trim).skip_while(|l| *l != "DSTYLE");
    assert_eq!((lines.next(), lines.nth(1)), (Some("DSTYLE"), Some("{")));
    for (variable, code, value) in style {
        assert_eq!(lines.nth(1), Some(variable.to_string().as_str()));
        assert_eq!(lines.next(), Some(code), "{variable}");
        let written = lines.next().unwrap();
        let number = |text: &str| text.parse::<f64>().ok();
        assert_eq!(number(written), number(value), "{variable}: {written}");
    }
}

/// Review 2026-11-25 og DXF-1003: a drawing in millimetres that does not say it is metric
/// (the R12 plan export has `$INSUNITS` 4 only) was written as DWG with `MEASUREMENT` 0, so
/// line types and hatch patterns loaded later came from the inch `acad.lin` / `acad.pat`.
/// A `$MEASUREMENT` the drawing gives, and a drawing in inches, keep theirs.
#[test]
fn a_drawing_in_millimetres_is_written_as_a_metric_dwg() {
    let measurement = |dxf: &str| {
        let dwg = dxf_to_dwg(dxf.as_bytes()).expect("written as DWG");
        let read = dwg_to_dxf(&dwg, 64 * 1024 * 1024).expect("the DWG reads");
        DxfReader::from_reader(Cursor::new(read.dxf))
            .and_then(DxfReader::read)
            .expect("the DXF of the DWG reads")
            .header
            .measurement
    };
    assert_eq!(measurement(R12_SHEET), 1, "millimetres");
    let inches = R12_SHEET.replace("$INSUNITS\n70\n4\n", "$INSUNITS\n70\n1\n");
    assert_eq!(measurement(&inches), 0, "inches");
    let said = R12_SHEET.replace(
        "$INSUNITS\n70\n4\n",
        "$INSUNITS\n70\n4\n9\n$MEASUREMENT\n70\n0\n",
    );
    assert_eq!(measurement(&said), 0, "the drawing's own");
}

/// Review 2026-10-31 P3: an MTEXT without a reference width (group 41) was written into
/// the DWG with acadrust's default width 10, so its text wrapped after every word. It
/// stays unwrapped (width 0); a width the drawing gives is kept.
#[test]
fn an_mtext_without_a_width_is_not_wrapped_in_the_dwg() {
    let dxf = "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
0\nSECTION\n2\nENTITIES\n\
0\nMTEXT\n5\n2A\n100\nAcDbEntity\n8\n0\n100\nAcDbMText\n10\n0\n20\n0\n30\n0\n40\n250\n1\nRoom 1.02 Kitchen\n\
0\nMTEXT\n5\n2B\n100\nAcDbEntity\n8\n0\n100\nAcDbMText\n10\n0\n20\n1000\n30\n0\n40\n250\n41\n500\n1\nWrapped\n\
0\nENDSEC\n0\nEOF\n";
    for dwg in [
        dxf_to_dwg(dxf.as_bytes()).expect("written as DWG"),
        dxf_to_dwg_leaving_out_custom_records(dxf.as_bytes())
            .expect("written as DWG")
            .dwg,
    ] {
        let read = dwg_to_dxf(&dwg, 64 * 1024 * 1024).expect("the DWG reads");
        let document = DxfReader::from_reader(Cursor::new(read.dxf))
            .and_then(DxfReader::read)
            .expect("the DXF of the DWG reads");
        let widths = document
            .entities()
            .filter_map(|entity| match entity {
                EntityType::MText(text) => Some((text.value.clone(), text.rectangle_width)),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            widths,
            [
                ("Room 1.02 Kitchen".to_owned(), 0.0),
                ("Wrapped".to_owned(), 500.0)
            ]
        );
    }
}

#[test]
fn a_dwg_whose_dxf_text_outgrows_the_limit_stops_at_the_limit() {
    let dwg = dxf_to_dwg(&drawing_dxf()).expect("the drawing is written as DWG");
    let error = dwg_to_dxf(&dwg, 1000).expect_err("the DXF text is over the limit");
    assert!(matches!(error, DwgError::DxfTooLarge { limit: 1000 }));
}

/// Names of the sections of a DXF text with the number of pairs inside each.
fn sections(dxf: &str) -> Vec<(String, usize)> {
    let lines: Vec<&str> = dxf.lines().map(str::trim).collect();
    let mut sections = Vec::new();
    let mut index = 0;
    while index + 3 < lines.len() {
        if lines[index] == "0" && lines[index + 1] == "SECTION" {
            let name = lines[index + 3].to_owned();
            let start = index + 4;
            let mut end = start;
            while !(lines[end] == "0" && lines[end + 1] == "ENDSEC") {
                end += 2;
            }
            sections.push((name, (end - start) / 2));
            index = end + 2;
        } else {
            index += 2;
        }
    }
    sections
}

#[test]
fn the_dxf_of_a_dwg_keeps_what_the_import_reads_and_writes_the_rest_empty() {
    let dwg = dxf_to_dwg(&drawing_dxf()).expect("the drawing is written as DWG");
    let mut whole = SectionWriter::new(usize::MAX);
    let document =
        DwgReader::from_stream_with_options(Cursor::new(&dwg), DwgReadOptions::failsafe())
            .read_with_stats()
            .expect("the DWG reads")
            .document;
    let whole_dxf = DxfWriter::new(&document).write_to_vec().expect("written");
    // Written a byte at a time, the pairs are still found across the writes.
    for byte in &whole_dxf {
        whole.write_all(std::slice::from_ref(byte)).expect("kept");
    }
    let kept = whole.finish().expect("under the limit");
    let read = dwg_to_dxf(&dwg, usize::MAX).expect("the DWG reads");
    assert_eq!(read.dxf, kept);

    let all = sections(&String::from_utf8(whole_dxf.clone()).unwrap());
    let written = sections(&String::from_utf8(read.dxf.clone()).unwrap());
    assert_eq!(
        written.iter().map(|(name, _)| name).collect::<Vec<_>>(),
        all.iter().map(|(name, _)| name).collect::<Vec<_>>(),
        "every section is still there"
    );
    for ((name, pairs), (_, all_pairs)) in written.iter().zip(&all) {
        if name == "TABLES" {
            assert!(
                0 < *pairs && pairs < all_pairs,
                "{name} keeps layers and linetypes"
            );
        } else if DXF_SECTIONS_KEPT.contains(&name.as_str()) {
            assert_eq!(pairs, all_pairs, "{name} is kept whole");
        } else {
            assert_eq!(*pairs, 0, "{name} is written empty");
        }
    }
    assert!(
        all.iter()
            .any(|(name, pairs)| name == "OBJECTS" && *pairs > 0)
    );
    assert!(
        read.dxf.len() * 2 < whole_dxf.len(),
        "{} of {}",
        read.dxf.len(),
        whole_dxf.len()
    );
    assert_eq!(entities(&read.dxf).len(), 4);
}

/// Review 2026-10-29 CD-60: the DXF of a drawing written back is the whole drawing, every
/// section and table, and still stops at the limit.
#[test]
fn the_whole_dxf_of_a_dwg_is_every_section_and_still_stops_at_the_limit() {
    let dwg = testing::styled_drawing_dwg();
    let document =
        DwgReader::from_stream_with_options(Cursor::new(&dwg), DwgReadOptions::failsafe())
            .read()
            .expect("the DWG reads");
    let whole = DxfWriter::new(&document).write_to_vec().expect("written");
    let read = dwg_to_whole_dxf(&dwg, usize::MAX).expect("the DWG reads");
    assert_eq!(read.dxf, whole);
    assert!(read.skipped.is_empty(), "{:?}", read.skipped);
    assert!(dwg_to_dxf(&dwg, usize::MAX).unwrap().dxf.len() < whole.len());

    let error = dwg_to_whole_dxf(&dwg, whole.len() - 1).expect_err("one byte over the limit");
    assert!(matches!(error, DwgError::DxfTooLarge { .. }), "{error:?}");
}

/// Review DR-4: tables and objects that the import does not read no longer count
/// against the DXF limit, so a drawing of one line in a file with many text styles reads.
#[test]
fn tables_and_objects_the_import_does_not_read_do_not_count_against_the_limit() {
    let mut document = CadDocument::new();
    for index in 0..500 {
        document
            .text_styles
            .add(acadrust::tables::TextStyle::new(format!("style-{index}")))
            .expect("the text style is added");
    }
    document
        .add_entity(EntityType::Line(Line::from_coords(
            0.0, 0.0, 0.0, 10.0, 0.0, 0.0,
        )))
        .expect("the line is added");
    let dxf = DxfWriter::new(&document).write_to_vec().expect("written");
    let dwg = dxf_to_dwg(&dxf).expect("the drawing is written as DWG");
    let whole = DwgReader::from_stream_with_options(Cursor::new(&dwg), DwgReadOptions::failsafe())
        .read()
        .map(|document| DxfWriter::new(&document).write_to_vec().expect("written"))
        .expect("the DWG reads");
    let limit = whole.len() / 2;

    let read = dwg_to_dxf(&dwg, limit).expect("the kept sections fit the limit");
    assert!(
        read.dxf.len() < limit,
        "{} of {}",
        read.dxf.len(),
        whole.len()
    );
    assert_eq!(entities(&read.dxf), [("LINE", 0.0)]);
}

/// `drawing_dxf()` with an entity and an object of a class acadrust does not know: an
/// application's own records, which a DXF has no DWG data for.
fn drawing_with_custom_records_dxf() -> String {
    let dxf = String::from_utf8(drawing_dxf()).expect("acadrust writes UTF-8");
    let entities = dxf.find("ENTITIES").expect("an ENTITIES section");
    let end = entities + dxf[entities..].find("ENDSEC").expect("its end");
    let end = dxf[..end].rfind("  0").expect("the 0 of ENDSEC");
    let objects = dxf.find("OBJECTS").expect("an OBJECTS section");
    let objects_end = objects + dxf[objects..].find("ENDSEC").expect("its end");
    let objects_end = dxf[..objects_end].rfind("  0").expect("the 0 of ENDSEC");
    format!(
        "{}  0\nACME_WIDGET\n  5\nFF0\n100\nAcDbEntity\n  8\n0\n100\nAcmeWidget\n 10\n1.0\n 20\n2.0\n 30\n0.0\n{}  0\nACME_SETTINGS\n  5\nFF1\n100\nAcmeSettings\n 90\n7\n{}",
        &dxf[..end],
        &dxf[end..objects_end],
        &dxf[objects_end..]
    )
}

/// CD-71: an entity or object of an application's own class, which acadrust cannot encode
/// without DWG data of its own, is left out of the DWG and named, and the rest of the
/// drawing is written; before, one such record refused the whole file.
#[test]
fn a_custom_entity_or_object_is_left_out_of_the_dwg_and_named() {
    let dxf = drawing_with_custom_records_dxf();
    assert!(
        dxf_to_dwg(dxf.as_bytes()).is_err(),
        "the strict conversion still refuses it"
    );
    let written = dxf_to_dwg_leaving_out_custom_records(dxf.as_bytes())
        .expect("the drawing is written without its custom records");
    assert_eq!(
        written.left_out,
        [
            SkippedRecords {
                record_type: String::from("ACME_SETTINGS"),
                count: 1
            },
            SkippedRecords {
                record_type: String::from("ACME_WIDGET"),
                count: 1
            },
        ]
    );
    let read = dwg_to_dxf(&written.dwg, 64 * 1024 * 1024).expect("the DWG reads");
    assert!(read.skipped.is_empty(), "{:?}", read.skipped);
    assert_eq!(
        entities(&read.dxf),
        [
            ("LINE", 0.0),
            ("LINE", 0.0),
            ("CIRCLE", 17.5),
            ("ARC", 42.25)
        ]
    );
}

/// A section the file declares larger than [`MAX_SECTION_EXPANSION`] times the file is refused
/// with its name before the reader allocates it, where the read would abort the process
/// (review 2026-11-26 ac, R1126ac-DWG-1).
#[test]
fn a_section_declared_past_what_the_file_can_hold_is_refused_before_it_is_read() {
    let dwg = dxf_to_dwg(&drawing_dxf()).expect("the drawing is written as DWG");
    let hostile = testing::with_declared_header_section(&dwg, 300 << 30);
    let error = dwg_to_dxf(&hostile, usize::MAX).expect_err("300 GiB in a few kilobytes");
    let DwgError::SectionTooLarge {
        section,
        declared,
        file_bytes,
    } = &error
    else {
        panic!("{error:?}");
    };
    assert_eq!(section, "AcDb:Header");
    assert_eq!((*declared, *file_bytes), (300 << 30, hostile.len()));
    assert!(error.to_string().contains("AcDb:Header"), "{error}");

    // The limit itself is not refused on size: the read goes on and fails as it would.
    let length = u64::try_from(testing::with_declared_header_section(&dwg, 0).len())
        .expect("a test file length fits u64");
    let at_limit = testing::with_declared_header_section(&dwg, length * MAX_SECTION_EXPANSION);
    let past = testing::with_declared_header_section(&dwg, length * MAX_SECTION_EXPANSION + 1);
    assert!(matches!(
        dwg_to_dxf(&past, usize::MAX),
        Err(DwgError::SectionTooLarge { .. })
    ));
    let read = dwg_to_dxf(&at_limit, usize::MAX);
    assert!(
        !matches!(read, Err(DwgError::SectionTooLarge { .. })),
        "{read:?}"
    );
}

#[test]
fn bytes_that_are_not_a_dwg_file_are_a_named_error() {
    let error = dwg_to_dxf(b"AC1032 is only the magic of a DWG file", usize::MAX)
        .expect_err("the bytes are not a DWG file");
    assert!(
        matches!(
            error,
            DwgError::NothingRead { .. }
                | DwgError::Library {
                    stage: Stage::ReadDwg,
                    ..
                }
        ),
        "{error:?}"
    );
}

#[test]
fn a_panic_inside_acadrust_becomes_a_named_error_with_its_message() {
    let error = guarded(Stage::WriteDwg, || -> Result<(), DxfError> {
        panic!("record {} has no owner", 7)
    })
    .expect_err("the panic is caught");
    assert!(matches!(
        &error,
        DwgError::Panicked { stage: Stage::WriteDwg, message } if message == "record 7 has no owner"
    ));
    assert_eq!(
        error.to_string(),
        "acadrust panicked writing the DWG file: record 7 has no owner"
    );
}

/// Review 2026-11-10 UL-400 (capability review 733): a DWG before 2007 is converted to DXF
/// text of its own version in its own code page, not UTF-8, so an underlay revision saved
/// as DWG 2004 reads in the code page it inherits exactly as a DXF 2000 revision does.
#[test]
fn a_dwg_before_2007_converts_to_dxf_text_of_its_version_in_its_code_page() {
    let mut document = CadDocument::new();
    document.version = DxfVersion::AC1018;
    document.header.code_page = String::from("ANSI_1250");
    document
        .add_entity(EntityType::Text(acadrust::Text::with_value(
            "Šachta š",
            Vector3::new(0.0, 0.0, 0.0),
        )))
        .expect("the text is added");
    let dwg = DwgWriter::write_to_vec(&document).expect("a DWG 2004 is written");

    let drawing = dwg_to_dxf(&dwg, usize::MAX).expect("the DWG converts");
    assert_eq!(drawing.version, "AC1018");
    // acadrust ends its lines with CR LF.
    let text = String::from_utf8_lossy(&drawing.dxf).replace('\r', "");
    assert!(text.contains("$ACADVER\n  1\nAC1018"), "{text}");
    assert!(text.contains("$DWGCODEPAGE\n  3\nANSI_1250"), "{text}");
    // Windows-1250: Š 0x8A, š 0x9A; the UTF-8 reading would be C5 A0 and C5 A1.
    let note = b"\x8Aachta \x9A";
    assert!(
        drawing.dxf.windows(note.len()).any(|bytes| bytes == note),
        "{text}"
    );
    assert!(std::str::from_utf8(&drawing.dxf).is_err());
}
