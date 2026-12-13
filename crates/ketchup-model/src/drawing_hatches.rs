//! The hatches a cut is drawn with, by material, as data.
//!
//! A hatch is a property of a material: families of thin parallel lines (angle, spacing,
//! shift and dashes, all on paper, so it reads the same at 1:50 and 1:100), solid black, the
//! zigzag band of soft insulation, or the single heavy line of a membrane. The standard table is library data
//! (`library/drawing-hatches.json`, after STN 01 3420 and ISO 128-50): its hatches by name,
//! and the material names it knows. A model names its own materials, so a program says
//! which hatch each of them takes ([`HatchTable::with_materials`]); a material named as a
//! hatch takes that hatch.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::underlay::hatch_pattern::{HatchPattern, PatternLine};

pub const DRAWING_HATCHES_SCHEMA_V1: &str = "ketchup.drawing-hatches.v1";

const LIBRARY: &str = include_str!("../library/drawing-hatches.json");

/// How the cut of a material is drawn.
#[derive(Clone, Debug, PartialEq)]
pub enum Hatch {
    /// Families of thin lines, in paper millimetres from the page's origin.
    Lines(Vec<PatternLine>),
    /// Solid black.
    Solid,
    /// Soft insulation: a zigzag from face to face along its layer, as thick as the layer.
    Band,
    /// A layer too thin to hatch, drawn as one heavy line: solid black inside its outline.
    Membrane,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LineSource {
    angle_deg: f64,
    /// From one line to the next, across them.
    spacing_mm: f64,
    /// How far across its lines the family is moved off the origin.
    #[serde(default)]
    shift_mm: f64,
    #[serde(default)]
    dashes_mm: Vec<f64>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct HatchSource {
    #[serde(default)]
    lines: Vec<LineSource>,
    #[serde(default)]
    fill: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TableSource {
    schema: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    sources: Vec<String>,
    hatches: BTreeMap<String, HatchSource>,
    /// Language code → hatch name → what a legend calls the hatch in that language.
    #[serde(default)]
    labels: BTreeMap<String, BTreeMap<String, String>>,
    /// Material name → hatch name.
    #[serde(default)]
    materials: BTreeMap<String, String>,
}

/// The hatch of every material a drawing knows.
#[derive(Clone, Debug, PartialEq)]
pub struct HatchTable {
    pub name: String,
    pub sources: Vec<String>,
    hatches: BTreeMap<String, Hatch>,
    labels: BTreeMap<String, BTreeMap<String, String>>,
    materials: BTreeMap<String, String>,
}

impl HatchTable {
    /// The table shipped with Ketchup, after STN 01 3420.
    ///
    /// # Errors
    /// A [`HatchTableError`] when the library file is not a whole hatch table.
    pub fn standard() -> Result<Self, HatchTableError> {
        let source: TableSource =
            serde_json::from_str(LIBRARY).map_err(|error| HatchTableError::Json {
                line: error.line(),
                column: error.column(),
                category: error.classify(),
            })?;
        if source.schema != DRAWING_HATCHES_SCHEMA_V1 {
            return Err(HatchTableError::Schema {
                found: source.schema,
            });
        }
        let hatches = source
            .hatches
            .into_iter()
            .map(|(name, hatch)| Ok((name.clone(), hatch_of(name, hatch)?)))
            .collect::<Result<BTreeMap<_, _>, HatchTableError>>()?;
        for (language, labels) in &source.labels {
            if let Some(hatch) = labels.keys().find(|hatch| !hatches.contains_key(*hatch)) {
                return Err(HatchTableError::UnknownLabel {
                    language: language.clone(),
                    hatch: hatch.clone(),
                });
            }
        }
        Self {
            name: source.name,
            sources: source.sources,
            hatches,
            labels: source.labels,
            materials: BTreeMap::new(),
        }
        .with_materials(source.materials)
    }

    /// This table with each of `materials` (material name → hatch name) drawn with its
    /// hatch, in place of any it had.
    ///
    /// # Errors
    /// [`HatchTableError::UnknownHatch`] for a hatch the table has not got.
    pub fn with_materials(
        &self,
        materials: impl IntoIterator<Item = (String, String)>,
    ) -> Result<Self, HatchTableError> {
        let mut table = self.clone();
        for (material, hatch) in materials {
            if !table.hatches.contains_key(&hatch) {
                return Err(HatchTableError::UnknownHatch {
                    material,
                    hatch,
                    known: table.hatches.keys().cloned().collect(),
                });
            }
            table.materials.insert(material, hatch);
        }
        Ok(table)
    }

    /// The names of the hatches, in order.
    pub fn hatch_names(&self) -> impl Iterator<Item = &str> {
        self.hatches.keys().map(String::as_str)
    }

    #[must_use]
    pub fn hatch(&self, name: &str) -> Option<&Hatch> {
        self.hatches.get(name)
    }

    /// What a legend in `language` (a code such as "sk") calls the hatch `name`: its label
    /// in that language, else its name, which is English.
    #[must_use]
    pub fn label<'a>(&'a self, name: &'a str, language: &str) -> &'a str {
        self.labels
            .get(language)
            .and_then(|labels| labels.get(name))
            .map_or(name, String::as_str)
    }

    /// The hatch `material` is drawn with, and its name: the one the table gives the
    /// material, else the hatch of that name; none for a material it does not know.
    #[must_use]
    pub fn for_material(&self, material: &str) -> Option<(&str, &Hatch)> {
        let name = self
            .materials
            .get(material)
            .map_or(material, String::as_str);
        self.hatches
            .get_key_value(name)
            .map(|(name, hatch)| (name.as_str(), hatch))
    }
}

fn hatch_of(name: String, source: HatchSource) -> Result<Hatch, HatchTableError> {
    let fill = source.fill.as_deref();
    match (fill, source.lines.is_empty()) {
        (None, false) => {}
        (Some("solid"), true) => return Ok(Hatch::Solid),
        (Some("band"), true) => return Ok(Hatch::Band),
        (Some("membrane"), true) => return Ok(Hatch::Membrane),
        _ => return Err(HatchTableError::Hatch { name }),
    }
    let lines = source
        .lines
        .iter()
        .map(|line| {
            let (sin, cos) = line.angle_deg.to_radians().sin_cos();
            let across = |distance: f64| [-distance * sin, distance * cos];
            PatternLine {
                angle_deg: line.angle_deg,
                base_mm: across(line.shift_mm),
                offset_mm: across(line.spacing_mm),
                dashes_mm: line.dashes_mm.clone(),
            }
        })
        .collect::<Vec<_>>();
    let pattern = HatchPattern {
        name,
        description: String::new(),
        lines,
    };
    let positive = source
        .lines
        .iter()
        .all(|line| line.spacing_mm.is_finite() && line.spacing_mm > 0.0);
    if !positive || !pattern.is_valid() {
        return Err(HatchTableError::Hatch { name: pattern.name });
    }
    Ok(Hatch::Lines(pattern.lines))
}

/// Why a hatch table was refused.
#[derive(Clone, Debug, PartialEq)]
pub enum HatchTableError {
    /// The JSON does not have a hatch table's shape.
    Json {
        line: usize,
        column: usize,
        category: serde_json::error::Category,
    },
    Schema {
        found: String,
    },
    /// A hatch that is neither lines nor a fill.
    Hatch {
        name: String,
    },
    /// A material given a hatch the table has not got.
    UnknownHatch {
        material: String,
        hatch: String,
        known: Vec<String>,
    },
    /// A label for a hatch the table has not got.
    UnknownLabel {
        language: String,
        hatch: String,
    },
}

impl std::fmt::Display for HatchTableError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Json {
                line,
                column,
                category,
            } => write!(
                formatter,
                "the hatch table is not valid hatch table JSON ({category:?} at line {line}, column {column}); it has schema, name, sources, hatches and materials"
            ),
            Self::Schema { found } => write!(
                formatter,
                "the hatch table schema is {found:?}, not {DRAWING_HATCHES_SCHEMA_V1}"
            ),
            Self::Hatch { name } => write!(
                formatter,
                "the hatch {name:?} needs either lines, each with a finite angle, a positive spacing and dashes not all gaps, or a fill \"solid\", \"band\" or \"membrane\""
            ),
            Self::UnknownHatch {
                material,
                hatch,
                known,
            } => write!(
                formatter,
                "the material {material:?} is given the hatch {hatch:?}, which the hatch table has not got; the hatches are {}",
                known.join(", ")
            ),
            Self::UnknownLabel { language, hatch } => write!(
                formatter,
                "the hatch table labels the hatch {hatch:?} in {language:?}, but has no hatch of that name"
            ),
        }
    }
}

impl std::error::Error for HatchTableError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_standard_table_hatches_every_material_of_the_roadmap_each_its_own_way() {
        let table = HatchTable::standard().expect("the library table reads");
        let materials = [
            "solid timber",
            "glulam",
            "CLT",
            "OSB",
            "gypsum board",
            "gypsum fibre board",
            "wood fibre board",
            "mineral wool",
            "EPS",
            "XPS",
            "concrete",
            "reinforced concrete",
            "masonry",
            "gravel",
            "soil",
            "membrane",
        ];
        for material in materials {
            assert!(table.hatch(material).is_some(), "{material}");
        }
        let lined = table
            .hatches
            .iter()
            .filter_map(|(name, hatch)| match hatch {
                Hatch::Lines(lines) => Some((name, lines)),
                Hatch::Solid | Hatch::Band | Hatch::Membrane => None,
            })
            .collect::<Vec<_>>();
        for (at, (name, lines)) in lined.iter().enumerate() {
            for (other, other_lines) in &lined[at + 1..] {
                assert_ne!(lines, other_lines, "{name} and {other} look alike");
            }
        }
        assert_eq!(table.hatch("membrane"), Some(&Hatch::Membrane));
        // Soft insulation is the zigzag across its layer, hard boards are lines.
        assert_eq!(table.hatch("mineral wool"), Some(&Hatch::Band));
        assert!(matches!(table.hatch("EPS"), Some(Hatch::Lines(_))));
    }

    #[test]
    fn a_material_takes_the_hatch_the_table_or_a_program_gives_it_or_the_one_it_is_named() {
        let table = HatchTable::standard().expect("the library table reads");
        assert_eq!(
            table.for_material("KVH C24").map(|found| found.0),
            Some("solid timber")
        );
        assert_eq!(
            table.for_material("concrete").map(|found| found.0),
            Some("concrete")
        );
        assert_eq!(table.for_material("betón"), None);
        let program = table
            .with_materials([("betón".to_owned(), "concrete".to_owned())])
            .expect("concrete is a hatch");
        assert_eq!(
            program.for_material("betón").map(|found| found.0),
            Some("concrete")
        );
        let refused = table
            .with_materials([("betón".to_owned(), "beton".to_owned())])
            .expect_err("no hatch is named beton");
        assert!(refused.to_string().contains("\"beton\""), "{refused}");
        assert!(refused.to_string().contains("concrete"), "{refused}");
    }

    #[test]
    fn every_hatch_has_a_slovak_and_a_czech_label_and_english_is_its_name() {
        let table = HatchTable::standard().expect("the library table reads");
        for name in table.hatch_names() {
            for language in ["sk", "cs"] {
                assert_ne!(table.label(name, language), name, "{name} in {language}");
            }
            assert_eq!(table.label(name, "en"), name);
        }
        assert_eq!(table.label("reinforced concrete", "sk"), "železobetón");
        assert_eq!(table.label("mineral wool", "cs"), "minerální vata");
    }

    #[test]
    fn spacing_and_shift_are_across_the_lines() {
        let table = HatchTable::standard().expect("the library table reads");
        let Some(Hatch::Lines(lines)) = table.hatch("reinforced concrete") else {
            panic!("reinforced concrete is hatched with lines");
        };
        let half = std::f64::consts::FRAC_1_SQRT_2;
        let [x, y] = lines[0].offset_mm;
        assert!((x + 3.0 * half).abs() < 1e-9 && (y - 3.0 * half).abs() < 1e-9);
        let [x, y] = lines[1].base_mm;
        assert!((x + 0.75 * half).abs() < 1e-9 && (y - 0.75 * half).abs() < 1e-9);
    }
}
