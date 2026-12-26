//! Peťo 2026-12-08, bod 11: a hatch of an underlay's drawing, read or drawn in Kečup, given
//! a line pattern (of a `.PAT` file too), a scale and an angle in one Undo step; drawn so,
//! moved, turned and copied with its pattern, and kept in the document.
use ketchup_model::document::DocumentStore;
use ketchup_model::graph::sha256_bytes;
use ketchup_model::import::{DxfImportOptions, read_dxf_underlay, write_edited_dxf};
use ketchup_model::persistence;
use ketchup_model::underlay::drawn::DrawnShape;
use ketchup_model::underlay::edits::{
    ObjectTransform, UnderlayObjectError, plan_underlay_drawing, plan_underlay_edit_discard,
    plan_underlay_object_transform,
};
use ketchup_model::underlay::hatch_pattern::{parse_pat, standard_patterns};
use ketchup_model::underlay::objects::ObjectDetail;
use ketchup_model::underlay::rehatch::{Hatch, hatch_of, plan_underlay_hatch_edit};
use ketchup_model::underlay::{UnderlayId, UnderlayLines, plan_underlay};

/// A line and a solid hatch of a 1000 mm square on layer `walls`.
const DRAWING: &str = "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1018\n9\n$HANDSEED\n5\n100\n\
     9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
     0\nSECTION\n2\nENTITIES\n\
     0\nLINE\n5\n10\n100\nAcDbEntity\n8\nwalls\n100\nAcDbLine\n10\n0\n20\n-100\n11\n1000\n21\n-100\n\
     0\nHATCH\n5\n20\n100\nAcDbEntity\n8\nwalls\n100\nAcDbHatch\n10\n0\n20\n0\n30\n0\n2\nSOLID\n\
     70\n1\n71\n0\n91\n1\n92\n3\n72\n0\n73\n1\n93\n4\n10\n0\n20\n0\n10\n1000\n20\n0\n\
     10\n1000\n20\n1000\n10\n0\n20\n1000\n97\n0\n75\n0\n76\n1\n98\n0\n\
     0\nENDSEC\n0\nEOF\n";

/// A Czech concrete pattern as a `.PAT` file of one writes it.
const CSN_BETON: &str = "*CSN_BETON, Beton\n45, 0,0, 0,4, 3,-1.5\n135, 1,0, 2,4, 0,-2.5\n";

fn id_of(lines: &UnderlayLines, handle: u64) -> u32 {
    let index = (lines.objects().objects.iter())
        .position(|object| object.parent.is_none() && object.handle == handle)
        .unwrap();
    u32::try_from(index).unwrap()
}

/// The straight pieces and the fills object `id` draws.
fn drawn_by(lines: &UnderlayLines, id: u32) -> (Vec<[[f64; 2]; 2]>, usize) {
    let object = &lines.objects().objects[usize::try_from(id).unwrap()];
    let (mut pieces, mut fills) = (Vec::new(), 0);
    for part in &object.parts {
        let layer = &lines.layers()[usize::try_from(part.layer).unwrap()];
        let range = |range: &std::ops::Range<u32>| {
            usize::try_from(range.start).unwrap()..usize::try_from(range.end).unwrap()
        };
        let points = range(&part.points);
        // Straight pieces from a point to the next of one polyline.
        let ends = layer.polyline_ends();
        pieces.extend(
            points
                .clone()
                .zip(points.clone().skip(1))
                .filter(|(at, _)| !ends.contains(&(at + 1)))
                .map(|(at, next)| [layer.points_mm()[at], layer.points_mm()[next]]),
        );
        fills += range(&part.fills).len();
    }
    (pieces, fills)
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

fn direction_deg([start, end]: [[f64; 2]; 2]) -> f64 {
    (end[1] - start[1])
        .atan2(end[0] - start[0])
        .to_degrees()
        .rem_euclid(180.0)
}

#[test]
fn a_hatch_of_a_drawing_takes_a_pattern_in_one_undo_step_and_moves_with_it() {
    let read = read_dxf_underlay(DRAWING.as_bytes(), DxfImportOptions::new(None))
        .unwrap()
        .lines;
    let [line, hatch] = [0x10, 0x20].map(|handle| id_of(&read, handle));
    let (mut document, id) = document_of(&read);
    let drawn = |document: &DocumentStore| {
        let underlay = document.current().underlay(id).unwrap().clone();
        read.clone().edited(&underlay.edits, &underlay.layers)
    };
    let rehatch = |document: &mut DocumentStore, object: u32, edit: Hatch| {
        let batch =
            plan_underlay_hatch_edit(&document.current(), id, &drawn(document), object, edit)?;
        document.apply_batch(&batch).unwrap();
        Ok::<_, UnderlayObjectError>(())
    };
    let known = standard_patterns();

    // As read: its square, solid.
    let as_read = hatch_of(&read, &Default::default(), hatch, &known).unwrap();
    assert_eq!(as_read.pattern, None);
    assert_eq!(as_read.rings_mm[0].len(), 4);
    assert_eq!(hatch_of(&read, &Default::default(), line, &known), None);
    assert_eq!(drawn_by(&read, hatch), (Vec::new(), 1));

    let ansi31 = Hatch {
        pattern: Some(known[0].clone()),
        scale: 10.0,
        ..as_read.clone()
    };
    // Only a hatch takes one, one a drawing can hold and not too dense to draw.
    assert_eq!(
        rehatch(&mut document, line, ansi31.clone()).unwrap_err(),
        UnderlayObjectError::NotAHatch(line)
    );
    for invalid in [
        Hatch {
            scale: 0.0,
            ..ansi31.clone()
        },
        Hatch {
            angle_deg: f64::NAN,
            ..ansi31.clone()
        },
        Hatch {
            rings_mm: vec![vec![[0.0, 0.0], [1.0, 0.0]]],
            ..ansi31.clone()
        },
    ] {
        assert_eq!(
            rehatch(&mut document, hatch, invalid).unwrap_err(),
            UnderlayObjectError::InvalidHatch
        );
    }
    let dense = Hatch {
        scale: 0.001,
        ..ansi31.clone()
    };
    assert!(matches!(
        rehatch(&mut document, hatch, dense).unwrap_err(),
        UnderlayObjectError::HatchTooDense(_)
    ));

    let steps = document.visible_undo_steps();
    rehatch(&mut document, hatch, ansi31.clone()).unwrap();
    assert_eq!(document.visible_undo_steps(), steps + 1);
    let lines = drawn(&document);
    let (pieces, fills) = drawn_by(&lines, hatch);
    assert_eq!(fills, 0);
    // Lines 31.75 mm apart across the 1414 mm diagonal, all at 45° inside the square.
    assert!((44..=46).contains(&pieces.len()), "{}", pieces.len());
    for piece in &pieces {
        assert!((direction_deg(*piece) - 45.0).abs() < 1e-6);
        assert!(
            piece
                .iter()
                .flatten()
                .all(|value| (-1e-6..=1000.0 + 1e-6).contains(value))
        );
    }
    let object = &lines.objects().objects[usize::try_from(hatch).unwrap()];
    assert!(matches!(
        &object.detail,
        ObjectDetail::Hatch { pattern, solid: false, .. } if pattern == "ANSI31"
    ));
    let edits = document.current().underlay(id).unwrap().edits.clone();
    assert_eq!(
        hatch_of(&lines, &edits, hatch, &known),
        Some(ansi31.clone())
    );
    // The line is as it was.
    assert_eq!(drawn_by(&lines, line), drawn_by(&read, line));

    // Moved and turned a quarter, its pattern turns and moves with it.
    let turn = [[0.0, -1.0, 2000.0], [1.0, 0.0, 0.0]];
    let batch = plan_underlay_object_transform(
        &document.current(),
        id,
        &drawn(&document),
        &[hatch],
        &turn,
        ObjectTransform::Move { known: &[] },
    )
    .unwrap();
    document.apply_batch(&batch).unwrap();
    let (turned, _) = drawn_by(&drawn(&document), hatch);
    assert_eq!(turned.len(), pieces.len());
    for piece in &turned {
        assert!((direction_deg(*piece) - 135.0).abs() < 1e-6);
        assert!(
            piece
                .iter()
                .all(|[x, y]| (1000.0 - 1e-6..=2000.0 + 1e-6).contains(x)
                    && (-1e-6..=1000.0 + 1e-6).contains(y))
        );
    }
    // A copy scaled twice draws its lines twice as far apart: as many across a square
    // twice as large.
    let scale = [[2.0, 0.0, 0.0], [0.0, 2.0, 3000.0]];
    let batch = plan_underlay_object_transform(
        &document.current(),
        id,
        &drawn(&document),
        &[hatch],
        &scale,
        ObjectTransform::Copy { read: &read },
    )
    .unwrap();
    document.apply_batch(&batch).unwrap();
    let copy = u32::try_from(read.objects().objects.len()).unwrap();
    let (copied, _) = drawn_by(&drawn(&document), copy);
    assert_eq!(copied.len(), turned.len());

    // A hatch drawn in Kečup takes a pattern of a .PAT file.
    let beton = parse_pat(CSN_BETON).unwrap().remove(0);
    let square = vec![
        [0.0, 5000.0],
        [100.0, 5000.0],
        [100.0, 5100.0],
        [0.0, 5100.0],
    ];
    let shape = DrawnShape::Hatch {
        rings_mm: vec![square.clone()],
    };
    let batch = plan_underlay_drawing(&document.current(), id, "walls", vec![shape]).unwrap();
    document.apply_batch(&batch).unwrap();
    let added = copy + 1;
    let concrete = Hatch {
        pattern: Some(beton),
        ..Hatch::solid(vec![square])
    };
    rehatch(&mut document, added, concrete).unwrap();
    let (dashes, fills) = drawn_by(&drawn(&document), added);
    assert_eq!(fills, 0);
    assert!(dashes.len() > 100, "{}", dashes.len());

    // Saved and opened, the changes are there.
    let rehatched = |document: &DocumentStore| {
        (document.current().underlay(id).unwrap().edits)
            .rehatched_objects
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
            .rehatched_objects,
        rehatched(&document)
    );
    assert_eq!(rehatched(&document).len(), 3);

    // Discarded, the hatch is as read again; undone, it is patterned again.
    let batch =
        plan_underlay_edit_discard(&document.current(), id, &drawn(&document), &[hatch]).unwrap();
    document.apply_batch(&batch).unwrap();
    assert_eq!(drawn_by(&drawn(&document), hatch), (Vec::new(), 1));
    document.undo().unwrap();
    assert_eq!(drawn_by(&drawn(&document), hatch).0.len(), turned.len());
}

/// The pieces `pieces`, each end rounded to 1e-6 mm, sorted.
fn sorted(mut pieces: Vec<[[f64; 2]; 2]>) -> Vec<[[f64; 2]; 2]> {
    for piece in &mut pieces {
        for value in piece.iter_mut().flatten() {
            *value = (*value * 1e6).round() / 1e6;
        }
    }
    pieces.sort_by(|a, b| {
        (a.iter().flatten())
            .zip(b.iter().flatten())
            .map(|(a, b)| a.total_cmp(b))
            .find(|order| order.is_ne())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    pieces
}

/// The top-level hatch of `lines` its drawing names `pattern`.
fn hatch_named(lines: &UnderlayLines, pattern: &str) -> u32 {
    let index = (lines.objects().objects.iter())
        .position(|object| {
            object.parent.is_none()
                && matches!(&object.detail, ObjectDetail::Hatch { pattern: own, .. } if own == pattern)
        })
        .unwrap();
    u32::try_from(index).unwrap()
}

#[test]
fn hatches_changed_in_kecup_are_written_back_and_read_again_alike() {
    let read = read_dxf_underlay(DRAWING.as_bytes(), DxfImportOptions::new(None))
        .unwrap()
        .lines;
    let hatch = id_of(&read, 0x20);
    let (mut document, id) = document_of(&read);
    let drawn = |document: &DocumentStore| {
        let underlay = document.current().underlay(id).unwrap().clone();
        read.clone().edited(&underlay.edits, &underlay.layers)
    };
    let rehatch = |document: &mut DocumentStore, object: u32, edit: Hatch| {
        let batch =
            plan_underlay_hatch_edit(&document.current(), id, &drawn(document), object, edit)
                .unwrap();
        document.apply_batch(&batch).unwrap();
    };
    let known = standard_patterns();

    // The hatch read: ANSI31 at scale 10 and 15°, a corner of its square moved out.
    let mut ansi31 = Hatch {
        pattern: Some(known[0].clone()),
        scale: 10.0,
        angle_deg: 15.0,
        ..hatch_of(&read, &Default::default(), hatch, &known).unwrap()
    };
    ansi31.rings_mm[0][2] = [1200.0, 1100.0];
    rehatch(&mut document, hatch, ansi31);
    // One drawn in Kečup, in CSN_BETON of a .PAT file.
    let square = vec![
        [0.0, 2000.0],
        [100.0, 2000.0],
        [100.0, 2100.0],
        [0.0, 2100.0],
    ];
    let shape = DrawnShape::Hatch {
        rings_mm: vec![square.clone()],
    };
    let batch = plan_underlay_drawing(&document.current(), id, "walls", vec![shape]).unwrap();
    document.apply_batch(&batch).unwrap();
    let added = u32::try_from(read.objects().objects.len()).unwrap();
    let concrete = Hatch {
        pattern: Some(parse_pat(CSN_BETON).unwrap().remove(0)),
        angle_deg: 30.0,
        ..Hatch::solid(vec![square])
    };
    rehatch(&mut document, added, concrete);

    let edits = document.current().underlay(id).unwrap().edits.clone();
    let written = write_edited_dxf(
        DRAWING.as_bytes(),
        DxfImportOptions::new(None),
        &read,
        &edits,
    )
    .unwrap()
    .dxf;
    let again = read_dxf_underlay(&written, DxfImportOptions::new(None))
        .unwrap()
        .lines;
    let lines = drawn(&document);

    // The hatch read keeps its handle and is read again drawing the dashes Kečup drew.
    let kept = id_of(&again, 0x20);
    assert_eq!(hatch_named(&again, "ANSI31"), kept);
    let (dashes, fills) = drawn_by(&lines, hatch);
    assert!(dashes.len() > 30, "{}", dashes.len());
    assert_eq!(drawn_by(&again, kept).1, fills);
    assert_eq!(sorted(drawn_by(&again, kept).0), sorted(dashes));
    // So is the one drawn, in CSN_BETON.
    let beton = hatch_named(&again, "CSN_BETON");
    let (dashes, _) = drawn_by(&lines, added);
    assert!(dashes.len() > 100, "{}", dashes.len());
    assert_eq!(sorted(drawn_by(&again, beton).0), sorted(dashes));

    // ANSI31 is predefined, CSN_BETON custom; neither follows a boundary nor is painted.
    let text: String = String::from_utf8(written)
        .unwrap()
        .lines()
        .map(|line| format!("{}\n", line.trim()))
        .collect();
    assert!(text.contains("2\nANSI31\n70\n0\n71\n0\n91\n1\n"), "{text}");
    assert!(
        text.contains("75\n0\n76\n1\n52\n15\n41\n10\n77\n0\n78\n1\n53\n60\n"),
        "{text}"
    );
    assert!(
        text.contains("75\n0\n76\n2\n52\n30\n41\n1\n77\n0\n78\n2\n"),
        "{text}"
    );
    assert!(!text.contains("62\n254\n"), "{text}");
}

/// A 1000 mm square hatched in HONEYISH, a pattern Kečup does not know by name, at scale 2
/// and 30°: its one family of lines 20 mm apart, as the file defines them.
const OWN_PATTERN: &str = "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1018\n9\n$HANDSEED\n5\n100\n\
     9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
     0\nSECTION\n2\nENTITIES\n\
     0\nHATCH\n5\n20\n100\nAcDbEntity\n8\nwalls\n100\nAcDbHatch\n10\n0\n20\n0\n30\n0\n2\nHONEYISH\n\
     70\n0\n71\n0\n91\n1\n92\n3\n72\n0\n73\n1\n93\n4\n10\n0\n20\n0\n10\n1000\n20\n0\n\
     10\n1000\n20\n1000\n10\n0\n20\n1000\n97\n0\n75\n0\n76\n1\n52\n30\n41\n2\n77\n0\n78\n1\n\
     53\n30\n43\n0\n44\n0\n45\n-10\n46\n17.32050807568877\n79\n0\n98\n0\n\
     0\nENDSEC\n0\nEOF\n";

#[test]
fn a_pattern_the_file_defines_takes_another_scale_and_angle_and_is_kept() {
    // Peťo 2026-12-11, bod 11: on a hatch of a DWG the scale and angle were grey.
    let read = read_dxf_underlay(OWN_PATTERN.as_bytes(), DxfImportOptions::new(None))
        .unwrap()
        .lines;
    let hatch = id_of(&read, 0x20);
    let known = standard_patterns();
    let as_read = hatch_of(&read, &Default::default(), hatch, &known).unwrap();
    let pattern = as_read
        .pattern
        .clone()
        .expect("the pattern the file defines");
    assert_eq!(pattern.name, "HONEYISH");
    assert!((as_read.scale - 2.0).abs() < 1e-9);
    assert!((as_read.angle_deg - 30.0).abs() < 1e-9);
    // At its scale and angle it draws what was read.
    let (read_dashes, _) = drawn_by(&read, hatch);
    assert!(read_dashes.len() > 40, "{}", read_dashes.len());
    assert_eq!(
        sorted(as_read.dashes().unwrap()),
        sorted(read_dashes.clone())
    );

    // The lines held in the drawing's blob, a version that keeps the pattern.
    let blob = read.encode();
    assert!(blob.starts_with(b"KUNDRLYD"));
    let decoded = UnderlayLines::decode(&blob, read.layers().len()).unwrap();
    assert_eq!(
        hatch_of(&decoded, &Default::default(), hatch, &known),
        Some(as_read.clone())
    );

    // Twice the scale and a quarter turn: half as many lines, at 120°, one Undo step.
    let (mut document, id) = document_of(&read);
    let steps = document.visible_undo_steps();
    let edit = Hatch {
        scale: 4.0,
        angle_deg: 120.0,
        ..as_read
    };
    let batch = plan_underlay_hatch_edit(&document.current(), id, &read, hatch, edit).unwrap();
    document.apply_batch(&batch).unwrap();
    assert_eq!(document.visible_undo_steps(), steps + 1);
    let underlay = document.current().underlay(id).unwrap().clone();
    let lines = read.clone().edited(&underlay.edits, &underlay.layers);
    let (dashes, _) = drawn_by(&lines, hatch);
    let ratio = read_dashes.len() as f64 / dashes.len() as f64;
    assert!(
        (1.7..=2.3).contains(&ratio),
        "{} / {}",
        read_dashes.len(),
        dashes.len()
    );
    for piece in &dashes {
        assert!((direction_deg(*piece) - 120.0).abs() < 1e-6);
    }
}

/// Peťo's RD A drawing (2026-10) hatches floors in FP1_22, FP2_43 and FP3_61, tile patterns
/// of 1276 and 2050 families of lines each, more than a pattern Kečup keeps holds: the
/// drawing was refused whole, "an underlay object has an unknown kind". Such a hatch is
/// drawn as read, its pattern not kept; the drawing opens.
#[test]
fn a_hatch_of_more_line_families_than_a_pattern_holds_is_drawn_and_the_drawing_opens() {
    use ketchup_model::underlay::hatch_pattern::MAX_PATTERN_LINES;
    let families = MAX_PATTERN_LINES + 1;
    let lines = (0..families)
        .map(|family| format!("53\n0\n43\n0\n44\n{family}.5\n45\n0\n46\n300\n79\n0\n"))
        .collect::<String>();
    let drawing = OWN_PATTERN
        .replace("78\n1\n", &format!("78\n{families}\n"))
        .replace(
            "53\n30\n43\n0\n44\n0\n45\n-10\n46\n17.32050807568877\n79\n0\n",
            &lines,
        );
    assert!(drawing.contains(&format!("78\n{families}\n53\n0\n43\n0\n44\n0.5\n")));
    let read = read_dxf_underlay(drawing.as_bytes(), DxfImportOptions::new(None))
        .unwrap()
        .lines;
    let hatch = id_of(&read, 0x20);
    let (dashes, _) = drawn_by(&read, hatch);
    assert!(dashes.len() > families, "{}", dashes.len());

    let blob = read.encode_readable().unwrap();
    let decoded = UnderlayLines::decode(&blob, read.layers().len()).unwrap();
    assert_eq!(drawn_by(&decoded, hatch).0.len(), dashes.len());
}
