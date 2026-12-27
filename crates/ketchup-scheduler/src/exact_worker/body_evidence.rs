//! The faces and edges the worker measures on an exact body and sends with it.

use super::*;
use crate::{WorkerExactBRepGraphEdgeEvidence, WorkerExactBRepGraphFaceEvidence};
use ketchup_model::exact_product::ExactConeFaceEvidence;

/// The faces and edges of an imported body that still fit in one reply, at
/// most 700 bytes each; a body of more is shown without them.
const MAX_MEASURED_ELEMENTS: usize = MAX_REPLY_FRAME_BYTES / 700;

pub(super) fn body_faces(output: &ExactOpOutput) -> Vec<WorkerExactBRepGraphFaceEvidence> {
    let mut mappings = BTreeMap::<(&str, &str), BTreeSet<u32>>::new();
    for history in &output.topology_history {
        let (Some(semantic_role), Some(face_ordinal)) =
            (history.semantic_role.as_ref(), history.output_face_ordinal)
        else {
            continue;
        };
        mappings
            .entry((semantic_role, &history.source_element_id))
            .or_default()
            .insert(face_ordinal);
    }
    let mut named = mappings
        .into_iter()
        .filter_map(|((role, source), ordinals)| {
            let ordinal = *ordinals.first().filter(|_| ordinals.len() == 1)?;
            Some((role, source, ordinal))
        })
        .collect::<Vec<_>>();
    let with_a_name: BTreeSet<u32> = named.iter().map(|(_, _, ordinal)| *ordinal).collect();
    let faces: BTreeMap<u32, _> = (output.body.topology.faces.iter())
        .map(|face| (face.ordinal, face))
        .collect();
    named.extend(
        (output.body.topology.faces.iter())
            .filter(|face| !with_a_name.contains(&face.ordinal))
            .map(|face| ("", "", face.ordinal)),
    );
    named
        .into_iter()
        .filter_map(|(semantic_role, source_element_id, face_ordinal)| {
            let face = faces.get(&face_ordinal)?;
            Some(WorkerExactBRepGraphFaceEvidence {
                semantic_role: semantic_role.to_owned(),
                source_element_id: source_element_id.to_owned(),
                face_ordinal,
                surface_kind: face.surface_kind.clone(),
                geometric_fingerprint: face.geometric_fingerprint.clone(),
                centroid_mm: [face.centroid_mm.x, face.centroid_mm.y, face.centroid_mm.z],
                unit_normal: [face.normal.x, face.normal.y, face.normal.z],
                axis_origin_mm: face
                    .axis_origin_mm
                    .map(|origin| [origin.x, origin.y, origin.z]),
                unit_axis_direction: face
                    .axis_direction
                    .map(|direction| [direction.x, direction.y, direction.z]),
                cone: face.cone.map(|cone| ExactConeFaceEvidence {
                    unit_axis_direction: [
                        cone.axis_direction.x,
                        cone.axis_direction.y,
                        cone.axis_direction.z,
                    ],
                    unit_normal: [cone.normal.x, cone.normal.y, cone.normal.z],
                }),
            })
        })
        .collect()
}

pub(super) fn body_edges(output: &ExactOpOutput) -> Vec<WorkerExactBRepGraphEdgeEvidence> {
    output
        .body
        .topology
        .edges
        .iter()
        .map(|edge| WorkerExactBRepGraphEdgeEvidence {
            edge_ordinal: edge.ordinal,
            curve_kind: edge.curve_kind.clone(),
            length_mm: edge.length_mm,
            centroid_mm: [edge.centroid_mm.x, edge.centroid_mm.y, edge.centroid_mm.z],
            bounds_mm: [
                [
                    edge.bounds_mm.min.x,
                    edge.bounds_mm.min.y,
                    edge.bounds_mm.min.z,
                ],
                [
                    edge.bounds_mm.max.x,
                    edge.bounds_mm.max.y,
                    edge.bounds_mm.max.z,
                ],
            ],
            closed: edge.closed,
            circle_radius_mm: edge.circle_radius_mm,
            axis_origin_mm: edge
                .axis_origin_mm
                .map(|origin| [origin.x, origin.y, origin.z]),
            unit_axis_direction: edge
                .axis_direction
                .map(|direction| [direction.x, direction.y, direction.z]),
            adjacent_face_ordinals: edge.adjacent_face_ordinals.clone(),
        })
        .collect()
}

/// Tessellates an imported body; the receipt repeats its result fingerprint so the
/// caller can only bind a mesh to the exact body it already committed to. The
/// faces and edges measured on the body go with it.
pub(super) fn imported_mesh_response(
    backend: &ExactBackend,
    source: &SourceFile,
    output: &ExactOpOutput,
    output_path: &Path,
    label: &str,
    operation: &'static str,
) -> WorkerResult {
    let bounds = output.body.topology.bounds_mm;
    let diagonal = ((bounds.max.x - bounds.min.x).powi(2)
        + (bounds.max.y - bounds.min.y).powi(2)
        + (bounds.max.z - bounds.min.z).powi(2))
    .sqrt();
    if !diagonal.is_finite() || diagonal <= 0.0 {
        return Err(backend_failure(
            operation,
            &format!("{label} part has no measurable extent to tessellate"),
        ));
    }
    let deflection =
        (diagonal * DISPLAY_MESH_RELATIVE_DEFLECTION).max(DISPLAY_MESH_MIN_DEFLECTION_MM);
    let mesh = backend
        .tessellate_body(
            &output.body,
            deflection,
            STEP_MESH_ANGULAR_DEFLECTION,
            MAX_STEP_MESH_TRIANGLES,
        )
        .map_err(|error| geometry_failure(&error))?;
    let reply = write_display_mesh(
        mesh,
        output_path,
        &step_import_result_fingerprint(&source.sha256, output),
        operation,
    )?;
    let topology = &output.body.topology;
    Ok(match reply {
        WorkerReply::Mesh(mut receipt)
            if topology.faces.len() + topology.edges.len() <= MAX_MEASURED_ELEMENTS =>
        {
            receipt.faces = body_faces(output);
            receipt.edges = body_edges(output);
            WorkerReply::Mesh(receipt)
        }
        reply => reply,
    })
}
