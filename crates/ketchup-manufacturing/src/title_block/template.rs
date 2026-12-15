//! The layout of the title block as data (permit roadmap WP-1.8): its rows,
//! their cells, the field each shows and its size, the free fields an office
//! adds (parcel, cadastral area…) and the empty frame left for the authorised
//! designer's stamp and signature. The standard layouts are library data
//! (`library/title-block-*.json`, one per sheet language); a user's own JSON
//! of the same shape replaces the layout whole, and may carry the office logo
//! for a cell of its own.

use super::logo::LogoError;
use super::{SheetLanguage, TITLE_BLOCK_MM, TitleField, VALUE_MARGINS_MM};
use ketchup_model::sheet_pdf::SheetImage;
use serde::Deserialize;
use std::sync::Arc;

/// The field key of the cell that shows the template's logo.
pub const LOGO_FIELD: &str = "logo";

pub const TITLE_BLOCK_SCHEMA_V1: &str = "ketchup.title-block.v1";

const SLOVAK: &str = include_str!("../../library/title-block-sk.json");
const CZECH: &str = include_str!("../../library/title-block-cs.json");
const ENGLISH: &str = include_str!("../../library/title-block-en.json");

/// The value height a cell asks for when its template does not say.
const DEFAULT_TEXT_MM: f64 = 2.5;
/// The smallest value height: a cell must hold one line of it below its label.
const SMALLEST_TEXT_MM: f64 = 1.6;
/// Where the cells' widths of two rows may differ by rounding alone.
const WIDTH_SLACK_MM: f64 = ketchup_tolerance::DEFAULT_LINEAR_TOLERANCE_MM;

/// What a cell shows: a field Ketchup knows, or one the template adds.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CellField {
    Standard(TitleField),
    /// A free field by its key in the template's `free_fields`.
    Free(String),
    /// The template's logo, without a caption.
    Logo,
}

impl CellField {
    /// The key the field is named by in a template and in an error.
    #[must_use]
    pub fn key(&self) -> &str {
        match self {
            Self::Standard(field) => field.key(),
            Self::Free(key) => key,
            Self::Logo => LOGO_FIELD,
        }
    }
}

/// One cell of a row.
#[derive(Clone, Debug, PartialEq)]
pub struct TemplateCell {
    pub field: CellField,
    pub width_mm: f64,
    /// The height its value is written at when it fits; smaller when not.
    pub text_mm: f64,
    pub bold: bool,
    /// The caption over the value; a standard field without one takes the
    /// sheet language's.
    pub label: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TemplateRow {
    pub height_mm: f64,
    pub cells: Vec<TemplateCell>,
}

/// A field the template adds, such as the parcel number.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FreeField {
    pub key: String,
    pub label: String,
}

/// The empty frame left of the title block, as high as it, for the
/// authorised designer's stamp and signature.
#[derive(Clone, Debug, PartialEq)]
pub struct StampFrame {
    pub width_mm: f64,
    pub label: String,
}

/// The layout of a title block.
#[derive(Clone, Debug, PartialEq)]
pub struct TitleBlockTemplate {
    pub name: String,
    pub sources: Vec<String>,
    /// The free fields in the order a form lists them.
    pub free_fields: Vec<FreeField>,
    pub stamp: Option<StampFrame>,
    /// The office logo its `logo` cell shows.
    pub logo: Option<Arc<SheetImage>>,
    /// From the top.
    pub rows: Vec<TemplateRow>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CellSource {
    field: String,
    width_mm: f64,
    #[serde(default)]
    text_mm: Option<f64>,
    #[serde(default)]
    bold: bool,
    #[serde(default)]
    label: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RowSource {
    height_mm: f64,
    cells: Vec<CellSource>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FreeFieldSource {
    key: String,
    label: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StampSource {
    width_mm: f64,
    label: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TemplateSource {
    schema: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    sources: Vec<String>,
    #[serde(default)]
    free_fields: Vec<FreeFieldSource>,
    #[serde(default)]
    stamp: Option<StampSource>,
    /// A `data:image/png;base64,…` or `data:image/jpeg;base64,…` URI.
    #[serde(default)]
    logo: Option<String>,
    rows: Vec<RowSource>,
}

impl TitleBlockTemplate {
    /// The layout Ketchup ships for sheets titled in `language`.
    ///
    /// # Errors
    /// A [`TitleTemplateError`] when the library file is not a whole template.
    pub fn standard(language: SheetLanguage) -> Result<Self, TitleTemplateError> {
        Self::from_json(match language {
            SheetLanguage::Slovak => SLOVAK,
            SheetLanguage::Czech => CZECH,
            SheetLanguage::English => ENGLISH,
        })
    }

    /// A user's template, which replaces the standard layout whole.
    ///
    /// # Errors
    /// A [`TitleTemplateError`] naming what in the JSON is wrong.
    pub fn from_json(json: &str) -> Result<Self, TitleTemplateError> {
        let source: TemplateSource =
            serde_json::from_str(json).map_err(|error| TitleTemplateError::Json {
                line: error.line(),
                column: error.column(),
                category: error.classify(),
            })?;
        if source.schema != TITLE_BLOCK_SCHEMA_V1 {
            return Err(TitleTemplateError::Schema {
                found: source.schema,
            });
        }
        let free_fields = source
            .free_fields
            .into_iter()
            .map(|free| FreeField {
                key: free.key,
                label: free.label,
            })
            .collect::<Vec<_>>();
        for (index, free) in free_fields.iter().enumerate() {
            let standard = TitleField::ALL.iter().any(|field| field.key() == free.key)
                || free.key == LOGO_FIELD;
            let repeated = free_fields[..index].iter().any(|seen| seen.key == free.key);
            if standard || repeated || free.key.trim().is_empty() {
                return Err(TitleTemplateError::FreeFieldKey {
                    key: free.key.clone(),
                });
            }
        }
        let mut rows = Vec::new();
        let mut used: Vec<CellField> = Vec::new();
        for (row_index, row) in source.rows.into_iter().enumerate() {
            if !(row.height_mm.is_finite() && row.height_mm >= VALUE_MARGINS_MM + SMALLEST_TEXT_MM)
            {
                return Err(TitleTemplateError::RowTooLow {
                    row: row_index + 1,
                    height_mm: row.height_mm,
                });
            }
            let mut cells = Vec::new();
            for cell in row.cells {
                let field = match TitleField::ALL
                    .iter()
                    .find(|field| field.key() == cell.field)
                {
                    Some(field) => CellField::Standard(*field),
                    None if cell.field == LOGO_FIELD => CellField::Logo,
                    None if free_fields.iter().any(|free| free.key == cell.field) => {
                        CellField::Free(cell.field)
                    }
                    None => {
                        return Err(TitleTemplateError::UnknownField { key: cell.field });
                    }
                };
                if used.contains(&field) {
                    return Err(TitleTemplateError::RepeatedField {
                        key: field.key().to_owned(),
                    });
                }
                let text_mm = cell.text_mm.unwrap_or(DEFAULT_TEXT_MM);
                let sized = cell.width_mm.is_finite()
                    && cell.width_mm > 3.0
                    && text_mm.is_finite()
                    && text_mm >= SMALLEST_TEXT_MM;
                if !sized {
                    return Err(TitleTemplateError::CellSize {
                        key: field.key().to_owned(),
                        width_mm: cell.width_mm,
                        text_mm,
                    });
                }
                used.push(field.clone());
                cells.push(TemplateCell {
                    field,
                    width_mm: cell.width_mm,
                    text_mm,
                    bold: cell.bold,
                    label: cell.label,
                });
            }
            rows.push(TemplateRow {
                height_mm: row.height_mm,
                cells,
            });
        }
        if used.contains(&CellField::Logo) != source.logo.is_some() {
            return Err(TitleTemplateError::LogoCell {
                has_logo: source.logo.is_some(),
            });
        }
        let logo = source
            .logo
            .map(|uri| super::logo::decode_logo(&uri).map(Arc::new))
            .transpose()
            .map_err(TitleTemplateError::Logo)?;
        let template = Self {
            name: source.name,
            sources: source.sources,
            free_fields,
            stamp: source.stamp.map(|stamp| StampFrame {
                width_mm: stamp.width_mm,
                label: stamp.label,
            }),
            logo,
            rows,
        };
        template.check_size()?;
        Ok(template)
    }

    fn check_size(&self) -> Result<(), TitleTemplateError> {
        let Some(first) = self.rows.first() else {
            return Err(TitleTemplateError::NoRows);
        };
        let width = row_width(first);
        for (index, row) in self.rows.iter().enumerate() {
            let this = row_width(row);
            if row.cells.is_empty() || (this - width).abs() > WIDTH_SLACK_MM {
                return Err(TitleTemplateError::RowWidth {
                    row: index + 1,
                    width_mm: this,
                    first_mm: width,
                });
            }
        }
        let height = self.height_mm();
        if height > TITLE_BLOCK_MM[1] + WIDTH_SLACK_MM {
            return Err(TitleTemplateError::TooHigh { height_mm: height });
        }
        let footprint = self.footprint_width_mm();
        if footprint > TITLE_BLOCK_MM[0] + WIDTH_SLACK_MM {
            return Err(TitleTemplateError::TooWide {
                width_mm: footprint,
            });
        }
        if let Some(stamp) = &self.stamp
            && !(stamp.width_mm.is_finite() && stamp.width_mm > 0.0)
        {
            return Err(TitleTemplateError::StampWidth {
                width_mm: stamp.width_mm,
            });
        }
        Ok(())
    }

    /// The width of the title block itself.
    #[must_use]
    pub fn width_mm(&self) -> f64 {
        self.rows.first().map_or(0.0, row_width)
    }

    #[must_use]
    pub fn height_mm(&self) -> f64 {
        self.rows.iter().map(|row| row.height_mm).sum()
    }

    /// The title block with its stamp frame: how far left of the frame's
    /// right edge the revision table starts.
    #[must_use]
    pub fn footprint_width_mm(&self) -> f64 {
        self.width_mm() + self.stamp.as_ref().map_or(0.0, |stamp| stamp.width_mm)
    }
}

fn row_width(row: &TemplateRow) -> f64 {
    row.cells.iter().map(|cell| cell.width_mm).sum()
}

/// Why a title block template was refused.
#[derive(Clone, Debug, PartialEq)]
pub enum TitleTemplateError {
    Json {
        line: usize,
        column: usize,
        category: serde_json::error::Category,
    },
    Schema {
        found: String,
    },
    /// A cell names a field that is neither Ketchup's nor a free field of
    /// the template.
    UnknownField {
        key: String,
    },
    /// Two cells show the same field.
    RepeatedField {
        key: String,
    },
    /// A free field is named like a standard field, like another free field,
    /// or not at all.
    FreeFieldKey {
        key: String,
    },
    RowTooLow {
        row: usize,
        height_mm: f64,
    },
    CellSize {
        key: String,
        width_mm: f64,
        text_mm: f64,
    },
    NoRows,
    RowWidth {
        row: usize,
        width_mm: f64,
        first_mm: f64,
    },
    /// Higher than the band the views keep clear of at the foot of a sheet.
    TooHigh {
        height_mm: f64,
    },
    /// The block with its stamp frame is wider than the front leaf of a sheet
    /// folded to A4 leaves inside the frame, so folding would hide part of it.
    TooWide {
        width_mm: f64,
    },
    StampWidth {
        width_mm: f64,
    },
    /// A logo without a `logo` cell, or a `logo` cell without a logo.
    LogoCell {
        has_logo: bool,
    },
    /// The logo cannot be read.
    Logo(LogoError),
}

impl std::fmt::Display for TitleTemplateError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Json {
                line,
                column,
                category,
            } => write!(
                formatter,
                "the title block template is not valid template JSON ({category:?} at line {line}, column {column}); it has schema, name, sources, free_fields, stamp, logo and rows"
            ),
            Self::Schema { found } => write!(
                formatter,
                "the title block template schema is {found:?}, not {TITLE_BLOCK_SCHEMA_V1}"
            ),
            Self::UnknownField { key } => write!(
                formatter,
                "a title block cell shows the field {key:?}, which is neither one of {} nor a key under free_fields",
                TitleField::ALL
                    .iter()
                    .map(|field| field.key())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Self::RepeatedField { key } => write!(
                formatter,
                "the title block shows the field {key:?} in two cells; give each field one cell"
            ),
            Self::FreeFieldKey { key } => write!(
                formatter,
                "the free field key {key:?} is empty, a standard field's or given twice; name each free field once with a key of its own"
            ),
            Self::RowTooLow { row, height_mm } => write!(
                formatter,
                "title block row {row} is {height_mm} mm high; a row needs at least {} mm for its labels and one line of {SMALLEST_TEXT_MM} mm",
                VALUE_MARGINS_MM + SMALLEST_TEXT_MM
            ),
            Self::CellSize {
                key,
                width_mm,
                text_mm,
            } => write!(
                formatter,
                "the title block cell {key:?} is {width_mm} mm wide with text {text_mm} mm high; a cell is wider than 3 mm and its text at least {SMALLEST_TEXT_MM} mm"
            ),
            Self::NoRows => write!(formatter, "the title block template has no rows"),
            Self::RowWidth {
                row,
                width_mm,
                first_mm,
            } => write!(
                formatter,
                "the cells of title block row {row} are {width_mm} mm wide together, the first row's {first_mm} mm; every row spans the block"
            ),
            Self::TooHigh { height_mm } => write!(
                formatter,
                "the title block is {height_mm} mm high; it may be at most {} mm, the band the views keep clear of",
                TITLE_BLOCK_MM[1]
            ),
            Self::TooWide { width_mm } => write!(
                formatter,
                "the title block with its stamp frame is {width_mm} mm wide; it may be at most {} mm, so that it stays on the front leaf when the sheet is folded to A4",
                TITLE_BLOCK_MM[0]
            ),
            Self::StampWidth { width_mm } => write!(
                formatter,
                "the stamp frame is {width_mm} mm wide; give it a positive width"
            ),
            Self::LogoCell { has_logo: true } => write!(
                formatter,
                "the title block template has a logo but no cell with the field \"{LOGO_FIELD}\" to show it in"
            ),
            Self::LogoCell { has_logo: false } => write!(
                formatter,
                "a title block cell shows the field \"{LOGO_FIELD}\" but the template has no logo; give it one as \"logo\": \"data:image/png;base64,…\""
            ),
            Self::Logo(logo) => write!(
                formatter,
                "the title block template's logo cannot be used: {logo}"
            ),
        }
    }
}

impl std::error::Error for TitleTemplateError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Logo(logo) => Some(logo),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_standard_templates_have_the_permit_fields_and_a_stamp_frame() {
        for language in SheetLanguage::ALL {
            let template = TitleBlockTemplate::standard(language)
                .unwrap_or_else(|error| panic!("{language:?}: {error}"));
            assert!(
                (template.footprint_width_mm() - TITLE_BLOCK_MM[0]).abs() < 1e-9,
                "{language:?}: {} mm wide with its stamp frame",
                template.footprint_width_mm()
            );
            assert!((template.height_mm() - TITLE_BLOCK_MM[1]).abs() < 1e-9);
            let free = template
                .free_fields
                .iter()
                .map(|free| free.key.as_str())
                .collect::<Vec<_>>();
            assert_eq!(free, ["parcel", "cadastral_area", "client_address"]);
            let shown = template
                .rows
                .iter()
                .flat_map(|row| &row.cells)
                .map(|cell| cell.field.key().to_owned())
                .collect::<Vec<_>>();
            for field in TitleField::ALL {
                assert!(shown.iter().any(|key| key == field.key()), "{field:?}");
            }
            for free in &template.free_fields {
                assert!(shown.contains(&free.key), "{}", free.key);
                assert!(!free.label.trim().is_empty());
            }
            let stamp = template.stamp.expect("a frame for the stamp");
            assert!(stamp.width_mm >= 40.0 && !stamp.label.is_empty());
        }
    }

    fn template(rows: &str) -> String {
        format!(
            r#"{{"schema": "ketchup.title-block.v1",
                "free_fields": [{{"key": "parcel", "label": "Parcela č."}}],
                "rows": {rows}}}"#
        )
    }

    #[test]
    fn a_users_template_lays_out_its_own_rows() {
        let user = TitleBlockTemplate::from_json(&template(
            r#"[{"height_mm": 10, "cells": [
                    {"field": "project", "width_mm": 120, "text_mm": 3.5, "bold": true},
                    {"field": "parcel", "width_mm": 40}]},
                {"height_mm": 8, "cells": [{"field": "scale", "width_mm": 160}]}]"#,
        ))
        .unwrap();
        assert!((user.width_mm() - 160.0).abs() < 1e-9);
        assert!((user.height_mm() - 18.0).abs() < 1e-9);
        assert_eq!(
            user.rows[0].cells[1].field,
            CellField::Free("parcel".into())
        );
        assert!(user.stamp.is_none());
    }

    #[test]
    fn a_template_that_does_not_make_a_whole_block_is_refused_with_why() {
        let refused = |rows: &str| TitleBlockTemplate::from_json(&template(rows)).unwrap_err();
        assert_eq!(
            refused(r#"[{"height_mm": 9, "cells": [{"field": "plot", "width_mm": 50}]}]"#),
            TitleTemplateError::UnknownField { key: "plot".into() }
        );
        assert!(matches!(
            refused(
                r#"[{"height_mm": 9, "cells": [{"field": "project", "width_mm": 50}]},
                    {"height_mm": 9, "cells": [{"field": "scale", "width_mm": 60}]}]"#
            ),
            TitleTemplateError::RowWidth { row: 2, .. }
        ));
        assert!(matches!(
            refused(r#"[{"height_mm": 60, "cells": [{"field": "project", "width_mm": 50}]}]"#),
            TitleTemplateError::TooHigh { .. }
        ));
        assert!(matches!(
            refused(r#"[{"height_mm": 9, "cells": [{"field": "project", "width_mm": 190}]}]"#),
            TitleTemplateError::TooWide { .. }
        ));
        assert!(matches!(
            refused(
                r#"[{"height_mm": 9, "cells": [{"field": "project", "width_mm": 50},
                                                {"field": "project", "width_mm": 50}]}]"#
            ),
            TitleTemplateError::RepeatedField { .. }
        ));
        assert!(matches!(
            refused(r#"[{"height_mm": 4, "cells": [{"field": "project", "width_mm": 50}]}]"#),
            TitleTemplateError::RowTooLow { row: 1, .. }
        ));
        let error = refused("[]");
        assert_eq!(error, TitleTemplateError::NoRows);
        let message = TitleBlockTemplate::from_json(r#"{"schema": "x", "rows": []}"#).unwrap_err();
        assert!(
            message.to_string().contains("ketchup.title-block.v1"),
            "{message}"
        );
    }

    use super::super::logo::png_logo;

    fn with_logo(logo: Option<&str>, cell: bool) -> Result<TitleBlockTemplate, TitleTemplateError> {
        let logo = logo.map_or(String::new(), |uri| format!(r#""logo": "{uri}","#));
        let cell = if cell {
            r#"{"field": "logo", "width_mm": 30},"#
        } else {
            ""
        };
        TitleBlockTemplate::from_json(&format!(
            r#"{{"schema": "ketchup.title-block.v1", {logo}
                "rows": [{{"height_mm": 14, "cells": [{cell}
                    {{"field": "project", "width_mm": 120}}]}}]}}"#
        ))
    }

    /// An office's logo travels in its template, a half-transparent red PNG
    /// laid on white paper as it prints.
    #[test]
    fn a_template_carries_its_office_logo_on_paper() {
        let template = with_logo(Some(&png_logo(4, 2, [255, 0, 0, 128])), true).unwrap();
        let logo = template.logo.expect("the logo");
        assert_eq!([logo.width_px, logo.height_px], [4, 2]);
        assert_eq!(&logo.rgb[..3], &[255, 127, 127]);
        assert_eq!(template.rows[0].cells[0].field, CellField::Logo);
    }

    #[test]
    fn a_logo_without_its_cell_or_that_cannot_be_read_is_refused_with_why() {
        let png = png_logo(2, 2, [0, 0, 0, 255]);
        assert_eq!(
            with_logo(Some(&png), false).unwrap_err(),
            TitleTemplateError::LogoCell { has_logo: true }
        );
        assert_eq!(
            with_logo(None, true).unwrap_err(),
            TitleTemplateError::LogoCell { has_logo: false }
        );
        let why = |uri: &str| match with_logo(Some(uri), true).unwrap_err() {
            TitleTemplateError::Logo(logo) => logo,
            other => panic!("{uri}: {other:?}"),
        };
        assert_eq!(why("logo.png"), LogoError::NotDataUri);
        assert!(why("logo.png").to_string().contains("data URI"));
        assert_eq!(
            why("data:image/gif;base64,R0lG"),
            LogoError::MediaType {
                found: "image/gif".to_owned()
            }
        );
        assert!(matches!(
            why("data:image/png;base64,!!"),
            LogoError::Base64(_)
        ));
        let unreadable = why("data:image/png;base64,AAAA");
        assert!(matches!(unreadable, LogoError::Png(_)));
        assert!(std::error::Error::source(&unreadable).is_some());
        let huge = png_logo(MAX_SIDE + 1, 1, [0, 0, 0, 255]);
        assert_eq!(
            why(&huge),
            LogoError::TooManyPixels {
                width: MAX_SIDE + 1,
                height: 1
            }
        );
        let free_logo = TitleBlockTemplate::from_json(
            r#"{"schema": "ketchup.title-block.v1",
                "free_fields": [{"key": "logo", "label": "Logo"}],
                "rows": [{"height_mm": 9, "cells": [{"field": "project", "width_mm": 50}]}]}"#,
        );
        assert_eq!(
            free_logo.unwrap_err(),
            TitleTemplateError::FreeFieldKey { key: "logo".into() }
        );
    }

    const MAX_SIDE: u32 = super::super::MAX_LOGO_SIDE;
}
