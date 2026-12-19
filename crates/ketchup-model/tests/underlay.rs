//! A DXF drawing read as an underlay: every line kept by layer, no profile limits, one
//! Undo step to add or remove it, and lines that survive their container blob.
use ketchup_model::document::{DocumentStore, TagId, Transform};
use ketchup_model::graph::sha256_bytes;
use ketchup_model::import::{
    DxfImportError, DxfImportOptions, read_dxf_underlay, read_dxf_underlay_from,
};
use ketchup_model::persistence::{self, LoadOutcome};
use ketchup_model::underlay::placement::{
    UnderlayFitError, plan_underlay_edit, plan_underlay_fit, planar_turn,
};
use ketchup_model::underlay::{
    UnderlayLines, UnderlayLinesError, plan_underlay, plan_underlay_removal,
};

fn dxf(entities: &str) -> Vec<u8> {
    format!(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n"
    )
    .into_bytes()
}

fn line(layer: &str, from: [f64; 2], to: [f64; 2]) -> String {
    format!(
        "0\nLINE\n8\n{layer}\n10\n{}\n20\n{}\n11\n{}\n21\n{}\n",
        from[0], from[1], to[0], to[1]
    )
}

fn read(entities: &str) -> ketchup_model::import::DxfUnderlay {
    read_dxf_underlay(&dxf(entities), DxfImportOptions::new(None)).unwrap()
}

#[test]
fn a_drawing_past_every_profile_limit_reads_whole_and_by_layer() {
    // 12,000 lines on two layers, the walls one chain past the 1,024 segments a
    // profile import keeps to.
    let mut entities = String::new();
    for index in 0..6_000 {
        let x = f64::from(index);
        entities.push_str(&line("walls", [x, 0.0], [x + 1.0, 0.0]));
        entities.push_str(&line("doors", [x, 10.0 + x], [x, 11.0 + x]));
    }
    let underlay = read(&entities);
    assert_eq!(underlay.layers, ["walls", "doors"]);
    assert_eq!(underlay.lines.segment_count(), 12_000);
    let [walls, doors] = underlay.lines.layers() else {
        panic!("two layers")
    };
    // The walls meet end to end: one polyline of 6,000 segments. The doors touch nothing.
    assert_eq!(walls.polylines().count(), 1);
    assert_eq!(walls.segment_count(), 6_000);
    assert_eq!(doors.polylines().count(), 6_000);
}

#[test]
fn lines_join_only_where_two_of_them_meet_alone() {
    // A ring of three, and a T: the stem meets two others at one point.
    let entities = [
        line("0", [0.0, 0.0], [10.0, 0.0]),
        line("0", [10.0, 0.0], [10.0, 10.0]),
        line("0", [0.0, 0.0], [10.0, 10.0]),
        line("0", [20.0, 0.0], [30.0, 0.0]),
        line("0", [30.0, 0.0], [40.0, 0.0]),
        line("0", [30.0, 0.0], [30.0, 10.0]),
    ]
    .concat();
    let underlay = read(&entities);
    let polylines = underlay.lines.layers()[0]
        .polylines()
        .map(<[_]>::to_vec)
        .collect::<Vec<_>>();
    assert_eq!(underlay.lines.segment_count(), 6);
    assert_eq!(polylines.len(), 4);
    let ring = polylines.iter().find(|points| points.len() == 4).unwrap();
    assert_eq!(ring.first(), ring.last());
}

#[test]
fn a_drawing_read_line_by_line_keeps_entities_that_wait_for_their_seqend_whole() {
    let blocks = concat!(
        "0\nSECTION\n2\nBLOCKS\n",
        "0\nBLOCK\n8\n0\n2\npart\n70\n0\n10\n0\n20\n0\n",
        "0\nLINE\n8\n0\n10\n0\n20\n0\n11\n2\n21\n0\n",
        "0\nENDBLK\n0\nENDSEC\n",
    );
    let entities = concat!(
        "999\na comment\n",
        // Left out with its vertices: a POLYLINE in paper space.
        "0\nPOLYLINE\n8\nframe\n67\n1\n66\n1\n70\n0\n",
        "0\nVERTEX\n8\nframe\n10\n0\n20\n0\n0\nVERTEX\n8\nframe\n10\n9\n20\n0\n0\nSEQEND\n",
        "0\nPOLYLINE\n8\nwalls\n66\n1\n70\n0\n",
        "0\nVERTEX\n8\nwalls\n10\n0\n20\n0\n0\nVERTEX\n8\nwalls\n10\n5\n20\n0\n",
        "0\nVERTEX\n8\nwalls\n10\n5\n20\n5\n0\nSEQEND\n",
        "0\nINSERT\n8\ndoors\n2\npart\n10\n0\n20\n0\n66\n1\n",
        "0\nATTRIB\n2\nNAME\n1\nfirst\n10\n0\n20\n0\n40\n2.5\n0\nSEQEND\n",
        "0\nLINE\n8\naxes\n10\n0\n20\n0\n11\n0\n21\n7\n",
    );
    let source = format!(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n{blocks}0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n"
    )
    .replace('\n', "\r\n");
    let options = DxfImportOptions::new(None);
    let whole = read_dxf_underlay(source.as_bytes(), options).unwrap();
    // A buffer of four bytes splits every line across reads.
    let by_lines = read_dxf_underlay_from(
        std::io::BufReader::with_capacity(4, std::io::Cursor::new(source.as_bytes())),
        options,
    )
    .unwrap();
    assert_eq!(by_lines, whole);
    assert_eq!(whole.layers, ["walls", "doors", "axes"]);
    assert_eq!(whole.lines.segment_count(), 4);
    let counted = |code: &str| {
        whole
            .diagnostics
            .iter()
            .find(|diagnostic| diagnostic.code() == code)
            .map(|diagnostic| diagnostic.count())
    };
    assert_eq!(counted("dxf.entity-paper-space"), Some(1));
    assert_eq!(counted("dxf.entity-unsupported"), None);
    assert_eq!(counted("dxf.entity-unreadable"), None);
}

#[test]
fn a_line_too_long_or_a_missing_end_of_file_is_refused_while_reading() {
    let long = dxf(&line(&"x".repeat(2050), [0.0, 0.0], [1.0, 0.0]));
    assert_eq!(
        read_dxf_underlay(&long, DxfImportOptions::new(None)),
        Err(DxfImportError::LineTooLong)
    );
    let source = dxf(&line("0", [0.0, 0.0], [1.0, 0.0]));
    let cut = &source[..source.len() - "0\nEOF\n".len()];
    assert_eq!(
        read_dxf_underlay(cut, DxfImportOptions::new(None)),
        Err(DxfImportError::MalformedSections)
    );
}

#[test]
fn a_text_line_of_250_wide_characters_is_read_whole() {
    // An MTEXT is cut every 250 characters; in CJK that is 750 bytes of UTF-8.
    let piece = "漢".repeat(250);
    let entities = format!("0\nMTEXT\n8\nnotes\n10\n0\n20\n0\n40\n2\n3\n{piece}\n1\n字\n");
    let underlay = read(&entities);
    let text = &underlay.lines.layers()[0].texts()[0];
    assert_eq!(text.text, format!("{piece}字"));
    // The longest string a DXF group holds is 2049 characters.
    let long = dxf(&format!(
        "0\nTEXT\n8\nnotes\n10\n0\n20\n0\n40\n2\n1\n{}\n",
        "é".repeat(2049)
    ));
    assert!(read_dxf_underlay(&long, DxfImportOptions::new(None)).is_ok());
}

/// Review 2026-10-24: the POINTs of a survey were left out as unsupported, so a site plan
/// came without its surveyed points.
#[test]
fn a_point_is_drawn_as_a_cross_as_wide_as_the_drawing_sizes_points() {
    let crosses = |header: &str| {
        let source = format!(
            "0\nSECTION\n2\nHEADER\n{header}0\nENDSEC\n0\nSECTION\n2\nENTITIES\n\
             0\nPOINT\n8\nsurvey\n10\n2\n20\n3\n30\n417.25\n0\nENDSEC\n0\nEOF\n"
        );
        let underlay = read_dxf_underlay(source.as_bytes(), DxfImportOptions::new(None)).unwrap();
        assert_eq!(underlay.layers, ["survey"]);
        let unsupported = (underlay.diagnostics.iter())
            .any(|diagnostic| diagnostic.code() == "dxf.entity-unsupported");
        assert!(!unsupported);
        let objects = &underlay.lines.objects().objects;
        assert_eq!(objects.len(), 1);
        assert_eq!(objects[0].kind.name(), "POINT");
        let mut segments = underlay.lines.layers()[0].segments().collect::<Vec<_>>();
        segments.sort_by(|a, b| a.partial_cmp(b).unwrap());
        segments
    };
    // In metres, 0.5 m wide; the point stands where the survey put it.
    assert_eq!(
        crosses("9\n$INSUNITS\n70\n6\n9\n$PDSIZE\n40\n0.5\n"),
        [
            [[1_750.0, 3_000.0], [2_250.0, 3_000.0]],
            [[2_000.0, 2_750.0], [2_000.0, 3_250.0]],
        ]
    );
    // Sized by the screen (0, the default): 100 mm wide.
    assert_eq!(
        crosses("9\n$INSUNITS\n70\n4\n9\n$PDSIZE\n40\n0\n"),
        [[[-48.0, 3.0], [52.0, 3.0]], [[2.0, -47.0], [2.0, 53.0]]]
    );
}

/// Peťo Brieda, 2026-12-08, point 9: every extension line ended in a cross. The points a
/// dimension measures from lie in its block on Defpoints; AutoCAD neither marks nor
/// prints them. They are counted, not drawn; a surveyed point is still a cross.
#[test]
fn a_dimensions_definition_points_are_not_drawn() {
    let definition_point = |x: u32| format!("0\nPOINT\n8\nDefpoints\n10\n{x}\n20\n0\n30\n0\n");
    let dimension = (
        "*D1",
        [
            line("0", [0.0, 500.0], [3_000.0, 500.0]),
            definition_point(0),
            definition_point(3_000),
        ]
        .concat(),
    );
    let entities = "0\nDIMENSION\n8\nkoty\n2\n*D1\n70\n0\n\
                    0\nPOINT\n8\nsurvey\n10\n9000\n20\n0\n30\n0\n";
    let underlay = with_blocks(&[dimension], entities);
    let mut segments = (underlay.lines.layers().iter())
        .flat_map(|layer| layer.segments())
        .collect::<Vec<_>>();
    segments.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert_eq!(
        segments,
        [
            [[0.0, 500.0], [3_000.0, 500.0]],
            [[8_950.0, 0.0], [9_050.0, 0.0]],
            [[9_000.0, -50.0], [9_000.0, 50.0]],
        ]
    );
    let counted = (underlay.diagnostics.iter())
        .find(|diagnostic| diagnostic.code() == "dxf.dimension-definition-point")
        .map(|diagnostic| diagnostic.count());
    assert_eq!(counted, Some(2));
}

#[test]
fn an_entity_it_cannot_read_is_left_out_and_counted() {
    let entities = [
        line("0", [0.0, 0.0], [10.0, 0.0]),
        "0\nLINE\n8\n0\n10\nnot-a-number\n20\n0\n11\n1\n21\n0\n".to_owned(),
    ]
    .concat();
    let underlay = read(&entities);
    assert_eq!(underlay.lines.segment_count(), 1);
    let unreadable = underlay
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code() == "dxf.entity-unreadable")
        .unwrap();
    assert_eq!(unreadable.count(), 1);
    assert!(unreadable.subject().unwrap().starts_with("LINE: "));
}

/// UL-1: a surveyed drawing carries a height on nearly every line. An underlay is a
/// plan, so heights, elevations and thicknesses are read as 0 and counted once; only
/// an extrusion that is not ±Z is still left out.
#[test]
fn heights_are_flattened_into_the_plan_and_reported_once() {
    let entities = concat!(
        "0\nLINE\n8\nsurvey\n10\n0\n20\n0\n30\n251.3\n11\n10\n21\n0\n31\n250.9\n",
        "0\nLWPOLYLINE\n8\nsurvey\n90\n2\n70\n0\n38\n250\n39\n2\n10\n0\n20\n5\n10\n10\n20\n5\n",
        "0\nCIRCLE\n8\nsurvey\n10\n5\n20\n5\n30\n249\n40\n1\n",
    );
    let tilted = "0\nLINE\n8\nsurvey\n10\n0\n20\n0\n11\n1\n21\n0\n210\n1\n220\n0\n230\n0\n";
    let underlay = read(&format!("{entities}{tilted}"));
    assert_eq!(underlay.layers, ["survey"]);
    let polylines = underlay.lines.layers()[0].polylines().count();
    // The line, the polyline and the circle; the tilted line is left out.
    assert_eq!(polylines, 3);
    let diagnostic = |code: &str| {
        underlay
            .diagnostics
            .iter()
            .find(|diagnostic| diagnostic.code() == code)
    };
    assert_eq!(diagnostic("dxf.height-flattened").unwrap().count(), 3);
    assert_eq!(diagnostic("dxf.entity-unreadable").unwrap().count(), 1);
}

/// UL-2: a block it could not read refused the whole underlay. A block with a raised
/// base is read flat; one with a second name, a second block of a name and a block
/// that inserts itself are left out and counted, and the rest of the drawing is kept.
#[test]
fn a_block_it_cannot_read_is_left_out_and_counted() {
    let block = |name: &str, header: &str, entities: &str| {
        format!("0\nBLOCK\n8\n0\n2\n{name}\n70\n0\n10\n0\n20\n0\n{header}{entities}0\nENDBLK\n")
    };
    let short = line("0", [0.0, 0.0], [2.0, 0.0]);
    let insert = |name: &str| format!("0\nINSERT\n8\n0\n2\n{name}\n10\n5\n20\n5\n");
    let blocks = [
        block("door", "", &short),
        block("raised", "30\n100\n", &short),
        block("named", "3\nanother\n", &short),
        block("door", "", &short),
        block("loop", "", &insert("loop")),
    ]
    .concat();
    let entities = [
        line("0", [0.0, 0.0], [10.0, 0.0]),
        insert("door"),
        insert("raised"),
        insert("named"),
        insert("loop"),
    ]
    .concat();
    let source = format!(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nBLOCKS\n{blocks}0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n"
    );
    let underlay = read_dxf_underlay(source.as_bytes(), DxfImportOptions::new(None)).unwrap();
    // The line, the door and the raised block.
    assert_eq!(underlay.lines.segment_count(), 3);
    let unreadable = (underlay.diagnostics.iter())
        .filter(|diagnostic| diagnostic.code() == "dxf.block-unreadable")
        .map(|diagnostic| (diagnostic.subject().unwrap(), diagnostic.count()))
        .collect::<Vec<_>>();
    // The block with a second name and the second "door", in one entry by why.
    assert_eq!(
        unreadable,
        [(
            "DXF contains an invalid, duplicate, cyclic, or undefined block; blocks: named, door",
            2
        )]
    );
}

/// UL-3: past ~21 m of radius an arc was drawn with 1024 chords to the circle, 0.47 mm
/// off at 100 m and 2.35 mm at 500 m, not the 0.1 mm snapping and MCP promise.
#[test]
fn the_chords_of_a_large_arc_stay_within_a_tenth_of_a_millimetre() {
    let entities = concat!(
        "0\nCIRCLE\n8\nr100\n10\n0\n20\n0\n40\n100000\n",
        "0\nARC\n8\nr500\n10\n0\n20\n0\n40\n500000\n50\n0\n51\n90\n",
    );
    let underlay = read(entities);
    assert_eq!(underlay.offset_mm, [0.0, 0.0]);
    for (layer, radius) in underlay.lines.layers().iter().zip([100_000.0, 500_000.0]) {
        let mut farthest = 0.0_f64;
        for points in layer.polylines() {
            for pair in points.windows(2) {
                let middle = [
                    (pair[0][0] + pair[1][0]) / 2.0,
                    (pair[0][1] + pair[1][1]) / 2.0,
                ];
                farthest = farthest.max(radius - middle[0].hypot(middle[1]));
            }
        }
        assert!(farthest <= 0.1 + 1.0e-6, "{radius} mm: {farthest} mm");
    }
}

/// Review 2026-10-24 UL-21: every true ellipse, every spline of degree 2 or more and an
/// ellipse ending at a rounded TAU were left out as unsupported.
#[test]
fn ellipses_and_splines_are_drawn_by_their_chords() {
    let entities = concat!(
        "0\nELLIPSE\n8\ne\n10\n0\n20\n0\n11\n100\n21\n0\n40\n0.5\n41\n0\n42\n6.283185307179586\n",
        "0\nELLIPSE\n8\nrounded\n10\n0\n20\n0\n11\n100\n21\n0\n40\n0.5\n41\n0\n42\n6.28318530718\n",
        "0\nSPLINE\n8\ns\n70\n8\n71\n3\n72\n8\n73\n4\n74\n0\n",
        "40\n0\n40\n0\n40\n0\n40\n0\n40\n1\n40\n1\n40\n1\n40\n1\n",
        "10\n0\n20\n0\n10\n10\n20\n20\n10\n30\n20\n20\n10\n40\n20\n0\n",
    );
    let underlay = read(entities);
    let unsupported = (underlay.diagnostics.iter())
        .find(|diagnostic| diagnostic.code() == "dxf.entity-unsupported")
        .map(|diagnostic| (diagnostic.subject().map(str::to_owned), diagnostic.count()));
    assert_eq!(unsupported, None, "{:?}", underlay.diagnostics);
    assert_eq!(underlay.layers, ["e", "rounded", "s"]);
    let layers = underlay.lines.layers();
    for ellipse in &layers[..2] {
        let rings: Vec<_> = ellipse.polylines().collect();
        assert_eq!(rings.len(), 1);
        let ring = rings[0];
        assert!(ring.len() > 16, "{}", ring.len());
        assert_eq!(ring.first(), ring.last(), "a closed ring");
        for [x, y] in ring {
            let on = (x / 100.0).powi(2) + (y / 50.0).powi(2);
            assert!((on - 1.0).abs() < 1.0e-6, "({x}, {y}) off the ellipse");
        }
        let top = ring.iter().map(|point| point[1]).fold(f64::MIN, f64::max);
        assert!((top - 50.0).abs() < 0.1, "{top}");
    }
    let curve: Vec<_> = layers[2].polylines().collect();
    assert_eq!(curve.len(), 1);
    let curve = curve[0];
    assert_eq!(curve.first(), Some(&[0.0, 0.0]));
    assert_eq!(curve.last(), Some(&[40.0, 0.0]));
    // The cubic's middle, at t = 1/2: (0 + 3 * 10 + 3 * 30 + 40) / 8, (3 * 20 + 3 * 20) / 8.
    assert!(
        curve
            .iter()
            .any(|point| (point[0] - 20.0).abs() < 1.0e-9 && (point[1] - 15.0).abs() < 1.0e-9),
        "{curve:?}"
    );
}

/// Review 2026-10-24 UL-22: an entity with extrusion (0, 0, -1), as Mirror leaves it, or
/// with 1e-17 of noise in it was left out as not flat. A LINE, an ELLIPSE and a SPLINE
/// are in world coordinates, a TEXT and a 2D POLYLINE in their own, mirrored; and a
/// POLYLINE left out took its VERTEX and SEQEND for three more broken entities.
/// Review 2026-10-24 UL-25: an underlay placed blocks without a budget. A MINSERT of
/// 3e9 × 3e9 asked for 9e18 lines at once and stopped the reader; one of a million
/// lines, or arrays placed inside one another, held a gigabyte.
#[test]
fn what_the_blocks_place_past_the_drawings_budget_is_left_out_and_counted() {
    let blocks = concat!(
        "0\nSECTION\n2\nBLOCKS\n",
        "0\nBLOCK\n8\n0\n2\ntick\n70\n0\n10\n0\n20\n0\n",
        "0\nLINE\n8\n0\n10\n0\n20\n0\n11\n1\n21\n0\n",
        "0\nENDBLK\n0\nENDSEC\n",
    );
    let array = |columns: u64, rows: u64| {
        format!(
            "0\nINSERT\n8\nmarks\n2\ntick\n10\n0\n20\n0\n70\n{columns}\n71\n{rows}\n44\n2\n45\n2\n"
        )
    };
    let entities = [
        line("walls", [0.0, -5.0], [10.0, -5.0]),
        array(3_000_000_000, 3_000_000_000),
        array(1_001, 1_000),
        array(10, 10),
    ]
    .concat();
    let source = format!(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n{blocks}0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n"
    );
    let underlay = read_dxf_underlay(source.as_bytes(), DxfImportOptions::new(None)).unwrap();
    // The wall and the ten by ten ticks; the two arrays past the budget are left out.
    assert_eq!(underlay.lines.segment_count(), 101);
    let unreadable = (underlay.diagnostics.iter())
        .find(|diagnostic| diagnostic.code() == "dxf.entity-unreadable")
        .unwrap();
    assert_eq!(unreadable.count(), 2);
    assert!(
        unreadable.subject().unwrap().starts_with("INSERT: "),
        "{:?}",
        unreadable.subject()
    );
}

/// A drawing of `blocks`, each a name with its entities, and `entities`, in millimetres.
fn with_blocks(blocks: &[(&str, String)], entities: &str) -> ketchup_model::import::DxfUnderlay {
    let blocks = (blocks.iter())
        .map(|(name, content)| {
            format!("0\nBLOCK\n8\n0\n2\n{name}\n70\n0\n10\n0\n20\n0\n{content}0\nENDBLK\n")
        })
        .collect::<String>();
    let source = format!(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nBLOCKS\n{blocks}0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n"
    );
    read_dxf_underlay(source.as_bytes(), DxfImportOptions::new(None)).unwrap()
}

fn left_out(underlay: &ketchup_model::import::DxfUnderlay) -> Vec<(String, u32)> {
    (underlay.diagnostics.iter())
        .filter(|diagnostic| {
            ["dxf.entity-unreadable", "dxf.block-unreadable"].contains(&diagnostic.code())
        })
        .map(|diagnostic| {
            (
                diagnostic.subject().unwrap_or_default().to_owned(),
                diagnostic.count(),
            )
        })
        .collect()
}

/// A block of `count` lines, 1 mm long, one above another.
fn lines_block(count: u32) -> String {
    (0..count)
        .map(|index| line("0", [0.0, f64::from(index)], [1.0, f64::from(index)]))
        .collect()
}

fn array(layer: &str, block: &str, columns: u32) -> String {
    format!("0\nINSERT\n8\n{layer}\n2\n{block}\n10\n0\n20\n0\n70\n{columns}\n71\n1\n44\n2\n")
}

/// Review 2026-10-26 UL-40: the budget of what inserts place was given back after each
/// entity of the drawing, so ten arrays just within it held 2 GB together; a dimension
/// placed its block uncounted; and an arc counted as one piece, yet a circle of 1 km is
/// drawn with 7 026 chords.
#[test]
fn the_budget_of_what_inserts_and_dimensions_place_is_the_whole_drawings() {
    let thousand = ("k", lines_block(1_000));
    // Two arrays of 600 000 lines: the second is left out.
    let underlay = with_blocks(
        std::slice::from_ref(&thousand),
        &[array("a", "k", 600), array("b", "k", 600)].concat(),
    );
    assert_eq!(underlay.layers, ["a"]);
    assert_eq!(underlay.lines.segment_count(), 600_000);
    let refused = left_out(&underlay);
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert!(refused[0].0.starts_with("INSERT: "), "{refused:?}");

    // A dimension's block holding 600 000 lines, placed twice.
    let dimension = ("*D1", array("0", "k", 600));
    let dimensions = "0\nDIMENSION\n8\nd\n2\n*D1\n70\n0\n".repeat(2);
    let underlay = with_blocks(&[thousand.clone(), dimension], &dimensions);
    assert_eq!(underlay.lines.segment_count(), 600_000);
    let refused = left_out(&underlay);
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert!(refused[0].0.starts_with("DIMENSION: "), "{refused:?}");

    // 150 circles of 1 km take 150 × 7 026 chords, more than the budget.
    let circle = (
        "o",
        "0\nCIRCLE\n8\n0\n10\n0\n20\n0\n40\n1000000\n".to_owned(),
    );
    let wall = line("w", [0.0, 0.0], [1.0, 0.0]);
    let underlay = with_blocks(
        std::slice::from_ref(&circle),
        &(wall + &array("c", "o", 150)),
    );
    assert_eq!(underlay.lines.segment_count(), 1);
    assert_eq!(left_out(&underlay).len(), 1);
    let underlay = with_blocks(&[circle], &array("c", "o", 100));
    assert_eq!(underlay.lines.segment_count(), 702_600);
}

/// Review 2026-10-26 UL-42: what a block placed inside it counted once when the block was
/// read and again where it was placed, so a reference holding 600 000 lines, placed once,
/// was refused with the whole drawing.
#[test]
fn what_a_block_places_inside_it_counts_once_where_it_is_placed() {
    let symbol = ("s", lines_block(100));
    let reference = ("ref", array("0", "s", 6_000));
    let underlay = with_blocks(
        &[symbol, reference],
        "0\nINSERT\n8\nsite\n2\nref\n10\n0\n20\n0\n",
    );
    assert_eq!(left_out(&underlay), []);
    assert_eq!(underlay.lines.segment_count(), 600_000);
}

#[test]
fn an_entity_upside_down_or_with_noise_in_its_extrusion_is_read() {
    let down = "210\n0\n220\n0\n230\n-1\n";
    let entities = [
        "0\nLINE\n8\nnoise\n10\n0\n20\n0\n11\n10\n21\n0\n210\n1e-17\n220\n0\n230\n1\n"
            .to_owned(),
        format!("0\nLINE\n8\nline\n10\n0\n20\n5\n11\n10\n21\n5\n{down}"),
        format!(
            "0\nELLIPSE\n8\nellipse\n10\n0\n20\n0\n11\n100\n21\n0\n40\n0.5\n41\n0\n42\n1.5707963267948966\n{down}"
        ),
        format!("0\nTEXT\n8\ntext\n10\n10\n20\n5\n40\n2\n1\nA\n{down}"),
        format!(
            "0\nPOLYLINE\n8\npolyline\n66\n1\n70\n0\n{down}0\nVERTEX\n8\npolyline\n10\n10\n20\n0\n0\nVERTEX\n8\npolyline\n10\n20\n20\n0\n0\nSEQEND\n"
        ),
        "0\nPOLYLINE\n8\ntilted\n66\n1\n70\n0\n210\n1\n220\n0\n230\n0\n0\nVERTEX\n8\ntilted\n10\n0\n20\n0\n0\nVERTEX\n8\ntilted\n10\n1\n20\n0\n0\nSEQEND\n"
            .to_owned(),
    ]
    .concat();
    let underlay = read(&entities);
    assert_eq!(
        underlay.layers,
        ["noise", "line", "ellipse", "text", "polyline"]
    );
    let layers = underlay.lines.layers();
    let only = |layer: usize| {
        let polylines: Vec<_> = layers[layer].polylines().collect();
        assert_eq!(polylines.len(), 1, "{}", underlay.layers[layer]);
        polylines[0].to_vec()
    };
    assert_eq!(only(0), [[0.0, 0.0], [10.0, 0.0]]);
    assert_eq!(only(1), [[0.0, 5.0], [10.0, 5.0]]);
    // Clockwise seen from above: from (100, 0) down to (0, -50).
    let arc = only(2);
    assert_eq!(arc.first(), Some(&[100.0, 0.0]));
    let end = arc.last().unwrap();
    assert!(
        end[0].abs() < 1.0e-9 && (end[1] + 50.0).abs() < 1.0e-9,
        "{end:?}"
    );
    assert!(arc.iter().all(|point| point[1] <= 0.0), "{arc:?}");
    let text = &layers[3].texts()[0];
    assert_eq!(text.anchor_mm, [-10.0, 5.0]);
    assert!((text.rotation_rad - std::f64::consts::PI).abs() < 1.0e-12);
    assert_eq!(only(4), [[-10.0, 0.0], [-20.0, 0.0]]);
    let unreadable = (underlay.diagnostics.iter())
        .filter(|diagnostic| diagnostic.code() == "dxf.entity-unreadable")
        .map(|diagnostic| diagnostic.count())
        .sum::<u32>();
    assert_eq!(unreadable, 1, "{:?}", underlay.diagnostics);
}

#[test]
fn an_xref_and_its_blocks_are_not_loaded_but_named_with_their_inserts() {
    // SITE is a resolved xref (4 | 32, and 64, ignored on input); SITE|door a block of it (16).
    let blocks = concat!(
        "0\nSECTION\n2\nBLOCKS\n",
        "0\nBLOCK\n8\n0\n2\nSITE\n70\n100\n10\n0\n20\n0\n1\nC:\\site.dwg\n0\nENDBLK\n",
        "0\nBLOCK\n8\n0\n2\nSITE|door\n70\n48\n10\n0\n20\n0\n",
        "0\nINSERT\n8\n0\n2\nSITE\n10\n0\n20\n0\n0\nENDBLK\n0\nENDSEC\n",
    );
    let insert = |name: &str| format!("0\nINSERT\n8\n0\n2\n{name}\n10\n5\n20\n5\n");
    let entities = [
        line("0", [0.0, 0.0], [10.0, 0.0]),
        insert("SITE"),
        insert("SITE"),
        insert("SITE|door"),
    ]
    .concat();
    let source = format!(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n{blocks}0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n"
    );
    let underlay = read_dxf_underlay(source.as_bytes(), DxfImportOptions::new(None)).unwrap();
    assert_eq!(underlay.lines.segment_count(), 1);
    let not_loaded = underlay
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.code() == "dxf.xref-not-loaded")
        .map(|diagnostic| (diagnostic.subject().unwrap(), diagnostic.count()))
        .collect::<Vec<_>>();
    assert_eq!(not_loaded, [("SITE", 2), ("SITE|door", 1)]);
}

/// A drawing whose reading fails after `good` bytes, as a file on a share that goes away.
struct FailingAfter {
    source: std::io::Cursor<Vec<u8>>,
    good: u64,
}

impl std::io::Read for FailingAfter {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let left = self.good.saturating_sub(self.source.position());
        if left == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "the share went away",
            ));
        }
        let length = buffer
            .len()
            .min(usize::try_from(left).unwrap_or(usize::MAX));
        std::io::Read::read(&mut self.source, &mut buffer[..length])
    }
}

impl std::io::Seek for FailingAfter {
    fn seek(&mut self, position: std::io::SeekFrom) -> std::io::Result<u64> {
        std::io::Seek::seek(&mut self.source, position)
    }
}

/// Review 2026-10-21 P3: a failed read was reported by its kind only ("permission
/// denied"), its message lost. The message is in the report and the error is its source.
#[test]
fn a_read_that_fails_partway_names_the_systems_message() {
    let entities = line("0", [0.0, 0.0], [10.0, 0.0]).repeat(100);
    let source = dxf(&entities);
    let reader = std::io::BufReader::with_capacity(
        64,
        FailingAfter {
            good: u64::try_from(source.len() / 2).unwrap(),
            source: std::io::Cursor::new(source),
        },
    );
    let error = read_dxf_underlay_from(reader, DxfImportOptions::new(None)).unwrap_err();
    assert!(matches!(error, DxfImportError::Read(_)), "{error:?}");
    assert!(error.to_string().contains("the share went away"), "{error}");
    let source = std::error::Error::source(&error).expect("the read error as its source");
    assert!(source.to_string().contains("the share went away"));
}

/// Review 2026-10-21 P3: an xref inserted in a block was counted once, when the block was
/// read, however often the block was placed, and even when it never was. It is counted
/// per place it would be drawn, and a block holding only an xref is placed as one.
#[test]
fn an_xref_in_a_block_is_counted_once_per_insert_of_the_block() {
    let blocks = concat!(
        "0\nSECTION\n2\nBLOCKS\n",
        "0\nBLOCK\n8\n0\n2\nSITE\n70\n4\n10\n0\n20\n0\n1\nC:\\site.dwg\n0\nENDBLK\n",
        "0\nBLOCK\n8\n0\n2\nplot\n70\n0\n10\n0\n20\n0\n",
        "0\nLINE\n8\n0\n10\n0\n20\n0\n11\n10\n21\n0\n",
        "0\nINSERT\n8\n0\n2\nSITE\n10\n0\n20\n0\n0\nENDBLK\n",
        "0\nBLOCK\n8\n0\n2\nonly_site\n70\n0\n10\n0\n20\n0\n",
        "0\nINSERT\n8\n0\n2\nSITE\n10\n0\n20\n0\n0\nENDBLK\n",
        "0\nBLOCK\n8\n0\n2\nunused\n70\n0\n10\n0\n20\n0\n",
        "0\nINSERT\n8\n0\n2\nSITE\n10\n0\n20\n0\n0\nENDBLK\n0\nENDSEC\n",
    );
    let insert = |name: &str| format!("0\nINSERT\n8\n0\n2\n{name}\n10\n5\n20\n5\n");
    let entities = [
        insert("plot"),
        insert("plot"),
        insert("plot"),
        insert("only_site"),
    ]
    .concat();
    let source = format!(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n{blocks}0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n"
    );
    let underlay = read_dxf_underlay(source.as_bytes(), DxfImportOptions::new(None)).unwrap();
    assert_eq!(underlay.lines.segment_count(), 3);
    let counted = |code: &str| {
        underlay
            .diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.code() == code)
            .map(|diagnostic| (diagnostic.subject().unwrap_or(""), diagnostic.count()))
            .collect::<Vec<_>>()
    };
    assert_eq!(counted("dxf.xref-not-loaded"), [("SITE", 4)]);
    assert!(counted("dxf.entity-unreadable").is_empty());
}

#[test]
fn a_drawing_in_national_grid_coordinates_is_moved_near_the_origin_by_its_median() {
    // Five lines in S-JTSK, hundreds of kilometres from the origin, a stray line at the
    // origin and one 5 km off.
    let [x, y] = [-560_123_456.7, -1_210_987_654.3];
    let mut entities = (0..5)
        .map(|index| {
            let at = x + f64::from(index) * 1000.0;
            line("plan", [at, y], [at, y + 500.0])
        })
        .collect::<String>();
    entities.push_str(&line("stray", [0.0, 0.0], [1000.0, 0.0]));
    entities.push_str(&line("plan", [x + 5.0e6, y], [x + 5.0e6 + 100.0, y]));
    entities.push_str(&line(
        "plan",
        [x - 2.0e7, y + 500.0],
        [x + 2.0e7, y + 500.0],
    ));
    let underlay = read(&entities);
    // The median point, in whole metres: the stray lines do not move it.
    assert_eq!(underlay.offset_mm, [-560_120_000.0, -1_210_987_000.0]);
    assert_eq!(underlay.layers, ["plan", "stray"]);
    // UL-4: the line 5 km off is kept, as the edge of a map of a whole village would be,
    // and the one from 20 km off to 20 km off cut at 10 km off.
    assert_eq!(underlay.lines.segment_count(), 7);
    let first = underlay.lines.layers()[0].polylines().next().unwrap();
    assert!((first[0][0] - -3456.7).abs() < 1e-6 && (first[0][1] - -654.3).abs() < 1e-6);
    let diagnostic = |code: &str| {
        underlay
            .diagnostics
            .iter()
            .find(|diagnostic| diagnostic.code() == code)
    };
    assert_eq!(
        diagnostic("dxf.wcs-origin-moved").unwrap().subject(),
        Some("x -560120 m, y -1210987 m")
    );
    assert!(diagnostic("dxf.wcs-origin-preserved").is_none());
    // Even moved, the stray line is more than 10 km away.
    assert_eq!(diagnostic("dxf.lines-outside-envelope").unwrap().count(), 1);

    // A drawing near the origin stays where it is, and a profile import on the same
    // thread still keeps to the envelope.
    let near = read(&line("0", [0.0, 0.0], [10.0, 0.0]));
    assert_eq!(near.offset_mm, [0.0, 0.0]);
    assert!(
        near.diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code() == "dxf.wcs-origin-preserved")
    );
    assert_eq!(
        ketchup_model::import::inspect_dxf(
            &dxf(&line("0", [x, y], [x + 10.0, y])),
            DxfImportOptions::new(None)
        )
        .map(|_| ()),
        Err(DxfImportError::CoordinateOutOfRange)
    );
}

/// Review 2026-11-01 UL-4: a point more than 10 km from where the drawing landed left out
/// the pieces on both sides of it: the 24 km axis of a road across a 10 m house and the
/// 11 km edge of a parcel were left out whole. Each piece is cut at the envelope instead,
/// and the object that drew it keeps what is left.
#[test]
fn lines_reaching_past_the_envelope_are_cut_at_it_not_left_out() {
    let [x, y] = [-560_123_456.7, -1_210_987_654.3];
    let mut entities = String::new();
    for (from, to) in [
        ([0.0, 0.0], [10_000.0, 0.0]),
        ([10_000.0, 0.0], [10_000.0, 8_000.0]),
        ([10_000.0, 8_000.0], [0.0, 8_000.0]),
        ([0.0, 8_000.0], [0.0, 0.0]),
    ] {
        entities.push_str(&line(
            "house",
            [x + from[0], y + from[1]],
            [x + to[0], y + to[1]],
        ));
    }
    // The road: 24 km, one straight line from 12 km off to 12 km off.
    entities.push_str(&line(
        "road",
        [x - 1.2e7, y + 4_000.0],
        [x + 1.2e7, y + 4_000.0],
    ));
    // The parcel: from 50 m off to 11 km off, then 30 m along out there.
    entities.push_str(&format!(
        "0\nLWPOLYLINE\n5\n77\n8\nparcel\n90\n3\n70\n0\n10\n{}\n20\n{}\n10\n{}\n20\n{}\n10\n{}\n20\n{}\n",
        x - 50_000.0,
        y - 20_000.0,
        x + 1.1e7,
        y - 20_000.0,
        x + 1.1e7,
        y + 10_000.0,
    ));
    let underlay = read(&entities);
    let [dx, dy] = underlay.offset_mm;
    let layer = |name: &str| {
        let at = underlay
            .layers
            .iter()
            .position(|known| known == name)
            .unwrap();
        &underlay.lines.layers()[at]
    };
    let polylines = |name: &str| {
        layer(name)
            .polylines()
            .map(<[[f64; 2]]>::to_vec)
            .collect::<Vec<_>>()
    };
    let extent = ketchup_model::underlay::UNDERLAY_EXTENT_MM;
    let road = polylines("road");
    assert_eq!(road.len(), 1, "{road:?}");
    let [start, end] = [road[0][0], road[0][road[0].len() - 1]];
    assert_eq!([start[0], end[0]], [-extent, extent], "{road:?}");
    assert!((start[1] + dy - (y + 4_000.0)).abs() < 1e-6);
    // The road crosses the house.
    assert!(-extent < x - dx && x - dx + 10_000.0 < extent);
    let parcel = polylines("parcel");
    assert_eq!(parcel.len(), 1, "{parcel:?}");
    assert_eq!(parcel[0].len(), 2);
    assert!((parcel[0][0][0] + dx - (x - 50_000.0)).abs() < 1e-6);
    assert_eq!(parcel[0][1][0], extent);
    // The polyline's object still draws what is left of it.
    let objects = underlay.lines.objects();
    let object = objects
        .objects
        .iter()
        .find(|object| object.handle == 0x77)
        .unwrap();
    assert_eq!(object.parts.len(), 1, "{object:?}");
    assert_eq!(object.parts[0].points.len(), 2, "{object:?}");
    // Only the parcel's piece wholly 11 km off is left out.
    let outside = underlay
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code() == "dxf.lines-outside-envelope");
    assert_eq!(outside.map(|diagnostic| diagnostic.count()), Some(1));
}

#[test]
fn every_entity_kind_in_s_jtsk_metres_reaches_the_move_instead_of_being_refused() {
    // A drawing in metres around X = -300,000 m, Y = -1,200,000 m: a line, a polyline
    // with an arc segment, an arc and a circle, each on its own layer. The reader must
    // keep all of them for move_near_origin, not refuse them as out of range first.
    let [x, y] = [-300_123.456, -1_200_456.789];
    let entities = [
        line("line", [x, y], [x + 10.0, y]),
        format!(
            "0\nLWPOLYLINE\n8\npoly\n90\n3\n70\n0\n10\n{}\n20\n{}\n42\n0.5\n10\n{}\n20\n{}\n10\n{}\n20\n{}\n",
            x,
            y + 20.0,
            x + 10.0,
            y + 20.0,
            x + 10.0,
            y + 30.0
        ),
        format!(
            "0\nARC\n8\narc\n10\n{}\n20\n{}\n40\n5\n50\n0\n51\n90\n",
            x + 30.0,
            y
        ),
        format!("0\nCIRCLE\n8\ncircle\n10\n{}\n20\n{}\n40\n3\n", x + 50.0, y),
    ]
    .concat();
    let source = dxf(&entities)
        .into_iter()
        .map(char::from)
        .collect::<String>()
        .replace("$INSUNITS\n70\n4\n", "$INSUNITS\n70\n6\n");
    let underlay = read_dxf_underlay(source.as_bytes(), DxfImportOptions::new(None)).unwrap();
    assert_eq!(underlay.layers, ["line", "poly", "arc", "circle"]);
    assert!(
        underlay
            .lines
            .layers()
            .iter()
            .all(|layer| layer.segment_count() > 0)
    );
    let codes = underlay
        .diagnostics
        .iter()
        .map(|diagnostic| diagnostic.code())
        .collect::<Vec<_>>();
    assert!(codes.contains(&"dxf.wcs-origin-moved"), "{codes:?}");
    assert!(!codes.contains(&"dxf.entity-unreadable"), "{codes:?}");
    assert!(!codes.contains(&"dxf.lines-outside-envelope"), "{codes:?}");
    // The offset is whole metres near the drawing, and added back it gives the line's
    // own start point in millimetres.
    let [dx, dy] = underlay.offset_mm;
    assert!(dx % 1000.0 == 0.0 && dy % 1000.0 == 0.0);
    assert!((dx - x * 1000.0).abs() < 100_000.0 && (dy - y * 1000.0).abs() < 100_000.0);
    let start = underlay.lines.layers()[0].polylines().next().unwrap()[0];
    assert!((start[0] + dx - x * 1000.0).abs() < 1e-3);
    assert!((start[1] + dy - y * 1000.0).abs() < 1e-3);
}

#[test]
fn exact_circle_uses_dxf_units_ocs_and_offset_before_roundtrip() {
    use ketchup_model::underlay::drawn::DrawnShape;

    let source = String::from_utf8(dxf(
        "0\nCIRCLE\n8\nrim\n10\n2000.08\n20\n3000.12\n40\n0.030125\n210\n0\n220\n0\n230\n-1\n",
    ))
    .unwrap()
    .replace("$INSUNITS\n70\n4", "$INSUNITS\n70\n6");
    let origin = [-2_000_000., 3_000_000.];
    let options = DxfImportOptions::new(None).with_geo_origin(Some(origin));
    let drawing = read_dxf_underlay(source.as_bytes(), options).unwrap();
    assert_eq!(drawing.offset_mm, origin);
    let blob = drawing.lines.encode_readable().unwrap();
    assert!(blob.starts_with(b"KUNDRLYG"));
    let lines = UnderlayLines::decode(&blob, 1).unwrap();
    assert_eq!(lines.encode(), blob);
    let circle = &lines.read_circle(0).unwrap();
    assert_eq!(
        circle,
        &DrawnShape::Circle {
            center_mm: [-80., 120.],
            radius_mm: 30.125,
        }
    );
    assert_eq!(
        circle.transformed(&[[0., -2., 300.], [2., 0., 200.]]),
        DrawnShape::Circle {
            center_mm: [60., 40.],
            radius_mm: 60.25,
        }
    );
}

#[test]
fn exact_circle_extends_v15_only_when_present_and_rejects_bad_records() {
    let arc = "0\nARC\n8\nrim\n10\n10\n20\n20\n40\n5\n50\n90\n51\n270\n";
    let old = read(arc).lines;
    let bytes = old.encode();
    assert!(bytes.starts_with(b"KUNDRLYF"));
    let mixed = read(&format!("{arc}0\nCIRCLE\n8\nrim\n10\n80\n20\n80\n40\n30\n")).lines;
    let blob = mixed.encode();
    let restored = UnderlayLines::decode(&blob, 1).unwrap();
    assert_eq!(restored.read_arc(0).unwrap(), old.read_arc(0).unwrap());
    assert_eq!(
        restored.read_circle(1).unwrap(),
        mixed.read_circle(1).unwrap()
    );
    let body = miniz_oxide::inflate::decompress_to_vec_zlib(&blob[16..]).unwrap();
    let pack = |magic: &[u8], data: &[u8]| {
        let mut bytes = magic.to_vec();
        bytes.extend_from_slice(&u64::try_from(data.len()).unwrap().to_le_bytes());
        bytes.extend(miniz_oxide::deflate::compress_to_vec_zlib(data, 6));
        bytes
    };
    // A v15 drawing with both objects ends after its ARC table, no CIRCLE count.
    let start = body.len() - 32;
    let legacy = pack(b"KUNDRLYF", &body[..start]);
    let previous = UnderlayLines::decode(&legacy, 1).unwrap();
    assert_eq!(previous.read_arc(0), old.read_arc(0));
    assert!(previous.read_circle(1).is_none());
    assert_eq!(previous.encode(), legacy);
    let reject = |data: &[u8]| {
        assert_eq!(
            UnderlayLines::decode(&pack(b"KUNDRLYG", data), 1),
            Err(UnderlayLinesError::InvalidObject)
        );
    };
    for id in [0_u32, 2, u32::MAX] {
        let mut bad = body.clone();
        bad[start + 4..start + 8].copy_from_slice(&id.to_le_bytes());
        reject(&bad);
    }
    for (offset, value) in [
        (8, f64::NAN),
        (16, f64::INFINITY),
        (24, 0.),
        (24, -1.),
        (24, f64::NAN),
        (24, f64::INFINITY),
        (24, f64::MAX),
    ] {
        let mut bad = body.clone();
        bad[start + offset..start + offset + 8].copy_from_slice(&value.to_le_bytes());
        reject(&bad);
    }
    let mut duplicate = body.clone();
    duplicate[start..start + 4].copy_from_slice(&2_u32.to_le_bytes());
    duplicate.extend_from_slice(&body[start + 4..]);
    reject(&duplicate);
}

#[test]
fn lines_decode_as_they_were_encoded_and_damaged_bytes_are_refused() {
    let underlay = read(&line("0", [0.0, 0.0], [10.0, 0.0]));
    let bytes = underlay.lines.encode();
    assert_eq!(
        UnderlayLines::decode(&bytes, usize::MAX).unwrap(),
        underlay.lines
    );
    assert_eq!(
        UnderlayLines::decode(&bytes[..bytes.len() - 1], usize::MAX),
        Err(UnderlayLinesError::Truncated)
    );
    assert_eq!(
        UnderlayLines::decode(b"not lines", usize::MAX),
        Err(UnderlayLinesError::NotUnderlayLines)
    );
}

/// Review 2026-10-24 MD-22: a blob whose declared length is far more than its deflated
/// bytes could plausibly hold is refused before it is inflated, so a few MB in a
/// `.ketchup` cannot make the window allocate gigabytes. What `encode` writes for lines
/// that compress that well still reads.
#[test]
fn a_blob_that_would_inflate_a_thousandfold_is_refused_before_inflating() {
    let zeros = vec![0_u8; 16 << 20];
    let deflated = miniz_oxide::deflate::compress_to_vec_zlib(&zeros, 6);
    assert!(deflated.len() * 500 < zeros.len());
    let mut bomb = b"KUNDRLY6".to_vec();
    bomb.extend_from_slice(&u64::try_from(zeros.len()).unwrap().to_le_bytes());
    bomb.extend_from_slice(&deflated);
    assert!(matches!(
        UnderlayLines::decode(&bomb, usize::MAX),
        Err(UnderlayLinesError::Inflated { length, .. }) if length == zeros.len()
    ));

    let mut entities = String::new();
    for _ in 0..20_000 {
        entities.push_str(&line("walls", [0.0, 0.0], [1000.0, 0.0]));
    }
    let lines = read(&entities).lines;
    assert_eq!(
        UnderlayLines::decode(&lines.encode(), usize::MAX).unwrap(),
        lines
    );
}

/// Review 2026-10-26 MD-42: bytes after the deflated lines made a few hundred kB of
/// deflate pass for MBs, so the blob could declare 128 times as much. They are refused.
#[test]
fn bytes_after_the_deflated_lines_are_refused() {
    let lines = read(&line("walls", [0.0, 0.0], [1000.0, 0.0])).lines;
    let mut padded = lines.encode();
    padded.extend_from_slice(&[0; 1024]);
    assert_eq!(
        UnderlayLines::decode(&padded, usize::MAX),
        Err(UnderlayLinesError::TrailingBytes)
    );
}

/// Review 2026-10-26 MD-42: an empty layer takes 16 bytes in the blob and some 120
/// decoded, so 256 MiB of them took 2.2 GB on the window's thread at the first draw. A
/// blob holding more layers than its underlay names is refused before they are read.
#[test]
fn a_blob_with_more_layers_than_its_underlay_names_is_refused_before_reading_them() {
    // Uncompressed (KUNDRLY3): no styles, then 1,000 layers of no polylines, points or
    // texts.
    let mut blob = b"KUNDRLY3".to_vec();
    blob.extend_from_slice(&0_u32.to_le_bytes());
    blob.extend_from_slice(&1_000_u32.to_le_bytes());
    blob.extend_from_slice(&[0; 12 * 1_000]);
    assert_eq!(
        UnderlayLines::decode(&blob, 1),
        Err(UnderlayLinesError::LayerCount {
            blob: 1_000,
            underlay: 1,
        })
    );
    assert_eq!(
        UnderlayLines::decode(&blob, 1_000).unwrap().layers().len(),
        1_000
    );
}

/// Capability review of #2604: a blob within the inflation ratio but declaring more than
/// an underlay may hold is refused before it is inflated, so some 16 MB of deflate in a
/// `.ketchup` cannot make the window allocate gigabytes either.
#[test]
fn a_blob_declaring_more_than_an_underlay_may_hold_is_refused_before_inflating() {
    let length = ketchup_tolerance::limits::UNDERLAY_LINES_BYTES + 1;
    // Not deflate at all: inflating it would fail, refusing it must not get that far.
    let deflated = vec![0xAB_u8; length / 64];
    let mut bomb = b"KUNDRLY6".to_vec();
    bomb.extend_from_slice(&u64::try_from(length).unwrap().to_le_bytes());
    bomb.extend_from_slice(&deflated);
    assert_eq!(
        UnderlayLines::decode(&bomb, usize::MAX),
        Err(UnderlayLinesError::TooLarge { length })
    );

    let lines = read(&line("walls", [0.0, 0.0], [1000.0, 0.0])).lines;
    assert_eq!(lines.encode_readable().unwrap(), lines.encode());
}

/// The lines are kept deflated with their objects (KUNDRLY6): a grid of 4,000 lines takes
/// well under half its 16 bytes a point. A blob saved before, uncompressed (KUNDRLY3 and
/// older), still reads, without objects, so a document saved with an underlay keeps
/// opening with it.
#[test]
fn lines_are_kept_compressed_and_blobs_saved_before_still_read() {
    let mut entities = String::new();
    for index in 0..4_000_u32 {
        let x = f64::from(index % 200) * 100.0;
        let y = f64::from(index / 200) * 100.0;
        entities.push_str(&line("walls", [x, y], [x + 50.0, y]));
    }
    let underlay = read(&entities);
    let bytes = underlay.lines.encode();
    let points = underlay.lines.layers()[0]
        .polylines()
        .map(<[_]>::len)
        .sum::<usize>();
    assert!(bytes.starts_with(b"KUNDRLY6"));
    assert_eq!(underlay.lines.objects().objects.len(), 4_000);
    assert!(
        bytes.len() * 2 < points * 16,
        "{} bytes for {points} points",
        bytes.len()
    );
    assert_eq!(
        UnderlayLines::decode(&bytes, usize::MAX).unwrap(),
        underlay.lines
    );
    let mut lying = bytes.clone();
    lying[8] ^= 1;
    assert!(UnderlayLines::decode(&lying, usize::MAX).is_err());

    // One wall line 1 m long as KUNDRLY3 wrote it: its two styles, then the layer.
    const SAVED_3: [u8; 88] = [
        0x4b, 0x55, 0x4e, 0x44, 0x52, 0x4c, 0x59, 0x33, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x19, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x02,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x40, 0x8f, 0x40, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    ];
    let wall = read(&line("walls", [0.0, 0.0], [1000.0, 0.0])).lines;
    let saved = UnderlayLines::decode(&SAVED_3, usize::MAX).unwrap();
    assert_eq!(
        (saved.layers(), saved.styles()),
        (wall.layers(), wall.styles())
    );
    assert!(saved.objects().is_empty());
    // The same line as KUNDRLY1 wrote it: one layer of one polyline of two points.
    let mut saved_1 = b"KUNDRLY1".to_vec();
    for count in [1_u32, 1, 2, 2] {
        saved_1.extend_from_slice(&count.to_le_bytes());
    }
    for value in [0.0_f64, 0.0, 1000.0, 0.0] {
        saved_1.extend_from_slice(&value.to_le_bytes());
    }
    let old = UnderlayLines::decode(&saved_1, usize::MAX).unwrap();
    assert_eq!(
        old.layers()[0].polylines().collect::<Vec<_>>(),
        wall.layers()[0].polylines().collect::<Vec<_>>()
    );
}

#[test]
fn an_underlay_is_added_and_removed_with_its_tags_in_one_undo_step_each() {
    let underlay = read(
        &[
            line("walls", [0.0, 0.0], [1.0, 0.0]),
            line("doors", [5.0, 0.0], [5.0, 1.0]),
        ]
        .concat(),
    );
    let lines = sha256_bytes(&underlay.lines.encode());
    let mut document = DocumentStore::new();
    let offset = [-560_120_000.0, -1_210_987_000.0];
    let (batch, id) = plan_underlay(
        &document.current(),
        "Plan",
        &underlay.layers,
        &underlay.hidden_layers,
        lines,
        offset,
        None,
    )
    .unwrap();
    document.apply_batch(&batch).unwrap();
    let added = document.current();
    let stored = added.underlay(id).unwrap();
    assert_eq!(stored.layers.len(), 2);
    assert_eq!(stored.offset_mm(), offset);
    let tags = stored.tags().collect::<Vec<TagId>>();
    assert_eq!(tags.len(), 3);
    assert!(tags.iter().all(|tag| added.tag(*tag).is_some()));
    // No part: nothing that counts or makes parts meets it.
    assert_eq!(added.occurrences().count(), 0);

    document
        .apply_batch(&plan_underlay_removal(&added, id).unwrap())
        .unwrap();
    let removed = document.current();
    assert!(removed.underlay(id).is_none());
    assert!(tags.iter().all(|tag| removed.tag(*tag).is_none()));

    document.undo().unwrap();
    assert!(document.current().underlay(id).is_some());
    document.undo().unwrap();
    assert!(document.current().underlay(id).is_none());
    assert_eq!(document.current().tags().count(), 0);
}

/// Two drawings in national grid coordinates (S-JTSK) of one area move near the origin by
/// the median of their own points, which differs by metres; the second is placed by the
/// difference, so a point both drawings share lies at one point of the document, also
/// after the first was fitted onto the model.
#[test]
fn underlays_in_one_national_grid_share_the_documents_origin() {
    let underlay = read(&line("walls", [0.0, 0.0], [1000.0, 0.0]));
    let lines = sha256_bytes(&underlay.lines.encode());
    let mut document = DocumentStore::new();
    let add = |document: &mut DocumentStore, offset: [f64; 2]| {
        let (batch, id) = plan_underlay(
            &document.current(),
            "Plan",
            &underlay.layers,
            &underlay.hidden_layers,
            lines,
            offset,
            None,
        )
        .unwrap();
        document.apply_batch(&batch).unwrap();
        id
    };
    let shared = [-740_000_000.0, -1_045_000_000.0];
    let local = |offset: [f64; 2]| [shared[0] - offset[0], shared[1] - offset[1]];
    let at = |document: &DocumentStore, id, offset| {
        document
            .current()
            .underlay(id)
            .unwrap()
            .to_document(local(offset))
    };
    let close = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-6;

    let (sheet_a, sheet_b) = (
        [-740_005_000.0, -1_045_004_000.0],
        [-739_987_000.0, -1_044_995_000.0],
    );
    let a = add(&mut document, sheet_a);
    let b = add(&mut document, sheet_b);
    let (on_a, on_b) = (at(&document, a, sheet_a), at(&document, b, sheet_b));
    assert!(close(on_a, on_b), "{on_a:?} and {on_b:?} are one point");

    let from = [
        local(sheet_a),
        [local(sheet_a)[0] + 1000.0, local(sheet_a)[1]],
    ];
    let to = [[2000.0, 500.0], [2000.0, 1500.0]];
    let (batch, _) = plan_underlay_fit(&document.current(), a, from, to, false).unwrap();
    document.apply_batch(&batch).unwrap();
    let sheet_c = [-740_012_000.0, -1_044_990_000.0];
    let c = add(&mut document, sheet_c);
    let on_c = at(&document, c, sheet_c);
    assert!(close(on_c, to[0]), "{on_c:?} lies where the fit put {to:?}");

    // A drawing in its own small coordinates moved by nothing stays where it is drawn.
    let own = add(&mut document, [0.0; 2]);
    assert_eq!(
        document
            .current()
            .underlay(own)
            .unwrap()
            .to_document([5.0, 6.0]),
        [5.0, 6.0]
    );
}

/// Two points picked on an underlay land on two points of the model: turned, and scaled
/// only when asked. Each fit is one Undo step, the placement is saved with the file, and
/// two picks at one point are refused.
#[test]
fn a_two_point_fit_places_the_underlay_on_the_model_in_one_undo_step() {
    let underlay = read(&line("walls", [0.0, 0.0], [1000.0, 0.0]));
    let bytes = underlay.lines.encode();
    let mut document = DocumentStore::new();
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
    let on = |document: &DocumentStore, local: [f64; 2], target: [f64; 2]| {
        let at = document.current().underlay(id).unwrap().to_document(local);
        assert!(
            (at[0] - target[0]).hypot(at[1] - target[1]) < 1e-9,
            "{local:?} lies at {at:?}, not {target:?}"
        );
    };

    // The line's ends onto a model edge 2 m away, turned a quarter.
    let ends = [[0.0, 0.0], [1000.0, 0.0]];
    let edge = [[2000.0, 500.0], [2000.0, 1500.0]];
    let (batch, fit) = plan_underlay_fit(&document.current(), id, ends, edge, false).unwrap();
    document.apply_batch(&batch).unwrap();
    on(&document, ends[0], edge[0]);
    on(&document, ends[1], edge[1]);
    assert!((fit.turn_deg - 90.0).abs() < 1e-9);
    assert_eq!((fit.scale, fit.length_mismatch_mm), (1.0, 0.0));

    // Picked where it is drawn now, onto an edge ten times as long: without scaling the
    // first lands and the second misses by what the lengths differ; scaled, both land.
    let long = [[2000.0, 500.0], [2000.0, 10_500.0]];
    let (_, rigid) = plan_underlay_fit(&document.current(), id, edge, long, false).unwrap();
    assert!((rigid.length_mismatch_mm - 9000.0).abs() < 1e-6);
    let (batch, fit) = plan_underlay_fit(&document.current(), id, edge, long, true).unwrap();
    document.apply_batch(&batch).unwrap();
    on(&document, ends[0], long[0]);
    on(&document, ends[1], long[1]);
    assert!((fit.scale - 10.0).abs() < 1e-9 && fit.length_mismatch_mm.abs() < 1e-6);
    assert!((document.current().underlay(id).unwrap().scale() - 10.0).abs() < 1e-9);

    // Saved and opened again, the placement stays.
    let placement = document.current().underlay(id).unwrap().placement;
    let mut container = persistence::ContainerData::default();
    container.insert_blob(bytes).unwrap();
    let saved = persistence::save_container(&document.current(), &container).unwrap();
    let LoadOutcome::Editable {
        document: opened, ..
    } = persistence::load(&saved).unwrap()
    else {
        panic!("the saved document is editable")
    };
    assert_eq!(opened.current().underlay(id).unwrap().placement, placement);

    // One Undo step per fit.
    document.undo().unwrap();
    on(&document, ends[1], edge[1]);
    document.undo().unwrap();
    on(&document, ends[1], ends[1]);

    let snapshot = document.current();
    let point = [[3.0, 4.0], [3.0, 4.0]];
    assert_eq!(
        plan_underlay_fit(&snapshot, id, point, edge, false).unwrap_err(),
        UnderlayFitError::UnderlayPointsCoincide
    );
    assert_eq!(
        plan_underlay_fit(&snapshot, id, ends, point, true).unwrap_err(),
        UnderlayFitError::ModelPointsCoincide
    );

    // A move or turn of the document goes into the placement as one Undo step; one that
    // would lift or tilt the underlay is refused.
    let turn = planar_turn([1000.0, 0.0], 90.0).unwrap();
    let shift = Transform::from_translation(0.0, 0.0, 5.0).unwrap();
    document
        .apply_batch(&plan_underlay_edit(&snapshot, id, turn).unwrap())
        .unwrap();
    on(&document, ends[0], [1000.0, -1000.0]);
    on(&document, ends[1], ends[1]);
    let matrix = *document.current().underlay(id).unwrap().placement.matrix();
    assert_eq!(
        [matrix[2], matrix[6], matrix[8], matrix[9], matrix[10]],
        [0.0, 0.0, 0.0, 0.0, 1.0]
    );
    document.undo().unwrap();
    on(&document, ends[0], ends[0]);
    assert_eq!(
        plan_underlay_edit(&document.current(), id, shift).unwrap_err(),
        UnderlayFitError::OffPlane
    );

    // Review 2026-10-21 P3: a fit or move that scales the underlay a billion times or
    // places it 1e12 mm away, a unit mix-up, is refused with the bounds instead of saved.
    let snapshot = document.current();
    let far = [[1.0e12, 0.0], [1.0e12 + 1000.0, 0.0]];
    let huge = [[0.0, 0.0], [1.0e12, 0.0]];
    for (to, scaled) in [(far, false), (huge, true)] {
        let refusal = plan_underlay_fit(&snapshot, id, ends, to, scaled)
            .unwrap_err()
            .to_string();
        assert!(refusal.contains("1000000 mm"), "{refusal}");
    }
    let away = Transform::from_translation(1.0e12, 0.0, 0.0).unwrap();
    let refusal = plan_underlay_edit(&snapshot, id, away)
        .unwrap_err()
        .to_string();
    assert!(refusal.contains("1000000 mm"), "{refusal}");
}

/// Review 2026-10-24 MD-24: the bounds of a placement hold in the document itself, not
/// only in the fit and move that plan one, so a batch that places an underlay 1e12 mm
/// away or scales it a billion times is refused as a file holding one would be.
#[test]
fn a_placement_past_the_bounds_is_refused_by_the_document_not_only_by_the_fit() {
    use ketchup_model::document::{CanonicalCommand, CanonicalError, CommandBatch};
    let underlay = read(&line("walls", [0.0, 0.0], [1000.0, 0.0]));
    let mut document = DocumentStore::new();
    let (batch, id) = plan_underlay(
        &document.current(),
        "Plan",
        &underlay.layers,
        &underlay.hidden_layers,
        sha256_bytes(&underlay.lines.encode()),
        [0.0; 2],
        None,
    )
    .unwrap();
    document.apply_batch(&batch).unwrap();
    let placed = document.current().underlay(id).unwrap().clone();
    let far = Transform::from_translation(1.0e12, 0.0, 0.0).unwrap();
    let huge = Transform::from_matrix([
        1.0e9, 0.0, 0.0, 0.0, 0.0, 1.0e9, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ])
    .unwrap();
    for placement in [far, huge] {
        let batch = CommandBatch::new(vec![CanonicalCommand::upsert_underlay(
            ketchup_model::underlay::Underlay {
                placement,
                ..placed.clone()
            },
        )]);
        let Err(refusal) = document.apply_batch(&batch) else {
            panic!("{placement:?} is out of range, yet the document took it");
        };
        assert_eq!(
            refusal,
            CanonicalError::UnderlayPlacementOutOfRange(id),
            "{refusal}"
        );
        assert!(refusal.to_string().contains("1000000 mm"), "{refusal}");
    }
    assert_eq!(
        document.current().underlay(id).unwrap().placement,
        placed.placement
    );
}

/// Review 2026-10-26 MD-43: a file saved before the bounds of MD-24 with an underlay
/// placed out of range, or with a view or an edit the document no longer holds, did not
/// open at all (Kečup opened its older `.recovery` instead, and Save overwrote the newer
/// file). Out of range is no damage (AGENTS §3): the file opens, the underlay at the
/// origin unscaled, its view in the ground plane and without the edits it cannot hold,
/// and the open says so by the underlay's name. A batch is still refused, naming the
/// underlay.
#[test]
fn a_file_with_an_underlay_out_of_range_opens_with_it_reset_and_says_so() {
    use ketchup_model::document::{CanonicalCommand, CanonicalError, CommandBatch};
    use ketchup_model::persistence::LoadNotice;
    use ketchup_model::testing::{
        cbor_entry, rewrite_saved_snapshot, save_container_with_document_entry,
    };
    let underlay = read(&line("walls", [0.0, 0.0], [1000.0, 0.0]));
    let mut document = DocumentStore::new();
    let (batch, id) = plan_underlay(
        &document.current(),
        "Plan",
        &underlay.layers,
        &underlay.hidden_layers,
        sha256_bytes(&underlay.lines.encode()),
        [0.0; 2],
        None,
    )
    .unwrap();
    document.apply_batch(&batch).unwrap();
    let placed = document.current().underlay(id).unwrap().clone();
    let saved = persistence::save(&document.current());
    let mut container = persistence::ContainerData::default();
    container.insert_blob(underlay.lines.encode()).unwrap();
    let far = Transform::from_translation(1.0e12, 0.0, 0.0).unwrap();
    let opened = |edit: &dyn Fn(&mut ciborium::Value)| {
        let snapshot = rewrite_saved_snapshot(&saved, |snapshot| {
            let product = cbor_entry(snapshot, "product");
            let underlays = cbor_entry(product, "underlays").as_map_mut().unwrap();
            edit(&mut underlays[0].1);
        });
        let bytes = save_container_with_document_entry(snapshot, &container);
        let LoadOutcome::Editable {
            document, audit, ..
        } = persistence::load(&bytes).unwrap_or_else(|error| panic!("{error}"))
        else {
            panic!("the file opens editable")
        };
        (
            document.current().underlay(id).unwrap().clone(),
            audit.notices,
        )
    };
    let reset_notice = |notices: &[LoadNotice], what: &str| {
        assert!(
            matches!(
                notices,
                [LoadNotice::UnderlayReset { name, reason }]
                    if name == "Plan" && reason.contains(what)
            ),
            "{notices:?}"
        );
    };

    // Placed where it was read, the underlay stores no placement.
    let (opened_far, notices) = opened(&|underlay| {
        underlay.as_map_mut().unwrap().push((
            "placement".into(),
            ciborium::Value::serialized(&far).unwrap(),
        ));
    });
    assert_eq!(opened_far.placement, Transform::identity());
    reset_notice(&notices, "placed out of range");

    let (opened_view, notices) = opened(&|underlay| {
        let view = ketchup_model::underlay::view::UnderlayView {
            plane: ketchup_model::underlay::view::ViewPlane::Front,
            at_mm: 1.0e12,
        };
        underlay
            .as_map_mut()
            .unwrap()
            .push(("view".into(), ciborium::Value::serialized(&view).unwrap()));
    });
    assert!(opened_view.view.is_ground());
    assert_eq!(opened_view.placement, placed.placement);
    reset_notice(&notices, "view");

    let batch = CommandBatch::new(vec![CanonicalCommand::upsert_underlay(
        ketchup_model::underlay::Underlay {
            view: ketchup_model::underlay::view::UnderlayView {
                plane: ketchup_model::underlay::view::ViewPlane::Front,
                at_mm: 1.0e12,
            },
            ..placed.clone()
        },
    )]);
    let Err(refusal) = document.apply_batch(&batch) else {
        panic!("a view 1e12 mm away is out of range, yet the document took it");
    };
    assert_eq!(refusal, CanonicalError::InvalidUnderlay(id), "{refusal}");
    assert!(refusal.to_string().contains("underlay"), "{refusal}");
}
