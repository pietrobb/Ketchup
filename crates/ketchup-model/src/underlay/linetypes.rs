//! Linetypes given in Kečup to the lines, arcs, circles and polylines of an underlay's
//! drawing (Peťo 2026-12-08, bod 7b): continuous, dashed, dash-dot and divide as AutoCAD's
//! `acadiso.lin` defines them, and those of an AutoCAD `.LIN` file or made in Kečup. Kept
//! in [`UnderlayEdits::linetyped_objects`] with the definitions in
//! [`UnderlayEdits::linetypes`], drawn with them, and written back as the entity's groups
//! 6 and 48 with an LTYPE record for each definition the drawing lacks.
//!
//! A pattern is in pattern units, as a `.LIN` file and an LTYPE record give it; drawn, a
//! unit is [`UnderlayLines::pattern_unit_mm`] times the object's linetype scale, as
//! AutoCAD draws it. ByLayer, like a lineweight ByLayer, draws the layer's pattern
//! ([`super::by_layer`]), or keeps the one the object was read with where the lines do
//! not keep the layers'.

use std::collections::BTreeMap;

use super::edits::{UnderlayEdits, UnderlayObjectError, top_level, with_edits};
use super::style::LineStyle;
use super::weights::takes_lineweight;
use super::{UnderlayId, UnderlayLines, UnderlayPlanError};
use crate::document::{CommandBatch, Snapshot};

/// Group 6's ByLayer: the linetype of the object's layer.
pub const BY_LAYER: &str = "BYLAYER";
/// A line without dashes, which every drawing defines.
pub const CONTINUOUS: &str = "CONTINUOUS";

/// The most dashes, gaps and dots an LTYPE record holds.
pub const MAX_PATTERN: usize = 12;
/// The longest name a drawing gives a table record.
const MAX_NAME: usize = 255;

/// A linetype's definition: its description and its pattern of dashes (> 0), gaps (< 0)
/// and dots (0) in pattern units, repeated from the start of each line.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Linetype {
    pub description: String,
    pub pattern: Vec<f64>,
}

impl Linetype {
    /// Whether a drawing can hold it: 1 to [`MAX_PATTERN`] finite lengths, not all dots,
    /// and a description of one line.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        (1..=MAX_PATTERN).contains(&self.pattern.len())
            && self.pattern.iter().all(|length| length.is_finite())
            && self.pattern.iter().any(|length| *length != 0.0)
            && !self.description.contains(['\n', '\r'])
    }
}

/// The linetype given to an object: `name` (upper case; [`BY_LAYER`], [`CONTINUOUS`] or
/// one of [`UnderlayEdits::linetypes`]), or `None` to keep the one it was read with; and
/// its linetype scale (group 48).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ObjectLinetype {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub scale: f64,
}

/// Original DXF records, not edits. Keep unused definitions too: a paste may reference one.
#[derive(Clone, Debug, Default)]
pub(crate) struct ReadLinetypes {
    pub(crate) definitions: BTreeMap<String, Linetype>,
    lines: BTreeMap<u32, ObjectLinetype>,
}

impl ReadLinetypes {
    pub(crate) fn set_named_lines(&mut self, lines: BTreeMap<u32, (String, f64)>) {
        self.lines = lines
            .into_iter()
            .map(|(id, (name, scale))| {
                (
                    id,
                    ObjectLinetype {
                        name: Some(name),
                        scale,
                    },
                )
            })
            .collect();
    }

    pub(super) fn is_empty(&self) -> bool {
        self.definitions.is_empty() && self.lines.is_empty()
    }

    pub(super) fn has_lwpolyline(&self, objects: &super::UnderlayObjects) -> bool {
        self.lines.keys().any(|&id| {
            objects
                .objects
                .get(super::objects::index(id))
                .is_some_and(|o| o.kind.name() == "LWPOLYLINE")
        })
    }

    pub(super) fn encode(&self, bytes: &mut Vec<u8>) {
        use super::{objects::push_text, push_count};
        push_count(bytes, self.definitions.len());
        for (name, lt) in &self.definitions {
            push_text(bytes, name);
            push_text(bytes, &lt.description);
            push_count(bytes, lt.pattern.len());
            for length in &lt.pattern {
                bytes.extend_from_slice(&length.to_le_bytes());
            }
        }
        // Only named records enter this map, through set_named_lines or decode.
        push_count(bytes, self.lines.len());
        for (id, lt) in &self.lines {
            bytes.extend_from_slice(&id.to_le_bytes());
            push_text(bytes, lt.name.as_deref().unwrap_or(""));
            bytes.extend_from_slice(&lt.scale.to_le_bytes());
        }
    }

    pub(super) fn decode(
        reader: &mut super::Reader<'_>,
        objects: &super::UnderlayObjects,
        version: usize,
    ) -> Result<Self, super::UnderlayLinesError> {
        use super::{UnderlayLinesError::InvalidStyle, f64_at, objects::read_text};
        let mut read = Self::default();
        for _ in 0..reader.count()? {
            let name = read_text(reader)?;
            let description = read_text(reader)?;
            let count = reader.count()?;
            if count > MAX_PATTERN
                || !is_record_name(&name)
                || matches!(name.as_str(), BY_LAYER | CONTINUOUS)
            {
                return Err(InvalidStyle);
            }
            let pattern = reader.take(count, 8)?.chunks_exact(8).map(f64_at).collect();
            let lt = Linetype {
                description,
                pattern,
            };
            if !lt.is_valid() || read.definitions.insert(name, lt).is_some() {
                return Err(InvalidStyle);
            }
        }
        let count = reader.count()?;
        if count > objects.objects.len() {
            return Err(InvalidStyle);
        }
        for _ in 0..count {
            let at = reader.count()?;
            let id = u32::try_from(at)
                .map_err(|_out_of_range: std::num::TryFromIntError| InvalidStyle)?;
            let name = read_text(reader)?;
            let scale = f64_at(reader.take(1, 8)?);
            if objects.objects.get(at).is_none_or(|o| match o.kind.name() {
                "LINE" | "ARC" => false,
                "CIRCLE" => version < 16 || o.parent.is_some(),
                "LWPOLYLINE" => version < 17 || o.parent.is_some(),
                _ => true,
            }) || !is_record_name(&name)
                || !scale.is_finite()
                || scale <= 0.0
            {
                return Err(InvalidStyle);
            }
            let lt = ObjectLinetype {
                name: Some(name),
                scale,
            };
            if read.lines.insert(id, lt).is_some() {
                return Err(InvalidStyle);
            }
        }
        Ok(read)
    }
}

impl UnderlayLines {
    #[must_use]
    pub fn read_linetype(&self, id: u32) -> Option<&ObjectLinetype> {
        self.read_linetypes.lines.get(&id)
    }

    #[must_use]
    pub fn read_linetype_definition(&self, name: &str) -> Option<&Linetype> {
        self.read_linetypes.definitions.get(name)
    }
}

/// The linetypes Kečup offers, as `acadiso.lin` defines them, in millimetres.
#[must_use]
pub fn standard_linetypes() -> Vec<(&'static str, Linetype)> {
    let linetype = |description: &str, pattern: &[f64]| Linetype {
        description: description.to_owned(),
        pattern: pattern.to_vec(),
    };
    vec![
        (
            "DASHED",
            linetype(
                "Dashed __ __ __ __ __ __ __ __ __ __ __ __ __ _",
                &[12.7, -6.35],
            ),
        ),
        (
            "DASHDOT",
            linetype(
                "Dash dot __ . __ . __ . __ . __ . __ . __ . __",
                &[12.7, -6.35, 0.0, -6.35],
            ),
        ),
        (
            "DIVIDE",
            linetype(
                "Divide ____ . . ____ . . ____ . . ____ . . ____",
                &[12.7, -6.35, 0.0, -6.35, 0.0, -6.35],
            ),
        ),
    ]
}

/// Whether a drawing may name a table record `name`: 1 to 255 characters, none of those
/// AutoCAD keeps out of a name.
#[must_use]
pub fn is_record_name(name: &str) -> bool {
    !name.trim().is_empty()
        && name.chars().count() <= MAX_NAME
        && !name.contains([
            '<', '>', '/', '\\', '"', ':', ';', '?', '*', '|', ',', '=', '`',
        ])
        && !name.chars().any(char::is_control)
}

/// The linetypes of an AutoCAD `.LIN` file, in its order; those with shapes or texts
/// (`[...]` in their pattern) are not read but named in `complex`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LinFile {
    pub linetypes: Vec<(String, Linetype)>,
    pub complex: Vec<String>,
}

/// Why a `.LIN` file was not read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinError {
    /// Line `line` (from 1) is no linetype's name, description or pattern as a `.LIN`
    /// file writes them.
    Malformed { line: usize },
    /// The pattern of line `line` has a length that is no number.
    NotANumber {
        line: usize,
        source: std::num::ParseFloatError,
    },
    /// Linetype `name`'s pattern is no pattern a drawing can hold.
    InvalidPattern { name: String },
    /// The file defines no linetype Kečup reads.
    NoLinetype,
}

impl std::fmt::Display for LinError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Malformed { line } => write!(
                formatter,
                "line {line} is not a linetype as a .LIN file writes one: *NAME,description and then A,dash,gap,..."
            ),
            Self::NotANumber { line, source } => {
                write!(
                    formatter,
                    "line {line} has a length that is no number: {source}"
                )
            }
            Self::InvalidPattern { name } => write!(
                formatter,
                "the pattern of {name} needs 1 to {MAX_PATTERN} numbers, not all of them 0"
            ),
            Self::NoLinetype => formatter.write_str("the file defines no linetype Kečup reads"),
        }
    }
}

impl std::error::Error for LinError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::NotANumber { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// Reads `text`, an AutoCAD `.LIN` file: each linetype a line `*NAME,description` and a
/// line `A,dash,gap,...` (the `A` may be left out); `;` starts a comment. A name defined
/// twice keeps the first definition, as AutoCAD loads it.
pub fn parse_lin(text: &str) -> Result<LinFile, LinError> {
    let mut file = LinFile::default();
    let mut header: Option<(usize, String, String)> = None;
    for (at, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let number = at + 1;
        let line = line.trim();
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        if let Some(head) = line.strip_prefix('*') {
            // A name whose pattern is missing.
            if let Some((line, _, _)) = header {
                return Err(LinError::Malformed { line });
            }
            let (name, description) = head.split_once(',').unwrap_or((head, ""));
            let name = name.trim().to_ascii_uppercase();
            if !is_record_name(&name) {
                return Err(LinError::Malformed { line: number });
            }
            header = Some((number, name, description.trim().to_owned()));
            continue;
        }
        let Some((_, name, description)) = header.take() else {
            return Err(LinError::Malformed { line: number });
        };
        if line.contains('[') {
            file.complex.push(name);
            continue;
        }
        let numbers = line
            .strip_prefix(['A', 'a'])
            .map_or(line, |rest| rest.trim_start().trim_start_matches(','));
        let pattern = numbers
            .split(',')
            .map(|number| number.trim().parse::<f64>())
            .collect::<Result<Vec<_>, _>>()
            .map_err(|source| LinError::NotANumber {
                line: number,
                source,
            })?;
        let linetype = Linetype {
            description,
            pattern,
        };
        if !linetype.is_valid() {
            return Err(LinError::InvalidPattern { name });
        }
        if !file.linetypes.iter().any(|(known, _)| *known == name) {
            file.linetypes.push((name, linetype));
        }
    }
    if let Some((line, _, _)) = header {
        return Err(LinError::Malformed { line });
    }
    if file.linetypes.is_empty() && file.complex.is_empty() {
        return Err(LinError::NoLinetype);
    }
    Ok(file)
}

/// What to give objects: linetype `name` (any case), defined by `definition` (one of
/// [`standard_linetypes`], of a `.LIN` file or made in Kečup; needed where the underlay
/// does not define it yet, and defining it anew where it does), or `None` to keep each
/// object's own; at linetype scale `scale`, or each its present one when `None`.
#[derive(Clone, Debug, PartialEq)]
pub struct GivenLinetype {
    pub name: Option<String>,
    pub definition: Option<Linetype>,
    pub scale: Option<f64>,
}

/// One batch, so one Undo step, that gives the top-level objects `ids` of the drawing of
/// underlay `id`, whose lines as drawn now are `lines`, the linetype `given`. Those that
/// take none (texts, dimensions, fills, inserts) are passed over; refused when none of
/// them takes one, for a name a drawing cannot hold or the underlay does not define, a
/// definition a drawing cannot hold, or a scale not finite and above zero.
pub fn plan_underlay_linetype(
    snapshot: &Snapshot,
    id: UnderlayId,
    lines: &UnderlayLines,
    ids: &[u32],
    given: &GivenLinetype,
) -> Result<CommandBatch, UnderlayObjectError> {
    let underlay = snapshot
        .underlay(id)
        .ok_or(UnderlayObjectError::Plan(UnderlayPlanError::NotFound(id)))?;
    let objects = &lines.objects().objects;
    if objects.is_empty() {
        return Err(UnderlayObjectError::NoObjects);
    }
    if ids.is_empty() {
        return Err(UnderlayObjectError::Empty);
    }
    if given
        .scale
        .is_some_and(|scale| !(scale.is_finite() && scale > 0.0))
    {
        return Err(UnderlayObjectError::InvalidLinetypeScale);
    }
    let mut edits = underlay.edits.clone();
    let name = given.name.as_deref().map(str::to_ascii_uppercase);
    if let Some(name) = &name {
        let invalid = || UnderlayObjectError::InvalidLinetype(name.clone());
        if !is_record_name(name) {
            return Err(invalid());
        }
        // A definition given defines it anew, for every object of that name.
        if name != BY_LAYER && name != CONTINUOUS {
            match &given.definition {
                Some(definition) if definition.is_valid() => {
                    edits.linetypes.insert(name.clone(), definition.clone());
                }
                None if edits.linetypes.contains_key(name) => {}
                _ => return Err(invalid()),
            }
        }
    }
    let mut given_any = false;
    for object_id in ids {
        if !takes_lineweight(top_level(objects, *object_id)?) {
            continue;
        }
        let present = edits.linetyped_objects.get(object_id);
        let linetype = ObjectLinetype {
            name: name
                .clone()
                .or_else(|| present.and_then(|present| present.name.clone())),
            scale: given
                .scale
                .or_else(|| present.map(|present| present.scale))
                .unwrap_or(1.0),
        };
        edits.linetyped_objects.insert(*object_id, linetype);
        given_any = true;
    }
    if !given_any {
        return Err(UnderlayObjectError::NoLineForLinetype);
    }
    Ok(with_edits(underlay, edits))
}

impl UnderlayEdits {
    /// Defines the linetype `name` as `linetype` for lines added to `before`, these edits
    /// without them; refused when an object there is drawn in another pattern of that name.
    pub(super) fn define_linetype(
        &mut self,
        before: &UnderlayEdits,
        name: &str,
        linetype: &Linetype,
    ) -> Result<(), UnderlayObjectError> {
        let known = self.linetypes.get(name);
        if known.is_some_and(|known| known.pattern == linetype.pattern) {
            return Ok(());
        }
        let used = known.is_some()
            && (before.linetyped_objects.iter()).any(|(id, given)| {
                given.name.as_deref() == Some(name) && !before.removed_objects.contains(id)
            });
        if used {
            return Err(UnderlayObjectError::LinetypeDefinedOtherwise(
                name.to_owned(),
            ));
        }
        self.linetypes.insert(name.to_owned(), linetype.clone());
        Ok(())
    }
}

/// Whether `edits` give linetypes a drawing can hold: each object's a name defined or
/// ByLayer or continuous, at a scale finite and above zero, each definition valid.
pub(super) fn are_valid(edits: &UnderlayEdits) -> bool {
    edits
        .linetypes
        .iter()
        .all(|(name, linetype)| is_record_name(name) && linetype.is_valid())
        && edits.linetyped_objects.values().all(|linetype| {
            linetype.scale.is_finite()
                && linetype.scale > 0.0
                && linetype.name.as_ref().is_none_or(|name| {
                    name == BY_LAYER || name == CONTINUOUS || edits.linetypes.contains_key(name)
                })
        })
}

impl UnderlayLines {
    /// Millimetres a linetype's pattern unit draws at linetype scale 1 in this drawing:
    /// its `$LTSCALE` times the millimetres of its unit; 1 for a drawing read before
    /// Kečup kept it.
    #[must_use]
    pub fn pattern_unit_mm(&self) -> f64 {
        self.pattern_unit_mm.unwrap_or(1.0)
    }

    /// Keeps `unit` as [`Self::pattern_unit_mm`]; one not finite or not above zero is 1.
    pub fn set_pattern_unit_mm(&mut self, unit: f64) {
        self.pattern_unit_mm = Some(unit).filter(|unit| super::is_pattern_unit(*unit));
    }

    /// Draws each object of `edits.linetyped_objects` not taken out, and all it placed,
    /// with its linetype: one of the edits' definitions at its scale, continuous, or the
    /// pattern it was read with, by its scale, when ByLayer or kept.
    pub(super) fn relinetyped(&mut self, edits: &UnderlayEdits) {
        if edits.linetyped_objects.is_empty() {
            return;
        }
        let unit = self.pattern_unit_mm();
        // Each pattern drawn, or how much an object's own is scaled, told apart by index.
        let mut drawn = Vec::<Option<Vec<f64>>>::new();
        let mut scaled = Vec::<f64>::new();
        let mut keys = BTreeMap::<u32, usize>::new();
        for (id, linetype) in &edits.linetyped_objects {
            let definition = linetype.name.as_ref().and_then(|name| {
                if name == CONTINUOUS {
                    Some(Vec::new())
                } else {
                    let pattern = &edits.linetypes.get(name)?.pattern;
                    Some(
                        pattern
                            .iter()
                            .map(|length| length * linetype.scale * unit)
                            .collect(),
                    )
                }
            });
            if definition.is_none() && linetype.scale == 1.0 {
                continue;
            }
            keys.insert(*id, drawn.len());
            drawn.push(definition);
            scaled.push(linetype.scale);
        }
        self.restyled(
            |id| keys.get(&id).copied(),
            |style, key| LineStyle {
                pattern_mm: drawn[key].clone().unwrap_or_else(|| {
                    style
                        .pattern_mm
                        .iter()
                        .map(|length| length * scaled[key])
                        .collect()
                }),
                ..style.clone()
            },
        );
    }
}
