//! A layer name holding a character that cannot be read: a byte the drawing's code page
//! leaves undefined, or a control character. The drawing opens, the layer keeps a visible
//! name of its own, and the report names it.
use ketchup_model::graph::sha256_bytes;
use ketchup_model::import::{
    DxfCodePage, DxfImportOptions, inspect_dxf, read_dxf_underlay, write_edited_dxf,
};
use ketchup_model::persistence::{self, LoadOutcome};
use ketchup_model::underlay::drawn::{AddedObject, DrawnShape};
use ketchup_model::underlay::edits::UnderlayEdits;
use ketchup_model::underlay::{UnderlayLines, plan_underlay};

/// A drawing of DXF version `version` with a square on each layer of `layers`, given as
/// bytes.
fn drawing(version: &str, code_page: &str, layers: &[&[u8]]) -> Vec<u8> {
    let mut source = format!(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\n{version}\n9\n$DWGCODEPAGE\n3\n{code_page}\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n"
    )
    .into_bytes();
    for (index, layer) in layers.iter().enumerate() {
        let x = index * 20;
        let x2 = x + 10;
        source.extend_from_slice(b"0\nLWPOLYLINE\n8\n");
        source.extend_from_slice(layer);
        source.extend_from_slice(
            format!("\n90\n4\n70\n1\n10\n{x}\n20\n0\n10\n{x2}\n20\n0\n10\n{x2}\n20\n10\n10\n{x}\n20\n10\n")
                .as_bytes(),
        );
    }
    source.extend_from_slice(b"0\nENDSEC\n0\nEOF\n");
    source
}

/// Read in Windows-1252, as its header says, whatever the bytes vote for: 1250 reads 0x9D
/// as „ť“.
fn western() -> DxfImportOptions {
    DxfImportOptions::new(None).with_code_page(DxfCodePage::parse("ANSI_1252"))
}

fn unreadable(diagnostics: &[ketchup_model::import::ImportDiagnostic]) -> Vec<String> {
    diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.code() == "dxf.layer-name-unreadable")
        .filter_map(|diagnostic| diagnostic.subject().map(str::to_owned))
        .collect()
}

/// One byte Windows-1252 leaves undefined (0x9D, 0x81) in a layer name refused the whole
/// drawing as malformed (its entities left out as unreadable, so nothing was left). It
/// opens: the byte reads as U+FFFD and its code in hex, so two names that differ only
/// there stay two layers, each entity stays on its own, and the report names each layer
/// so renamed.
#[test]
fn a_layer_name_with_a_byte_its_code_page_leaves_undefined_opens_under_a_visible_name() {
    let source = drawing("AC1015", "ANSI_1252", &[b"Wall\x9D"]);
    let parsed = inspect_dxf(&source, western())
        .unwrap_or_else(|error| panic!("the drawing opens: {error}"));
    assert_eq!(parsed.layers(), ["Wall\u{FFFD}9D"]);
    assert_eq!(parsed.profiles().len(), 1);

    let source = drawing("AC1015", "ANSI_1252", &[b"Wall\x9D", b"Wall\x81", b"Floor"]);
    let parsed = inspect_dxf(&source, western())
        .unwrap_or_else(|error| panic!("the drawing opens: {error}"));
    assert_eq!(
        parsed.layers(),
        ["Floor", "Wall\u{FFFD}81", "Wall\u{FFFD}9D"]
    );
    let mut on_layers = parsed
        .profiles()
        .iter()
        .map(|profile| {
            (
                profile.layer().to_owned(),
                profile.segments()[0].start_mm()[0],
            )
        })
        .collect::<Vec<_>>();
    on_layers.sort_by(|a, b| a.1.total_cmp(&b.1));
    assert_eq!(
        on_layers,
        [
            ("Wall\u{FFFD}9D".to_owned(), 0.0),
            ("Wall\u{FFFD}81".to_owned(), 20.0),
            ("Floor".to_owned(), 40.0),
        ]
    );
    assert_eq!(
        unreadable(parsed.diagnostics()),
        ["Wall\u{FFFD}81", "Wall\u{FFFD}9D"]
    );

    // The drawing's own limit of 255 characters counts the byte as the one character it
    // is, not as the three it is shown in.
    let long = [b"A".repeat(254), b"\x9D".to_vec()].concat();
    let source = drawing("AC1015", "ANSI_1252", &[&long, b"Floor"]);
    let parsed = inspect_dxf(&source, western())
        .unwrap_or_else(|error| panic!("the drawing opens: {error}"));
    let shown = format!("{}\u{FFFD}9D", "A".repeat(254));
    assert_eq!(parsed.layers(), [shown.as_str(), "Floor"]);
    assert_eq!(parsed.profiles().len(), 2);

    // Without a code page given, a byte both Windows-1252 and Windows-1250 leave undefined
    // is read so too.
    let source = drawing("AC1015", "ANSI_1252", &[b"Wall\x81", b"Floor"]);
    let parsed = inspect_dxf(&source, DxfImportOptions::new(None))
        .unwrap_or_else(|error| panic!("the drawing opens: {error}"));
    assert_eq!(parsed.layers(), ["Floor", "Wall\u{FFFD}81"]);
    assert_eq!(parsed.profiles().len(), 2);
    assert_eq!(unreadable(parsed.diagnostics()), ["Wall\u{FFFD}81"]);

    // A control character a UTF-8 drawing writes, or one an escape names, is shown so too
    // and never reaches a name.
    let source = drawing("AC1021", "ANSI_1252", &[b"Tab\there", b"Nul\\U+0000"]);
    let parsed = inspect_dxf(&source, DxfImportOptions::new(None))
        .unwrap_or_else(|error| panic!("the drawing opens: {error}"));
    assert_eq!(parsed.layers(), ["Nul\u{FFFD}00", "Tab\u{FFFD}09here"]);
    assert_eq!(
        unreadable(parsed.diagnostics()),
        ["Nul\u{FFFD}00", "Tab\u{FFFD}09here"]
    );
}

/// The renamed layer of an underlay is saved and opened again under the same name, with
/// its lines.
#[test]
fn an_underlay_layer_renamed_so_keeps_its_name_when_saved_and_opened_again() {
    let source = drawing("AC1015", "ANSI_1252", &[b"Wall\x9D", b"Floor"]);
    let underlay = read_dxf_underlay(&source, western())
        .unwrap_or_else(|error| panic!("the drawing opens: {error}"));
    assert_eq!(underlay.layers, ["Wall\u{FFFD}9D", "Floor"]);
    assert_eq!(unreadable(&underlay.diagnostics), ["Wall\u{FFFD}9D"]);
    let wall = underlay.lines.layers()[0].polylines().collect::<Vec<_>>();
    assert_eq!(wall.len(), 1);
    assert_eq!(wall[0][0], [0.0, 0.0]);

    let bytes = underlay.lines.encode();
    let mut document = ketchup_model::document::DocumentStore::new();
    let (batch, id) = plan_underlay(
        &document.current(),
        "Plan",
        &underlay.layers,
        &underlay.hidden_layers,
        sha256_bytes(&bytes),
        [0.0; 2],
        None,
    )
    .unwrap();
    document.apply_batch(&batch).unwrap();
    let mut container = persistence::ContainerData::default();
    container.insert_blob(bytes).unwrap();
    let saved = persistence::save_container(&document.current(), &container).unwrap();
    let LoadOutcome::Editable {
        document: opened,
        container_data,
        ..
    } = persistence::load(&saved).unwrap_or_else(|error| panic!("{error}"))
    else {
        panic!("the saved document is editable")
    };
    let reopened = opened.current().underlay(id).unwrap().clone();
    let names = reopened
        .layers
        .iter()
        .map(|layer| layer.name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(names, ["Wall\u{FFFD}9D", "Floor"]);
    let blob = &container_data.blobs()[&reopened.lines_blob()];
    let lines = UnderlayLines::decode(blob, names.len()).unwrap();
    assert_eq!(lines.layers()[0].polylines().collect::<Vec<_>>(), wall);
}

/// A line drawn on the renamed layer is written back on the layer the drawing names, in
/// its own bytes, not on a new layer of the name Kečup shows.
#[test]
fn a_line_drawn_on_a_renamed_layer_is_written_on_the_drawings_own_layer() {
    let source = drawing("AC1015", "ANSI_1252", &[b"Wall\x9D", b"Floor"]);
    let underlay = read_dxf_underlay(&source, western()).unwrap();
    let mut edits = UnderlayEdits::default();
    edits.added.push(AddedObject::Drawn {
        layer: "Wall\u{FFFD}9D".to_owned(),
        shape: DrawnShape::Polyline {
            points_mm: vec![[0.0, -100.0], [50.0, -100.0]],
            closed: false,
        },
    });
    let written = write_edited_dxf(&source, western(), &underlay.lines, &edits)
        .unwrap_or_else(|error| panic!("{error}"))
        .dxf;
    let on_wall = written
        .windows(b"\nWall\x9D\n".len())
        .filter(|window| *window == b"\nWall\x9D\n")
        .count();
    assert_eq!(on_wall, 2, "{}", String::from_utf8_lossy(&written));
    let reread = read_dxf_underlay(&written, western()).unwrap();
    assert_eq!(reread.layers, ["Wall\u{FFFD}9D", "Floor"]);
    assert_eq!(reread.lines.layers()[0].polylines().count(), 2);
}

/// The layer table names the layer as its entities do, so the renamed layer keeps the
/// color it is drawn in and stays turned off where the drawing's author turned it off.
#[test]
fn a_renamed_layer_keeps_its_color_and_visibility_from_the_layer_table() {
    let entities = drawing("AC1015", "ANSI_1252", &[b"Wall\x9D", b"Floor"]);
    let at = entities
        .windows(b"0\nSECTION\n2\nENTITIES\n".len())
        .position(|window| window == b"0\nSECTION\n2\nENTITIES\n")
        .unwrap();
    let mut source = entities[..at].to_vec();
    // Red and turned off (a negative color).
    source.extend_from_slice(
        b"0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n0\nLAYER\n2\nWall\x9D\n70\n0\n62\n-1\n0\nENDTAB\n0\nENDSEC\n",
    );
    source.extend_from_slice(&entities[at..]);
    let underlay = read_dxf_underlay(&source, western()).unwrap();
    assert_eq!(underlay.layers, ["Wall\u{FFFD}9D", "Floor"]);
    assert_eq!(underlay.hidden_layers, ["Wall\u{FFFD}9D"]);
    let wall = &underlay.lines.layers()[0];
    let style = underlay.lines.style(wall.polyline_styles()[0]);
    assert_eq!(style.color, Some([255, 0, 0]));
}
