//! Angular dimensions of a drawing (Peťo 2026-12-08, bod 9, T4.4): the angle of three
//! points or two lines, of the angles there the one the arc lies in, what it draws, kept in
//! the document and written to a DXF as a DIMENSION by three points that reads back.

use ketchup_model::document::DocumentStore;
use ketchup_model::graph::sha256_bytes;
use ketchup_model::import::{DxfImportOptions, read_dxf_underlay, write_edited_dxf};
use ketchup_model::persistence;
use ketchup_model::underlay::angular_dimension::{
    AngularDimension, plan_underlay_angular_dimension,
};
use ketchup_model::underlay::dimension::{DimensionMark, DimensionStyle};
use ketchup_model::underlay::drawn::AddedObject;
use ketchup_model::underlay::objects::ObjectDetail;
use ketchup_model::underlay::plan_underlay;

fn close(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6
}

fn distance(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// A 3-4-5 slope rises from the floor: atan(3/4) = 36.869 897 6°.
const SLOPE_DEG: f64 = 36.869_897_645_844_02;

fn slope(arc: [f64; 2]) -> AngularDimension {
    AngularDimension::new(
        [0.0, 0.0],
        [5000.0, 0.0],
        [4000.0, 3000.0],
        arc,
        DimensionStyle::default(),
    )
}

#[test]
fn three_points_measure_the_angle_the_arc_lies_in() {
    let inside = slope([1000.0, 300.0]);
    assert!(inside.is_valid());
    assert!(
        (inside.measurement() - SLOPE_DEG).abs() < 1e-9,
        "{inside:?}"
    );
    assert_eq!(inside.text(), "37°");
    assert!((inside.radius() - 1000.0_f64.hypot(300.0)).abs() < 1e-9);
    // The arc on the other side measures the rest of the turn.
    let outside = slope([-1000.0, 0.0]);
    assert!((outside.measurement() - (360.0 - SLOPE_DEG)).abs() < 1e-9);
    // Two decimals, and a text of its own around the value.
    let mut exact = slope([1000.0, 300.0]);
    exact.style.decimals = 2;
    exact.text_override = "α = <>".into();
    assert_eq!(exact.text(), "α = 36,87°");
    // An arm on the vertex measures nothing.
    let mut none = slope([1000.0, 300.0]);
    none.second_mm = none.vertex_mm;
    assert!(!none.is_valid());
}

#[test]
fn two_lines_measure_each_of_their_four_angles_as_the_arc_lies() {
    let style = DimensionStyle::default();
    // The floor along y = 0 and the slope through (4000, 3000), crossing at the origin.
    let floor = [[1000.0, 0.0], [6000.0, 0.0]];
    let rise = [[8000.0, 6000.0], [4000.0, 3000.0]];
    let of = |arc| AngularDimension::of_lines(floor, rise, arc, style).unwrap();
    let cases = [
        ([3000.0, 1000.0], SLOPE_DEG),
        ([-1000.0, 2000.0], 180.0 - SLOPE_DEG),
        ([-3000.0, -1000.0], SLOPE_DEG),
        ([1000.0, -2000.0], 180.0 - SLOPE_DEG),
    ];
    for (arc, angle) in cases {
        let dimension = of(arc);
        assert!(close(dimension.vertex_mm, [0.0, 0.0]), "{dimension:?}");
        assert!(
            (dimension.measurement() - angle).abs() < 1e-9,
            "at {arc:?}: {dimension:?}"
        );
    }
    // Parallel lines make no angle.
    let above = [[0.0, 500.0], [3000.0, 500.0]];
    assert_eq!(
        AngularDimension::of_lines(floor, above, [100.0, 100.0], style),
        None
    );
}

#[test]
fn it_draws_extension_lines_along_the_arms_the_arc_ticks_and_its_text() {
    let style = DimensionStyle::for_scale(1.0);
    // Arms shorter than the arc: the extension lines run out from them past it.
    let dimension =
        AngularDimension::new([0.0, 0.0], [20.0, 0.0], [0.0, 20.0], [50.0, 50.0], style);
    assert!((dimension.measurement() - 90.0).abs() < 1e-9);
    let radius = 50.0_f64.hypot(50.0);
    let drawing = dimension.drawing();
    // Two extension lines, the arc, two ticks.
    assert_eq!(drawing.lines.len(), 5, "{drawing:?}");
    assert!(close(drawing.lines[0][0], [21.0, 0.0]));
    assert!(close(drawing.lines[0][1], [radius + 2.0, 0.0]));
    assert!(close(drawing.lines[1][0], [0.0, 21.0]));
    let arc = &drawing.lines[2];
    assert!(close(arc[0], [radius, 0.0]));
    assert!(close(*arc.last().unwrap(), [0.0, radius]));
    assert!(
        arc.iter()
            .all(|point| (distance(*point, [0.0, 0.0]) - radius).abs() < 1e-9)
    );
    assert!(drawing.fills.is_empty());
    // The text above the middle of the arc, along it.
    let text = &drawing.text;
    assert_eq!(text.text, "90°");
    assert!((distance(text.anchor_mm, [0.0, 0.0]) - (radius + 1.0 + 1.25)).abs() < 1e-9);
    assert!((text.anchor_mm[0] - text.anchor_mm[1]).abs() < 1e-9);
    assert!((text.rotation_rad.to_degrees().rem_euclid(360.0) - 315.0).abs() < 1e-9);
    // Arrows instead of ticks are filled.
    let arrows = AngularDimension {
        style: DimensionStyle {
            mark: DimensionMark::Arrow,
            ..style
        },
        ..dimension
    };
    let drawing = arrows.drawing();
    assert_eq!(drawing.fills.len(), 2);
    assert_eq!(drawing.lines.len(), 3);
}

/// A floor line and a 3-4-5 slope from its start, as AutoCAD 2000 writes them.
const SLOPED_2000: &str = concat!(
    "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n4\n",
    "9\n$HANDSEED\n5\n200\n0\nENDSEC\n",
    "0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n5\n2\n70\n2\n",
    "0\nLAYER\n5\n11\n100\nAcDbSymbolTableRecord\n100\nAcDbLayerTableRecord\n2\nwalls\n70\n0\n62\n1\n6\nCONTINUOUS\n",
    "0\nLAYER\n5\n12\n100\nAcDbSymbolTableRecord\n100\nAcDbLayerTableRecord\n2\ndims\n70\n0\n62\n3\n6\nCONTINUOUS\n",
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
    "10\n0\n20\n0\n30\n0\n11\n5000\n21\n0\n31\n0\n",
    "0\nLINE\n5\n13\n330\n1F\n100\nAcDbEntity\n8\nwalls\n100\nAcDbLine\n",
    "10\n0\n20\n0\n30\n0\n11\n4000\n21\n3000\n31\n0\n",
    "0\nENDSEC\n0\nEOF\n",
);

#[test]
fn an_angular_dimension_is_kept_as_format_130_and_written_as_one_by_three_points() {
    let read = read_dxf_underlay(SLOPED_2000.as_bytes(), DxfImportOptions::new(None)).unwrap();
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
    let dimension = slope([1000.0, 300.0]);
    let batch =
        plan_underlay_angular_dimension(&document.current(), id, "walls", dimension.clone())
            .unwrap();
    document.apply_batch(&batch).unwrap();
    let underlay = document.current().underlay(id).unwrap().clone();
    assert_eq!(
        underlay.edits.added,
        vec![AddedObject::Angular {
            layer: "walls".into(),
            dimension: dimension.clone(),
        }]
    );
    // One object of kind DIMENSION drawing its text.
    let lines = read.lines.clone().edited(&underlay.edits, &underlay.layers);
    let object = lines.objects().objects.last().unwrap();
    assert_eq!(object.kind.name(), "DIMENSION");
    let ObjectDetail::Dimension {
        dimension_type,
        measurement,
        ..
    } = &object.detail
    else {
        panic!("{:?}", object.detail);
    };
    assert_eq!(*dimension_type, 5);
    assert!((measurement.unwrap() - SLOPE_DEG).abs() < 1e-9);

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

    // Written as a DIMENSION by three points with its block, and read again as one.
    let written = write_edited_dxf(
        SLOPED_2000.as_bytes(),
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
    assert!(text.contains("100\nAcDb3PointAngularDimension\n"), "{text}");
    assert!(text.contains("70\n165\n"), "{text}");
    assert!(text.contains("3\nStandard\n"), "{text}");
    let again = read_dxf_underlay(&written, DxfImportOptions::new(None)).unwrap();
    let read_back = (again.lines.objects().objects.iter())
        .filter(|object| object.parent.is_none())
        .find_map(|object| match &object.detail {
            ObjectDetail::Dimension {
                dimension_type,
                measurement,
                points_mm,
                ..
            } => Some((*dimension_type, *measurement, points_mm.clone())),
            _ => None,
        })
        .expect("the dimension read again");
    let (dimension_type, measurement, points) = read_back;
    assert_eq!(dimension_type, 5);
    assert!(
        (measurement.unwrap() - SLOPE_DEG).abs() < 1e-6,
        "{measurement:?}"
    );
    let point = |code: u8| points.iter().find(|(own, _)| *own == code).unwrap().1;
    assert!(close(point(15), [0.0, 0.0]));
    assert!(close(point(13), [5000.0, 0.0]));
    assert!(close(point(14), [4000.0, 3000.0]));
    assert!(close(point(10), [1000.0, 300.0]));
}
