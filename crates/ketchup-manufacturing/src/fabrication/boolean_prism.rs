//! Boolean cuts by an extruded prism tool, optionally placed rigidly: the cut
//! described from the face it enters, or, for Shaper Origin, a slot into an
//! edge left out and named.

use super::*;

/// The Boolean cut whose prism tool starts at `graph.nodes[index]`: the tool
/// extrusion, optionally one rigid placement of it, then the cut of `previous`.
/// Returns the operation, none for a tool that takes nothing from the stock,
/// and the cut node.
pub(super) fn boolean_prism_cut<'graph>(
    row: &GeneralBomRow,
    source: &ketchup_model::exact_product::ExactResultKey,
    graph: &'graph ExactBRepGraph,
    hull: &[[f64; 3]],
    previous: &ExactBRepNode,
    index: usize,
    mut finishes: Option<&mut EdgeFinishes>,
) -> Option<(Option<GeneralManufacturingOperation>, &'graph ExactBRepNode)> {
    let tool = graph.nodes.get(index)?;
    let ExactBRepOperation::Extrude {
        profile: tool_profile,
        interval: tool_interval,
        ..
    } = tool.operation
    else {
        return None;
    };
    // The tool, at most one rigid placement of it, and with `finishes` the
    // fillets or chamfers of its cap edges (a groove with rounded ends), in
    // either order.
    let mut placed_tool = tool;
    let mut placement = None;
    let mut next = index + 1;
    let terminal = loop {
        let node = graph.nodes.get(next)?;
        match node.operation {
            ExactBRepOperation::RigidTransform {
                target,
                matrix_bits,
            } if target == placed_tool.id && placement.is_none() => {
                placement = Some((node, matrix_bits.map(f64::from_bits)));
            }
            ref operation if cap_edge_finish(operation, placed_tool.id).is_some() => {
                finishes.as_deref_mut()?.count += 1;
            }
            _ => break node,
        }
        placed_tool = node;
        next += 1;
    };
    let ExactBRepOperation::Boolean {
        operation: ExactBRepBooleanOperation::Cut,
        target: boolean_target,
        tool: boolean_tool,
        ref tool_name,
        ..
    } = terminal.operation
    else {
        return None;
    };
    if boolean_target != previous.id || boolean_tool != placed_tool.id {
        return None;
    }
    let profile = graph.profiles.get(tool_profile.0 as usize)?;
    // A circular Boolean tool does not carry drilling intent (including holes
    // after other operations or on non-cuboid bodies). Do not infer a machine
    // bore; with `finishes` (Shaper Origin) it is cut as a round outline.
    let mut machining = match profile_cut_geometry(profile, tool_interval, false)? {
        GeneralMachiningGeometry::CircularDrill {
            frame,
            center_mm,
            diameter_mm,
            start_mm,
            end_mm,
            ..
        } => {
            finishes.as_ref()?;
            round_outline_cut(frame, center_mm, diameter_mm / 2.0, start_mm, end_mm)
        }
        machining => machining,
    };
    if let Some((_, matrix)) = placement {
        machining = placed_profile_cut(machining, matrix)?;
    }
    if !cuts_stock(&machining, hull) {
        return Some((None, terminal));
    }
    let operation = |machining| GeneralManufacturingOperation {
        stable_operation_id: format!(
            "definition-{}/feature-{}/{}",
            row.definition_id.0,
            terminal.source_feature_id,
            GeneralManufacturingKind::BooleanCut.token()
        ),
        definition_id: row.definition_id,
        producer_feature_id: FeatureId(terminal.source_feature_id),
        kind: GeneralManufacturingKind::BooleanCut,
        semantic_inputs: vec![
            FeatureId(previous.source_feature_id),
            FeatureId(tool.source_feature_id),
        ],
        frame: "definition-local",
        bounds: row.dimensions,
        machining,
        source: source.clone(),
        thread: None,
    };
    let Some(within) = within_stock(machining.clone(), hull) else {
        // With `finishes` (Shaper Origin) a slot into an edge that enters
        // through no face is left out and named; the face layout decides
        // whether it keeps off the faces Origin cuts (operator 2026-12-13).
        finishes?
            .left_out
            .push((tool_name.clone(), operation(machining)));
        return Some((None, terminal));
    };
    Some((Some(operation(within)), terminal))
}

/// A cut along a circle of `radius_mm` around `center_mm`, as two half arcs.
fn round_outline_cut(
    frame: GeneralMachiningFrame,
    center_mm: [f64; 2],
    radius_mm: f64,
    start_mm: f64,
    end_mm: f64,
) -> GeneralMachiningGeometry {
    let east = [center_mm[0] + radius_mm, center_mm[1]];
    let west = [center_mm[0] - radius_mm, center_mm[1]];
    let arc = |start_mm, end_mm| GeneralMachiningSegment::CircularArc {
        start_mm,
        end_mm,
        center_mm,
        clockwise: false,
    };
    GeneralMachiningGeometry::ProfileCut {
        frame,
        segments: vec![arc(east, west), arc(west, east)],
        start_mm,
        end_mm,
    }
}

/// A profile cut moved by a rigid row-major 4x4 `matrix`: its frame turns and
/// moves with the tool, the profile and its interval stay as they are.
fn placed_profile_cut(
    machining: GeneralMachiningGeometry,
    matrix: [f64; 16],
) -> Option<GeneralMachiningGeometry> {
    let GeneralMachiningGeometry::ProfileCut {
        frame,
        segments,
        start_mm,
        end_mm,
    } = machining
    else {
        return None;
    };
    if matrix[12..] != [0.0, 0.0, 0.0, 1.0] || matrix.iter().any(|value| !value.is_finite()) {
        return None;
    }
    let turn = |vector: [f64; 3]| -> [f64; 3] {
        std::array::from_fn(|row| {
            (0..3)
                .map(|column| matrix[row * 4 + column] * vector[column])
                .sum()
        })
    };
    let moved = turn(frame.origin_mm);
    let frame = GeneralMachiningFrame {
        origin_mm: std::array::from_fn(|row| moved[row] + matrix[row * 4 + 3]),
        x_axis: turn(frame.x_axis),
        y_axis: turn(frame.y_axis),
        normal: turn(frame.normal),
    };
    let close = |left: f64, right: f64| (left - right).abs() <= ROUNDING;
    let rigid = close(dot(frame.x_axis, frame.x_axis), 1.0)
        && close(dot(frame.y_axis, frame.y_axis), 1.0)
        && close(dot(frame.x_axis, frame.y_axis), 0.0)
        && cross(frame.x_axis, frame.y_axis)
            .into_iter()
            .zip(frame.normal)
            .all(|(actual, expected)| close(actual, expected));
    rigid.then_some(GeneralMachiningGeometry::ProfileCut {
        frame,
        segments,
        start_mm,
        end_mm,
    })
}
