use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GeometryErrorCode {
    InvalidParameter,
    InvalidProfile,
    NonFiniteParameter,
    NoGeometricChange,
    DegenerateOperation,
    InvalidShape,
    BackendException,
    NullResult,
}

impl GeometryErrorCode {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InvalidParameter => "invalid_parameter",
            Self::InvalidProfile => "invalid_profile",
            Self::NonFiniteParameter => "non_finite_parameter",
            Self::NoGeometricChange => "no_geometric_change",
            Self::DegenerateOperation => "degenerate_operation",
            Self::InvalidShape => "invalid_shape",
            Self::BackendException => "backend_exception",
            Self::NullResult => "null_result",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct GeometryError {
    pub code: GeometryErrorCode,
    pub diagnostic: String,
    pub operation: &'static str,
    pub input_digest: String,
    pub backend_fingerprint: &'static str,
}

impl fmt::Display for GeometryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.code.as_str(), self.diagnostic)
    }
}

impl std::error::Error for GeometryError {}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds3 {
    pub min: Point3,
    pub max: Point3,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FaceEvidence {
    pub ordinal: u32,
    pub surface_kind: String,
    pub area_mm2: f64,
    pub centroid_mm: Point3,
    pub normal: Point3,
    pub axis_origin_mm: Option<Point3>,
    pub axis_direction: Option<Point3>,
    pub bounds_mm: Bounds3,
    pub edge_count: u32,
    pub edge_ordinals: Vec<u32>,
    pub geometric_fingerprint: String,
    /// A cone's axis and its oriented normal at one point of the face; the
    /// normal makes the same angle with the axis everywhere on the cone.
    pub cone: Option<ConeEvidence>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ConeEvidence {
    pub axis_direction: Point3,
    pub normal: Point3,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EdgeEvidence {
    pub ordinal: u32,
    pub curve_kind: String,
    pub length_mm: f64,
    pub centroid_mm: Point3,
    pub bounds_mm: Bounds3,
    pub closed: bool,
    pub circle_radius_mm: Option<f64>,
    pub axis_origin_mm: Option<Point3>,
    pub axis_direction: Option<Point3>,
    pub adjacent_face_ordinals: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TopologyEvidence {
    pub vertex_count: u32,
    pub edge_count: u32,
    pub wire_count: u32,
    pub face_count: u32,
    pub shell_count: u32,
    pub solid_count: u32,
    pub volume_mm3: f64,
    /// Unit-density mass properties; `None` for bodies without a solid volume.
    pub mass: Option<ketchup_geometry::mass::MassProperties>,
    pub bounds_mm: Bounds3,
    pub faces: Vec<FaceEvidence>,
    pub edges: Vec<EdgeEvidence>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HistoryEvidence {
    pub semantic_role: Option<String>,
    pub relation: String,
    pub source_element_id: String,
    pub output_face_ordinal: Option<u32>,
    pub output_edge_ordinal: Option<u32>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HalfLapParticipant {
    A,
    B,
}

impl HalfLapParticipant {
    #[must_use]
    pub const fn token(self) -> &'static str {
        match self {
            Self::A => "a",
            Self::B => "b",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HalfLapFaceRole {
    Contact,
    WestWall,
    EastWall,
}

impl HalfLapFaceRole {
    #[must_use]
    pub const fn token(self) -> &'static str {
        match self {
            Self::Contact => "contact",
            Self::WestWall => "wall.west",
            Self::EastWall => "wall.east",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HalfLapNotchSpec {
    pub joint_id: u64,
    pub participant: HalfLapParticipant,
    pub removed: BoxSpec,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HalfLapFaceEvidence {
    pub joint_id: u64,
    pub participant: HalfLapParticipant,
    pub role: HalfLapFaceRole,
    pub face_ordinal: u32,
    pub lineage_digest: String,
    pub geometric_fingerprint: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HistoryConfidence {
    Complete,
    Partial,
    None,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StabilityClass {
    Guaranteed,
    HistoryTracked,
    Heuristic,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SubshapeRef {
    pub document_id: String,
    pub producer_feature_id: String,
    pub semantic_role: String,
    pub source_element_id: String,
    pub expected_type: String,
    pub stability_class: StabilityClass,
    pub backend_fingerprint: String,
    pub lineage_digest: String,
    pub corroborating_geometry_fingerprint: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ReferenceResolution {
    Resolved {
        face_ordinal: u32,
        migrated_backend: bool,
    },
    ResolvedEdge {
        edge_ordinal: u32,
        migrated_backend: bool,
    },
    Ambiguous {
        candidate_ordinals: Vec<u32>,
    },
    Lost,
    QuarantinedMigration {
        reason: String,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct GeometryDiagnostic {
    pub code: &'static str,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ToleranceReport {
    pub profile: &'static str,
    pub shape_valid: bool,
    pub accepted_exact_solid: bool,
}

/// One triangle of a derived display mesh, tagged with the ordinal of the
/// exact face it was tessellated from so shading and picking can stay per-face.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExactMeshTriangle {
    pub vertex_indices: [u32; 3],
    pub face_ordinal: u32,
}

/// A derived, non-canonical display mesh of an exact body.
#[derive(Clone, Debug, PartialEq)]
pub struct ExactTessellation {
    pub vertices_mm: Vec<[f64; 3]>,
    pub triangles: Vec<ExactMeshTriangle>,
    /// The surface's outward unit normal at each vertex; zero where it has none.
    pub normals: Vec<[f32; 3]>,
    /// The triangle sides, by vertices, along edges where two faces meet smoothly.
    pub smooth_sides: Vec<[u32; 2]>,
}

pub const EXACT_VOLUME_MESH_SCHEMA: &str = "ketchup.exact-volume-mesh.v1";

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExactVolumeMeshOptions {
    pub surface_deflection_mm: f64,
    pub angular_deflection_rad: f64,
    pub max_tetrahedra: u32,
    pub max_relative_volume_error: f64,
    pub min_tetrahedron_quality: f64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExactVolumeMeshTetrahedron {
    pub vertex_indices: [u32; 4],
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExactVolumeMesh {
    pub schema: &'static str,
    pub source_result_fingerprint: String,
    pub request_digest: String,
    pub mesh_fingerprint: String,
    pub vertices_mm: Vec<[f64; 3]>,
    pub tetrahedra: Vec<ExactVolumeMeshTetrahedron>,
    pub boundary_triangles: Vec<ExactMeshTriangle>,
    pub exact_volume_mm3: f64,
    pub tetrahedral_volume_mm3: f64,
    pub relative_volume_error: f64,
    pub minimum_signed_volume_mm3: f64,
    pub minimum_quality: f64,
    pub maximum_edge_ratio: f64,
}

/// Solid-set relation computed from OCCT BRep common volume and distance.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExactPairRelation {
    /// Strictly positive common solid volume, including full containment.
    Penetrating,
    /// No common volume and distance at most the requested contact tolerance.
    Touching,
    /// No common volume and distance greater than the contact tolerance.
    Separated,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExactPairQueryResult {
    pub relation: ExactPairRelation,
    pub common_volume_mm3: f64,
    /// Twice the volume over the surface area of the thickest common solid:
    /// the thickness of a thin slab, so how deep the bodies overlap there.
    /// Positive exactly when the common volume is.
    pub common_thickness_mm: f64,
    /// Area of zero-volume common faces; positive only for face contact.
    pub common_contact_area_mm2: f64,
    /// `common_contact_area_mm2` by the left body's outward normal.
    pub contact_patches: Vec<ContactPatch>,
    /// Minimum solid-set distance; zero for penetrating/contained bodies.
    pub distance_mm: f64,
}

pub struct ExactBody {
    pub(super) native: cxx::UniquePtr<ffi::NativeOperationResult>,
    pub result_fingerprint: String,
    pub topology: TopologyEvidence,
}

impl fmt::Debug for ExactBody {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ExactBody")
            .field("result_fingerprint", &self.result_fingerprint)
            .field("topology", &self.topology)
            .finish_non_exhaustive()
    }
}

/// A shape an import left out of the part it belongs to, and why.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RejectedShape {
    /// Its position among the shapes the part is made of, from 0.
    pub ordinal: u32,
    /// "solid", "shell", "face", ...
    pub kind: String,
    /// The number of the source entity it was read from: STEP `#n`, IGES `Dn`.
    pub source_entity: Option<u32>,
    pub reason: String,
}

pub struct ExactOpOutput {
    pub body: ExactBody,
    pub topology_history: Vec<HistoryEvidence>,
    pub tolerance_report: ToleranceReport,
    pub diagnostics: Vec<GeometryDiagnostic>,
    pub input_digest: String,
    pub backend_fingerprint: &'static str,
    pub history_confidence: HistoryConfidence,
    /// What an imported part left out; empty for every other operation.
    pub rejected_shapes: Vec<RejectedShape>,
    /// The shapes of an imported part kept only after a repair, each `reason`
    /// saying what was wrong and what was done; empty for every other
    /// operation.
    pub repaired_shapes: Vec<RejectedShape>,
}

/// What the native shape of one face is charged in memory: its surface, wires,
/// parameter curves and a display triangulation once one was made.
const NATIVE_BYTES_PER_FACE: usize = 16 * 1024;
/// What the native shape of one edge is charged: its 3D curve and the
/// parameter curves on its faces.
const NATIVE_BYTES_PER_EDGE: usize = 2 * 1024;
const NATIVE_BYTES_PER_VERTEX: usize = 256;

impl ExactOpOutput {
    /// The memory a kept output is charged: its evidence as allocated plus
    /// its native shape at a fixed charge per face, edge and vertex. Not a
    /// measurement; it grows with the body, so a cache of outputs can hold a
    /// byte budget instead of only a count.
    #[must_use]
    pub fn retained_bytes(&self) -> usize {
        let topology = &self.body.topology;
        let native = usize::try_from(topology.face_count)
            .unwrap_or(usize::MAX)
            .saturating_mul(NATIVE_BYTES_PER_FACE)
            .saturating_add(
                usize::try_from(topology.edge_count)
                    .unwrap_or(usize::MAX)
                    .saturating_mul(NATIVE_BYTES_PER_EDGE),
            )
            .saturating_add(
                usize::try_from(topology.vertex_count)
                    .unwrap_or(usize::MAX)
                    .saturating_mul(NATIVE_BYTES_PER_VERTEX),
            );
        self.evidence_bytes().saturating_add(native)
    }

    /// The memory a manifest part kept beside its source document is charged
    /// (review 2026-12-02 ac P3): its evidence alone while its native shape is
    /// the document's own, but all of [`Self::retained_bytes`] once a repair
    /// made the part a new shape the document does not hold.
    #[must_use]
    pub fn part_retained_bytes(&self) -> usize {
        if self.repaired_shapes.is_empty() {
            self.evidence_bytes()
        } else {
            self.retained_bytes()
        }
    }

    /// The memory its evidence takes as allocated, without its native shape:
    /// what keeping it costs where something else already holds that shape.
    #[must_use]
    pub fn evidence_bytes(&self) -> usize {
        let topology = &self.body.topology;
        let faces: usize = topology
            .faces
            .iter()
            .map(|face| {
                size_of::<FaceEvidence>()
                    + face.surface_kind.capacity()
                    + face.geometric_fingerprint.capacity()
                    + face.edge_ordinals.capacity() * size_of::<u32>()
            })
            .sum();
        let edges: usize = topology
            .edges
            .iter()
            .map(|edge| {
                size_of::<EdgeEvidence>()
                    + edge.curve_kind.capacity()
                    + edge.adjacent_face_ordinals.capacity() * size_of::<u32>()
            })
            .sum();
        let history: usize = self
            .topology_history
            .iter()
            .map(|entry| {
                size_of::<HistoryEvidence>()
                    + entry.semantic_role.as_ref().map_or(0, String::capacity)
                    + entry.relation.capacity()
                    + entry.source_element_id.capacity()
            })
            .sum();
        let diagnostics: usize = self
            .diagnostics
            .iter()
            .map(|diagnostic| size_of::<GeometryDiagnostic>() + diagnostic.message.capacity())
            .sum();
        size_of::<Self>()
            + self.body.result_fingerprint.capacity()
            + self.input_digest.capacity()
            + faces
            + edges
            + history
            + diagnostics
    }
}

impl fmt::Debug for ExactOpOutput {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ExactOpOutput")
            .field("body", &self.body)
            .field("topology_history", &self.topology_history)
            .field("tolerance_report", &self.tolerance_report)
            .field("diagnostics", &self.diagnostics)
            .field("input_digest", &self.input_digest)
            .field("backend_fingerprint", &self.backend_fingerprint)
            .field("history_confidence", &self.history_confidence)
            .field("rejected_shapes", &self.rejected_shapes)
            .field("repaired_shapes", &self.repaired_shapes)
            .finish()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExactBodyBooleanOperation {
    Cut,
    Union,
    Intersect,
    Split,
}
