//! Radius and diameter dimensions of a drawing (Peťo 2026-12-08, bod 9, T4.4): the value of
//! a circle by its centre and a point of it, what it draws inside and outside, its grips,
//! kept in the document and written to a DXF as a radius or diameter DIMENSION that reads
//! back.

use ketchup_model::document::DocumentStore;
use ketchup_model::graph::sha256_bytes;
use ketchup_model::import::{DxfImportOptions, read_dxf_underlay, write_edited_dxf};
use ketchup_model::persistence;
use ketchup_model::underlay::dimension::{DimensionMark, DimensionStyle};
use ketchup_model::underlay::drawn::AddedObject;
use ketchup_model::underlay::objects::ObjectDetail;
use ketchup_model::underlay::plan_underlay;
use ketchup_model::underlay::radial_dimension::{
    RadialDimension, RadialGrip, RadialKind, plan_underlay_radial_dimension,
};

fn close(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6
}

/// A circle about (2000, 1000) through (2600, 1800): 600² + 800² = 1000².
fn circle(kind: RadialKind, text: [f64; 2]) -> RadialDimension {
    RadialDimension::new(
        kind,
        [2000.0, 1000.0],
        [2600.0, 1800.0],
        text,
        DimensionStyle::default(),
    )
}

#[test]
fn it_measures_the_radius_or_the_diameter_of_its_circle() {
    let radius = circle(RadialKind::Radius, [2900.0, 2200.0]);
    assert!(radius.is_valid());
    assert!((radius.measurement() - 1000.0).abs() < 1e-9);
    assert_eq!(radius.text(), "R1000");
    // The text lies 500 beyond the circle along the line from the centre.
    assert!((radius.text_beyond_mm - 500.0).abs() < 1e-9, "{radius:?}");
    let mut diameter = circle(RadialKind::Diameter, [2000.0, 1000.0]);
    assert!((diameter.measurement() - 2000.0).abs() < 1e-9);
    assert_eq!(diameter.text(), "Ø2000");
    assert!((diameter.text_beyond_mm + 1000.0).abs() < 1e-9);
    assert!(close(diameter.start(), [1400.0, 200.0]));
    diameter.style.decimals = 1;
    diameter.text_override = "<> otvor".into();
    assert_eq!(diameter.text(), "Ø2000,0 otvor");
    // A point on the centre measures nothing.
    let mut none = circle(RadialKind::Radius, [0.0, 0.0]);
    none.chord_mm = none.center_mm;
    assert!(!none.is_valid());
}

#[test]
fn a_radius_draws_from_the_centre_on_under_its_text_outside() {
    let style = DimensionStyle::for_scale(1.0);
    // Radius 50 along (0.6, 0.8), the text 10 beyond the circle.
    let dimension = RadialDimension::new(
        RadialKind::Radius,
        [0.0, 0.0],
        [30.0, 40.0],
        [36.0, 48.0],
        style,
    );
    assert!((dimension.text_beyond_mm - 10.0).abs() < 1e-9);
    let drawing = dimension.drawing();
    // The line and a tick at the circle.
    assert_eq!(drawing.lines.len(), 2, "{drawing:?}");
    // "R50" is about 3 × 0.75 × 2.5 = 5.625 wide: the line goes to 60 + 2.8125 from the
    // centre.
    let end = 62.8125;
    assert!(close(drawing.lines[0][0], [0.0, 0.0]));
    assert!(close(drawing.lines[0][1], [0.6 * end, 0.8 * end]));
    let tick = &drawing.lines[1];
    assert!(close(
        [
            (tick[0][0] + tick[1][0]) / 2.0,
            (tick[0][1] + tick[1][1]) / 2.0
        ],
        [30.0, 40.0]
    ));
    assert!(drawing.fills.is_empty());
    // The text 1 + 1.25 above the line at 60, along it.
    let text = &drawing.text;
    assert_eq!(text.text, "R50");
    assert!(
        close(text.anchor_mm, [36.0 - 0.8 * 2.25, 48.0 + 0.6 * 2.25]),
        "{text:?}"
    );
    let along = 0.8_f64.atan2(0.6).to_degrees();
    assert!((text.rotation_rad.to_degrees() - along).abs() < 1e-9);
}

#[test]
fn a_diameter_draws_across_its_circle_with_a_mark_at_each_end() {
    let style = DimensionStyle {
        mark: DimensionMark::Arrow,
        ..DimensionStyle::for_scale(1.0)
    };
    let dimension = RadialDimension::new(
        RadialKind::Diameter,
        [0.0, 0.0],
        [30.0, 40.0],
        [0.0, 0.0],
        style,
    );
    let drawing = dimension.drawing();
    assert_eq!(drawing.lines.len(), 1, "{drawing:?}");
    assert!(close(drawing.lines[0][0], [-30.0, -40.0]));
    assert!(close(drawing.lines[0][1], [30.0, 40.0]));
    // An arrow at each end, inside the circle, its tip on it.
    assert_eq!(drawing.fills.len(), 2);
    assert!(close(drawing.fills[0][0], [30.0, 40.0]));
    assert!(close(drawing.fills[1][0], [-30.0, -40.0]));
    let base = drawing.fills[0][1];
    assert!(base[0].hypot(base[1]) < 50.0);
    assert_eq!(drawing.text.text, "Ø100");
}

#[test]
fn its_grips_move_the_centre_the_point_and_turn_it_toward_the_text() {
    let style = DimensionStyle::for_scale(1.0);
    let dimension = RadialDimension::new(
        RadialKind::Radius,
        [0.0, 0.0],
        [30.0, 40.0],
        [36.0, 48.0],
        style,
    );
    assert!(close(dimension.grip(RadialGrip::Center), [0.0, 0.0]));
    assert!(close(dimension.grip(RadialGrip::Chord), [30.0, 40.0]));
    assert!(close(dimension.grip(RadialGrip::Text), [36.0, 48.0]));
    // The text dragged straight up to 70: the line turns there, the radius kept.
    let turned = dimension.with_grip_at(RadialGrip::Text, [0.0, 70.0]);
    assert!(close(turned.chord_mm, [0.0, 50.0]), "{turned:?}");
    assert!((turned.text_beyond_mm - 20.0).abs() < 1e-9);
    assert!((turned.measurement() - 50.0).abs() < 1e-9);
    assert!(close(turned.grip(RadialGrip::Text), [0.0, 70.0]));
    // The point dragged nearer: a smaller circle.
    let smaller = dimension.with_grip_at(RadialGrip::Chord, [0.0, 25.0]);
    assert!((smaller.measurement() - 25.0).abs() < 1e-9);
    // The centre moved: measured from there.
    let moved = dimension.with_grip_at(RadialGrip::Center, [30.0, 0.0]);
    assert!((moved.measurement() - 40.0).abs() < 1e-9);
}

/// A circle of radius 1000 about (2000, 1000), as AutoCAD 2000 writes it.
const CIRCLE_2000: &str = concat!(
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
    "0\nCIRCLE\n5\n10\n330\n1F\n100\nAcDbEntity\n8\nwalls\n100\nAcDbCircle\n",
    "10\n2000\n20\n1000\n30\n0\n40\n1000\n",
    "0\nENDSEC\n0\nEOF\n",
);

#[test]
fn radius_and_diameter_are_kept_as_format_130_and_written_as_dimensions_of_their_kind() {
    let read = read_dxf_underlay(CIRCLE_2000.as_bytes(), DxfImportOptions::new(None)).unwrap();
    let mut document = DocumentStore::new();
    let (batch, id) = plan_underlay(
        &document.current(),
        "plan",
        &read.layers,
        &[],
        sha256_bytes(&read.lines.encode()),
        [0.0, 0.0],
        None,
    )
    .unwrap();
    document.apply_batch(&batch).unwrap();
    let radius = circle(RadialKind::Radius, [2900.0, 2200.0]);
    let diameter = circle(RadialKind::Diameter, [2000.0, 1000.0]);
    for dimension in [&radius, &diameter] {
        let batch =
            plan_underlay_radial_dimension(&document.current(), id, "walls", dimension.clone())
                .unwrap();
        document.apply_batch(&batch).unwrap();
    }
    let underlay = document.current().underlay(id).unwrap().clone();
    assert_eq!(
        underlay.edits.added,
        vec![
            AddedObject::Radial {
                layer: "walls".into(),
                dimension: radius.clone(),
            },
            AddedObject::Radial {
                layer: "walls".into(),
                dimension: diameter.clone(),
            },
        ]
    );
    // Two objects of kind DIMENSION, a radius (4) and a diameter (3).
    let lines = read.lines.clone().edited(&underlay.edits, &underlay.layers);
    let kinds: Vec<_> = (lines.objects().objects.iter())
        .filter_map(|object| match &object.detail {
            ObjectDetail::Dimension {
                dimension_type,
                measurement,
                ..
            } => Some((*dimension_type, measurement.unwrap())),
            _ => None,
        })
        .collect();
    assert_eq!(kinds, vec![(4, 1000.0), (3, 2000.0)]);
    assert_eq!(
        lines.radial_dimension(&underlay.edits, 1),
        Some(radius.clone())
    );

    // Saved and opened: the same.
    let saved = persistence::save(&document.current());
    assert_eq!(u16::from_le_bytes([saved[10], saved[11]]), 130);
    let mut container = persistence::ContainerData::default();
    container.insert_blob(read.lines.encode()).unwrap();
    let file = persistence::save_container(&document.current(), &container).unwrap();
    let opened = persistence::load(&file).unwrap();
    assert_eq!(
        opened.snapshot().underlay(id).unwrap().edits,
        underlay.edits
    );

    // Written as a radius and a diameter DIMENSION with their blocks, and read again.
    let written = write_edited_dxf(
        CIRCLE_2000.as_bytes(),
        DxfImportOptions::new(None),
        &read.lines,
        &underlay.edits,
    )
    .unwrap()
    .dxf;
    let text: String = String::from_utf8(written.clone())
        .unwrap()
        .lines()
        .map(|line| format!("{}\n", line.trim()))
        .collect();
    assert!(text.contains("100\nAcDbRadialDimension\n"), "{text}");
    assert!(text.contains("100\nAcDbDiametricDimension\n"), "{text}");
    assert!(text.contains("70\n164\n"), "{text}");
    assert!(text.contains("70\n163\n"), "{text}");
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
    assert_eq!(read_back.len(), 2, "{read_back:?}");
    for ((dimension_type, measurement, points), (kind, value, start)) in read_back
        .iter()
        .zip([(4, 1000.0, [2000.0, 1000.0]), (3, 2000.0, [1400.0, 200.0])])
    {
        assert_eq!(*dimension_type, kind);
        assert!(
            (measurement.unwrap() - value).abs() < 1e-6,
            "{measurement:?}"
        );
        let point = |code: u8| points.iter().find(|(own, _)| *own == code).unwrap().1;
        assert!(close(point(10), start), "{points:?}");
        assert!(close(point(15), [2600.0, 1800.0]), "{points:?}");
    }
}
