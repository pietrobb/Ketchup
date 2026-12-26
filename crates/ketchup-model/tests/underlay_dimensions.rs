//! Linear dimensions of a drawing as live objects (Peťo 2026-12-08, bod 9): value, what
//! they draw, the six grips and the limit of the dimension line.

use std::collections::BTreeMap;

use ketchup_model::document::{DocumentStore, Snapshot};
use ketchup_model::graph::sha256_bytes;
use ketchup_model::import::{DxfImportOptions, read_dxf_underlay, write_edited_dxf};
use ketchup_model::persistence::{self, LoadNotice};
use ketchup_model::testing::save_container_with_document_entry;
use ketchup_model::underlay::dimension::{
    DimensionGrip, DimensionMark, DimensionStyle, DimensionTextPlace, LinearDimension,
    plan_underlay_dimension, plan_underlay_dimension_edit,
};
use ketchup_model::underlay::drawn::AddedObject;
use ketchup_model::underlay::edits::{UnderlayEdits, UnderlayObjectError};
use ketchup_model::underlay::elevation_mark::{
    ElevationGrip, ElevationMark, plan_underlay_elevation_mark,
};
use ketchup_model::underlay::objects::ObjectDetail;
use ketchup_model::underlay::placement::plan_underlay_fit;
use ketchup_model::underlay::read_dimension::ReadDimension as Redrawn;
use ketchup_model::underlay::retext::TextFont;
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

/// A chain continued from the wall (T4.4): the next dimension starts at its second point
/// and lies on its line; a point off the line is measured only along it.
#[test]
fn a_continued_dimension_starts_at_the_last_point_on_the_same_line() {
    let wall = wall();
    let next = wall.continued([4700.0, 350.0]);
    assert!(next.is_valid());
    assert_eq!(next.first_mm, [3500.0, 0.0]);
    assert!((next.measurement() - 1200.0).abs() < 1e-9, "4700 - 3500");
    assert_eq!(next.text(), "1200");
    let [start, end] = next.ends();
    assert!(
        close(start, wall.ends()[1]),
        "it goes on where the wall's ends"
    );
    assert!(close(end, [4700.0, -1000.0]));
    assert_eq!((next.angle_deg, next.style), (wall.angle_deg, wall.style));
    // A third, back over the second: 4700 - 4250.
    let back = next.continued([4250.0, 0.0]);
    assert!((back.measurement() - 450.0).abs() < 1e-9);
    assert!(close(back.ends()[0], end));
    // On the spot where the last one ended it measures nothing.
    assert!(!next.continued([4700.0, 900.0]).is_valid());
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
    read_dimension_of(DIMENSIONED)
}

/// The lines of drawing `source`, the names of their layers and the id of its dimension 40.
fn read_dimension_of(source: &str) -> (UnderlayLines, Vec<String>, u32) {
    let read = read_dxf_underlay(source.as_bytes(), DxfImportOptions::new(None)).unwrap();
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
        Some(&Redrawn::Linear(longer.clone()))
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

/// The dimension of [`DIMENSIONED`] in a DXF 2000 whose block draws its lines red at
/// 0.50 mm and its text green.
const DIMENSIONED_HEAVY: &str = "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
0\nSECTION\n2\nBLOCKS\n\
0\nBLOCK\n8\n0\n2\n*D1\n70\n1\n10\n0\n20\n0\n3\n*D1\n\
0\nLINE\n8\ndims\n62\n1\n370\n50\n10\n0\n20\n-50\n11\n0\n21\n-1100\n\
0\nLINE\n8\ndims\n62\n1\n370\n50\n10\n3500\n20\n-50\n11\n3500\n21\n-1100\n\
0\nLINE\n8\ndims\n62\n1\n370\n50\n10\n0\n20\n-1000\n11\n3500\n21\n-1000\n\
0\nTEXT\n8\ndims\n62\n3\n10\n1700\n20\n-950\n40\n125\n1\n3500\n\
0\nENDBLK\n8\n0\n0\nENDSEC\n\
0\nSECTION\n2\nENTITIES\n\
0\nLINE\n5\n10\n8\nwalls\n10\n0\n20\n0\n11\n3500\n21\n0\n\
0\nDIMENSION\n5\n40\n8\ndims\n2\n*D1\n10\n3500\n20\n-1000\n11\n1750\n21\n-900\n70\n32\n\
13\n0\n23\n0\n14\n3500\n24\n0\n42\n3500\n\
0\nENDSEC\n0\nEOF\n";

type Color = Option<[u8; 3]>;

/// The color and weight of each line and the color of each text that object `id` and
/// all it placed draw.
fn looks_under(lines: &UnderlayLines, id: u32) -> (Vec<(Color, u16)>, Vec<Color>) {
    let objects = &lines.objects().objects;
    let (mut drawn_lines, mut drawn_texts) = (Vec::new(), Vec::new());
    for (own, object) in objects.iter().enumerate() {
        let own = u32::try_from(own).unwrap();
        if own != id && object.parent != Some(id) {
            continue;
        }
        for part in &object.parts {
            let layer = &lines.layers()[usize::try_from(part.layer).unwrap()];
            let [start, end] =
                [part.points.start, part.points.end].map(|at| usize::try_from(at).unwrap());
            let mut polyline_start = 0;
            for (&polyline_end, &style) in layer.polyline_ends().iter().zip(layer.polyline_styles())
            {
                if polyline_start >= start && polyline_end <= end {
                    let style = lines.style(style);
                    drawn_lines.push((style.color, style.weight_hmm));
                }
                polyline_start = polyline_end;
            }
            let texts = usize::try_from(part.texts.start).unwrap()
                ..usize::try_from(part.texts.end).unwrap();
            for text in &layer.texts()[texts] {
                drawn_texts.push(lines.style(text.style).color);
            }
        }
    }
    (drawn_lines, drawn_texts)
}

/// A dimension of a drawing moved by a grip is drawn anew in the color and lineweight its
/// block drew it in, not thin in the underlay's own color (Peťo #16414 k44410, bod 9:
/// "po úprave kóty sa stenšila jej čiara", príloha 26341).
#[test]
fn a_dimension_moved_by_a_grip_keeps_its_color_and_lineweight() {
    let (read, layers, dimension_id) = read_dimension_of(DIMENSIONED_HEAVY);
    let (mut document, id) = document_of(&read, &layers);
    let drawn = |document: &DocumentStore| {
        let underlay = document.current().underlay(id).unwrap().clone();
        (
            read.clone().edited(&underlay.edits, &underlay.layers),
            underlay.edits,
        )
    };
    let red_heavy = (Some([255, 0, 0]), 50);
    let green = Some([0, 255, 0]);
    let (lines, edits) = drawn(&document);
    let (as_read, texts) = looks_under(&lines, dimension_id);
    assert_eq!(as_read, vec![red_heavy; 3], "as its block draws it");
    assert_eq!(texts, vec![green]);

    let dimension = lines.linear_dimension(&edits, dimension_id).unwrap();
    let longer = dimension.with_grip_at(DimensionGrip::Second, [4200.0, 0.0]);
    let batch = plan_underlay_dimension_edit(&document.current(), id, &lines, dimension_id, longer)
        .unwrap();
    document.apply_batch(&batch).unwrap();
    let (lines, _) = drawn(&document);
    let (moved, texts) = looks_under(&lines, dimension_id);
    assert_eq!(
        moved.len(),
        5,
        "two extension lines, the line and two ticks"
    );
    assert!(moved.iter().all(|look| *look == red_heavy), "{moved:?}");
    assert_eq!(texts, vec![green]);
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

/// The same wall and dimension as AutoCAD 2000 writes them: subclass markers, owners, a
/// handle seed, the block records and the dimension style `Standard`.
const DIMENSIONED_2000: &str = concat!(
    "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n4\n",
    "9\n$HANDSEED\n5\n200\n0\nENDSEC\n",
    "0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n5\n2\n70\n2\n",
    "0\nLAYER\n5\n11\n100\nAcDbSymbolTableRecord\n100\nAcDbLayerTableRecord\n2\nwalls\n70\n0\n62\n1\n6\nCONTINUOUS\n",
    "0\nLAYER\n5\n12\n100\nAcDbSymbolTableRecord\n100\nAcDbLayerTableRecord\n2\ndims\n70\n0\n62\n3\n6\nCONTINUOUS\n",
    "0\nENDTAB\n",
    "0\nTABLE\n2\nDIMSTYLE\n5\nA\n70\n1\n",
    "0\nDIMSTYLE\n105\n27\n100\nAcDbSymbolTableRecord\n100\nAcDbDimStyleTableRecord\n2\nStandard\n70\n0\n",
    "0\nENDTAB\n",
    "0\nTABLE\n2\nBLOCK_RECORD\n5\n1\n70\n2\n",
    "0\nBLOCK_RECORD\n5\n1F\n330\n1\n100\nAcDbSymbolTableRecord\n100\nAcDbBlockTableRecord\n2\n*Model_Space\n",
    "0\nBLOCK_RECORD\n5\n31\n330\n1\n100\nAcDbSymbolTableRecord\n100\nAcDbBlockTableRecord\n2\n*D1\n",
    "0\nENDTAB\n0\nENDSEC\n",
    "0\nSECTION\n2\nBLOCKS\n",
    "0\nBLOCK\n5\n30\n330\n31\n100\nAcDbEntity\n8\n0\n100\nAcDbBlockBegin\n2\n*D1\n70\n1\n",
    "10\n0\n20\n0\n30\n0\n3\n*D1\n",
    "0\nLINE\n5\n32\n330\n31\n100\nAcDbEntity\n8\n0\n100\nAcDbLine\n",
    "10\n0\n20\n-50\n30\n0\n11\n0\n21\n-1100\n31\n0\n",
    "0\nLINE\n5\n33\n330\n31\n100\nAcDbEntity\n8\n0\n100\nAcDbLine\n",
    "10\n3500\n20\n-50\n30\n0\n11\n3500\n21\n-1100\n31\n0\n",
    "0\nLINE\n5\n34\n330\n31\n100\nAcDbEntity\n8\n0\n100\nAcDbLine\n",
    "10\n0\n20\n-1000\n30\n0\n11\n3500\n21\n-1000\n31\n0\n",
    "0\nTEXT\n5\n35\n330\n31\n100\nAcDbEntity\n8\n0\n100\nAcDbText\n",
    "10\n1700\n20\n-950\n30\n0\n40\n125\n1\n3500\n100\nAcDbText\n",
    "0\nENDBLK\n5\n36\n330\n31\n100\nAcDbEntity\n8\n0\n100\nAcDbBlockEnd\n",
    "0\nENDSEC\n",
    "0\nSECTION\n2\nENTITIES\n",
    "0\nLINE\n5\n10\n330\n1F\n100\nAcDbEntity\n8\nwalls\n100\nAcDbLine\n",
    "10\n0\n20\n0\n30\n0\n11\n3500\n21\n0\n31\n0\n",
    "0\nDIMENSION\n5\n40\n330\n1F\n100\nAcDbEntity\n8\ndims\n100\nAcDbDimension\n2\n*D1\n",
    "10\n3500\n20\n-1000\n30\n0\n11\n1750\n21\n-900\n31\n0\n70\n32\n3\nStandard\n42\n3500\n",
    "100\nAcDbAlignedDimension\n13\n0\n23\n0\n33\n0\n14\n3500\n24\n0\n34\n0\n",
    "50\n0\n100\nAcDbRotatedDimension\n",
    "1001\nACAD\n1000\nDSTYLE\n1002\n{\n1070\n140\n1040\n125\n1002\n}\n",
    "0\nENDSEC\n0\nEOF\n",
);

/// A dimension read: its handle, measurement and points.
type ReadDimension = (u64, Option<f64>, Vec<(u8, [f64; 2])>);

/// The top-level dimensions of `lines`.
fn dimensions_of(lines: &UnderlayLines) -> Vec<ReadDimension> {
    (lines.objects().objects.iter())
        .filter(|object| object.parent.is_none())
        .filter_map(|object| match &object.detail {
            ObjectDetail::Dimension {
                measurement,
                points_mm,
                ..
            } => Some((object.handle, *measurement, points_mm.clone())),
            _ => None,
        })
        .collect()
}

fn point_of(points: &[(u8, [f64; 2])], code: u8) -> [f64; 2] {
    points
        .iter()
        .find(|(own, _)| *own == code)
        .unwrap_or_else(|| panic!("no point {code}"))
        .1
}

/// `source` with its dimension 40 made 4200 long by its grip and a vertical one of 2600
/// with arrows drawn on layer `dims`, written back and read again: the lines read, and the
/// text written.
fn written_with_dimensions(source: &str) -> (UnderlayLines, String, LinearDimension) {
    let (read, layers, dimension_id) = read_dimension_of(source);
    let (mut document, id) = document_of(&read, &layers);
    let underlay = document.current().underlay(id).unwrap().clone();
    let lines = read.clone().edited(&underlay.edits, &underlay.layers);
    let longer = lines
        .linear_dimension(&underlay.edits, dimension_id)
        .unwrap()
        .with_grip_at(DimensionGrip::Second, [4200.0, 0.0]);
    let batch = plan_underlay_dimension_edit(&document.current(), id, &lines, dimension_id, longer)
        .unwrap();
    document.apply_batch(&batch).unwrap();
    let arrows = DimensionStyle {
        mark: DimensionMark::Arrow,
        ..DimensionStyle::default()
    };
    let new = LinearDimension::new([0.0, 0.0], [0.0, 2600.0], [800.0, 0.0], 90.0, arrows);
    let batch = plan_underlay_dimension(&document.current(), id, "dims", new.clone()).unwrap();
    document.apply_batch(&batch).unwrap();
    let edits = document.current().underlay(id).unwrap().edits.clone();
    let written = write_edited_dxf(
        source.as_bytes(),
        DxfImportOptions::new(None),
        &read,
        &edits,
    )
    .unwrap()
    .dxf;
    let again = read_dxf_underlay(&written, DxfImportOptions::new(None)).unwrap();
    (again.lines, trimmed(&written), new)
}

/// The text written, each line without the spaces its group codes are padded with.
fn trimmed(written: &[u8]) -> String {
    String::from_utf8(written.to_vec())
        .unwrap()
        .lines()
        .map(|line| format!("{}\n", line.trim()))
        .collect()
}

/// What each dimension or leader of the DXF `text` has otherwise than its dimension style:
/// the values by the codes of the variables.
fn overrides_of(text: &str) -> Vec<BTreeMap<String, String>> {
    let (mut found, mut lines) = (Vec::new(), text.lines());
    while let Some(line) = lines.next() {
        if line != "DSTYLE" {
            continue;
        }
        assert_eq!((lines.next(), lines.next()), (Some("1002"), Some("{")));
        let mut variables = BTreeMap::new();
        while lines.next() == Some("1070") {
            let variable = lines.next().unwrap().to_owned();
            let _kind = lines.next();
            variables.insert(variable, lines.next().unwrap().to_owned());
        }
        assert_eq!(lines.next(), Some("}"));
        found.push(variables);
    }
    found
}

/// Extension lines of one length are of DXF 2007, and the height of the text is that of the
/// dimension only in a text style that fixes none.
#[test]
fn a_dimension_is_written_in_a_text_style_without_a_height_of_its_own() {
    let style = |handle: u8, name: &str, height: &str| {
        format!(
            "0\nSTYLE\n5\n{handle}\n100\nAcDbSymbolTableRecord\n100\nAcDbTextStyleTableRecord\n\
             2\n{name}\n70\n0\n40\n{height}\n41\n1\n50\n0\n71\n0\n42\n2.5\n3\ntxt\n4\n\n"
        )
    };
    for (standard, handle) in [("0.0", None), ("5.0", Some("73"))] {
        let styles = [
            style(71, "Standard", standard),
            style(72, "TITLES", "7"),
            style(73, "NOTES", "0"),
        ];
        let table = format!(
            "0\nTABLE\n2\nSTYLE\n5\n70\n70\n3\n{}0\nENDTAB\n0\nTABLE\n2\nDIMSTYLE\n",
            styles.concat()
        );
        let source = (DIMENSIONED_2000.replace("AC1015", "AC1021")).replacen(
            "0\nTABLE\n2\nDIMSTYLE\n",
            &table,
            1,
        );
        let (_, text, _) = written_with_dimensions(&source);
        for written in overrides_of(&text) {
            assert_eq!(written["290"], "0");
            assert_eq!(written.get("340").map(String::as_str), handle, "{text}");
        }
    }
}

/// A dimension of a drawing in metres placed fifty times larger shows the length of the
/// model; written, its measured length times its factor is the number it shows, so another
/// program shows the same (R1223og-AN-6), and read again it shows it too.
#[test]
fn a_dimension_of_a_drawing_placed_with_a_scale_is_written_with_its_factor() {
    // An APPID table without ACAD takes it once, one that has it is left alone.
    let table = |application: &str| {
        DIMENSIONED_2000
            .replace("$INSUNITS\n70\n4\n", "$INSUNITS\n70\n6\n")
            .replacen(
                "0\nTABLE\n2\nDIMSTYLE\n",
                &format!(
                    "0\nTABLE\n2\nAPPID\n5\n9\n70\n1\n0\nAPPID\n5\n8\n330\n9\n\
                 100\nAcDbSymbolTableRecord\n100\nAcDbRegAppTableRecord\n2\n{application}\n70\n0\n\
                 0\nENDTAB\n0\nTABLE\n2\nDIMSTYLE\n"
                ),
                1,
            )
    };
    for (source, applications) in [(table("MYAPP"), 2), (table("ACAD"), 1)] {
        let (read, layers, _) = read_dimension_of(&source);
        let (mut document, id) = document_of(&read, &layers);
        let mut style = DimensionStyle::default();
        style.value = style.value.scaled(50.0);
        let new = LinearDimension::new([0.0, 0.0], [20.0, 0.0], [0.0, -10.0], 0.0, style);
        assert_eq!(new.text(), "1000");
        let batch = plan_underlay_dimension(&document.current(), id, "dims", new).unwrap();
        document.apply_batch(&batch).unwrap();
        let edits = document.current().underlay(id).unwrap().edits.clone();
        let options = || DxfImportOptions::new(None);
        let written = write_edited_dxf(source.as_bytes(), options(), &read, &edits)
            .unwrap()
            .dxf;
        let text = trimmed(&written);
        assert_eq!(
            text.matches("0\nAPPID\n5\n").count(),
            applications,
            "{text}"
        );
        assert_eq!(text.matches("AcDbRegAppTableRecord\n2\nACAD\n").count(), 1);
        // Of the two written the last is the new one: 0,02 m long, shown in millimetres.
        let factor = overrides_of(&text).pop().unwrap()["144"]
            .parse::<f64>()
            .unwrap();
        let again = read_dxf_underlay(&written, options()).unwrap().lines;
        let last = (again.objects().objects.iter())
            .rposition(|object| object.parent.is_none() && object.kind.name() == "DIMENSION")
            .unwrap();
        let ObjectDetail::Dimension { measurement, .. } = &again.objects().objects[last].detail
        else {
            panic!("a dimension");
        };
        let metres = measurement.unwrap() / 1000.0;
        assert!(
            (metres * factor - 1000.0).abs() < 1e-6,
            "{metres} x {factor}"
        );
        assert_eq!(texts_under(&again, u32::try_from(last).unwrap()), ["1000"]);
    }
}

/// A dimension drawn in a drawing placed to the scale it was plotted at is one of its live
/// dimensions again once written and read, with its number, grips and scale; so are the
/// levels beside it.
#[test]
fn what_is_drawn_to_the_scale_of_a_sheet_is_live_once_written_and_read() {
    for (scale, unit) in [
        (20.0, 1.0),
        (25.0, 0.001),
        (50.0, 1.0),
        (50.0, 0.001),
        (100.0, 1.0),
        (100.0, 0.1),
        (500.0, 1.0),
        (1000.0, 1.0),
        // Placed by two points picked a little off, or plotted to a scale of its own.
        (49.87, 1.0),
        (49.87, 0.001),
        (75.0, 1.0),
    ] {
        let (read, layers, _) = read_dimension_of(DIMENSIONED_2000);
        let (mut document, id) = document_of(&read, &layers);
        let mut style = DimensionStyle::for_scale(1.0);
        style.value = style.value.scaled(scale * unit);
        style.decimals = if unit == 1.0 { 0 } else { 3 };
        let length = 1230.0 / scale;
        let new = LinearDimension::new([0.0, 0.0], [length, 0.0], [0.0, -10.0], 0.0, style);
        let shown = new.text();
        let batch = plan_underlay_dimension(&document.current(), id, "dims", new).unwrap();
        document.apply_batch(&batch).unwrap();
        style.value = style.value.scaled(1.0 / unit);
        for level in [1500.0, 3150.0] {
            let mark = ElevationMark::beside([0.0, level / scale], [0.0; 2], 0.0, style);
            let batch = plan_underlay_elevation_mark(&document.current(), id, "dims", mark);
            document.apply_batch(&batch.unwrap()).unwrap();
        }
        let edits = document.current().underlay(id).unwrap().edits.clone();
        let options = || DxfImportOptions::new(None);
        let written = write_edited_dxf(DIMENSIONED_2000.as_bytes(), options(), &read, &edits)
            .unwrap()
            .dxf;
        let again = read_dxf_underlay(&written, options()).unwrap().lines;
        let again = UnderlayLines::decode(&again.encode(), again.layers().len()).unwrap();
        let [.., line, _, high] = (0_u32..)
            .zip(&again.objects().objects)
            .filter(|(_, object)| object.parent.is_none() && object.kind.name() == "DIMENSION")
            .map(|(id, _)| id)
            .collect::<Vec<_>>()[..]
        else {
            panic!("three dimensions");
        };
        let none = UnderlayEdits::default();
        let live = again.linear_dimension(&none, line);
        let live = live.unwrap_or_else(|| panic!("{shown} at {scale}"));
        assert_eq!(live.text(), shown);
        let longer = live.with_grip_at(DimensionGrip::Second, [2.0 * length, 0.0]);
        assert_eq!(longer.measurement(), 2.0 * live.measurement());
        assert!((longer.style.value.factor / (scale * unit) - 1.0).abs() < 1e-9);
        // Placed as large as its lines, a level goes on in the scale of its text.
        let high = again.elevation_mark(&none, high, 1.0).unwrap();
        assert_eq!(high.text(), "+3,150");
        let raised = high.with_grip_at(ElevationGrip::Point, [0.0, 3650.0 / scale]);
        assert_eq!(raised.text(), "+3,650", "{scale}");
    }
}

/// Kečup 0.6.7 showed the length of the lines in a drawing placed with a scale: its
/// document opens with the length of the model, says so, and one saved since is as saved.
#[test]
fn numbers_an_older_version_drew_to_scale_are_those_of_the_model_once_opened() {
    let (read, layers, _) = read_dimension_of(DIMENSIONED_2000);
    let (mut document, id) = document_of(&read, &layers);
    let dimension = |length: f64, style: DimensionStyle| {
        LinearDimension::new([0.0, 0.0], [length, 0.0], [0.0, -10.0], 0.0, style)
    };
    let place = |document: &mut DocumentStore, scale: f64| {
        let to = [[0.0, 0.0], [100.0 * scale, 0.0]];
        let (batch, _) = plan_underlay_fit(
            &document.current(),
            id,
            [[0.0, 0.0], [100.0, 0.0]],
            to,
            true,
        )
        .unwrap();
        document.apply_batch(&batch).unwrap();
    };
    place(&mut document, 50.0);
    // As it was drawn then, with a number of its own beside it and a level.
    let style = DimensionStyle::for_scale(1.0);
    let mut named = dimension(30.0, style);
    named.text_override = "wall".into();
    for new in [dimension(20.0, style), named] {
        let batch = plan_underlay_dimension(&document.current(), id, "dims", new).unwrap();
        document.apply_batch(&batch).unwrap();
    }
    let mark = ElevationMark::beside([0.0, 60.0], [0.0; 2], 0.0, style);
    let batch = plan_underlay_elevation_mark(&document.current(), id, "dims", mark).unwrap();
    document.apply_batch(&batch).unwrap();

    let mut container = persistence::ContainerData::default();
    container.insert_blob(read.encode()).unwrap();
    let opened = |format: Option<u16>| {
        let mut saved = persistence::save(&document.current());
        if let Some(format) = format {
            saved[10..12].copy_from_slice(&format.to_le_bytes());
        }
        let bytes = save_container_with_document_entry(saved, &container);
        persistence::load(&bytes).unwrap()
    };
    let shown = |snapshot: &Snapshot| {
        (snapshot.underlay(id).unwrap().edits.added.iter())
            .map(|added| match added {
                AddedObject::Dimension { dimension, .. } => dimension.text(),
                AddedObject::Elevation { mark, .. } => mark.text(),
                _ => panic!("{added:?}"),
            })
            .collect::<Vec<_>>()
    };
    let old = opened(Some(130));
    assert_eq!(shown(&old.snapshot()), ["1000", "wall", "+3,000"]);
    assert!(
        matches!(
            &old.audit().notices[..],
            [LoadNotice::UnderlayNumbersOfModel { count: 2, .. }]
        ),
        "{:?}",
        old.audit().notices
    );
    // What was recorded of the file as its writer had it still holds.
    assert_eq!(
        old.audit().source_canonical_digest,
        document.current().canonical_digest()
    );
    let new = opened(None);
    assert_eq!(shown(&new.snapshot()), shown(&document.current()));
    assert!(new.audit().notices.is_empty());
}

/// Checks the dimension 40 made 4200 long and the new one of 2600 as read again.
fn assert_dimensions_read_again(lines: &UnderlayLines, new: &LinearDimension) {
    let dimensions = dimensions_of(lines);
    assert_eq!(dimensions.len(), 2, "{dimensions:?}");
    let (_, measurement, points) = dimensions.iter().find(|(h, ..)| *h == 0x40).unwrap();
    assert_eq!(*measurement, Some(4200.0));
    assert!(close(point_of(points, 13), [0.0, 0.0]));
    assert!(close(point_of(points, 14), [4200.0, 0.0]));
    assert!(close(point_of(points, 10), [4200.0, -1000.0]));
    let (_, measurement, points) = dimensions.iter().find(|(h, ..)| *h != 0x40).unwrap();
    assert_eq!(*measurement, Some(2600.0));
    assert!(close(point_of(points, 13), [0.0, 0.0]));
    assert!(close(point_of(points, 14), [0.0, 2600.0]));
    assert!(close(point_of(points, 10), [800.0, 2600.0]));
    assert!(close(point_of(points, 11), new.text_middle()));
    let id_of = |handle: u64| {
        let found = (lines.objects().objects.iter())
            .position(|object| object.parent.is_none() && object.handle == handle)
            .unwrap();
        u32::try_from(found).unwrap()
    };
    let old = id_of(0x40);
    assert_eq!(texts_under(lines, old), vec!["4200".to_owned()]);
    let edits = UnderlayEdits::default();
    let again = lines.linear_dimension(&edits, old).unwrap();
    assert_eq!(again.text(), "4200");
    assert!((again.style.text_height_mm - 125.0).abs() < 1e-9);
}

/// A dimension of a drawing given a text instead of its value, ISO 3098 and its text below
/// its line on the Dimension card is saved so, written so and read again so; once a grip
/// changes what it measures, it shows its true length again (Peťo #16414 bod 9).
#[test]
fn a_dimension_given_a_text_and_a_font_is_written_so_and_a_grip_brings_back_its_length() {
    let (read, layers, dimension_id) = read_dimension_of(DIMENSIONED_2000);
    let (mut document, id) = document_of(&read, &layers);
    let underlay = document.current().underlay(id).unwrap().clone();
    let lines = read.clone().edited(&underlay.edits, &underlay.layers);
    let mut given = (lines.linear_dimension(&underlay.edits, dimension_id)).unwrap();
    given.text_override = "cca 3,5 m".into();
    given.style.font = TextFont::Technical;
    given.style.text_place = DimensionTextPlace::Below;
    let batch =
        plan_underlay_dimension_edit(&document.current(), id, &lines, dimension_id, given.clone())
            .unwrap();
    document.apply_batch(&batch).unwrap();
    let edits = document.current().underlay(id).unwrap().edits.clone();
    let lines = read.clone().edited(&edits, &underlay.layers);
    assert_eq!(
        texts_under(&lines, dimension_id),
        vec!["cca 3,5 m".to_owned()]
    );
    let saved = persistence::save(&document.current());
    assert_eq!(u16::from_le_bytes([saved[10], saved[11]]), 133, "its font");

    let options = || DxfImportOptions::new(None);
    let written = write_edited_dxf(DIMENSIONED_2000.as_bytes(), options(), &read, &edits)
        .unwrap()
        .dxf;
    let text = trimmed(&written);
    assert!(text.contains("1\ncca 3,5 m\n"), "{text}");
    assert!(text.contains("7\nKECUP_ISO3098\n"), "{text}");
    assert!(
        text.contains("2\nKECUP_ISO3098\n"),
        "its text style: {text}"
    );
    // Its override names that style, written beside it for the first time.
    let (_, record) = text.split_once("0\nSTYLE\n5\n").unwrap();
    assert!(record.contains("2\nKECUP_ISO3098\n"), "{text}");
    let handle = record.lines().next().unwrap();
    assert_eq!(overrides_of(&text)[0]["340"], handle);
    let again = read_dxf_underlay(&written, options()).unwrap().lines;
    let found = (again.objects().objects.iter())
        .position(|object| object.parent.is_none() && object.handle == 0x40)
        .unwrap();
    let read_again = again
        .linear_dimension(&UnderlayEdits::default(), u32::try_from(found).unwrap())
        .unwrap();
    assert_eq!(read_again.text(), "cca 3,5 m");
    assert_eq!(read_again.style.font, TextFont::Technical);
    assert_eq!(read_again.style.text_place, DimensionTextPlace::Below);

    // Its text moved along keeps what it was given; a grip changing the length does not.
    let along = given.grip(DimensionGrip::Text);
    let text_moved = given.with_grip_at(DimensionGrip::Text, [along[0] + 300.0, along[1]]);
    assert_eq!(text_moved.text(), "cca 3,5 m");
    let longer = given.with_grip_at(DimensionGrip::Second, [4200.0, 0.0]);
    assert_eq!(longer.text(), "4200");
    assert_eq!(longer.style.font, TextFont::Technical, "its font stays");
    let mut named = given;
    named.text_override = "<> mm".into();
    let longer = named.with_grip_at(DimensionGrip::Second, [4200.0, 0.0]);
    assert_eq!(longer.text(), "4200 mm", "one naming the value follows it");
}

#[test]
fn a_dimension_edited_by_a_grip_and_one_drawn_are_written_to_a_dxf_12_and_read_again() {
    let (lines, text, new) = written_with_dimensions(DIMENSIONED);
    assert_dimensions_read_again(&lines, &new);
    // Its own handle and layer, a block of its own; DXF 12 has no subclasses or HATCH.
    assert!(
        text.contains("0\nDIMENSION\n5\n40\n8\ndims\n2\n*D2\n"),
        "{text}"
    );
    assert!(text.contains("2\n*D3\n"));
    // Their style without the variables DXF 12 does not know.
    for written in overrides_of(&text) {
        assert_eq!(written["40"], "1");
        assert!(written["140"].parse::<f64>().unwrap() > 100.0);
        assert!(
            ["271", "277", "278", "342"]
                .iter()
                .all(|newer| !written.contains_key(*newer))
        );
        // The filled arrow, by the name of no block.
        assert!(
            ["5", "6", "7"]
                .iter()
                .all(|arrow| written[*arrow].is_empty())
        );
    }
    assert_eq!(text.matches("2\nACAD\n70\n0\n").count(), 1);
    assert!(!text.contains("AcDb") && !text.contains("HATCH"));
    assert_eq!(text.matches("0\nSOLID\n").count(), 2, "two arrows");
    // Without a handle seed the new one has none; it comes last.
    let new_id = (lines.objects().objects.iter())
        .rposition(|object| object.parent.is_none() && object.kind.name() == "DIMENSION")
        .unwrap();
    let texts = texts_under(&lines, u32::try_from(new_id).unwrap());
    assert_eq!(texts, vec!["2600".to_owned()]);
}

#[test]
fn a_dimension_edited_and_one_drawn_are_written_to_a_dxf_2000_with_their_blocks_and_style() {
    let (lines, text, new) = written_with_dimensions(DIMENSIONED_2000);
    assert_dimensions_read_again(&lines, &new);
    // The edited one keeps its handle, owner, layer and dimension style, loses the
    // overrides of a style its block no longer draws, and names a block of its own.
    assert!(
        text.contains(
            "0\nDIMENSION\n5\n40\n330\n1F\n100\nAcDbEntity\n8\ndims\n100\nAcDbDimension\n2\n*D2\n"
        ),
        "{text}"
    );
    // In their place is the style each is drawn in, so another program draws it anew the
    // same (R1223og-AN-12).
    let overrides = overrides_of(&text);
    assert_eq!(overrides.len(), 2);
    let edited = lines.linear_dimension(&UnderlayEdits::default(), {
        let found = (lines.objects().objects.iter()).position(|object| object.handle == 0x40);
        u32::try_from(found.unwrap()).unwrap()
    });
    for (written, style) in overrides.iter().zip([&edited.unwrap().style, &new.style]) {
        let real = |variable: &str| written[variable].parse::<f64>().unwrap();
        assert!((real("140") - style.text_height_mm).abs() < 1e-9);
        assert!((real("41") - style.mark_size_mm).abs() < 1e-9);
        assert!((real("42") - style.extension_gap_mm).abs() < 1e-9);
        assert!((real("44") - style.extension_beyond_mm).abs() < 1e-9);
        assert!((real("147") - style.text_gap_mm).abs() < 1e-9);
        assert_eq!((real("40"), real("144")), (1.0, 1.0));
        // Every line of it is drawn, whatever the drawing's style leaves out.
        for whole in ["75", "76", "281", "282"] {
            assert_eq!(written[whole], "0", "{whole}");
        }
        assert!(!written.contains_key("290") && !written.contains_key("340"));
        let stroke = match style.mark {
            // Its two ends lie 45° off, half its length each way.
            DimensionMark::Tick => style.mark_size_mm / 8.0_f64.sqrt(),
            DimensionMark::Arrow => 0.0,
        };
        assert!((real("142") - stroke).abs() < 1e-9);
        assert_eq!(
            [&written["77"], &written["271"], &written["278"]],
            ["1", "0", "44"]
        );
        // The filled arrow drawn, whatever block of an arrow the dimension style of the
        // drawing names: DIMSAH, DIMBLK, DIMBLK1 and DIMBLK2.
        assert_eq!(
            ["173", "342", "343", "344"].map(|variable| written.get(variable).map(String::as_str)),
            [Some("0"); 4],
        );
    }
    assert_eq!(
        text.matches("0\nAPPID\n").count(),
        1,
        "the drawing named no application"
    );
    assert_eq!(
        text.matches("3\nStandard\n").count(),
        2,
        "the new one's too"
    );
    assert_eq!(
        text.matches("0\nBLOCK_RECORD\n").count(),
        4,
        "*D2 and *D3 added"
    );
    assert_eq!(text.matches("100\nAcDbRotatedDimension\n").count(), 2);
    // The new one's arrows are solid hatches of its block, so read again as arrows.
    let new_id = (lines.objects().objects.iter())
        .position(|object| {
            object.parent.is_none() && object.kind.name() == "DIMENSION" && object.handle != 0x40
        })
        .unwrap();
    let again = lines
        .linear_dimension(&UnderlayEdits::default(), u32::try_from(new_id).unwrap())
        .unwrap();
    assert_eq!(again.style.mark, DimensionMark::Arrow);
    assert_eq!(again.text(), "2600");
    assert!((again.style.text_height_mm - new.style.text_height_mm).abs() < 1e-9);
}

#[test]
fn a_copy_of_a_dimension_drawn_anew_is_written_with_a_handle_of_its_own() {
    let (read, _, dimension_id) = read_dimension_of(DIMENSIONED_2000);
    let dimension = read
        .linear_dimension(&UnderlayEdits::default(), dimension_id)
        .unwrap();
    let shifted = dimension.with_grip_at(DimensionGrip::Line, [1750.0, -3000.0]);
    let edits = UnderlayEdits {
        added: vec![AddedObject::Redimensioned {
            of: dimension_id,
            dimension: Redrawn::Linear(shifted),
        }],
        ..UnderlayEdits::default()
    };
    let written = write_edited_dxf(
        DIMENSIONED_2000.as_bytes(),
        DxfImportOptions::new(None),
        &read,
        &edits,
    )
    .unwrap()
    .dxf;
    let text = trimmed(&written);
    assert_eq!(
        text.matches("\n5\n40\n").count(),
        1,
        "the original is kept as it is"
    );
    let lines = read_dxf_underlay(&written, DxfImportOptions::new(None))
        .unwrap()
        .lines;
    let dimensions = dimensions_of(&lines);
    assert_eq!(dimensions.len(), 2);
    let (handle, measurement, points) = &dimensions[1];
    assert!(*handle >= 0x200, "its own handle");
    assert_eq!(*measurement, Some(3500.0));
    assert!(close(point_of(points, 10), [3500.0, -3000.0]));
}
