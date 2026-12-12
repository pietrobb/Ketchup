//! `drawing action=retext`: a client changes a text of a drawing, or a leader's text, as
//! the window's Text card does (Peťo 2026-12-08, bod 10; capability review 1481): its
//! letters, height, angle, font, bold and italic, one Undo step; what it leaves out stays.

use super::dimension::DimensionRefusal;
use super::*;
use ketchup_model::underlay::UnderlayId;
use ketchup_model::underlay::retext::{
    DrawingFont, TextFont, plan_underlay_text_edit, plan_underlay_text_font, text_edit_of,
};

/// A font a client names.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FontName {
    AsRead,
    Sans,
    Serif,
    Technical,
}

impl From<FontName> for TextFont {
    fn from(font: FontName) -> Self {
        match font {
            FontName::AsRead => Self::AsRead,
            FontName::Sans => Self::Sans,
            FontName::Serif => Self::Serif,
            FontName::Technical => Self::Technical,
        }
    }
}

const fn font_name(font: TextFont) -> &'static str {
    match font {
        TextFont::AsRead => "as_read",
        TextFont::Sans => "sans",
        TextFont::Serif => "serif",
        TextFont::Technical => "technical",
    }
}

/// `drawing_retext`: text or leader `object_id` takes what is given; a leader's
/// `rotation_deg` is ignored, its text staying level. With `all_texts` instead, every text
/// of the drawing, its dimensions' and its blocks' too, takes `font` and `bold` (Peťo
/// k44420).
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RetextRequest {
    #[serde(default)]
    expected: Option<Stamp>,
    #[serde(default)]
    underlay_id: Option<u64>,
    #[serde(default)]
    object_id: Option<u32>,
    #[serde(default)]
    all_texts: bool,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    height_mm: Option<f64>,
    #[serde(default)]
    rotation_deg: Option<f64>,
    #[serde(default)]
    font: Option<FontName>,
    #[serde(default)]
    bold: Option<bool>,
    #[serde(default)]
    italic: Option<bool>,
}

impl LiveBridge {
    pub(super) fn drawing_retext(
        &mut self,
        app: &mut KetchupApp,
        request: &RetextRequest,
        ui_busy: bool,
        cancelled: &AtomicBool,
    ) -> Result<Value, DimensionRefusal> {
        use DimensionRefusal::{Edit, Recorded};
        Self::guard(app, &request.expected).map_err(Recorded)?;
        Self::available(app, ui_busy).map_err(Recorded)?;
        let snapshot = app.document.current();
        let underlay = super::super::underlay_regions::one_underlay(&snapshot, request.underlay_id)
            .map_err(Recorded)?;
        let id = underlay.id;
        if request.all_texts {
            return self.drawing_refont(app, request, id, cancelled);
        }
        let object = request.object_id.ok_or(Recorded("invalid_params"))?;
        let lines = app
            .cached_underlay_lines(underlay)
            .ok_or(Recorded("entity_not_found"))?;
        let Some(now) = text_edit_of(&lines, &underlay.edits, object) else {
            let count = lines.objects().objects.len();
            let error = if usize::try_from(object).is_ok_and(|at| at < count) {
                UnderlayObjectError::NotAText(object)
            } else {
                UnderlayObjectError::NotFound(object)
            };
            return Err(Edit(UnderlayEditError::Plan(error)));
        };
        // The client speaks document mm and angles; the drawing keeps its own.
        let to_document = underlay.plane_map();
        let to_lines = inverse(&to_document).ok_or(Recorded("invalid_params"))?;
        let mut edit = now.transformed(&to_document);
        if let Some(text) = &request.text {
            edit.text.clone_from(text);
        }
        edit.height_mm = request.height_mm.unwrap_or(edit.height_mm);
        edit.rotation_deg = request.rotation_deg.unwrap_or(edit.rotation_deg);
        edit.font = request.font.map_or(edit.font, TextFont::from);
        edit.bold = request.bold.unwrap_or(edit.bold);
        edit.italic = request.italic.unwrap_or(edit.italic);
        let mut given = edit.transformed(&to_lines);
        if request.height_mm.is_none() {
            given.height_mm = now.height_mm;
        }
        if request.rotation_deg.is_none() {
            given.rotation_deg = now.rotation_deg;
        }
        Self::require_request_authority(cancelled).map_err(Recorded)?;
        let changes = app
            .edit_underlay_drawing(id, FindRegions::Here, |snapshot, lines| {
                plan_underlay_text_edit(snapshot, id, lines, object, given)
            })
            .map_err(Edit)?;
        self.query.invalidate();
        Ok(with_followed(
            json!({
                "object_id": object,
                "text": edit.text,
                "height_mm": edit.height_mm,
                "rotation_deg": edit.rotation_deg,
                "font": font_name(edit.font),
                "bold": edit.bold,
                "italic": edit.italic,
                "underlay_id": id.0,
                "dirty": app.is_dirty(),
            }),
            &changes,
        ))
    }

    /// Every text of the drawing of underlay `id` in the font `request` gives, one Undo
    /// step; only `font`, other than as_read, and `bold` are taken.
    fn drawing_refont(
        &mut self,
        app: &mut KetchupApp,
        request: &RetextRequest,
        id: UnderlayId,
        cancelled: &AtomicBool,
    ) -> Result<Value, DimensionRefusal> {
        use DimensionRefusal::{Edit, Recorded};
        let one_text = request.object_id.is_some()
            || request.text.is_some()
            || request.height_mm.is_some()
            || request.rotation_deg.is_some()
            || request.italic.is_some();
        let font = DrawingFont {
            font: request.font.map_or(TextFont::AsRead, TextFont::from),
            bold: request.bold.unwrap_or(false),
        };
        if one_text || !font.is_valid() {
            return Err(Recorded("invalid_params"));
        }
        Self::require_request_authority(cancelled).map_err(Recorded)?;
        let changes = app
            .edit_underlay_drawing(id, FindRegions::Here, |snapshot, _| {
                plan_underlay_text_font(snapshot, id, font)
            })
            .map_err(Edit)?;
        self.query.invalidate();
        Ok(with_followed(
            json!({
                "all_texts": true,
                "font": font_name(font.font),
                "bold": font.bold,
                "underlay_id": id.0,
                "dirty": app.is_dirty(),
            }),
            &changes,
        ))
    }
}
