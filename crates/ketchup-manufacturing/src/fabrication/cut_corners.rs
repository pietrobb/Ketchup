//! A fillet of the upright edges a profile cut leaves at corners of its
//! profile, such as the inner corners of a notch rounded after it is cut (JAF
//! P05, #2706), is milled with the cut: those corners of its profile become
//! arcs. The picked edges are named by the topology of the body before the
//! fillet, so each rounded corner is found on the finished body instead: an
//! arc of the fillet's radius about an axis along the cut, centred where the
//! rounding of that corner is centred.

use super::*;
use ketchup_geometry::linalg::{cross2, dot2, sub2};
use ketchup_model::exact_brep_graph::ExactBRepEdgeFinishKind;
use ketchup_model::tolerance::DEFAULT_LINEAR_TOLERANCE_MM;

/// Rounds the corners `node` fillets in the last of `operations`, the cut of
/// `cut`. Returns whether it did: only when `node` is a fillet of even radius
/// of `cut` whose every edge is a corner of the cut's profile between two
/// lines, rounded on `evidence`.
pub(super) fn round_last_cut(
    node: &ExactBRepNode,
    cut: &ExactBRepNode,
    operations: &mut [GeneralManufacturingOperation],
    evidence: &[ExactBRepGraphEdgeEvidence],
) -> bool {
    let Some(last) = operations.last_mut() else {
        return false;
    };
    let Some(rounded) = rounded_cut(node, cut, last, evidence) else {
        return false;
    };
    *last = rounded;
    true
}

fn rounded_cut(
    node: &ExactBRepNode,
    cut: &ExactBRepNode,
    machined: &GeneralManufacturingOperation,
    evidence: &[ExactBRepGraphEdgeEvidence],
) -> Option<GeneralManufacturingOperation> {
    let ExactBRepOperation::EdgeFinish {
        target,
        edges,
        profile_edges,
        kind: ExactBRepEdgeFinishKind::Fillet,
        amount_bits,
        fillet_radius_stations,
        ..
    } = &node.operation
    else {
        return None;
    };
    let GeneralMachiningGeometry::ProfileCut {
        frame,
        segments,
        start_mm,
        end_mm,
    } = &machined.machining
    else {
        return None;
    };
    let radius = f64::from_bits(*amount_bits);
    if *target != cut.id
        || machined.producer_feature_id != FeatureId(cut.source_feature_id)
        || !fillet_radius_stations.is_empty()
        || !(radius > 0.0 && radius.is_finite())
    {
        return None;
    }
    let rounded_on_body = |center: [f64; 2]| {
        let center: [f64; 3] = std::array::from_fn(|axis| {
            frame.origin_mm[axis] + frame.x_axis[axis] * center[0] + frame.y_axis[axis] * center[1]
        });
        evidence.iter().any(|edge| {
            let (Some(edge_radius), Some(origin), Some(axis)) = (
                edge.circle_radius_mm,
                edge.axis_origin_mm,
                edge.unit_axis_direction,
            ) else {
                return false;
            };
            let offset: [f64; 3] = std::array::from_fn(|index| origin[index] - center[index]);
            let along = dot(offset, frame.normal);
            let aside: [f64; 3] =
                std::array::from_fn(|index| offset[index] - along * frame.normal[index]);
            (edge_radius - radius).abs() <= DEFAULT_LINEAR_TOLERANCE_MM
                && dot(axis, frame.normal).abs() >= 1.0 - ROUNDING
                && dot(aside, aside).sqrt() <= DEFAULT_LINEAR_TOLERANCE_MM
        })
    };
    let segments = rounded_corners(
        segments,
        radius,
        edges.len() + profile_edges.len(),
        rounded_on_body,
    )?;
    let mut semantic_inputs = machined.semantic_inputs.clone();
    semantic_inputs.push(FeatureId(node.source_feature_id));
    Some(GeneralManufacturingOperation {
        semantic_inputs,
        machining: GeneralMachiningGeometry::ProfileCut {
            frame: *frame,
            segments,
            start_mm: *start_mm,
            end_mm: *end_mm,
        },
        ..machined.clone()
    })
}

/// The closed `segments` with exactly `count` of their corners between two
/// lines rounded by `radius`: those whose rounding, centred where `rounded`
/// finds an arc, leaves each line some length.
fn rounded_corners(
    segments: &[GeneralMachiningSegment],
    radius: f64,
    count: usize,
    rounded: impl Fn([f64; 2]) -> bool,
) -> Option<Vec<GeneralMachiningSegment>> {
    let lines = segments
        .iter()
        .map(|segment| match *segment {
            GeneralMachiningSegment::Line { start_mm, end_mm } => Some((start_mm, end_mm)),
            GeneralMachiningSegment::CircularArc { .. } => None,
        })
        .collect::<Vec<_>>();
    let mut trimmed = lines.clone();
    let mut arcs = vec![None; segments.len()];
    for (index, line) in lines.iter().enumerate() {
        let next = (index + 1) % lines.len();
        let (Some((start, corner)), Some((_, end))) = (*line, lines[next]) else {
            continue;
        };
        let (incoming, outgoing) = (unit(start, corner)?, unit(corner, end)?);
        let turn = cross2(incoming, outgoing);
        if turn.abs() <= ROUNDING {
            continue;
        }
        // From the corner to where the arc meets each line.
        let opening = (-dot2(incoming, outgoing)).clamp(-1.0, 1.0);
        let reach = radius / (opening.acos() / 2.0).tan();
        let enter = [
            corner[0] - incoming[0] * reach,
            corner[1] - incoming[1] * reach,
        ];
        let leave = [
            corner[0] + outgoing[0] * reach,
            corner[1] + outgoing[1] * reach,
        ];
        let side = if turn > 0.0 { 1.0 } else { -1.0 };
        let center = [
            enter[0] - side * incoming[1] * radius,
            enter[1] + side * incoming[0] * radius,
        ];
        if !rounded(center) {
            continue;
        }
        trimmed[index] = trimmed[index].map(|(start, _)| (start, enter));
        trimmed[next] = trimmed[next].map(|(_, end)| (leave, end));
        arcs[index] = Some(GeneralMachiningSegment::CircularArc {
            start_mm: enter,
            end_mm: leave,
            center_mm: center,
            clockwise: turn < 0.0,
        });
    }
    if arcs.iter().flatten().count() != count {
        return None;
    }
    let mut result = Vec::with_capacity(segments.len() + count);
    for (index, segment) in segments.iter().enumerate() {
        match (lines[index], trimmed[index]) {
            (Some((start, end)), Some((new_start, new_end))) => {
                // A rounding longer than its line leaves none of it.
                let after = sub2(new_end, new_start);
                if dot2(sub2(end, start), after) <= 0.0 {
                    return None;
                }
                if after[0].hypot(after[1]) > DEFAULT_LINEAR_TOLERANCE_MM {
                    result.push(GeneralMachiningSegment::Line {
                        start_mm: new_start,
                        end_mm: new_end,
                    });
                }
            }
            _ => result.push(*segment),
        }
        result.extend(arcs[index]);
    }
    Some(result)
}

fn unit(from: [f64; 2], to: [f64; 2]) -> Option<[f64; 2]> {
    let length = (to[0] - from[0]).hypot(to[1] - from[1]);
    (length > DEFAULT_LINEAR_TOLERANCE_MM)
        .then(|| [(to[0] - from[0]) / length, (to[1] - from[1]) / length])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(start_mm: [f64; 2], end_mm: [f64; 2]) -> GeneralMachiningSegment {
        GeneralMachiningSegment::Line { start_mm, end_mm }
    }

    /// The JAF P05 notch 592..1608 x 0..150 drawn anticlockwise.
    fn notch() -> Vec<GeneralMachiningSegment> {
        vec![
            line([592.0, 0.0], [1608.0, 0.0]),
            line([1608.0, 0.0], [1608.0, 150.0]),
            line([1608.0, 150.0], [592.0, 150.0]),
            line([592.0, 150.0], [592.0, 0.0]),
        ]
    }

    fn near(first: [f64; 2], second: [f64; 2]) -> bool {
        (first[0] - second[0]).abs() < 1e-9 && (first[1] - second[1]).abs() < 1e-9
    }

    #[test]
    fn the_inner_corners_of_a_notch_become_arcs_where_the_body_has_them() {
        let centers = [[1588.0, 130.0], [612.0, 130.0]];
        let rounded = rounded_corners(&notch(), 20.0, 2, |center| {
            centers.iter().any(|known| near(*known, center))
        })
        .unwrap();
        assert_eq!(
            rounded,
            vec![
                line([592.0, 0.0], [1608.0, 0.0]),
                line([1608.0, 0.0], [1608.0, 130.0]),
                GeneralMachiningSegment::CircularArc {
                    start_mm: [1608.0, 130.0],
                    end_mm: [1588.0, 150.0],
                    center_mm: [1588.0, 130.0],
                    clockwise: false,
                },
                line([1588.0, 150.0], [612.0, 150.0]),
                GeneralMachiningSegment::CircularArc {
                    start_mm: [612.0, 150.0],
                    end_mm: [592.0, 130.0],
                    center_mm: [612.0, 130.0],
                    clockwise: false,
                },
                line([592.0, 130.0], [592.0, 0.0]),
            ]
        );
    }

    #[test]
    fn a_fillet_of_other_edges_or_too_large_a_radius_is_not_a_rounded_corner() {
        // The body rounds only one corner of the two edges the fillet picks.
        assert_eq!(
            rounded_corners(&notch(), 20.0, 2, |center| near(center, [612.0, 130.0])),
            None
        );
        // A radius past half the notch's depth leaves its sides no length.
        assert_eq!(rounded_corners(&notch(), 80.0, 4, |_| true), None);
    }
}
