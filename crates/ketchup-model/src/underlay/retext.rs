//! Texts of an underlay's drawing, read or drawn in Kečup, changed in Kečup (Peťo
//! 2026-12-08, bod 10): their letters, height, angle, font and whether bold or italic, kept
//! in [`UnderlayEdits::retexted_objects`] as they are now. A text keeps its anchor and
//! alignment; moved, turned or scaled after, its change goes with it.

use super::drawn::{readable_rotation, scale_of};
use super::edits::{UnderlayEdits, UnderlayObjectError, top_level, with_edits};
use super::objects::{Affine, UnderlayObject};
use super::text::UnderlayText;
use super::{UnderlayId, UnderlayLines, UnderlayPlanError, index};
use crate::document::{CommandBatch, Snapshot};

/// The font a text is drawn and written in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TextFont {
    /// The one its drawing gives it.
    #[default]
    AsRead,
    /// Arial, or a font of its widths.
    Sans,
    /// Times New Roman, or a font of its widths.
    Serif,
    /// The technical lettering of ISO 3098, for ISOCP and ISOCT.
    Technical,
}

/// The face a text is drawn in: its font, whether bold and whether italic.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextFace {
    pub font: TextFont,
    pub bold: bool,
    pub italic: bool,
}

/// What a text is now: its letters, lines separated by `'\n'`, its height and angle.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TextEdit {
    pub text: String,
    /// The height of a capital letter.
    pub height_mm: f64,
    /// Of the baseline, counterclockwise from +X.
    pub rotation_deg: f64,
    #[serde(default)]
    pub font: TextFont,
    #[serde(default)]
    pub bold: bool,
    #[serde(default)]
    pub italic: bool,
}

impl TextEdit {
    /// What `text` draws, in the font its drawing gives it.
    #[must_use]
    pub fn of(text: &UnderlayText) -> Self {
        Self {
            text: text.text.clone(),
            height_mm: text.height_mm,
            rotation_deg: text.rotation_rad.to_degrees(),
            font: TextFont::AsRead,
            bold: false,
            italic: false,
        }
    }

    /// Whether a drawing can hold it: letters other than spaces and no control character
    /// but line breaks, a finite height above zero and a finite angle. Bold is a font's, so
    /// one in the font its drawing gives it is not: that may have no bold.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        !(self.bold && self.font == TextFont::AsRead)
            && !self.text.trim().is_empty()
            && !self
                .text
                .chars()
                .any(|letter| letter.is_control() && letter != '\n')
            && self.height_mm.is_finite()
            && self.height_mm > 0.0
            && self.rotation_deg.is_finite()
    }

    /// The same once its text is mapped by `map`, a similarity.
    #[must_use]
    pub fn transformed(&self, map: &Affine) -> Self {
        Self {
            height_mm: self.height_mm * scale_of(map),
            rotation_deg: readable_rotation(map, self.rotation_deg.to_radians()).to_degrees(),
            ..self.clone()
        }
    }

    /// `text` with these letters, height, angle and face; its lines keep their spacing and
    /// wrapping width per height.
    fn apply(&self, text: &mut UnderlayText) {
        let scale = self.height_mm / text.height_mm;
        text.face = TextFace {
            font: self.font,
            bold: self.bold,
            italic: self.italic,
        };
        text.text.clone_from(&self.text);
        text.height_mm = self.height_mm;
        text.line_pitch_mm *= scale;
        text.wrap_width_mm *= scale;
        text.rotation_rad = self.rotation_deg.to_radians();
    }
}

/// Whether `object` is a text, which alone takes a [`TextEdit`].
#[must_use]
pub fn is_text(object: &UnderlayObject) -> bool {
    matches!(object.kind.name(), "TEXT" | "MTEXT")
}

/// What text object `object_id` of `lines`, the lines of an underlay drawn with `edits`,
/// is now; `None` for an object that draws no text.
#[must_use]
pub fn text_edit_of(
    lines: &UnderlayLines,
    edits: &UnderlayEdits,
    object_id: u32,
) -> Option<TextEdit> {
    let object = lines.objects().objects.get(index(object_id))?;
    let text = object.parts.iter().find_map(|part| {
        let texts = &lines.layers.get(index(part.layer))?.texts;
        texts
            .get(index(part.texts.start))
            .filter(|_| !part.texts.is_empty())
    })?;
    let drawn = TextEdit::of(text);
    Some(match edits.retexted_objects.get(&object_id) {
        Some(edit) => TextEdit {
            font: edit.font,
            bold: edit.bold,
            italic: edit.italic,
            ..drawn
        },
        None => drawn,
    })
}

/// One batch, so one Undo step, that makes the text object `object_id` of the drawing of
/// underlay `id`, whose lines as drawn now are `lines`, `edit`.
pub fn plan_underlay_text_edit(
    snapshot: &Snapshot,
    id: UnderlayId,
    lines: &UnderlayLines,
    object_id: u32,
    edit: TextEdit,
) -> Result<CommandBatch, UnderlayObjectError> {
    let underlay = snapshot
        .underlay(id)
        .ok_or(UnderlayObjectError::Plan(UnderlayPlanError::NotFound(id)))?;
    let objects = &lines.objects().objects;
    if objects.is_empty() {
        return Err(UnderlayObjectError::NoObjects);
    }
    if !is_text(top_level(objects, object_id)?) {
        return Err(UnderlayObjectError::NotAText(object_id));
    }
    if !edit.is_valid() {
        return Err(UnderlayObjectError::InvalidText);
    }
    let mut edits = underlay.edits.clone();
    edits.retexted_objects.insert(object_id, edit);
    Ok(with_edits(underlay, edits))
}

/// Whether every text change of `edits` is one a drawing can hold.
pub(super) fn are_valid(edits: &UnderlayEdits) -> bool {
    edits.retexted_objects.values().all(TextEdit::is_valid)
}

impl UnderlayLines {
    /// Draws each text object of `edits.retexted_objects` not taken out as it is now.
    pub(super) fn retexted(&mut self, edits: &UnderlayEdits) {
        for (id, edit) in &edits.retexted_objects {
            let Some(object) = self.objects.objects.get(index(*id)) else {
                continue;
            };
            if object.removed || !is_text(object) {
                continue;
            }
            for part in object.parts.clone() {
                let Some(layer) = self.layers.get_mut(index(part.layer)) else {
                    continue;
                };
                let end = index(part.texts.end).min(layer.texts.len());
                let start = index(part.texts.start).min(end);
                for text in &mut layer.texts[start..end] {
                    edit.apply(text);
                }
            }
        }
    }
}
