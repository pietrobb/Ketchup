use crate::mesh_topology::{self, MeshTopologyError, at, numbered};
use crate::tolerance::{APPROXIMATION, MAX_COORDINATE_MM, ROUNDING};
use ketchup_tolerance::limits;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::document::{
    BodyKind, CanonicalCommand, CommandBatch, DefinitionId, FeatureId, FeatureKind, GroupId,
    IMPORTED_EXACT_BODY_SCHEMA_V3, ImportedExactBodySpec, MESH_BODY_SCHEMA_V1, MeshAuthority,
    MeshBodySpec, OccurrenceId, Snapshot, Transform,
};
use crate::graph::sha256_bytes;

pub const IMPORT_RECEIPT_SCHEMA_V1: &str = "ketchup.import-receipt.v1";
pub const MAX_IMPORT_DIAGNOSTICS: usize = 1_024;
pub const MAX_IMPORT_OUTPUTS: usize = 1_024;
/// What one receipt lists: the definition, profile and occurrence of every profile of
/// the largest drawing import; the other formats stay within [`MAX_IMPORT_OUTPUTS`].
pub const MAX_IMPORT_RECEIPT_OUTPUTS: usize = 3 * dxf::MAX_DXF_PROFILES;

#[derive(
    Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, serde::Serialize, serde::Deserialize,
)]
pub struct ImportId(pub u64);

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum ImportFormat {
    Stl,
    Dxf,
    Step,
    Iges,
    SketchupScene,
    Glb,
}

impl fmt::Display for ImportFormat {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Stl => "STL",
            Self::Dxf => "DXF",
            Self::Step => "STEP",
            Self::Iges => "IGES",
            Self::SketchupScene => "SketchUp scene",
            Self::Glb => "GLB",
        })
    }
}

#[derive(
    Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, serde::Serialize, serde::Deserialize,
)]
pub enum ImportLengthUnit {
    Millimetre,
    Centimetre,
    Metre,
    Inch,
    Foot,
    Decimetre,
    Kilometre,
    Yard,
    Mile,
}

impl ImportLengthUnit {
    #[must_use]
    pub const fn millimetres_per_unit(self) -> f64 {
        match self {
            Self::Millimetre => 1.0,
            Self::Centimetre => 10.0,
            Self::Metre => 1_000.0,
            Self::Inch => 25.4,
            Self::Foot => 304.8,
            Self::Decimetre => 100.0,
            Self::Kilometre => 1_000_000.0,
            Self::Yard => 914.4,
            Self::Mile => 1_609_344.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum ImportUnitAuthority {
    FileDeclared,
    UserDeclared,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ImportUnitDecision {
    source_unit: ImportLengthUnit,
    authority: ImportUnitAuthority,
}

impl ImportUnitDecision {
    #[must_use]
    pub const fn new(source_unit: ImportLengthUnit, authority: ImportUnitAuthority) -> Self {
        Self {
            source_unit,
            authority,
        }
    }

    #[must_use]
    pub const fn source_unit(self) -> ImportLengthUnit {
        self.source_unit
    }

    #[must_use]
    pub const fn authority(self) -> ImportUnitAuthority {
        self.authority
    }

    #[must_use]
    pub fn millimetres_per_unit(self) -> f64 {
        self.source_unit.millimetres_per_unit()
    }
}

#[derive(
    Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, serde::Serialize, serde::Deserialize,
)]
pub enum ImportDiagnosticSeverity {
    Info,
    Warning,
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, serde::Serialize, serde::Deserialize)]
pub struct ImportDiagnostic {
    severity: ImportDiagnosticSeverity,
    code: String,
    subject: Option<String>,
    count: u32,
}

impl ImportDiagnostic {
    pub fn new(
        severity: ImportDiagnosticSeverity,
        code: impl Into<String>,
        subject: Option<String>,
        count: u32,
    ) -> Result<Self, ImportContractError> {
        let code = code.into();
        validate_text(&code)?;
        if subject
            .as_deref()
            .is_some_and(|value| validate_text(value).is_err())
            || count == 0
        {
            return Err(ImportContractError::InvalidDiagnostic);
        }
        Ok(Self {
            severity,
            code,
            subject,
            count,
        })
    }

    #[must_use]
    pub const fn severity(&self) -> ImportDiagnosticSeverity {
        self.severity
    }

    #[must_use]
    pub fn code(&self) -> &str {
        &self.code
    }

    #[must_use]
    pub fn subject(&self) -> Option<&str> {
        self.subject.as_deref()
    }

    #[must_use]
    pub const fn count(&self) -> u32 {
        self.count
    }
}

#[derive(
    Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, serde::Serialize, serde::Deserialize,
)]
pub enum ImportOutputRef {
    Definition(DefinitionId),
    Feature(FeatureId),
    Occurrence(OccurrenceId),
    Group(GroupId),
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ImportReceipt {
    schema: String,
    id: ImportId,
    format: ImportFormat,
    source_sha256: [u8; 32],
    source_byte_len: u64,
    source_name: String,
    units: ImportUnitDecision,
    parser_id: String,
    parser_version: String,
    diagnostics: Vec<ImportDiagnostic>,
    outputs: Vec<ImportOutputRef>,
}

impl ImportReceipt {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: ImportId,
        format: ImportFormat,
        source_sha256: [u8; 32],
        source_byte_len: u64,
        source_name: impl Into<String>,
        units: ImportUnitDecision,
        parser_id: impl Into<String>,
        parser_version: impl Into<String>,
        diagnostics: Vec<ImportDiagnostic>,
        outputs: Vec<ImportOutputRef>,
    ) -> Result<Self, ImportContractError> {
        let receipt = Self {
            schema: IMPORT_RECEIPT_SCHEMA_V1.to_owned(),
            id,
            format,
            source_sha256,
            source_byte_len,
            source_name: source_name.into(),
            units,
            parser_id: parser_id.into(),
            parser_version: parser_version.into(),
            diagnostics,
            outputs,
        };
        receipt.validate()?;
        Ok(receipt)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn from_source_bytes(
        id: ImportId,
        format: ImportFormat,
        source_bytes: &[u8],
        source_name: impl Into<String>,
        units: ImportUnitDecision,
        parser_id: impl Into<String>,
        parser_version: impl Into<String>,
        diagnostics: Vec<ImportDiagnostic>,
        outputs: Vec<ImportOutputRef>,
    ) -> Result<Self, ImportContractError> {
        Self::new(
            id,
            format,
            sha256_bytes(source_bytes),
            source_bytes.len() as u64,
            source_name,
            units,
            parser_id,
            parser_version,
            diagnostics,
            outputs,
        )
    }

    pub fn validate(&self) -> Result<(), ImportContractError> {
        if self.schema != IMPORT_RECEIPT_SCHEMA_V1 || self.id.0 == 0 {
            return Err(ImportContractError::InvalidIdentity);
        }
        if self.source_byte_len == 0 {
            return Err(ImportContractError::InvalidSource);
        }
        validate_text(&self.source_name)?;
        if self.source_name.contains(['/', '\\']) {
            return Err(ImportContractError::InvalidSource);
        }
        validate_text(&self.parser_id)?;
        validate_text(&self.parser_version)?;
        if self.diagnostics.len() > MAX_IMPORT_DIAGNOSTICS
            || self.diagnostics.windows(2).any(|pair| pair[0] >= pair[1])
        {
            return Err(ImportContractError::DiagnosticsNotCanonical);
        }
        if self.outputs.is_empty()
            || self.outputs.len() > MAX_IMPORT_RECEIPT_OUTPUTS
            || self.outputs.windows(2).any(|pair| pair[0] >= pair[1])
            || self.outputs.iter().any(|output| match output {
                ImportOutputRef::Definition(id) => id.0 == 0,
                ImportOutputRef::Feature(id) => id.0 == 0,
                ImportOutputRef::Occurrence(id) => id.0 == 0,
                ImportOutputRef::Group(id) => id.0 == 0,
            })
        {
            return Err(ImportContractError::OutputsNotCanonical);
        }
        Ok(())
    }

    #[must_use]
    pub fn schema(&self) -> &str {
        &self.schema
    }

    #[must_use]
    pub const fn id(&self) -> ImportId {
        self.id
    }

    #[must_use]
    pub const fn format(&self) -> ImportFormat {
        self.format
    }

    #[must_use]
    pub const fn source_sha256(&self) -> &[u8; 32] {
        &self.source_sha256
    }

    #[must_use]
    pub const fn source_byte_len(&self) -> u64 {
        self.source_byte_len
    }

    #[must_use]
    pub fn source_name(&self) -> &str {
        &self.source_name
    }

    #[must_use]
    pub const fn units(&self) -> ImportUnitDecision {
        self.units
    }

    #[must_use]
    pub fn parser_id(&self) -> &str {
        &self.parser_id
    }

    #[must_use]
    pub fn parser_version(&self) -> &str {
        &self.parser_version
    }

    #[must_use]
    pub fn diagnostics(&self) -> &[ImportDiagnostic] {
        &self.diagnostics
    }

    #[must_use]
    pub fn outputs(&self) -> &[ImportOutputRef] {
        &self.outputs
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ImportContractError {
    InvalidIdentity,
    InvalidSource,
    InvalidText,
    InvalidDiagnostic,
    DiagnosticsNotCanonical,
    OutputsNotCanonical,
    InvalidEvidence,
}

impl fmt::Display for ImportContractError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::InvalidIdentity => "import identity is invalid",
            Self::InvalidSource => "import source identity is invalid",
            Self::InvalidText => "import metadata text is invalid",
            Self::InvalidDiagnostic => "import diagnostic is invalid",
            Self::DiagnosticsNotCanonical => "import diagnostics are not canonical",
            Self::OutputsNotCanonical => "import outputs are not canonical",
            Self::InvalidEvidence => "imported result evidence is invalid",
        })
    }
}

impl std::error::Error for ImportContractError {}

pub(crate) mod dxf;
pub use dxf::*;
mod sketchup_scene;
pub use sketchup_scene::*;
mod glb;
pub use glb::*;
mod iges;
pub use iges::*;

pub const STEP_PARSER_ID: &str = "ketchup-occt-step";
pub const STEP_PARSER_VERSION: &str = "2";
pub const STEP_XDE_PARSER_VERSION: &str = "3";

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct StepImportEvidence {
    pub source_sha256: [u8; 32],
    pub source_byte_len: u64,
    pub source_unit: ImportLengthUnit,
    pub result_fingerprint: String,
    pub body_kind: BodyKind,
    pub solid_count: u32,
    pub topology_counts: [u32; 5],
    pub area_mm2: f64,
    pub volume_mm3: f64,
    pub bounds_mm: [[f64; 3]; 2],
    pub backend: String,
    pub tolerance: String,
}

/// How many units in the last place an imported body's volume and area may
/// lie from the recorded ones, and its bounds, and still be the same body.
/// A document saved where libm rounded differently (MSVC's before ADR 0010)
/// records them a few last bits away from what a correctly rounded libm
/// evaluates now; anything further is another body.
pub const IMPORTED_MEASURE_ULPS: u64 = 8;
pub const IMPORTED_BOUNDS_ULPS: u64 = 1;

/// `value` as an integer that orders like it, one apart per representable
/// step, -0.0 one below +0.0 (EX-60): each ordinal is one value, so
/// [`ulps_from`] reaches every value [`within_ulps`] takes, both zeros too.
fn ulp_ordinal(value: f64) -> i64 {
    let bits = value.to_bits().cast_signed();
    if bits < 0 {
        -(bits & i64::MAX) - 1
    } else {
        bits
    }
}

/// Whether two finite values are at most `ulps` representable steps apart.
#[must_use]
pub fn within_ulps(a: f64, b: f64, ulps: u64) -> bool {
    a.is_finite()
        && b.is_finite()
        && (i128::from(ulp_ordinal(a)) - i128::from(ulp_ordinal(b))).unsigned_abs()
            <= u128::from(ulps)
}

/// The finite value `steps` representable steps from `value`.
#[must_use]
pub fn ulps_from(value: f64, steps: i64) -> Option<f64> {
    if !value.is_finite() {
        return None;
    }
    let ordinal = ulp_ordinal(value).checked_add(steps)?;
    let bits = if ordinal < 0 {
        -(ordinal + 1) | i64::MIN
    } else {
        ordinal
    };
    Some(f64::from_bits(bits.cast_unsigned())).filter(|stepped| stepped.is_finite())
}

impl StepImportEvidence {
    /// Whether `other` is the same imported body: equal, or equal but for the
    /// last bits of volume, area and bounds ([`IMPORTED_MEASURE_ULPS`]). The
    /// result fingerprints are then not compared, as they hash those bits.
    #[must_use]
    pub fn is_same_body_as(&self, other: &Self) -> bool {
        self == other
            || (self.source_sha256 == other.source_sha256
                && self.source_byte_len == other.source_byte_len
                && self.source_unit == other.source_unit
                && self.body_kind == other.body_kind
                && self.solid_count == other.solid_count
                && self.topology_counts == other.topology_counts
                && self.backend == other.backend
                && self.tolerance == other.tolerance
                && within_ulps(self.volume_mm3, other.volume_mm3, IMPORTED_MEASURE_ULPS)
                && within_ulps(self.area_mm2, other.area_mm2, IMPORTED_MEASURE_ULPS)
                && self
                    .bounds_mm
                    .as_flattened()
                    .iter()
                    .zip(other.bounds_mm.as_flattened())
                    .all(|(a, b)| within_ulps(*a, *b, IMPORTED_BOUNDS_ULPS)))
    }
}

/// A shape the exact worker left out of a part it read: its position among
/// the part's shapes from 0, its kind ("solid", ...), the source entity it
/// was read from (STEP `#n`, IGES `Dn`) and why.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ImportRejectedShape {
    pub ordinal: u32,
    pub kind: String,
    pub source_entity: Option<u32>,
    pub reason: String,
}

/// A part of an exact source the worker could not read, and why.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ImportRejectedPart {
    pub index: u32,
    pub name: String,
    pub reason: String,
}

impl ImportRejectedShape {
    /// "solid 2 (entity #720) encloses no volume", the entity written as its
    /// format writes it: [`STEP_ENTITY`] or [`IGES_ENTITY`] before its number.
    #[must_use]
    pub fn describe(&self, entity_prefix: char) -> String {
        let entity = self
            .source_entity
            .map(|entity| format!(" (entity {entity_prefix}{entity})"))
            .unwrap_or_default();
        format!(
            "{} {}{entity} {}",
            self.kind,
            u64::from(self.ordinal) + 1,
            self.reason
        )
    }
}

/// `text` as a diagnostic subject: control characters as spaces, cut at a
/// character boundary to the text limit.
fn diagnostic_subject(text: &str) -> String {
    let mut subject = String::new();
    for character in text.chars() {
        let character = if character.is_control() {
            ' '
        } else {
            character
        };
        if subject.len() + character.len_utf8() > limits::TEXT_BYTES {
            break;
        }
        subject.push(character);
    }
    subject
}

/// Repair lines an imported body keeps at most; past them one line counts
/// the rest.
pub const MAX_REPAIR_LINES: usize = 32;

/// What an import repaired in a part to keep it, as the body records it
/// (`ImportedExactBodySpec::repairs`): one line per shape, each within the
/// text limit, and past [`MAX_REPAIR_LINES`] one line counting the rest.
#[must_use]
pub fn repair_record(shapes: &[ImportRejectedShape], entity_prefix: char) -> Vec<String> {
    let mut lines = shapes
        .iter()
        .take(MAX_REPAIR_LINES)
        .map(|shape| diagnostic_subject(&shape.describe(entity_prefix)))
        .collect::<Vec<_>>();
    if shapes.len() > MAX_REPAIR_LINES {
        lines.push(format!(
            "and {} more shapes repaired",
            shapes.len() - MAX_REPAIR_LINES
        ));
    }
    lines
}

/// A part of the document its import repaired: the part's name and what was
/// repaired, as production and statics name it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepairedPart {
    pub definition_id: DefinitionId,
    pub name: String,
    pub repairs: Vec<String>,
}

/// Every part of `snapshot` whose imported body its import repaired, by
/// definition.
#[must_use]
pub fn repaired_parts(snapshot: &Snapshot) -> Vec<RepairedPart> {
    snapshot
        .features()
        .filter_map(|feature| match feature.kind() {
            FeatureKind::ImportedExactBody(spec) if !spec.repairs.is_empty() => {
                Some(RepairedPart {
                    definition_id: feature.definition_id(),
                    name: snapshot
                        .definition(feature.definition_id())
                        .map_or_else(|| feature.name().to_owned(), |d| d.name().to_owned()),
                    repairs: spec.repairs.clone(),
                })
            }
            _ => None,
        })
        .collect()
}

/// What a STEP entity number is written after: "#720".
pub const STEP_ENTITY: char = '#';
/// What an IGES directory entry number is written after: "D720".
pub const IGES_ENTITY: char = 'D';

/// Refusals named one by one before the rest are only counted.
const MAX_NAMED_REFUSALS: usize = 256;

/// One warning per part the worker could not read and per shape it left out
/// of a part it read, each naming the part and the reason; equal ones are
/// counted together, and past `MAX_NAMED_REFUSALS` the rest of a code are
/// counted in one warning without a subject.
fn refusal_diagnostics<'a>(
    prefix: &str,
    entity_prefix: char,
    rejected_parts: &[ImportRejectedPart],
    parts: impl Iterator<Item = (&'a str, &'a [ImportRejectedShape])>,
) -> Result<Vec<ImportDiagnostic>, ImportContractError> {
    let lines = refusal_lines(entity_prefix, rejected_parts, parts)
        .into_iter()
        .enumerate()
        .map(|(line, subject)| {
            let code = if line < rejected_parts.len() {
                format!("{prefix}_part_refused")
            } else {
                format!("{prefix}_shape_refused")
            };
            (code, subject)
        });
    counted_diagnostics(ImportDiagnosticSeverity::Warning, lines)
}

/// One note per shape an import kept only after repairing it, naming the
/// part, the shape and the repair; counted like [`refusal_diagnostics`].
fn repair_diagnostics<'a>(
    prefix: &str,
    entity_prefix: char,
    parts: impl Iterator<Item = (&'a str, &'a [ImportRejectedShape])>,
) -> Result<Vec<ImportDiagnostic>, ImportContractError> {
    let code = format!("{prefix}_shape_repaired");
    let lines = refusal_lines(entity_prefix, &[], parts)
        .into_iter()
        .map(|subject| (code.clone(), subject));
    counted_diagnostics(ImportDiagnosticSeverity::Info, lines)
}

/// One diagnostic per (code, subject), equal ones counted together, and past
/// `MAX_NAMED_REFUSALS` the rest of a code counted without a subject.
fn counted_diagnostics(
    severity: ImportDiagnosticSeverity,
    lines: impl Iterator<Item = (String, String)>,
) -> Result<Vec<ImportDiagnostic>, ImportContractError> {
    let mut counts = BTreeMap::<(String, Option<String>), u32>::new();
    for (code, subject) in lines {
        let subject = Some(diagnostic_subject(&subject)).filter(|subject| !subject.is_empty());
        let key = if counts.len() < MAX_NAMED_REFUSALS
            || counts.contains_key(&(code.clone(), subject.clone()))
        {
            (code, subject)
        } else {
            (code, None)
        };
        *counts.entry(key).or_default() += 1;
    }
    counts
        .into_iter()
        .map(|((code, subject), count)| ImportDiagnostic::new(severity, code, subject, count))
        .collect()
}

/// Whether the parts read and refused are told apart by strictly increasing,
/// disjoint indices, the evidence of each refusal valid text.
fn exact_part_indices_valid(read: &[u32], rejected: &[ImportRejectedPart]) -> bool {
    let valid_text = |value: &str| !value.is_empty() && !value.chars().any(char::is_control);
    read.windows(2).all(|pair| pair[0] < pair[1])
        && rejected
            .windows(2)
            .all(|pair| pair[0].index < pair[1].index)
        && rejected
            .iter()
            .all(|part| read.binary_search(&part.index).is_err() && valid_text(&part.name))
}

#[derive(Clone, Debug, PartialEq)]
pub struct StepXdePartEvidence {
    pub index: u32,
    pub name: String,
    pub name_from_source: bool,
    pub color: Option<[u8; 3]>,
    pub exact: StepImportEvidence,
    pub rejected_shapes: Vec<ImportRejectedShape>,
    /// Shapes kept only after a repair, each `reason` saying what was wrong
    /// and what was done.
    pub repaired_shapes: Vec<ImportRejectedShape>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StepXdeNodeEvidence {
    pub id: u32,
    pub parent_id: Option<u32>,
    pub part_index: Option<u32>,
    pub name: String,
    pub name_from_source: bool,
    pub color: Option<[u8; 3]>,
    pub transform: Transform,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StepXdeImportEvidence {
    pub source_sha256: [u8; 32],
    pub source_byte_len: u64,
    /// The parts read, by increasing index; an index of a part not read is
    /// in `rejected_parts`, and nodes placing it are left out of the import.
    pub parts: Vec<StepXdePartEvidence>,
    pub nodes: Vec<StepXdeNodeEvidence>,
    pub rejected_parts: Vec<ImportRejectedPart>,
}

impl StepXdeImportEvidence {
    /// The part read that each node places, once per node; nodes placing a
    /// part not read place nothing.
    pub fn placed_parts(&self) -> impl Iterator<Item = &StepXdePartEvidence> + Clone {
        self.nodes.iter().filter_map(|node| {
            let index = node.part_index?;
            self.parts
                .binary_search_by_key(&index, |part| part.index)
                .ok()
                .map(|position| &self.parts[position])
        })
    }

    /// Each part refused and each shape left out of a part read, as
    /// "part: reason" lines, the parts refused first, each with how many times
    /// the source places the part when more than once.
    #[must_use]
    pub fn refusals(&self) -> Vec<String> {
        placed_refusal_lines(
            STEP_ENTITY,
            &self.rejected_parts,
            self.parts.iter().map(|part| {
                (
                    part.index,
                    part.name.as_str(),
                    part.rejected_shapes.as_slice(),
                )
            }),
            |index| self.placements(index),
        )
    }

    /// Each shape kept only after a repair, as "part: shape repaired: what
    /// was wrong; what was done" lines, like [`Self::refusals`].
    #[must_use]
    pub fn repairs(&self) -> Vec<String> {
        placed_refusal_lines(
            STEP_ENTITY,
            &[],
            self.parts.iter().map(|part| {
                (
                    part.index,
                    part.name.as_str(),
                    part.repaired_shapes.as_slice(),
                )
            }),
            |index| self.placements(index),
        )
    }

    /// What the import leaves out of the source.
    #[must_use]
    pub fn left_out(&self) -> ImportLeftOut {
        ImportLeftOut::of(
            &self.rejected_parts,
            self.parts
                .iter()
                .map(|part| (part.index, part.rejected_shapes.len())),
            |index| self.placements(index),
        )
    }

    fn placements(&self, index: u32) -> usize {
        self.nodes
            .iter()
            .filter(|node| node.part_index == Some(index))
            .count()
    }
}

/// What an exact import leaves out of its source: the parts it could not read,
/// the solids and other shapes it left out of parts it read, and how many
/// placements of the source lack either.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ImportLeftOut {
    pub parts: usize,
    pub solids: usize,
    pub placements: usize,
}

impl ImportLeftOut {
    /// Whether the import holds everything the source holds.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.parts == 0 && self.solids == 0
    }

    pub(crate) fn of(
        rejected_parts: &[ImportRejectedPart],
        parts: impl Iterator<Item = (u32, usize)>,
        placements: impl Fn(u32) -> usize,
    ) -> Self {
        let mut left_out = Self {
            parts: rejected_parts.len(),
            solids: 0,
            placements: rejected_parts
                .iter()
                .map(|part| placements(part.index))
                .sum(),
        };
        for (index, shapes) in parts.filter(|(_, shapes)| *shapes > 0) {
            left_out.solids += shapes;
            left_out.placements += placements(index);
        }
        left_out
    }
}

/// [`refusal_lines`] with " (placed N times)" after a line whose part the
/// source places more than once.
pub(crate) fn placed_refusal_lines<'a>(
    entity_prefix: char,
    rejected_parts: &[ImportRejectedPart],
    parts: impl Iterator<Item = (u32, &'a str, &'a [ImportRejectedShape])>,
    placements: impl Fn(u32) -> usize,
) -> Vec<String> {
    let placed = |line: String, index: u32| match placements(index) {
        count @ 2.. => format!("{line} (placed {count} times)"),
        _ => line,
    };
    rejected_parts
        .iter()
        .map(|part| placed(format!("{}: {}", part.name, part.reason), part.index))
        .chain(
            parts
                .flat_map(|(index, name, shapes)| {
                    shapes.iter().map(move |shape| {
                        (format!("{name}: {}", shape.describe(entity_prefix)), index)
                    })
                })
                .map(|(line, index)| placed(line, index)),
        )
        .collect()
}

/// "part: reason" for each part refused, then for each shape left out.
pub(crate) fn refusal_lines<'a>(
    entity_prefix: char,
    rejected_parts: &[ImportRejectedPart],
    parts: impl Iterator<Item = (&'a str, &'a [ImportRejectedShape])>,
) -> Vec<String> {
    rejected_parts
        .iter()
        .map(|part| format!("{}: {}", part.name, part.reason))
        .chain(parts.flat_map(move |(name, shapes)| {
            shapes
                .iter()
                .map(move |shape| format!("{name}: {}", shape.describe(entity_prefix)))
        }))
        .collect()
}

/// Upper bound on a derived STEP display mesh.
///
/// The mesh is a discardable render product, not canonical state, so its
/// envelope is wider than the canonical mesh-body limits — but it is still
/// bounded so a hostile or pathological part cannot exhaust memory.
pub const MAX_STEP_MESH_TRIANGLES: u32 = 2_000_000;
pub const MAX_STEP_MESH_VERTICES: u32 = 6_000_000;
pub const STEP_MESH_MAGIC: &[u8; 12] = b"KETCHUPMESH2";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StepMeshTriangle {
    pub vertex_indices: [u32; 3],
    pub face_ordinal: u32,
}

/// How a mesh is lit and which of its sides draw no line, as the surfaces it stands for
/// run: the triangles alone cannot tell a bend from the chord of a curve.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MeshShading {
    /// The surface's outward unit normal at each vertex, zero where it has none; empty
    /// when no surface was measured.
    pub normals: Vec<[f32; 3]>,
    /// The triangle sides, by vertices, along edges where two faces meet smoothly.
    pub smooth_sides: Vec<[u32; 2]>,
}

impl MeshShading {
    /// The normal measured at `vertex`, when its surface has one.
    #[must_use]
    pub fn normal(&self, vertex: u32) -> Option<[f32; 3]> {
        let normal = *self.normals.get(usize::try_from(vertex).ok()?)?;
        normal.iter().any(|value| *value != 0.0).then_some(normal)
    }

    /// The smooth sides, each with its lower vertex first.
    #[must_use]
    pub fn smooth_edges(&self) -> BTreeSet<[u32; 2]> {
        self.smooth_sides
            .iter()
            .map(|[first, second]| [*first.min(second), *first.max(second)])
            .collect()
    }
}

/// A derived display mesh of an imported exact STEP body.
#[derive(Clone, Debug, PartialEq)]
pub struct StepImportMesh {
    pub vertices_mm: Vec<[f64; 3]>,
    pub triangles: Vec<StepMeshTriangle>,
    pub shading: Arc<MeshShading>,
}

impl StepImportMesh {
    /// Encode the mesh in the fixed little-endian transport layout.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = STEP_MESH_MAGIC.to_vec();
        bytes.extend_from_slice(&(self.vertices_mm.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&(self.triangles.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&(self.shading.smooth_sides.len() as u32).to_le_bytes());
        for coordinate in self.vertices_mm.iter().flatten() {
            bytes.extend_from_slice(&coordinate.to_le_bytes());
        }
        for triangle in &self.triangles {
            for index in triangle.vertex_indices {
                bytes.extend_from_slice(&index.to_le_bytes());
            }
            bytes.extend_from_slice(&triangle.face_ordinal.to_le_bytes());
        }
        for index in 0..self.vertices_mm.len() {
            let normal = self.shading.normals.get(index).copied().unwrap_or_default();
            for value in normal {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
        }
        for index in self.shading.smooth_sides.iter().flatten() {
            bytes.extend_from_slice(&index.to_le_bytes());
        }
        bytes
    }

    /// The bytes [`Self::encode`] makes of a mesh of these sizes.
    #[must_use]
    pub const fn encoded_len(vertices: u32, triangles: u32, smooth_sides: u32) -> u64 {
        STEP_MESH_MAGIC.len() as u64
            + 12
            + vertices as u64 * 36
            + triangles as u64 * 16
            + smooth_sides as u64 * 8
    }

    /// Decode a transported mesh, refusing anything that is not a complete,
    /// in-range, finite indexed mesh of exactly the declared size.
    pub fn decode(bytes: &[u8]) -> Result<Self, StepMeshError> {
        if bytes.len() < STEP_MESH_MAGIC.len() + 12 || !bytes.starts_with(STEP_MESH_MAGIC) {
            return Err(StepMeshError::Malformed);
        }
        let counts = &bytes[STEP_MESH_MAGIC.len()..STEP_MESH_MAGIC.len() + 12];
        let vertex_count = u32::from_le_bytes(counts[0..4].try_into().expect("four bytes"));
        let triangle_count = u32::from_le_bytes(counts[4..8].try_into().expect("four bytes"));
        let side_count = u32::from_le_bytes(counts[8..12].try_into().expect("four bytes"));
        if vertex_count == 0
            || triangle_count == 0
            || vertex_count > MAX_STEP_MESH_VERTICES
            || triangle_count > MAX_STEP_MESH_TRIANGLES
            || side_count > triangle_count * 3
        {
            return Err(StepMeshError::OutOfEnvelope);
        }
        let vertex_bytes = vertex_count as usize * 24;
        let triangle_bytes = triangle_count as usize * 16;
        if bytes.len() as u64 != Self::encoded_len(vertex_count, triangle_count, side_count) {
            return Err(StepMeshError::Malformed);
        }
        let payload = &bytes[STEP_MESH_MAGIC.len() + 12..];
        let (payload, shading) = payload.split_at(vertex_bytes + triangle_bytes);
        let (normal_bytes, side_bytes) = shading.split_at(vertex_count as usize * 12);
        let mut vertices_mm = Vec::with_capacity(vertex_count as usize);
        for vertex in payload[..vertex_bytes].chunks_exact(24) {
            let mut position = [0.0_f64; 3];
            for (axis, value) in vertex.chunks_exact(8).enumerate() {
                position[axis] = f64::from_le_bytes(value.try_into().expect("eight bytes"));
            }
            if position.iter().any(|value| !value.is_finite()) {
                return Err(StepMeshError::Malformed);
            }
            vertices_mm.push(position);
        }
        let mut triangles = Vec::with_capacity(triangle_count as usize);
        for triangle in payload[vertex_bytes..].chunks_exact(16) {
            let mut fields = [0_u32; 4];
            for (slot, value) in triangle.chunks_exact(4).enumerate() {
                fields[slot] = u32::from_le_bytes(value.try_into().expect("four bytes"));
            }
            if fields[..3].iter().any(|index| *index >= vertex_count) {
                return Err(StepMeshError::Malformed);
            }
            triangles.push(StepMeshTriangle {
                vertex_indices: [fields[0], fields[1], fields[2]],
                face_ordinal: fields[3],
            });
        }
        let normals = normal_bytes
            .as_chunks::<12>()
            .0
            .iter()
            .map(|normal| {
                [0, 4, 8].map(|at| {
                    f32::from_le_bytes([normal[at], normal[at + 1], normal[at + 2], normal[at + 3]])
                })
            })
            .collect::<Vec<_>>();
        let smooth_sides = side_bytes
            .as_chunks::<8>()
            .0
            .iter()
            .map(|side| {
                [0, 4].map(|at| {
                    u32::from_le_bytes([side[at], side[at + 1], side[at + 2], side[at + 3]])
                })
            })
            .collect::<Vec<_>>();
        if normals.iter().flatten().any(|value| !value.is_finite())
            || smooth_sides
                .iter()
                .flatten()
                .any(|index| *index >= vertex_count)
        {
            return Err(StepMeshError::Malformed);
        }
        Ok(Self {
            vertices_mm,
            triangles,
            shading: Arc::new(MeshShading {
                normals,
                smooth_sides,
            }),
        })
    }

    /// Whether every vertex sits inside the canonical bounds the import
    /// receipt already committed to, within `tolerance_mm`.
    #[must_use]
    pub fn is_within_bounds(&self, bounds_mm: [[f64; 3]; 2], tolerance_mm: f64) -> bool {
        self.vertices_mm.iter().all(|vertex| {
            (0..3).all(|axis| {
                vertex[axis] >= bounds_mm[0][axis] - tolerance_mm
                    && vertex[axis] <= bounds_mm[1][axis] + tolerance_mm
            })
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StepMeshError {
    Malformed,
    OutOfEnvelope,
}

impl fmt::Display for StepMeshError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Malformed => "imported STEP display mesh is malformed",
            Self::OutOfEnvelope => "imported STEP display mesh exceeds the bounded envelope",
        })
    }
}

impl std::error::Error for StepMeshError {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StepImportPlanError {
    Empty,
    InvalidSourceIdentity(ImportContractError),
    MissingOrAmbiguousUnits,
    InvalidWorkerEvidence,
    InvalidDiagnostic(ImportContractError),
    IdSpaceExhausted,
}

impl fmt::Display for StepImportPlanError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Empty => "STEP source is empty",
            Self::InvalidSourceIdentity(error) => {
                return write!(
                    formatter,
                    "STEP source name or provenance is invalid: {error}"
                );
            }
            Self::MissingOrAmbiguousUnits => {
                "STEP source has missing or ambiguous declared length units"
            }
            Self::InvalidWorkerEvidence => "STEP worker evidence is incomplete or invalid",
            Self::InvalidDiagnostic(error) => {
                return write!(formatter, "STEP import diagnostic is invalid: {error}");
            }
            Self::IdSpaceExhausted => "canonical import ID space is exhausted",
        })
    }
}

impl std::error::Error for StepImportPlanError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidSourceIdentity(error) | Self::InvalidDiagnostic(error) => Some(error),
            _ => None,
        }
    }
}

/// Build one detached canonical transaction for a reviewed, worker-validated exact STEP body.
pub fn plan_step_import(
    snapshot: &Snapshot,
    source: &[u8],
    source_name: &str,
    evidence: &StepImportEvidence,
) -> Result<CommandBatch, StepImportPlanError> {
    if source.is_empty() {
        return Err(StepImportPlanError::Empty);
    }
    if evidence.source_sha256 != sha256_bytes(source)
        || evidence.source_byte_len != source.len() as u64
        || !exact_body_evidence_valid(evidence)
    {
        return Err(StepImportPlanError::InvalidWorkerEvidence);
    }
    let next_id = |ids: Vec<u64>| {
        ids.into_iter()
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .filter(|id| *id != 0)
            .ok_or(StepImportPlanError::IdSpaceExhausted)
    };
    let import_id = snapshot
        .next_import_id()
        .ok_or(StepImportPlanError::IdSpaceExhausted)?;
    let definition_id = DefinitionId(next_id(
        snapshot.definitions().map(|item| item.id().0).collect(),
    )?);
    let feature_id = FeatureId(next_id(
        snapshot.features().map(|item| item.id().0).collect(),
    )?);
    let occurrence_id = OccurrenceId(next_id(
        snapshot.occurrences().map(|item| item.id().0).collect(),
    )?);
    let outputs = vec![
        ImportOutputRef::Definition(definition_id),
        ImportOutputRef::Feature(feature_id),
        ImportOutputRef::Occurrence(occurrence_id),
    ];
    let diagnostics = vec![
        ImportDiagnostic::new(
            ImportDiagnosticSeverity::Info,
            "step_exact_brep_preserved",
            None,
            1,
        ),
        ImportDiagnostic::new(
            ImportDiagnosticSeverity::Warning,
            "step_color_metadata_unavailable",
            None,
            1,
        ),
        ImportDiagnostic::new(
            ImportDiagnosticSeverity::Warning,
            "step_hierarchy_flattened",
            None,
            1,
        ),
        ImportDiagnostic::new(
            ImportDiagnosticSeverity::Warning,
            "step_name_metadata_unavailable",
            None,
            1,
        ),
    ]
    .into_iter()
    .collect::<Result<Vec<_>, _>>()
    .map_err(StepImportPlanError::InvalidDiagnostic)?;
    let units = ImportUnitDecision::new(evidence.source_unit, ImportUnitAuthority::FileDeclared);
    let receipt = ImportReceipt::from_source_bytes(
        import_id,
        ImportFormat::Step,
        source,
        source_name,
        units,
        STEP_PARSER_ID,
        STEP_PARSER_VERSION,
        diagnostics,
        outputs,
    )
    .map_err(StepImportPlanError::InvalidSourceIdentity)?;
    let display_name = source_name
        .strip_suffix(".step")
        .or_else(|| source_name.strip_suffix(".stp"))
        .or_else(|| source_name.strip_suffix(".STEP"))
        .or_else(|| source_name.strip_suffix(".STP"))
        .filter(|name| !name.is_empty())
        .unwrap_or(source_name)
        .to_owned();
    Ok(CommandBatch::new(vec![
        CanonicalCommand::CreateDefinition {
            id: definition_id,
            name: display_name.clone(),
        },
        CanonicalCommand::CreateFeature {
            id: feature_id,
            definition_id,
            name: "Imported STEP exact body".to_owned(),
            kind: FeatureKind::ImportedExactBody(ImportedExactBodySpec {
                schema: IMPORTED_EXACT_BODY_SCHEMA_V3.to_owned(),
                import_id,
                source_sha256: sha256_bytes(source),
                source_byte_len: source.len() as u64,
                source_part_index: None,
                result_fingerprint: evidence.result_fingerprint.clone(),
                body_kind: evidence.body_kind,
                solid_count: evidence.solid_count,
                topology_counts: Some(evidence.topology_counts),
                area_mm2: evidence.area_mm2,
                volume_mm3: evidence.volume_mm3,
                bounds_mm: evidence.bounds_mm,
                backend: evidence.backend.clone(),
                tolerance: evidence.tolerance.clone(),
                source_placement: None,
                repairs: Vec::new(),
            }),
        },
        CanonicalCommand::CreateOccurrence {
            id: occurrence_id,
            definition_id,
            name: display_name,
            transform: Transform::identity(),
            parent: None,
            tags: Default::default(),
            visible: true,
        },
        CanonicalCommand::RecordImport(receipt),
    ]))
}

fn exact_body_evidence_valid(evidence: &StepImportEvidence) -> bool {
    let bounds_valid = evidence
        .bounds_mm
        .iter()
        .flatten()
        .all(|value| value.is_finite())
        && (0..3).all(|axis| evidence.bounds_mm[0][axis] <= evidence.bounds_mm[1][axis]);
    let topology_valid = !evidence.topology_counts[..3].contains(&0)
        && evidence.topology_counts[4] == evidence.solid_count
        && evidence.topology_counts[..3]
            .iter()
            .map(|count| u64::from(*count))
            .sum::<u64>()
            <= crate::topology::MAX_GENERATED_TOPOLOGICAL_REFERENCES;
    let measurements_valid = evidence.area_mm2.is_finite()
        && evidence.area_mm2 > 0.0
        && match evidence.body_kind {
            BodyKind::Solid => {
                (1..=1_024).contains(&evidence.solid_count)
                    && evidence.topology_counts[3] > 0
                    && evidence.volume_mm3.is_finite()
                    && evidence.volume_mm3 > 0.0
            }
            BodyKind::Surface => {
                evidence.solid_count == 0
                    && evidence.volume_mm3.is_finite()
                    && evidence.volume_mm3.abs() <= APPROXIMATION
            }
        };
    !evidence.result_fingerprint.is_empty()
        && evidence.result_fingerprint.len() <= 128
        && topology_valid
        && measurements_valid
        && bounds_valid
        && !evidence.backend.is_empty()
        && evidence.backend.len() <= limits::TEXT_BYTES
        && !evidence.tolerance.is_empty()
        && evidence.tolerance.len() <= limits::TEXT_BYTES
}

pub fn plan_step_xde_import(
    snapshot: &Snapshot,
    source: &[u8],
    source_name: &str,
    evidence: &StepXdeImportEvidence,
) -> Result<CommandBatch, StepImportPlanError> {
    if source.is_empty() {
        return Err(StepImportPlanError::Empty);
    }
    if evidence.source_sha256 != sha256_bytes(source)
        || evidence.source_byte_len != source.len() as u64
        || evidence.parts.is_empty()
        || evidence.parts.len() > MAX_IMPORT_OUTPUTS
        || evidence.rejected_parts.len() > MAX_IMPORT_OUTPUTS
        || evidence.nodes.is_empty()
        || evidence.nodes.len() > MAX_IMPORT_OUTPUTS
    {
        return Err(StepImportPlanError::InvalidWorkerEvidence);
    }
    let source_unit = evidence.parts[0].exact.source_unit;
    let read_indices = evidence
        .parts
        .iter()
        .map(|part| part.index)
        .collect::<Vec<_>>();
    if !exact_part_indices_valid(&read_indices, &evidence.rejected_parts) {
        return Err(StepImportPlanError::InvalidWorkerEvidence);
    }
    let rejected = |part: u32| {
        evidence
            .rejected_parts
            .binary_search_by_key(&part, |rejected| rejected.index)
            .is_ok()
    };
    for part in &evidence.parts {
        if validate_text(&part.name).is_err()
            || !exact_body_evidence_valid(&part.exact)
            || part.exact.source_unit != source_unit
        {
            return Err(StepImportPlanError::InvalidWorkerEvidence);
        }
    }
    for (index, node) in evidence.nodes.iter().enumerate() {
        if node.id as usize != index
            || validate_text(&node.name).is_err()
            || node
                .parent_id
                .is_some_and(|parent| parent as usize >= index)
            || node
                .part_index
                .is_some_and(|part| read_indices.binary_search(&part).is_err() && !rejected(part))
            || node
                .parent_id
                .is_some_and(|parent| evidence.nodes[parent as usize].part_index.is_some())
        {
            return Err(StepImportPlanError::InvalidWorkerEvidence);
        }
    }
    // Where each part read lies in `parts`, by its index.
    let position = |part: u32| read_indices.binary_search(&part).ok();
    // Whether each node's subtree places any part, and any part read; children
    // come after their parent, so one pass from the end sees them first.
    let mut holds = vec![(false, false); evidence.nodes.len()];
    for (index, node) in evidence.nodes.iter().enumerate().rev() {
        let (any, read) = holds[index];
        let here = match node.part_index {
            Some(part) => (true, !rejected(part)),
            None => (any, read),
        };
        holds[index] = here;
        let parent = node
            .parent_id
            .and_then(|parent| usize::try_from(parent).ok())
            .and_then(|parent| holds.get_mut(parent));
        if let Some(parent) = parent {
            *parent = (parent.0 || here.0, parent.1 || here.1);
        }
    }
    // The nodes imported: all but those placing a part not read and the
    // groups that would be left empty by them (review 2026-11-01 EX-104), with
    // everything below a group left out: parents come before their children, so
    // one pass forward sees each parent decided (review 2026-11-02 EX-120).
    let mut kept = vec![false; evidence.nodes.len()];
    for (index, node) in evidence.nodes.iter().enumerate() {
        let (any, read) = holds[index];
        let parent_kept = node.parent_id.is_none_or(|parent| {
            usize::try_from(parent)
                .ok()
                .and_then(|parent| kept.get(parent))
                .is_some_and(|kept| *kept)
        });
        kept[index] = parent_kept && (read || !any);
    }
    let kept_nodes = evidence
        .nodes
        .iter()
        .zip(&kept)
        .filter(|(_, kept)| **kept)
        .map(|(node, _)| node)
        .collect::<Vec<_>>();
    if !evidence.nodes.iter().any(|node| node.parent_id.is_none())
        || evidence.parts.iter().any(|part| {
            !evidence
                .nodes
                .iter()
                .any(|node| node.part_index == Some(part.index))
        })
    {
        return Err(StepImportPlanError::InvalidWorkerEvidence);
    }

    let next_range = |maximum: u64, count: usize| {
        let start = maximum
            .checked_add(1)
            .filter(|value| *value != 0)
            .ok_or(StepImportPlanError::IdSpaceExhausted)?;
        if count > 0 {
            start
                .checked_add(count as u64 - 1)
                .ok_or(StepImportPlanError::IdSpaceExhausted)?;
        }
        Ok(start)
    };
    let definition_start = next_range(
        snapshot
            .definitions()
            .map(|item| item.id().0)
            .max()
            .unwrap_or(0),
        evidence.parts.len(),
    )?;
    let feature_start = next_range(
        snapshot
            .features()
            .map(|item| item.id().0)
            .max()
            .unwrap_or(0),
        evidence.parts.len(),
    )?;
    let group_count = kept_nodes
        .iter()
        .filter(|node| node.part_index.is_none())
        .count();
    let occurrence_count = kept_nodes.len() - group_count;
    let group_start = next_range(
        snapshot.groups().map(|item| item.id().0).max().unwrap_or(0),
        group_count,
    )?;
    let occurrence_start = next_range(
        snapshot
            .occurrences()
            .map(|item| item.id().0)
            .max()
            .unwrap_or(0),
        occurrence_count,
    )?;
    let import_id = snapshot
        .next_import_id()
        .ok_or(StepImportPlanError::IdSpaceExhausted)?;

    let definitions = (0..evidence.parts.len())
        .map(|index| DefinitionId(definition_start + index as u64))
        .collect::<Vec<_>>();
    let features = (0..evidence.parts.len())
        .map(|index| FeatureId(feature_start + index as u64))
        .collect::<Vec<_>>();
    let mut commands = Vec::new();
    let mut outputs = Vec::new();
    for (part, (&definition_id, &feature_id)) in
        evidence.parts.iter().zip(definitions.iter().zip(&features))
    {
        commands.push(CanonicalCommand::CreateDefinition {
            id: definition_id,
            name: part.name.clone(),
        });
        commands.push(CanonicalCommand::CreateFeature {
            id: feature_id,
            definition_id,
            name: "Imported STEP XDE exact part".to_owned(),
            kind: FeatureKind::ImportedExactBody(ImportedExactBodySpec {
                schema: IMPORTED_EXACT_BODY_SCHEMA_V3.to_owned(),
                import_id,
                source_sha256: evidence.source_sha256,
                source_byte_len: evidence.source_byte_len,
                source_part_index: Some(part.index),
                result_fingerprint: part.exact.result_fingerprint.clone(),
                body_kind: part.exact.body_kind,
                solid_count: part.exact.solid_count,
                topology_counts: Some(part.exact.topology_counts),
                area_mm2: part.exact.area_mm2,
                volume_mm3: part.exact.volume_mm3,
                bounds_mm: part.exact.bounds_mm,
                backend: part.exact.backend.clone(),
                tolerance: part.exact.tolerance.clone(),
                source_placement: None,
                repairs: repair_record(&part.repaired_shapes, STEP_ENTITY),
            }),
        });
        outputs.push(ImportOutputRef::Definition(definition_id));
        outputs.push(ImportOutputRef::Feature(feature_id));
    }

    let mut groups = BTreeMap::new();
    let mut next_group = group_start;
    let mut next_occurrence = occurrence_start;
    let mut assembly_color_flattened = 0_u32;
    for &node in &kept_nodes {
        let parent = node
            .parent_id
            .map(|id| {
                groups
                    .get(&id)
                    .copied()
                    .ok_or(StepImportPlanError::InvalidWorkerEvidence)
            })
            .transpose()?;
        if let Some(part_index) = node.part_index {
            let part_position = position(part_index).expect("kept nodes place parts read");
            let occurrence_id = OccurrenceId(next_occurrence);
            next_occurrence += 1;
            commands.push(CanonicalCommand::CreateOccurrence {
                id: occurrence_id,
                definition_id: definitions[part_position],
                name: node.name.clone(),
                transform: node.transform,
                parent,
                tags: Default::default(),
                visible: true,
            });
            let mut color = node.color;
            let mut ancestor = node.parent_id;
            while color.is_none() {
                let Some(parent_id) = ancestor else { break };
                color = evidence.nodes[parent_id as usize].color;
                ancestor = evidence.nodes[parent_id as usize].parent_id;
            }
            color = color.or(evidence.parts[part_position].color);
            if color.is_some() {
                commands.push(CanonicalCommand::SetOccurrenceColor {
                    id: occurrence_id,
                    color,
                });
            }
            outputs.push(ImportOutputRef::Occurrence(occurrence_id));
        } else {
            let group_id = GroupId(next_group);
            next_group += 1;
            if node.color.is_some() {
                assembly_color_flattened += 1;
            }
            commands.push(CanonicalCommand::CreateGroup {
                id: group_id,
                name: node.name.clone(),
                transform: node.transform,
                parent,
            });
            groups.insert(node.id, group_id);
            outputs.push(ImportOutputRef::Group(group_id));
        }
    }
    outputs.sort_unstable();

    let missing_names = evidence
        .parts
        .iter()
        .filter(|part| !part.name_from_source)
        .count()
        + kept_nodes
            .iter()
            .filter(|node| !node.name_from_source)
            .count();
    let colored_nodes = kept_nodes
        .iter()
        .filter(|node| node.color.is_some())
        .count();
    let mut diagnostics = vec![
        ImportDiagnostic::new(
            ImportDiagnosticSeverity::Info,
            "step_exact_brep_parts_preserved",
            None,
            evidence.parts.len() as u32,
        ),
        ImportDiagnostic::new(
            ImportDiagnosticSeverity::Info,
            "step_hierarchy_preserved",
            None,
            kept_nodes.len() as u32,
        ),
    ]
    .into_iter()
    .collect::<Result<Vec<_>, _>>()
    .map_err(StepImportPlanError::InvalidDiagnostic)?;
    diagnostics.extend(
        refusal_diagnostics(
            "step",
            STEP_ENTITY,
            &evidence.rejected_parts,
            evidence
                .parts
                .iter()
                .map(|part| (part.name.as_str(), part.rejected_shapes.as_slice())),
        )
        .map_err(StepImportPlanError::InvalidDiagnostic)?,
    );
    diagnostics.extend(
        repair_diagnostics(
            "step",
            STEP_ENTITY,
            evidence
                .parts
                .iter()
                .map(|part| (part.name.as_str(), part.repaired_shapes.as_slice())),
        )
        .map_err(StepImportPlanError::InvalidDiagnostic)?,
    );
    let mut add_diagnostic = |severity, code, count| {
        diagnostics.push(
            ImportDiagnostic::new(severity, code, None, count)
                .map_err(StepImportPlanError::InvalidDiagnostic)?,
        );
        Ok::<(), StepImportPlanError>(())
    };
    if colored_nodes > 0 {
        add_diagnostic(
            ImportDiagnosticSeverity::Info,
            "step_color_metadata_preserved",
            colored_nodes as u32,
        )?;
    } else {
        add_diagnostic(
            ImportDiagnosticSeverity::Warning,
            "step_color_metadata_unavailable",
            1,
        )?;
    }
    if missing_names > 0 {
        add_diagnostic(
            ImportDiagnosticSeverity::Warning,
            "step_name_metadata_unavailable",
            missing_names as u32,
        )?;
    } else {
        add_diagnostic(
            ImportDiagnosticSeverity::Info,
            "step_name_metadata_preserved",
            (evidence.parts.len() + kept_nodes.len()) as u32,
        )?;
    }
    if assembly_color_flattened > 0 {
        add_diagnostic(
            ImportDiagnosticSeverity::Warning,
            "step_assembly_color_inherited_by_leaf_instances",
            assembly_color_flattened,
        )?;
    }
    add_diagnostic(
        ImportDiagnosticSeverity::Warning,
        "step_parametric_reconstruction_unavailable",
        evidence.parts.len() as u32,
    )?;
    diagnostics.sort_unstable();
    let receipt = ImportReceipt::from_source_bytes(
        import_id,
        ImportFormat::Step,
        source,
        source_name,
        ImportUnitDecision::new(source_unit, ImportUnitAuthority::FileDeclared),
        STEP_PARSER_ID,
        STEP_XDE_PARSER_VERSION,
        diagnostics,
        outputs,
    )
    .map_err(StepImportPlanError::InvalidSourceIdentity)?;
    commands.push(CanonicalCommand::RecordImport(receipt));
    Ok(CommandBatch::new(commands))
}

fn validate_text(value: &str) -> Result<(), ImportContractError> {
    if value.is_empty() || value.len() > limits::TEXT_BYTES || value.chars().any(char::is_control) {
        Err(ImportContractError::InvalidText)
    } else {
        Ok(())
    }
}

pub const STL_PARSER_ID: &str = "ketchup-stl";
pub const STL_PARSER_VERSION: &str = "1";
const MAX_STL_ASCII_LINE_BYTES: usize = 128;
const MAX_STL_ASCII_LINES_PER_TRIANGLE: usize = 8;
// Each facet requires seven structural lines; the ASCII subset permits one
// additional blank line per facet.
const MAX_STL_ASCII_LINES: usize = (limits::MESH_TRIANGLES * MAX_STL_ASCII_LINES_PER_TRIANGLE) + 2;
/// The facets parsed between two looks at whether the parse was cancelled.
const STL_CANCEL_STRIDE: usize = 1 << 16;
const STL_AREA_EPSILON: f64 = ROUNDING * ROUNDING;
const STL_VOLUME_EPSILON: f64 = APPROXIMATION;

#[derive(Clone, Debug, PartialEq)]
pub struct ParsedStlMesh {
    vertices_mm: Vec<[f64; 3]>,
    triangles: Vec<[u32; 3]>,
    diagnostics: Vec<ImportDiagnostic>,
}

impl ParsedStlMesh {
    #[must_use]
    pub fn vertices_mm(&self) -> &[[f64; 3]] {
        &self.vertices_mm
    }

    #[must_use]
    pub fn triangles(&self) -> &[[u32; 3]] {
        &self.triangles
    }

    #[must_use]
    pub fn diagnostics(&self) -> &[ImportDiagnostic] {
        &self.diagnostics
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StlImportError {
    Empty,
    NoTriangles,
    TooManyLines,
    UnrecognizedEncoding,
    /// The header's triangle count takes `expected` bytes; the file holds `actual`.
    InvalidBinaryLength {
        triangles: u32,
        expected: u64,
        actual: u64,
    },
    InvalidAscii,
    InvalidUtf8(std::str::Utf8Error),
    InvalidNumber,
    UnitsMustBeUserDeclared,
    /// `triangles` is the count the file declares or holds, when it is known.
    TooManyTriangles {
        triangles: Option<u64>,
    },
    TooManyVertices,
    CoordinateOutOfRange,
    /// Two corners of a facet at `at`.
    DegenerateTriangle {
        at: StlPoint,
    },
    /// Two facets on the same three corners.
    DuplicateTriangle {
        corners: [StlPoint; 3],
    },
    /// An edge with one facet, or more than two.
    NonManifoldEdge {
        from: StlPoint,
        to: StlPoint,
    },
    /// The facets around the vertex `at` form more than one fan, or none.
    NonManifoldVertex {
        at: StlPoint,
    },
    /// The two facets of the edge run it in the same direction.
    InconsistentOrientation {
        from: StlPoint,
        to: StlPoint,
    },
    NonPositiveVolume,
    /// A shell wound inwards that lies in no other shell (R1202ac-STL-1302).
    InvertedShell,
    /// So many shells wound inwards, in so many others, that telling cavities from solids
    /// turned inside out would take too long.
    TooManyShells,
    /// The file holds more bytes than any STL the parser accepts.
    SourceTooLarge {
        bytes: u64,
        limit: u64,
    },
    Cancelled,
}

/// A point of an imported mesh in millimetres, as the bits of its coordinates, so a
/// refusal can name where it lies (review 2026-12-02 R1202ac §4 P3) and stay comparable.
pub type StlPoint = [u64; 3];

struct ShownPoint(StlPoint);

impl fmt::Display for ShownPoint {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [x, y, z] = self.0.map(f64::from_bits);
        write!(formatter, "({x:.3}, {y:.3}, {z:.3}) mm")
    }
}

/// The most bytes an STL the parser accepts can hold, by its first bytes `head`: one that
/// begins `solid` may be ASCII, of [`MAX_STL_ASCII_LINES`] lines of at most
/// [`MAX_STL_ASCII_LINE_BYTES`] and their line breaks; any other is binary, of at most
/// [`limits::MESH_TRIANGLES`] records. Review 2026-12-02 R1202ac-STL-1300: a 5 GB file
/// that can be no STL was read whole (5.1 GB) before it was refused.
#[must_use]
pub fn max_stl_source_bytes(head: &[u8]) -> u64 {
    let wide = |count: usize| u64::try_from(count).unwrap_or(u64::MAX);
    let binary = wide(limits::MESH_TRIANGLES)
        .saturating_mul(50)
        .saturating_add(84);
    if head.starts_with(b"solid") {
        let ascii = wide(MAX_STL_ASCII_LINES).saturating_mul(wide(MAX_STL_ASCII_LINE_BYTES) + 2);
        ascii.max(binary)
    } else {
        binary
    }
}

impl fmt::Display for StlImportError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Empty => "STL source is empty",
            Self::NoTriangles => "STL source contains no triangles",
            Self::TooManyLines => {
                return write!(
                    formatter,
                    "ASCII STL exceeds {MAX_STL_ASCII_LINES_PER_TRIANGLE} lines for each of its {} facets",
                    limits::MESH_TRIANGLES
                );
            }
            Self::UnrecognizedEncoding => "source is neither a bounded binary nor ASCII STL",
            Self::InvalidBinaryLength {
                triangles,
                expected,
                actual,
            } => {
                return write!(
                    formatter,
                    "binary STL triangle count does not match its byte length: its header \
                     declares {triangles} triangles, which take {expected} bytes, but the file \
                     holds {actual}"
                );
            }
            Self::InvalidAscii => "ASCII STL structure is malformed or contains unsupported text",
            Self::InvalidUtf8(error) => {
                return write!(formatter, "ASCII STL text is not valid UTF-8: {error}");
            }
            Self::InvalidNumber => "STL contains an invalid numeric coordinate or normal",
            Self::UnitsMustBeUserDeclared => {
                "STL has no authoritative units; choose the source length unit explicitly"
            }
            Self::TooManyTriangles { triangles } => {
                return match triangles {
                    Some(triangles) => write!(
                        formatter,
                        "STL has {triangles} triangles, more than the {} one mesh may have",
                        limits::MESH_TRIANGLES
                    ),
                    None => write!(
                        formatter,
                        "STL has more than {} triangles, the most one mesh may have",
                        limits::MESH_TRIANGLES
                    ),
                };
            }
            Self::TooManyVertices => {
                return write!(
                    formatter,
                    "STL has more than {} distinct vertices, the most one mesh may have",
                    limits::MESH_VERTICES
                );
            }
            Self::CoordinateOutOfRange => {
                "scaled STL coordinates exceed the canonical ±1,000,000 mm envelope"
            }
            Self::DegenerateTriangle { at } => {
                return write!(
                    formatter,
                    "STL contains a triangle with two corners at {}; geometry was not repaired",
                    ShownPoint(*at)
                );
            }
            Self::DuplicateTriangle { corners: [a, b, c] } => {
                return write!(
                    formatter,
                    "STL contains two facets on the corners {}, {} and {}; geometry was not \
                     repaired",
                    ShownPoint(*a),
                    ShownPoint(*b),
                    ShownPoint(*c)
                );
            }
            Self::NonManifoldEdge { from, to } => {
                return write!(
                    formatter,
                    "STL is not a closed two-manifold; every edge must have exactly two facets, \
                     but the edge from {} to {} has one or more than two",
                    ShownPoint(*from),
                    ShownPoint(*to)
                );
            }
            Self::NonManifoldVertex { at } => {
                return write!(
                    formatter,
                    "STL is not a closed two-manifold; the facets around the vertex at {} do \
                     not form one fan",
                    ShownPoint(*at)
                );
            }
            Self::InconsistentOrientation { from, to } => {
                return write!(
                    formatter,
                    "STL facet winding is inconsistent: both facets of the edge from {} to {} \
                     run it in the same direction; orientation was not silently changed",
                    ShownPoint(*from),
                    ShownPoint(*to)
                );
            }
            Self::NonPositiveVolume => {
                "STL winding does not define a strictly positive enclosed volume"
            }
            Self::InvertedShell => {
                "STL has a shell wound inwards that lies in no other shell: a solid turned \
                 inside out, not a cavity; orientation was not silently changed"
            }
            Self::TooManyShells => {
                "STL has so many shells wound inwards inside others that telling its cavities \
                 from solids turned inside out would take too long"
            }
            Self::SourceTooLarge { bytes, limit } => {
                return write!(
                    formatter,
                    "the file holds {bytes} bytes, more than the {limit} any STL it may be \
                     can hold; it was not read"
                );
            }
            Self::Cancelled => "reading the STL was cancelled",
        })
    }
}

impl StlImportError {
    /// `error` of the mesh `vertices_mm`, `triangles`, at the points it concerns. The
    /// parser numbers every corner from the vertices it keeps, so each triangle and
    /// vertex an error names is in the mesh, and no corner is out of range.
    fn located(error: MeshTopologyError, vertices_mm: &[[f64; 3]], triangles: &[[u32; 3]]) -> Self {
        let point = |vertex: u32| vertices_mm[at(vertex)].map(f64::to_bits);
        let corners = |triangle: usize| triangles[triangle];
        match error {
            MeshTopologyError::RepeatedCorner { triangle }
            | MeshTopologyError::IndexOutOfRange { triangle } => {
                let [a, b, c] = corners(triangle);
                Self::DegenerateTriangle {
                    at: point(if a == b || a == c { a } else { b }),
                }
            }
            MeshTopologyError::DuplicateTriangle { triangle } => Self::DuplicateTriangle {
                corners: corners(triangle).map(point),
            },
            MeshTopologyError::OpenEdge {
                vertices: [from, to],
            } => Self::NonManifoldEdge {
                from: point(from),
                to: point(to),
            },
            MeshTopologyError::NonManifoldVertex { vertex }
            | MeshTopologyError::UnusedVertex { vertex } => {
                Self::NonManifoldVertex { at: point(vertex) }
            }
            MeshTopologyError::InconsistentOrientation {
                vertices: [from, to],
            } => Self::InconsistentOrientation {
                from: point(from),
                to: point(to),
            },
        }
    }
}

impl std::error::Error for StlImportError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidUtf8(error) => Some(error),
            _ => None,
        }
    }
}

/// Parse an STL into detached canonical mesh data. The function never welds,
/// removes, fills, flips, or otherwise repairs source geometry.
pub fn parse_stl(
    source: &[u8],
    units: ImportUnitDecision,
) -> Result<ParsedStlMesh, StlImportError> {
    parse_stl_until(source, units, &AtomicBool::new(false))
}

/// [`parse_stl`] that stops with [`StlImportError::Cancelled`] soon after `cancelled` is
/// set, so a cancelled import of millions of facets does not parse on and hold their
/// memory (review 2026-12-02 R1202ac-STL-1300).
pub fn parse_stl_until(
    source: &[u8],
    units: ImportUnitDecision,
    cancelled: &AtomicBool,
) -> Result<ParsedStlMesh, StlImportError> {
    let stride = |done: usize| {
        if done.is_multiple_of(STL_CANCEL_STRIDE) && cancelled.load(Ordering::Relaxed) {
            Err(StlImportError::Cancelled)
        } else {
            Ok(())
        }
    };
    if source.is_empty() {
        return Err(StlImportError::Empty);
    }
    if units.authority() != ImportUnitAuthority::UserDeclared {
        return Err(StlImportError::UnitsMustBeUserDeclared);
    }

    let expected_binary_len = source.get(80..84).map(|count| {
        let count = u32::from_le_bytes(count.try_into().expect("four-byte STL count")) as usize;
        (
            count,
            count
                .checked_mul(50)
                .and_then(|size| 84_usize.checked_add(size)),
        )
    });
    let (facets, encoding) = match expected_binary_len {
        Some((count, Some(expected))) if expected == source.len() => {
            (parse_binary_stl(source, count, &stride)?, "binary")
        }
        _ if source.starts_with(b"solid") => (parse_ascii_stl(source, &stride)?, "ascii"),
        Some((count, Some(expected))) => {
            let wide = |count: usize| u64::try_from(count).unwrap_or(u64::MAX);
            return Err(StlImportError::InvalidBinaryLength {
                triangles: u32::try_from(count).unwrap_or(u32::MAX),
                expected: wide(expected),
                actual: wide(source.len()),
            });
        }
        _ => return Err(StlImportError::UnrecognizedEncoding),
    };
    if facets.is_empty() {
        return Err(StlImportError::NoTriangles);
    }
    if facets.len() > limits::MESH_TRIANGLES {
        return Err(StlImportError::TooManyTriangles {
            triangles: u64::try_from(facets.len()).ok(),
        });
    }
    normalize_and_validate_stl(facets, units.millimetres_per_unit(), encoding, &stride)
}

/// Whether the parse goes on after `done` facets: an error once cancelled.
type StlStride<'a> = dyn Fn(usize) -> Result<(), StlImportError> + 'a;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StlImportPlanError {
    Parse(StlImportError),
    InvalidSourceIdentity(ImportContractError),
    IdSpaceExhausted,
}

impl fmt::Display for StlImportPlanError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse(error) => error.fmt(formatter),
            Self::InvalidSourceIdentity(error) => {
                write!(
                    formatter,
                    "STL source name or provenance is invalid: {error}"
                )
            }
            Self::IdSpaceExhausted => formatter.write_str("canonical import ID space is exhausted"),
        }
    }
}

impl std::error::Error for StlImportPlanError {}

impl From<StlImportError> for StlImportPlanError {
    fn from(error: StlImportError) -> Self {
        Self::Parse(error)
    }
}

/// Build one detached canonical transaction for a reviewed STL import.
pub fn plan_stl_import(
    snapshot: &Snapshot,
    source: &[u8],
    source_name: &str,
    units: ImportUnitDecision,
) -> Result<CommandBatch, StlImportPlanError> {
    plan_parsed_stl_import(
        snapshot,
        parse_stl(source, units)?,
        sha256_bytes(source),
        u64::try_from(source.len()).unwrap_or(u64::MAX),
        source_name,
        units,
    )
}

/// [`plan_stl_import`] of a `mesh` already parsed with `units` from the source whose SHA-256
/// and length the caller has verified, so a reviewed import neither parses nor hashes a
/// large file again.
pub fn plan_parsed_stl_import(
    snapshot: &Snapshot,
    mesh: ParsedStlMesh,
    source_sha256: [u8; 32],
    source_byte_len: u64,
    source_name: &str,
    units: ImportUnitDecision,
) -> Result<CommandBatch, StlImportPlanError> {
    let import_id = snapshot
        .next_import_id()
        .ok_or(StlImportPlanError::IdSpaceExhausted)?;
    let definition_id = DefinitionId(next_product_id(
        snapshot.definitions().map(|item| item.id().0),
    )?);
    let feature_id = FeatureId(next_product_id(
        snapshot.features().map(|item| item.id().0),
    )?);
    let occurrence_id = OccurrenceId(next_product_id(
        snapshot.occurrences().map(|item| item.id().0),
    )?);
    let outputs = vec![
        ImportOutputRef::Definition(definition_id),
        ImportOutputRef::Feature(feature_id),
        ImportOutputRef::Occurrence(occurrence_id),
    ];
    let receipt = ImportReceipt::new(
        import_id,
        ImportFormat::Stl,
        source_sha256,
        source_byte_len,
        source_name,
        units,
        STL_PARSER_ID,
        STL_PARSER_VERSION,
        mesh.diagnostics,
        outputs,
    )
    .map_err(StlImportPlanError::InvalidSourceIdentity)?;
    let display_name = source_name
        .strip_suffix(".stl")
        .or_else(|| source_name.strip_suffix(".STL"))
        .filter(|name| !name.is_empty())
        .unwrap_or(source_name)
        .to_owned();
    Ok(CommandBatch::new(vec![
        CanonicalCommand::CreateDefinition {
            id: definition_id,
            name: display_name.clone(),
        },
        CanonicalCommand::CreateFeature {
            id: feature_id,
            definition_id,
            name: "STL mesh".to_owned(),
            kind: FeatureKind::MeshBody(MeshBodySpec {
                look: None,
                schema: MESH_BODY_SCHEMA_V1.to_owned(),
                vertices_mm: mesh.vertices_mm,
                triangles: mesh.triangles,
                authority: MeshAuthority::ImportedStl { import_id },
            }),
        },
        CanonicalCommand::CreateOccurrence {
            id: occurrence_id,
            definition_id,
            name: display_name,
            transform: Transform::identity(),
            parent: None,
            tags: Default::default(),
            visible: true,
        },
        CanonicalCommand::RecordImport(receipt),
    ]))
}

fn next_product_id(ids: impl Iterator<Item = u64>) -> Result<u64, StlImportPlanError> {
    ids.max()
        .unwrap_or(0)
        .checked_add(1)
        .filter(|id| *id != 0)
        .ok_or(StlImportPlanError::IdSpaceExhausted)
}

type StlFacet = ([[f64; 3]; 3], [f64; 3]);

fn parse_binary_stl(
    source: &[u8],
    count: usize,
    stride: &StlStride<'_>,
) -> Result<Vec<StlFacet>, StlImportError> {
    if count > limits::MESH_TRIANGLES {
        return Err(StlImportError::TooManyTriangles {
            triangles: u64::try_from(count).ok(),
        });
    }
    let mut facets = Vec::with_capacity(count);
    for (done, record) in source[84..].chunks_exact(50).enumerate() {
        stride(done)?;
        let mut values = [0.0; 12];
        for (index, value) in values.iter_mut().enumerate() {
            let start = index * 4;
            *value = f64::from(f32::from_le_bytes(
                record[start..start + 4]
                    .try_into()
                    .expect("bounded STL float"),
            ));
        }
        if values.iter().any(|value| !value.is_finite()) {
            return Err(StlImportError::InvalidNumber);
        }
        facets.push((
            [
                [values[3], values[4], values[5]],
                [values[6], values[7], values[8]],
                [values[9], values[10], values[11]],
            ],
            [values[0], values[1], values[2]],
        ));
    }
    Ok(facets)
}

fn parse_ascii_stl(source: &[u8], stride: &StlStride<'_>) -> Result<Vec<StlFacet>, StlImportError> {
    let text = std::str::from_utf8(source).map_err(StlImportError::InvalidUtf8)?;
    if !text.is_ascii() {
        return Err(StlImportError::InvalidAscii);
    }
    let mut source_line_count = 0_usize;
    for line in text.lines() {
        stride(source_line_count)?;
        source_line_count += 1;
        if source_line_count > MAX_STL_ASCII_LINES {
            return Err(StlImportError::TooManyLines);
        }
        if line.len() > MAX_STL_ASCII_LINE_BYTES {
            return Err(StlImportError::InvalidAscii);
        }
    }
    let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    let header = lines.next().ok_or(StlImportError::InvalidAscii)?;
    if header != "solid" && !header.starts_with("solid ") {
        return Err(StlImportError::InvalidAscii);
    }
    let mut facets = Vec::new();
    loop {
        let line = lines.next().ok_or(StlImportError::InvalidAscii)?;
        if line == "endsolid" || line.starts_with("endsolid ") {
            if facets.is_empty() || lines.next().is_some() {
                return Err(StlImportError::InvalidAscii);
            }
            return Ok(facets);
        }
        if facets.len() == limits::MESH_TRIANGLES {
            return Err(StlImportError::TooManyTriangles { triangles: None });
        }
        stride(facets.len())?;
        let normal = parse_ascii_vector(line, "facet normal")?;
        if lines.next() != Some("outer loop") {
            return Err(StlImportError::InvalidAscii);
        }
        let vertices = [
            parse_ascii_vector(lines.next().ok_or(StlImportError::InvalidAscii)?, "vertex")?,
            parse_ascii_vector(lines.next().ok_or(StlImportError::InvalidAscii)?, "vertex")?,
            parse_ascii_vector(lines.next().ok_or(StlImportError::InvalidAscii)?, "vertex")?,
        ];
        if lines.next() != Some("endloop") || lines.next() != Some("endfacet") {
            return Err(StlImportError::InvalidAscii);
        }
        facets.push((vertices, normal));
    }
}

fn parse_ascii_vector(line: &str, prefix: &str) -> Result<[f64; 3], StlImportError> {
    let mut values = line
        .strip_prefix(prefix)
        .filter(|rest| rest.starts_with(char::is_whitespace))
        .ok_or(StlImportError::InvalidAscii)?
        .split_whitespace()
        .map(|token| {
            token
                .parse::<f64>()
                .map_err(|_not_a_number: std::num::ParseFloatError| StlImportError::InvalidNumber)
        });
    let coordinates = [
        values.next().ok_or(StlImportError::InvalidAscii)??,
        values.next().ok_or(StlImportError::InvalidAscii)??,
        values.next().ok_or(StlImportError::InvalidAscii)??,
    ];
    if values.next().is_some() {
        return Err(StlImportError::InvalidAscii);
    }
    if coordinates.into_iter().any(|value| !value.is_finite()) {
        return Err(StlImportError::InvalidNumber);
    }
    Ok(coordinates)
}

fn normalize_and_validate_stl(
    facets: Vec<StlFacet>,
    scale: f64,
    encoding: &str,
    stride: &StlStride<'_>,
) -> Result<ParsedStlMesh, StlImportError> {
    // Corners at bit-identical scaled coordinates are one vertex. Vertices are numbered
    // as first seen, then renumbered in coordinate order, so the mesh does not depend
    // on the order of the facets.
    let mut seen = HashMap::<[u64; 3], u32>::with_capacity(facets.len() / 2 + 3);
    let mut points = Vec::<[f64; 3]>::new();
    let mut corners = Vec::with_capacity(facets.len());
    let mut normal_mismatches = 0_u32;
    for (done, (vertices, normal)) in facets.into_iter().enumerate() {
        stride(done)?;
        let mut scaled = [[0.0; 3]; 3];
        let mut triangle = [0_u32; 3];
        for ((destination, corner), source_vertex) in
            scaled.iter_mut().zip(&mut triangle).zip(vertices)
        {
            for axis in 0..3 {
                let value = source_vertex[axis] * scale;
                if !value.is_finite() || value.abs() > MAX_COORDINATE_MM {
                    return Err(StlImportError::CoordinateOutOfRange);
                }
                destination[axis] = if value == 0.0 { 0.0 } else { value };
            }
            let next = numbered(points.len());
            *corner = *seen
                .entry(destination.map(f64::to_bits))
                .or_insert_with(|| {
                    points.push(*destination);
                    next
                });
            if points.len() > limits::MESH_VERTICES {
                return Err(StlImportError::TooManyVertices);
            }
        }
        if facet_normal_disagrees(scaled, normal) {
            normal_mismatches = normal_mismatches.saturating_add(1);
        }
        corners.push(triangle);
    }
    drop(seen);
    let mut order = (0..numbered(points.len())).collect::<Vec<_>>();
    order.sort_unstable_by_key(|index| points[at(*index)].map(f64::to_bits));
    let mut renumbered = vec![0_u32; points.len()];
    for (new, old) in (0_u32..).zip(&order) {
        renumbered[at(*old)] = new;
    }
    let vertices_mm = order.iter().map(|old| points[at(*old)]).collect::<Vec<_>>();
    drop(points);
    let mut zero_area = 0_u32;
    let mut triangles = corners
        .into_iter()
        .map(|corners| {
            let triangle = corners.map(|old| renumbered[at(old)]);
            let [first, second, third] = triangle.map(|index| vertices_mm[at(index)]);
            if squared_cross(first, second, third) <= STL_AREA_EPSILON {
                zero_area = zero_area.saturating_add(1);
            }
            [
                triangle,
                [triangle[1], triangle[2], triangle[0]],
                [triangle[2], triangle[0], triangle[1]],
            ]
            .into_iter()
            .min()
            .expect("three rotations")
        })
        .collect::<Vec<_>>();
    stride(0)?;
    triangles.sort_unstable();
    stride(0)?;
    mesh_topology::check_triangles(vertices_mm.len(), &triangles)
        .and_then(|()| mesh_topology::check_closed(vertices_mm.len(), &triangles))
        .map_err(|error| StlImportError::located(error, &vertices_mm, &triangles))?;
    if mesh_topology::signed_volume_times_six(&vertices_mm, &triangles) <= STL_VOLUME_EPSILON {
        return Err(StlImportError::NonPositiveVolume);
    }
    stride(0)?;
    match mesh_topology::inverted_free_shell(&vertices_mm, &triangles) {
        mesh_topology::ShellCheck::Sound => {}
        mesh_topology::ShellCheck::Inverted(_) => return Err(StlImportError::InvertedShell),
        mesh_topology::ShellCheck::TooManyShells => return Err(StlImportError::TooManyShells),
    }

    let mut diagnostics = vec![
        ImportDiagnostic::new(
            ImportDiagnosticSeverity::Info,
            format!("stl.{encoding}"),
            None,
            1,
        )
        .expect("built-in STL diagnostic is valid"),
    ];
    for (code, count) in [
        ("stl.facet-normal-mismatch", normal_mismatches),
        ("stl.zero-area-triangle", zero_area),
    ] {
        if count > 0 {
            diagnostics.push(
                ImportDiagnostic::new(ImportDiagnosticSeverity::Warning, code, None, count)
                    .expect("built-in STL diagnostic is valid"),
            );
        }
    }
    diagnostics.sort();
    Ok(ParsedStlMesh {
        vertices_mm,
        triangles,
        diagnostics,
    })
}

fn squared_cross(first: [f64; 3], second: [f64; 3], third: [f64; 3]) -> f64 {
    let a = [
        second[0] - first[0],
        second[1] - first[1],
        second[2] - first[2],
    ];
    let b = [
        third[0] - first[0],
        third[1] - first[1],
        third[2] - first[2],
    ];
    let cross = ketchup_geometry::linalg::cross(a, b);
    cross.into_iter().map(|value| value * value).sum()
}

fn facet_normal_disagrees(vertices: [[f64; 3]; 3], normal: [f64; 3]) -> bool {
    let a = [
        vertices[1][0] - vertices[0][0],
        vertices[1][1] - vertices[0][1],
        vertices[1][2] - vertices[0][2],
    ];
    let b = [
        vertices[2][0] - vertices[0][0],
        vertices[2][1] - vertices[0][1],
        vertices[2][2] - vertices[0][2],
    ];
    let cross = ketchup_geometry::linalg::cross(a, b);
    let normal_length = normal.into_iter().map(|value| value * value).sum::<f64>();
    normal_length > 0.0
        && cross
            .into_iter()
            .zip(normal)
            .map(|(left, right)| left * right)
            .sum::<f64>()
            <= 0.0
}
