use super::homag_label::WOODWOP_UNDERSIDE_UP_NOTE;
use super::stock_clip::{rectangle, rectangle_segments};
use super::*;

fn test_stock_geometry(dimensions: PieceDimensions) -> GeneralMachiningGeometry {
    let points = [
        [0.0, 0.0],
        [dimensions.length_mm, 0.0],
        [dimensions.length_mm, dimensions.width_mm],
        [0.0, dimensions.width_mm],
    ];
    GeneralMachiningGeometry::PrismaticStock {
        frame: identity_machining_frame(),
        cross_section: (0..4)
            .map(|i| GeneralMachiningSegment::Line {
                start_mm: points[i],
                end_mm: points[(i + 1) % 4],
            })
            .collect(),
        start_mm: [0.0; 3],
        length_axis: [0.0, 0.0, 1.0],
        length_mm: dimensions.height_mm,
        cross_section_width_mm: dimensions.length_mm,
        cross_section_height_mm: dimensions.width_mm,
    }
}

/// Review 2026-10-31 MF-85: a blank with rounded corners had no production-job
/// frame, so the job refused the part without a reason. Its corner is where its
/// arcs reach, not where they end.
#[test]
fn a_blank_with_rounded_corners_has_a_job_frame_from_its_arcs() {
    // 100 x 60, corners of radius 10, drawn counterclockwise; the left side
    // bulges out past its ends to x = 5 - sqrt(125).
    let arc = |start_mm, end_mm, center_mm, clockwise| GeneralMachiningSegment::CircularArc {
        start_mm,
        end_mm,
        center_mm,
        clockwise,
    };
    let line = |start_mm, end_mm| GeneralMachiningSegment::Line { start_mm, end_mm };
    let cross_section = vec![
        line([10.0, 0.0], [90.0, 0.0]),
        arc([90.0, 0.0], [100.0, 10.0], [90.0, 10.0], false),
        line([100.0, 10.0], [100.0, 50.0]),
        arc([100.0, 50.0], [90.0, 60.0], [90.0, 50.0], false),
        line([90.0, 60.0], [10.0, 60.0]),
        arc([10.0, 60.0], [0.0, 50.0], [10.0, 50.0], false),
        line([0.0, 50.0], [0.0, 40.0]),
        arc([0.0, 40.0], [0.0, 20.0], [5.0, 30.0], false),
        line([0.0, 20.0], [0.0, 10.0]),
        arc([0.0, 10.0], [10.0, 0.0], [10.0, 10.0], false),
    ];
    let minimum = profile_minimum(&cross_section).unwrap();
    assert!(
        (minimum[0] - (5.0 - 125.0_f64.sqrt())).abs() < 1e-9,
        "{minimum:?}"
    );
    assert!(minimum[1].abs() < 1e-9, "{minimum:?}");

    let stock = GeneralMachiningGeometry::PrismaticStock {
        frame: identity_machining_frame(),
        cross_section,
        start_mm: [0.0; 3],
        length_axis: [0.0, 0.0, 1.0],
        length_mm: 18.0,
        cross_section_width_mm: 105.0,
        cross_section_height_mm: 60.0,
    };
    let frame = production::job_stock_frame(&stock).expect("a rounded blank has a job frame");
    assert!(!frame.rectangular);
    assert_eq!(frame.dimensions_mm, [105.0, 60.0, 18.0]);
}

fn blank_at_origin(extents_mm: [f64; 3]) -> StockBlank {
    StockBlank {
        corner_mm: [0.0; 3],
        extents_mm,
    }
}

#[test]
fn a_production_job_refusal_gives_no_machine_file_reason() {
    let row = GeneralBomRow {
        stable_row_id: "row".to_owned(),
        position: 1,
        definition_id: DefinitionId(7),
        source: GeneralBodySource::CanonicalMesh {
            definition_id: DefinitionId(7),
            feature_id: FeatureId(8),
            geometry_digest: "mesh".to_owned(),
        },
        item_kind: GeneralBomItemKind::Manufactured,
        material_key: "oak".to_owned(),
        quantity: 1,
        dimensions: PieceDimensions {
            length_mm: 400.0,
            width_mm: 200.0,
            height_mm: 18.0,
        },
        instances: vec![InstancePath::root(OccurrenceId(9))],
        mirrored: false,
        evidence_class: EvidenceClass::Exact,
        validation_state: ValidationState::Passed,
    };
    let refused = production::row_stock(&row, "Shelf", &[])
        .map(|_| ())
        .unwrap_err();
    // The job refuses a body that is not exact; the machine file's reasons
    // (stock shape, cut reach) and their fixes do not apply to it. Review
    // 2026-11-01 MF-106: it names the part.
    let message = refused.to_string();
    assert!(
        matches!(&refused, GeneralFabricationError::PartJobBlocked { part } if part == "Shelf")
            && message.contains("part \"Shelf\"")
            && !message.contains("reaches outside the stock"),
        "{message}"
    );
    // A part whose geometry is not there to fabricate from is named too.
    let message = GeneralFabricationError::UnsupportedOrUnavailableGeometry
        .at_part("Shelf")
        .to_string();
    assert!(message.contains("part \"Shelf\""), "{message}");
}

#[test]
fn btlx_numeric_values_follow_supported_xsd_ranges() {
    assert_eq!(btlx_component_identifiers(1, 0), Some((1, 1)));
    assert_eq!(
        btlx_component_identifiers(i32::MAX as usize, 0),
        Some((i32::MAX, 1))
    );
    assert_eq!(btlx_component_identifiers(i32::MAX as usize + 1, 0), None);
    let last_index = u32::MAX as usize - 1;
    assert_eq!(
        btlx_component_identifiers(1, last_index),
        Some((1, u32::MAX))
    );
    assert_eq!(btlx_component_identifiers(1, last_index + 1), None);
    assert_eq!(
        format_btlx_positive_number(1.0e-9),
        Some("0.000000001".to_owned())
    );
    assert_eq!(format_btlx_positive_number(1.0e-10), None);
    assert_eq!(format_btlx_positive_number(f64::NAN), None);
    assert_eq!(format_btlx_positive_number(f64::INFINITY), None);
}

#[test]
fn btlx_stock_dimensions_require_a_closed_axis_aligned_rectangle() {
    let valid = test_stock_geometry(PieceDimensions {
        length_mm: 100.0,
        width_mm: 50.0,
        height_mm: 1000.0,
    });
    assert_eq!(
        rectangular_stock(&valid),
        Some(blank_at_origin([100.0, 50.0, 1000.0]))
    );

    let mut translated = valid.clone();
    let GeneralMachiningGeometry::PrismaticStock { start_mm, .. } = &mut translated else {
        unreachable!()
    };
    *start_mm = [10.0, 0.0, 0.0];
    assert_eq!(
        rectangular_stock(&translated),
        Some(StockBlank {
            corner_mm: [10.0, 0.0, 0.0],
            extents_mm: [100.0, 50.0, 1000.0],
        })
    );

    // A quarter turn about z: the profile's x runs along y, its y along -x.
    let mut rotated = valid.clone();
    let GeneralMachiningGeometry::PrismaticStock { frame, .. } = &mut rotated else {
        unreachable!()
    };
    frame.x_axis = [0.0, 1.0, 0.0];
    frame.y_axis = [-1.0, 0.0, 0.0];
    assert_eq!(
        rectangular_stock(&rotated),
        Some(StockBlank {
            corner_mm: [-50.0, 0.0, 0.0],
            extents_mm: [50.0, 100.0, 1000.0],
        })
    );

    let mut oblique = valid.clone();
    let GeneralMachiningGeometry::PrismaticStock { frame, .. } = &mut oblique else {
        unreachable!()
    };
    let half = std::f64::consts::FRAC_1_SQRT_2;
    frame.x_axis = [half, half, 0.0];
    frame.y_axis = [-half, half, 0.0];
    assert_eq!(rectangular_stock(&oblique), None);

    let mut open = valid.clone();
    let GeneralMachiningGeometry::PrismaticStock { cross_section, .. } = &mut open else {
        unreachable!()
    };
    let GeneralMachiningSegment::Line { end_mm, .. } = &mut cross_section[3] else {
        unreachable!()
    };
    *end_mm = [1.0, 0.0];
    assert_eq!(rectangular_stock(&open), None);

    let mut diagonal = valid;
    let GeneralMachiningGeometry::PrismaticStock { cross_section, .. } = &mut diagonal else {
        unreachable!()
    };
    let GeneralMachiningSegment::Line { end_mm, .. } = &mut cross_section[0] else {
        unreachable!()
    };
    *end_mm = [100.0, 1.0];
    assert_eq!(rectangular_stock(&diagonal), None);
}

/// The stock of the box `corner_mm` .. `corner_mm + extents_mm` drawn on the
/// plane with axes `x_axis`, `y_axis` (unit definition axes, either way) and
/// extruded along `length_axis` from a sketch origin at the definition origin.
fn box_stock(
    corner_mm: [f64; 3],
    extents_mm: [f64; 3],
    x_axis: [f64; 3],
    y_axis: [f64; 3],
    length_axis: [f64; 3],
) -> GeneralMachiningGeometry {
    // Where the box spans along a unit axis, as a range of that axis.
    let span = |axis: [f64; 3]| {
        let index = axis.iter().position(|value| *value != 0.0).unwrap();
        let ends =
            [corner_mm[index], corner_mm[index] + extents_mm[index]].map(|end| end * axis[index]);
        (ends[0].min(ends[1]), extents_mm[index])
    };
    let ((u, width), (v, height), (start, length)) =
        (span(x_axis), span(y_axis), span(length_axis));
    let points = [
        [u, v],
        [u + width, v],
        [u + width, v + height],
        [u, v + height],
    ];
    GeneralMachiningGeometry::PrismaticStock {
        frame: GeneralMachiningFrame {
            origin_mm: [0.0; 3],
            x_axis,
            y_axis,
            normal: cross(x_axis, y_axis),
        },
        cross_section: (0..4)
            .map(|i| GeneralMachiningSegment::Line {
                start_mm: points[i],
                end_mm: points[(i + 1) % 4],
            })
            .collect(),
        start_mm: length_axis.map(|value| value * start),
        length_axis,
        length_mm: length,
        cross_section_width_mm: width,
        cross_section_height_mm: height,
    }
}

#[test]
fn a_box_extruded_from_any_face_is_the_same_btlx_and_woodwop_stock() {
    use production::job_stock_frame;
    let unit = |axis: usize, sign: f64| {
        let mut vector = [0.0; 3];
        vector[axis] = sign;
        vector
    };
    let corner = [-200.0, 30.0, 5.0];
    for extents in [
        [600.0, 400.0, 19.0],
        [400.0, 400.0, 19.0],
        [19.0, 400.0, 600.0],
    ] {
        let flat = box_stock(corner, extents, unit(0, 1.0), unit(1, 1.0), unit(2, 1.0));
        let expected = StockBlank {
            corner_mm: corner,
            extents_mm: extents,
        };
        let woodwop = woodwop_stock_frame(&flat).unwrap();
        let job = job_stock_frame(&flat).unwrap();
        let mut faces = 0;
        for normal_axis in 0..3 {
            for normal_sign in [-1.0, 1.0] {
                for x_sign in [-1.0, 1.0] {
                    let normal = unit(normal_axis, normal_sign);
                    let x_axis = unit((normal_axis + 1) % 3, x_sign);
                    let y_axis = cross(normal, x_axis);
                    for length_axis in [normal, normal.map(|value| -value)] {
                        let case = format!(
                            "{extents:?}, x {x_axis:?}, y {y_axis:?}, along {length_axis:?}"
                        );
                        let stock = box_stock(corner, extents, x_axis, y_axis, length_axis);
                        assert_eq!(rectangular_stock(&stock), Some(expected), "{case}");
                        assert_eq!(woodwop_stock_frame(&stock), Some(woodwop), "{case}");
                        let frame = job_stock_frame(&stock).unwrap();
                        assert_eq!(frame.dimensions_mm, woodwop.dimensions_mm, "{case}");
                        assert!(frame.rectangular, "{case}");
                        // The job lays the blank as woodWOP does, each axis
                        // along the same definition axis.
                        for (axis, definition_axis) in
                            frame.axes.iter().zip(woodwop.definition_axes)
                        {
                            assert_eq!(
                                axis[definition_axis].abs(),
                                1.0,
                                "{case}: job axes {:?}",
                                frame.axes
                            );
                        }
                        if extents[0] != extents[1] {
                            assert_eq!(frame, job, "{case}");
                        }
                        faces += 1;
                    }
                }
            }
        }
        assert_eq!(faces, 24);
    }
}

#[test]
fn a_profile_centred_on_its_axis_is_machined_from_its_minimum_corner() {
    // A 60 x 140 x 2000 member with its profile centred on the definition axis,
    // (-30, -70) .. (30, 70). Holes 30 mm deep into the top face (y = 70) and
    // into the bottom face (y = -70), both 1000 mm along the member.
    let points = [[-30.0, -70.0], [30.0, -70.0], [30.0, 70.0], [-30.0, 70.0]];
    let stock = GeneralMachiningGeometry::PrismaticStock {
        frame: identity_machining_frame(),
        cross_section: (0..4)
            .map(|i| GeneralMachiningSegment::Line {
                start_mm: points[i],
                end_mm: points[(i + 1) % 4],
            })
            .collect(),
        start_mm: [0.0; 3],
        length_axis: [0.0, 0.0, 1.0],
        length_mm: 2000.0,
        cross_section_width_mm: 60.0,
        cross_section_height_mm: 140.0,
    };
    let blank = rectangular_stock(&stock).unwrap();
    let drill = |y: f64, normal_y: f64| GeneralMachiningGeometry::CircularDrill {
        frame: GeneralMachiningFrame {
            origin_mm: [0.0, y, 1000.0],
            x_axis: [0.0, 0.0, 1.0],
            y_axis: [normal_y, 0.0, 0.0],
            normal: [0.0, normal_y, 0.0],
        },
        center_mm: [0.0, 0.0],
        diameter_mm: 10.0,
        through: false,
        start_mm: 0.0,
        end_mm: 30.0,
    };
    let (top, bottom) = (drill(70.0, -1.0), drill(-70.0, 1.0));

    // BTLx part coordinates: X along the length, Y across the 60 mm width,
    // Z up the 140 mm height, all from the blank's corner.
    assert_eq!(
        btlx_drilling(&top, blank).unwrap().reference_point_mm,
        [1000.0, 30.0, 140.0]
    );
    assert_eq!(
        btlx_drilling(&bottom, blank).unwrap().reference_point_mm,
        [1000.0, 30.0, 0.0]
    );

    // woodWOP: machine X, Y, Z = definition z, y, x (odd order, so Y runs from
    // the far edge). The top hole enters at machine Y = 0, the bottom one at 140.
    let woodwop = woodwop_stock_frame(&stock).unwrap();
    assert!(
        woodwop_drilling_macro(&top, woodwop)
            .unwrap()
            .starts_with("<103 \\BohrHoriz\\\nXA=\"1000\"\nYA=\"0\"\nZA=\"30\"\nBM=\"YP\"\n")
    );
    assert!(
        woodwop_drilling_macro(&bottom, woodwop)
            .unwrap()
            .starts_with("<103 \\BohrHoriz\\\nXA=\"1000\"\nYA=\"140\"\nZA=\"30\"\nBM=\"YM\"\n")
    );
}

#[test]
fn a_boolean_tool_opening_only_the_far_face_is_machined_from_that_face() {
    let cube = &box_corners([[0.0; 3], [10.0; 3]]);
    let tool = |start_mm, end_mm| GeneralMachiningGeometry::ProfileCut {
        frame: identity_machining_frame(),
        segments: vec![GeneralMachiningSegment::Line {
            start_mm: [8.0, 0.0],
            end_mm: [10.0, 0.0],
        }],
        start_mm,
        end_mm,
    };
    // From z = 5 to 15 on a 10 mm cube: a 5 mm deep cut from the top face.
    let GeneralMachiningGeometry::ProfileCut {
        frame,
        start_mm,
        end_mm,
        ..
    } = within_stock(tool(5.0, 15.0), cube).unwrap()
    else {
        unreachable!()
    };
    assert_eq!(frame.normal, [0.0, 0.0, -1.0]);
    assert_eq!(frame.origin_mm[2] + frame.normal[2] * start_mm, 10.0);
    assert_eq!(end_mm - start_mm, 5.0);
    // Through from both sides: clipped to the cube, entered at its start.
    assert_eq!(within_stock(tool(-5.0, 15.0), cube), Some(tool(0.0, 10.0)));
    // A tool beside the cube removes nothing there.
    assert_eq!(within_stock(tool(12.0, 20.0), cube), None);
    // From z = 3 to 7: open only to the side at x = 10 (review MF-N4). Entered
    // from z = 3 inside the cube, the cutter would pass through material that
    // stays, so the cut is refused, never written from an inner plane.
    assert_eq!(within_stock(tool(3.0, 7.0), cube), None);
}

/// Review MF-N4: a rectangular pocket open only to the side x = 10 (profile
/// x 8..12, y 2..6, from z = 3 to 7) is machined from that side face, 2 mm
/// deep; the same rectangle inside the cube is a cavity and is refused.
#[test]
fn a_rectangular_cut_open_only_to_a_side_is_machined_from_that_side() {
    let cube = &box_corners([[0.0; 3], [10.0; 3]]);
    let pocket = |[x0, y0]: [f64; 2], [x1, y1]: [f64; 2]| GeneralMachiningGeometry::ProfileCut {
        frame: identity_machining_frame(),
        segments: rectangle_segments([x0, y0], [x1, y1]),
        start_mm: 3.0,
        end_mm: 7.0,
    };
    let GeneralMachiningGeometry::ProfileCut {
        frame,
        segments,
        start_mm,
        end_mm,
    } = within_stock(pocket([8.0, 2.0], [12.0, 6.0]), cube).unwrap()
    else {
        unreachable!()
    };
    assert_eq!(frame.normal, [-1.0, 0.0, 0.0]);
    assert_eq!(frame.origin_mm[0] + frame.normal[0] * start_mm, 10.0);
    assert_eq!(end_mm - start_mm, 2.0);
    // The profile now spans y 2..6 and z 3..7 (y flipped for the turned frame).
    let [low, high] = rectangle(&segments).unwrap();
    assert_eq!((high[0] - low[0], high[1] - low[1]), (4.0, 4.0));
    assert_eq!(within_stock(pocket([4.0, 4.0], [6.0, 6.0]), cube), None);
}

#[test]
fn woodwop_frame_of_an_odd_axis_order_stays_right_handed() {
    // A cabinet side 19 x 400 x 600: machine X, Y, Z = definition z, y, x,
    // an odd permutation, so machine Y must run from the far edge.
    let side = woodwop_stock_frame(&test_stock_geometry(PieceDimensions {
        length_mm: 19.0,
        width_mm: 400.0,
        height_mm: 600.0,
    }))
    .unwrap();
    assert_eq!(side.definition_axes, [2, 1, 0]);
    assert!(side.reversed_y);
    let drill = GeneralMachiningGeometry::CircularDrill {
        frame: GeneralMachiningFrame {
            origin_mm: [9.5, 0.0, 100.0],
            x_axis: [0.0, 0.0, 1.0],
            y_axis: [1.0, 0.0, 0.0],
            normal: [0.0, 1.0, 0.0],
        },
        center_mm: [0.0, 0.0],
        diameter_mm: 8.0,
        through: false,
        start_mm: 0.0,
        end_mm: 30.0,
    };
    assert!(
        woodwop_drilling_macro(&drill, side)
            .unwrap()
            .starts_with("<103 \\BohrHoriz\\\nXA=\"100\"\nYA=\"400\"\nZA=\"9.5\"\nBM=\"YM\"\n")
    );
    // Every definition-to-machine map is a proper rotation plus translation.
    for dimensions in [
        [100.0, 50.0, 1000.0],
        [19.0, 400.0, 600.0],
        [600.0, 19.0, 400.0],
    ] {
        let frame = woodwop_stock_frame(&test_stock_geometry(PieceDimensions {
            length_mm: dimensions[0],
            width_mm: dimensions[1],
            height_mm: dimensions[2],
        }))
        .unwrap();
        let axes = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
            .map(|axis| woodwop_direction(axis, frame));
        assert_eq!(
            ketchup_geometry::linalg::Mat3::from_columns(axes).determinant(),
            1.0,
            "{dimensions:?}"
        );
    }
}

/// A blank drawn lying down has its length along x or y in the bill of
/// materials as in BTLx, the cross-section in cyclic order after it (MF-9).
#[test]
fn bom_stock_length_follows_the_btlx_length_axis() {
    let stock = |length_mm, width_mm, height_mm| {
        PieceDimensions {
            length_mm,
            width_mm,
            height_mm,
        }
        .stock_mm()
    };
    assert_eq!(stock(60.0, 140.0, 3000.0), [3000.0, 60.0, 140.0]);
    assert_eq!(stock(3000.0, 60.0, 140.0), [3000.0, 60.0, 140.0]);
    assert_eq!(stock(60.0, 3000.0, 140.0), [3000.0, 140.0, 60.0]);
    for extents in [[60.0, 140.0, 3000.0], [60.0, 3000.0, 140.0]] {
        let blank = StockBlank {
            corner_mm: [0.0; 3],
            extents_mm: extents,
        };
        assert_eq!(
            btlx_part_coordinate(blank, extents),
            stock(extents[0], extents[1], extents[2])
        );
    }
}

#[test]
fn woodwop_drilling_maps_horizontal_and_top_vertical_axes_and_rejects_unsafe_axes() {
    let beam_stock = woodwop_stock_frame(&test_stock_geometry(PieceDimensions {
        length_mm: 100.0,
        width_mm: 50.0,
        height_mm: 1000.0,
    }))
    .unwrap();
    assert_eq!(beam_stock.definition_axes, [2, 0, 1]);
    assert_eq!(beam_stock.dimensions_mm, [1000.0, 100.0, 50.0]);
    let horizontal = GeneralMachiningGeometry::CircularDrill {
        frame: identity_machining_frame(),
        center_mm: [50.0, 25.0],
        diameter_mm: 10.0,
        through: false,
        start_mm: 0.0,
        end_mm: 50.0,
    };
    let horizontal_macro = woodwop_drilling_macro(&horizontal, beam_stock).unwrap();
    assert!(horizontal_macro.starts_with(
        "<103 \\BohrHoriz\\\nXA=\"0\"\nYA=\"50\"\nZA=\"25\"\nBM=\"XP\"\nTI=\"50\"\nDU=\"10\"\n"
    ));

    let panel_stock = woodwop_stock_frame(&test_stock_geometry(PieceDimensions {
        length_mm: 600.0,
        width_mm: 400.0,
        height_mm: 19.0,
    }))
    .unwrap();
    assert_eq!(panel_stock.definition_axes, [0, 1, 2]);
    assert_eq!(panel_stock.dimensions_mm, [600.0, 400.0, 19.0]);
    let vertical = GeneralMachiningGeometry::CircularDrill {
        frame: GeneralMachiningFrame {
            origin_mm: [0.0, 0.0, 19.0],
            x_axis: [0.0, 1.0, 0.0],
            y_axis: [1.0, 0.0, 0.0],
            normal: [0.0, 0.0, -1.0],
        },
        center_mm: [25.0, 50.0],
        diameter_mm: 5.0,
        through: false,
        start_mm: 0.0,
        end_mm: 12.0,
    };
    let vertical_macro = woodwop_drilling_macro(&vertical, panel_stock).unwrap();
    assert!(
        vertical_macro.starts_with(
            "<102 \\BohrVert\\\nXA=\"50\"\nYA=\"25\"\nBM=\"LS\"\nTI=\"12\"\nDU=\"5\"\n"
        )
    );
    let mut through = vertical.clone();
    let GeneralMachiningGeometry::CircularDrill { end_mm, .. } = &mut through else {
        unreachable!()
    };
    *end_mm = 19.0;
    assert_eq!(woodwop_drilling_macro(&through, panel_stock), None);

    let root_half = 0.5_f64.sqrt();
    let angled = GeneralMachiningGeometry::CircularDrill {
        frame: GeneralMachiningFrame {
            origin_mm: [0.0, 0.0, 0.0],
            x_axis: [1.0, 0.0, 0.0],
            y_axis: [0.0, root_half, root_half],
            normal: [0.0, -root_half, root_half],
        },
        center_mm: [25.0, 25.0],
        diameter_mm: 5.0,
        through: false,
        start_mm: 0.0,
        end_mm: 12.0,
    };
    assert_eq!(woodwop_drilling_macro(&angled, panel_stock), None);

    let from_below = GeneralMachiningGeometry::CircularDrill {
        frame: identity_machining_frame(),
        center_mm: [50.0, 25.0],
        diameter_mm: 5.0,
        through: false,
        start_mm: 0.0,
        end_mm: 12.0,
    };
    assert_eq!(woodwop_drilling_macro(&from_below, panel_stock), None);
}

#[test]
fn woodwop_vertical_pocket_requires_top_rectangular_geometry_and_explicit_tool() {
    let stock = woodwop_stock_frame(&test_stock_geometry(PieceDimensions {
        length_mm: 600.0,
        width_mm: 400.0,
        height_mm: 19.0,
    }))
    .unwrap();
    let pocket = GeneralMachiningGeometry::ProfileCut {
        frame: GeneralMachiningFrame {
            origin_mm: [0.0, 0.0, 19.0],
            x_axis: [0.0, 1.0, 0.0],
            y_axis: [1.0, 0.0, 0.0],
            normal: [0.0, 0.0, -1.0],
        },
        segments: vec![
            GeneralMachiningSegment::Line {
                start_mm: [100.0, 200.0],
                end_mm: [140.0, 200.0],
            },
            GeneralMachiningSegment::Line {
                start_mm: [140.0, 200.0],
                end_mm: [140.0, 260.0],
            },
            GeneralMachiningSegment::Line {
                start_mm: [140.0, 260.0],
                end_mm: [100.0, 260.0],
            },
            GeneralMachiningSegment::Line {
                start_mm: [100.0, 260.0],
                end_mm: [100.0, 200.0],
            },
        ],
        start_mm: 0.0,
        end_mm: 12.0,
    };

    let macro_text = woodwop_vertical_pocket_macro(&pocket, stock, 101).unwrap();
    assert!(macro_text.starts_with(
        "<112 \\Tasche\\\nXA=\"230\"\nYA=\"120\"\nLA=\"60\"\nBR=\"40\"\nRD=\"0\"\nWI=\"0\"\nTI=\"12\"\n"
    ));
    assert!(macro_text.contains("T_=\"101\"\nF_=\"STANDARD\"\n"));
    assert_eq!(woodwop_vertical_pocket_macro(&pocket, stock, 0), None);

    let mut through = pocket.clone();
    let GeneralMachiningGeometry::ProfileCut { end_mm, .. } = &mut through else {
        unreachable!()
    };
    *end_mm = 19.0;
    assert_eq!(woodwop_vertical_pocket_macro(&through, stock, 101), None);

    let mut open = pocket;
    let GeneralMachiningGeometry::ProfileCut { segments, .. } = &mut open else {
        unreachable!()
    };
    let GeneralMachiningSegment::Line { end_mm, .. } = &mut segments[3] else {
        unreachable!()
    };
    *end_mm = [110.0, 200.0];
    assert_eq!(woodwop_vertical_pocket_macro(&open, stock, 101), None);
}

/// Review 2026-11-08 MF-140: one program drills every copy of a part, so the
/// copies' pin holes must lie alike in their own frames, in any order.
#[test]
fn copies_are_drilled_alike_only_with_the_same_pin_holes() {
    let hole = |copy: u64, x: f64| PinHole {
        stable_hole_id: format!("pin-1/{copy}/{x}"),
        instance_path: InstancePath::root(OccurrenceId(copy)),
        entry_local_mm: [x, 20.0, 19.0],
        inward_unit_local: [0.0, 0.0, -1.0],
        diameter_mm: 8.0,
        depth_mm: 16.0,
        shared_center_world_mm: [x, 20.0, 19.0],
    };
    let (a, b) = (
        [hole(1, 50.0), hole(1, 80.0)],
        [hole(2, 80.0), hole(2, 50.0)],
    );
    fn refs(holes: &[PinHole]) -> Vec<&PinHole> {
        holes.iter().collect()
    }
    assert!(same_pin_holes(&refs(&a), &refs(&b)));
    assert!(!same_pin_holes(&refs(&a), &refs(&b[..1])));
    let deeper = [
        hole(2, 50.0),
        PinHole {
            depth_mm: 20.0,
            ..hole(2, 80.0)
        },
    ];
    assert!(!same_pin_holes(&refs(&a), &refs(&deeper)));
    assert!(!same_pin_holes(
        &refs(&a),
        &refs(&[hole(2, 50.0), hole(2, 110.0)])
    ));
}

#[test]
fn homag_pin_macro_and_code128_label_share_the_machine_program_identity() {
    let stock = woodwop_stock_frame(&test_stock_geometry(PieceDimensions {
        length_mm: 600.0,
        width_mm: 400.0,
        height_mm: 19.0,
    }))
    .unwrap();
    let hole = PinHole {
        stable_hole_id: "pin-7/0/first".to_owned(),
        instance_path: InstancePath::root(OccurrenceId(1)),
        entry_local_mm: [50.0, 20.0, 19.0],
        inward_unit_local: [0.0, 0.0, -1.0],
        diameter_mm: 8.0,
        depth_mm: 16.0,
        shared_center_world_mm: [50.0, 20.0, 19.0],
    };
    let drilling = woodwop_pin_macro(&hole, stock).unwrap();
    assert!(
        drilling.starts_with(
            "<102 \\BohrVert\\\nXA=\"50\"\nYA=\"20\"\nBM=\"LS\"\nTI=\"16\"\nDU=\"8\"\n"
        )
    );
    let program = woodwop_part::WoodwopProgram {
        frame: stock,
        contours: String::new(),
        macros: vec![drilling],
    };
    let mpr = woodwop_mpr_output(&program).unwrap();
    let mpr = String::from_utf8(mpr).unwrap();
    assert_eq!(mpr.matches("\\BohrVert\\").count(), 1);
    // woodWOP reads a program with bare LF line ends as an empty part.
    assert!(!mpr.replace("\r\n", "").contains('\n'), "{mpr:?}");
    assert!(mpr.starts_with("[H\r\nVERSION=\"4.0\"\r\n") && mpr.ends_with("\r\n!\r\n"));

    let label = homag_code128_svg("ABCDEF123456", &[]).unwrap();
    let label_again = homag_code128_svg("ABCDEF123456", &[]).unwrap();
    assert_eq!(label, label_again);
    let label = String::from_utf8(label).unwrap();
    assert!(label.contains(HOMAG_CODE128_LABEL_V1));
    assert!(label.contains(">ABCDEF123456</text>"));
    assert!(label.contains("aria-label=\"HOMAG program ABCDEF123456\""));
    assert!(!label.contains("underside"));
    // A part laid underside up: its label, not its program, says so.
    let notes = [
        WOODWOP_UNDERSIDE_UP_NOTE.to_owned(),
        "back edge at Y=0".to_owned(),
    ];
    let turned = String::from_utf8(homag_code128_svg("ABCDEF123456", &notes).unwrap()).unwrap();
    assert!(
        turned.contains(&format!(">{WOODWOP_UNDERSIDE_UP_NOTE}</text>")),
        "{turned}"
    );
    // A short note keeps its size; each note has a line of its own.
    assert!(
        turned.contains("y=\"96\" text-anchor=\"middle\" font-family=\"monospace\" font-size=\"6\">back edge at Y=0</text>"),
        "{turned}"
    );
    assert!(turned.contains(">ABCDEF123456</text>"), "{turned}");
    assert!(homag_code128_svg("SHORT", &[]).is_none());
    assert!(homag_code128_svg("12345678901!", &[]).is_none());
}

/// Capability review run 1592 (#2706): every program carried a free-text
/// `\ketchup...\` line in its header, and a part laid underside up a
/// `\turned over...\` line. None of the 15 programs JAF Holz loaded into
/// woodWOP and machined the studio table with has such a line; their header
/// goes from `_BSZ` straight to the contours or the workpiece macro.
#[test]
fn a_woodwop_program_header_holds_only_what_jaf_holz_loaded() {
    let stock = woodwop_stock_frame(&test_stock_geometry(PieceDimensions {
        length_mm: 600.0,
        width_mm: 400.0,
        height_mm: 19.0,
    }))
    .unwrap();
    for turned_over in [false, true] {
        let program = woodwop_part::WoodwopProgram {
            frame: WoodwopStockFrame {
                turned_over,
                ..stock
            },
            contours: String::new(),
            macros: Vec::new(),
        };
        let mpr = woodwop_mpr_output(&program).unwrap();
        let mpr = String::from_utf8(mpr).unwrap();
        assert!(
            mpr.starts_with(
                "[H\r\nVERSION=\"4.0\"\r\nOP=\"1\"\r\nINCH=\"0\"\r\nMAT=\"HOMAG\"\r\n\
                 _BSX=600\r\n_BSY=400\r\n_BSZ=19\r\n<100 \\WerkStck\\\r\n"
            ),
            "turned over {turned_over}:\n{mpr}"
        );
        assert!(
            !mpr.lines().any(|line| line.starts_with('\\')),
            "turned over {turned_over}:\n{mpr}"
        );
    }
}

/// Review 2026-11-06 P3: a value out of what the file writes was refused naming
/// neither the value nor what the file writes.
#[test]
fn a_value_out_of_range_is_refused_with_the_value_and_the_limit() {
    let refused = GeneralFabricationError::positive_length("the length of a part", 1e-12)
        .unwrap_err()
        .to_string();
    for named in [
        "the length of a part",
        "0.000000000001 mm",
        "more than 0 mm",
    ] {
        assert!(refused.contains(named), "{named}: {refused}");
    }
    let stock = woodwop_stock_frame(&test_stock_geometry(PieceDimensions {
        length_mm: 600.0,
        width_mm: 400.0,
        height_mm: 19.0,
    }))
    .unwrap();
    let program = woodwop_part::WoodwopProgram {
        frame: stock,
        contours: String::new(),
        macros: vec!["\\Kúpeľ\\\n".to_owned()],
    };
    let refused = woodwop_mpr_output(&program).unwrap_err().to_string();
    for named in ["\"ú\"", "plain ASCII"] {
        assert!(refused.contains(named), "{named}: {refused}");
    }
    // Review 2026-11-06 r23 P3: nor the part, of the many in a file.
    let refused = GeneralFabricationError::positive_length("the width of a part", 0.0)
        .unwrap_err()
        .at_part("Shelf")
        .at_part("Door")
        .to_string();
    assert!(
        refused.contains("in part \"Shelf\", the width of a part is 0 mm"),
        "{refused}"
    );
}

/// Review 2026-11-06 MF-181: a round cut is drilled only by a drill as large as
/// it, the Ø35 hole of a tap by a Ø40 drill, not the Ø450 opening of a sink;
/// a drilling larger than the largest drill is milled as its two half arcs.
#[test]
fn a_round_cut_is_drilled_only_by_a_drill_as_large() {
    let round_cut = |diameter_mm: f64| GeneralMachiningGeometry::ProfileCut {
        frame: identity_machining_frame(),
        segments: machining_segments(&openings::half_arcs(
            [300.0_f64.to_bits(), 300.0_f64.to_bits()],
            (diameter_mm / 2.0).to_bits(),
        ))
        .unwrap(),
        start_mm: 0.0,
        end_mm: 38.0,
    };
    let drilled = |machining: &GeneralMachiningGeometry, largest_drill_mm| match openings::as_tooled(
        machining,
        largest_drill_mm,
    ) {
        Some(GeneralMachiningGeometry::CircularDrill { diameter_mm, .. }) => Some(diameter_mm),
        _ => None,
    };
    assert_eq!(drilled(&round_cut(35.0), Some(40.0)), Some(35.0));
    assert_eq!(drilled(&round_cut(450.0), Some(40.0)), None);
    assert_eq!(drilled(&round_cut(35.0), None), None);
    let tap = openings::as_tooled(&round_cut(35.0), Some(40.0)).unwrap();
    assert!(matches!(
        openings::as_tooled(&tap, Some(20.0)),
        Some(GeneralMachiningGeometry::ProfileCut { ref segments, .. }) if segments.len() == 2
    ));
    assert_eq!(openings::as_tooled(&tap, Some(40.0)), None);
    // Review 2026-11-07 P3: a hole as large as the drill but for rounding was
    // milled.
    assert!(
        drilled(&round_cut(35.0 + 1e-9), Some(35.0))
            .is_some_and(|diameter_mm| (diameter_mm - 35.0).abs() < 1e-8)
    );
    let rounded_tap = openings::as_tooled(&round_cut(35.0 + 1e-9), Some(40.0)).unwrap();
    assert_eq!(openings::as_tooled(&rounded_tap, Some(35.0)), None);
    assert!(drilled(&round_cut(35.1), Some(35.0)).is_none());
    // Review 2026-11-08 MF-240: a round hole cut through all was drilled at
    // any size, Ø40 and Ø450 alike, past the largest drill.
    let through = |diameter_mm: f64| GeneralMachiningGeometry::CircularDrill {
        frame: identity_machining_frame(),
        center_mm: [300.0, 300.0],
        diameter_mm,
        through: true,
        start_mm: 0.0,
        end_mm: 38.0,
    };
    for diameter_mm in [40.0, 450.0] {
        let Some(GeneralMachiningGeometry::ProfileCut {
            segments,
            start_mm,
            end_mm,
            ..
        }) = openings::as_tooled(&through(diameter_mm), Some(35.0))
        else {
            panic!("a through Ø{diameter_mm} hole past a Ø35 drill is not milled");
        };
        assert_eq!((segments.len(), start_mm, end_mm), (2, 0.0, 38.0));
        assert_eq!(
            openings::round_contour(&GeneralMachiningGeometry::ProfileCut {
                frame: identity_machining_frame(),
                segments,
                start_mm,
                end_mm,
            }),
            Some(([300.0, 300.0], diameter_mm))
        );
    }
    assert_eq!(openings::as_tooled(&through(30.0), Some(35.0)), None);
    assert_eq!(openings::as_tooled(&through(450.0), None), None);
}

#[test]
fn btlx_drilling_maps_definition_axes_and_rejects_invalid_geometry() {
    let valid = GeneralMachiningGeometry::CircularDrill {
        frame: identity_machining_frame(),
        center_mm: [50.0, 25.0],
        diameter_mm: 10.0,
        through: false,
        start_mm: 10.0,
        end_mm: 60.0,
    };
    let drilling = btlx_drilling(&valid, blank_at_origin([100.0, 50.0, 1000.0])).unwrap();
    assert_eq!(drilling.reference_point_mm, [10.0, 0.0, 0.0]);
    assert_eq!(drilling.x_vector, [0.0, 1.0, 0.0]);
    assert_eq!(drilling.y_vector, [0.0, 0.0, 1.0]);
    assert_eq!(
        (
            drilling.start_x.as_str(),
            drilling.start_y.as_str(),
            drilling.depth.as_str(),
            drilling.diameter.as_str(),
        ),
        ("50", "25", "50", "10")
    );

    let mut zero_depth = valid.clone();
    let GeneralMachiningGeometry::CircularDrill {
        start_mm, end_mm, ..
    } = &mut zero_depth
    else {
        unreachable!()
    };
    *end_mm = *start_mm;
    assert_eq!(
        btlx_drilling(&zero_depth, blank_at_origin([100.0, 50.0, 1000.0])),
        Err(BtlxDrillRefusal::InvalidGeometry)
    );

    let mut invalid_diameter = valid.clone();
    let GeneralMachiningGeometry::CircularDrill { diameter_mm, .. } = &mut invalid_diameter else {
        unreachable!()
    };
    *diameter_mm = 50_000.000_000_001;
    assert_eq!(
        btlx_drilling(&invalid_diameter, blank_at_origin([100.0, 50.0, 1000.0])),
        Err(BtlxDrillRefusal::BreaksOutThroughSide)
    );

    let mut invalid_center = valid.clone();
    let GeneralMachiningGeometry::CircularDrill { center_mm, .. } = &mut invalid_center else {
        unreachable!()
    };
    *center_mm = [100_000.000_000_001, 25.0];
    assert_eq!(
        btlx_drilling(&invalid_center, blank_at_origin([100.0, 50.0, 1000.0])),
        Err(BtlxDrillRefusal::AxisOutsideStock)
    );

    let mut invalid_frame = valid;
    let GeneralMachiningGeometry::CircularDrill { frame, .. } = &mut invalid_frame else {
        unreachable!()
    };
    frame.x_axis = [2.0, 0.0, 0.0];
    assert_eq!(
        btlx_drilling(&invalid_frame, blank_at_origin([100.0, 50.0, 1000.0])),
        Err(BtlxDrillRefusal::InvalidGeometry)
    );
}

/// Review 2026-10-21 P3 (manufacturing): only the drill axis was checked
/// against the stock, so a hole whose wall breaks out through a side face was
/// written to BTLx as if it stayed inside, blind or through; and every refused
/// hole was told as a generic blocked part.
#[test]
fn a_hole_breaking_out_through_a_side_is_refused_by_name() {
    let blank = blank_at_origin([60.0, 140.0, 18.0]);
    let hole = |center_x: f64, through: bool| GeneralMachiningGeometry::CircularDrill {
        frame: identity_machining_frame(),
        center_mm: [center_x, 70.0],
        diameter_mm: 8.0,
        through,
        start_mm: 0.0,
        end_mm: if through { 18.0 } else { 10.0 },
    };
    for through in [false, true] {
        assert!(
            btlx_drilling(&hole(4.0, through), blank).is_ok(),
            "{through}"
        );
        assert_eq!(
            btlx_drilling(&hole(2.0, through), blank),
            Err(BtlxDrillRefusal::BreaksOutThroughSide),
            "{through}"
        );
    }
    let error = GeneralFabricationError::BtlxDrillingRefused {
        part: "rafter".to_owned(),
        reason: BtlxDrillRefusal::BreaksOutThroughSide,
    }
    .to_string();
    assert!(
        error.contains("\"rafter\"") && error.contains("side face"),
        "{error}"
    );
}

#[test]
fn btlx_blind_depth_uses_entry_and_direction_in_stock_coordinates() {
    // X-directed drilling must use the 100 mm stock extent, not its 18 mm
    // thickness. A shifted entry has only the remaining stock available.
    let mut drill = GeneralMachiningGeometry::CircularDrill {
        frame: GeneralMachiningFrame {
            origin_mm: [0.0, 50.0, 9.0],
            x_axis: [0.0, 1.0, 0.0],
            y_axis: [0.0, 0.0, 1.0],
            normal: [1.0, 0.0, 0.0],
        },
        center_mm: [0.0, 0.0],
        diameter_mm: 8.0,
        through: false,
        start_mm: 0.0,
        end_mm: 50.0,
    };
    let dimensions = blank_at_origin([100.0, 100.0, 18.0]);
    let blind = btlx_drilling(&drill, dimensions).unwrap();
    assert_eq!((blind.depth.as_str(), blind.depth_limited), ("50", true));
    // A hole that reaches the far face is drilled through the 100 mm the axis
    // runs in the stock, however far past it the cut goes (review 2026-10-19
    // MF-17), and a through-all cutter's padding never becomes the depth.
    for (depth, through) in [(100.0, false), (122.0, false), (1000.0, true)] {
        let GeneralMachiningGeometry::CircularDrill {
            start_mm,
            end_mm,
            through: drilled_through,
            ..
        } = &mut drill
        else {
            panic!("expected drill")
        };
        *start_mm = if through { -500.0 } else { 0.0 };
        *end_mm = depth;
        *drilled_through = through;
        let drilling = btlx_drilling(&drill, dimensions).unwrap();
        assert_eq!(
            (drilling.depth.as_str(), drilling.depth_limited),
            ("100", false)
        );
        assert_eq!(drilling.reference_point_mm, blind.reference_point_mm);
    }
    // A through-all cutter that stops inside the stock is not drilled through.
    let GeneralMachiningGeometry::CircularDrill { end_mm, .. } = &mut drill else {
        panic!("expected drill")
    };
    *end_mm = 60.0;
    assert!(btlx_drilling(&drill, dimensions).is_err());
    let GeneralMachiningGeometry::CircularDrill { through, .. } = &mut drill else {
        panic!("expected drill")
    };
    *through = false;
    let GeneralMachiningGeometry::CircularDrill {
        start_mm, end_mm, ..
    } = &mut drill
    else {
        panic!("expected drill")
    };
    *start_mm = 75.0;
    *end_mm = 110.0;
    assert!(btlx_drilling(&drill, dimensions).is_err());
    // An angled ray exits the top before traversing the full X extent.
    let GeneralMachiningGeometry::CircularDrill {
        frame,
        start_mm,
        end_mm,
        ..
    } = &mut drill
    else {
        panic!("expected drill")
    };
    let diagonal = std::f64::consts::FRAC_1_SQRT_2;
    frame.y_axis = [-diagonal, 0.0, diagonal];
    frame.normal = [diagonal, 0.0, diagonal];
    *start_mm = 0.0;
    *end_mm = 6.0;
    assert_eq!(btlx_drilling(&drill, dimensions).unwrap().depth, "6");
    let GeneralMachiningGeometry::CircularDrill { end_mm, .. } = &mut drill else {
        panic!("expected drill")
    };
    *end_mm = 10.0;
    assert!(btlx_drilling(&drill, dimensions).is_err());
}

#[test]
fn btlx_free_contour_requires_a_closed_simple_line_arc_profile() {
    let line = |start_mm, end_mm| GeneralMachiningSegment::Line { start_mm, end_mm };
    let valid = GeneralMachiningGeometry::ProfileCut {
        frame: identity_machining_frame(),
        segments: vec![
            line([0.0, 0.0], [20.0, 0.0]),
            line([20.0, 0.0], [20.0, 10.0]),
            line([20.0, 10.0], [0.0, 10.0]),
            line([0.0, 10.0], [0.0, 0.0]),
        ],
        start_mm: 10.0,
        end_mm: 30.0,
    };
    let contour = btlx_free_contour(&valid, blank_at_origin([1000.0; 3])).unwrap();
    assert_eq!(contour.reference_point_mm, [10.0, 0.0, 0.0]);
    assert_eq!(contour.tool_position, "left");
    assert_eq!(contour.start_point, ["0".to_owned(), "0".to_owned()]);
    assert_eq!(contour.depth, "20");

    // Review 2026-11-09 R1109-MF-302: a hole milled through a 60 mm part began
    // 1 mm above it and was 62 deep, the extent of the Boolean cutter.
    let GeneralMachiningGeometry::ProfileCut {
        frame, segments, ..
    } = valid.clone()
    else {
        unreachable!()
    };
    let cut = |start_mm, end_mm| GeneralMachiningGeometry::ProfileCut {
        frame,
        segments: segments.clone(),
        start_mm,
        end_mm,
    };
    let part = blank_at_origin([1000.0, 600.0, 60.0]);
    let through = btlx_free_contour(&cut(-1.0, 61.0), part).unwrap();
    assert_eq!(
        (
            through.reference_point_mm,
            through.depth.as_str(),
            through.depth_bounded
        ),
        ([0.0, 0.0, 0.0], "60", false)
    );
    let entering = btlx_free_contour(&cut(-1.0, 20.0), part).unwrap();
    assert_eq!(
        (
            entering.reference_point_mm,
            entering.depth.as_str(),
            entering.depth_bounded
        ),
        ([0.0, 0.0, 0.0], "20", true)
    );
    assert_eq!(btlx_free_contour(&cut(61.0, 70.0), part), None);

    let clockwise = GeneralMachiningGeometry::ProfileCut {
        frame: identity_machining_frame(),
        segments: vec![
            line([0.0, 0.0], [0.0, 10.0]),
            line([0.0, 10.0], [20.0, 10.0]),
            line([20.0, 10.0], [20.0, 0.0]),
            line([20.0, 0.0], [0.0, 0.0]),
        ],
        start_mm: 0.0,
        end_mm: 20.0,
    };
    assert_eq!(
        btlx_free_contour(&clockwise, blank_at_origin([1000.0; 3]))
            .unwrap()
            .tool_position,
        "right"
    );

    let mut open = valid.clone();
    let GeneralMachiningGeometry::ProfileCut { segments, .. } = &mut open else {
        unreachable!()
    };
    let GeneralMachiningSegment::Line { end_mm, .. } = &mut segments[3] else {
        unreachable!()
    };
    *end_mm = [1.0, 0.0];
    assert_eq!(btlx_free_contour(&open, blank_at_origin([1000.0; 3])), None);

    let irregular = GeneralMachiningGeometry::ProfileCut {
        frame: identity_machining_frame(),
        segments: vec![
            line([0.0, 0.0], [20.0, 0.0]),
            line([20.0, 0.0], [25.0, 5.0]),
            line([25.0, 5.0], [10.0, 15.0]),
            line([10.0, 15.0], [0.0, 10.0]),
            line([0.0, 10.0], [0.0, 0.0]),
        ],
        start_mm: 0.0,
        end_mm: 20.0,
    };
    assert_eq!(
        btlx_free_contour(&irregular, blank_at_origin([1000.0; 3]))
            .unwrap()
            .segments
            .len(),
        5
    );

    let arc_profile = GeneralMachiningGeometry::ProfileCut {
        frame: identity_machining_frame(),
        segments: vec![
            line([10.0, 10.0], [30.0, 10.0]),
            GeneralMachiningSegment::CircularArc {
                start_mm: [30.0, 10.0],
                end_mm: [30.0, 30.0],
                center_mm: [30.0, 20.0],
                clockwise: false,
            },
            line([30.0, 30.0], [10.0, 30.0]),
            line([10.0, 30.0], [10.0, 10.0]),
        ],
        start_mm: 0.0,
        end_mm: 18.0,
    };
    assert!(matches!(
        &btlx_free_contour(&arc_profile, blank_at_origin([1000.0; 3])).unwrap().segments[1],
        BtlxContourSegment::Arc {
            end_point,
            point_on_arc,
        } if end_point == &["30".to_owned(), "30".to_owned()]
            && point_on_arc == &["40".to_owned(), "20".to_owned()]
    ));
    let mut mismatched_arc_radius = arc_profile;
    let GeneralMachiningGeometry::ProfileCut { segments, .. } = &mut mismatched_arc_radius else {
        unreachable!()
    };
    let GeneralMachiningSegment::CircularArc { center_mm, .. } = &mut segments[1] else {
        unreachable!()
    };
    *center_mm = [31.0, 19.0];
    assert_eq!(
        btlx_free_contour(&mismatched_arc_radius, blank_at_origin([1000.0; 3])),
        None
    );

    let self_intersecting = GeneralMachiningGeometry::ProfileCut {
        frame: identity_machining_frame(),
        segments: vec![
            line([0.0, 0.0], [20.0, 20.0]),
            line([20.0, 20.0], [0.0, 20.0]),
            line([0.0, 20.0], [20.0, 0.0]),
            line([20.0, 0.0], [0.0, 0.0]),
        ],
        start_mm: 0.0,
        end_mm: 20.0,
    };
    assert_eq!(
        btlx_free_contour(&self_intersecting, blank_at_origin([1000.0; 3])),
        None
    );

    let collapsed_after_formatting = GeneralMachiningGeometry::ProfileCut {
        frame: identity_machining_frame(),
        segments: vec![
            line([0.0, 0.0], [1.0e-10, 0.0]),
            line([1.0e-10, 0.0], [1.0e-10, 10.0]),
            line([1.0e-10, 10.0], [0.0, 10.0]),
            line([0.0, 10.0], [0.0, 0.0]),
        ],
        start_mm: 0.0,
        end_mm: 20.0,
    };
    assert_eq!(
        btlx_free_contour(&collapsed_after_formatting, blank_at_origin([1000.0; 3])),
        None
    );

    let mut excessive_depth = valid;
    let GeneralMachiningGeometry::ProfileCut { end_mm, .. } = &mut excessive_depth else {
        unreachable!()
    };
    // The cut is clamped to the part, so only a part deeper than the BTLx
    // limit can carry a depth past it.
    *end_mm = 100_009.0;
    assert!(btlx_free_contour(&excessive_depth, blank_at_origin([200_000.0; 3])).is_some());
    let GeneralMachiningGeometry::ProfileCut { end_mm, .. } = &mut excessive_depth else {
        unreachable!()
    };
    *end_mm = 100_011.0;
    assert_eq!(
        btlx_free_contour(&excessive_depth, blank_at_origin([200_000.0; 3])),
        None
    );
}

/// The drawing's SVG arc is the arc BTLx machines, not its complement: its
/// flags match the turn the BTLx points take, a quarter stays a quarter.
#[test]
fn svg_arc_flags_draw_the_arc_btlx_machines() {
    let center = [30.0, 20.0];
    let at = |degrees: f64| {
        let radians = degrees.to_radians();
        [
            center[0] + 10.0 * radians.cos(),
            center[1] + 10.0 * radians.sin(),
        ]
    };
    for (from, to) in [(-90.0, 0.0), (0.0, 90.0), (-90.0, 180.0), (10.0, 200.0)] {
        for clockwise in [false, true] {
            let (start, end) = (at(from), at(to));
            let points = btlx_arc_points(start, end, center, clockwise).unwrap();
            let angle = |point: [f64; 2]| (point[1] - center[1]).atan2(point[0] - center[0]);
            let mut previous = angle(start);
            let mut turn = 0.0;
            for point in points {
                // BTLx steps at most 10°, so each step's turn is its wrapped angle.
                let step = (angle(point) - previous + std::f64::consts::PI)
                    .rem_euclid(std::f64::consts::TAU)
                    - std::f64::consts::PI;
                turn += step;
                previous = angle(point);
            }
            assert_eq!(
                svg_arc_flags(start, end, center, clockwise),
                (turn.abs() > std::f64::consts::PI, turn > 0.0),
                "{from}° to {to}°, clockwise {clockwise}: BTLx turns {turn}"
            );
        }
    }
}

/// The value of `key="…"` in a woodWOP macro.
fn macro_value(text: &str, key: &str) -> Option<f64> {
    let start = text.find(&format!("\n{key}=\""))? + key.len() + 3;
    text[start..].split('"').next()?.parse().ok()
}

/// Review §5 point 6: a hole drilled into each face of a blank whose extents
/// lie along the definition axes in each of the six orders (and with two
/// equal extents) enters at the same definition-local point, in the same
/// direction, in BTLx and woodWOP, and the production job's stock frame maps
/// the woodWOP machine coordinates back to that point.
#[test]
fn btlx_woodwop_and_the_job_frame_place_a_hole_alike_in_every_axis_order() {
    use production::{JobStockFrame, job_stock_frame};
    let unit = |axis: usize, sign: f64| {
        let mut vector = [0.0; 3];
        vector[axis] = sign;
        vector
    };
    let close = |left: [f64; 3], right: [f64; 3]| {
        left.iter()
            .zip(right)
            .all(|(left, right)| (left - right).abs() <= 1e-9)
    };
    let mut woodwop_holes = 0;
    for sizes in [[600.0, 400.0, 19.0], [400.0, 400.0, 19.0]] {
        for order in [
            [0, 1, 2],
            [0, 2, 1],
            [1, 0, 2],
            [1, 2, 0],
            [2, 0, 1],
            [2, 1, 0],
        ] {
            let extents = order.map(|index| sizes[index]);
            let stock = test_stock_geometry(PieceDimensions {
                length_mm: extents[0],
                width_mm: extents[1],
                height_mm: extents[2],
            });
            let blank = rectangular_stock(&stock).unwrap();
            assert_eq!(
                btlx_part_coordinate(blank, blank.extents_mm)[0],
                sizes[0],
                "BTLx length, {extents:?}"
            );
            let woodwop = woodwop_stock_frame(&stock).unwrap();
            let JobStockFrame {
                origin_mm,
                axes,
                dimensions_mm,
                ..
            } = job_stock_frame(&stock).unwrap();
            assert_eq!(dimensions_mm, woodwop.dimensions_mm, "{extents:?}");
            for axis in 0..3 {
                for sign in [-1.0, 1.0] {
                    let case = format!("extents {extents:?}, drilled along {sign} × axis {axis}");
                    // Off the middle of the face, so a turned axis shows.
                    let mut entry: [f64; 3] = std::array::from_fn(|other| {
                        if extents[other] < 20.0 {
                            7.0
                        } else {
                            0.3 * extents[other]
                        }
                    });
                    entry[axis] = if sign < 0.0 { extents[axis] } else { 0.0 };
                    let normal = unit(axis, sign);
                    let x_axis = unit((axis + 1) % 3, 1.0);
                    let drill = GeneralMachiningGeometry::CircularDrill {
                        frame: GeneralMachiningFrame {
                            origin_mm: entry,
                            x_axis,
                            y_axis: cross(normal, x_axis),
                            normal,
                        },
                        center_mm: [0.0, 0.0],
                        diameter_mm: 5.0,
                        through: false,
                        start_mm: 0.0,
                        end_mm: 10.0,
                    };

                    let btlx = btlx_drilling(&drill, blank).unwrap();
                    let start =
                        [&btlx.start_x, &btlx.start_y].map(|value| value.parse::<f64>().unwrap());
                    let part: [f64; 3] = std::array::from_fn(|index| {
                        btlx.reference_point_mm[index]
                            + btlx.x_vector[index] * start[0]
                            + btlx.y_vector[index] * start[1]
                    });
                    // BTLx X runs along the longest extent (MF-22).
                    let length = blank.btlx_length_axis();
                    let from_part = |part: [f64; 3]| -> [f64; 3] {
                        std::array::from_fn(|axis| part[(axis + 3 - length) % 3])
                    };
                    let btlx_entry: [f64; 3] = std::array::from_fn(|index| {
                        from_part(part)[index] + blank.corner_mm[index]
                    });
                    assert!(close(btlx_entry, entry), "BTLx {btlx_entry:?}, {case}");
                    assert!(
                        close(from_part(cross(btlx.x_vector, btlx.y_vector)), normal),
                        "BTLx direction, {case}"
                    );

                    // woodWOP drills vertically from the top only.
                    let Some(text) = woodwop_drilling_macro(&drill, woodwop) else {
                        assert_eq!(
                            woodwop_direction(normal, woodwop),
                            [0.0, 0.0, 1.0],
                            "woodWOP refused a hole it can drill, {case}"
                        );
                        continue;
                    };
                    woodwop_holes += 1;
                    let machine = [
                        macro_value(&text, "XA").unwrap(),
                        macro_value(&text, "YA").unwrap(),
                        macro_value(&text, "ZA").unwrap_or(woodwop.dimensions_mm[2]),
                    ];
                    let mut local = [0.0; 3];
                    for (index, definition_axis) in woodwop.definition_axes.into_iter().enumerate()
                    {
                        local[definition_axis] = if index == 1 && woodwop.reversed_y {
                            woodwop.dimensions_mm[1] - machine[1]
                        } else {
                            machine[index]
                        };
                    }
                    let woodwop_entry = blank_point(blank, local);
                    assert!(
                        close(woodwop_entry, entry),
                        "woodWOP {woodwop_entry:?}, {case}\n{text}"
                    );
                    let job_entry: [f64; 3] = std::array::from_fn(|index| {
                        origin_mm[index] + (0..3).map(|k| axes[k][index] * machine[k]).sum::<f64>()
                    });
                    assert!(close(job_entry, entry), "job {job_entry:?}, {case}");
                }
            }
        }
    }
    // woodWOP drills five faces of each blank: the four sides and the top.
    assert_eq!(woodwop_holes, 2 * 6 * 5);
}

fn blank_point(blank: StockBlank, local: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|axis| local[axis] + blank.corner_mm[axis])
}

/// Review 2026-11-02 MF-121: a closed spline was refused as "cuts could not be
/// described"; it is a blank no format describes, refused for its outline. A
/// circle is two arcs, described like any outline of lines and arcs, and an
/// outline with holes is its outer outline with openings cut through it
/// (review 2026-11-04 MF-121) unless one of its loops has a Bezier edge.
#[test]
fn a_spline_is_a_free_form_blank_and_a_circle_or_holed_outline_is_not() {
    let point = |x: f64, y: f64| [x.to_bits(), y.to_bits()];
    let lines = ExactBRepPlanarGeometry::Boundary {
        closed: true,
        segments: vec![ExactBRepPlanarSegment::Line {
            start_bits: point(0.0, 0.0),
            end_bits: point(1.0, 0.0),
        }],
    };
    assert!(!openings::is_free_form_outline(&lines));
    assert!(!openings::is_free_form_outline(
        &ExactBRepPlanarGeometry::Circle {
            center_bits: point(0.0, 0.0),
            radius_bits: 100.0_f64.to_bits(),
        }
    ));
    assert!(openings::is_free_form_outline(
        &ExactBRepPlanarGeometry::Spline {
            control_point_bits: vec![point(0.0, 0.0), point(1.0, 0.0), point(0.0, 1.0)],
        }
    ));
    let holed = |hole| ExactBRepPlanarGeometry::Region {
        outer: ketchup_model::exact_brep_graph::ExactBRepPlanarLoop::Boundary {
            segments: Vec::new(),
        },
        holes: vec![hole],
    };
    assert!(!openings::is_free_form_outline(&holed(
        ketchup_model::exact_brep_graph::ExactBRepPlanarLoop::Circle {
            center_bits: point(0.0, 0.0),
            radius_bits: 10.0_f64.to_bits(),
        }
    )));
    assert!(openings::is_free_form_outline(&holed(
        ketchup_model::exact_brep_graph::ExactBRepPlanarLoop::Boundary {
            segments: vec![ExactBRepPlanarSegment::CubicBezier {
                start_bits: point(0.0, 0.0),
                control_1_bits: point(1.0, 0.0),
                control_2_bits: point(1.0, 1.0),
                end_bits: point(0.0, 1.0),
            }],
        }
    )));
}

/// The parts list and the weldment cut list write a material name through
/// `record_field`: a name holding `%`, `;` or `=` stays one field and reads
/// back unchanged, even one that already looks escaped, and any other name is
/// written as it is.
#[test]
fn record_field_escapes_only_the_separators_and_reads_back_unchanged() {
    let plain = "Dub (JAF 15177/0032, 2800x2070) žltý";
    assert!(matches!(
        record_field(plain),
        std::borrow::Cow::Borrowed(field) if field == plain
    ));
    let name = "Oak;grade=A 100% a%3Bb";
    let field = record_field(name);
    assert_eq!(field, "Oak%3Bgrade%3DA 100%25 a%253Bb");
    assert!(!field.contains([';', '=']));
    let decoded = field
        .split('%')
        .enumerate()
        .map(|(index, piece)| {
            if index == 0 {
                return piece.to_owned();
            }
            let byte = u8::from_str_radix(&piece[..2], 16).unwrap();
            format!("{}{}", char::from(byte), &piece[2..])
        })
        .collect::<String>();
    assert_eq!(decoded, name);
}
