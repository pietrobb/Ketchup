//! Linear dimensions of a drawing as live objects (Peťo 2026-12-08, bod 9): value, what
//! they draw, the six grips and the limit of the dimension line.

use ketchup_model::document::DocumentStore;
use ketchup_model::graph::sha256_bytes;
use ketchup_model::import::{DxfImportOptions, read_dxf_underlay};
use ketchup_model::persistence;
use ketchup_model::underlay::dimension::{
    DimensionGrip, DimensionMark, DimensionStyle, DimensionTextPlace, LinearDimension,
    plan_underlay_dimension, plan_underlay_dimension_edit,
};
use ketchup_model::underlay::drawn::AddedObject;
use ketchup_model::underlay::edits::UnderlayObjectError;
use ketchup_model::underlay::objects::ObjectDetail;
use ketchup_model::underlay::text::{TextHorizontal, TextVertical};
use ketchup_model::underlay::{UnderlayId, UnderlayLines, plan_underlay};

fn close(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6
}

/// 3500 mm along +X, the line 1 m below the points, drawn at 1 : 50.
fn wall() -> LinearDimension {
    LinearDimension::new(
        [0.0, 0.0],
        [3500.0, 0.0],
        [0.0, -1000.0],
        0.0,
        DimensionStyle::default(),
    )
}

#[test]
fn a_dimension_measures_along_its_line_and_writes_its_value() {
    let dimension = wall();
    assert!(dimension.is_valid());
    assert!((dimension.measurement() - 3500.0).abs() < 1e-9);
    assert_eq!(dimension.text(), "3500");
    let [start, end] = dimension.ends();
    assert!(close(start, [0.0, -1000.0]) && close(end, [3500.0, -1000.0]));

    let mut slanted = dimension.clone();
    slanted.second_mm = [3500.0, 700.0];
    assert!(
        (slanted.measurement() - 3500.0).abs() < 1e-9,
        "only along it"
    );

    let mut own = dimension.clone();
    own.text_override = "<> mm".into();
    own.style.decimals = 1;
    assert_eq!(own.text(), "3500,0 mm");

    let mut flat = dimension;
    flat.second_mm = [0.0, 300.0];
    assert!(
        !flat.is_valid(),
        "two points not apart along it measure nothing"
    );
}

#[test]
fn it_draws_extension_lines_the_line_two_ticks_and_its_text_above() {
    let dimension = wall();
    let style = dimension.style;
    let drawing = dimension.drawing();
    assert!(drawing.fills.is_empty());
    // Two extension lines, the dimension line, two ticks.
    assert_eq!(drawing.lines.len(), 5);
    let first = &drawing.lines[0];
    assert!(close(first[0], [0.0, -style.extension_gap_mm]));
    assert!(close(first[1], [0.0, -1000.0 - style.extension_beyond_mm]));
    assert!(close(drawing.lines[2][0], [0.0, -1000.0]));
    assert!(close(drawing.lines[2][1], [3500.0, -1000.0]));
    // Ticks slant the same way at both ends, centred on them, mark_size long.
    for (tick, foot) in [
        (&drawing.lines[3], [0.0, -1000.0]),
        (&drawing.lines[4], [3500.0, -1000.0]),
    ] {
        let middle = [
            (tick[0][0] + tick[1][0]) / 2.0,
            (tick[0][1] + tick[1][1]) / 2.0,
        ];
        assert!(close(middle, foot));
        let [dx, dy] = [tick[1][0] - tick[0][0], tick[1][1] - tick[0][1]];
        assert!((dx.hypot(dy) - style.mark_size_mm).abs() < 1e-9);
        assert!((dx - dy).abs() < 1e-9 && dx > 0.0, "45° up to the right");
    }
    let text = &drawing.text;
    assert_eq!(text.text, "3500");
    assert_eq!(text.horizontal, TextHorizontal::Center);
    assert_eq!(text.vertical, TextVertical::Middle);
    let above = -1000.0 + style.text_gap_mm + style.text_height_mm / 2.0;
    assert!(close(text.anchor_mm, [1750.0, above]));
    assert!(text.rotation_rad.abs() < 1e-12);

    let mut arrows = wall();
    arrows.style.mark = DimensionMark::Arrow;
    let drawing = arrows.drawing();
    assert_eq!(drawing.lines.len(), 3);
    assert_eq!(drawing.fills.len(), 2);
    assert!(
        close(drawing.fills[0][0], [0.0, -1000.0]),
        "the tip at the extension line"
    );
    assert!(drawing.fills[0][1][0] > 0.0, "pointing out of the line");
}

#[test]
fn a_text_on_the_line_breaks_it_and_below_goes_under() {
    let mut on = wall();
    on.style.text_place = DimensionTextPlace::On;
    let drawing = on.drawing();
    // Two extension lines, the line in two pieces, two ticks.
    assert_eq!(drawing.lines.len(), 6);
    assert!(close(drawing.text.anchor_mm, [1750.0, -1000.0]));
    let left = &drawing.lines[2];
    let right = &drawing.lines[3];
    assert!(close(left[0], [0.0, -1000.0]) && left[1][0] < 1750.0);
    assert!(right[0][0] > 1750.0 && close(right[1], [3500.0, -1000.0]));

    let mut below = wall();
    below.style.text_place = DimensionTextPlace::Below;
    let style = below.style;
    let under = -1000.0 - style.text_gap_mm - style.text_height_mm / 2.0;
    assert!(close(below.drawing().text.anchor_mm, [1750.0, under]));
}

#[test]
fn a_vertical_dimension_reads_from_the_right() {
    let dimension = LinearDimension::new(
        [0.0, 0.0],
        [0.0, 2600.0],
        [-800.0, 0.0],
        90.0,
        DimensionStyle::default(),
    );
    let text = dimension.drawing().text;
    assert_eq!(text.text, "2600");
    assert!((text.rotation_rad - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
    // Above a line read from the right is to its left.
    assert!(text.anchor_mm[0] < -800.0);
}

#[test]
fn six_grips_lie_where_peto_drew_them() {
    let dimension = wall();
    let at = |grip| dimension.grip(grip);
    assert!(close(at(DimensionGrip::First), [0.0, 0.0]));
    assert!(close(at(DimensionGrip::Second), [3500.0, 0.0]));
    assert!(close(at(DimensionGrip::FirstEnd), [0.0, -1000.0]));
    assert!(close(at(DimensionGrip::SecondEnd), [3500.0, -1000.0]));
    assert!(close(at(DimensionGrip::Line), [1750.0, -1000.0]));
    assert!(close(at(DimensionGrip::Text), dimension.text_middle()));
    assert_eq!(DimensionGrip::ALL.len(), 6);
}

#[test]
fn the_line_goes_toward_the_object_only_to_where_extension_lines_start() {
    let dimension = wall();
    let gap = dimension.style.extension_gap_mm;
    let away = dimension.with_grip_at(DimensionGrip::Line, [1900.0, -5000.0]);
    assert!(
        close(away.ends()[0], [0.0, -5000.0]),
        "away without limit, only across"
    );
    let text_before = dimension.text_middle();
    let text_after = away.text_middle();
    assert!((text_after[0] - text_before[0]).abs() < 1e-9);
    assert!(
        (text_after[1] - text_before[1] + 4000.0).abs() < 1e-9,
        "the text goes with it"
    );

    let toward = dimension.with_grip_at(DimensionGrip::Line, [1750.0, -10.0]);
    assert!(
        close(toward.ends()[0], [0.0, -gap]),
        "held where extension lines start"
    );
    let past = dimension.with_grip_at(DimensionGrip::Line, [1750.0, 2000.0]);
    assert!(close(past.ends()[0], [0.0, -gap]), "never past the object");

    // With the points at different heights the nearer one holds it.
    let mut stepped = wall();
    stepped.second_mm = [3500.0, -600.0];
    let held = stepped.with_grip_at(DimensionGrip::Line, [1750.0, 0.0]);
    assert!((held.ends()[0][1] - (-600.0 - gap)).abs() < 1e-9);
}

#[test]
fn ends_slide_along_the_line_and_points_move_freely_and_the_value_follows() {
    let dimension = wall();
    let slid = dimension.with_grip_at(DimensionGrip::FirstEnd, [-500.0, -3000.0]);
    assert!(close(slid.first_mm, [-500.0, 0.0]), "only along the line");
    assert!(close(slid.line_mm, dimension.line_mm));
    assert_eq!(slid.text(), "4000");
    let slid = dimension.with_grip_at(DimensionGrip::SecondEnd, [3000.0, -900.0]);
    assert!(close(slid.second_mm, [3000.0, 0.0]));
    assert_eq!(slid.text(), "3000");

    let moved = dimension.with_grip_at(DimensionGrip::First, [-500.0, -300.0]);
    assert!(close(moved.first_mm, [-500.0, -300.0]));
    assert_eq!(moved.text(), "4000");
    let gap = moved.style.extension_gap_mm;
    let extension = &moved.drawing().lines[0];
    assert!(
        close(extension[0], [-500.0, -300.0 - gap]),
        "a shorter extension line"
    );
    assert!(close(moved.ends()[0], [-500.0, -1000.0]), "the line stays");
}

#[test]
fn the_text_moves_only_along_the_line() {
    let dimension = wall();
    let before = dimension.text_middle();
    let moved = dimension.with_grip_at(DimensionGrip::Text, [2000.0, 9999.0]);
    assert!((moved.text_shift_mm - 250.0).abs() < 1e-9);
    assert!(close(moved.text_middle(), [2000.0, before[1]]));
    // It keeps its place when the dimension grows.
    let grown = moved.with_grip_at(DimensionGrip::SecondEnd, [4500.0, -1000.0]);
    assert!((grown.text_middle()[0] - 2500.0).abs() < 1e-9);
}

#[test]
fn a_rotated_dimension_of_a_drawing_becomes_editable() {
    let detail = ObjectDetail::Dimension {
        dimension_type: 0,
        measurement: Some(3500.0),
        text_override: String::new(),
        points_mm: vec![
            (10, [3500.0, -1000.0]),
            (11, [1950.0, -900.0]),
            (13, [0.0, 0.0]),
            (14, [3500.0, 0.0]),
        ],
    };
    let dimension = LinearDimension::from_detail(&detail, DimensionStyle::default())
        .expect("a rotated dimension");
    assert!(dimension.angle_deg.abs() < 1e-9, "read left to right");
    assert_eq!(dimension.text(), "3500");
    assert!((dimension.text_shift_mm - 200.0).abs() < 1e-9);
    assert_eq!(dimension.style.text_place, DimensionTextPlace::Above);
    let longer = dimension.with_grip_at(DimensionGrip::Second, [4200.0, 0.0]);
    assert_eq!(longer.text(), "4200");

    // An aligned one runs along its points; an angular one is not linear.
    let aligned = ObjectDetail::Dimension {
        dimension_type: 1,
        measurement: None,
        text_override: "<>".into(),
        points_mm: vec![
            (10, [-600.0, 800.0]),
            (13, [0.0, 0.0]),
            (14, [3000.0, 4000.0]),
        ],
    };
    let aligned =
        LinearDimension::from_detail(&aligned, DimensionStyle::default()).expect("aligned");
    assert_eq!(aligned.text(), "5000");
    let angular = ObjectDetail::Dimension {
        dimension_type: 2,
        measurement: Some(90.0),
        text_override: String::new(),
        points_mm: vec![(10, [0.0, 0.0]), (13, [1.0, 0.0]), (14, [0.0, 1.0])],
    };
    assert!(LinearDimension::from_detail(&angular, DimensionStyle::default()).is_none());
}

/// A wall line and a 3500 mm dimension of it as AutoCAD writes one: its block `*D1` draws
/// two extension lines, the dimension line and the text 125 mm high (2.5 mm at 1 : 50).
const DIMENSIONED: &str = "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1009\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
0\nSECTION\n2\nBLOCKS\n\
0\nBLOCK\n8\n0\n2\n*D1\n70\n1\n10\n0\n20\n0\n3\n*D1\n\
0\nLINE\n8\ndims\n10\n0\n20\n-50\n11\n0\n21\n-1100\n\
0\nLINE\n8\ndims\n10\n3500\n20\n-50\n11\n3500\n21\n-1100\n\
0\nLINE\n8\ndims\n10\n0\n20\n-1000\n11\n3500\n21\n-1000\n\
0\nTEXT\n8\ndims\n10\n1700\n20\n-950\n40\n125\n1\n3500\n\
0\nENDBLK\n8\n0\n0\nENDSEC\n\
0\nSECTION\n2\nENTITIES\n\
0\nLINE\n5\n10\n8\nwalls\n10\n0\n20\n0\n11\n3500\n21\n0\n\
0\nDIMENSION\n5\n40\n8\ndims\n2\n*D1\n10\n3500\n20\n-1000\n11\n1750\n21\n-900\n70\n32\n\
13\n0\n23\n0\n14\n3500\n24\n0\n42\n3500\n\
0\nENDSEC\n0\nEOF\n";

/// The drawing's lines, the names of their layers and the dimension's id.
fn read_dimensioned() -> (UnderlayLines, Vec<String>, u32) {
    let read = read_dxf_underlay(DIMENSIONED.as_bytes(), DxfImportOptions::new(None)).unwrap();
    let index = (read.lines.objects().objects.iter())
        .position(|object| object.parent.is_none() && object.handle == 0x40)
        .unwrap();
    (read.lines, read.layers, u32::try_from(index).unwrap())
}

fn document_of(lines: &UnderlayLines, layers: &[String]) -> (DocumentStore, UnderlayId) {
    let mut document = DocumentStore::new();
    let (batch, id) = plan_underlay(
        &document.current(),
        "plan",
        layers,
        &[],
        sha256_bytes(&lines.encode()),
        [0.0, 0.0],
        None,
    )
    .unwrap();
    document.apply_batch(&batch).unwrap();
    (document, id)
}

/// The texts object `id` draws itself, and how many lines and fills.
fn drawn_by(lines: &UnderlayLines, id: u32) -> (Vec<String>, usize, usize) {
    let object = &lines.objects().objects[usize::try_from(id).unwrap()];
    let mut texts = Vec::new();
    let (mut points, mut fills) = (0, 0);
    for part in &object.parts {
        let layer = &lines.layers()[usize::try_from(part.layer).unwrap()];
        let range =
            usize::try_from(part.texts.start).unwrap()..usize::try_from(part.texts.end).unwrap();
        texts.extend(layer.texts()[range].iter().map(|text| text.text.clone()));
        points += usize::try_from(part.points.end - part.points.start).unwrap();
        fills += usize::try_from(part.fills.end - part.fills.start).unwrap();
    }
    (texts, points, fills)
}

/// Every text drawn by object `id` and all it placed.
fn texts_under(lines: &UnderlayLines, id: u32) -> Vec<String> {
    let objects = &lines.objects().objects;
    let mut texts = drawn_by(lines, id).0;
    for (child, object) in objects.iter().enumerate() {
        if object.parent == Some(id) {
            texts.extend(drawn_by(lines, u32::try_from(child).unwrap()).0);
        }
    }
    texts
}

#[test]
fn a_dimension_of_a_drawing_is_read_in_its_style_and_edited_by_a_grip_one_undo_step() {
    let (read, layers, dimension_id) = read_dimensioned();
    let (mut document, id) = document_of(&read, &layers);
    let drawn = |document: &DocumentStore| {
        let underlay = document.current().underlay(id).unwrap().clone();
        (
            read.clone().edited(&underlay.edits, &underlay.layers),
            underlay.edits,
        )
    };
    let (lines, edits) = drawn(&document);
    let dimension = lines
        .linear_dimension(&edits, dimension_id)
        .expect("a dimension");
    assert_eq!(dimension.text(), "3500");
    assert!(
        (dimension.style.text_height_mm - 125.0).abs() < 1e-9,
        "its text's height"
    );
    assert_eq!(
        dimension.style.mark,
        DimensionMark::Tick,
        "its block fills nothing"
    );
    assert_eq!(texts_under(&lines, dimension_id), vec!["3500".to_owned()]);
    let wall = u32::try_from(
        (lines.objects().objects.iter())
            .position(|object| object.handle == 0x10)
            .unwrap(),
    )
    .unwrap();
    assert!(
        lines.linear_dimension(&edits, wall).is_none(),
        "a line is no dimension"
    );

    let longer = dimension.with_grip_at(DimensionGrip::Second, [4200.0, 0.0]);
    let batch = plan_underlay_dimension_edit(
        &document.current(),
        id,
        &lines,
        dimension_id,
        longer.clone(),
    )
    .unwrap();
    document.apply_batch(&batch).unwrap();
    let (lines, edits) = drawn(&document);
    assert_eq!(
        edits.redimensioned_objects.get(&dimension_id),
        Some(&longer)
    );
    // Drawn anew into the same object: its block's lines and text are gone.
    assert_eq!(texts_under(&lines, dimension_id), vec!["4200".to_owned()]);
    let (_, points, fills) = drawn_by(&lines, dimension_id);
    assert_eq!(points, 10, "two extension lines, the line and two ticks");
    assert_eq!(fills, 0);
    let ObjectDetail::Dimension {
        measurement,
        points_mm,
        ..
    } = &lines.objects().objects[usize::try_from(dimension_id).unwrap()].detail
    else {
        panic!("still a dimension");
    };
    assert_eq!(*measurement, Some(4200.0));
    assert!(points_mm.contains(&(14, [4200.0, 0.0])));
    assert_eq!(
        lines.linear_dimension(&edits, dimension_id),
        Some(longer.clone())
    );

    // A grip moved again edits the same entry.
    let text_moved = longer.with_grip_at(DimensionGrip::Text, [3000.0, 0.0]);
    let batch = plan_underlay_dimension_edit(
        &document.current(),
        id,
        &lines,
        dimension_id,
        text_moved.clone(),
    )
    .unwrap();
    document.apply_batch(&batch).unwrap();
    assert_eq!(drawn(&document).1.redimensioned_objects.len(), 1);
    document.undo().unwrap();
    document.undo().unwrap();
    let (lines, edits) = drawn(&document);
    assert!(edits.redimensioned_objects.is_empty());
    assert_eq!(texts_under(&lines, dimension_id), vec!["3500".to_owned()]);

    // A line has no dimension grips; a dimension with no length is refused.
    let refused = plan_underlay_dimension_edit(&document.current(), id, &lines, wall, longer);
    assert_eq!(
        refused.unwrap_err(),
        UnderlayObjectError::NotADimension(wall)
    );
    let mut flat = dimension;
    flat.second_mm = flat.first_mm;
    let refused = plan_underlay_dimension_edit(&document.current(), id, &lines, dimension_id, flat);
    assert_eq!(refused.unwrap_err(), UnderlayObjectError::InvalidDimension);
}

#[test]
fn a_dimension_drawn_in_kecup_is_an_object_kept_in_the_document_as_format_130() {
    let (read, layers, _) = read_dimensioned();
    let (mut document, id) = document_of(&read, &layers);
    let arrows = DimensionStyle {
        mark: DimensionMark::Arrow,
        ..DimensionStyle::default()
    };
    let new = LinearDimension::new([0.0, 0.0], [0.0, 2600.0], [800.0, 0.0], 90.0, arrows);
    let refused = plan_underlay_dimension(&document.current(), id, "nowhere", new.clone());
    assert_eq!(
        refused.unwrap_err(),
        UnderlayObjectError::UnknownLayer("nowhere".into())
    );
    let batch = plan_underlay_dimension(&document.current(), id, "dims", new.clone()).unwrap();
    document.apply_batch(&batch).unwrap();
    let underlay = document.current().underlay(id).unwrap().clone();
    assert_eq!(
        underlay.edits.added,
        vec![AddedObject::Dimension {
            layer: "dims".into(),
            dimension: new.clone(),
        }]
    );
    let lines = read.clone().edited(&underlay.edits, &underlay.layers);
    let added = u32::try_from(lines.objects().objects.len() - 1).unwrap();
    let object = &lines.objects().objects[usize::try_from(added).unwrap()];
    assert_eq!(object.kind.name(), "DIMENSION");
    assert_eq!(object.added_by, Some(0));
    let (texts, _, fills) = drawn_by(&lines, added);
    assert_eq!(texts, vec!["2600".to_owned()]);
    assert_eq!(fills, 2, "two arrows");

    // Edited by its grip, the edit added it changes.
    let moved = new.with_grip_at(DimensionGrip::Line, [1500.0, 1300.0]);
    let batch = plan_underlay_dimension_edit(&document.current(), id, &lines, added, moved.clone())
        .unwrap();
    document.apply_batch(&batch).unwrap();
    let edits = document.current().underlay(id).unwrap().edits.clone();
    assert_eq!(
        edits.added,
        vec![AddedObject::Dimension {
            layer: "dims".into(),
            dimension: moved,
        }]
    );

    let saved = persistence::save(&document.current());
    assert_eq!(u16::from_le_bytes([saved[10], saved[11]]), 130);
    let mut container = persistence::ContainerData::default();
    container.insert_blob(read.encode()).unwrap();
    let file = persistence::save_container(&document.current(), &container).unwrap();
    let opened = persistence::load(&file).unwrap();
    assert_eq!(opened.snapshot().underlay(id).unwrap().edits, edits);
}
