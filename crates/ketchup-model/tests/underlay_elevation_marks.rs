//! Elevation marks of a drawing (Peťo 2026-12-08, bod 9, T4.4): the level of a point in
//! metres from a datum, `±0,000`, `+3,150`, `-0,450`, its triangle, baseline and text, its
//! grips, kept in the document and written to a DXF as a Y ordinate DIMENSION that reads
//! back.

use ketchup_model::document::DocumentStore;
use ketchup_model::graph::sha256_bytes;
use ketchup_model::import::{DxfImportOptions, read_dxf_underlay, write_edited_dxf};
use ketchup_model::persistence;
use ketchup_model::underlay::dimension::{DimensionMark, DimensionStyle, LinearDimension};
use ketchup_model::underlay::drawn::AddedObject;
use ketchup_model::underlay::elevation_mark::{
    ElevationGrip, ElevationMark, plan_underlay_elevation_mark, plan_underlay_elevation_mark_edit,
};
use ketchup_model::underlay::objects::ObjectDetail;
use ketchup_model::underlay::plan_underlay;

fn close(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6
}

/// The level of (500, `y`) from the datum ±0,000 at y = 0, its text 10 to the right.
fn mark_at(y: f64) -> ElevationMark {
    ElevationMark::new(
        [500.0, y],
        [0.0, 0.0],
        0.0,
        [510.0, y + 40.0],
        DimensionStyle::for_scale(1.0),
    )
}

#[test]
fn it_shows_the_level_in_metres_from_its_datum_with_its_sign() {
    assert_eq!(mark_at(3150.0).text(), "+3,150");
    assert_eq!(mark_at(-450.0).text(), "-0,450");
    assert_eq!(mark_at(0.0).text(), "±0,000");
    assert_eq!(mark_at(0.2).text(), "±0,000");
    let mut absolute = mark_at(0.0);
    absolute.datum_level_m = 235.5;
    assert_eq!(absolute.text(), "+235,500");
    absolute.text_override = "<> Bpv".into();
    assert_eq!(absolute.text(), "+235,500 Bpv");
    assert!(absolute.is_valid());
    absolute.point_mm[1] = f64::NAN;
    assert!(!absolute.is_valid());
}

#[test]
fn it_draws_a_triangle_on_the_level_a_baseline_over_it_and_the_text_on_the_baseline() {
    let mark = mark_at(3150.0);
    assert!((mark.text_offset_mm - 10.0).abs() < 1e-9);
    let drawing = mark.drawing();
    assert_eq!(drawing.lines.len(), 2, "{drawing:?}");
    // The baseline 2.5 (the text's height) over the tip, from the triangle's left corner on
    // past the text.
    let half = 2.5 / 3.0_f64.sqrt();
    let baseline = &drawing.lines[0];
    assert!(close(baseline[0], [500.0 - half, 3152.5]), "{baseline:?}");
    assert!((baseline[1][1] - 3152.5).abs() < 1e-9);
    assert!(baseline[1][0] > 515.0, "{baseline:?}");
    // The triangle, its tip on the level.
    let triangle = &drawing.lines[1];
    assert!(close(triangle[0], [500.0 - half, 3152.5]));
    assert!(close(triangle[1], [500.0, 3150.0]));
    assert!(close(triangle[2], [500.0 + half, 3152.5]));
    assert!(drawing.fills.is_empty());
    // The text 1 + 1.25 over the baseline, level.
    assert_eq!(drawing.text.text, "+3,150");
    assert!(close(drawing.text.anchor_mm, [510.0, 3154.75]));
    assert!(drawing.text.rotation_rad.abs() < 1e-12);
    // Marked with arrows, the triangle is filled.
    let mut filled = mark;
    filled.style.mark = DimensionMark::Arrow;
    let drawing = filled.drawing();
    assert_eq!(drawing.lines.len(), 1);
    assert_eq!(drawing.fills.len(), 1);
    assert!(close(drawing.fills[0][0], [500.0, 3150.0]));
}

/// A level halfway between two millimetres reads as the dimension of that height does, and
/// the same below the datum (R1223og-AN-9); in a drawing placed larger it is that of the
/// model (R1223og-AN-6).
#[test]
fn a_level_is_rounded_as_a_dimension_of_its_height_is() {
    for rise in [
        1.0_f64,
        12.5,
        13.5,
        1234.5,
        2450.5,
        1000.1 + 0.4,
        0.5,
        0.4,
        0.0,
        99_999.5,
    ] {
        let style = DimensionStyle::for_scale(1.0);
        let height =
            LinearDimension::new([0.0, 0.0], [0.0, rise.max(1e-6)], [9.0, 0.0], 90.0, style);
        let millimetres = height.text().parse::<u32>().unwrap();
        let level = format!("{},{:03}", millimetres / 1000, millimetres % 1000);
        let signed = |sign: &str| {
            let sign = if millimetres == 0 { "±" } else { sign };
            format!("{sign}{level}")
        };
        assert_eq!(mark_at(rise).text(), signed("+"), "{rise}");
        assert_eq!(mark_at(-rise).text(), signed("-"), "-{rise}");
    }
    let mut placed = mark_at(63.0);
    placed.style.value = placed.style.value.scaled(50.0);
    assert_eq!(placed.text(), "+3,150");
    assert_eq!(
        placed
            .with_grip_at(ElevationGrip::Point, [500.0, 66.0])
            .text(),
        "+3,300"
    );
}

#[test]
fn its_grips_move_the_level_and_slide_the_text_along_its_baseline() {
    let mark = mark_at(3150.0);
    assert!(close(mark.grip(ElevationGrip::Point), [500.0, 3150.0]));
    assert!(close(mark.grip(ElevationGrip::Text), [510.0, 3152.5]));
    let raised = mark.with_grip_at(ElevationGrip::Point, [700.0, 6300.0]);
    assert_eq!(raised.text(), "+6,300");
    // The text keeps its place beside the tip.
    assert!(close(raised.grip(ElevationGrip::Text), [710.0, 6302.5]));
    // The text dragged to the left of the tip: only how far left counts.
    let left = mark.with_grip_at(ElevationGrip::Text, [480.0, 9999.0]);
    assert!((left.text_offset_mm + 20.0).abs() < 1e-9);
    assert_eq!(left.text(), "+3,150");
    assert!(close(left.text_middle(), [480.0, 3154.75]));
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

#[test]
fn an_elevation_mark_is_kept_as_format_130_edited_by_its_grips_and_written_as_an_ordinate_dimension()
 {
    let read = read_dxf_underlay(WALL_2000.as_bytes(), DxfImportOptions::new(None)).unwrap();
    let mut document = DocumentStore::new();
    let (batch, id) = plan_underlay(
        &document.current(),
        "rez",
        &read.layers,
        &[],
        sha256_bytes(&read.lines.encode()),
        [0.0, 0.0],
        None,
    )
    .unwrap();
    document.apply_batch(&batch).unwrap();
    let mark = mark_at(3150.0);
    let batch =
        plan_underlay_elevation_mark(&document.current(), id, "walls", mark.clone()).unwrap();
    document.apply_batch(&batch).unwrap();
    // An unknown layer and a mark of no numbers are refused.
    assert!(plan_underlay_elevation_mark(&document.current(), id, "none", mark.clone()).is_err());
    let mut broken = mark.clone();
    broken.datum_level_m = f64::INFINITY;
    assert!(plan_underlay_elevation_mark(&document.current(), id, "walls", broken).is_err());

    let underlay = document.current().underlay(id).unwrap().clone();
    assert_eq!(
        underlay.edits.added,
        vec![AddedObject::Elevation {
            layer: "walls".into(),
            mark: mark.clone(),
        }]
    );
    // One object of kind DIMENSION, an ordinate (6) of its rise of 3150.
    let lines = read.lines.clone().edited(&underlay.edits, &underlay.layers);
    let found: Vec<_> = (lines.objects().objects.iter().enumerate())
        .filter_map(|(index, object)| match &object.detail {
            ObjectDetail::Dimension {
                dimension_type,
                measurement,
                ..
            } => Some((index, *dimension_type, measurement.unwrap())),
            _ => None,
        })
        .collect();
    assert_eq!(found.len(), 1, "{found:?}");
    let (index, kind, rise) = found[0];
    assert_eq!((kind, rise), (6, 3150.0));
    let object = u32::try_from(index).unwrap();
    assert_eq!(
        lines.elevation_mark(&underlay.edits, object, 1.0),
        Some(mark.clone())
    );
    // The line is no elevation mark.
    assert_eq!(lines.elevation_mark(&underlay.edits, 0, 1.0), None);

    // Its tip dragged up to +6,300: one step, the mark changed in place.
    let raised = mark.with_grip_at(ElevationGrip::Point, [500.0, 6300.0]);
    let batch =
        plan_underlay_elevation_mark_edit(&document.current(), id, &lines, object, raised.clone())
            .unwrap();
    document.apply_batch(&batch).unwrap();
    let edited = document.current().underlay(id).unwrap().clone();
    assert_eq!(
        edited.edits.added,
        vec![AddedObject::Elevation {
            layer: "walls".into(),
            mark: raised.clone(),
        }]
    );
    // The line is not an elevation mark to edit.
    assert!(
        plan_underlay_elevation_mark_edit(&document.current(), id, &lines, 0, raised.clone())
            .is_err()
    );

    // Saved and opened: the same.
    let saved = persistence::save(&document.current());
    assert_eq!(u16::from_le_bytes([saved[10], saved[11]]), 130);
    let mut container = persistence::ContainerData::default();
    container.insert_blob(read.lines.encode()).unwrap();
    let file = persistence::save_container(&document.current(), &container).unwrap();
    let opened = persistence::load(&file).unwrap();
    assert_eq!(opened.snapshot().underlay(id).unwrap().edits, edited.edits);

    // Written as a Y ordinate DIMENSION with its level as its text, and read again.
    let written = write_edited_dxf(
        WALL_2000.as_bytes(),
        DxfImportOptions::new(None),
        &read.lines,
        &edited.edits,
    )
    .unwrap()
    .dxf;
    let text: String = String::from_utf8(written.clone())
        .unwrap()
        .lines()
        .map(|line| format!("{}\n", line.trim()))
        .collect();
    assert!(text.contains("100\nAcDbOrdinateDimension\n"), "{text}");
    assert!(text.contains("70\n166\n"), "{text}");
    assert!(text.contains("1\n+6,300\n"), "{text}");
    let again = read_dxf_underlay(&written, DxfImportOptions::new(None)).unwrap();
    let read_back: Vec<_> = (again.lines.objects().objects.iter())
        .filter(|object| object.parent.is_none())
        .filter_map(|object| match &object.detail {
            ObjectDetail::Dimension {
                dimension_type,
                measurement,
                points_mm,
                ..
            } => Some((*dimension_type, *measurement, points_mm.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(read_back.len(), 1, "{read_back:?}");
    let (kind, measurement, points) = &read_back[0];
    assert_eq!(*kind, 6);
    assert!(
        (measurement.unwrap() - 6300.0).abs() < 1e-6,
        "{measurement:?}"
    );
    let point = |code: u8| points.iter().find(|(own, _)| *own == code).unwrap().1;
    assert!(close(point(10), [0.0, 0.0]), "{points:?}");
    assert!(close(point(13), [500.0, 6300.0]), "{points:?}");
}
