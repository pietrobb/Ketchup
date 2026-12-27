//! The display mesh the worker hands over in a file.

use super::failure::backend_failure;
use super::{WorkerReply, WorkerResult};
use crate::protocol::MeshReceipt;
use ketchup_model::graph::sha256_hex;
use ketchup_model::import::{MeshShading, StepImportMesh, StepMeshTriangle};
use std::path::Path;

/// Writes a display mesh to the caller's file and describes it by count and digest.
pub(super) fn write_display_mesh(
    mesh: ketchup_exact::ExactTessellation,
    output_path: &Path,
    result_fingerprint: &str,
    operation: &str,
) -> WorkerResult {
    let mesh = StepImportMesh {
        vertices_mm: mesh.vertices_mm,
        triangles: mesh
            .triangles
            .into_iter()
            .map(|triangle| StepMeshTriangle {
                vertex_indices: triangle.vertex_indices,
                face_ordinal: triangle.face_ordinal,
            })
            .collect(),
        shading: std::sync::Arc::new(MeshShading {
            normals: mesh.normals,
            smooth_sides: mesh.smooth_sides,
        }),
    };
    let encoded = mesh.encode();
    std::fs::write(output_path, &encoded)
        .map_err(|error| backend_failure(operation, &error.to_string()))?;
    Ok(WorkerReply::Mesh(MeshReceipt {
        result_fingerprint: result_fingerprint.to_owned(),
        vertex_count: mesh.vertices_mm.len() as u32,
        triangle_count: mesh.triangles.len() as u32,
        smooth_side_count: mesh.shading.smooth_side_count(),
        sha256: sha256_hex(&encoded),
        faces: Vec::new(),
        edges: Vec::new(),
    }))
}
