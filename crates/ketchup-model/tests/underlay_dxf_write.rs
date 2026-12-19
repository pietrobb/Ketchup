//! 2D-3: a drawing changed in Kečup written back as DXF. Its own text stays as it was —
//! header, tables, blocks, styles and the entities not changed — the entities taken out
//! are left out, the moved ones mapped, and the copies and shapes drawn come after them
//! with handles of their own. Read again, it draws what the underlay drew with the edits.
use ketchup_model::document::TagId;
use ketchup_model::import::{
    Difference, DxfEditRefusal, DxfImportOptions, DxfUnderlay, EditOfObject, EditedDxfError,
    ImportLengthUnit, TextWritten, read_dxf_underlay, write_edited_dxf as write_reported,
};
use ketchup_model::underlay::drawn::{AddedObject, DrawnShape, similarity};
use ketchup_model::underlay::edits::{UnderlayEdits, UnderlayObjectError};
use ketchup_model::underlay::{UnderlayLayer, UnderlayLines};

/// The text of the drawing written.
fn write_edited_dxf(
    source: &[u8],
    options: DxfImportOptions,
    lines: &UnderlayLines,
    edits: &UnderlayEdits,
) -> Result<Vec<u8>, EditedDxfError> {
    write_reported(source, options, lines, edits).map(|written| written.dxf)
}

const HEADER: &str = "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n4\n\
                      9\n$HANDSEED\n5\n200\n0\nENDSEC\n";

const TABLES: &str = concat!(
    "0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n5\n2\n70\n3\n",
    "0\nLAYER\n5\n10\n100\nAcDbSymbolTableRecord\n100\nAcDbLayerTableRecord\n2\nwalls\n70\n0\n62\n1\n6\nCONTINUOUS\n",
    "0\nLAYER\n5\n11\n100\nAcDbSymbolTableRecord\n100\nAcDbLayerTableRecord\n2\nnotes\n70\n0\n62\n3\n6\nCONTINUOUS\n",
    "0\nLAYER\n5\n12\n100\nAcDbSymbolTableRecord\n100\nAcDbLayerTableRecord\n2\ndoors\n70\n0\n62\n5\n6\nCONTINUOUS\n",
    "0\nENDTAB\n",
    "0\nTABLE\n2\nBLOCK_RECORD\n5\n1\n70\n1\n",
    "0\nBLOCK_RECORD\n5\n31\n330\n1\n100\nAcDbSymbolTableRecord\n100\nAcDbBlockTableRecord\n2\n*D1\n",
    "0\nENDTAB\n0\nENDSEC\n",
);

/// The block `leaf` of a door, and the block `*D1` the dimension A9 draws.
const BLOCKS: &str = concat!(
    "0\nSECTION\n2\nBLOCKS\n",
    "0\nBLOCK\n5\n20\n8\n0\n2\nleaf\n70\n0\n10\n0\n20\n0\n",
    "0\nLINE\n5\n21\n8\n0\n10\n0\n20\n0\n11\n800\n21\n0\n",
    "0\nARC\n5\n22\n8\n0\n10\n0\n20\n0\n40\n800\n50\n0\n51\n90\n",
    "0\nENDBLK\n5\n23\n8\n0\n",
    "0\nBLOCK\n5\n30\n330\n31\n100\nAcDbEntity\n8\n0\n100\nAcDbBlockBegin\n2\n*D1\n70\n1\n",
    "10\n0\n20\n0\n30\n0\n3\n*D1\n",
    "0\nLINE\n5\n32\n330\n31\n100\nAcDbEntity\n8\n0\n100\nAcDbLine\n",
    "10\n8000\n20\n2000\n30\n0\n11\n9000\n21\n2000\n31\n0\n",
    "0\nLINE\n5\n33\n330\n31\n100\nAcDbEntity\n8\n0\n100\nAcDbLine\n",
    "10\n8000\n20\n1500\n30\n0\n11\n8000\n21\n2100\n31\n0\n",
    "0\nLINE\n5\n34\n330\n31\n100\nAcDbEntity\n8\n0\n100\nAcDbLine\n",
    "10\n9000\n20\n1500\n30\n0\n11\n9000\n21\n2100\n31\n0\n",
    "0\nTEXT\n5\n35\n330\n31\n100\nAcDbEntity\n8\n0\n100\nAcDbText\n",
    "10\n8400\n20\n2050\n30\n0\n40\n100\n1\n1000\n100\nAcDbText\n",
    "0\nENDBLK\n5\n36\n330\n31\n100\nAcDbEntity\n8\n0\n100\nAcDbBlockEnd\n",
    "0\nENDSEC\n",
);

const ENTITIES: &str = concat!(
    "0\nSECTION\n2\nENTITIES\n",
    "0\nLINE\n5\nA0\n330\n1F\n100\nAcDbEntity\n8\nwalls\n100\nAcDbLine\n",
    "10\n0\n20\n0\n30\n0\n11\n4000\n21\n0\n31\n0\n",
    "0\nARC\n5\nA1\n330\n1F\n100\nAcDbEntity\n8\nwalls\n100\nAcDbCircle\n",
    "10\n4000\n20\n2000\n30\n0\n40\n1000\n100\nAcDbArc\n50\n0\n51\n90\n",
    "0\nLWPOLYLINE\n5\nA2\n330\n1F\n100\nAcDbEntity\n8\nwalls\n100\nAcDbPolyline\n90\n3\n70\n1\n",
    "10\n0\n20\n3000\n42\n0.5\n10\n1000\n20\n3000\n10\n1000\n20\n4000\n",
    "0\nTEXT\n5\nA3\n330\n1F\n100\nAcDbEntity\n8\nnotes\n100\nAcDbText\n",
    "10\n500\n20\n500\n30\n0\n40\n250\n1\nWC 1.02\n100\nAcDbText\n",
    "0\nINSERT\n5\nA4\n330\n1F\n100\nAcDbEntity\n8\ndoors\n100\nAcDbBlockReference\n66\n1\n",
    "2\nleaf\n10\n2000\n20\n0\n30\n0\n",
    "0\nATTRIB\n5\nA5\n330\nA4\n100\nAcDbEntity\n8\ndoors\n100\nAcDbText\n",
    "10\n2100\n20\n100\n30\n0\n40\n100\n1\nD-01\n100\nAcDbAttribute\n2\nNAME\n70\n0\n",
    "0\nSEQEND\n5\nA6\n330\nA4\n100\nAcDbEntity\n8\ndoors\n",
    "0\nCIRCLE\n5\nA7\n330\n1F\n100\nAcDbEntity\n8\nwalls\n100\nAcDbCircle\n",
    "10\n6000\n20\n0\n30\n0\n40\n300\n",
    "0\nHATCH\n5\nA8\n330\n1F\n100\nAcDbEntity\n8\nwalls\n100\nAcDbHatch\n10\n0\n20\n0\n30\n0\n",
    "210\n0\n220\n0\n230\n1\n2\nSOLID\n70\n1\n71\n0\n91\n1\n92\n2\n72\n0\n73\n1\n93\n4\n",
    "10\n7000\n20\n0\n10\n8000\n20\n0\n10\n8000\n20\n1000\n10\n7000\n20\n1000\n",
    "97\n0\n75\n0\n76\n1\n98\n0\n",
    "0\nDIMENSION\n5\nA9\n330\n1F\n100\nAcDbEntity\n8\nwalls\n100\nAcDbDimension\n2\n*D1\n",
    "10\n9000\n20\n2000\n30\n0\n11\n8500\n21\n2100\n31\n0\n70\n33\n42\n1000\n",
    "100\nAcDbAlignedDimension\n13\n8000\n23\n1500\n33\n0\n14\n9000\n24\n1500\n34\n0\n",
    // A solid fill bounded by edges, one a clockwise arc, made from the circle A7.
    "0\nHATCH\n5\nAA\n330\n1F\n100\nAcDbEntity\n8\nwalls\n100\nAcDbHatch\n10\n0\n20\n0\n30\n0\n",
    "210\n0\n220\n0\n230\n1\n2\nSOLID\n70\n1\n71\n1\n91\n1\n92\n1\n93\n4\n",
    "72\n1\n10\n10000\n20\n0\n11\n11000\n21\n0\n",
    "72\n2\n10\n11000\n20\n500\n40\n500\n50\n270\n51\n90\n73\n0\n",
    "72\n1\n10\n11000\n20\n1000\n11\n10000\n21\n1000\n",
    "72\n1\n10\n10000\n20\n1000\n11\n10000\n21\n0\n",
    "97\n1\n330\nA7\n75\n0\n76\n1\n98\n1\n10\n10500\n20\n500\n",
    // Lines 300 apart across a square, as the hatch carries them.
    "0\nHATCH\n5\nAB\n330\n1F\n100\nAcDbEntity\n8\nnotes\n100\nAcDbHatch\n10\n0\n20\n0\n30\n0\n",
    "210\n0\n220\n0\n230\n1\n2\nUSER\n70\n0\n71\n0\n91\n1\n92\n1\n93\n4\n",
    "72\n1\n10\n12000\n20\n0\n11\n13000\n21\n0\n",
    "72\n1\n10\n13000\n20\n0\n11\n13000\n21\n1000\n",
    "72\n1\n10\n13000\n20\n1000\n11\n12000\n21\n1000\n",
    "72\n1\n10\n12000\n20\n1000\n11\n12000\n21\n0\n",
    "97\n0\n75\n0\n76\n0\n52\n0\n41\n300\n77\n0\n78\n1\n",
    "53\n0\n43\n0\n44\n150\n45\n0\n46\n300\n79\n0\n98\n1\n10\n12500\n20\n500\n",
    "0\nENDSEC\n",
);

fn source() -> String {
    format!("{HEADER}{TABLES}{BLOCKS}{ENTITIES}0\nEOF\n")
}

fn read(source: &[u8]) -> DxfUnderlay {
    read_dxf_underlay(source, DxfImportOptions::new(None)).unwrap()
}

/// The id of the top-level object of handle `handle`.
fn id_of(lines: &UnderlayLines, handle: u64) -> u32 {
    let index = lines
        .objects()
        .objects
        .iter()
        .position(|object| object.parent.is_none() && object.handle == handle)
        .unwrap_or_else(|| panic!("no object {handle:X}"));
    u32::try_from(index).unwrap()
}

/// What a drawing draws, by layer name: its straight pieces, both ways round, its texts,
/// and its fills with the edges of their rings.
#[derive(Debug, Default)]
struct Drawn {
    pieces: Vec<[[f64; 2]; 2]>,
    texts: Vec<(String, [f64; 2], f64, f64)>,
    fills: usize,
    fill_edges: Vec<[[f64; 2]; 2]>,
}

fn drawn(lines: &UnderlayLines, names: &[String]) -> std::collections::BTreeMap<String, Drawn> {
    let mut by_layer = std::collections::BTreeMap::<String, Drawn>::new();
    for (layer, name) in lines.layers().iter().zip(names) {
        let drawn = by_layer.entry(name.clone()).or_default();
        for polyline in layer.polylines() {
            for piece in polyline.windows(2) {
                let mut piece = [piece[0], piece[1]];
                if (piece[1][0], piece[1][1]) < (piece[0][0], piece[0][1]) {
                    piece.swap(0, 1);
                }
                drawn.pieces.push(piece);
            }
        }
        for text in layer.texts() {
            drawn.texts.push((
                text.text.clone(),
                text.anchor_mm,
                text.height_mm,
                text.rotation_rad.rem_euclid(std::f64::consts::TAU),
            ));
        }
        drawn.fills += layer.fills().len();
        for fill in layer.fills() {
            for ring in fill.rings() {
                for (at, point) in ring.iter().enumerate() {
                    drawn.fill_edges.push([*point, ring[(at + 1) % ring.len()]]);
                }
            }
        }
    }
    by_layer
        .retain(|_, drawn| !drawn.pieces.is_empty() || !drawn.texts.is_empty() || drawn.fills > 0);
    by_layer
}

fn near(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-6
}

/// How far `point` is from the straight piece `piece`.
fn on(point: [f64; 2], [a, b]: [[f64; 2]; 2]) -> f64 {
    ketchup_geometry::linalg::point_segment_distance2(point, a, b)
}

/// Whether both draw the same, up to 1e-6 mm.
fn assert_same(
    written: &std::collections::BTreeMap<String, Drawn>,
    edited: &std::collections::BTreeMap<String, Drawn>,
) {
    assert_eq!(
        written.keys().collect::<Vec<_>>(),
        edited.keys().collect::<Vec<_>>()
    );
    for (name, expected) in edited {
        let got = &written[name];
        assert_eq!(got.pieces.len(), expected.pieces.len(), "pieces of {name}");
        // A circle has no start: turned, its chords start elsewhere on it. Every end
        // lies on the other's lines, within the chords' sag.
        for (from, to) in [(got, expected), (expected, got)] {
            for point in from.pieces.iter().flatten() {
                assert!(
                    to.pieces.iter().any(|piece| on(*point, *piece) < 0.25),
                    "{name}: {point:?} not on the lines"
                );
            }
        }
        assert_eq!(got.fills, expected.fills, "fills of {name}");
        for (from, to) in [(got, expected), (expected, got)] {
            for point in from.fill_edges.iter().flatten() {
                assert!(
                    to.fill_edges.iter().any(|edge| on(*point, *edge) < 0.25),
                    "{name}: fill corner {point:?} not on the other's rings"
                );
            }
        }
        assert_eq!(got.texts.len(), expected.texts.len(), "texts of {name}");
        for text in &expected.texts {
            assert!(
                got.texts.iter().any(|other| other.0 == text.0
                    && near(other.1, text.1)
                    && (other.2 - text.2).abs() < 1e-6
                    && ((other.3 - text.3 + 1.0).rem_euclid(std::f64::consts::TAU) - 1.0).abs()
                        < 1e-9),
                "{name}: {text:?} not written, {:?}",
                got.texts
            );
        }
    }
}

#[test]
fn an_edited_drawing_written_as_dxf_reads_back_as_the_underlay_drew_it() {
    let source = source();
    let original = read(source.as_bytes());
    let lines = &original.lines;
    let names = &original.layers;
    let layers = names
        .iter()
        .enumerate()
        .map(|(index, name)| UnderlayLayer {
            name: name.clone(),
            tag: TagId(10 + index as u64),
        })
        .collect::<Vec<_>>();
    let id = |handle| id_of(lines, handle);
    let turn = similarity([500.0, 200.0], 30.0, 1.0, [0.0, 0.0], None);
    let mirror = similarity(
        [0.0, 0.0],
        0.0,
        1.0,
        [0.0, 0.0],
        Some([[0.0, 5000.0], [1.0, 5000.0]]),
    );
    let mut edits = UnderlayEdits::default();
    edits.removed_objects.insert(id(0xA0));
    edits.removed_objects.insert(id(0xA8));
    edits.moved_objects.insert(id(0xA1), turn);
    edits.moved_objects.insert(id(0xA2), mirror);
    edits.moved_objects.insert(id(0xA3), mirror);
    edits.added.push(AddedObject::Copy {
        of: id(0xA4),
        map: mirror,
    });
    edits.added.push(AddedObject::Copy {
        of: id(0xA7),
        map: turn,
    });
    edits.added.push(AddedObject::Copy {
        of: id(0xA0),
        map: turn,
    });
    let draw = |layer: &str, shape| AddedObject::Drawn {
        layer: layer.to_owned(),
        shape,
    };
    edits.added.extend([
        draw(
            "walls",
            DrawnShape::Polyline {
                points_mm: vec![[0.0, -1000.0], [3000.0, -1000.0]],
                closed: false,
            },
        ),
        draw(
            "walls",
            DrawnShape::Polyline {
                points_mm: vec![[0.0, -2000.0], [3000.0, -2000.0], [3000.0, -2500.0]],
                closed: true,
            },
        ),
        draw(
            "walls",
            DrawnShape::Arc {
                center_mm: [5000.0, -2000.0],
                radius_mm: 400.0,
                start_deg: 45.0,
                end_deg: 200.0,
            },
        ),
        draw(
            "doors",
            DrawnShape::Circle {
                center_mm: [6000.0, -2000.0],
                radius_mm: 150.0,
            },
        ),
        draw(
            "notes",
            DrawnShape::Text {
                anchor_mm: [100.0, -3000.0],
                height_mm: 200.0,
                rotation_deg: 15.0,
                text: "Kúpeľňa 1.02, 50%%".to_owned(),
            },
        ),
    ]);
    // The circle drawn is taken out again; the copies before it took an id for each object
    // they hold.
    let circle = lines
        .clone()
        .edited(&edits, &layers)
        .objects()
        .objects
        .iter()
        .position(|object| object.added_by == Some(6))
        .unwrap();
    assert!(circle > lines.objects().objects.len() + 6);
    edits.removed_objects.insert(u32::try_from(circle).unwrap());
    assert!(edits.is_valid());

    let written = write_edited_dxf(
        source.as_bytes(),
        DxfImportOptions::new(None),
        lines,
        &edits,
    )
    .unwrap();
    let text = String::from_utf8(written.clone()).unwrap();
    // What was not changed is there as it was.
    for kept in [
        HEADER[..HEADER.find("5\n200").unwrap()].to_owned(),
        TABLES.to_owned(),
        BLOCKS.to_owned(),
    ] {
        assert!(text.contains(&kept), "{kept}");
    }
    assert!(!text.contains("$HANDSEED\n5\n200\n"), "the seed moved on");
    assert!(!text.contains("\n5\nA0\n") && !text.contains("\n5\nA8\n"));
    assert!(
        text.contains("K\\U+00FApe\\U+013E\\U+0148a 1.02, 50%%%%%%"),
        "{text}"
    );
    // Every handle is its own.
    let handles = text
        .split('\n')
        .collect::<Vec<_>>()
        .chunks(2)
        .filter(|pair| pair[0].trim() == "5")
        .map(|pair| pair[1].to_owned())
        .collect::<Vec<_>>();
    let mut unique = handles.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), handles.len(), "{handles:?}");

    let again = read(&written);
    let edited = lines.clone().edited(&edits, &layers);
    assert_same(&drawn(&again.lines, &again.layers), &drawn(&edited, names));
}

/// A room is moved with its fill and its dimensions: hatches (a polyline boundary, edges
/// with a clockwise arc, a pattern of lines) and a dimension moved, turned, mirrored and
/// copied read back where the underlay drew them. Each dimension draws a block of its own,
/// with its record; the hatches no longer name what they were made from.
#[test]
fn moved_and_copied_hatches_and_dimensions_are_written_where_they_now_lie() {
    let source = source();
    let original = read(source.as_bytes());
    let lines = &original.lines;
    let names = &original.layers;
    let layers = names
        .iter()
        .enumerate()
        .map(|(index, name)| UnderlayLayer {
            name: name.clone(),
            tag: TagId(10 + index as u64),
        })
        .collect::<Vec<_>>();
    let id = |handle| id_of(lines, handle);
    let shift = similarity([100.0, 0.0], 0.0, 1.0, [0.0, 0.0], None);
    let turn = similarity([500.0, 200.0], 30.0, 1.0, [0.0, 0.0], None);
    let mirror = similarity(
        [0.0, 0.0],
        0.0,
        1.0,
        [0.0, 0.0],
        Some([[0.0, 5000.0], [1.0, 5000.0]]),
    );
    let mut edits = UnderlayEdits::default();
    edits.moved_objects.insert(id(0xA8), shift);
    edits.moved_objects.insert(id(0xA9), turn);
    edits.moved_objects.insert(id(0xAA), mirror);
    edits.moved_objects.insert(id(0xAB), turn);
    for (of, map) in [(0xA9, mirror), (0xAA, turn), (0xAB, mirror), (0xA8, turn)] {
        edits.added.push(AddedObject::Copy { of: id(of), map });
    }
    assert!(edits.is_valid());

    let written = write_edited_dxf(
        source.as_bytes(),
        DxfImportOptions::new(None),
        lines,
        &edits,
    )
    .unwrap();
    let text = String::from_utf8(written.clone()).unwrap();
    assert!(text.contains(BLOCKS.trim_end_matches("0\nENDSEC\n")));
    // Named by its record, its BLOCK (groups 2 and 3) and its dimension.
    for name in ["*D2", "*D3"] {
        assert_eq!(text.matches(&format!("\n{name}\n")).count(), 4, "{name}");
    }
    assert_eq!(text.matches("BLOCK_RECORD\n").count(), 4);
    assert!(!text.contains("97\n1\n330\nA7\n"), "{text}");
    let handles = text
        .split('\n')
        .collect::<Vec<_>>()
        .chunks(2)
        .filter(|pair| pair[0].trim() == "5")
        .map(|pair| pair[1].to_owned())
        .collect::<Vec<_>>();
    let mut unique = handles.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), handles.len(), "{handles:?}");

    let again = read(&written);
    let edited = lines.clone().edited(&edits, &layers);
    let drawn_again = drawn(&again.lines, &again.layers);
    assert_same(&drawn_again, &drawn(&edited, names));
    assert_eq!(drawn_again["walls"].fills, 4);
}

/// The records `kind` of a DXF text, each as its (code, value) pairs.
fn records_of(text: &str, kind: &str) -> Vec<Vec<(i32, String)>> {
    let lines = text.lines().map(str::trim).collect::<Vec<_>>();
    let mut records = Vec::new();
    for pair in lines.chunks(2) {
        let code = pair[0].parse::<i32>().unwrap();
        if code == 0 {
            records.push((pair[1] == kind, Vec::new()));
        } else if let Some((_, record)) = records.last_mut() {
            record.push((code, pair[1].to_owned()));
        }
    }
    records
        .into_iter()
        .filter_map(|(wanted, record)| wanted.then_some(record))
        .collect()
}

/// Review 2026-11-01 CD-100: the angles of an arc were written each by `rem_euclid`, so a
/// full turn collapsed. A hatch bounded by a whole circle, moved, was written `50 0 / 51 0`
/// (and mirrored `180 / 180`), which other readers take as an empty arc; a mirrored whole
/// ELLIPSE `41 0 / 42 0`. The span of every arc and elliptical arc is kept, read from the
/// DXF text itself, not through Kečup's own importer, which takes `0..0` as a full turn.
#[test]
fn whole_circles_and_ellipses_keep_their_full_turn_when_moved_or_mirrored() {
    let entities = concat!(
        "0\nSECTION\n2\nENTITIES\n",
        // A round column filled solid: one edge, the whole circle.
        "0\nHATCH\n5\nC0\n330\n1F\n100\nAcDbEntity\n8\nwalls\n100\nAcDbHatch\n10\n0\n20\n0\n30\n0\n",
        "210\n0\n220\n0\n230\n1\n2\nSOLID\n70\n1\n71\n0\n91\n1\n92\n1\n93\n1\n",
        "72\n2\n10\n1000\n20\n1000\n40\n300\n50\n0\n51\n360\n73\n1\n",
        "97\n0\n75\n0\n76\n1\n98\n0\n",
        // A filled ellipse: one edge, the whole elliptical arc, clockwise.
        "0\nHATCH\n5\nC1\n330\n1F\n100\nAcDbEntity\n8\nwalls\n100\nAcDbHatch\n10\n0\n20\n0\n30\n0\n",
        "210\n0\n220\n0\n230\n1\n2\nSOLID\n70\n1\n71\n0\n91\n1\n92\n1\n93\n1\n",
        "72\n3\n10\n3000\n20\n1000\n11\n500\n21\n0\n40\n0.5\n50\n0\n51\n360\n73\n0\n",
        "97\n0\n75\n0\n76\n1\n98\n0\n",
        "0\nELLIPSE\n5\nC2\n330\n1F\n100\nAcDbEntity\n8\nwalls\n100\nAcDbEllipse\n",
        "10\n5000\n20\n1000\n30\n0\n11\n600\n21\n0\n31\n0\n210\n0\n220\n0\n230\n1\n",
        "40\n0.5\n41\n0\n42\n6.283185307179586\n",
        "0\nARC\n5\nC3\n330\n1F\n100\nAcDbEntity\n8\nwalls\n100\nAcDbCircle\n",
        "10\n7000\n20\n1000\n30\n0\n40\n400\n100\nAcDbArc\n50\n270\n51\n90\n",
        "0\nENDSEC\n",
    );
    let source = format!("{HEADER}{TABLES}{entities}0\nEOF\n");
    let original = read(source.as_bytes());
    let lines = &original.lines;
    let shift = similarity([100.0, 0.0], 0.0, 1.0, [0.0, 0.0], None);
    let turn = similarity([500.0, 200.0], 30.0, 1.0, [0.0, 0.0], None);
    let mirror = similarity(
        [0.0, 0.0],
        0.0,
        1.0,
        [0.0, 0.0],
        Some([[0.0, 5000.0], [1.0, 5000.0]]),
    );
    let mut edits = UnderlayEdits::default();
    for (handle, moved) in [(0xC0, shift), (0xC1, turn), (0xC2, mirror), (0xC3, turn)] {
        edits.moved_objects.insert(id_of(lines, handle), moved);
        for map in [mirror, turn] {
            edits.added.push(AddedObject::Copy {
                of: id_of(lines, handle),
                map,
            });
        }
    }
    let written = write_edited_dxf(
        source.as_bytes(),
        DxfImportOptions::new(None),
        lines,
        &edits,
    )
    .unwrap();
    let text = String::from_utf8(written).unwrap();
    let value = |record: &[(i32, String)], code: i32| -> f64 {
        let found = record.iter().find(|(at, _)| *at == code);
        found
            .unwrap_or_else(|| panic!("no {code}"))
            .1
            .parse()
            .unwrap()
    };
    let hatches = records_of(&text, "HATCH");
    assert_eq!(hatches.len(), 6);
    for record in &hatches {
        let span = value(record, 51) - value(record, 50);
        assert!(
            (span - 360.0).abs() < 1e-9,
            "a hatch edge spans {span}: {record:?}"
        );
    }
    let ellipses = records_of(&text, "ELLIPSE");
    assert_eq!(ellipses.len(), 3);
    for record in &ellipses {
        let span = value(record, 42) - value(record, 41);
        assert!(
            (span - std::f64::consts::TAU).abs() < 1e-9,
            "an ellipse spans {span}: {record:?}"
        );
    }
    // An arc keeps its 180°, counterclockwise from its start.
    let arcs = records_of(&text, "ARC");
    assert_eq!(arcs.len(), 3);
    for record in &arcs {
        let span = (value(record, 51) - value(record, 50)).rem_euclid(360.0);
        assert!(
            (span - 180.0).abs() < 1e-9,
            "an arc spans {span}: {record:?}"
        );
    }
    let again = read(text.as_bytes());
    let edited = lines
        .clone()
        .edited(&edits, &underlay_layers(&original.layers));
    assert_same(
        &drawn(&again.lines, &again.layers),
        &drawn(&edited, &original.layers),
    );
}

/// Review 2026-11-02 CD-100: an ARC of a whole turn, `0 / 360`, turned by 30° was written
/// `30 / 390`, past one turn. A whole turn has no start to see: it stays `0 / 360`, turned,
/// mirrored or copied, as each whole edge of a hatch does.
#[test]
fn a_whole_turn_is_written_within_one_turn_when_turned_or_mirrored() {
    let entities = concat!(
        "0\nSECTION\n2\nENTITIES\n",
        "0\nARC\n5\nC4\n330\n1F\n100\nAcDbEntity\n8\nwalls\n100\nAcDbCircle\n",
        "10\n7000\n20\n1000\n30\n0\n40\n400\n100\nAcDbArc\n50\n0\n51\n360\n",
        "0\nHATCH\n5\nC5\n330\n1F\n100\nAcDbEntity\n8\nwalls\n100\nAcDbHatch\n10\n0\n20\n0\n30\n0\n",
        "210\n0\n220\n0\n230\n1\n2\nSOLID\n70\n1\n71\n0\n91\n1\n92\n1\n93\n1\n",
        "72\n2\n10\n1000\n20\n1000\n40\n300\n50\n0\n51\n360\n73\n1\n",
        "97\n0\n75\n0\n76\n1\n98\n0\n",
        "0\nENDSEC\n",
    );
    let source = format!("{HEADER}{TABLES}{entities}0\nEOF\n");
    let original = read(source.as_bytes());
    let lines = &original.lines;
    let turn = similarity([500.0, 200.0], 30.0, 1.0, [0.0, 0.0], None);
    let mirror = similarity(
        [0.0, 0.0],
        0.0,
        1.0,
        [0.0, 0.0],
        Some([[0.0, 5000.0], [1.0, 5000.0]]),
    );
    let mut edits = UnderlayEdits::default();
    for handle in [0xC4, 0xC5] {
        edits.moved_objects.insert(id_of(lines, handle), turn);
        edits.added.push(AddedObject::Copy {
            of: id_of(lines, handle),
            map: mirror,
        });
    }
    let written = write_edited_dxf(
        source.as_bytes(),
        DxfImportOptions::new(None),
        lines,
        &edits,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let text = String::from_utf8(written).unwrap();
    let records = [records_of(&text, "ARC"), records_of(&text, "HATCH")].concat();
    assert_eq!(records.len(), 4);
    for record in &records {
        let angle = |code: i32| {
            let (_, value) = record.iter().find(|(at, _)| *at == code).unwrap();
            value.parse::<f64>().unwrap()
        };
        assert_eq!([angle(50), angle(51)], [0.0, 360.0], "{record:?}");
    }
}

/// Review 2026-11-03 CD-140 / 2026-11-08 UL-241: an arc drawn `0..360` passed as drawable
/// and was written `0 / 0` (`30..390` as `30 / 30`, turned as `30 / 30` too), which ezdxf
/// and Kečup read as nothing. A whole turn drawn, turned or not, is written `0 / 360`; an
/// arc of no span is not drawable. Review 2026-11-09 UL-300: an arc back by a whole turn,
/// `360..0` or `180..-180`, is a circle too, as read.
#[test]
fn a_whole_turn_drawn_is_written_as_one_and_an_arc_of_no_span_is_not_drawable() {
    let source = source();
    let original = read(source.as_bytes());
    let lines = &original.lines;
    let whole = |start_deg: f64, end_deg: f64| DrawnShape::Arc {
        center_mm: [5000.0, -2000.0],
        radius_mm: 400.0,
        start_deg,
        end_deg,
    };
    assert!(whole(0.0, 360.0).is_valid() && whole(30.0, 390.0).is_valid());
    assert!(!whole(30.0, 30.0).is_valid() && !whole(0.0, 0.0).is_valid());
    // Review 2026-11-09 UL-301: the refusal says what an arc needs.
    let refusal = UnderlayObjectError::InvalidShape(0).to_string();
    assert!(
        refusal.contains("an arc whose end is not its start"),
        "{refusal}"
    );
    let turned =
        whole(90.0, 450.0).transformed(&similarity([500.0, 200.0], 30.0, 1.0, [0.0, 0.0], None));
    let mirrored = whole(0.0, 360.0).transformed(&similarity(
        [0.0, 0.0],
        0.0,
        1.0,
        [0.0, 0.0],
        Some([[0.0, 5000.0], [1.0, 5000.0]]),
    ));
    let mut edits = UnderlayEdits::default();
    for shape in [
        whole(0.0, 360.0),
        whole(30.0, 390.0),
        whole(360.0, 0.0),
        whole(180.0, -180.0),
        turned,
        mirrored,
    ] {
        assert!(shape.is_valid(), "{shape:?}");
        edits.added.push(AddedObject::Drawn {
            layer: "walls".to_owned(),
            shape,
        });
    }
    assert!(edits.is_valid());
    let written = write_edited_dxf(
        source.as_bytes(),
        DxfImportOptions::new(None),
        lines,
        &edits,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let text = String::from_utf8(written).unwrap();
    let drawn: Vec<_> = records_of(&text, "ARC")
        .into_iter()
        .filter(|record| {
            record
                .iter()
                .any(|(code, value)| *code == 40 && value == "400")
        })
        .collect();
    assert_eq!(drawn.len(), 6, "{text}");
    for record in &drawn {
        let angle = |code: i32| {
            let (_, value) = record.iter().find(|(at, _)| *at == code).unwrap();
            value.parse::<f64>().unwrap()
        };
        assert_eq!([angle(50), angle(51)], [0.0, 360.0], "{record:?}");
    }
}

fn underlay_layers(names: &[String]) -> Vec<UnderlayLayer> {
    names
        .iter()
        .enumerate()
        .map(|(index, name)| UnderlayLayer {
            name: name.clone(),
            tag: TagId(10 + index as u64),
        })
        .collect()
}

/// Review 2026-10-31 P3: a dimension block is placed from its base point, the dimension
/// moved by its clone point (group 12). A turned or mirrored dimension whose block has a
/// base point read back away from where the underlay drew it, as the block written for it
/// kept the base point of the original.
#[test]
fn turned_dimensions_whose_block_has_a_base_point_are_written_where_they_now_lie() {
    let source = source()
        .replace(
            "2\n*D1\n70\n1\n10\n0\n20\n0\n",
            "2\n*D1\n70\n1\n10\n400\n20\n300\n",
        )
        .replace(
            "11\n8500\n21\n2100\n31\n0\n70\n33\n",
            "11\n8500\n21\n2100\n31\n0\n12\n400\n22\n300\n32\n0\n70\n33\n",
        );
    let original = read(source.as_bytes());
    let plain = read(self::source().as_bytes());
    let names = &original.layers;
    assert_same(
        &drawn(&original.lines, names),
        &drawn(&plain.lines, &plain.layers),
    );
    let lines = &original.lines;
    let layers = names
        .iter()
        .enumerate()
        .map(|(index, name)| UnderlayLayer {
            name: name.clone(),
            tag: TagId(10 + index as u64),
        })
        .collect::<Vec<_>>();
    let dimension = id_of(lines, 0xA9);
    let turn = similarity([500.0, 200.0], 30.0, 1.0, [0.0, 0.0], None);
    let mirror = similarity(
        [0.0, 0.0],
        0.0,
        1.0,
        [0.0, 0.0],
        Some([[0.0, 5000.0], [1.0, 5000.0]]),
    );
    let mut edits = UnderlayEdits::default();
    edits.moved_objects.insert(dimension, turn);
    edits.added.push(AddedObject::Copy {
        of: dimension,
        map: mirror,
    });
    assert!(edits.is_valid());

    let written = write_edited_dxf(
        source.as_bytes(),
        DxfImportOptions::new(None),
        lines,
        &edits,
    )
    .unwrap();
    let again = read(&written);
    let edited = lines.clone().edited(&edits, &layers);
    assert_same(&drawn(&again.lines, &again.layers), &drawn(&edited, names));
}

/// Review 2026-10-29 CD-69: one moved entity of extrusion −Z, as AutoCAD's Mirror leaves
/// arcs, polylines and texts, refused the export of the whole drawing. Its points are in
/// an object coordinate system whose x is the world's −x; it is mapped there, and a line,
/// whose points are the world's, as it is.
#[test]
fn moved_entities_of_extrusion_minus_z_are_written_where_they_now_lie() {
    let minus_z = "210\n0\n220\n0\n230\n-1\n";
    let entities = ENTITIES
        .replace(
            "10\n0\n20\n0\n30\n0\n11\n4000\n21\n0\n31\n0\n",
            &format!("10\n0\n20\n0\n30\n0\n11\n4000\n21\n0\n31\n0\n{minus_z}"),
        )
        .replace(
            "10\n4000\n20\n2000\n30\n0\n40\n1000\n100\nAcDbArc\n50\n0\n51\n90\n",
            &format!(
                "10\n-4000\n20\n2000\n30\n0\n40\n1000\n{minus_z}100\nAcDbArc\n50\n90\n51\n180\n"
            ),
        )
        .replace(
            "90\n3\n70\n1\n10\n0\n20\n3000\n42\n0.5\n10\n1000\n20\n3000\n10\n1000\n20\n4000\n",
            &format!(
                "90\n3\n70\n1\n10\n0\n20\n3000\n42\n-0.5\n10\n-1000\n20\n3000\n\
                 10\n-1000\n20\n4000\n{minus_z}"
            ),
        )
        .replace(
            "10\n500\n20\n500\n30\n0\n40\n250\n1\nWC 1.02\n",
            &format!("10\n-500\n20\n500\n30\n0\n40\n250\n1\nWC 1.02\n50\n180\n{minus_z}"),
        );
    let flipped = format!("{HEADER}{TABLES}{BLOCKS}{entities}0\nEOF\n");
    let original = read(flipped.as_bytes());
    let lines = &original.lines;
    let names = &original.layers;
    // The same drawing as the one of extrusion +Z.
    let plain = read(source().as_bytes());
    assert_same(&drawn(lines, names), &drawn(&plain.lines, &plain.layers));
    let layers = names
        .iter()
        .enumerate()
        .map(|(index, name)| UnderlayLayer {
            name: name.clone(),
            tag: TagId(10 + index as u64),
        })
        .collect::<Vec<_>>();
    let turn = similarity([500.0, 200.0], 30.0, 1.0, [0.0, 0.0], None);
    let mirror = similarity(
        [0.0, 0.0],
        0.0,
        1.0,
        [0.0, 0.0],
        Some([[0.0, 5000.0], [1.0, 5000.0]]),
    );
    let mut edits = UnderlayEdits::default();
    edits.moved_objects.insert(id_of(lines, 0xA0), turn);
    edits.moved_objects.insert(id_of(lines, 0xA1), turn);
    edits.moved_objects.insert(id_of(lines, 0xA2), mirror);
    edits.moved_objects.insert(id_of(lines, 0xA3), turn);
    for handle in [0xA1, 0xA2, 0xA3] {
        edits.added.push(AddedObject::Copy {
            of: id_of(lines, handle),
            map: mirror,
        });
    }

    let written = write_edited_dxf(
        flipped.as_bytes(),
        DxfImportOptions::new(None),
        lines,
        &edits,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let again = read(&written);
    let edited = lines.clone().edited(&edits, &layers);
    assert_same(&drawn(&again.lines, &again.layers), &drawn(&edited, names));
}

/// Review 2026-10-31 P3 (the rest of CD-69): a moved hatch of extrusion −Z still refused
/// the export of the whole drawing. Its boundaries, seed points and pattern lie in the
/// object coordinate system whose x is the world's −x, and are mapped there.
#[test]
fn moved_hatches_of_extrusion_minus_z_are_written_where_they_now_lie() {
    let minus_z = "210\n0\n220\n0\n230\n-1\n";
    let entities = ENTITIES
        .replace(
            "210\n0\n220\n0\n230\n1\n2\nSOLID\n70\n1\n71\n0\n91\n1\n92\n2\n72\n0\n73\n1\n93\n4\n\
             10\n7000\n20\n0\n10\n8000\n20\n0\n10\n8000\n20\n1000\n10\n7000\n20\n1000\n",
            &format!(
                "{minus_z}2\nSOLID\n70\n1\n71\n0\n91\n1\n92\n2\n72\n0\n73\n1\n93\n4\n\
                 10\n-7000\n20\n0\n10\n-8000\n20\n0\n10\n-8000\n20\n1000\n10\n-7000\n20\n1000\n"
            ),
        )
        .replace(
            "210\n0\n220\n0\n230\n1\n2\nUSER\n70\n0\n71\n0\n91\n1\n92\n1\n93\n4\n\
             72\n1\n10\n12000\n20\n0\n11\n13000\n21\n0\n\
             72\n1\n10\n13000\n20\n0\n11\n13000\n21\n1000\n\
             72\n1\n10\n13000\n20\n1000\n11\n12000\n21\n1000\n\
             72\n1\n10\n12000\n20\n1000\n11\n12000\n21\n0\n",
            &format!(
                "{minus_z}2\nUSER\n70\n0\n71\n0\n91\n1\n92\n1\n93\n4\n\
                 72\n1\n10\n-12000\n20\n0\n11\n-13000\n21\n0\n\
                 72\n1\n10\n-13000\n20\n0\n11\n-13000\n21\n1000\n\
                 72\n1\n10\n-13000\n20\n1000\n11\n-12000\n21\n1000\n\
                 72\n1\n10\n-12000\n20\n1000\n11\n-12000\n21\n0\n"
            ),
        )
        .replace(
            "98\n1\n10\n12500\n20\n500\n",
            "98\n1\n10\n-12500\n20\n500\n",
        );
    let flipped = format!("{HEADER}{TABLES}{BLOCKS}{entities}0\nEOF\n");
    assert_ne!(flipped, source());
    let original = read(flipped.as_bytes());
    let lines = &original.lines;
    let names = &original.layers;
    let plain = read(source().as_bytes());
    assert_same(&drawn(lines, names), &drawn(&plain.lines, &plain.layers));
    let layers = names
        .iter()
        .enumerate()
        .map(|(index, name)| UnderlayLayer {
            name: name.clone(),
            tag: TagId(10 + index as u64),
        })
        .collect::<Vec<_>>();
    let turn = similarity([500.0, 200.0], 30.0, 1.0, [0.0, 0.0], None);
    let mirror = similarity(
        [0.0, 0.0],
        0.0,
        1.0,
        [0.0, 0.0],
        Some([[0.0, 5000.0], [1.0, 5000.0]]),
    );
    let mut edits = UnderlayEdits::default();
    for handle in [0xA8, 0xAB] {
        edits.moved_objects.insert(id_of(lines, handle), turn);
        edits.added.push(AddedObject::Copy {
            of: id_of(lines, handle),
            map: mirror,
        });
    }
    let written = write_edited_dxf(
        flipped.as_bytes(),
        DxfImportOptions::new(None),
        lines,
        &edits,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let again = read(&written);
    let edited = lines.clone().edited(&edits, &layers);
    assert_same(&drawn(&again.lines, &again.layers), &drawn(&edited, names));
}

/// The number of group `code` in `record`, the `nth` of them.
fn group(record: &str, code: &str, nth: usize) -> f64 {
    let lines = record.lines().collect::<Vec<_>>();
    let values = lines
        .chunks(2)
        .filter(|pair| pair[0] == code)
        .map(|pair| pair[1].trim().parse::<f64>().unwrap())
        .collect::<Vec<_>>();
    *values
        .get(nth)
        .unwrap_or_else(|| panic!("no group {code} #{nth} in {record}"))
}

/// Review 2026-10-29 CD-70: the MTEXT inside a multi-line attribute had its direction
/// mapped as a point; the world points, displacements, directions and distances of
/// extended data were left as read; and a mirrored text kept its slant.
#[test]
fn moved_entities_map_embedded_text_extended_data_and_slant() {
    let entities = ENTITIES
        .replace(
            "100\nAcDbAttribute\n2\nNAME\n70\n0\n",
            "100\nAcDbAttribute\n2\nNAME\n70\n0\n101\nEmbedded Object\n\
             10\n2100\n20\n100\n30\n0\n40\n100\n41\n800\n46\n0\n71\n1\n72\n5\n\
             11\n1\n21\n0\n31\n0\n",
        )
        .replace(
            "10\n0\n20\n0\n30\n0\n11\n4000\n21\n0\n31\n0\n",
            "10\n0\n20\n0\n30\n0\n11\n4000\n21\n0\n31\n0\n1001\nKETCHUP\n\
             1010\n7\n1020\n7\n1030\n0\n1011\n100\n1021\n0\n1031\n0\n\
             1012\n10\n1022\n0\n1032\n0\n1013\n1\n1023\n0\n1033\n0\n\
             1040\n3\n1041\n50\n1042\n2\n",
        )
        .replace("1\nWC 1.02\n", "1\nWC 1.02\n51\n15\n");
    let source = format!("{HEADER}{TABLES}{BLOCKS}{entities}0\nEOF\n");
    let original = read(source.as_bytes());
    let lines = &original.lines;
    let turn = similarity([1000.0, 0.0], 90.0, 2.0, [0.0, 0.0], None);
    let mirror = similarity(
        [0.0, 0.0],
        0.0,
        1.0,
        [0.0, 0.0],
        Some([[0.0, 5000.0], [1.0, 5000.0]]),
    );
    let mut edits = UnderlayEdits::default();
    edits.moved_objects.insert(id_of(lines, 0xA0), turn);
    edits.moved_objects.insert(id_of(lines, 0xA3), mirror);
    edits.moved_objects.insert(id_of(lines, 0xA4), turn);

    let written = write_edited_dxf(
        source.as_bytes(),
        DxfImportOptions::new(None),
        lines,
        &edits,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let text = String::from_utf8(written).unwrap();
    let [[a, b, x], [c, d, y]] = turn;
    let close = |got: f64, wanted: f64| assert!((got - wanted).abs() < 1e-6, "{got} ≠ {wanted}");
    // The attribute's embedded text: its point moved, its direction only turned.
    let attribute = entity(&text, "A5");
    close(group(&attribute, "10", 1), a * 2100.0 + b * 100.0 + x);
    close(group(&attribute, "20", 1), c * 2100.0 + d * 100.0 + y);
    close(group(&attribute, "11", 0), a);
    close(group(&attribute, "21", 0), c);
    close(group(&attribute, "40", 1), 200.0);
    close(group(&attribute, "41", 0), 1600.0);
    // The line's extended data.
    let line = entity(&text, "A0");
    close(group(&line, "1010", 0), 7.0);
    close(group(&line, "1011", 0), a * 100.0 + x);
    close(group(&line, "1021", 0), c * 100.0 + y);
    close(group(&line, "1012", 0), a * 10.0);
    close(group(&line, "1022", 0), c * 10.0);
    close(group(&line, "1013", 0), a / 2.0);
    close(group(&line, "1023", 0), c / 2.0);
    close(group(&line, "1040", 0), 3.0);
    close(group(&line, "1041", 0), 100.0);
    close(group(&line, "1042", 0), 4.0);
    // The mirrored text slants the other way.
    close(group(&entity(&text, "A3"), "51", 0), 345.0);
}

/// Review 2026-10-31 P3: a stretched line (trim, extend) scaled the distances and
/// scale factors of its extended data (1041, 1042) and its displacements (1012) by how
/// much longer it became, as if the drawing had been scaled. A stretch reshapes the line;
/// its data keep their size, as its widths do.
#[test]
fn a_stretched_line_keeps_the_sizes_of_its_extended_data() {
    let entities = ENTITIES.replace(
        "10\n0\n20\n0\n30\n0\n11\n4000\n21\n0\n31\n0\n",
        "10\n0\n20\n0\n30\n0\n11\n4000\n21\n0\n31\n0\n1001\nKETCHUP\n\
         1012\n10\n1022\n0\n1032\n0\n1041\n50\n1042\n2\n",
    );
    let source = format!("{HEADER}{TABLES}{BLOCKS}{entities}0\nEOF\n");
    let original = read(source.as_bytes());
    let mut edits = UnderlayEdits::default();
    edits.stretched_objects.insert(
        id_of(&original.lines, 0xA0),
        [[0.5, 0.0, 0.0], [0.0, 0.5, 0.0]],
    );
    let written = write_edited_dxf(
        source.as_bytes(),
        DxfImportOptions::new(None),
        &original.lines,
        &edits,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let line = entity(&String::from_utf8(written).unwrap(), "A0");
    let close = |got: f64, wanted: f64| assert!((got - wanted).abs() < 1e-6, "{got} ≠ {wanted}");
    close(group(&line, "11", 0), 2000.0);
    close(group(&line, "1012", 0), 10.0);
    close(group(&line, "1041", 0), 50.0);
    close(group(&line, "1042", 0), 2.0);
}

/// Groups, draw order and the extension dictionary of the line A0, which has data.
const OBJECTS: &str = concat!(
    "0\nSECTION\n2\nOBJECTS\n",
    "0\nDICTIONARY\n5\nC\n330\n0\n100\nAcDbDictionary\n3\nACAD_GROUP\n350\nD\n",
    "0\nDICTIONARY\n5\nD\n330\nC\n100\nAcDbDictionary\n3\nWALL1\n350\nE\n3\nDOOR\n350\nF\n",
    "0\nGROUP\n5\nE\n102\n{ACAD_REACTORS\n330\nD\n102\n}\n330\nD\n100\nAcDbGroup\n",
    "300\n\n70\n0\n71\n1\n340\nA0\n340\nA1\n",
    "0\nGROUP\n5\nF\n330\nD\n100\nAcDbGroup\n300\n\n70\n0\n71\n1\n340\nA4\n",
    "0\nDICTIONARY\n5\nB0\n330\nA0\n100\nAcDbDictionary\n3\nDATA\n360\nB1\n",
    "0\nXRECORD\n5\nB1\n330\nB0\n100\nAcDbXrecord\n1\nhello\n",
    "0\nSORTENTSTABLE\n5\nB2\n330\nC\n100\nAcDbSortentsTable\n331\nA0\n5\nB3\n331\nA1\n5\nB4\n",
    "0\nENDSEC\n",
);

/// Review 2026-10-29 CD-60: entities taken out leave no reference in the OBJECTS section —
/// a group keeps its other members, draw order its other entries, and the extension
/// dictionary of a removed entity goes with it, with what that dictionary owns.
#[test]
fn removed_entities_leave_no_reference_in_the_objects() {
    let entities = ENTITIES.replace(
        "0\nLINE\n5\nA0\n330\n1F\n",
        "0\nLINE\n5\nA0\n102\n{ACAD_XDICTIONARY\n360\nB0\n102\n}\n330\n1F\n",
    );
    let source = format!("{HEADER}{TABLES}{BLOCKS}{entities}{OBJECTS}0\nEOF\n");
    let original = read(source.as_bytes());
    let lines = &original.lines;
    let mut edits = UnderlayEdits::default();
    edits.removed_objects.insert(id_of(lines, 0xA0));
    edits.removed_objects.insert(id_of(lines, 0xA4));

    let written = write_edited_dxf(
        source.as_bytes(),
        DxfImportOptions::new(None),
        lines,
        &edits,
    )
    .unwrap();
    let text = String::from_utf8(written).unwrap();
    let objects = &text[text.find("OBJECTS\n").unwrap()..];
    assert_eq!(
        objects,
        concat!(
            "OBJECTS\n",
            "0\nDICTIONARY\n5\nC\n330\n0\n100\nAcDbDictionary\n3\nACAD_GROUP\n350\nD\n",
            "0\nDICTIONARY\n5\nD\n330\nC\n100\nAcDbDictionary\n3\nWALL1\n350\nE\n3\nDOOR\n350\nF\n",
            "0\nGROUP\n5\nE\n102\n{ACAD_REACTORS\n330\nD\n102\n}\n330\nD\n100\nAcDbGroup\n",
            "300\n\n70\n0\n71\n1\n340\nA1\n",
            "0\nGROUP\n5\nF\n330\nD\n100\nAcDbGroup\n300\n\n70\n0\n71\n1\n",
            "0\nSORTENTSTABLE\n5\nB2\n330\nC\n100\nAcDbSortentsTable\n331\nA1\n5\nB4\n",
            "0\nENDSEC\n0\nEOF\n",
        )
    );
}

/// Review 2026-10-29 CD-68: a removed entity was still named by the associative hatch
/// bounded by it and by the dimension association measuring it. The hatch keeps its fill
/// and stops following the entity; the association goes, and the dimension (here moved)
/// no longer names it as a reactor.
#[test]
fn removed_entities_leave_no_reference_in_hatches_and_dimension_associations() {
    let entities = ENTITIES.replace(
        "0\nDIMENSION\n5\nA9\n330\n1F\n",
        "0\nDIMENSION\n5\nA9\n102\n{ACAD_REACTORS\n330\nB5\n102\n}\n330\n1F\n",
    );
    let objects = OBJECTS.replace(
        "0\nENDSEC\n",
        concat!(
            "0\nDIMASSOC\n5\nB5\n330\nA9\n100\nAcDbDimAssoc\n330\nA9\n90\n1\n70\n0\n71\n0\n",
            "1\nAcDbOsnapPointRef\n72\n1\n331\nA0\n73\n0\n40\n0\n10\n0\n20\n0\n30\n0\n75\n0\n",
            "0\nENDSEC\n",
        ),
    );
    let source = format!("{HEADER}{TABLES}{BLOCKS}{entities}{objects}0\nEOF\n");
    let original = read(source.as_bytes());
    let lines = &original.lines;
    let mut edits = UnderlayEdits::default();
    edits.removed_objects.insert(id_of(lines, 0xA0));
    edits.removed_objects.insert(id_of(lines, 0xA7));
    edits
        .moved_objects
        .insert(id_of(lines, 0xA9), [[1.0, 0.0, 0.0], [0.0, 1.0, 1000.0]]);

    let written = write_edited_dxf(
        source.as_bytes(),
        DxfImportOptions::new(None),
        lines,
        &edits,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let text = String::from_utf8(written.clone()).unwrap();
    for gone in ["A0", "A7", "B5"] {
        let named = records(&text)
            .into_iter()
            .filter(|record| {
                let lines = record.lines().collect::<Vec<_>>();
                lines.chunks(2).any(|pair| {
                    pair[1] == gone
                        && pair[0]
                            .parse::<i32>()
                            .is_ok_and(|code| code == 5 || (330..=369).contains(&code))
                })
            })
            .collect::<Vec<_>>();
        assert_eq!(named, Vec::<String>::new(), "{gone}");
    }
    let hatch = entity(&text, "AA");
    assert!(hatch.contains("\n71\n0\n"), "{hatch}");
    assert!(hatch.contains("\n97\n0\n"), "{hatch}");
    assert!(entity(&text, "A9").contains("\n100\nAcDbEntity\n"));
    let again = read(&written);
    assert_eq!(
        again.lines.objects().objects.len() + 2,
        lines.objects().objects.len()
    );
}

/// The drawing with the hatch AA following the circle A7 and the dimension A9 measuring
/// the line A0 through the association B5, each naming the other as a reactor.
fn associated() -> String {
    let entities = ENTITIES
        .replace(
            "0\nDIMENSION\n5\nA9\n330\n1F\n",
            "0\nDIMENSION\n5\nA9\n102\n{ACAD_REACTORS\n330\nB5\n102\n}\n330\n1F\n",
        )
        .replace(
            "0\nLINE\n5\nA0\n330\n1F\n",
            "0\nLINE\n5\nA0\n102\n{ACAD_REACTORS\n330\nB5\n102\n}\n330\n1F\n",
        )
        .replace(
            "0\nCIRCLE\n5\nA7\n330\n1F\n",
            "0\nCIRCLE\n5\nA7\n102\n{ACAD_REACTORS\n330\nAA\n102\n}\n330\n1F\n",
        );
    let objects = OBJECTS.replace(
        "0\nENDSEC\n",
        concat!(
            "0\nDIMASSOC\n5\nB5\n330\nA9\n100\nAcDbDimAssoc\n330\nA9\n90\n1\n70\n0\n71\n0\n",
            "1\nAcDbOsnapPointRef\n72\n1\n331\nA0\n73\n0\n40\n0\n10\n0\n20\n0\n30\n0\n75\n0\n",
            "0\nENDSEC\n",
        ),
    );
    format!("{HEADER}{TABLES}{BLOCKS}{entities}{objects}0\nEOF\n")
}

/// Review 2026-10-31 CD-80: a hatch kept its association with a boundary moved away from
/// it (71 1 and the 330 of the boundary), and a dimension association stayed with a
/// measured entity moved apart: AutoCAD would rebuild or break them at the next edit.
/// Moved apart, the hatch stops following (71 0, no boundary named either way) and the
/// association goes; moved together by one map, both stay.
#[test]
fn associations_of_entities_moved_apart_are_let_go() {
    let source = associated();
    let original = read(source.as_bytes());
    let lines = &original.lines;
    let away = [[1.0, 0.0, 5000.0], [0.0, 1.0, 0.0]];
    let write = |moved: &[u64]| {
        let mut edits = UnderlayEdits::default();
        for handle in moved {
            edits.moved_objects.insert(id_of(lines, *handle), away);
        }
        let written = write_edited_dxf(
            source.as_bytes(),
            DxfImportOptions::new(None),
            lines,
            &edits,
        )
        .unwrap_or_else(|error| panic!("{error}"));
        String::from_utf8(written).unwrap()
    };
    let names = |record: &str, handle: &str| {
        record
            .lines()
            .collect::<Vec<_>>()
            .chunks(2)
            .any(|pair| pair[1] == handle && pair[0].parse::<i32>().is_ok_and(|c| c >= 330))
    };

    // The boundary and the measured line moved alone.
    let text = write(&[0xA7, 0xA0]);
    let hatch = entity(&text, "AA");
    assert!(
        hatch.contains("\n71\n0\n") && hatch.contains("\n97\n0\n"),
        "{hatch}"
    );
    assert!(!names(&hatch, "A7"), "{hatch}");
    assert!(
        !names(&entity(&text, "A7"), "AA"),
        "the circle's reactor goes"
    );
    assert!(!text.contains("DIMASSOC"), "{text}");
    assert!(!names(&entity(&text, "A9"), "B5") && !names(&entity(&text, "A0"), "B5"));

    // The hatch and the dimension moved alone: the same.
    let text = write(&[0xAA, 0xA9]);
    assert!(entity(&text, "AA").contains("\n71\n0\n"));
    assert!(!names(&entity(&text, "A7"), "AA"));
    assert!(!text.contains("DIMASSOC"));

    // Moved together by one map, the association stays. Review 2026-11-01 CD-105: so
    // does the hatch's, each still naming the other.
    let text = write(&[0xA7, 0xAA, 0xA0, 0xA9]);
    assert!(text.contains("DIMASSOC") && names(&entity(&text, "A9"), "B5"));
    assert!(names(&entity(&text, "A0"), "B5"));
    let hatch = entity(&text, "AA");
    assert!(
        hatch.contains("\n71\n1\n") && hatch.contains("\n97\n1\n") && names(&hatch, "A7"),
        "{hatch}"
    );
    assert!(names(&entity(&text, "A7"), "AA"));
    // Moved by another map than its boundary, it lets go.
    let mut edits = UnderlayEdits::default();
    edits.moved_objects.insert(id_of(lines, 0xA7), away);
    edits
        .moved_objects
        .insert(id_of(lines, 0xAA), [[1.0, 0.0, 0.0], [0.0, 1.0, 5000.0]]);
    let written = write_edited_dxf(
        source.as_bytes(),
        DxfImportOptions::new(None),
        lines,
        &edits,
    )
    .unwrap();
    let text = String::from_utf8(written).unwrap();
    assert!(entity(&text, "AA").contains("\n71\n0\n"));
    assert!(!names(&entity(&text, "A7"), "AA"));
    // Nothing moved: everything follows as read.
    let text = write(&[]);
    assert!(entity(&text, "AA").contains("\n71\n1\n"));
    assert!(names(&entity(&text, "A7"), "AA") && text.contains("DIMASSOC"));
}

/// Review 2026-10-31 CD-81: removing an entity took its handle out of every record of the
/// OBJECTS section, an application's XRECORD too, so `90 2 / 330 A0 / 330 A1` became
/// `90 2 / 330 A1`, its count and positions wrong for whoever reads it. Records of a
/// structure not known to Kečup keep their places, the removed handle written as 0.
#[test]
fn removing_an_entity_keeps_the_places_of_application_data() {
    let objects = OBJECTS.replace(
        "0\nENDSEC\n",
        concat!(
            "0\nXRECORD\n5\nB7\n330\nC\n100\nAcDbXrecord\n90\n2\n330\nA0\n330\nA1\n",
            "0\nACME_LINK\n5\nB8\n330\nC\n100\nAcmeLink\n340\nA0\n1\nfrom\n",
            "0\nENDSEC\n",
        ),
    );
    let source = format!("{HEADER}{TABLES}{BLOCKS}{ENTITIES}{objects}0\nEOF\n");
    let original = read(source.as_bytes());
    let lines = &original.lines;
    let mut edits = UnderlayEdits::default();
    edits.removed_objects.insert(id_of(lines, 0xA0));
    let written = write_edited_dxf(
        source.as_bytes(),
        DxfImportOptions::new(None),
        lines,
        &edits,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let text = String::from_utf8(written).unwrap();
    assert!(
        entity(&text, "B7").ends_with("\n90\n2\n330\n0\n330\nA1\n"),
        "{}",
        entity(&text, "B7")
    );
    assert!(
        entity(&text, "B8").contains("\n340\n0\n1\nfrom\n"),
        "{}",
        entity(&text, "B8")
    );
    // A group of known structure still loses the member.
    assert!(!names_member(&entity(&text, "E"), "A0"));
}

fn names_member(record: &str, handle: &str) -> bool {
    record.contains(&format!("\n340\n{handle}\n"))
}

/// A dashed red LINE of lineweight 50 with extended data, two lines across it, and an
/// LWPOLYLINE 20 wide along it; a group names the line and the polyline.
const SHAPED: &str = concat!(
    "0\nSECTION\n2\nENTITIES\n",
    "0\nLINE\n5\nC0\n330\n1F\n100\nAcDbEntity\n8\nwalls\n6\nDASHED\n62\n1\n370\n50\n",
    "100\nAcDbLine\n10\n0\n20\n0\n30\n0\n11\n4000\n21\n0\n31\n0\n1001\nKETCHUP\n1000\nwall-7\n",
    "0\nLINE\n5\nC1\n330\n1F\n100\nAcDbEntity\n8\nwalls\n100\nAcDbLine\n",
    "10\n1000\n20\n-500\n30\n0\n11\n1000\n21\n1500\n31\n0\n",
    "0\nLINE\n5\nC2\n330\n1F\n100\nAcDbEntity\n8\nwalls\n100\nAcDbLine\n",
    "10\n3000\n20\n-500\n30\n0\n11\n3000\n21\n1500\n31\n0\n",
    "0\nLWPOLYLINE\n5\nC3\n330\n1F\n100\nAcDbEntity\n8\nwalls\n62\n3\n100\nAcDbPolyline\n",
    "90\n2\n70\n0\n43\n20\n10\n0\n20\n1000\n10\n4000\n20\n1000\n",
    "0\nENDSEC\n",
    "0\nSECTION\n2\nOBJECTS\n",
    "0\nDICTIONARY\n5\nC\n330\n0\n100\nAcDbDictionary\n3\nACAD_GROUP\n350\nD\n",
    "0\nDICTIONARY\n5\nD\n330\nC\n100\nAcDbDictionary\n3\nWALL1\n350\nE\n",
    "0\nGROUP\n5\nE\n330\nD\n100\nAcDbGroup\n300\n\n70\n0\n71\n1\n340\nC0\n340\nC3\n",
    "0\nENDSEC\n",
);

/// The records of `text`, each from its `0` group to the next, with group codes unpadded.
fn records(text: &str) -> Vec<String> {
    let lines = text.lines().collect::<Vec<_>>();
    let mut records = Vec::<String>::new();
    for pair in lines.chunks(2) {
        let code = pair[0].trim();
        if code == "0" {
            records.push(String::new());
        }
        if let Some(record) = records.last_mut() {
            record.push_str(&format!("{code}\n{}\n", pair.get(1).unwrap_or(&"")));
        }
    }
    records
}

/// The record of handle `handle` in `text`.
fn entity(text: &str, handle: &str) -> String {
    records(text)
        .into_iter()
        .find(|record| record.contains(&format!("\n5\n{handle}\n")))
        .unwrap_or_else(|| panic!("no entity {handle}"))
}

#[test]
fn trim_straight_middle_keeps_untouched_semicircle() {
    use ketchup_model::document::DocumentStore;
    use ketchup_model::graph::sha256_bytes;
    use ketchup_model::underlay::{object_query::ObjectIndex, plan_underlay, trim::plan_trim};

    for bulge in [1, -1] {
        let source = format!(
            "{HEADER}0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n2\n\
             0\nLAYER\n5\n21\n2\nrim\n70\n0\n62\n7\n6\nCONTINUOUS\n\
             0\nLAYER\n5\n22\n2\naxis\n70\n0\n62\n7\n6\nCONTINUOUS\n0\nENDTAB\n0\nENDSEC\n\
             0\nSECTION\n2\nENTITIES\n\
             0\nLWPOLYLINE\n5\nA1\n100\nAcDbEntity\n8\nrim\n100\nAcDbPolyline\n90\n3\n70\n0\n\
             10\n0\n20\n0\n42\n{bulge}\n10\n100\n20\n0\n10\n250\n20\n0\n\
             0\nLINE\n5\nA2\n100\nAcDbEntity\n8\naxis\n100\nAcDbLine\n10\n150\n20\n-30\n11\n150\n21\n30\n\
             0\nLINE\n5\nA3\n100\nAcDbEntity\n8\naxis\n100\nAcDbLine\n10\n200\n20\n-30\n11\n200\n21\n30\n\
             0\nENDSEC\n0\nEOF\n"
        );
        let original = read(source.as_bytes());
        let blob = original.lines.encode_readable().unwrap();
        let lines = UnderlayLines::decode(&blob, original.layers.len()).unwrap();
        let [target, a, b] = [0xA1, 0xA2, 0xA3].map(|h| id_of(&lines, h));
        let mut doc = DocumentStore::new();
        let (add, id) = plan_underlay(
            &doc.current(),
            "bulge",
            &original.layers,
            &original.hidden_layers,
            sha256_bytes(&blob),
            original.offset_mm,
            None,
        )
        .unwrap();
        doc.apply_batch(&add).unwrap();
        let export = |doc: &DocumentStore| {
            write_edited_dxf(
                source.as_bytes(),
                DxfImportOptions::new(None),
                &lines,
                &doc.current().underlay(id).unwrap().edits,
            )
            .unwrap()
        };
        let before = export(&doc);
        let uncut = std::str::from_utf8(&before).unwrap();
        assert_eq!(group(&entity(uncut, "A1"), "42", 0), f64::from(bulge));
        let steps = doc.visible_undo_steps();
        let boundaries = [(id, a), (id, b)].into();
        let cut = plan_trim(&doc.current(), id, &lines, target, [175., 0.], &boundaries).unwrap();
        doc.apply_batch(&cut).unwrap();
        assert_eq!(doc.visible_undo_steps(), steps + 1);
        let after = export(&doc);
        doc.undo().unwrap();
        assert_eq!(doc.visible_undo_steps(), steps);
        assert_eq!(export(&doc), before);

        let text = std::str::from_utf8(&after).unwrap();
        let re = read(&after);
        let objects = re.lines.objects();
        let index = ObjectIndex::new(&re.lines);
        for (handle, x) in [(0xA2, 150.), (0xA3, 200.)] {
            let name = format!("{handle:X}");
            assert_eq!(entity(text, &name), entity(uncut, &name));
            let i = id_of(&re.lines, handle);
            assert_eq!(objects.layer_name(&objects.objects[i as usize]), "axis");
            assert_eq!(index.own_polylines(i)[0], [[x, -30.], [x, 30.]]);
        }
        // DXF ARC is counterclockwise: a negative bulge reverses its endpoints.
        assert_eq!(records_of(text, "ARC").len(), 1, "bulge {bulge}");
        let mut straight = Vec::new();
        for (i, o) in objects.objects.iter().enumerate() {
            if matches!(o.handle, 0xA2 | 0xA3) {
                continue;
            }
            assert_eq!(objects.layer_name(o), "rim");
            let i = u32::try_from(i).unwrap();
            let run = index.own_polylines(i)[0];
            if let Some(DrawnShape::Arc {
                center_mm,
                radius_mm,
                start_deg,
                end_deg,
            }) = &re.lines.read_arc(i)
            {
                assert!(near(*center_mm, [50., 0.]));
                assert!((radius_mm - 50.).abs() < 1e-8);
                let (start, end) = if bulge > 0 { (180., 0.) } else { (0., 180.) };
                assert!((start_deg.rem_euclid(360.) - start).abs() < 1e-8);
                assert!((end_deg.rem_euclid(360.) - end).abs() < 1e-8);
                // join_loose may reverse the display run to connect it to the next LINE.
                let (a, b) = (run[0], *run.last().unwrap());
                assert!(
                    (near(a, [0., 0.]) && near(b, [100., 0.]))
                        || (near(a, [100., 0.]) && near(b, [0., 0.]))
                );
                assert!(run[run.len() / 2][1] * f64::from(bulge) < -49.);
            } else {
                assert_eq!(o.kind.name(), "LINE");
                straight.push(run);
            }
        }
        assert_eq!(objects.objects.len(), 5);
        assert_eq!(straight.len(), 2);
        for (start, end) in [(100., 150.), (200., 250.)] {
            assert!(
                straight
                    .iter()
                    .any(|r| r.len() == 2 && near(r[0], [start, 0.]) && near(r[1], [end, 0.]))
            );
        }
    }
}

/// Review 2026-10-29 CD-61: a trimmed, extended or offset line was taken out and drawn
/// again on its layer, so a dashed red LINE of lineweight 50 with extended data came back
/// as a line by layer with a new handle and no data, a polyline lost its width, and a group
/// lost its member. The line keeps its entity: only its ends are written; a second piece of
/// it and an offset are copies of it with all it has, and widths are not scaled.
#[test]
fn a_trimmed_extended_or_offset_line_keeps_its_entity_and_properties() {
    use ketchup_model::document::DocumentStore;
    use ketchup_model::underlay::line_edit::{LineEdit, plan_underlay_line_edit};
    use ketchup_model::underlay::plan_underlay;

    let source = format!("{HEADER}{TABLES}{SHAPED}0\nEOF\n");
    let original = read(source.as_bytes());
    let lines = &original.lines;
    let mut document = DocumentStore::new();
    let (batch, underlay) = plan_underlay(
        &document.current(),
        "plan",
        &original.layers,
        &[],
        [7; 32],
        [0.0, 0.0],
        None,
    )
    .unwrap();
    document.apply_batch(&batch).unwrap();
    let edits = |document: &DocumentStore| document.current().underlay(underlay).unwrap().clone();
    let edit = |document: &mut DocumentStore, object: u32, line_edit: LineEdit| {
        let current = edits(document);
        let drawn = lines.clone().edited(&current.edits, &current.layers);
        let batch = plan_underlay_line_edit(
            &document.current(),
            underlay,
            &drawn,
            object,
            line_edit,
            &[],
        )
        .unwrap();
        document.apply_batch(&batch).unwrap();
    };
    let line = id_of(lines, 0xC0);
    let polyline = id_of(lines, 0xC3);
    // The line between the two across it goes; the polyline's piece before the first.
    edit(
        &mut document,
        line,
        LineEdit::Trim {
            pick_mm: [2000.0, 0.0],
        },
    );
    edit(
        &mut document,
        polyline,
        LineEdit::Trim {
            pick_mm: [500.0, 1000.0],
        },
    );
    edit(
        &mut document,
        line,
        LineEdit::Offset {
            distance_mm: Some(500.0),
            side_mm: [500.0, 600.0],
        },
    );
    let current = edits(&document);
    assert!(current.edits.is_valid());

    let written = write_edited_dxf(
        source.as_bytes(),
        DxfImportOptions::new(None),
        lines,
        &current.edits,
    )
    .unwrap();
    let text = String::from_utf8(written.clone()).unwrap();
    let properties = "8\nwalls\n6\nDASHED\n62\n1\n370\n50\n100\nAcDbLine\n";
    let data = "1001\nKETCHUP\n1000\nwall-7\n";
    assert_eq!(
        entity(&text, "C0"),
        format!(
            "0\nLINE\n5\nC0\n330\n1F\n100\nAcDbEntity\n{properties}\
             10\n0\n20\n0\n30\n0\n11\n1000\n21\n0\n31\n0\n{data}"
        )
    );
    assert_eq!(
        entity(&text, "C3"),
        "0\nLWPOLYLINE\n5\nC3\n330\n1F\n100\nAcDbEntity\n8\nwalls\n62\n3\n100\nAcDbPolyline\n\
         90\n2\n70\n0\n43\n20\n10\n1000\n20\n1000\n10\n4000\n20\n1000\n"
    );
    // The piece past the second line across, and the offset: lines with all the line has.
    let records = records(&text);
    for (from, to) in [
        ("3000\n20\n0", "4000\n21\n0"),
        ("0\n20\n500", "1000\n21\n500"),
    ] {
        let body =
            format!("100\nAcDbEntity\n{properties}10\n{from}\n30\n0\n11\n{to}\n31\n0\n{data}");
        let found = records.iter().filter(|record| record.ends_with(&body));
        assert_eq!(found.count(), 1, "{body}\n{text}");
    }
    let kept = records
        .iter()
        .filter(|record| record.starts_with("0\nLINE\n"));
    assert_eq!(kept.count(), 5, "{text}");
    // The group still names both.
    assert!(text.contains("340\nC0\n340\nC3\n"), "{text}");

    let again = read(&written);
    let edited = lines.clone().edited(&current.edits, &current.layers);
    assert_same(
        &drawn(&again.lines, &again.layers),
        &drawn(&edited, &original.layers),
    );
}

/// Review 2026-10-29 CD-64: a source whose lines differ from the underlay's was blamed as
/// another drawing even when the import itself had changed. Another drawing is one whose
/// entities differ; the same entities that read as other lines are refused for what they
/// are, and say how to go on.
#[test]
fn another_drawing_and_one_read_differently_are_refused_apart() {
    let source = source();
    let original = read(source.as_bytes());
    let lines = &original.lines;
    let moved = |id: u32| {
        let mut edits = UnderlayEdits::default();
        edits
            .moved_objects
            .insert(id, [[1.0, 0.0, 0.0], [0.0, 1.0, 700.0]]);
        edits
    };
    let line = id_of(lines, 0xA0);
    let refusal = |other: &str, lines: &UnderlayLines| match write_edited_dxf(
        other.as_bytes(),
        DxfImportOptions::new(None),
        lines,
        &moved(line),
    ) {
        Err(EditedDxfError::Refused(refusal)) => refusal,
        other => panic!("{other:?}"),
    };
    // Entities all of other handles: another drawing.
    let renamed = source.replace("\n5\nA", "\n5\nF");
    assert_eq!(refusal(&renamed, lines), DxfEditRefusal::NotTheSource);
    // The edited entity alone of another handle: it was deleted in the file, and is named
    // (review 2026-11-04 r19 P3).
    let renamed = source.replace("0\nLINE\n5\nA0\n", "0\nLINE\n5\nF0\n");
    assert!(
        matches!(
            refusal(&renamed, lines),
            DxfEditRefusal::DeletedInFile { handle: 0xA0, .. }
        ),
        "{:?}",
        refusal(&renamed, lines)
    );
    // The same entities, the line moved longer: it reads differently, and is named
    // (review 2026-11-04 r19 CD-163).
    let longer = source.replace("11\n4000\n21\n0\n", "11\n4100\n21\n0\n");
    assert!(
        matches!(
            refusal(&longer, lines),
            DxfEditRefusal::ChangedInFile { object, handle: 0xA0, edit: EditOfObject::Moved, difference: Difference::Lines, .. }
                if object == line
        ),
        "{:?}",
        refusal(&longer, lines)
    );
    // Review 2026-11-06 P3: its start lies where it lay, which is said apart from its
    // lines, in words that agree.
    let message = refusal(&longer, lines).to_string();
    assert!(
        message.contains("its lines lie elsewhere or run otherwise in the file now")
            && message.contains("it still lies at 0, 0 mm"),
        "{message}"
    );
    // Review 2026-11-06 P3: an end rewritten 1e-10 mm off (a CAD writing its own
    // rounding) is the same line, not a change in the file.
    let nudged = source.replace("11\n4000\n21\n0\n", "11\n4000.0000000001\n21\n0\n");
    assert_ne!(nudged, source);
    write_reported(
        nudged.as_bytes(),
        DxfImportOptions::new(None),
        lines,
        &moved(line),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    // Review 2026-11-02 CD-120: another entity moved is bound again by its handle, and
    // the longer line is written as the file has it, and said (review 2026-11-04 CD-140).
    let written = write_reported(
        longer.as_bytes(),
        DxfImportOptions::new(None),
        lines,
        &moved(id_of(lines, 0xA7)),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(written.changed_in_file, 1);
    let text = String::from_utf8(written.dxf).unwrap();
    assert!(text.contains("11\n4100\n21\n0\n"), "{text}");
    assert!(text.contains("10\n6000\n20\n700\n"), "{text}");
    // The same file, its lines as an older import drew them (here: moved).
    let mut older = UnderlayEdits::default();
    older
        .moved_objects
        .insert(id_of(lines, 0xA0), [[1.0, 0.0, 5.0], [0.0, 1.0, 0.0]]);
    let layers = original
        .layers
        .iter()
        .enumerate()
        .map(|(index, name)| UnderlayLayer {
            name: name.clone(),
            tag: TagId(10 + index as u64),
        })
        .collect::<Vec<_>>();
    let as_drawn_then = lines.clone().edited(&older, &layers);
    let refused = refusal(&source, &as_drawn_then);
    assert!(
        matches!(
            refused,
            DxfEditRefusal::ChangedInFile {
                handle: 0xA0,
                was_mm: Some([5, 0]),
                now_mm: Some([0, 0]),
                ..
            }
        ),
        "{refused:?}"
    );
    assert!(
        refused.to_string().contains("import the drawing again"),
        "{refused}"
    );
    // Review 2026-11-04 CD-140: the line read otherwise then and taken out is refused as
    // a moved one is: what lies there now may be another entity.
    let mut edits = moved(id_of(&as_drawn_then, 0xA7));
    edits.removed_objects.insert(id_of(&as_drawn_then, 0xA0));
    let refused = match write_edited_dxf(
        source.as_bytes(),
        DxfImportOptions::new(None),
        &as_drawn_then,
        &edits,
    ) {
        Err(EditedDxfError::Refused(refusal)) => refusal,
        other => panic!("{other:?}"),
    };
    assert!(
        matches!(
            refused,
            DxfEditRefusal::ChangedInFile {
                handle: 0xA0,
                edit: EditOfObject::Removed,
                ..
            }
        ),
        "{refused:?}"
    );
    // Nothing lies where it lay: the drawing is not bound again, and no object is blamed.
    let everything = lines.clone().edited(
        &UnderlayEdits {
            moved_objects: (0..u32::try_from(lines.objects().objects.len()).unwrap())
                .filter(|id| lines.objects().objects[*id as usize].parent.is_none())
                .map(|id| (id, [[1.0, 0.0, 5.0], [0.0, 1.0, 0.0]]))
                .collect(),
            ..UnderlayEdits::default()
        },
        &layers,
    );
    let refused = match write_edited_dxf(
        source.as_bytes(),
        DxfImportOptions::new(None),
        &everything,
        &UnderlayEdits::default(),
    ) {
        Err(EditedDxfError::Refused(refusal)) => refusal,
        other => panic!("{other:?}"),
    };
    assert_eq!(refused, DxfEditRefusal::ReadDifferently);
}

/// Review 2026-11-04 CD-140: the entity taken out must lie where it lay, as a moved one
/// must, or the edit removes another entity of the file: its handle now a 9 m wall
/// elsewhere, or in a drawing without handles the line saved first in its place.
#[test]
fn an_entity_taken_out_that_lies_elsewhere_in_the_file_now_is_refused() {
    let source = source();
    let original = read(source.as_bytes());
    let lines = &original.lines;
    let mut edits = UnderlayEdits::default();
    edits.removed_objects.insert(id_of(lines, 0xA0));
    let wall = source.replace(
        "10\n0\n20\n0\n30\n0\n11\n4000\n21\n0\n31\n0\n",
        "10\n1000\n20\n5000\n30\n0\n11\n10000\n21\n5000\n31\n0\n",
    );
    assert_ne!(wall, source);
    let refusal =
        |source: &str, lines: &UnderlayLines, edits: &UnderlayEdits| match write_edited_dxf(
            source.as_bytes(),
            DxfImportOptions::new(None),
            lines,
            edits,
        ) {
            Err(EditedDxfError::Refused(refusal)) => refusal,
            other => panic!("{other:?}"),
        };
    assert_eq!(
        refusal(&wall, lines, &edits),
        DxfEditRefusal::ChangedInFile {
            object: id_of(lines, 0xA0),
            handle: 0xA0,
            kind: "LINE".to_owned(),
            edit: EditOfObject::Removed,
            difference: Difference::Lines,
            was_mm: Some([0, 0]),
            now_mm: Some([1000, 5000]),
        }
    );
    // A block placed by an insert is checked with it: the insert taken out, its leaf now
    // drawn longer, is refused too.
    let mut door = UnderlayEdits::default();
    door.removed_objects.insert(id_of(lines, 0xA4));
    let leaf = source.replace(
        "0\nLINE\n5\n21\n8\n0\n10\n0\n20\n0\n11\n800\n",
        "0\nLINE\n5\n21\n8\n0\n10\n0\n20\n0\n11\n2800\n",
    );
    assert_ne!(leaf, source);
    let door_id = id_of(lines, 0xA4);
    let named = |object: u32| DxfEditRefusal::ChangedInFile {
        object,
        handle: 0xA4,
        kind: "INSERT".to_owned(),
        edit: EditOfObject::Removed,
        difference: Difference::Lines,
        was_mm: Some([2100, 100]),
        now_mm: Some([2100, 100]),
    };
    assert_eq!(refusal(&leaf, lines, &door), named(door_id));
    // An object the insert placed, taken out on its own, is checked with the insert, and
    // is the one named to undo.
    let placed = lines
        .objects()
        .objects
        .iter()
        .position(|object| object.parent == Some(door_id))
        .unwrap();
    let mut part = UnderlayEdits::default();
    part.removed_objects.insert(u32::try_from(placed).unwrap());
    assert_eq!(
        refusal(&leaf, lines, &part),
        named(u32::try_from(placed).unwrap())
    );

    let first = "0\nLINE\n8\nwalls\n10\n0\n20\n0\n30\n0\n11\n4000\n21\n0\n31\n0\n";
    let third = "0\nLINE\n8\nwalls\n10\n0\n20\n1000\n30\n0\n11\n4000\n21\n1000\n31\n0\n";
    let swapped = R12
        .replace(first, "FIRST")
        .replace(third, first)
        .replace("FIRST", third);
    assert_ne!(swapped, R12);
    let r12 = read(R12.as_bytes());
    let mut edits = UnderlayEdits::default();
    edits.removed_objects.insert(0);
    let refused = refusal(&swapped, &r12.lines, &edits);
    assert_eq!(
        refused,
        DxfEditRefusal::ChangedInFile {
            object: 0,
            handle: 0,
            kind: "LINE".to_owned(),
            edit: EditOfObject::Removed,
            difference: Difference::Lines,
            was_mm: Some([0, 0]),
            now_mm: Some([0, 1000]),
        }
    );
    assert!(
        refused.to_string().contains("a LINE without a handle"),
        "{refused}"
    );
}

/// Review 2026-11-04 r19 CD-161: only the points of lines were compared, so a text moved
/// in the file since the import and moved again in Kečup was written where neither put
/// it, and one whose words changed in the file was taken out unseen. Its anchor and text,
/// a fill and the layer are compared too.
#[test]
fn an_edited_text_fill_or_entity_changed_in_the_file_since_is_refused() {
    let source = source();
    let original = read(source.as_bytes());
    let lines = &original.lines;
    let edited = |handle: u64, moved: bool| {
        let mut edits = UnderlayEdits::default();
        let id = id_of(lines, handle);
        if moved {
            edits
                .moved_objects
                .insert(id, [[1.0, 0.0, 1000.0], [0.0, 1.0, 0.0]]);
        } else {
            edits.removed_objects.insert(id);
        }
        edits
    };
    let written = |changed: &str, edits: &UnderlayEdits| {
        assert_ne!(changed, source);
        write_reported(
            changed.as_bytes(),
            DxfImportOptions::new(None),
            lines,
            edits,
        )
    };
    let text_at = "10\n500\n20\n500\n30\n0\n40\n250\n1\nWC 1.02\n";
    let moved_text = source.replace(text_at, "10\n5000\n20\n500\n30\n0\n40\n250\n1\nWC 1.02\n");
    let reworded = source.replace(text_at, "10\n500\n20\n500\n30\n0\n40\n250\n1\nEXIT\n");
    let fill = source.replace(
        "10\n7000\n20\n0\n10\n8000\n20\n0\n",
        "10\n7000\n20\n0\n10\n8500\n20\n0\n",
    );
    let relayered = source.replace(
        "0\nLINE\n5\nA0\n330\n1F\n100\nAcDbEntity\n8\nwalls\n",
        "0\nLINE\n5\nA0\n330\n1F\n100\nAcDbEntity\n8\nnotes\n",
    );
    // Review 2026-11-04 r19 CD-163: the refusal names the object, its handle, its edit,
    // what differs and where, so that edit alone can be undone.
    for (changed, handle, moved, difference, was, now) in [
        (
            &moved_text,
            0xA3,
            true,
            Difference::Text,
            [500, 500],
            [5000, 500],
        ),
        (
            &reworded,
            0xA3,
            false,
            Difference::Text,
            [500, 500],
            [500, 500],
        ),
        (&fill, 0xA8, false, Difference::Fill, [7000, 0], [7000, 0]),
        (&relayered, 0xA0, false, Difference::Layer, [0, 0], [0, 0]),
    ] {
        let object = id_of(lines, handle);
        let edit = if moved {
            EditOfObject::Moved
        } else {
            EditOfObject::Removed
        };
        match written(changed, &edited(handle, moved)) {
            Err(EditedDxfError::Refused(refusal)) => {
                assert_eq!(
                    refusal,
                    DxfEditRefusal::ChangedInFile {
                        object,
                        handle,
                        kind: if handle == 0xA3 {
                            "TEXT"
                        } else if handle == 0xA8 {
                            "HATCH"
                        } else {
                            "LINE"
                        }
                        .to_owned(),
                        edit,
                        difference,
                        was_mm: Some(was),
                        now_mm: Some(now),
                    }
                );
                let said = refusal.to_string();
                for named in [
                    format!("object {object}"),
                    format!("{handle:X}"),
                    "undo".to_owned(),
                ] {
                    assert!(said.contains(&named), "{said}");
                }
            }
            other => panic!("{handle:X}: {other:?}"),
        }
    }
    // Not edited, each is written as the file has it, and said.
    for changed in [&moved_text, &reworded, &fill, &relayered] {
        let written =
            written(changed, &edited(0xA7, true)).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(written.changed_in_file, 1);
    }
}

/// Review 2026-11-04 r19 CD-162: finding the entities of the objects searched every entity
/// for each, so a refusal of 100 000 lines took 24 s against 0,8 s to write them. It
/// takes no longer than writing.
#[test]
#[ignore = "perf: release timing budget, runs nightly"]
fn perf_a_large_drawing_changed_in_the_file_is_refused_as_fast_as_written() {
    let count = 100_000;
    let mut entities = String::from("0\nSECTION\n2\nENTITIES\n");
    for at in 0..count {
        entities.push_str(&format!(
            "0\nLINE\n5\n{:X}\n330\n1F\n100\nAcDbEntity\n8\nwalls\n100\nAcDbLine\n\
             10\n0\n20\n{at}\n30\n0\n11\n1000\n21\n{at}\n31\n0\n",
            0x1000 + at
        ));
    }
    entities.push_str("0\nENDSEC\n");
    let source = format!("{HEADER}{TABLES}{entities}0\nEOF\n");
    let original = read(source.as_bytes());
    let lines = &original.lines;
    let mut edits = UnderlayEdits::default();
    edits
        .moved_objects
        .insert(id_of(lines, 0x1000), [[1.0, 0.0, 0.0], [0.0, 1.0, 500.0]]);
    let started = std::time::Instant::now();
    write_edited_dxf(
        source.as_bytes(),
        DxfImportOptions::new(None),
        lines,
        &edits,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let written = started.elapsed();
    let changed = source.replacen("11\n1000\n21\n0\n", "11\n1200\n21\n0\n", 1);
    assert_ne!(changed, source);
    let started = std::time::Instant::now();
    let refused = write_edited_dxf(
        changed.as_bytes(),
        DxfImportOptions::new(None),
        lines,
        &edits,
    );
    let refusing = started.elapsed();
    assert!(
        matches!(
            refused,
            Err(EditedDxfError::Refused(DxfEditRefusal::ChangedInFile {
                handle: 0x1000,
                ..
            }))
        ),
        "{refused:?}"
    );
    assert!(
        refusing
            < written * 2 + ketchup_test_env::perf_budget(std::time::Duration::from_millis(500)),
        "refused in {refusing:?}, written in {written:?}"
    );
}

/// Review 2026-11-04 CD-140: a newer revision of the file that only gained an entity was
/// bound again and written with it, and said nothing had changed in it since the import.
#[test]
fn an_entity_added_to_the_file_since_the_import_is_said() {
    let source = source();
    let original = read(source.as_bytes());
    let lines = &original.lines;
    let mut edits = UnderlayEdits::default();
    edits.removed_objects.insert(id_of(lines, 0xA0));
    let added = "0\nLINE\n5\nB0\n330\n1F\n100\nAcDbEntity\n8\nwalls\n100\nAcDbLine\n\
                 10\n0\n20\n-3000\n30\n0\n11\n2000\n21\n-3000\n31\n0\n";
    let newer = source.replace(
        "0\nENDSEC\n0\nEOF\n",
        &format!("{added}0\nENDSEC\n0\nEOF\n"),
    );
    assert_ne!(newer, source);
    let written = write_reported(newer.as_bytes(), DxfImportOptions::new(None), lines, &edits)
        .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!((written.changed_in_file, written.added_in_file), (0, 1));
    let text = String::from_utf8(written.dxf).unwrap();
    assert!(text.contains("0\nLINE\n5\nB0\n"), "{text}");
}

/// Review 2026-11-04 r19 P3: an entity deleted in AutoCAD since the import, and not edited
/// in Kečup, refused the whole drawing. It is left out, as the file has it, and said; one
/// that was edited is refused by its object and handle.
#[test]
fn an_entity_deleted_in_the_file_is_left_out_unless_it_was_edited() {
    let source = source();
    let original = read(source.as_bytes());
    let lines = &original.lines;
    let arc = "0\nARC\n5\nA1\n330\n1F\n100\nAcDbEntity\n8\nwalls\n100\nAcDbCircle\n\
               10\n4000\n20\n2000\n30\n0\n40\n1000\n100\nAcDbArc\n50\n0\n51\n90\n";
    let deleted = source.replacen(arc, "", 1);
    assert_ne!(deleted, source);
    let mut edits = UnderlayEdits::default();
    edits.removed_objects.insert(id_of(lines, 0xA0));
    let written = write_reported(
        deleted.as_bytes(),
        DxfImportOptions::new(None),
        lines,
        &edits,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(
        (
            written.changed_in_file,
            written.added_in_file,
            written.removed_in_file
        ),
        (0, 0, 1)
    );
    let text = String::from_utf8(written.dxf).unwrap();
    assert!(
        !text.contains("5\nA0\n") && !text.contains("5\nA1\n"),
        "{text}"
    );
    assert!(text.contains("5\nA2\n"), "{text}");

    let arc_id = id_of(lines, 0xA1);
    let mut moved = UnderlayEdits::default();
    moved
        .moved_objects
        .insert(arc_id, [[1.0, 0.0, 500.0], [0.0, 1.0, 0.0]]);
    let refused = write_reported(
        deleted.as_bytes(),
        DxfImportOptions::new(None),
        lines,
        &moved,
    );
    assert!(
        matches!(
            &refused,
            Err(EditedDxfError::Refused(DxfEditRefusal::DeletedInFile {
                object,
                handle: 0xA1,
                ..
            })) if *object == arc_id
        ),
        "{refused:?}"
    );
    let message = refused.unwrap_err().to_string();
    assert!(
        message.contains("handle A1") && message.contains("no longer in the file"),
        "{message}"
    );

    // Review 2026-11-06 CD-180: the arc taken out in Kečup too was refused, told to undo
    // that edit, though both sides agree. It is left out.
    let mut both = UnderlayEdits::default();
    both.removed_objects.insert(arc_id);
    let written = write_reported(
        deleted.as_bytes(),
        DxfImportOptions::new(None),
        lines,
        &both,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(written.removed_in_file, 1);
    let text = String::from_utf8(written.dxf).unwrap();
    assert!(
        !text.contains("5\nA1\n") && text.contains("5\nA0\n"),
        "{text}"
    );

    // Review 2026-11-06 r23 CD-200: moved first, then taken out, it was still refused as
    // moved. Taken out is what was done to it.
    let mut moved_then_removed = moved.clone();
    moved_then_removed.removed_objects.insert(arc_id);
    let written = write_reported(
        deleted.as_bytes(),
        DxfImportOptions::new(None),
        lines,
        &moved_then_removed,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(written.removed_in_file, 1);
}

/// Review 2026-10-29 CD-63: a drawing that declares no unit, read in centimetres and
/// written as if read in millimetres, is found in its unit by the size of its lines, not
/// read once in each unit.
#[test]
fn a_drawing_without_a_unit_is_written_in_the_unit_it_was_read_in() {
    let source = source().replace("9\n$INSUNITS\n70\n4\n", "");
    let in_centimetres = DxfImportOptions::new(Some(ImportLengthUnit::Centimetre));
    let original = read_dxf_underlay(source.as_bytes(), in_centimetres).unwrap();
    let lines = &original.lines;
    let layers = original
        .layers
        .iter()
        .enumerate()
        .map(|(index, name)| UnderlayLayer {
            name: name.clone(),
            tag: TagId(10 + index as u64),
        })
        .collect::<Vec<_>>();
    let mut edits = UnderlayEdits::default();
    edits
        .moved_objects
        .insert(id_of(lines, 0xA0), [[1.0, 0.0, 500.0], [0.0, 1.0, 0.0]]);

    let written = write_edited_dxf(
        source.as_bytes(),
        DxfImportOptions::new(Some(ImportLengthUnit::Millimetre)),
        lines,
        &edits,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let again = read_dxf_underlay(&written, in_centimetres).unwrap();
    let edited = lines.clone().edited(&edits, &layers);
    assert_same(
        &drawn(&again.lines, &again.layers),
        &drawn(&edited, &original.layers),
    );

    // Review 2026-11-04 P3: in that unit too, the edits are bound again to a file one
    // entity not edited changed in since, which is written as the file has it, and said.
    let wider = source.replace("40\n300\n", "40\n350\n");
    assert_ne!(wider, source);
    let written = write_reported(
        wider.as_bytes(),
        DxfImportOptions::new(Some(ImportLengthUnit::Millimetre)),
        lines,
        &edits,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(written.changed_in_file, 1);
    let text = String::from_utf8(written.dxf).unwrap();
    assert!(text.contains("40\n350\n"), "{text}");
}

/// Review 2026-10-29 CD-67: with a `$HANDSEED` below the drawing's handles, the next
/// handle was found past the entities' own handles but not past those of their VERTEX,
/// ATTRIB and SEQEND, so a copy could take the handle of a door's attribute. Every handle
/// written is new.
#[test]
fn a_copy_never_takes_the_handle_of_an_attribute_vertex_or_seqend() {
    let entities = ENTITIES
        .replace("0\nATTRIB\n5\nA5\n", "0\nATTRIB\n5\nF00\n")
        .replace("0\nSEQEND\n5\nA6\n", "0\nSEQEND\n5\nF01\n");
    let header = HEADER.replace("$HANDSEED\n5\n200\n", "$HANDSEED\n5\n1\n");
    let source = format!("{header}{TABLES}{BLOCKS}{entities}0\nEOF\n");
    let original = read(source.as_bytes());
    let lines = &original.lines;
    let mut edits = UnderlayEdits::default();
    for handle in [0xA0, 0xA7] {
        edits.added.push(AddedObject::Copy {
            of: id_of(lines, handle),
            map: [[1.0, 0.0, 0.0], [0.0, 1.0, 5000.0]],
        });
    }

    let written = write_edited_dxf(
        source.as_bytes(),
        DxfImportOptions::new(None),
        lines,
        &edits,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let text = String::from_utf8(written).unwrap();
    let mut handles = records(&text)
        .iter()
        .filter_map(|record| {
            let lines = record.lines().collect::<Vec<_>>();
            lines
                .chunks(2)
                .find(|pair| pair[0] == "5")
                .map(|pair| pair[1].to_owned())
        })
        .collect::<Vec<_>>();
    let count = handles.len();
    handles.sort();
    handles.dedup();
    assert_eq!(handles.len(), count, "{text}");
    assert!(handles.contains(&"F02".to_owned()), "{handles:?}");
}

/// Review 2026-10-31 P3: a copy of a leader kept group 340, the annotation of the
/// original, so two leaders claimed one note. The copy has no annotation of its own.
#[test]
fn a_copied_leader_does_not_claim_the_note_of_the_original() {
    let entities = ENTITIES.replace(
        "0\nENDSEC\n",
        "0\nMTEXT\n5\nAC\n330\n1F\n100\nAcDbEntity\n8\nnotes\n100\nAcDbMText\n\
         10\n600\n20\n-500\n30\n0\n40\n100\n1\nnote\n\
         0\nLEADER\n5\nAD\n330\n1F\n100\nAcDbEntity\n8\nnotes\n100\nAcDbLeader\n\
         71\n0\n72\n0\n73\n0\n74\n0\n75\n0\n76\n2\n\
         10\n0\n20\n-500\n30\n0\n10\n500\n20\n-500\n30\n0\n340\nAC\n0\nENDSEC\n",
    );
    let source = format!("{HEADER}{TABLES}{BLOCKS}{entities}0\nEOF\n");
    let original = read(source.as_bytes());
    let mut edits = UnderlayEdits::default();
    edits.added.push(AddedObject::Copy {
        of: id_of(&original.lines, 0xAD),
        map: [[1.0, 0.0, 0.0], [0.0, 1.0, -1000.0]],
    });
    let written = write_edited_dxf(
        source.as_bytes(),
        DxfImportOptions::new(None),
        &original.lines,
        &edits,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let text = String::from_utf8(written).unwrap();
    let leaders = records(&text)
        .into_iter()
        .filter(|record| record.starts_with("0\nLEADER\n"))
        .collect::<Vec<_>>();
    assert_eq!(leaders.len(), 2, "{text}");
    assert!(leaders[0].contains("\n340\nAC\n"), "{}", leaders[0]);
    assert!(!leaders[1].contains("\n340\n"), "{}", leaders[1]);
    assert!(leaders[1].contains("\n73\n3\n"), "{}", leaders[1]);
}

/// Review 2026-10-31 P3: only the ENTITIES section was cleared of references to removed
/// entities, so a leader on a layout (a block) kept naming a removed note and a reactor
/// a removed line. Every block's entities let go of them too.
#[test]
fn an_entity_in_a_layout_block_lets_go_of_a_removed_entity() {
    let blocks = BLOCKS.replace(
        "0\nENDSEC\n",
        "0\nBLOCK\n5\n40\n8\n0\n2\n*Paper_Space\n70\n0\n10\n0\n20\n0\n\
         0\nLEADER\n5\n41\n102\n{ACAD_REACTORS\n330\nA0\n102\n}\n8\n0\n\
         71\n0\n72\n0\n73\n0\n74\n0\n75\n0\n76\n2\n\
         10\n0\n20\n0\n30\n0\n10\n500\n20\n0\n30\n0\n340\nA3\n\
         0\nENDBLK\n5\n42\n8\n0\n0\nENDSEC\n",
    );
    let source = format!("{HEADER}{TABLES}{blocks}{ENTITIES}0\nEOF\n");
    let original = read(source.as_bytes());
    let mut edits = UnderlayEdits::default();
    edits.removed_objects.insert(id_of(&original.lines, 0xA0));
    edits.removed_objects.insert(id_of(&original.lines, 0xA3));
    let written = write_edited_dxf(
        source.as_bytes(),
        DxfImportOptions::new(None),
        &original.lines,
        &edits,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let text = String::from_utf8(written).unwrap();
    let leader = records(&text)
        .into_iter()
        .find(|record| record.starts_with("0\nLEADER\n"))
        .unwrap();
    assert!(
        leader.starts_with("0\nLEADER\n5\n41\n8\n0\n71\n"),
        "{leader}"
    );
    assert!(!leader.contains("\n340\n"), "{leader}");
    // Review 2026-11-01 CD-103: and says it has no annotation, not an MTEXT one.
    assert!(leader.contains("\n73\n3\n"), "{leader}");
    assert!(text.contains("0\nENDBLK\n5\n42\n"), "{text}");
}

/// A DXF R12 drawing: no entity has a handle. A line in paper space is not read.
const R12: &str = concat!(
    "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1009\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n",
    "0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n2\n",
    "0\nLAYER\n2\nwalls\n70\n0\n62\n1\n6\nCONTINUOUS\n",
    "0\nLAYER\n2\nnotes\n70\n0\n62\n3\n6\nCONTINUOUS\n",
    "0\nENDTAB\n0\nENDSEC\n",
    "0\nSECTION\n2\nENTITIES\n",
    "0\nLINE\n8\nwalls\n10\n0\n20\n0\n30\n0\n11\n4000\n21\n0\n31\n0\n",
    "0\nLINE\n8\nwalls\n67\n1\n10\n0\n20\n0\n30\n0\n11\n100\n21\n100\n31\n0\n",
    "0\nLINE\n8\nwalls\n10\n0\n20\n1000\n30\n0\n11\n4000\n21\n1000\n31\n0\n",
    "0\nCIRCLE\n8\nwalls\n10\n6000\n20\n0\n30\n0\n40\n300\n",
    "0\nTEXT\n8\nnotes\n10\n500\n20\n500\n30\n0\n40\n250\n1\nWC\n",
    "0\nPOLYLINE\n8\nwalls\n66\n1\n10\n0\n20\n0\n30\n0\n",
    "0\nVERTEX\n8\nwalls\n10\n0\n20\n2000\n30\n0\n",
    "0\nVERTEX\n8\nwalls\n10\n4000\n20\n2000\n30\n0\n",
    "0\nSEQEND\n8\nwalls\n",
    "0\nENDSEC\n0\nEOF\n",
);

/// Review 2026-10-29 CD-66: in a drawing without handles every removal, move and copy was
/// refused only on export ("object 0 has no handle"). Its entities are found by their
/// order: the n-th object is the n-th entity of model space.
#[test]
fn a_drawing_without_handles_is_written_with_its_edits() {
    let original = read(R12.as_bytes());
    let lines = &original.lines;
    let objects = &lines.objects().objects;
    let tops = (0..objects.len())
        .filter(|index| objects[*index].parent.is_none())
        .map(|index| u32::try_from(index).unwrap())
        .collect::<Vec<_>>();
    let kinds = tops
        .iter()
        .map(|id| objects[*id as usize].kind.name())
        .collect::<Vec<_>>();
    assert_eq!(kinds, ["LINE", "LINE", "CIRCLE", "TEXT", "POLYLINE"]);
    assert!(objects.iter().all(|object| object.handle == 0));
    let layers = original
        .layers
        .iter()
        .enumerate()
        .map(|(index, name)| UnderlayLayer {
            name: name.clone(),
            tag: TagId(10 + index as u64),
        })
        .collect::<Vec<_>>();
    let shift = |by: [f64; 2]| [[1.0, 0.0, by[0]], [0.0, 1.0, by[1]]];
    let mut edits = UnderlayEdits::default();
    edits.removed_objects.insert(tops[1]);
    edits.moved_objects.insert(tops[2], shift([1000.0, 0.0]));
    edits.moved_objects.insert(tops[4], shift([0.0, 500.0]));
    edits.added.push(AddedObject::Copy {
        of: tops[3],
        map: shift([0.0, 2000.0]),
    });

    let written = write_edited_dxf(R12.as_bytes(), DxfImportOptions::new(None), lines, &edits)
        .unwrap_or_else(|error| panic!("{error}"));
    let text = String::from_utf8(written.clone()).unwrap();
    // The first line and the one in paper space are as they were; the second is gone.
    assert!(text.contains("0\nLINE\n8\nwalls\n10\n0\n20\n0\n30\n0\n11\n4000\n21\n0\n31\n0\n"));
    assert!(text.contains("67\n1\n"), "{text}");
    assert!(
        !text.contains("20\n1000\n30\n0\n11\n4000\n21\n1000\n"),
        "{text}"
    );
    let again = read(&written);
    let edited = lines.clone().edited(&edits, &layers);
    assert_same(
        &drawn(&again.lines, &again.layers),
        &drawn(&edited, &original.layers),
    );

    // An insert placed in two columns is two objects of one entity: the entities do not
    // line up with the objects one by one, and a change is refused by name.
    let array = R12
        .replace(
            "0\nSECTION\n2\nENTITIES\n",
            "0\nSECTION\n2\nBLOCKS\n0\nBLOCK\n8\n0\n2\npost\n70\n0\n10\n0\n20\n0\n\
             0\nLINE\n8\n0\n10\n0\n20\n0\n11\n0\n21\n100\n0\nENDBLK\n8\n0\n0\nENDSEC\n\
             0\nSECTION\n2\nENTITIES\n",
        )
        .replace(
            "0\nENDSEC\n0\nEOF\n",
            "0\nINSERT\n8\nwalls\n2\npost\n10\n0\n20\n3000\n70\n2\n44\n1000\n0\nENDSEC\n0\nEOF\n",
        );
    let read_array = read(array.as_bytes());
    let mut removal = UnderlayEdits::default();
    removal.removed_objects.insert(0);
    let error = write_edited_dxf(
        array.as_bytes(),
        DxfImportOptions::new(None),
        &read_array.lines,
        &removal,
    )
    .unwrap_err();
    assert!(
        matches!(
            error,
            EditedDxfError::Refused(DxfEditRefusal::NoHandle { object: 0 })
        ),
        "{error}"
    );
}

/// Review 2026-11-01 CD-101: one LINE of no length in a drawing without handles draws
/// nothing, yet is an entity of model space: every edit was refused as without handle.
#[test]
fn a_drawing_without_handles_and_with_a_line_of_no_length_is_written_with_its_edits() {
    let dot = R12.replace(
        "0\nCIRCLE\n",
        "0\nLINE\n8\nwalls\n10\n50\n20\n50\n30\n0\n11\n50\n21\n50\n31\n0\n0\nCIRCLE\n",
    );
    let original = read(dot.as_bytes());
    let objects = &original.lines.objects().objects;
    let circle = objects
        .iter()
        .position(|object| object.kind.name() == "CIRCLE")
        .map(|index| u32::try_from(index).unwrap())
        .unwrap();
    let mut edits = UnderlayEdits::default();
    edits.removed_objects.insert(circle);
    let written = write_edited_dxf(
        dot.as_bytes(),
        DxfImportOptions::new(None),
        &original.lines,
        &edits,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let text = String::from_utf8(written).unwrap();
    assert!(!text.contains("CIRCLE"), "{text}");
    // The line of no length is kept as it was.
    assert!(
        text.contains("10\n50\n20\n50\n30\n0\n11\n50\n21\n50\n"),
        "{text}"
    );
}

/// Review 2026-11-02 CD-121: an entity its author hid (group 60 = 1) is not read, yet in a
/// drawing without handles it was counted among the entities of model space: the objects
/// no longer lined up with them, and every edit was refused as without handle.
#[test]
fn a_drawing_without_handles_and_with_a_hidden_entity_is_written_with_its_edits() {
    let hidden = R12.replace(
        "0\nCIRCLE\n",
        "0\nLINE\n8\nwalls\n60\n1\n10\n70\n20\n70\n30\n0\n11\n90\n21\n90\n31\n0\n0\nCIRCLE\n",
    );
    let original = read(hidden.as_bytes());
    let objects = &original.lines.objects().objects;
    let circle = objects
        .iter()
        .position(|object| object.kind.name() == "CIRCLE")
        .map(|index| u32::try_from(index).unwrap())
        .unwrap();
    let mut edits = UnderlayEdits::default();
    edits.removed_objects.insert(circle);
    let written = write_edited_dxf(
        hidden.as_bytes(),
        DxfImportOptions::new(None),
        &original.lines,
        &edits,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let text = String::from_utf8(written).unwrap();
    assert!(!text.contains("CIRCLE"), "{text}");
    // The hidden line is kept as it was.
    assert!(
        text.contains("60\n1\n10\n70\n20\n70\n30\n0\n11\n90\n21\n90\n"),
        "{text}"
    );
}

/// Review 2026-11-01 CD-102: a shape drawn on a layer the drawing names only on its
/// entities (no LAYER record) wrote the layer's name as a text, `%%` as `%%%%%%`: a new
/// layer. A name has no special characters.
#[test]
fn a_shape_drawn_on_a_layer_without_a_record_keeps_the_name_of_the_layer() {
    let source = R12.replace("0\nCIRCLE\n8\nwalls\n", "0\nCIRCLE\n8\nplan%%c\n");
    let original = read(source.as_bytes());
    let mut edits = UnderlayEdits::default();
    edits.added.push(AddedObject::Drawn {
        layer: "plan%%c".to_owned(),
        shape: DrawnShape::Polyline {
            points_mm: vec![[0.0, -2000.0], [3000.0, -2000.0]],
            closed: false,
        },
    });
    let written = write_edited_dxf(
        source.as_bytes(),
        DxfImportOptions::new(None),
        &original.lines,
        &edits,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let text = String::from_utf8(written).unwrap();
    assert!(!text.contains("%%%"), "{text}");
    assert_eq!(
        text.lines().filter(|line| *line == "plan%%c").count(),
        2,
        "{text}"
    );
}

/// Review 2026-10-31 P3: a character beyond U+FFFF written into a drawing before DXF 2007
/// became `?`. It is the pair of UTF-16 units it is, each as `\U+XXXX`, and reads back.
#[test]
fn a_character_beyond_u_ffff_is_written_before_dxf_2007_and_reads_back() {
    let source = source();
    let original = read(source.as_bytes());
    let mut edits = UnderlayEdits::default();
    edits.added.push(AddedObject::Drawn {
        layer: "notes".to_owned(),
        shape: DrawnShape::Text {
            anchor_mm: [0.0, -1000.0],
            height_mm: 100.0,
            rotation_deg: 0.0,
            text: "Byt 𝔸 😀".to_owned(),
        },
    });
    let written = write_edited_dxf(
        source.as_bytes(),
        DxfImportOptions::new(None),
        &original.lines,
        &edits,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let text = String::from_utf8(written.clone()).unwrap();
    assert!(
        text.contains("Byt \\U+D835\\U+DD38 \\U+D83D\\U+DE00\n"),
        "{text}"
    );
    let again = read(&written);
    assert!(
        again
            .lines
            .layers()
            .iter()
            .flat_map(|layer| layer.texts())
            .any(|text| text.text == "Byt 𝔸 😀"),
        "{:?}",
        again
            .lines
            .layers()
            .iter()
            .flat_map(|layer| layer.texts())
            .map(|text| text.text.escape_unicode().to_string())
            .collect::<Vec<_>>()
    );
    let mtext = source.replace(
        "0\nENDSEC\n0\nEOF\n",
        "0\nMTEXT\n8\nnotes\n10\n0\n20\n-2000\n40\n100\n1\nM \\U+D83D\\U+DE00\\Pdva\n\
         0\nENDSEC\n0\nEOF\n",
    );
    assert!(
        read(mtext.as_bytes())
            .lines
            .layers()
            .iter()
            .flat_map(|layer| layer.texts())
            .any(|text| text.text == "M 😀\ndva")
    );
}

/// Review 2026-11-04 P3: a text written into a drawing in a code page had each character
/// beyond ASCII as `\U+XXXX`, „Kúpeľňa“ as „K\U+00FApe\U+013E\U+0148a“, though the page
/// has them. What the page has is written in it; only what it has not, escaped.
#[test]
fn a_text_written_into_a_code_page_drawing_escapes_only_what_the_page_has_not() {
    let header = HEADER.replace(
        "9\n$INSUNITS\n",
        "9\n$DWGCODEPAGE\n3\nANSI_1250\n9\n$INSUNITS\n",
    );
    let source = format!("{header}{TABLES}{BLOCKS}{ENTITIES}0\nEOF\n");
    let original = read(source.as_bytes());
    let mut edits = UnderlayEdits::default();
    edits.added.push(AddedObject::Drawn {
        layer: "notes".to_owned(),
        shape: DrawnShape::Text {
            anchor_mm: [0.0, -1000.0],
            height_mm: 100.0,
            rotation_deg: 0.0,
            text: "Kúpeľňa ☺".to_owned(),
        },
    });
    let written = write_edited_dxf(
        source.as_bytes(),
        DxfImportOptions::new(None),
        &original.lines,
        &edits,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let line = b"\nK\xFApe\xBE\xF2a \\U+263A\n";
    assert!(
        written.windows(line.len()).any(|window| window == line),
        "{}",
        String::from_utf8_lossy(&written)
    );
    let again = read(&written);
    assert!(
        again
            .lines
            .layers()
            .iter()
            .flat_map(|layer| layer.texts())
            .any(|text| text.text == "Kúpeľňa ☺")
    );
}

/// Review 2026-11-04 r19 UL-161: a drawing whose header names ANSI_1252 and whose texts
/// read in Windows-1250 was written back under the same header, texts drawn in it in 1250,
/// so with a text taken out it read „Kuchynì“, in Kečup and in AutoCAD. The header names
/// the code page the texts were read and written in.
#[test]
fn a_drawing_read_in_another_code_page_than_its_header_names_is_written_naming_it() {
    let header = HEADER.replace(
        "9\n$INSUNITS\n",
        "9\n$DWGCODEPAGE\n3\nANSI_1252\n9\n$INSUNITS\n",
    );
    let mut source = format!("{header}{TABLES}0\nSECTION\n2\nENTITIES\n").into_bytes();
    for (handle, text) in [
        ("B0", b"Kuchyn\xEC".as_slice()),
        ("B1", b"P\xF8eds\xED\xF2"),
    ] {
        source.extend_from_slice(
            format!(
                "0\nTEXT\n5\n{handle}\n330\n1F\n100\nAcDbEntity\n8\nnotes\n100\nAcDbText\n\
                 10\n0\n20\n0\n30\n0\n40\n250\n1\n"
            )
            .as_bytes(),
        );
        source.extend_from_slice(text);
        source.extend_from_slice(b"\n100\nAcDbText\n");
    }
    source.extend_from_slice(b"0\nENDSEC\n0\nEOF\n");
    let original = read(&source);
    let texts = |underlay: &DxfUnderlay| {
        underlay
            .lines
            .layers()
            .iter()
            .flat_map(|layer| layer.texts())
            .map(|text| text.text.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(texts(&original), ["Kuchyně", "Předsíň"]);
    let mut edits = UnderlayEdits::default();
    edits.removed_objects.insert(id_of(&original.lines, 0xB1));
    edits.added.push(AddedObject::Drawn {
        layer: "notes".to_owned(),
        shape: DrawnShape::Text {
            anchor_mm: [0.0, -1000.0],
            height_mm: 100.0,
            rotation_deg: 0.0,
            text: "Chodba č. 2".to_owned(),
        },
    });
    let written = write_edited_dxf(
        &source,
        DxfImportOptions::new(None),
        &original.lines,
        &edits,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let named = b"\n$DWGCODEPAGE\n3\nANSI_1250\n";
    assert!(
        written.windows(named.len()).any(|window| window == named),
        "{}",
        String::from_utf8_lossy(&written)
    );
    assert_eq!(texts(&read(&written)), ["Kuchyně", "Chodba č. 2"]);
}

/// Review 2026-11-09 UL-303: a drawing read in the code page the user chose over its
/// header is written in it, its header naming it, so it reads back alike with no choice.
#[test]
fn a_drawing_read_in_a_chosen_code_page_is_written_naming_it() {
    use ketchup_model::import::DxfCodePage;
    let header = HEADER.replace(
        "9\n$INSUNITS\n",
        "9\n$DWGCODEPAGE\n3\nANSI_1252\n9\n$INSUNITS\n",
    );
    let mut source = format!("{header}{TABLES}0\nSECTION\n2\nENTITIES\n").into_bytes();
    source.extend_from_slice(
        b"0\nTEXT\n5\nB0\n330\n1F\n100\nAcDbEntity\n8\nnotes\n100\nAcDbText\n\
          10\n0\n20\n0\n30\n0\n40\n250\n1\nH\xE5bka z\xE1kladu\n100\nAcDbText\n",
    );
    source.extend_from_slice(b"0\nENDSEC\n0\nEOF\n");
    let options = DxfImportOptions::new(None).with_code_page(DxfCodePage::parse("ANSI_1250"));
    let original = read_dxf_underlay(&source, options).unwrap();
    let texts = |underlay: &DxfUnderlay| {
        underlay
            .lines
            .layers()
            .iter()
            .flat_map(|layer| layer.texts())
            .map(|text| text.text.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(texts(&original), ["Hĺbka základu"]);
    let mut edits = UnderlayEdits::default();
    edits.added.push(AddedObject::Drawn {
        layer: "notes".to_owned(),
        shape: DrawnShape::Text {
            anchor_mm: [0.0, -1000.0],
            height_mm: 100.0,
            rotation_deg: 0.0,
            text: "Dĺžka steny".to_owned(),
        },
    });
    let written = write_edited_dxf(&source, options, &original.lines, &edits)
        .unwrap_or_else(|error| panic!("{error}"));
    let named = b"\n$DWGCODEPAGE\n3\nANSI_1250\n";
    assert!(
        written.windows(named.len()).any(|window| window == named),
        "{}",
        String::from_utf8_lossy(&written)
    );
    assert_eq!(texts(&read(&written)), ["Hĺbka základu", "Dĺžka steny"]);
}

/// Review 2026-11-06 UL-180: a drawing before DXF 2007 whose header names ANSI_1252 and
/// whose texts are UTF-8 was read in UTF-8, but its header cannot name UTF-8; with texts
/// taken out the few left were read in 1252 again, „Δh = 5“ as „Î”h = 5“. What is not
/// ASCII is written as `\U+XXXX`, which reads alike whatever the header names. Review
/// 2026-11-06 r23 UL-200: so too where a text holds a character of three bytes, „€“ or
/// „–“, which turned the escaping off. And r23 P3: a drawing read in 1252 that is valid
/// UTF-8 too reads in 1252 still once the texts that told it are taken out.
#[test]
fn a_utf8_drawing_under_a_code_page_header_reads_alike_after_texts_are_taken_out() {
    let header = HEADER.replace(
        "9\n$INSUNITS\n",
        "9\n$DWGCODEPAGE\n3\nANSI_1252\n9\n$INSUNITS\n",
    );
    for (written_texts, all, removed, left) in [
        (
            &["Δh = 3", "Δh = 4", "Δh = 5", "εr", "κ"][..],
            &["Δh = 3", "Δh = 4", "Δh = 5", "εr", "κ"][..],
            &[0xB0, 0xB1][..],
            &["Δh = 5", "εr", "κ"][..],
        ),
        (
            &["Кухня", "Спальня", "Ванная", "к"][..],
            &["Кухня", "Спальня", "Ванная", "к"][..],
            &[0xB0, 0xB1, 0xB2][..],
            &["к"][..],
        ),
        (
            &["€ 120", "Δh = 5", "εr"][..],
            &["€ 120", "Δh = 5", "εr"][..],
            &[0xB0][..],
            &["Δh = 5", "εr"][..],
        ),
        (
            &["Ø 20 – 30", "Кухня", "к"][..],
            &["Ø 20 – 30", "Кухня", "к"][..],
            &[0xB0][..],
            &["Кухня", "к"][..],
        ),
        // The bytes of „ÍŽ“ in 1252 are U+034E in UTF-8, those of „Â°“ a degree sign.
        (
            &["\u{34E}", "\u{34E} x", "°C"][..],
            &["ÍŽ", "ÍŽ x", "Â°C"][..],
            &[0xB0, 0xB1][..],
            &["Â°C"][..],
        ),
    ] {
        let mut source = format!("{header}{TABLES}0\nSECTION\n2\nENTITIES\n");
        for (index, text) in written_texts.iter().enumerate() {
            source.push_str(&format!(
                "0\nTEXT\n5\nB{index}\n330\n1F\n100\nAcDbEntity\n8\nnotes\n100\nAcDbText\n\
                 10\n0\n20\n{y}\n30\n0\n40\n250\n1\n{text}\n100\nAcDbText\n",
                y = index * 500
            ));
        }
        source.push_str("0\nENDSEC\n0\nEOF\n");
        let original = read(source.as_bytes());
        let texts = |underlay: &DxfUnderlay| {
            underlay
                .lines
                .layers()
                .iter()
                .flat_map(|layer| layer.texts())
                .map(|text| text.text.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(texts(&original), all);
        let mut edits = UnderlayEdits::default();
        for handle in removed {
            edits
                .removed_objects
                .insert(id_of(&original.lines, *handle));
        }
        let written = write_edited_dxf(
            source.as_bytes(),
            DxfImportOptions::new(None),
            &original.lines,
            &edits,
        )
        .unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(texts(&read(&written)), left);
        assert!(written.is_ascii(), "{}", String::from_utf8_lossy(&written));
    }
}

/// Capability review of r23 UL-200: with what is not ASCII written as `\U+XXXX` all
/// through the file, a block's name, an attribute's tag and value and a hatch's pattern
/// were read back as written, „\U+0394-zna\U+010Dka“: the drawing no longer read as the
/// one edited, and a second save found the insert and the hatch changed in the file.
/// Review 2026-11-07 UL-221: a name of 43 Cyrillic characters, 301 escaped, was measured
/// escaped against the 255 a name holds, and its block was unreadable after one save.
#[test]
fn a_utf8_drawing_under_a_code_page_header_keeps_its_names_through_two_saves() {
    let long_block = "КухонныйШкафНавеснойДвухдверныйШестьдесятСм";
    let long_tag = "НаименованиеИзделияПоКаталогуПроизводителя1";
    assert_eq!(
        (long_block.chars().count(), long_tag.chars().count()),
        (43, 43)
    );
    for [block, value, tag] in [
        ["Δ-značka", "Кухня 𝔸", "МІСТО"],
        [long_block, "Кухня", long_tag],
    ] {
        names_survive_two_saves(block, value, tag);
    }
}

fn names_survive_two_saves(block: &str, value: &str, tag: &str) {
    let header = HEADER.replace(
        "9\n$INSUNITS\n",
        "9\n$DWGCODEPAGE\n3\nANSI_1252\n9\n$INSUNITS\n",
    );
    let named = |part: &str| {
        part.replace("2\nleaf\n", &format!("2\n{block}\n"))
            .replace("1\nD-01\n", &format!("1\n{value}\n"))
            .replace("2\nNAME\n", &format!("2\n{tag}\n"))
            .replace("2\nUSER\n", "2\nØ-vzor\n")
    };
    let notes = "0\nTEXT\n5\nB0\n330\n1F\n100\nAcDbEntity\n8\nnotes\n100\nAcDbText\n\
                 10\n0\n20\n9000\n30\n0\n40\n250\n1\n€ 120\n100\nAcDbText\n\
                 0\nTEXT\n5\nB1\n330\n1F\n100\nAcDbEntity\n8\nnotes\n100\nAcDbText\n\
                 10\n0\n20\n9500\n30\n0\n40\n250\n1\nΔh = 5\n100\nAcDbText\n0\nENDSEC\n";
    let entities = named(ENTITIES).replace("0\nENDSEC\n", notes);
    let source = format!("{header}{TABLES}{}{entities}0\nEOF\n", named(BLOCKS));
    let original = read(source.as_bytes());
    let details = |underlay: &DxfUnderlay| {
        underlay
            .lines
            .objects()
            .objects
            .iter()
            .filter(|object| matches!(object.kind.name(), "INSERT" | "HATCH"))
            .map(|object| format!("{:?}", object.detail))
            .collect::<Vec<_>>()
    };
    let before = details(&original);
    assert!(
        before
            .iter()
            .any(|detail| detail.contains(block) && detail.contains(value) && detail.contains(tag)),
        "{before:?}"
    );
    assert!(before.iter().any(|detail| detail.contains("Ø-vzor")));

    let mut edits = UnderlayEdits::default();
    edits.removed_objects.insert(id_of(&original.lines, 0xB0));
    let once = write_edited_dxf(
        source.as_bytes(),
        DxfImportOptions::new(None),
        &original.lines,
        &edits,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    assert!(once.is_ascii(), "{}", String::from_utf8_lossy(&once));
    assert_eq!(details(&read(&once)), before);

    // Saved again over the file just written, with one more text taken out.
    edits.removed_objects.insert(id_of(&original.lines, 0xB1));
    let twice = write_reported(&once, DxfImportOptions::new(None), &original.lines, &edits)
        .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(
        (
            twice.changed_in_file,
            twice.added_in_file,
            twice.removed_in_file
        ),
        (0, 0, 1)
    );
    assert_eq!(details(&read(&twice.dxf)), before);
}

/// Review 2026-11-07 r26 P3: a drawing Kečup read could not be written at all when a name
/// escaped grew past what a DXF line holds: a layer of 150 „𝔸“ (2 100 escaped), a block
/// of 300 Cyrillic characters the reader passes over. Such a name keeps its line as read.
#[test]
fn a_name_too_long_to_escape_keeps_its_line_through_two_saves() {
    let header = HEADER.replace(
        "9\n$INSUNITS\n",
        "9\n$DWGCODEPAGE\n3\nANSI_1252\n9\n$INSUNITS\n",
    );
    let layer = "𝔸".repeat(150);
    let block = "Ж".repeat(300);
    let named = |part: &str| {
        part.replace("2\nwalls\n", &format!("2\n{layer}\n"))
            .replace("8\nwalls\n", &format!("8\n{layer}\n"))
            .replace("2\nleaf\n", &format!("2\n{block}\n"))
    };
    let source = format!(
        "{header}{}{}{}0\nEOF\n",
        named(TABLES),
        named(BLOCKS),
        named(ENTITIES)
    );
    let original = read(source.as_bytes());
    let layers = |underlay: &DxfUnderlay| {
        let objects = underlay.lines.objects();
        objects
            .objects
            .iter()
            .map(|object| objects.layer_name(object).to_owned())
            .collect::<Vec<_>>()
    };
    let before = layers(&original);
    assert!(before.contains(&layer), "{before:?}");

    let mut edits = UnderlayEdits::default();
    edits.removed_objects.insert(id_of(&original.lines, 0xA3));
    let once = write_edited_dxf(
        source.as_bytes(),
        DxfImportOptions::new(None),
        &original.lines,
        &edits,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let mut kept = before.clone();
    kept.remove(id_of(&original.lines, 0xA3) as usize);
    assert_eq!(layers(&read(&once)), kept);

    let twice = write_edited_dxf(
        &once,
        DxfImportOptions::new(None),
        &read(&once).lines,
        &UnderlayEdits::default(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(layers(&read(&twice)), kept);
}

/// Review 2026-11-07 UL-220: escaped, a character beyond ASCII takes seven (one beyond
/// U+FFFF fourteen), so a long Cyrillic note made a line longer than a DXF line holds,
/// and Kečup could not read the drawing it had written. An MTEXT is written in pieces of
/// group 3, as AutoCAD writes one; a TEXT too long is refused, named.
#[test]
fn a_long_text_beyond_ascii_under_a_code_page_header_is_written_so_it_reads_back() {
    let header = HEADER.replace(
        "9\n$INSUNITS\n",
        "9\n$DWGCODEPAGE\n3\nANSI_1252\n9\n$INSUNITS\n",
    );
    let text = |handle: &str, kind: &str, class: &str, groups: &str| {
        format!(
            "0\n{kind}\n5\n{handle}\n330\n1F\n100\nAcDbEntity\n8\nnotes\n100\n{class}\n\
             10\n0\n20\n0\n30\n0\n40\n250\n{groups}"
        )
    };
    let note = format!("{}{}", "𝔸".repeat(200), "Ж".repeat(50));
    let long = "Ж".repeat(2000);
    let mtext = text(
        "B0",
        "MTEXT",
        "AcDbMText",
        &format!("3\n{note}\n1\n{long}\n"),
    );
    let short = text("B1", "TEXT", "AcDbText", "1\nк\n100\nAcDbText\n");
    let source =
        format!("{header}{TABLES}0\nSECTION\n2\nENTITIES\n{mtext}{short}0\nENDSEC\n0\nEOF\n");
    let original = read(source.as_bytes());
    let texts = |underlay: &DxfUnderlay| {
        underlay
            .lines
            .layers()
            .iter()
            .flat_map(|layer| layer.texts())
            .map(|text| text.text.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(texts(&original), [format!("{note}{long}"), "к".to_owned()]);
    let mut edits = UnderlayEdits::default();
    edits.removed_objects.insert(id_of(&original.lines, 0xB1));
    let written = write_edited_dxf(
        source.as_bytes(),
        DxfImportOptions::new(None),
        &original.lines,
        &edits,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let longest = written.split(|byte| *byte == b'\n').map(<[u8]>::len).max();
    assert!(longest <= Some(2049), "{longest:?}");
    assert_eq!(texts(&read(&written)), [format!("{note}{long}")]);

    let too_long = format!("1\n{}\n100\nAcDbText\n", "Ж".repeat(400));
    let source = source.replace(&short, &text("B1", "TEXT", "AcDbText", &too_long));
    let original = read(source.as_bytes());
    let mut edits = UnderlayEdits::default();
    edits.removed_objects.insert(id_of(&original.lines, 0xB0));
    let refused = write_edited_dxf(
        source.as_bytes(),
        DxfImportOptions::new(None),
        &original.lines,
        &edits,
    );
    assert!(
        matches!(
            refused,
            Err(EditedDxfError::Refused(DxfEditRefusal::TextTooLong {
                ref kind,
                handle: 0xB1,
                code: 1,
                characters: 2800,
                written: TextWritten::Escaped,
            })) if kind == "TEXT"
        ),
        "{refused:?}"
    );
}

/// Review 2026-11-08 CD-243: an MTEXT cut into pieces was cut before a backslash in the
/// last seven bytes only, so a font code longer than `\U+XXXX`, `\fArial|b1|i0;`, was cut
/// in two. A piece is cut before the format code the cut would split.
#[test]
fn a_long_mtext_is_cut_into_pieces_between_its_format_codes() {
    let header = HEADER.replace(
        "9\n$INSUNITS\n",
        "9\n$DWGCODEPAGE\n3\nANSI_1252\n9\n$INSUNITS\n",
    );
    let entity = |handle: &str, kind: &str, class: &str, groups: &str| {
        format!(
            "0\n{kind}\n5\n{handle}\n330\n1F\n100\nAcDbEntity\n8\nnotes\n100\n{class}\n\
             10\n0\n20\n0\n30\n0\n40\n250\n{groups}"
        )
    };
    // Escaped, each unit is 21 bytes, a font code of 14 and `\U+0416`: 2 100 to a line.
    let units = "\\fArial|b1|i0;Ж".repeat(100);
    let mtext = entity(
        "B0",
        "MTEXT",
        "AcDbMText",
        &format!("3\n{units}\n1\n{units}\n"),
    );
    let short = entity("B1", "TEXT", "AcDbText", "1\nk\n100\nAcDbText\n");
    let source =
        format!("{header}{TABLES}0\nSECTION\n2\nENTITIES\n{mtext}{short}0\nENDSEC\n0\nEOF\n");
    let original = read(source.as_bytes());
    let mut edits = UnderlayEdits::default();
    edits.removed_objects.insert(id_of(&original.lines, 0xB1));
    let written = write_edited_dxf(
        source.as_bytes(),
        DxfImportOptions::new(None),
        &original.lines,
        &edits,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let lines = written.split(|byte| *byte == b'\n').collect::<Vec<_>>();
    let pieces = lines
        .windows(2)
        .filter(|pair| matches!(pair[0], b"1" | b"3"))
        .map(|pair| String::from_utf8_lossy(pair[1]).into_owned())
        .filter(|piece| piece.contains("U+0416"))
        .collect::<Vec<_>>();
    assert!(pieces.len() > 10, "{pieces:?}");
    for piece in &pieces {
        assert_eq!(
            piece.matches("\\f").count(),
            piece.matches(';').count(),
            "a font code cut in two: {piece}"
        );
    }
    assert_eq!(pieces.concat(), "\\fArial|b1|i0;\\U+0416".repeat(200));
}

/// Review 2026-11-07 r26 P3: a text too long was said to be written "under the code page
/// its header names" whatever the drawing named, and only the first such text was named,
/// so N of them took N saves. A drawing naming no code page writes its texts as read; one
/// whose header names a code page its texts are not in is told of `\U+XXXX` and DXF 2007,
/// each text at once; a text as read is not told to save as DXF 2007.
#[test]
fn texts_too_long_are_refused_together_by_their_cause() {
    let text = |handle: &str| {
        format!(
            "0\nTEXT\n5\n{handle}\n330\n1F\n100\nAcDbEntity\n8\nnotes\n100\nAcDbText\n\
             10\n0\n20\n0\n30\n0\n40\n250\n1\n{}\n100\nAcDbText\n",
            "Ж".repeat(400)
        )
    };
    let written = |header: &str| {
        let source = format!(
            "{header}{TABLES}0\nSECTION\n2\nENTITIES\n{}{}{}0\nENDSEC\n0\nEOF\n",
            text("B0"),
            text("B1"),
            text("B2")
        );
        let original = read(source.as_bytes());
        let mut edits = UnderlayEdits::default();
        edits.removed_objects.insert(id_of(&original.lines, 0xB0));
        write_edited_dxf(
            source.as_bytes(),
            DxfImportOptions::new(None),
            &original.lines,
            &edits,
        )
    };
    let as_read = written(HEADER).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(
        read(&as_read)
            .lines
            .layers()
            .iter()
            .map(|layer| layer.texts().len())
            .sum::<usize>(),
        2
    );

    let header = HEADER.replace(
        "9\n$INSUNITS\n",
        "9\n$DWGCODEPAGE\n3\nANSI_1252\n9\n$INSUNITS\n",
    );
    let refusal = match written(&header) {
        Err(EditedDxfError::Refused(refusal)) => refusal,
        other => panic!("{other:?}"),
    };
    let too_long = |handle, written| DxfEditRefusal::TextTooLong {
        kind: "TEXT".to_owned(),
        handle,
        code: 1,
        characters: 2800,
        written,
    };
    assert_eq!(
        refusal,
        DxfEditRefusal::Several(vec![
            too_long(0xB1, TextWritten::Escaped),
            too_long(0xB2, TextWritten::Escaped)
        ])
    );
    let message = refusal.to_string();
    assert!(
        message.contains("written as \\U+XXXX")
            && !message.contains("code page its header names")
            && message.contains("save the drawing as DXF 2007"),
        "{message}"
    );

    let as_read = too_long(0xB1, TextWritten::AsRead).to_string();
    assert!(
        !as_read.contains("code page")
            && !as_read.contains("DXF 2007")
            && !as_read.contains("\\U+"),
        "{as_read}"
    );
}

/// Review 2026-11-08 CD-241: a long note drawn in Czech into a drawing read in Windows-1250
/// Review 2026-11-08 CD-241: a text Kečup made, too long for a line as the drawing writes
/// it, was refused by the handle Kečup had given it, found in no file of the user's, and
/// told to save the source as DXF 2007 and import that, which starts every edit over. It
/// is named by its text.
#[test]
fn a_text_copied_too_long_for_its_line_is_named_by_its_text() {
    let header = HEADER.replace(
        "9\n$INSUNITS\n",
        "9\n$DWGCODEPAGE\n3\nANSI_1252\n9\n$INSUNITS\n",
    );
    let source = format!(
        "{header}{TABLES}0\nSECTION\n2\nENTITIES\n0\nTEXT\n5\nB1\n330\n1F\n100\nAcDbEntity\n\
         8\nnotes\n100\nAcDbText\n10\n0\n20\n0\n30\n0\n40\n250\n1\n{}\n100\nAcDbText\n\
         0\nENDSEC\n0\nEOF\n",
        "Ж".repeat(400)
    );
    let original = read(source.as_bytes());
    let text = id_of(&original.lines, 0xB1);
    let mut edits = UnderlayEdits::default();
    edits.removed_objects.insert(text);
    edits.added.push(AddedObject::Copy {
        of: text,
        map: [[1.0, 0.0, 0.0], [0.0, 1.0, 700.0]],
    });
    let refusal = match write_edited_dxf(
        source.as_bytes(),
        DxfImportOptions::new(None),
        &original.lines,
        &edits,
    ) {
        Err(EditedDxfError::Refused(refusal)) => refusal,
        other => panic!("{other:?}"),
    };
    assert!(
        matches!(
            refusal,
            DxfEditRefusal::DrawnTextTooLong {
                ref starts,
                characters: 2800,
                written: Some(TextWritten::Escaped),
            } if *starts == "Ж".repeat(20)
        ),
        "{refusal:?}"
    );
    let message = refusal.to_string();
    assert!(
        message.contains("copied in Kečup")
            && message.contains("\\U+XXXX")
            && !message.contains("handle")
            && !message.contains("DXF 2007"),
        "{message}"
    );
}

/// Review 2026-11-07 UL-220 (capability review): a text drawn into a drawing read in its
/// code page escapes what the page has not as well, and that writer checked no length, so
/// 300 Cyrillic characters made a line of 2 100 Kečup could not read back. Review r26
/// UL-240: it was then refused, naming a handle Kečup had given it, so a note written in
/// Kečup could not be exported. A text drawn too long for a TEXT is an MTEXT, cut into
/// pieces, and reads back the same through two saves; a DXF 12 drawing, which has no
/// MTEXT, refuses it naming the text; a long text in a DXF 2007, whose line holds
/// characters not bytes, stays a TEXT.
#[test]
fn a_text_drawn_too_long_for_a_text_line_is_written_as_an_mtext() {
    let drawn = |text: String| {
        let mut edits = UnderlayEdits::default();
        edits.added.push(AddedObject::Drawn {
            layer: "notes".to_owned(),
            shape: DrawnShape::Text {
                anchor_mm: [0.0, -1000.0],
                height_mm: 100.0,
                rotation_deg: 0.0,
                text,
            },
        });
        edits
    };
    let header = HEADER.replace(
        "9\n$INSUNITS\n",
        "9\n$DWGCODEPAGE\n3\nANSI_1252\n9\n$INSUNITS\n",
    );
    let texts = |dxf: &[u8]| {
        read(dxf)
            .lines
            .layers()
            .iter()
            .flat_map(|layer| layer.texts())
            .map(|text| (text.text.clone(), text.rotation_rad))
            .collect::<Vec<_>>()
    };
    // A note with what an MTEXT reads as format codes, turned as drawn.
    let note = format!("{{\\P}} {}", "Ж".repeat(400));
    let mut turned = drawn(note.clone());
    if let Some(AddedObject::Drawn {
        shape: DrawnShape::Text { rotation_deg, .. },
        ..
    }) = turned.added.first_mut()
    {
        *rotation_deg = 30.0;
    }
    let plain = format!("{HEADER}{TABLES}{BLOCKS}{ENTITIES}0\nEOF\n");
    let coded = format!("{header}{TABLES}{BLOCKS}{ENTITIES}0\nEOF\n");
    for source in [&coded, &plain] {
        let original = read(source.as_bytes());
        let once = write_edited_dxf(
            source.as_bytes(),
            DxfImportOptions::new(None),
            &original.lines,
            &turned,
        )
        .unwrap_or_else(|error| panic!("{error}"));
        let longest = once.split(|byte| *byte == b'\n').map(<[u8]>::len).max();
        assert!(longest <= Some(2049), "{longest:?}");
        let read_once = texts(&once);
        let (_, turn) = read_once
            .iter()
            .find(|(text, _)| *text == note)
            .unwrap_or_else(|| panic!("{read_once:?}"));
        assert!((turn - 30_f64.to_radians()).abs() < 1e-9, "{turn}");
        // Saved again over the file just written, the note as it was.
        let twice = write_edited_dxf(
            &once,
            DxfImportOptions::new(None),
            &read(&once).lines,
            &UnderlayEdits::default(),
        )
        .unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(texts(&twice), read_once);
    }

    let r12 = R12.replace(
        "9\n$INSUNITS\n",
        "9\n$DWGCODEPAGE\n3\nANSI_1252\n9\n$INSUNITS\n",
    );
    let original = read(r12.as_bytes());
    let refused = write_edited_dxf(
        r12.as_bytes(),
        DxfImportOptions::new(None),
        &original.lines,
        &drawn("Ж".repeat(300)),
    );
    assert!(
        matches!(
            refused,
            Err(EditedDxfError::Refused(DxfEditRefusal::DrawnTextTooLong {
                ref starts,
                characters: 2100,
                written: None,
            })) if starts.starts_with("ЖЖЖ")
        ),
        "{:?}",
        refused.map(|written| written.split(|byte| *byte == b'\n').map(<[u8]>::len).max())
    );

    let source = coded.replace("AC1015", "AC1021");
    let original = read(source.as_bytes());
    let long = "Ж".repeat(1500);
    let written = write_edited_dxf(
        source.as_bytes(),
        DxfImportOptions::new(None),
        &original.lines,
        &drawn(long.clone()),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let mtexts = |dxf: &[u8]| dxf.windows(7).filter(|kind| kind == b"\nMTEXT").count();
    assert_eq!(mtexts(&written), mtexts(source.as_bytes()));
    let read_back = texts(&written);
    assert!(
        read_back.iter().any(|(text, _)| *text == long),
        "{}",
        read_back.len()
    );
}

/// Review 2026-10-31 P3: a polyline drawn into an R13 drawing was written as LWPOLYLINE,
/// which came only with R14. It is a POLYLINE there, with its VERTEX and SEQEND marked as
/// R13 marks them and owned by it.
#[test]
fn a_polyline_drawn_into_an_r13_drawing_is_one_r13_knows() {
    let header = HEADER.replace("AC1015", "AC1012");
    let entities = ENTITIES.split("0\nARC\n").next().unwrap().to_owned();
    let source = format!("{header}{TABLES}{entities}0\nENDSEC\n0\nEOF\n");
    let original = read(source.as_bytes());
    let lines = &original.lines;
    let mut edits = UnderlayEdits::default();
    edits.added.push(AddedObject::Drawn {
        layer: "walls".to_owned(),
        shape: DrawnShape::Polyline {
            points_mm: vec![[0.0, -2000.0], [3000.0, -2000.0], [3000.0, -2500.0]],
            closed: true,
        },
    });

    let written = write_edited_dxf(
        source.as_bytes(),
        DxfImportOptions::new(None),
        lines,
        &edits,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let text = String::from_utf8(written.clone()).unwrap();
    assert!(!text.contains("LWPOLYLINE"), "{text}");
    let records = records(&text);
    let at = records
        .iter()
        .position(|record| record.starts_with("0\nPOLYLINE\n"))
        .unwrap_or_else(|| panic!("{text}"));
    let polyline = &records[at];
    assert!(polyline.contains("100\nAcDb2dPolyline\n"), "{polyline}");
    let handle = |record: &str| {
        let lines = record.lines().collect::<Vec<_>>();
        lines
            .chunks(2)
            .find(|pair| pair[0] == "5")
            .map(|pair| pair[1].to_owned())
            .unwrap()
    };
    let owner = format!("330\n{}\n", handle(polyline));
    let kinds = records[at + 1..at + 5]
        .iter()
        .map(|record| record.lines().nth(1).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(kinds, ["VERTEX", "VERTEX", "VERTEX", "SEQEND"]);
    for vertex in &records[at + 1..at + 4] {
        assert!(
            vertex.contains("100\nAcDbVertex\n100\nAcDb2dVertex\n") && vertex.contains(&owner),
            "{vertex}"
        );
    }
    assert!(records[at + 4].contains(&owner), "{}", records[at + 4]);

    let again = read(&written);
    let layers = original
        .layers
        .iter()
        .enumerate()
        .map(|(index, name)| UnderlayLayer {
            name: name.clone(),
            tag: TagId(10 + index as u64),
        })
        .collect::<Vec<_>>();
    assert_same(
        &drawn(&again.lines, &again.layers),
        &drawn(&lines.clone().edited(&edits, &layers), &original.layers),
    );
}

/// Review 2026-11-08 CD-240: a discarded edit takes the copies of its object out where
/// they are, so the objects added after them keep their ids; a copy taken out needs no
/// entity, so the drawing is written though the file changed the object copied. CD-242:
/// an edit refused for an object without a handle can be discarded too.
#[test]
fn a_copy_taken_out_needs_no_entity_of_the_file() {
    let source = source();
    let original = read(source.as_bytes());
    let lines = &original.lines;
    let line = id_of(lines, 0xA0);
    let copy = u32::try_from(lines.objects().objects.len()).unwrap();
    let mut edits = UnderlayEdits::default();
    edits.added.push(AddedObject::Copy {
        of: line,
        map: [[1.0, 0.0, 0.0], [0.0, 1.0, 700.0]],
    });
    let changed = source.replace("11\n4000\n21\n0\n", "11\n4100\n21\n0\n");
    let refusal = match write_edited_dxf(
        changed.as_bytes(),
        DxfImportOptions::new(None),
        lines,
        &edits,
    ) {
        Err(EditedDxfError::Refused(refusal)) => refusal,
        other => panic!("{other:?}"),
    };
    assert_eq!(refusal.refused_edits(), [line], "{refusal:?}");
    edits.removed_objects.insert(copy);
    let written = write_edited_dxf(
        changed.as_bytes(),
        DxfImportOptions::new(None),
        lines,
        &edits,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(read(&written).lines, read(changed.as_bytes()).lines);

    assert_eq!(DxfEditRefusal::NoHandle { object: 4 }.refused_edits(), [4]);
}

/// Review 2026-11-06 P3: of the edits refused as their entities changed in the file, only
/// the first was named, so N of them took N exports. All are named at once.
#[test]
fn every_edit_refused_by_the_file_is_named_at_once() {
    let source = source();
    let original = read(source.as_bytes());
    let lines = &original.lines;
    let (line, circle) = (id_of(lines, 0xA0), id_of(lines, 0xA7));
    let mut edits = UnderlayEdits::default();
    for id in [line, circle] {
        edits
            .moved_objects
            .insert(id, [[1.0, 0.0, 0.0], [0.0, 1.0, 700.0]]);
    }
    let changed = source
        .replace("11\n4000\n21\n0\n", "11\n4100\n21\n0\n")
        .replace(
            "10\n6000\n20\n0\n30\n0\n40\n300\n",
            "10\n6000\n20\n0\n30\n0\n40\n350\n",
        );
    let refusal = match write_edited_dxf(
        changed.as_bytes(),
        DxfImportOptions::new(None),
        lines,
        &edits,
    ) {
        Err(EditedDxfError::Refused(refusal)) => refusal,
        other => panic!("{other:?}"),
    };
    assert_eq!(refusal.refused_edits(), [line, circle], "{refusal:?}");
    let message = refusal.to_string();
    assert!(
        message.starts_with("2 edits are refused: 1) object ")
            && message.contains("the LINE of handle A0")
            && message.contains("; 2) object ")
            && message.contains("the CIRCLE of handle A7"),
        "{message}"
    );

    // Review 2026-11-06 r23 CD-201: 9 999 refused edits were said in 3.5 MB, into the
    // status line and an MCP reply. The first five are named, the rest counted.
    let many = DxfEditRefusal::Several(
        (0..9_999)
            .map(|object| DxfEditRefusal::NoHandle { object })
            .collect(),
    );
    let message = many.to_string();
    assert!(
        message.starts_with("9999 edits are refused: 1) object 0")
            && message.contains("; 5) object 4")
            && !message.contains("6) object 5")
            && message.ends_with("; and 9994 more"),
        "{message}"
    );
    assert!(message.len() < 2_000, "{}", message.len());
}

/// Review 2026-11-06 r23 CD-202: a drawing in metres at geodetic coordinates (S-JTSK, UTM:
/// some 5e9 mm, where a step of `f64` is 1e-6 mm) written back with 15 significant digits
/// was read as other lines at a tolerance of 1e-7 mm, and the edit refused. Its own
/// rounding changes nothing; a real change still refuses.
#[test]
fn a_geodetic_drawing_written_back_with_its_own_rounding_is_edited() {
    let line = |handle: &str, x: &str, y: &str| {
        format!(
            "0\nLINE\n5\n{handle}\n330\n1F\n100\nAcDbEntity\n8\nwalls\n100\nAcDbLine\n\
             10\n{x}\n20\n{y}\n30\n0\n11\n512346.123456789\n21\n5432110.123456789\n31\n0\n"
        )
    };
    let drawing = |first: &str| {
        format!(
            "{}{TABLES}0\nSECTION\n2\nENTITIES\n{first}{}0\nENDSEC\n0\nEOF\n",
            HEADER.replace("$INSUNITS\n70\n4", "$INSUNITS\n70\n6"),
            line("B1", "512340.5", "5432100.25"),
        )
    };
    let source = drawing(&line("B0", "512345.123456789", "5432109.123456789"));
    let original = read(source.as_bytes());
    let lines = &original.lines;
    let mut edits = UnderlayEdits::default();
    edits
        .moved_objects
        .insert(id_of(lines, 0xB0), [[1.0, 0.0, 1000.0], [0.0, 1.0, 0.0]]);
    let options = DxfImportOptions::new(None);
    for rounded in ["512345.123456789", "512345.12345679", "512345.1234567891"] {
        let written = write_reported(
            drawing(&line("B0", rounded, "5432109.12345679")).as_bytes(),
            options,
            lines,
            &edits,
        )
        .unwrap_or_else(|error| panic!("{rounded}: {error}"));
        assert_eq!(written.changed_in_file, 0, "{rounded}");
    }
    // Moved by a millimetre in the file, it is refused as changed there, and said to lie
    // where the file has it, not where it lies against the underlay's origin.
    let refused = write_reported(
        drawing(&line("B0", "512345.124456789", "5432109.123456789")).as_bytes(),
        options,
        lines,
        &edits,
    );
    let Err(EditedDxfError::Refused(refusal)) = refused else {
        panic!("{refused:?}")
    };
    let message = refusal.to_string();
    assert!(message.contains("512345123, 5432109123 mm"), "{message}");
}

/// Review 2026-11-06 P3: in a drawing without handles an entity is told by its place
/// alone. With the first line deleted in the file, the edited second line was refused as
/// lying where the third does now. No place is named: its entity cannot be told.
#[test]
fn in_a_drawing_without_handles_that_lost_an_entity_no_other_place_is_named() {
    let original = read(R12.as_bytes());
    let lines = &original.lines;
    let mut edits = UnderlayEdits::default();
    // The line at y = 1000, the second top-level object.
    edits
        .moved_objects
        .insert(1, [[1.0, 0.0, 0.0], [0.0, 1.0, 500.0]]);
    let lost = R12.replacen(
        "0\nLINE\n8\nwalls\n10\n0\n20\n0\n30\n0\n11\n4000\n21\n0\n31\n0\n",
        "",
        1,
    );
    assert_ne!(lost, R12);
    let error =
        write_edited_dxf(lost.as_bytes(), DxfImportOptions::new(None), lines, &edits).unwrap_err();
    assert!(
        matches!(
            error,
            EditedDxfError::Refused(DxfEditRefusal::NoHandle { object: 1 })
        ),
        "{error}"
    );
}
