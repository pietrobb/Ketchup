//! Typed exact-worker protocol.
//!
//! The scheduler and the worker are one build. Every message is one CBOR-encoded
//! [`WorkerRequest`] or [`WorkerReply`] behind a little-endian `u32` byte length.
//! One handshake compares [`protocol_identity`]; there are no per-message versions,
//! so adding or changing a field is a change of the type alone.
use crate::{
    CamSimulationWireEvidence, CamSimulationWireRequest, ExactVolumeMeshWireOptions,
    StepAssemblyManifest, StepXdeWorkerEvidence, WorkerExactBRepGraphResult,
};
use ketchup_geometry::contact_patch::ContactPatch;
use ketchup_model::exact_brep_graph::{ExactBRepGraph, MAX_EXACT_BREP_GRAPH_BYTES};
use ketchup_model::graph::sha256_hex;
use ketchup_model::import::{ImportDiagnostic, ImportLengthUnit, ImportUnitDecision};
use ketchup_program::{
    Evaluated, ExactShapes, ProgramError, ProgramModel, Refined, Report, SourceLines,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::OnceLock;

/// A maximal graph plus bounded request metadata (CAM motions, source paths): the largest
/// request the exact worker reads. The program worker reads any frame, under its memory limit.
pub const MAX_REQUEST_FRAME_BYTES: usize = MAX_EXACT_BREP_GRAPH_BYTES + 1024 * 1024;
/// Bulky meshes travel through files named in the request, not through replies.
pub const MAX_REPLY_FRAME_BYTES: usize = 16 * 1024 * 1024;

/// Digest of the sources that define every wire type, shared by both sides of one build.
pub fn protocol_identity() -> &'static str {
    static IDENTITY: OnceLock<String> = OnceLock::new();
    IDENTITY.get_or_init(|| {
        sha256_hex(
            concat!(
                env!("CARGO_PKG_VERSION"),
                include_str!("protocol.rs"),
                include_str!("lib.rs")
            )
            .as_bytes(),
        )
    })
}

/// An imported source file the worker re-verifies by SHA-256 before reading.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct SourceFile {
    pub sha256: String,
    pub path: PathBuf,
}

/// A graph with the imported sources its `ImportedExact` nodes reference, in node order.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct GraphInput {
    pub graph: ExactBRepGraph,
    pub sources: Vec<SourceFile>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub enum WorkerRequest {
    Hello,
    EvaluateGraph(GraphInput),
    TessellateGraph {
        input: GraphInput,
        result_fingerprint: String,
        output: PathBuf,
    },
    VolumeMeshGraph {
        input: GraphInput,
        result_fingerprint: String,
        options: ExactVolumeMeshWireOptions,
        output: PathBuf,
    },
    ExportGraphStep {
        input: GraphInput,
        result_fingerprint: String,
        output: PathBuf,
    },
    /// The control net of the single-face surface the graph makes, which a
    /// control-point move names its point by (R1120ac-EXA-900).
    SurfaceControlNet(GraphInput),
    SimulateCam {
        graph: ExactBRepGraph,
        request: Box<CamSimulationWireRequest>,
    },
    InspectStepXde(SourceFile),
    InspectStepPart {
        source: SourceFile,
        part_index: Option<u32>,
    },
    TessellateStepPart {
        source: SourceFile,
        part_index: Option<u32>,
        output: PathBuf,
    },
    ExportStepXdePart {
        source: SourceFile,
        part_index: u32,
        result_fingerprint: String,
        output: PathBuf,
    },
    ConvertStepXdeToIges {
        source: SourceFile,
        output: PathBuf,
        /// The occurrences the source places, which the IGES writes one root
        /// each: the request is given time for them (review 2026-10-18 EX-9).
        occurrences: usize,
    },
    InspectIgesXde(SourceFile),
    InspectIgesPart {
        source: SourceFile,
        part_index: Option<u32>,
    },
    TessellateIgesPart {
        source: SourceFile,
        part_index: Option<u32>,
        output: PathBuf,
    },
    AssembleStep {
        manifest: StepAssemblyManifest,
        sources: Vec<PathBuf>,
        output: PathBuf,
    },
    /// Starts a batch of pair queries; loaded graphs are addressed by slot.
    PairBegin,
    PairLoad(GraphInput),
    PairQuery(Box<PairQuery>),
    PairEnd,
    /// Runs a user's rule program. Only the program worker gets it: a process of
    /// its own in a job with a memory limit, killed on cancel and at the deadline.
    EvaluateProgram(ProgramInput),
    /// Checks an evaluated program (collisions, relations, loads, bill of
    /// materials). Only the program worker gets it: on a large model this costs
    /// far more than the evaluation and has no bound of its own (review PRG-1).
    ReportProgram(Box<EvaluatedProgram>),
    /// The report of an edit whose exact check follows: only the collisions,
    /// which say what that check cleared, not the issues and relations it
    /// re-derives anyway.
    ReportBeforeExact(Box<EvaluatedProgram>),
    /// Re-derives a report's issues and relations with exact answers: it costs
    /// as much as the checks of the report (review 2026-10-15 N-4).
    RefineReport(Box<RefineInput>),
    /// Reads a DWG file as DXF. Only the program worker gets it, for the same
    /// reason: the reader allocates what a damaged file declares.
    ConvertDwg(DwgInput),
    /// Reads a SketchUp file as GLB, in the program worker for the same reason: the
    /// reader allocates what a damaged file declares and recurses over its nesting.
    ConvertSkp(SkpInput),
    /// Reads a DXF or DWG drawing as underlay lines. Only the program worker gets it: an
    /// underlay keeps every line it reads, bounded by the worker's limits alone.
    ReadUnderlay(UnderlayInput),
    /// Writes a drawing read as an underlay back as DXF with what was changed of it. The
    /// program worker gets it for the same reason: the source is read again whole.
    WriteUnderlay(Box<UnderlayWriteInput>),
    /// Test hooks: a native exception, a long job, a hard crash and one block of memory.
    Exception,
    Sleep {
        milliseconds: u64,
    },
    Crash,
    Allocate {
        bytes: u64,
        /// How long the worker holds the block before it answers.
        hold: std::time::Duration,
    },
}

/// A surface's control net: `u_count` rows of `v_count` points (v fastest), each
/// with its weight, and the distance within which a move's `from_mm` names a point.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct SurfaceControlNetWire {
    pub result_fingerprint: String,
    pub u_count: u32,
    pub v_count: u32,
    pub points_mm: Vec<[f64; 3]>,
    pub weights: Vec<f64>,
    pub match_tolerance_mm: f64,
}

/// Row-major local-to-world affine placements of two loaded slots.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct PairQuery {
    pub left: usize,
    pub right: usize,
    pub tolerance_mm: f64,
    /// Zero-based face ordinals on evaluated local bodies; None retains solid-pair semantics.
    pub faces: Option<[u32; 2]>,
    pub left_transform: [f64; 16],
    pub right_transform: [f64; 16],
    /// See `ExactPairCandidate::let_in`.
    pub let_in: Option<[[f64; 16]; 2]>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub enum WorkerReply {
    Hello {
        protocol: String,
    },
    Done,
    Graph(WorkerExactBRepGraphResult),
    Mesh(MeshReceipt),
    VolumeMesh(VolumeMeshReceipt),
    Exported(ExportReceipt),
    ControlNet(SurfaceControlNetWire),
    Cam(CamSimulationWireEvidence),
    Xde(StepXdeWorkerEvidence),
    ImportPart(WorkerImportPart),
    PairLoaded {
        slot: usize,
    },
    Pair(PairMeasure),
    Program(Box<ProgramOutcome>),
    Report(Box<ReportOutcome>),
    Refined(Box<RefineOutcome>),
    Dwg(Box<DwgOutcome>),
    Skp(Box<SkpOutcome>),
    Underlay(Box<UnderlayOutcome>),
    UnderlayWritten(Box<UnderlayWriteOutcome>),
    Failure(WorkerFailure),
    /// The result did not fit one reply frame; the worker stays usable.
    TooLarge {
        faces: Option<u64>,
    },
}

impl WorkerReply {
    /// What the worker answers instead of this reply when it does not fit one frame.
    pub fn too_large(&self) -> Self {
        let faces = |counts: &[u32; 5]| u64::from(counts[2]);
        Self::TooLarge {
            faces: match self {
                Self::Graph(result) => Some(faces(&result.topology_counts)),
                Self::ImportPart(part) => Some(faces(&part.topology_counts)),
                Self::Xde(evidence) => Some(
                    evidence
                        .parts
                        .iter()
                        .map(|part| faces(&part.topology_counts))
                        .sum(),
                ),
                _ => None,
            },
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct DwgInput {
    #[serde(with = "cbor_bytes")]
    pub dwg: Vec<u8>,
    /// The DXF text goes to this file, not into the reply: a large drawing's DXF
    /// is more than one reply frame holds.
    pub output: PathBuf,
    /// A DXF of more group-code pairs is refused instead of written, so the caller
    /// never reads a DXF its import refuses.
    pub max_pairs: usize,
}

/// [`ketchup_dwg::dwg_to_dxf`] on the wire, its DXF text being in the request's `output`.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub enum DwgOutcome {
    Converted {
        dxf_sha256: String,
        version: String,
        /// Record type and count of every kind of record the read left out.
        skipped: Vec<(String, usize)>,
    },
    Refused(DwgRefusal),
}

/// A [`ketchup_dwg::DwgError`] on the wire, with its facts as fields.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum DwgRefusal {
    DxfTooLarge {
        limit: usize,
    },
    /// The DXF has more group-code pairs than the caller's `max_pairs`.
    TooManyPairs {
        limit: usize,
    },
    NothingRead {
        diagnostic: Option<String>,
    },
    /// acadrust refused the file or panicked reading it: the error's report
    /// with its cause, which does not cross the process boundary as a type.
    Reader {
        report: String,
    },
}

impl From<ketchup_dwg::DwgError> for DwgRefusal {
    fn from(error: ketchup_dwg::DwgError) -> Self {
        use ketchup_dwg::DwgError;
        match error {
            DwgError::DxfTooLarge { limit } => Self::DxfTooLarge { limit },
            DwgError::NothingRead { diagnostic } => Self::NothingRead { diagnostic },
            DwgError::SectionTooLarge { .. }
            | DwgError::Library { .. }
            | DwgError::Panicked { .. } => {
                let report = std::error::Error::source(&error)
                    .map_or_else(|| error.to_string(), |cause| format!("{error}: {cause}"));
                Self::Reader { report }
            }
        }
    }
}

impl std::fmt::Display for DwgRefusal {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use ketchup_dwg::DwgError;
        match self {
            Self::DxfTooLarge { limit } => DwgError::DxfTooLarge { limit: *limit }.fmt(formatter),
            Self::TooManyPairs { limit } => write!(
                formatter,
                "the DXF of the DWG drawing has more than {limit} group-code pairs, the most a \
                 drawing import reads; import it as an underlay instead"
            ),
            Self::NothingRead { diagnostic } => DwgError::NothingRead {
                diagnostic: diagnostic.clone(),
            }
            .fmt(formatter),
            Self::Reader { report } => formatter.write_str(report),
        }
    }
}

impl std::error::Error for DwgRefusal {}

impl DwgOutcome {
    /// Converts `input.dwg` and writes its DXF text to `input.output`.
    pub(crate) fn convert(input: &DwgInput) -> Self {
        let drawing = match ketchup_dwg::dwg_to_dxf(&input.dwg, usize::MAX) {
            Ok(drawing) => drawing,
            Err(error) => return Self::Refused(error.into()),
        };
        // Lines as the import counts them: a last line needs no line break.
        let dxf = &drawing.dxf;
        let lines = dxf.iter().filter(|byte| **byte == b'\n').count()
            + usize::from(dxf.last().is_some_and(|byte| *byte != b'\n'));
        if lines / 2 > input.max_pairs {
            return Self::Refused(DwgRefusal::TooManyPairs {
                limit: input.max_pairs,
            });
        }
        if let Err(error) = std::fs::write(&input.output, &drawing.dxf) {
            return Self::Refused(DwgRefusal::Reader {
                report: format!("writing {}: {error}", input.output.display()),
            });
        }
        Self::Converted {
            dxf_sha256: sha256_hex(&drawing.dxf),
            version: drawing.version,
            skipped: drawing
                .skipped
                .into_iter()
                .map(|records| (records.record_type, records.count))
                .collect(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct SkpInput {
    #[serde(with = "cbor_bytes")]
    pub skp: Vec<u8>,
    /// The GLB goes to this file, not into the reply: a large model's GLB is more than one
    /// reply frame holds.
    pub output: PathBuf,
    /// A larger GLB is refused instead of written.
    pub max_glb_bytes: usize,
}

/// [`ketchup_skp::skp_to_glb`] on the wire, its GLB being in the request's `output`.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub enum SkpOutcome {
    Converted {
        glb_sha256: String,
        version: String,
        verified: bool,
        /// Diagnostic code and count of every kind of thing the GLB does not carry.
        left_out: Vec<(String, usize)>,
        /// Name and visibility of each tag a GLB node carries.
        tags: Vec<(String, bool)>,
        /// The index in `tags` of each GLB node's tag, by glTF node index.
        node_tags: Vec<Option<usize>>,
        /// Whether each GLB node is hidden in the file itself, by glTF node index.
        node_hidden: Vec<bool>,
    },
    Refused(SkpRefusal),
}

/// A [`ketchup_skp::SkpError`] on the wire, with its facts as fields.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub enum SkpRefusal {
    GlbTooLarge {
        limit: usize,
        size: usize,
    },
    /// OpenSKP refused the file or panicked reading it, or its GLB was not written: the
    /// error crosses the process boundary as the messages of its whole cause chain.
    Reader(ketchup_rejection::Rejection),
}

impl From<ketchup_skp::SkpError> for SkpRefusal {
    fn from(error: ketchup_skp::SkpError) -> Self {
        use ketchup_rejection::{Rejection, RejectionPhase};
        use ketchup_skp::SkpError;
        // Each failure has its own code and says what to do (R1110-SKP-403).
        let (code, reason, fix_hint) = match &error {
            SkpError::GlbTooLarge { limit, size } => {
                return Self::GlbTooLarge {
                    limit: *limit,
                    size: *size,
                };
            }
            SkpError::Read { .. } if error.is_not_sketchup() => (
                "skp.not_sketchup",
                "the file is not a SketchUp model",
                "Choose a .skp file SketchUp saved, and check that it opens in SketchUp.",
            ),
            SkpError::Read { .. } => (
                "skp.damaged",
                "the SketchUp file is damaged or holds what the reader does not know",
                SKP_REPAIR,
            ),
            SkpError::Write { .. } => (
                "skp.not_converted",
                "the SketchUp model's geometry could not be written as meshes",
                SKP_REPAIR,
            ),
            SkpError::NoFaces => (
                "skp.no_faces",
                "the SketchUp model holds no faces to import",
                "Draw or select faces in SketchUp (an import takes faces, not edges, guides, \
                 dimensions or text), save the file and import it again.",
            ),
            SkpError::Placement { .. } => (
                "skp.damaged",
                "a component or group of the SketchUp file has a placement that is not a \
                 finite transform",
                SKP_REPAIR,
            ),
            SkpError::Panicked { .. } => (
                "skp.reader_failed",
                "the SketchUp reader stopped on this file",
                "Save the file again in SketchUp (File > Save As) and import that copy; if \
                 that fails too, report the file.",
            ),
        };
        Self::Reader(
            Rejection::new(code, RejectionPhase::Request)
                .reason(reason)
                .fix_hint(fix_hint)
                .caused_by(error),
        )
    }
}

/// What to do about a SketchUp file the reader takes for damaged.
const SKP_REPAIR: &str = "Open the file in SketchUp, run Window > Model Info > Statistics > \
                          Fix Problems, save it again (File > Save As) and import that copy.";

impl SkpRefusal {
    /// The refusal of a GLB the worker converted but could not write to `output`.
    fn glb_not_written(output: &std::path::Path, error: std::io::Error) -> Self {
        Self::Reader(
            ketchup_rejection::Rejection::new(
                "skp.glb_not_written",
                ketchup_rejection::RejectionPhase::Io,
            )
            .target(output.display().to_string())
            .reason("the converted model could not be written")
            .fix_hint(
                "Free space on the disk of the temporary folder, or check it may be written \
                 to, then import again.",
            )
            .caused_by(error),
        )
    }
}

impl std::fmt::Display for SkpRefusal {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::GlbTooLarge { limit, size } => ketchup_skp::SkpError::GlbTooLarge {
                limit: *limit,
                size: *size,
            }
            .fmt(formatter),
            Self::Reader(rejection) => rejection.fmt(formatter),
        }
    }
}

impl std::error::Error for SkpRefusal {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::GlbTooLarge { .. } => None,
            Self::Reader(rejection) => Some(rejection),
        }
    }
}

impl SkpOutcome {
    /// Converts `input.skp` and writes its GLB to `input.output`.
    pub(crate) fn convert(input: &SkpInput) -> Self {
        let model = match ketchup_skp::skp_to_glb(&input.skp, input.max_glb_bytes) {
            Ok(model) => model,
            Err(error) => return Self::Refused(error.into()),
        };
        if let Err(error) = std::fs::write(&input.output, &model.glb) {
            return Self::Refused(SkpRefusal::glb_not_written(&input.output, error));
        }
        Self::Converted {
            glb_sha256: sha256_hex(&model.glb),
            version: model.version,
            verified: model.verified,
            left_out: model
                .left_out
                .into_iter()
                .map(|left_out| (left_out.code, left_out.count))
                .collect(),
            tags: model
                .tags
                .into_iter()
                .map(|tag| (tag.name, tag.visible))
                .collect(),
            node_tags: model.node_tags,
            node_hidden: model.node_hidden,
        }
    }
}

/// A drawing file to read as an underlay. Its lines go to `output`, not into the reply:
/// a large drawing's lines are more than one reply frame holds.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct UnderlayInput {
    pub source: PathBuf,
    /// The file is a DWG drawing, read as the DXF it converts to.
    pub dwg: bool,
    /// The length unit of a drawing that declares none.
    pub unit_if_unitless: Option<ImportLengthUnit>,
    /// The document's geo origin, which the lines move by when they can
    /// ([`ketchup_model::underlay::placement::geo_origin`]).
    #[serde(default)]
    pub geo_origin_mm: Option<[f64; 2]>,
    /// The code page the user chose to read a drawing before DXF 2007 in.
    #[serde(default)]
    pub code_page: Option<ketchup_model::import::DxfCodePage>,
    /// `code_page` is that of the underlay the drawing is a revision of, which a drawing
    /// of DXF 2007 or later ignores (review 2026-11-10 UL-400).
    #[serde(default)]
    pub code_page_inherited: bool,
    pub output: PathBuf,
}

/// What reading an underlay gave, its lines being in the request's `output`.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct UnderlayRead {
    /// The names of the layers of the lines, in their order.
    pub layers: Vec<String>,
    /// The layers the drawing turned off or froze.
    pub hidden_layers: Vec<String>,
    pub units: ImportUnitDecision,
    pub segments: usize,
    pub texts: usize,
    /// What the lines were moved by from the drawing's own coordinates.
    pub offset_mm: [f64; 2],
    pub diagnostics: Vec<ImportDiagnostic>,
    /// The DWG file's version and the records its read left out, by type.
    pub dwg: Option<(String, Vec<(String, usize)>)>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub enum UnderlayOutcome {
    Read(Box<UnderlayRead>),
    Refused(UnderlayRefusal),
}

/// A drawing to write back as DXF: the file it was read from, read as [`UnderlayInput`]
/// read it, its lines as the document keeps them and what was changed of them.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct UnderlayWriteInput {
    pub source: PathBuf,
    pub dwg: bool,
    pub unit_if_unitless: Option<ImportLengthUnit>,
    /// What the underlay's lines were moved by, given as the geo origin so the source reads
    /// as they were read.
    #[serde(default)]
    pub geo_origin_mm: Option<[f64; 2]>,
    /// The code page the drawing was read in by the user's choice.
    #[serde(default)]
    pub code_page: Option<ketchup_model::import::DxfCodePage>,
    /// The underlay's encoded lines, its blob.
    pub lines: PathBuf,
    /// How many layers the underlay names; lines holding more are refused.
    pub layers: usize,
    pub edits: ketchup_model::underlay::edits::UnderlayEdits,
    /// The file written: DXF, or DWG when it ends in `.dwg`.
    pub output: PathBuf,
}

/// A drawing written back to the request's output.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct UnderlayWritten {
    pub bytes: u64,
    /// The records of a DWG source its read left out, by type: they are not in the file
    /// written.
    pub skipped: Vec<(String, usize)>,
    /// The entities, none of them edited, that read as other lines than the underlay's:
    /// changed in the file since it was imported or read differently by this Kečup, not
    /// told apart; written as the file has them now (review 2026-11-04 CD-140).
    pub changed_in_file: usize,
    /// The entities the file gained since it was imported, written as it has them.
    pub added_in_file: usize,
    /// The objects not edited whose entity was deleted in the file since it was imported,
    /// left out as it has them (review 2026-11-04 r19 P3).
    #[serde(default)]
    pub removed_in_file: usize,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub enum UnderlayWriteOutcome {
    Written(UnderlayWritten),
    Refused(UnderlayRefusal),
}

/// Why a drawing was not read as an underlay, with its facts as fields.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum UnderlayRefusal {
    Dwg(DwgRefusal),
    /// The drawing written back did not convert to the DWG named as its output.
    DwgWrite(DwgRefusal),
    /// The drawing declares no length unit and none was given.
    UnitsRequired,
    /// The DXF reader refused the drawing: the error's report with its cause, which does
    /// not cross the process boundary as a type (its parse causes are not serializable).
    Dxf {
        report: String,
    },
    /// Reading the file or writing the lines failed: the `io::Error`'s report, for the
    /// same reason.
    File {
        path: PathBuf,
        report: String,
    },
    /// The changes do not go into the drawing.
    NotWritten(ketchup_model::import::DxfEditRefusal),
}

impl std::fmt::Display for UnderlayRefusal {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Dwg(refusal) => refusal.fmt(formatter),
            Self::DwgWrite(refusal) => {
                write!(formatter, "the drawing did not convert to DWG: {refusal}")
            }
            Self::UnitsRequired => formatter
                .write_str("the drawing declares no length unit; choose the unit it is drawn in"),
            Self::Dxf { report } => formatter.write_str(report),
            Self::NotWritten(refusal) => refusal.fmt(formatter),
            Self::File { path, report } => write!(formatter, "{}: {report}", path.display()),
        }
    }
}

impl std::error::Error for UnderlayRefusal {}

/// Bytes as one CBOR byte string, not an array of numbers twice their size.
mod cbor_bytes {
    use serde::{Deserializer, Serializer, de};
    use std::fmt;

    pub fn serialize<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bytes(bytes)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
        struct Bytes;
        impl de::Visitor<'_> for Bytes {
            type Value = Vec<u8>;
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a byte string")
            }
            fn visit_bytes<E: de::Error>(self, bytes: &[u8]) -> Result<Vec<u8>, E> {
                Ok(bytes.to_vec())
            }
            fn visit_byte_buf<E: de::Error>(self, bytes: Vec<u8>) -> Result<Vec<u8>, E> {
                Ok(bytes)
            }
        }
        deserializer.deserialize_byte_buf(Bytes)
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct ProgramInput {
    pub file_name: String,
    pub source: String,
    pub overrides: BTreeMap<String, f64>,
}

/// Every field of [`Evaluated`]; its JSON form leaves the reference model out,
/// the wire may not.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct EvaluatedProgram {
    model: Box<ProgramModel>,
    reference_model: Option<Box<ProgramModel>>,
    log: Vec<String>,
    unused_overrides: Vec<String>,
    part_sources: BTreeMap<String, Vec<SourceLines>>,
    #[serde(default)]
    inherited_sources: BTreeMap<String, Vec<SourceLines>>,
    #[serde(default)]
    loop_overwrites: Vec<ketchup_program::LoopOverwrite>,
}

impl From<Evaluated> for EvaluatedProgram {
    fn from(evaluated: Evaluated) -> Self {
        Self {
            model: Box::new(evaluated.model),
            reference_model: evaluated.reference_model.map(Box::new),
            log: evaluated.log,
            unused_overrides: evaluated.unused_overrides,
            part_sources: evaluated.part_sources,
            inherited_sources: evaluated.inherited_sources,
            loop_overwrites: evaluated.loop_overwrites,
        }
    }
}

impl From<EvaluatedProgram> for Evaluated {
    fn from(program: EvaluatedProgram) -> Self {
        Self {
            model: *program.model,
            reference_model: program.reference_model.map(|model| *model),
            log: program.log,
            unused_overrides: program.unused_overrides,
            part_sources: program.part_sources,
            inherited_sources: program.inherited_sources,
            loop_overwrites: program.loop_overwrites,
        }
    }
}

/// One evaluation.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub enum ProgramOutcome {
    Evaluated(EvaluatedProgram),
    Failed(ProgramError),
}

impl From<Result<Evaluated, ProgramError>> for ProgramOutcome {
    fn from(result: Result<Evaluated, ProgramError>) -> Self {
        match result {
            Ok(evaluated) => Self::Evaluated(evaluated.into()),
            Err(error) => Self::Failed(error),
        }
    }
}

impl From<ProgramOutcome> for Result<Evaluated, ProgramError> {
    fn from(outcome: ProgramOutcome) -> Self {
        match outcome {
            ProgramOutcome::Evaluated(program) => Ok(program.into()),
            ProgramOutcome::Failed(error) => Err(error),
        }
    }
}

/// [`ketchup_program::report`] of one evaluation. The report leaves out the
/// program lines of its parts; the caller has them in its evaluation.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub enum ReportOutcome {
    Reported(Box<Report>),
    /// The report did not fit its reply.
    Failed(ProgramError),
}

/// A model and the exact answers to refine its report with.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct RefineInput {
    pub model: ProgramModel,
    pub exact: ExactShapes,
}

/// [`ketchup_program::refine`] of one model.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub enum RefineOutcome {
    Refined(Box<Refined>),
    /// The issues and relations did not fit their reply.
    Failed(ProgramError),
}

/// Describes a display mesh written to the requested file.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct MeshReceipt {
    pub result_fingerprint: String,
    pub vertex_count: u32,
    pub triangle_count: u32,
    pub smooth_side_count: u32,
    pub sha256: String,
    /// The faces and edges measured on an imported body.
    #[serde(default)]
    pub faces: Vec<crate::WorkerExactBRepGraphFaceEvidence>,
    #[serde(default)]
    pub edges: Vec<crate::WorkerExactBRepGraphEdgeEvidence>,
}

/// Describes a volume mesh written to the requested file.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct VolumeMeshReceipt {
    pub result_fingerprint: String,
    pub vertex_count: u32,
    pub tetrahedron_count: u32,
    pub boundary_triangle_count: u32,
    pub sha256: String,
    pub mesh_fingerprint: String,
}

/// Describes an exchange file written to the requested path.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct ExportReceipt {
    pub result_fingerprint: String,
    pub sha256: Option<String>,
}

/// Exact evidence of one imported STEP or IGES body.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct WorkerImportPart {
    pub result_fingerprint: String,
    pub body_kind: String,
    pub topology_counts: [u32; 5],
    pub area_mm2: f64,
    pub volume_mm3: f64,
    pub bounds_mm: [[f64; 3]; 2],
    pub source_unit: String,
    pub backend: String,
    pub tolerance: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct PairMeasure {
    pub common_volume_mm3: f64,
    pub common_thickness_mm: f64,
    pub common_contact_area_mm2: f64,
    /// `common_contact_area_mm2` by the left body's outward normal.
    pub contact_patches: Vec<ContactPatch>,
    pub distance_mm: f64,
}

/// A refused or failed request. Geometry codes keep the worker usable.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct WorkerFailure {
    pub code: String,
    pub detail: Option<FailureDetail>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct FailureDetail {
    pub diagnostic: String,
    pub operation: String,
    pub input_digest: String,
    pub backend: String,
}

impl WorkerFailure {
    pub fn code(code: &str) -> Self {
        Self {
            code: code.to_owned(),
            detail: None,
        }
    }

    pub fn invalid_request() -> Self {
        Self::code("invalid_request")
    }
}

/// A frame bounded only by its u32 length prefix, which `encode_frame` refuses to overflow.
pub const ANY_FRAME_BYTES: usize = usize::MAX;

/// A frame being encoded, which refuses to grow its body past `max_bytes` and reports
/// memory it cannot get as an error.
struct BoundedFrame {
    frame: Vec<u8>,
    max_bytes: usize,
}

impl Write for BoundedFrame {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.frame.len() - 4 + bytes.len() > self.max_bytes {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("worker frame exceeds the {}-byte limit", self.max_bytes),
            ));
        }
        self.frame
            .try_reserve(bytes.len())
            .map_err(io::Error::other)?;
        self.frame.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Encodes one length-prefixed frame, refusing bodies above `max_bytes`.
pub fn encode_frame(message: &impl Serialize, max_bytes: usize) -> io::Result<Vec<u8>> {
    let mut bounded = BoundedFrame {
        frame: vec![0; 4],
        max_bytes,
    };
    ciborium::into_writer(message, &mut bounded).map_err(|error| match error {
        ciborium::ser::Error::Io(error) => error,
        ciborium::ser::Error::Value(error) => io::Error::other(error),
    })?;
    let mut frame = bounded.frame;
    let length = frame.len() - 4;
    let prefix =
        u32::try_from(length).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    frame[..4].copy_from_slice(&prefix.to_le_bytes());
    Ok(frame)
}

pub fn write_frame(
    writer: &mut impl Write,
    message: &impl Serialize,
    max_bytes: usize,
) -> io::Result<()> {
    writer.write_all(&encode_frame(message, max_bytes)?)?;
    writer.flush()
}

#[derive(Debug)]
pub enum Frame<T> {
    Message(T),
    /// The stream ended cleanly between frames.
    Closed,
    TooLarge,
    Malformed(String),
    Transport(String),
}

/// Reads one frame; the declared length is checked before the body is read.
pub fn read_frame<T: DeserializeOwned>(reader: &mut impl Read, max_bytes: usize) -> Frame<T> {
    let mut header = [0; 4];
    let mut filled = 0;
    while filled < header.len() {
        match reader.read(&mut header[filled..]) {
            Ok(0) if filled == 0 => return Frame::Closed,
            Ok(0) => return Frame::Malformed("worker frame header was truncated".to_owned()),
            Ok(read) => filled += read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Frame::Transport(error.to_string()),
        }
    }
    let length = u32::from_le_bytes(header) as usize;
    if length > max_bytes {
        return Frame::TooLarge;
    }
    let body = match read_body(reader, length) {
        Ok(body) if body.len() == length => body,
        Ok(_) => return Frame::Malformed("worker frame body was truncated".to_owned()),
        Err(error) => return Frame::Transport(error.to_string()),
    };
    let mut cursor = io::Cursor::new(body.as_slice());
    match ciborium::from_reader(&mut cursor) {
        Ok(message) if cursor.position() as usize == length => Frame::Message(message),
        Ok(_) => Frame::Malformed("worker frame has trailing bytes".to_owned()),
        Err(error) => Frame::Malformed(format!("worker frame does not decode: {error}")),
    }
}

/// Up to `length` bytes of `reader`, in memory for the bytes that arrive.
fn read_body(reader: &mut impl Read, length: usize) -> io::Result<Vec<u8>> {
    let mut body = Vec::new();
    reader.take(length as u64).read_to_end(&mut body)?;
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(message: &WorkerReply) -> Frame<WorkerReply> {
        let bytes = encode_frame(message, MAX_REPLY_FRAME_BYTES).unwrap();
        read_frame(&mut io::Cursor::new(bytes), MAX_REPLY_FRAME_BYTES)
    }

    #[test]
    fn frames_round_trip_back_to_back_and_end_cleanly() {
        let replies = [
            WorkerReply::Hello {
                protocol: protocol_identity().to_owned(),
            },
            WorkerReply::Pair(PairMeasure {
                common_volume_mm3: 0.0,
                common_thickness_mm: 0.0,
                common_contact_area_mm2: -0.0,
                contact_patches: Vec::new(),
                distance_mm: f64::MIN_POSITIVE,
            }),
            WorkerReply::Failure(WorkerFailure::invalid_request()),
        ];
        let mut stream = Vec::new();
        for reply in &replies {
            write_frame(&mut stream, reply, MAX_REPLY_FRAME_BYTES).unwrap();
        }
        let mut reader = io::Cursor::new(stream);
        for reply in &replies {
            assert!(matches!(
                read_frame::<WorkerReply>(&mut reader, MAX_REPLY_FRAME_BYTES),
                Frame::Message(read) if read == *reply
            ));
        }
        assert!(matches!(
            read_frame::<WorkerReply>(&mut reader, MAX_REPLY_FRAME_BYTES),
            Frame::Closed
        ));
        // Floating-point values keep their exact bits, including the sign of zero.
        let Frame::Message(WorkerReply::Pair(measure)) = round_trip(&replies[1]) else {
            panic!("pair measure did not round-trip");
        };
        assert_eq!(
            measure.common_contact_area_mm2.to_bits(),
            (-0.0_f64).to_bits()
        );
    }

    #[test]
    fn oversized_declared_length_is_refused_before_the_body_is_read() {
        let mut bytes = ((MAX_REPLY_FRAME_BYTES + 1) as u32).to_le_bytes().to_vec();
        bytes.extend_from_slice(b"never read");
        let mut reader = io::Cursor::new(bytes);
        assert!(matches!(
            read_frame::<WorkerReply>(&mut reader, MAX_REPLY_FRAME_BYTES),
            Frame::TooLarge
        ));
        assert_eq!(reader.position(), 4);
        assert!(encode_frame(&vec![0_u8; 64], 16).is_err());
    }

    #[test]
    fn truncated_trailing_and_foreign_frames_are_malformed() {
        let valid = encode_frame(&WorkerReply::Done, MAX_REPLY_FRAME_BYTES).unwrap();
        let mut trailing = valid.clone();
        trailing.push(0);
        trailing[..4].copy_from_slice(&((valid.len() - 3) as u32).to_le_bytes());
        let mut foreign = 3_u32.to_le_bytes().to_vec();
        foreign.extend_from_slice(b"\xff\xff\xff");
        for bytes in [
            valid[..2].to_vec(),
            valid[..valid.len() - 1].to_vec(),
            trailing,
            foreign,
        ] {
            assert!(matches!(
                read_frame::<WorkerReply>(&mut io::Cursor::new(bytes), MAX_REPLY_FRAME_BYTES),
                Frame::Malformed(_)
            ));
        }
    }

    /// A sequence of `total` zero bytes that counts how many of them were encoded.
    struct Counted {
        total: usize,
        encoded: std::cell::Cell<usize>,
    }

    impl Serialize for Counted {
        fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            serializer.collect_seq((0..self.total).map(|_| {
                self.encoded.set(self.encoded.get() + 1);
                0_u8
            }))
        }
    }

    /// Review 10-21: a frame takes memory for the bytes that arrive, not for the length
    /// its header declares, and a frame over its limit stops being encoded at the limit.
    #[test]
    fn a_frame_takes_memory_for_its_bytes_not_its_header() {
        let mut lying = io::Cursor::new(b"ten bytes!".as_slice());
        let body = read_body(&mut lying, 1 << 30).unwrap();
        assert_eq!(body, b"ten bytes!");
        assert!(
            body.capacity() < 1 << 20,
            "10 bytes took {}",
            body.capacity()
        );

        let message = Counted {
            total: 16 << 20,
            encoded: std::cell::Cell::new(0),
        };
        let refused = encode_frame(&message, 1 << 20).unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::InvalidData);
        assert!(
            message.encoded.get() <= (1 << 20) + 1,
            "{} of {} bytes were encoded",
            message.encoded.get(),
            message.total
        );
        let reply = WorkerReply::Failure(WorkerFailure::invalid_request());
        assert!(matches!(round_trip(&reply), Frame::Message(read) if read == reply));
    }

    #[test]
    fn identity_covers_the_wire_type_sources() {
        assert_eq!(protocol_identity().len(), 64);
        assert_eq!(protocol_identity(), protocol_identity());
    }
}
