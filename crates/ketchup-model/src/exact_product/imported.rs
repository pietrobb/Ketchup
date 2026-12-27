//! The exact product of a body read from a STEP or IGES file, and what the
//! exact worker measures on it.

use super::*;
use crate::topology::publish_imported_topological_references;

/// What the exact worker answers about an imported body: its display mesh and
/// its measured faces and edges, both empty when there are too many to send.
#[derive(Clone, Debug, PartialEq)]
pub struct ImportedBodyMesh {
    pub mesh: StepImportMesh,
    pub faces: Vec<ExactBRepGraphFaceEvidence>,
    pub edges: Vec<ExactBRepGraphEdgeEvidence>,
}

impl From<StepImportMesh> for ImportedBodyMesh {
    fn from(mesh: StepImportMesh) -> Self {
        Self {
            mesh,
            faces: Vec::new(),
            edges: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ImportedExactPackage {
    pub identity: BodyResultIdentity,
    pub source_sha256: [u8; 32],
    /// The document's blob, shared by every part imported from it.
    pub source_bytes: Arc<Vec<u8>>,
    pub source_part_index: Option<u32>,
    pub solid_count: u32,
    pub topology_counts: Option<[u32; 5]>,
    pub volume_mm3: f64,
    pub bounds_mm: [[f64; 3]; 2],
    // Shared: each edit rebinds every imported part; copying their meshes stalled the frame.
    pub vertices: Arc<[ExactVertex]>,
    pub triangles: Arc<[ExactTriangle]>,
    pub triangle_face_ordinals: Arc<[u32]>,
    pub shading: Arc<MeshShading>,
    pub topological_references: Arc<[TopologicalElementRef]>,
    /// The faces and edges measured on the solid, as on a body made here;
    /// empty when the worker did not measure them.
    pub face_evidence: Arc<[ExactBRepGraphFaceEvidence]>,
    pub edge_evidence: Arc<[ExactBRepGraphEdgeEvidence]>,
}

impl ExactBodyPackage {
    /// How many separate solids the body consists of.
    #[must_use]
    pub const fn solid_count(&self) -> u32 {
        match self {
            Self::Graph(package) => package.topology_counts[4],
            Self::Imported(package) => package.solid_count,
        }
    }
}

impl ImportedExactPackage {
    /// Build the render product of an imported exact body from its canonical
    /// specification, its content-addressed source bytes, and the derived
    /// display mesh the isolated worker tessellated for it.
    ///
    /// The mesh is display-only: it never becomes canonical state, and it is
    /// refused unless every vertex lies inside the bounds the import receipt
    /// already committed to, so a swapped or stale mesh cannot be shown. The
    /// measured faces and edges are either all there or none of them is.
    pub fn from_snapshot(
        snapshot: &Snapshot,
        definition_id: DefinitionId,
        source_bytes: impl Into<Arc<Vec<u8>>>,
        body: impl Into<ImportedBodyMesh>,
    ) -> Result<Self, ExactProductError> {
        let source_bytes = source_bytes.into();
        let ImportedBodyMesh {
            mesh,
            mut faces,
            mut edges,
        } = body.into();
        let definition = snapshot
            .definition(definition_id)
            .ok_or(ExactProductError::DefinitionNotFound(definition_id))?;
        let [feature_id] = definition.feature_ids() else {
            return Err(ExactProductError::UnsupportedDefinition);
        };
        let feature = snapshot
            .feature(*feature_id)
            .ok_or(ExactProductError::UnsupportedDefinition)?;
        let FeatureKind::ImportedExactBody(spec) = feature.kind() else {
            return Err(ExactProductError::UnsupportedDefinition);
        };
        let source_sha256: [u8; 32] = Sha256::digest(source_bytes.as_slice()).into();
        if source_bytes.len() as u64 != spec.source_byte_len || source_sha256 != spec.source_sha256
        {
            return Err(ExactProductError::InvalidWorkerEvidence);
        }
        if !mesh.is_within_bounds(spec.bounds_mm, IMPORTED_MESH_BOUNDS_TOLERANCE_MM)
            || spec.topology_counts.is_some_and(|counts| {
                mesh.triangles
                    .iter()
                    .any(|triangle| triangle.face_ordinal >= counts[2])
            })
        {
            return Err(ExactProductError::InvalidWorkerEvidence);
        }
        if let Some(counts) = spec.topology_counts {
            let measured = |ordinals: BTreeSet<u32>, count: u32| {
                ordinals.is_empty() || u32::try_from(ordinals.len()) == Ok(count)
            };
            if !measured(
                faces.iter().map(|face| face.face_ordinal).collect(),
                counts[2],
            ) || !measured(
                edges.iter().map(|edge| edge.edge_ordinal).collect(),
                counts[1],
            ) {
                return Err(ExactProductError::InvalidWorkerEvidence);
            }
            // A file may hold a face or edge that measures as nothing usable;
            // the solid is shown all the same and that one is not offered.
            faces.retain(|face| face.is_within(counts));
            edges.retain(|edge| edge.is_within(counts));
        } else {
            faces.clear();
            edges.clear();
        }
        let vertices = mesh
            .vertices_mm
            .iter()
            .map(|position| ExactVertex {
                position_mm: *position,
            })
            .collect::<Vec<_>>();
        let triangles = mesh
            .triangles
            .iter()
            .map(|triangle| ExactTriangle {
                vertex_indices: triangle.vertex_indices,
                face_role: None,
            })
            .collect::<Vec<_>>();
        if triangles.is_empty() {
            return Err(ExactProductError::InvalidWorkerEvidence);
        }
        let source_digest = snapshot.canonical_digest();
        let source_identity = spec
            .source_sha256
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        let identity = BodyResultIdentity {
            schema: EXACT_PRODUCT_SCHEMA_V1.to_owned(),
            document_id: snapshot.document_id(),
            source_revision: snapshot.revision_id(),
            source_digest,
            definition_id,
            profile_feature_id: *feature_id,
            extrusion_feature_id: *feature_id,
            producer_feature_id: *feature_id,
            canonical_input_digest: source_identity.clone(),
            exact_input_digest: source_identity,
            result_fingerprint: spec.result_fingerprint.clone(),
            evaluator: "ketchup.imported-step-evaluator.v1".to_owned(),
            backend: spec.backend.clone(),
            tolerance: spec.tolerance.clone(),
        };
        let topological_references = match spec.topology_counts {
            Some(counts) => {
                publish_imported_topological_references(&identity, &source_sha256, counts)
                    .map_err(|error| ExactProductError::InvalidWorkerEvidence.because(error))?
            }
            None => Default::default(),
        };
        Ok(Self {
            identity,
            source_sha256,
            source_bytes,
            source_part_index: spec.source_part_index,
            solid_count: spec.solid_count,
            topology_counts: spec.topology_counts,
            volume_mm3: spec.volume_mm3,
            bounds_mm: spec.bounds_mm,
            vertices: vertices.into(),
            triangles: triangles.into(),
            triangle_face_ordinals: mesh
                .triangles
                .iter()
                .map(|triangle| triangle.face_ordinal)
                .collect(),
            shading: Arc::clone(&mesh.shading),
            topological_references: topological_references.into(),
            face_evidence: faces.into(),
            edge_evidence: edges.into(),
        })
    }

    /// Whether `snapshot` still carries exactly the canonical evidence this
    /// product was built from, ignoring which revision published it.
    ///
    /// An imported exact body is content-addressed by its source bytes and by
    /// the worker fingerprint that produced it, so nothing it depends on lives
    /// outside its own feature.
    fn matches_snapshot_evidence(&self, snapshot: &Snapshot) -> bool {
        self.identity.document_id == snapshot.document_id()
            && snapshot
                .feature(self.identity.producer_feature_id)
                .is_some_and(|feature| match feature.kind() {
                    FeatureKind::ImportedExactBody(spec) => {
                        feature.definition_id() == self.identity.definition_id
                            && spec.source_sha256 == self.source_sha256
                            && spec.source_byte_len == self.source_bytes.len() as u64
                            && spec.source_part_index == self.source_part_index
                            && spec.result_fingerprint == self.identity.result_fingerprint
                            && spec.solid_count == self.solid_count
                            && spec.topology_counts == self.topology_counts
                            && spec.volume_mm3 == self.volume_mm3
                            && spec.bounds_mm == self.bounds_mm
                            && spec.backend == self.identity.backend
                            && spec.tolerance == self.identity.tolerance
                    }
                    _ => false,
                })
    }

    #[must_use]
    pub fn is_current(&self, snapshot: &Snapshot) -> bool {
        self.identity.source_revision == snapshot.revision_id()
            && self.identity.source_digest == snapshot.canonical_digest()
            && self.matches_snapshot_evidence(snapshot)
    }

    /// The same product rebound to `snapshot`, or `None` when `snapshot` no
    /// longer carries the evidence it was built from.
    ///
    /// Editing anything else in the document — moving the occurrence, for
    /// instance — publishes a new revision without touching this import, and
    /// re-deriving it costs an isolated worker round trip.
    #[must_use]
    pub fn rebound_to(&self, snapshot: &Snapshot) -> Option<Self> {
        if !self.matches_snapshot_evidence(snapshot) {
            return None;
        }
        let mut rebound = self.clone();
        rebound.identity.source_revision = snapshot.revision_id();
        rebound.identity.source_digest = snapshot.canonical_digest();
        Some(rebound)
    }
}

impl ExactBRepGraphFaceEvidence {
    /// Whether it describes one of the faces counted by `topology_counts`.
    pub(super) fn is_within(&self, topology_counts: [u32; 5]) -> bool {
        self.face_ordinal < topology_counts[2]
            && !self.corroborating_geometry_fingerprint.is_empty()
            && self.centroid_mm.into_iter().all(f64::is_finite)
            && match self.surface_kind.as_str() {
                "plane" => is_finite_unit_vector(self.unit_normal),
                "cylinder" => self.unit_normal.into_iter().all(f64::is_finite),
                _ => true,
            }
            && self.axis_origin_mm.is_some() == self.unit_axis_direction.is_some()
            && self
                .axis_origin_mm
                .is_none_or(|origin| origin.into_iter().all(f64::is_finite))
            && self.unit_axis_direction.is_none_or(is_finite_unit_vector)
    }
}

impl ExactBRepGraphEdgeEvidence {
    /// Whether it describes one of the edges counted by `topology_counts`.
    pub(super) fn is_within(&self, topology_counts: [u32; 5]) -> bool {
        let finite_bounds = self
            .bounds_mm
            .iter()
            .flatten()
            .all(|value| value.is_finite())
            && (0..3).all(|axis| self.bounds_mm[0][axis] <= self.bounds_mm[1][axis]);
        self.edge_ordinal < topology_counts[1]
            && !self.curve_kind.is_empty()
            && self.length_mm.is_finite()
            && self.length_mm >= 0.0
            // Only a degenerated edge (a cone apex, a sphere pole) has no length.
            && (self.length_mm == 0.0) == (self.curve_kind == "degenerate")
            && self.centroid_mm.into_iter().all(f64::is_finite)
            && finite_bounds
            && self.circle_radius_mm.is_some() == (self.curve_kind == "circle")
            && self.axis_origin_mm.is_some() == self.unit_axis_direction.is_some()
            && self.axis_origin_mm.is_some()
                == matches!(self.curve_kind.as_str(), "line" | "circle")
            && self
                .circle_radius_mm
                .is_none_or(|radius| radius.is_finite() && radius > 0.0)
            && self
                .axis_origin_mm
                .is_none_or(|origin| origin.into_iter().all(f64::is_finite))
            && self.unit_axis_direction.is_none_or(is_finite_unit_vector)
            && self
                .adjacent_face_ordinals
                .iter()
                .all(|ordinal| *ordinal < topology_counts[2])
    }
}
