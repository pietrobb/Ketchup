//! Catalogue values the mechanism checks use, as library data with their sources.
//!
//! `library/mechanism-catalogue.json` holds roller chains (ISO 606 B series), wedge and
//! toothed belt sections, wheels with pneumatic tyres, UC 2 bearing units, compression
//! springs and bulk solids. Every entry names a document of the `documents` list and the
//! page its values were read from; a value no opened document gave is not in the file.
//! Loading checks that each entry is sourced, that its values lie in their physical range
//! and that no designation is listed twice. Entries are found by designation in any
//! letter case and spacing.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;

mod entries;

pub const MECHANISM_CATALOGUE_SCHEMA_V1: &str = "ketchup.mechanism-catalogue.v1";

const LIBRARY: &str = include_str!("../library/mechanism-catalogue.json");

/// A document values were read from.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogueDocument {
    pub publisher: String,
    pub title: String,
    pub url: String,
}

/// Where in a listed document an entry's values stand.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceRef {
    /// A key of the catalogue's `documents`.
    pub document: String,
    /// The page, and the table when the page has several.
    pub page: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RollerChain {
    pub designation: String,
    pub source: SourceRef,
    pub strands: u8,
    pub pitch_mm: f64,
    pub roller_diameter_mm: f64,
    pub inner_width_mm: f64,
    /// The minimum ultimate tensile strength.
    pub tensile_strength_n: f64,
    pub mass_kg_per_m: f64,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VBelt {
    pub designation: String,
    pub source: SourceRef,
    pub top_width_mm: f64,
    pub height_mm: f64,
    pub smallest_pulley_diameter_mm: f64,
    pub mass_kg_per_m: f64,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToothedBelt {
    pub designation: String,
    pub source: SourceRef,
    pub pitch_mm: f64,
    pub tooth_height_mm: f64,
    pub belt_height_mm: f64,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wheel {
    pub designation: String,
    pub source: SourceRef,
    pub tyre_size: String,
    pub diameter_mm: f64,
    pub width_mm: f64,
    pub load_capacity_kg: f64,
    /// The speed the load capacity holds at.
    pub at_speed_kmh: f64,
    #[serde(default)]
    pub tyre_pressure_bar: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RollingElement {
    Ball,
    Roller,
}

/// What all bearing units of one series share.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BearingSeries {
    pub name: String,
    pub kind: RollingElement,
    pub permissible_tilt_deg: f64,
    pub tilt_source: SourceRef,
    /// Y for P = Fr + Y·Fa, never below the maker's equivalent load.
    pub axial_factor: f64,
    /// Y0 for P0 = Fr + Y0·Fa.
    pub static_axial_factor: f64,
    pub factor_source: SourceRef,
    #[serde(default)]
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BearingUnit {
    pub designation: String,
    pub source: SourceRef,
    /// The name of its [`BearingSeries`].
    pub series: String,
    pub bore_mm: f64,
    pub dynamic_load_rating_n: f64,
    pub static_load_rating_n: f64,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompressionSpring {
    pub designation: String,
    pub source: SourceRef,
    pub material: String,
    pub wire_diameter_mm: f64,
    pub outer_diameter_mm: f64,
    pub free_length_mm: f64,
    pub rate_n_per_mm: f64,
    pub active_coils: f64,
    /// The shortest length it may be compressed to.
    pub min_length_mm: f64,
    /// The force at the shortest length.
    pub max_force_n: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnitWeightRange {
    pub lower: f64,
    pub upper: f64,
}

/// Wall friction coefficients μ by the wall categories of EN 1991-4 Table 4.1.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WallFriction {
    /// Low friction: polished or cold-rolled stainless steel, UHMW polyethylene.
    pub d1: f64,
    /// Moderate friction: smooth mild or galvanized steel, mill-finish stainless.
    pub d2: f64,
    /// High friction: concrete, corroded carbon steel, abrasion-resistant steel.
    pub d3: f64,
}

/// A mean value and the conversion factor a of EN 1991-4 Table E.1: the upper
/// characteristic value is mean × a, the lower mean / a.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FactoredValue {
    pub mean: f64,
    pub factor: f64,
}

impl FactoredValue {
    #[must_use]
    pub fn upper(self) -> f64 {
        self.mean * self.factor
    }

    #[must_use]
    pub fn lower(self) -> f64 {
        self.mean / self.factor
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BulkMaterial {
    pub designation: String,
    pub source: SourceRef,
    pub unit_weight_kn_per_m3: UnitWeightRange,
    pub angle_of_repose_deg: f64,
    /// Mean wall friction coefficients.
    pub wall_friction: WallFriction,
    /// The conversion factor a_μ of the wall friction coefficients.
    pub wall_friction_factor: f64,
    /// K, the ratio of horizontal to vertical pressure against a wall.
    pub lateral_pressure_ratio: FactoredValue,
}

/// The catalogue the mechanism checks look parts and solids up in.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MechanismCatalogue {
    schema: String,
    pub name: String,
    pub documents: BTreeMap<String, CatalogueDocument>,
    pub roller_chains: Vec<RollerChain>,
    pub v_belts: Vec<VBelt>,
    pub toothed_belts: Vec<ToothedBelt>,
    pub wheels: Vec<Wheel>,
    pub bearing_series: Vec<BearingSeries>,
    pub bearing_units: Vec<BearingUnit>,
    pub compression_springs: Vec<CompressionSpring>,
    pub bulk_materials: Vec<BulkMaterial>,
}

#[derive(Deserialize)]
struct SchemaOnly {
    schema: String,
}

impl MechanismCatalogue {
    /// The catalogue shipped with Ketchup.
    ///
    /// # Errors
    /// A [`CatalogueError`] when the library file is not a whole, sourced catalogue.
    pub fn standard() -> Result<Self, CatalogueError> {
        Self::from_json(LIBRARY)
    }

    /// A catalogue in the library's JSON form, checked.
    ///
    /// # Errors
    /// A [`CatalogueError`] naming the first entry that is not sourced, plausible or unique.
    pub fn from_json(json: &str) -> Result<Self, CatalogueError> {
        let json_error = |error: serde_json::Error| CatalogueError::Json {
            line: error.line(),
            column: error.column(),
            category: error.classify(),
        };
        let schema: SchemaOnly = serde_json::from_str(json).map_err(json_error)?;
        if schema.schema != MECHANISM_CATALOGUE_SCHEMA_V1 {
            return Err(CatalogueError::Schema {
                found: schema.schema,
            });
        }
        let catalogue: Self = serde_json::from_str(json).map_err(json_error)?;
        catalogue.checked()?;
        Ok(catalogue)
    }

    pub fn document(&self, key: &str) -> Option<&CatalogueDocument> {
        self.documents.get(key)
    }

    /// Every source the catalogue cites: (category, designation, source).
    #[must_use]
    pub fn citations(&self) -> Vec<(&'static str, &str, &SourceRef)> {
        let mut cited = Vec::new();
        cite(&mut cited, &self.roller_chains);
        cite(&mut cited, &self.v_belts);
        cite(&mut cited, &self.toothed_belts);
        cite(&mut cited, &self.wheels);
        for series in &self.bearing_series {
            cited.push(("bearing series", series.name.as_str(), &series.tilt_source));
            cited.push((
                "bearing series",
                series.name.as_str(),
                &series.factor_source,
            ));
        }
        cite(&mut cited, &self.bearing_units);
        cite(&mut cited, &self.compression_springs);
        cite(&mut cited, &self.bulk_materials);
        cited
    }

    pub fn roller_chain(&self, designation: &str) -> Option<&RollerChain> {
        find(&self.roller_chains, designation)
    }

    pub fn v_belt(&self, designation: &str) -> Option<&VBelt> {
        find(&self.v_belts, designation)
    }

    pub fn toothed_belt(&self, designation: &str) -> Option<&ToothedBelt> {
        find(&self.toothed_belts, designation)
    }

    pub fn wheel(&self, designation: &str) -> Option<&Wheel> {
        find(&self.wheels, designation)
    }

    pub fn bearing_unit(&self, designation: &str) -> Option<&BearingUnit> {
        find(&self.bearing_units, designation)
    }

    pub fn compression_spring(&self, designation: &str) -> Option<&CompressionSpring> {
        find(&self.compression_springs, designation)
    }

    pub fn bulk_material(&self, designation: &str) -> Option<&BulkMaterial> {
        find(&self.bulk_materials, designation)
    }

    /// The series a unit belongs to: always found for a unit of this catalogue, as
    /// loading refused units of an unlisted series; `None` for a foreign unit whose
    /// series this catalogue does not list.
    #[must_use]
    pub fn series_of(&self, unit: &BearingUnit) -> Option<&BearingSeries> {
        self.bearing_series
            .iter()
            .find(|series| series.name == unit.series)
    }

    fn checked(&self) -> Result<(), CatalogueError> {
        for (category, designation, source) in self.citations() {
            if !self.documents.contains_key(&source.document) {
                return Err(CatalogueError::UnknownDocument {
                    category,
                    designation: designation.to_owned(),
                    document: source.document.clone(),
                });
            }
            if source.page.trim().is_empty() {
                return Err(CatalogueError::NoPage {
                    category,
                    designation: designation.to_owned(),
                });
            }
        }
        plausible(&self.roller_chains)?;
        plausible(&self.v_belts)?;
        plausible(&self.toothed_belts)?;
        plausible(&self.wheels)?;
        plausible(&self.bearing_series)?;
        plausible(&self.bearing_units)?;
        plausible(&self.compression_springs)?;
        plausible(&self.bulk_materials)?;
        if let Some(unit) = self
            .bearing_units
            .iter()
            .find(|unit| self.bearing_series.iter().all(|s| s.name != unit.series))
        {
            return Err(CatalogueError::UnknownSeries {
                designation: unit.designation.clone(),
                series: unit.series.clone(),
            });
        }
        Ok(())
    }
}

/// An entry of one category of the catalogue.
trait Entry {
    const CATEGORY: &'static str;
    fn designation(&self) -> &str;
    fn source(&self) -> &SourceRef;
    /// Why its values are out of their physical range, if they are.
    fn implausible(&self) -> Option<String>;
}

fn key(designation: &str) -> String {
    designation
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_uppercase)
        .collect()
}

fn find<'a, T: Entry>(entries: &'a [T], designation: &str) -> Option<&'a T> {
    let wanted = key(designation);
    (!wanted.is_empty())
        .then(|| {
            entries
                .iter()
                .find(|entry| key(entry.designation()) == wanted)
        })
        .flatten()
}

fn cite<'a, T: Entry>(cited: &mut Vec<(&'static str, &'a str, &'a SourceRef)>, entries: &'a [T]) {
    cited.extend(
        entries
            .iter()
            .map(|entry| (T::CATEGORY, entry.designation(), entry.source())),
    );
}

fn plausible<T: Entry>(entries: &[T]) -> Result<(), CatalogueError> {
    let mut seen = BTreeSet::new();
    for entry in entries {
        let designation = entry.designation().to_owned();
        let reason = if key(&designation).is_empty() {
            Some("it has no designation".to_owned())
        } else {
            entry.implausible()
        };
        if let Some(reason) = reason {
            return Err(CatalogueError::Implausible {
                category: T::CATEGORY,
                designation,
                reason,
            });
        }
        if !seen.insert(key(&designation)) {
            return Err(CatalogueError::Duplicate {
                category: T::CATEGORY,
                designation,
            });
        }
    }
    Ok(())
}

/// The first of `values` (name, value) that is not a positive finite number.
fn not_positive(values: &[(&str, f64)]) -> Option<String> {
    values
        .iter()
        .find(|(_, value)| !(value.is_finite() && *value > 0.0))
        .map(|(name, value)| format!("{name} is {value}, not a positive number"))
}

/// `reason` when `holds` is false.
fn unless(holds: bool, reason: impl FnOnce() -> String) -> Option<String> {
    (!holds).then(reason)
}

/// Why the mechanism catalogue was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CatalogueError {
    /// The JSON does not have the catalogue's shape, or an entry lacks a field.
    Json {
        line: usize,
        column: usize,
        category: serde_json::error::Category,
    },
    Schema {
        found: String,
    },
    UnknownDocument {
        category: &'static str,
        designation: String,
        document: String,
    },
    NoPage {
        category: &'static str,
        designation: String,
    },
    Implausible {
        category: &'static str,
        designation: String,
        reason: String,
    },
    Duplicate {
        category: &'static str,
        designation: String,
    },
    UnknownSeries {
        designation: String,
        series: String,
    },
}

impl std::fmt::Display for CatalogueError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Json {
                line,
                column,
                category,
            } => write!(
                formatter,
                "the mechanism catalogue is not valid catalogue JSON ({category:?} at line {line}, column {column}); every entry needs its designation, source and values"
            ),
            Self::Schema { found } => write!(
                formatter,
                "the mechanism catalogue schema is {found:?}, not {MECHANISM_CATALOGUE_SCHEMA_V1}"
            ),
            Self::UnknownDocument {
                category,
                designation,
                document,
            } => write!(
                formatter,
                "{category} {designation} cites {document:?}, which the catalogue's documents do not list"
            ),
            Self::NoPage {
                category,
                designation,
            } => write!(
                formatter,
                "{category} {designation} names no page of its source document"
            ),
            Self::Implausible {
                category,
                designation,
                reason,
            } => write!(formatter, "{category} {designation} is refused: {reason}"),
            Self::Duplicate {
                category,
                designation,
            } => write!(formatter, "{category} {designation} is listed twice"),
            Self::UnknownSeries {
                designation,
                series,
            } => write!(
                formatter,
                "bearing unit {designation} belongs to series {series:?}, which the catalogue does not list"
            ),
        }
    }
}

impl std::error::Error for CatalogueError {}
