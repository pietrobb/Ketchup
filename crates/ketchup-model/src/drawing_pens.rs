//! The pens a drawing is drawn with, as data.
//!
//! A pen is a line width and a line type. A drawing names what each line shows (its
//! [`PenRole`]: the outline of a cut, an edge seen beyond it, a dimension…) and the pen table
//! says which pen draws it. The standard table is library data
//! (`library/drawing-pens.json`, after STN 01 3420 and ISO 128); a user's own JSON of the
//! same shape changes the pens or roles it names and keeps the rest.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::sheet_pdf::Stroke;

pub const DRAWING_PENS_SCHEMA_V1: &str = "ketchup.drawing-pens.v1";

const LIBRARY: &str = include_str!("../library/drawing-pens.json");

/// The line widths of ISO 128-20 in millimetres, the only ones a pen may have.
pub const LINE_WIDTHS_MM: [f64; 9] = [0.13, 0.18, 0.25, 0.35, 0.5, 0.7, 1.0, 1.4, 2.0];

/// What a line of a drawing shows.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum PenRole {
    /// The outline of what the cutting plane passes through.
    CutOutline,
    /// An edge seen beyond the cut, or in a view.
    VisibleEdge,
    /// An edge behind something, or above the cutting plane of a plan.
    HiddenEdge,
    /// An axis or a cutting plane.
    Axis,
    /// Dimension and extension lines, level marks.
    Dimension,
    /// Lettering.
    Text,
    /// The lines of an underlay drawing beneath the model.
    Underlay,
    /// The lines of a material's hatch in a cut.
    Hatch,
}

impl PenRole {
    pub const ALL: [Self; 8] = [
        Self::CutOutline,
        Self::VisibleEdge,
        Self::HiddenEdge,
        Self::Axis,
        Self::Dimension,
        Self::Text,
        Self::Underlay,
        Self::Hatch,
    ];

    /// The role's name in a pen table's JSON.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::CutOutline => "cut_outline",
            Self::VisibleEdge => "visible_edge",
            Self::HiddenEdge => "hidden_edge",
            Self::Axis => "axis",
            Self::Dimension => "dimension",
            Self::Text => "text",
            Self::Underlay => "underlay",
            Self::Hatch => "hatch",
        }
    }

    fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|role| role.name() == name)
    }
}

/// How a line is broken into dashes.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum LineType {
    Continuous,
    /// Hidden edges and what lies above the cut.
    Dashed,
    /// Axes and cutting planes.
    DashDot,
    /// Outlines of adjacent or former parts, limits of a site.
    DashDotDot,
}

impl LineType {
    pub const ALL: [Self; 4] = [
        Self::Continuous,
        Self::Dashed,
        Self::DashDot,
        Self::DashDotDot,
    ];

    /// The line type's name in a pen table's JSON.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Continuous => "continuous",
            Self::Dashed => "dashed",
            Self::DashDot => "dash_dot",
            Self::DashDotDot => "dash_dot_dot",
        }
    }

    fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }
}

/// A named pen: its width on paper and its line type.
#[derive(Clone, Debug, PartialEq)]
pub struct DrawingPen {
    pub name: String,
    pub width_mm: f64,
    pub line_type: LineType,
    /// Dash and gap lengths on paper in millimetres, a dash first; empty for a continuous
    /// line.
    pub dash_mm: Vec<f64>,
}

impl DrawingPen {
    /// The pen as a black stroke on a sheet.
    #[must_use]
    pub fn stroke(&self) -> Stroke {
        Stroke {
            width_mm: self.width_mm,
            color: [0, 0, 0],
            dash_mm: self.dash_mm.clone(),
        }
    }
}

/// The pen of every role.
#[derive(Clone, Debug, PartialEq)]
struct RolePens {
    cut_outline: DrawingPen,
    visible_edge: DrawingPen,
    hidden_edge: DrawingPen,
    axis: DrawingPen,
    dimension: DrawingPen,
    text: DrawingPen,
    underlay: DrawingPen,
    hatch: DrawingPen,
}

impl RolePens {
    const fn get(&self, role: PenRole) -> &DrawingPen {
        match role {
            PenRole::CutOutline => &self.cut_outline,
            PenRole::VisibleEdge => &self.visible_edge,
            PenRole::HiddenEdge => &self.hidden_edge,
            PenRole::Axis => &self.axis,
            PenRole::Dimension => &self.dimension,
            PenRole::Text => &self.text,
            PenRole::Underlay => &self.underlay,
            PenRole::Hatch => &self.hatch,
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PenSource {
    width_mm: f64,
    line_type: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TableSource {
    schema: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    sources: Vec<String>,
    /// Dash, gap, dash… as multiples of the pen's width, per line type but continuous.
    #[serde(default)]
    line_types: BTreeMap<String, Vec<f64>>,
    #[serde(default)]
    pens: BTreeMap<String, PenSource>,
    /// Role name → pen name.
    #[serde(default)]
    roles: BTreeMap<String, String>,
    /// Language code → role name → what a legend calls the role's line in that language.
    #[serde(default)]
    labels: BTreeMap<String, BTreeMap<String, String>>,
}

/// Which pen draws each role of a drawing.
#[derive(Clone, Debug, PartialEq)]
pub struct PenTable {
    /// The standard's name, then the user file's when one changed it.
    pub name: String,
    /// Where the standard's values come from, then the user file's.
    pub sources: Vec<String>,
    // Boxed: a pen per role inline would make every value holding a table large.
    roles: Box<RolePens>,
    source: Merged,
}

/// What the table was built from, kept so a user file can be laid over it.
#[derive(Clone, Debug, PartialEq)]
struct Merged {
    patterns: BTreeMap<LineType, Vec<f64>>,
    pens: BTreeMap<String, (f64, LineType)>,
    roles: BTreeMap<PenRole, String>,
    labels: BTreeMap<String, BTreeMap<PenRole, String>>,
}

impl PenTable {
    /// The table shipped with Ketchup, after STN 01 3420.
    ///
    /// # Errors
    /// A [`PenTableError`] when the library file is not a whole pen table.
    pub fn standard() -> Result<Self, PenTableError> {
        let mut source = parse(LIBRARY)?;
        let name = std::mem::take(&mut source.name);
        let sources = std::mem::take(&mut source.sources);
        let merged = Merged {
            patterns: BTreeMap::new(),
            pens: BTreeMap::new(),
            roles: BTreeMap::new(),
            labels: BTreeMap::new(),
        }
        .with(source)?;
        Self::build(name, sources, merged)
    }

    /// This table with the pens, line types and roles a user's pen table JSON names
    /// changed; a role it leaves out keeps its pen, and a pen of this table it redefines
    /// changes every role drawn with it.
    ///
    /// # Errors
    /// A [`PenTableError`] naming what in the JSON is wrong.
    pub fn with_user_json(&self, json: &str) -> Result<Self, PenTableError> {
        let mut source = parse(json)?;
        let name = if source.name.is_empty() {
            self.name.clone()
        } else {
            format!("{} + {}", self.name, source.name)
        };
        let mut sources = self.sources.clone();
        sources.append(&mut source.sources);
        Self::build(name, sources, self.source.clone().with(source)?)
    }

    /// The pen that draws `role`.
    #[must_use]
    pub const fn pen(&self, role: PenRole) -> &DrawingPen {
        self.roles.get(role)
    }

    /// The pen that draws `role` as a black stroke on a sheet.
    #[must_use]
    pub fn stroke(&self, role: PenRole) -> Stroke {
        self.pen(role).stroke()
    }

    /// What a legend calls the line of `role` in `language` (a code such as "sk"), else
    /// in English, else the role's name.
    #[must_use]
    pub fn label(&self, role: PenRole, language: &str) -> &str {
        [language, "en"]
            .into_iter()
            .find_map(|language| self.source.labels.get(language)?.get(&role))
            .map_or(role.name(), String::as_str)
    }

    fn build(name: String, sources: Vec<String>, source: Merged) -> Result<Self, PenTableError> {
        let resolve = |role: PenRole| -> Result<DrawingPen, PenTableError> {
            let pen = source
                .roles
                .get(&role)
                .ok_or(PenTableError::MissingRole { role })?;
            let (width_mm, line_type) =
                *source
                    .pens
                    .get(pen)
                    .ok_or_else(|| PenTableError::UnknownPen {
                        role,
                        pen: pen.clone(),
                    })?;
            let dash_mm = match line_type {
                LineType::Continuous => Vec::new(),
                pattern => source
                    .patterns
                    .get(&pattern)
                    .ok_or(PenTableError::MissingLineType { line_type })?
                    .iter()
                    .map(|multiple| multiple * width_mm)
                    .collect(),
            };
            Ok(DrawingPen {
                name: pen.clone(),
                width_mm,
                line_type,
                dash_mm,
            })
        };
        let roles = Box::new(RolePens {
            cut_outline: resolve(PenRole::CutOutline)?,
            visible_edge: resolve(PenRole::VisibleEdge)?,
            hidden_edge: resolve(PenRole::HiddenEdge)?,
            axis: resolve(PenRole::Axis)?,
            dimension: resolve(PenRole::Dimension)?,
            text: resolve(PenRole::Text)?,
            underlay: resolve(PenRole::Underlay)?,
            hatch: resolve(PenRole::Hatch)?,
        });
        Ok(Self {
            name,
            sources,
            roles,
            source,
        })
    }
}

impl Merged {
    /// These with what `source` names laid over them.
    fn with(mut self, source: TableSource) -> Result<Self, PenTableError> {
        for (name, pattern) in source.line_types {
            let line_type = match LineType::named(&name) {
                Some(LineType::Continuous) | None => {
                    return Err(PenTableError::UnknownLineType { name });
                }
                Some(line_type) => line_type,
            };
            let whole = pattern.len() >= 2
                && pattern.len() % 2 == 0
                && pattern
                    .iter()
                    .all(|length| length.is_finite() && *length > 0.0);
            if !whole {
                return Err(PenTableError::LineTypePattern { line_type, pattern });
            }
            self.patterns.insert(line_type, pattern);
        }
        for (name, pen) in source.pens {
            let line_type =
                LineType::named(&pen.line_type).ok_or_else(|| PenTableError::UnknownLineType {
                    name: pen.line_type.clone(),
                })?;
            let width_mm = LINE_WIDTHS_MM
                .into_iter()
                // not a tolerance: a width written in JSON reads back to the same double.
                .find(|width| (width - pen.width_mm).abs() < 1e-9)
                .ok_or(PenTableError::Width {
                    pen: name.clone(),
                    width_mm: pen.width_mm,
                })?;
            self.pens.insert(name, (width_mm, line_type));
        }
        for (name, pen) in source.roles {
            let role = PenRole::named(&name).ok_or(PenTableError::UnknownRole { name })?;
            self.roles.insert(role, pen);
        }
        for (language, labels) in source.labels {
            for (name, label) in labels {
                let role = PenRole::named(&name).ok_or(PenTableError::UnknownRole { name })?;
                self.labels
                    .entry(language.clone())
                    .or_default()
                    .insert(role, label);
            }
        }
        Ok(self)
    }
}

fn parse(json: &str) -> Result<TableSource, PenTableError> {
    let source: TableSource = serde_json::from_str(json).map_err(|error| PenTableError::Json {
        line: error.line(),
        column: error.column(),
        category: error.classify(),
    })?;
    if source.schema != DRAWING_PENS_SCHEMA_V1 {
        return Err(PenTableError::Schema {
            found: source.schema,
        });
    }
    Ok(source)
}

/// Why a pen table was refused.
#[derive(Clone, Debug, PartialEq)]
pub enum PenTableError {
    /// The JSON does not have a pen table's shape.
    Json {
        line: usize,
        column: usize,
        category: serde_json::error::Category,
    },
    Schema {
        found: String,
    },
    UnknownRole {
        name: String,
    },
    UnknownLineType {
        name: String,
    },
    /// A role no table names a pen for.
    MissingRole {
        role: PenRole,
    },
    /// A role names a pen no table defines.
    UnknownPen {
        role: PenRole,
        pen: String,
    },
    /// A pen's line type has no dashes defined.
    MissingLineType {
        line_type: LineType,
    },
    /// Dashes and gaps must come in pairs of positive lengths.
    LineTypePattern {
        line_type: LineType,
        pattern: Vec<f64>,
    },
    /// A width not in [`LINE_WIDTHS_MM`].
    Width {
        pen: String,
        width_mm: f64,
    },
}

impl std::fmt::Display for PenTableError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Json {
                line,
                column,
                category,
            } => write!(
                formatter,
                "the pen table is not valid pen table JSON ({category:?} at line {line}, column {column}); it has schema, name, sources, line_types, pens, roles and labels"
            ),
            Self::Schema { found } => write!(
                formatter,
                "the pen table schema is {found:?}, not {DRAWING_PENS_SCHEMA_V1}"
            ),
            Self::UnknownRole { name } => write!(
                formatter,
                "the pen table names the role {name:?}; the roles are {}",
                names(PenRole::ALL.map(PenRole::name))
            ),
            Self::UnknownLineType { name } => write!(
                formatter,
                "the pen table names the line type {name:?}; the line types are {}, and only the broken ones take dashes",
                names(LineType::ALL.map(LineType::name))
            ),
            Self::MissingRole { role } => write!(
                formatter,
                "the pen table names no pen for the role {:?}",
                role.name()
            ),
            Self::UnknownPen { role, pen } => write!(
                formatter,
                "the role {:?} is drawn with the pen {pen:?}, which no pen table defines; define it under pens",
                role.name()
            ),
            Self::MissingLineType { line_type } => write!(
                formatter,
                "the line type {:?} has no dashes; give them under line_types",
                line_type.name()
            ),
            Self::LineTypePattern { line_type, pattern } => write!(
                formatter,
                "the line type {:?} has the dashes {pattern:?}; give dash and gap lengths in pairs, each a positive multiple of the pen's width",
                line_type.name()
            ),
            Self::Width { pen, width_mm } => write!(
                formatter,
                "the pen {pen:?} is {width_mm} mm wide; a pen is one of the ISO 128 widths {} mm",
                names(LINE_WIDTHS_MM.map(|width| width.to_string()))
            ),
        }
    }
}

impl std::error::Error for PenTableError {}

fn names<T: AsRef<str>, const N: usize>(names: [T; N]) -> String {
    names
        .iter()
        .map(AsRef::as_ref)
        .collect::<Vec<_>>()
        .join(", ")
}
