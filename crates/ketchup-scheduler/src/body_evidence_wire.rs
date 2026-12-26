//! The faces and edges of an exact body as the worker sends them.

use ketchup_model::exact_product::{
    ExactBRepGraphEdgeEvidence, ExactBRepGraphFaceEvidence, ExactConeFaceEvidence,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct WorkerExactBRepGraphFaceEvidence {
    pub semantic_role: String,
    pub source_element_id: String,
    pub face_ordinal: u32,
    pub surface_kind: String,
    pub geometric_fingerprint: String,
    pub centroid_mm: [f64; 3],
    pub unit_normal: [f64; 3],
    pub axis_origin_mm: Option<[f64; 3]>,
    pub unit_axis_direction: Option<[f64; 3]>,
    pub cone: Option<ExactConeFaceEvidence>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct WorkerExactBRepGraphEdgeEvidence {
    pub edge_ordinal: u32,
    pub curve_kind: String,
    pub length_mm: f64,
    pub centroid_mm: [f64; 3],
    pub bounds_mm: [[f64; 3]; 2],
    pub closed: bool,
    pub circle_radius_mm: Option<f64>,
    pub axis_origin_mm: Option<[f64; 3]>,
    pub unit_axis_direction: Option<[f64; 3]>,
    pub adjacent_face_ordinals: Vec<u32>,
}

impl From<WorkerExactBRepGraphFaceEvidence> for ExactBRepGraphFaceEvidence {
    fn from(value: WorkerExactBRepGraphFaceEvidence) -> Self {
        Self {
            semantic_role: value.semantic_role,
            source_element_id: value.source_element_id,
            face_ordinal: value.face_ordinal,
            surface_kind: value.surface_kind,
            corroborating_geometry_fingerprint: value.geometric_fingerprint,
            centroid_mm: value.centroid_mm,
            unit_normal: value.unit_normal,
            axis_origin_mm: value.axis_origin_mm,
            unit_axis_direction: value.unit_axis_direction,
            cone: value.cone,
        }
    }
}

impl From<WorkerExactBRepGraphEdgeEvidence> for ExactBRepGraphEdgeEvidence {
    fn from(value: WorkerExactBRepGraphEdgeEvidence) -> Self {
        Self {
            edge_ordinal: value.edge_ordinal,
            curve_kind: value.curve_kind,
            length_mm: value.length_mm,
            centroid_mm: value.centroid_mm,
            bounds_mm: value.bounds_mm,
            closed: value.closed,
            circle_radius_mm: value.circle_radius_mm,
            axis_origin_mm: value.axis_origin_mm,
            unit_axis_direction: value.unit_axis_direction,
            adjacent_face_ordinals: value.adjacent_face_ordinals,
        }
    }
}
