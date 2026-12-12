//! A cut through a part, milled by woodWOP with the router as a pocket (macro
//! 112) that leaves a thin skin at the far face, finished by hand, so the
//! vacuum table still holds the part, as JAF Holz mills openings (2026-11-06):
//! a round hole as a round pocket, an opening that is a rectangle with or
//! without rounded corners as a pocket with that corner radius, run past each
//! edge of the part it opens.

use super::*;
use ketchup_model::tolerance::DEFAULT_LINEAR_TOLERANCE_MM;

/// The skin a through pocket leaves at the far face, finished by hand.
const SKIN_MM: f64 = 1.0;
/// How far a pocket that opens an edge of the part runs past it.
const PAST_THE_EDGE_MM: f64 = 30.0;

/// Whether `operation` cuts through the part, so it may be made from either face.
pub(super) fn cuts_through(operation: &GeneralManufacturingOperation) -> bool {
    operation.kind == GeneralManufacturingKind::ThroughCut
        || matches!(
            operation.machining,
            GeneralMachiningGeometry::CircularDrill { through: true, .. }
        )
}

/// Whether the router mills `machining`, a cut through the part, as a pocket:
/// a round hole, or an opening that is a rectangle along its axes.
pub(in crate::fabrication) fn mills_through(machining: &GeneralMachiningGeometry) -> bool {
    match machining {
        GeneralMachiningGeometry::ProfileCut { segments, .. } => {
            rounded_rectangle(segments).is_some()
        }
        _ => true,
    }
}

/// A profile the pocket macro takes: its rectangle, corner radius, roundness
/// and the corners of the rectangle its corner arcs leave sharp.
struct RoundedRectangle {
    corners: [[f64; 2]; 2],
    radius: f64,
    round: bool,
    sharp: Vec<[f64; 2]>,
}

/// The rectangle of a profile that is a circle of arcs, or lines along its
/// axes on the sides of a rectangle with or without equal corner arcs; a
/// corner without one (a notch rounded only inside, JAF P05) is sharp.
fn rounded_rectangle(segments: &[GeneralMachiningSegment]) -> Option<RoundedRectangle> {
    let [minimum, maximum] = profile_bounds(segments)?;
    let near = |first: f64, second: f64| (first - second).abs() <= DEFAULT_LINEAR_TOLERANCE_MM;
    let on_one_side = |start: [f64; 2], end: [f64; 2]| {
        (0..2).any(|axis| {
            [minimum[axis], maximum[axis]]
                .into_iter()
                .any(|side| near(start[axis], side) && near(end[axis], side))
        })
    };
    let (mut lines, mut arcs, mut radius) = (0, 0, None::<f64>);
    let mut rounded_corners = Vec::<[f64; 2]>::new();
    for segment in segments {
        match *segment {
            GeneralMachiningSegment::Line { start_mm, end_mm } => {
                if !on_one_side(start_mm, end_mm) {
                    return None;
                }
                lines += 1;
            }
            GeneralMachiningSegment::CircularArc {
                start_mm,
                end_mm,
                center_mm,
                ..
            } => {
                let reach =
                    |point: [f64; 2]| (point[0] - center_mm[0]).hypot(point[1] - center_mm[1]);
                let arc_radius = reach(start_mm);
                let inset = |axis: usize| {
                    near(center_mm[axis], minimum[axis] + arc_radius)
                        || near(center_mm[axis], maximum[axis] - arc_radius)
                };
                if !near(arc_radius, reach(end_mm))
                    || radius.is_some_and(|radius| !near(radius, arc_radius))
                    || !inset(0)
                    || !inset(1)
                {
                    return None;
                }
                radius = Some(arc_radius);
                let corner: [f64; 2] = std::array::from_fn(|axis| {
                    if near(center_mm[axis], minimum[axis] + arc_radius) {
                        minimum[axis]
                    } else {
                        maximum[axis]
                    }
                });
                arcs += 1;
                if !rounded_corners.contains(&corner) {
                    rounded_corners.push(corner);
                }
            }
        }
    }
    let radius = radius.unwrap_or(0.0);
    let round = lines == 0 && (0..2).all(|axis| near(maximum[axis] - minimum[axis], 2.0 * radius));
    // Not a circle, each corner has one arc at most.
    if !round && arcs != rounded_corners.len() {
        return None;
    }
    let sharp = if arcs == 0 {
        Vec::new()
    } else {
        [minimum[0], maximum[0]]
            .into_iter()
            .flat_map(|x| [[x, minimum[1]], [x, maximum[1]]])
            .filter(|corner| !rounded_corners.contains(corner))
            .collect()
    };
    (round || (lines == 4 && arcs == 0) || (arcs > 0 && lines <= 4)).then_some(RoundedRectangle {
        corners: [minimum, maximum],
        radius,
        round,
        sharp: if round { Vec::new() } else { sharp },
    })
}

/// Macro 112 of a cut through the part laid in `frame`, milled from the face
/// up with `tool`: `None` for a cut that is not square to that face, a
/// drilling that stops inside the part, or a shape the pocket does not take.
pub(super) fn through_pocket_macro(
    machining: &GeneralMachiningGeometry,
    frame: WoodwopStockFrame,
    tool: u32,
) -> Option<String> {
    let [length, width, thickness] = frame.dimensions_mm;
    let (profile, [low, high], radius, round, sharp) = match machining {
        GeneralMachiningGeometry::CircularDrill {
            frame: profile,
            center_mm,
            diameter_mm,
            through,
            start_mm,
            end_mm,
        } => {
            if !through && end_mm - start_mm < thickness - DEFAULT_LINEAR_TOLERANCE_MM {
                return None;
            }
            let radius = diameter_mm / 2.0;
            let corners = [-radius, radius].map(|offset| center_mm.map(|value| value + offset));
            (profile, corners, radius, true, Vec::new())
        }
        GeneralMachiningGeometry::ProfileCut {
            frame: profile,
            segments,
            ..
        } => {
            let shape = rounded_rectangle(segments)?;
            (
                profile,
                shape.corners,
                shape.radius,
                shape.round,
                shape.sharp,
            )
        }
        GeneralMachiningGeometry::PrismaticStock { .. } => return None,
    };
    if woodwop_direction(profile.normal, frame)[2].abs() < 1.0 - ROUNDING {
        return None;
    }
    let machine = |point: [f64; 2]| {
        woodwop_coordinate(
            std::array::from_fn(|axis| {
                profile.origin_mm[axis]
                    + profile.x_axis[axis] * point[0]
                    + profile.y_axis[axis] * point[1]
            }),
            frame,
        )
    };
    let (first, second) = (machine(low), machine(high));
    let mut minimum = [first[0].min(second[0]), first[1].min(second[1])];
    let mut maximum = [first[0].max(second[0]), first[1].max(second[1])];
    let size = [maximum[0] - minimum[0], maximum[1] - minimum[1]];
    // What the cut opens in the part, for the operator's note.
    let opened: [f64; 2] = std::array::from_fn(|axis| {
        maximum[axis].min([length, width][axis]) - minimum[axis].max(0.0)
    });
    let mut opens_an_edge = false;
    for (axis, extent) in [length, width].into_iter().enumerate() {
        if round {
            break;
        }
        if minimum[axis] <= DEFAULT_LINEAR_TOLERANCE_MM {
            minimum[axis] = -PAST_THE_EDGE_MM;
            opens_an_edge = true;
        }
        if maximum[axis] >= extent - DEFAULT_LINEAR_TOLERANCE_MM {
            maximum[axis] = extent + PAST_THE_EDGE_MM;
            opens_an_edge = true;
        }
    }
    // The pocket rounds every corner alike: a corner the opening keeps sharp
    // must lie on an edge the pocket runs past, so its rounding falls outside.
    let on_an_edge = |corner: [f64; 2]| {
        let point = machine(corner);
        [length, width]
            .into_iter()
            .enumerate()
            .any(|(axis, extent)| {
                point[axis] <= DEFAULT_LINEAR_TOLERANCE_MM
                    || point[axis] >= extent - DEFAULT_LINEAR_TOLERANCE_MM
            })
    };
    if radius > 0.0
        && !sharp
            .iter()
            .all(|corner| on_an_edge(*corner) && radius <= PAST_THE_EDGE_MM)
    {
        return None;
    }
    let depth = thickness - SKIN_MM;
    let values = [
        (minimum[0] + maximum[0]) / 2.0,
        (minimum[1] + maximum[1]) / 2.0,
        maximum[0] - minimum[0],
        maximum[1] - minimum[1],
        radius,
        depth,
        opened[0],
        opened[1],
    ];
    if values.iter().any(|value| !value.is_finite())
        || depth <= 0.0
        || size
            .iter()
            .any(|extent| *extent <= 2.0 * radius - DEFAULT_LINEAR_TOLERANCE_MM)
    {
        return None;
    }
    let [
        x,
        y,
        pocket_length,
        pocket_width,
        radius,
        depth,
        cut_length,
        cut_width,
    ] = values.map(|value| format_number((value * 10_000.0).round() / 10_000.0 + 0.0));
    let skin = format_number(SKIN_MM);
    let what = if round {
        format!("through hole D{pocket_length}")
    } else {
        format!("through opening {cut_length}x{cut_width} R{radius}")
    };
    let edge = if opens_an_edge {
        format!(
            "; the pocket runs {} mm past the edge",
            format_number(PAST_THE_EDGE_MM)
        )
    } else {
        String::new()
    };
    Some(format!(
        "<112 \\Tasche\\\nXA=\"{x}\"\nYA=\"{y}\"\nLA=\"{pocket_length}\"\nBR=\"{pocket_width}\"\nRD=\"{radius}\"\nWI=\"0\"\nTI=\"{depth}\"\nZT=\"0\"\nXY=\"80\"\nDS=\"1\"\nT_=\"{tool}\"\nF_=\"STANDARD\"\nKM=\"{what}: depth {depth}, {skin} mm left to finish by hand{edge}\"\n??=\"1\"\nEN=\"1\"\n"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FACE: GeneralMachiningFrame = GeneralMachiningFrame {
        origin_mm: [0.0, 0.0, 29.0],
        x_axis: [1.0, 0.0, 0.0],
        y_axis: [0.0, 1.0, 0.0],
        normal: [0.0, 0.0, -1.0],
    };

    fn frame(length: f64, width: f64) -> WoodwopStockFrame {
        woodwop_blank_frame(StockBlank {
            corner_mm: [0.0; 3],
            extents_mm: [length, width, 29.0],
        })
    }

    /// The rectangle from `low` to `high` with its corners rounded by `radius`,
    /// anticlockwise.
    fn rounded(low: [f64; 2], high: [f64; 2], radius: f64) -> Vec<GeneralMachiningSegment> {
        let ([x0, y0], [x1, y1], r) = (low, high, radius);
        let line = |start_mm, end_mm| GeneralMachiningSegment::Line { start_mm, end_mm };
        let arc = |start_mm, end_mm, center_mm| GeneralMachiningSegment::CircularArc {
            start_mm,
            end_mm,
            center_mm,
            clockwise: false,
        };
        vec![
            line([x0 + r, y0], [x1 - r, y0]),
            arc([x1 - r, y0], [x1, y0 + r], [x1 - r, y0 + r]),
            line([x1, y0 + r], [x1, y1 - r]),
            arc([x1, y1 - r], [x1 - r, y1], [x1 - r, y1 - r]),
            line([x1 - r, y1], [x0 + r, y1]),
            arc([x0 + r, y1], [x0, y1 - r], [x0 + r, y1 - r]),
            line([x0, y1 - r], [x0, y0 + r]),
            arc([x0, y0 + r], [x0 + r, y0], [x0 + r, y0 + r]),
        ]
    }

    fn cut(segments: Vec<GeneralMachiningSegment>) -> GeneralMachiningGeometry {
        GeneralMachiningGeometry::ProfileCut {
            frame: FACE,
            segments,
            start_mm: 0.0,
            end_mm: 29.0,
        }
    }

    /// JAF P07: a through hole D40 in a 29 mm part is a round pocket 28 deep.
    #[test]
    fn a_through_hole_is_a_round_pocket_leaving_one_millimetre() {
        let hole = GeneralMachiningGeometry::CircularDrill {
            frame: FACE,
            center_mm: [300.0, 100.0],
            diameter_mm: 40.0,
            through: true,
            start_mm: -1.0,
            end_mm: 1e6,
        };
        let pocket = through_pocket_macro(&hole, frame(600.0, 400.0), 101).unwrap();
        assert!(
            pocket.contains(
                "XA=\"300\"\nYA=\"100\"\nLA=\"40\"\nBR=\"40\"\nRD=\"20\"\nWI=\"0\"\nTI=\"28\"\n"
            ),
            "{pocket}"
        );
        assert!(pocket.contains("T_=\"101\""), "{pocket}");
        assert!(
            pocket.contains("KM=\"through hole D40: depth 28, 1 mm left to finish by hand\""),
            "{pocket}"
        );
    }

    /// JAF P05: the cut-out 1016 x 150 R20 at the far edge of a 2200 x 320
    /// part is a pocket run 30 mm past that edge, as JAF wrote it by hand.
    #[test]
    fn an_opening_at_the_edge_runs_the_pocket_past_it() {
        let opening = cut(rounded([592.0, 170.0], [1608.0, 320.0], 20.0));
        let pocket = through_pocket_macro(&opening, frame(2200.0, 320.0), 101).unwrap();
        assert!(
            pocket.contains(
                "XA=\"1100\"\nYA=\"260\"\nLA=\"1016\"\nBR=\"180\"\nRD=\"20\"\nWI=\"0\"\nTI=\"28\"\n"
            ),
            "{pocket}"
        );
        assert!(
            pocket.contains(
                "KM=\"through opening 1016x150 R20: depth 28, 1 mm left to finish by hand; \
                 the pocket runs 30 mm past the edge\""
            ),
            "{pocket}"
        );
    }

    /// JAF P05 as drawn: a notch from the near edge whose inner corners only
    /// are rounded R20. Its sharp corners lie on the edge the pocket runs
    /// past, so the pocket rounds them outside the part; inside the part a
    /// sharp corner would be rounded into it, and the opening is no pocket.
    #[test]
    fn a_notch_rounded_inside_only_is_a_pocket_past_its_edge() {
        let notch = |y0: f64| {
            let mut segments = rounded([592.0, y0], [1608.0, 150.0], 20.0);
            let line = |start_mm, end_mm| GeneralMachiningSegment::Line { start_mm, end_mm };
            // The two corners at y0 sharp: the bottom line and its arcs.
            segments.splice(0..2, [line([592.0, y0], [1608.0, y0])]);
            segments[1] = line([1608.0, y0], [1608.0, 130.0]);
            segments.pop();
            *segments.last_mut().unwrap() = line([592.0, 130.0], [592.0, y0]);
            cut(segments)
        };
        let pocket = through_pocket_macro(&notch(0.0), frame(2200.0, 320.0), 101).unwrap();
        assert!(
            pocket.contains(
                "XA=\"1100\"\nYA=\"60\"\nLA=\"1016\"\nBR=\"180\"\nRD=\"20\"\nWI=\"0\"\nTI=\"28\"\n"
            ),
            "{pocket}"
        );
        assert!(pocket.contains("through opening 1016x150 R20"), "{pocket}");
        assert!(mills_through(&notch(50.0)));
        assert_eq!(
            through_pocket_macro(&notch(50.0), frame(2200.0, 320.0), 101),
            None
        );
    }

    /// A square-cornered opening inside the part stays where it is, R0.
    #[test]
    fn an_opening_inside_the_part_is_a_pocket_of_its_size() {
        let opening = cut(rounded([400.0, 150.0], [800.0, 450.0], 0.0)
            .into_iter()
            .step_by(2)
            .collect());
        let pocket = through_pocket_macro(&opening, frame(1200.0, 600.0), 7).unwrap();
        assert!(
            pocket.contains("XA=\"600\"\nYA=\"300\"\nLA=\"400\"\nBR=\"300\"\nRD=\"0\"\n"),
            "{pocket}"
        );
        assert!(!pocket.contains("past the edge"), "{pocket}");
    }

    /// An opening the pocket macro cannot describe is not milled.
    #[test]
    fn a_triangle_or_unequal_corners_are_not_a_pocket() {
        let line = |start_mm, end_mm| GeneralMachiningSegment::Line { start_mm, end_mm };
        let triangle = vec![
            line([100.0, 100.0], [300.0, 100.0]),
            line([300.0, 100.0], [100.0, 300.0]),
            line([100.0, 300.0], [100.0, 100.0]),
        ];
        assert!(!mills_through(&cut(triangle.clone())));
        assert_eq!(
            through_pocket_macro(&cut(triangle), frame(600.0, 400.0), 101),
            None
        );
        let mut uneven = rounded([100.0, 100.0], [300.0, 300.0], 20.0);
        uneven[1] = rounded([100.0, 100.0], [300.0, 300.0], 30.0)[1];
        assert!(!mills_through(&cut(uneven)));
    }
}
