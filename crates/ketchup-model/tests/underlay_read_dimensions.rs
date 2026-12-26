//! Angular, radius and diameter dimensions and elevation marks a drawing records are live
//! objects as those drawn in Kečup are (Peťo 2026-12-08, bod 9, "aj z DWG podkladu";
//! capability review 1473-1475): read, moved by a grip in one Undo step, kept through Save
//! and Open and written back into their own entities.

use ketchup_model::document::DocumentStore;
use ketchup_model::graph::sha256_bytes;
use ketchup_model::import::{DxfImportOptions, read_dxf_underlay, write_edited_dxf};
use ketchup_model::persistence;
use ketchup_model::underlay::angular_dimension::{
    AngularGrip, plan_underlay_angular_dimension_edit,
};
use ketchup_model::underlay::dimension::DimensionStyle;
use ketchup_model::underlay::edits::{UnderlayEdits, UnderlayObjectError};
use ketchup_model::underlay::elevation_mark::{
    ElevationGrip, ElevationMark, plan_underlay_elevation_mark, plan_underlay_elevation_mark_edit,
};
use ketchup_model::underlay::objects::ObjectDetail;
use ketchup_model::underlay::radial_dimension::{
    RadialGrip, RadialKind, plan_underlay_radial_dimension_edit,
};
use ketchup_model::underlay::read_dimension::ReadDimension;
use ketchup_model::underlay::{UnderlayId, UnderlayLines, plan_underlay};

/// A circle of 500 about the origin with a radius dimension (41), a right angle between
/// two lines at (2000, 0) with an angular dimension of the two lines (42), and a circle of
/// 400 about (5000, 0) with a diameter dimension (43), as AutoCAD R12 writes them (70 with
/// flag 32), each block `*D<n>` drawing its line and its text 125 high.
const READ: &str = "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1009\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
0\nSECTION\n2\nBLOCKS\n\
0\nBLOCK\n8\n0\n2\n*D1\n70\n1\n10\n0\n20\n0\n3\n*D1\n\
0\nLINE\n8\ndims\n10\n0\n20\n0\n11\n0\n21\n500\n\
0\nTEXT\n8\ndims\n10\n0\n20\n700\n40\n125\n1\nR500\n\
0\nENDBLK\n8\n0\n\
0\nBLOCK\n8\n0\n2\n*D2\n70\n1\n10\n0\n20\n0\n3\n*D2\n\
0\nARC\n8\ndims\n10\n2000\n20\n0\n40\n500\n50\n0\n51\n90\n\
0\nTEXT\n8\ndims\n10\n2400\n20\n400\n40\n125\n1\n90%%d\n\
0\nENDBLK\n8\n0\n\
0\nBLOCK\n8\n0\n2\n*D3\n70\n1\n10\n0\n20\n0\n3\n*D3\n\
0\nLINE\n8\ndims\n10\n4600\n20\n0\n11\n5400\n21\n0\n\
0\nTEXT\n8\ndims\n10\n5700\n20\n0\n40\n125\n1\n%%c800\n\
0\nENDBLK\n8\n0\n0\nENDSEC\n\
0\nSECTION\n2\nENTITIES\n\
0\nCIRCLE\n5\n10\n8\nwalls\n10\n0\n20\n0\n40\n500\n\
0\nLINE\n5\n11\n8\nwalls\n10\n2000\n20\n0\n11\n3000\n21\n0\n\
0\nLINE\n5\n12\n8\nwalls\n10\n2000\n20\n0\n11\n2000\n21\n1000\n\
0\nCIRCLE\n5\n13\n8\nwalls\n10\n5000\n20\n0\n40\n400\n\
0\nDIMENSION\n5\n41\n8\ndims\n2\n*D1\n10\n0\n20\n0\n11\n0\n21\n700\n70\n36\n\
15\n0\n25\n500\n42\n500\n\
0\nDIMENSION\n5\n42\n8\ndims\n2\n*D2\n10\n2000\n20\n1000\n11\n2400\n21\n400\n70\n34\n\
13\n2000\n23\n0\n14\n3000\n24\n0\n15\n2000\n25\n0\n16\n2353.553\n26\n353.553\n42\n1.5707963\n\
0\nDIMENSION\n5\n43\n8\ndims\n2\n*D3\n10\n4600\n20\n0\n11\n5700\n21\n0\n70\n35\n\
15\n5400\n25\n0\n42\n800\n\
0\nENDSEC\n0\nEOF\n";

fn id_of(lines: &UnderlayLines, handle: u64) -> u32 {
    let index = (lines.objects().objects.iter())
        .position(|object| object.parent.is_none() && object.handle == handle)
        .unwrap();
    u32::try_from(index).unwrap()
}

fn read() -> (UnderlayLines, Vec<String>) {
    let read = read_dxf_underlay(READ.as_bytes(), DxfImportOptions::new(None)).unwrap();
    (read.lines, read.layers)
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

fn drawn(
    read: &UnderlayLines,
    document: &DocumentStore,
    id: UnderlayId,
) -> (UnderlayLines, UnderlayEdits) {
    let underlay = document.current().underlay(id).unwrap().clone();
    (
        read.clone().edited(&underlay.edits, &underlay.layers),
        underlay.edits,
    )
}

fn measurement_of(lines: &UnderlayLines, object: u32) -> Option<f64> {
    match &lines.objects().objects[usize::try_from(object).unwrap()].detail {
        ObjectDetail::Dimension { measurement, .. } => *measurement,
        _ => None,
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
}

#[test]
fn radius_diameter_and_angular_dimensions_of_a_drawing_are_read_as_live_dimensions() {
    let (read, _) = read();
    let edits = UnderlayEdits::default();
    let radius = read
        .radial_dimension(&edits, id_of(&read, 0x41))
        .expect("a radius");
    assert_eq!(radius.kind, RadialKind::Radius);
    assert!(near(radius.radius(), 500.0));
    assert_eq!(radius.text(), "R500");
    assert_eq!(radius.grip(RadialGrip::Center), [0.0, 0.0]);
    let diameter = (read.radial_dimension(&edits, id_of(&read, 0x43))).expect("a diameter");
    assert_eq!(diameter.kind, RadialKind::Diameter);
    assert!(near(diameter.measurement(), 800.0));
    assert_eq!(diameter.grip(RadialGrip::Center), [5000.0, 0.0]);
    let angle = (read.angular_dimension(&edits, id_of(&read, 0x42))).expect("an angle");
    assert!(near(angle.measurement(), 90.0));
    assert_eq!(angle.grip(AngularGrip::Vertex), [2000.0, 0.0]);

    // Each is only its own kind; a circle is none.
    assert!(read.angular_dimension(&edits, id_of(&read, 0x41)).is_none());
    assert!(read.radial_dimension(&edits, id_of(&read, 0x42)).is_none());
    assert!(read.linear_dimension(&edits, id_of(&read, 0x41)).is_none());
    assert!(read.radial_dimension(&edits, id_of(&read, 0x10)).is_none());
}

#[test]
fn a_read_radius_and_angle_move_by_their_grips_one_undo_step_and_survive_save_and_open() {
    let (read, layers) = read();
    let (mut document, id) = document_of(&read, &layers);
    let radius_id = id_of(&read, 0x41);
    let angle_id = id_of(&read, 0x42);

    let (lines, edits) = drawn(&read, &document, id);
    let larger = lines
        .radial_dimension(&edits, radius_id)
        .unwrap()
        .with_grip_at(RadialGrip::Chord, [0.0, 600.0]);
    let batch = plan_underlay_radial_dimension_edit(
        &document.current(),
        id,
        &lines,
        radius_id,
        larger.clone(),
    )
    .unwrap();
    document.apply_batch(&batch).unwrap();
    let (lines, edits) = drawn(&read, &document, id);
    assert_eq!(
        lines.radial_dimension(&edits, radius_id),
        Some(larger.clone())
    );
    assert_eq!(measurement_of(&lines, radius_id), Some(600.0));
    assert_eq!(
        edits.redimensioned_objects.get(&radius_id),
        Some(&ReadDimension::Radial(larger))
    );

    let wider_angle = lines
        .angular_dimension(&edits, angle_id)
        .unwrap()
        .with_grip_at(AngularGrip::Second, [1000.0, 1000.0]);
    let batch = plan_underlay_angular_dimension_edit(
        &document.current(),
        id,
        &lines,
        angle_id,
        wider_angle.clone(),
    )
    .unwrap();
    document.apply_batch(&batch).unwrap();
    let (lines, edits) = drawn(&read, &document, id);
    let now = lines.angular_dimension(&edits, angle_id).unwrap();
    assert!(near(now.measurement(), 135.0));
    assert_eq!(edits.redimensioned_objects.len(), 2);

    // A radius is no angle: its planner refuses it.
    let refused = plan_underlay_angular_dimension_edit(
        &document.current(),
        id,
        &lines,
        radius_id,
        wider_angle,
    );
    assert_eq!(
        refused.unwrap_err(),
        UnderlayObjectError::NotADimension(radius_id)
    );

    // Saved and opened again, both edits are there.
    let saved = persistence::save(&document.current());
    assert_eq!(u16::from_le_bytes([saved[10], saved[11]]), 130);
    let mut container = persistence::ContainerData::default();
    container.insert_blob(read.encode()).unwrap();
    let file = persistence::save_container(&document.current(), &container).unwrap();
    let opened = persistence::load(&file).unwrap();
    assert_eq!(opened.snapshot().underlay(id).unwrap().edits, edits);

    // Each grip drag was one Undo step.
    document.undo().unwrap();
    let (_, edits) = drawn(&read, &document, id);
    assert_eq!(edits.redimensioned_objects.len(), 1);
    document.undo().unwrap();
    let (lines, edits) = drawn(&read, &document, id);
    assert!(edits.redimensioned_objects.is_empty());
    assert!(near(
        lines.radial_dimension(&edits, radius_id).unwrap().radius(),
        500.0
    ));
}

#[test]
fn a_read_radius_and_angle_edited_are_written_into_their_own_entities_and_read_again() {
    let (read, layers) = read();
    let (mut document, id) = document_of(&read, &layers);
    let (radius_id, angle_id, diameter_id) =
        (id_of(&read, 0x41), id_of(&read, 0x42), id_of(&read, 0x43));
    let (lines, edits) = drawn(&read, &document, id);
    let larger = (lines.radial_dimension(&edits, radius_id).unwrap())
        .with_grip_at(RadialGrip::Chord, [0.0, 600.0]);
    let batch =
        plan_underlay_radial_dimension_edit(&document.current(), id, &lines, radius_id, larger)
            .unwrap();
    document.apply_batch(&batch).unwrap();
    let (lines, edits) = drawn(&read, &document, id);
    let wider_angle = (lines.angular_dimension(&edits, angle_id).unwrap())
        .with_grip_at(AngularGrip::Second, [1000.0, 1000.0]);
    let batch = plan_underlay_angular_dimension_edit(
        &document.current(),
        id,
        &lines,
        angle_id,
        wider_angle,
    )
    .unwrap();
    document.apply_batch(&batch).unwrap();
    let (lines, edits) = drawn(&read, &document, id);
    let wider = (lines.radial_dimension(&edits, diameter_id).unwrap())
        .with_grip_at(RadialGrip::Chord, [5500.0, 0.0]);
    let batch =
        plan_underlay_radial_dimension_edit(&document.current(), id, &lines, diameter_id, wider)
            .unwrap();
    document.apply_batch(&batch).unwrap();

    let edits = document.current().underlay(id).unwrap().edits.clone();
    let written = write_edited_dxf(READ.as_bytes(), DxfImportOptions::new(None), &read, &edits)
        .unwrap()
        .dxf;
    let again = read_dxf_underlay(&written, DxfImportOptions::new(None))
        .unwrap()
        .lines;
    let none = UnderlayEdits::default();
    let radius = again.radial_dimension(&none, id_of(&again, 0x41)).unwrap();
    assert_eq!(radius.kind, RadialKind::Radius);
    assert!(near(radius.radius(), 600.0));
    let angle = again.angular_dimension(&none, id_of(&again, 0x42)).unwrap();
    assert!(near(angle.measurement(), 135.0));
    let diameter = again.radial_dimension(&none, id_of(&again, 0x43)).unwrap();
    assert_eq!(diameter.kind, RadialKind::Diameter);
    assert!(near(diameter.measurement(), 1000.0));
}

/// The top-level ordinate dimensions (type 6) of `lines`, by id.
fn ordinates(lines: &UnderlayLines) -> Vec<u32> {
    (lines.objects().objects.iter().enumerate())
        .filter(|(_, object)| object.parent.is_none())
        .filter(|(_, object)| {
            matches!(
                object.detail,
                ObjectDetail::Dimension {
                    dimension_type: 6,
                    ..
                }
            )
        })
        .map(|(index, _)| u32::try_from(index).unwrap())
        .collect()
}

#[test]
fn elevation_marks_written_to_a_dxf_are_live_again_when_it_is_opened() {
    // Two marks drawn in Kečup, ±0,000 at the floor and +3,150 at the ceiling, written out.
    let (read, layers) = read();
    let (mut document, id) = document_of(&read, &layers);
    let style = DimensionStyle::for_scale(50.0);
    for level in [[0.0, 0.0], [0.0, 3150.0]] {
        let mark = ElevationMark::beside(level, [0.0, 0.0], 0.0, style);
        let batch = plan_underlay_elevation_mark(&document.current(), id, "dims", mark).unwrap();
        document.apply_batch(&batch).unwrap();
    }
    let edits = document.current().underlay(id).unwrap().edits.clone();
    let written = write_edited_dxf(READ.as_bytes(), DxfImportOptions::new(None), &read, &edits)
        .unwrap()
        .dxf;
    let opened = read_dxf_underlay(&written, DxfImportOptions::new(None)).unwrap();
    let (again, layers) = (opened.lines, opened.layers);
    let marks = ordinates(&again);
    assert_eq!(marks.len(), 2);
    let none = UnderlayEdits::default();
    let floor = again.elevation_mark(&none, marks[0], 1.0).expect("a mark");
    assert_eq!(floor.text(), "±0,000");
    let ceiling = again.elevation_mark(&none, marks[1], 1.0).expect("a mark");
    assert_eq!(ceiling.text(), "+3,150");
    assert_eq!(ceiling.grip(ElevationGrip::Point), [0.0, 3150.0]);
    assert!(again.radial_dimension(&none, marks[1]).is_none());

    // Its tip dragged 200 lower reads +2,950, one Undo step, kept through Save and Open.
    let (mut document, id) = document_of(&again, &layers);
    let (lines, edits) = drawn(&again, &document, id);
    let lower = (lines.elevation_mark(&edits, marks[1], 1.0).unwrap())
        .with_grip_at(ElevationGrip::Point, [0.0, 2950.0]);
    let batch =
        plan_underlay_elevation_mark_edit(&document.current(), id, &lines, marks[1], lower.clone())
            .unwrap();
    document.apply_batch(&batch).unwrap();
    let (lines, edits) = drawn(&again, &document, id);
    let now = lines.elevation_mark(&edits, marks[1], 1.0).unwrap();
    assert_eq!(now.text(), "+2,950");
    assert_eq!(
        edits.redimensioned_objects.get(&marks[1]),
        Some(&ReadDimension::Elevation(lower))
    );
    let mut container = persistence::ContainerData::default();
    container.insert_blob(again.encode()).unwrap();
    let file = persistence::save_container(&document.current(), &container).unwrap();
    let reopened = persistence::load(&file).unwrap();
    assert_eq!(reopened.snapshot().underlay(id).unwrap().edits, edits);

    // Written back into its own entity, it reads +2,950.
    let rewritten = write_edited_dxf(&written, DxfImportOptions::new(None), &again, &edits)
        .unwrap()
        .dxf;
    let third = read_dxf_underlay(&rewritten, DxfImportOptions::new(None))
        .unwrap()
        .lines;
    let mark = third
        .elevation_mark(&none, ordinates(&third)[1], 1.0)
        .unwrap();
    assert_eq!(mark.text(), "+2,950");

    document.undo().unwrap();
    let (lines, edits) = drawn(&again, &document, id);
    assert!(edits.redimensioned_objects.is_empty());
    assert_eq!(
        lines.elevation_mark(&edits, marks[1], 1.0).unwrap().text(),
        "+3,150"
    );
}

#[test]
fn an_ordinate_whose_text_is_no_level_or_that_measures_x_is_no_elevation_mark() {
    let ordinate = |text: &str, measurement: f64| ObjectDetail::Dimension {
        dimension_type: 6,
        measurement: Some(measurement),
        text_override: text.to_owned(),
        points_mm: vec![
            (10, [0.0, 0.0]),
            (13, [1000.0, 3150.0]),
            (14, [1500.0, 3275.0]),
        ],
    };
    let style = DimensionStyle::default();
    let level = ElevationMark::from_detail(&ordinate("+3,150", 3150.0), style).unwrap();
    assert_eq!(level.text(), "+3,150");
    let datum_at_level = ElevationMark::from_detail(&ordinate("+5,150", 3150.0), style).unwrap();
    assert!((datum_at_level.datum_level_m - 2.0).abs() < 1e-9);
    assert!(ElevationMark::from_detail(&ordinate("3150", 3150.0), style).is_none());
    assert!(ElevationMark::from_detail(&ordinate("", 3150.0), style).is_none());
    assert!(ElevationMark::from_detail(&ordinate("+1,000", 1000.0), style).is_none());
}
