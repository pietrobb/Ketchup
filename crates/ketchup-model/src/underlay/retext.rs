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

/// The font every text of a drawing is set in at once (Peťo k44420: 984 texts of a DWG
/// changed one by one to ISO 3098 left out its dimensions and the attributes of its
/// blocks): its texts, attributes, leaders and the texts of its dimensions, each as bold as
/// this and italic as it was. Written back as the drawing's text styles set in its font
/// file, so its dimension styles and blocks take it as well.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DrawingFont {
    pub font: TextFont,
    pub bold: bool,
}

impl DrawingFont {
    /// Whether it names a font Kečup draws: the one a drawing gives each text is no font.
    #[must_use]
    pub fn is_valid(self) -> bool {
        self.font != TextFont::AsRead
    }
}

/// The part of a text's font ([`super::LineStyle::font`]) telling that its drawing slants
/// its letters: a TEXT's oblique angle (group 51), its style's (STYLE group 50) or an
/// MTEXT's `\Q`, as Kečup writes an italic without an italic font. It is drawn italic
/// (capability review 1488).
pub const SLANTED: &str = "oblique";

/// The face a text is drawn in: its font, whether bold and whether italic.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextFace {
    pub font: TextFont,
    pub bold: bool,
    pub italic: bool,
}

impl TextFace {
    /// The face a text whose style names `font` ([`super::LineStyle::font`]: its style's
    /// font file and family, then `; ` and each font it switches to) is drawn in: the first
    /// font it switches to that Kečup draws, else its style's; as read for one it does not
    /// draw. A DWG text set in Arial is drawn in Arial, as one changed to Arial in Kečup
    /// (capability review 1462).
    #[must_use]
    pub fn of_font(font: &str) -> Self {
        let (style, switched) = font.split_once(';').unwrap_or((font, ""));
        let face = switched
            .split(';')
            .chain(std::iter::once(style))
            .flat_map(|part| part.split(','))
            .find_map(Self::of_name)
            .unwrap_or(Self::AS_READ);
        let slanted = font.split([';', ',']).any(|part| part.trim() == SLANTED);
        Self {
            italic: face.italic || slanted,
            ..face
        }
    }

    /// The face its drawing gives a text, upright and not bold.
    const AS_READ: Self = Self {
        font: TextFont::AsRead,
        bold: false,
        italic: false,
    };

    /// The face of one font name or file: `arialbd.ttf`, `Times New Roman Italic`,
    /// `isocp.shx`.
    fn of_name(name: &str) -> Option<Self> {
        let name = name.trim().to_lowercase();
        let file = name.rsplit(['/', '\\']).next().unwrap_or(&name);
        let stem = file
            .strip_suffix(".ttf")
            .or_else(|| file.strip_suffix(".shx"))
            .or_else(|| file.strip_suffix(".otf"))
            .unwrap_or(file);
        if stem.starts_with("isoc") || stem.contains("3098") {
            // ISOCT is ISOCP with every stroke drawn twice: Kečup's bold.
            return Some(Self {
                font: TextFont::Technical,
                bold: stem.starts_with("isoct"),
                ..Self::AS_READ
            });
        }
        let (font, rest) = [
            ("arial", TextFont::Sans),
            ("helvetica", TextFont::Sans),
            ("liberation sans", TextFont::Sans),
            ("times", TextFont::Serif),
            ("liberation serif", TextFont::Serif),
        ]
        .into_iter()
        .find_map(|(family, font)| Some((font, stem.strip_prefix(family)?)))?;
        let rest = rest.trim();
        Some(Self {
            font,
            bold: rest.contains("bold") || matches!(rest, "bd" | "bi"),
            italic: rest.contains("italic") || matches!(rest, "i" | "bi"),
        })
    }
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
    /// What `text` draws, in the face it is drawn in: as read where Kečup does not draw
    /// the font its drawing gives it.
    #[must_use]
    pub fn of(text: &UnderlayText) -> Self {
        Self {
            text: text.text.clone(),
            height_mm: text.height_mm,
            rotation_deg: text.rotation_rad.to_degrees(),
            font: text.face.font,
            bold: text.face.bold,
            italic: text.face.italic,
        }
    }

    /// Whether a drawing can hold it: letters other than spaces and no control character
    /// but line breaks and tabs (an MTEXT of a DWG legend has them, Peťo k44420), a finite
    /// height above zero and a finite angle. Bold is a font's, so one in the font its
    /// drawing gives it is not: that may have no bold.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        !(self.bold && self.font == TextFont::AsRead)
            && !self.text.trim().is_empty()
            && !self
                .text
                .chars()
                .any(|letter| letter.is_control() && !matches!(letter, '\n' | '\t'))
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
    /// wrapping width per height. As read keeps the face its drawing gives it, italic or
    /// upright as asked: its drawing is written leaning or not alike (capability review 1489).
    fn apply(&self, text: &mut UnderlayText) {
        let scale = self.height_mm / text.height_mm;
        text.face = if self.font == TextFont::AsRead {
            TextFace {
                italic: self.italic,
                ..text.face
            }
        } else {
            TextFace {
                font: self.font,
                bold: self.bold,
                italic: self.italic,
            }
        };
        text.text.clone_from(&self.text);
        text.height_mm = self.height_mm;
        text.line_pitch_mm *= scale;
        text.wrap_width_mm *= scale;
        text.rotation_rad = self.rotation_deg.to_radians();
    }
}

/// Whether `object` is a text, which alone takes a [`TextEdit`]: a TEXT, an MTEXT, an
/// attribute definition drawn as a text, or an attribute of an insert (capability review
/// 1496).
#[must_use]
pub fn is_text(object: &UnderlayObject) -> bool {
    matches!(object.kind.name(), "TEXT" | "MTEXT" | "ATTDEF" | "ATTRIB")
}

/// Whether `object` is an attribute, whose text is of one line.
fn is_attribute(object: &UnderlayObject) -> bool {
    matches!(object.kind.name(), "ATTDEF" | "ATTRIB")
}

/// The attributes of insert `object_id` of `lines` that draw a text, each with its tag, in
/// the drawing's order: the texts a Text card of the insert offers (capability review
/// 1496).
#[must_use]
pub fn attribute_texts(lines: &UnderlayLines, object_id: u32) -> Vec<(u32, String)> {
    let objects = &lines.objects().objects;
    let tags = match objects.get(index(object_id)).map(|object| &object.detail) {
        Some(super::objects::ObjectDetail::Insert { attributes, .. }) => attributes.as_slice(),
        _ => &[],
    };
    ((0_u32..).zip(objects))
        .filter(|(_, object)| object.parent == Some(object_id) && object.kind.name() == "ATTRIB")
        .enumerate()
        .filter_map(|(nth, (id, object))| {
            let draws = !object.removed && first_text(lines, id).is_some();
            let tag = tags
                .get(nth)
                .map_or_else(String::new, |(tag, _)| tag.clone());
            draws.then_some((id, tag))
        })
        .collect()
}

/// What text object `object_id` of `lines`, the lines of an underlay drawn with `edits`,
/// is now, or the text of a leader; `None` for an object that is no text.
#[must_use]
pub fn text_edit_of(
    lines: &UnderlayLines,
    edits: &UnderlayEdits,
    object_id: u32,
) -> Option<TextEdit> {
    if let Some(leader) = lines.leader(edits, object_id) {
        return Some(leader.text_edit());
    }
    let object = lines.objects().objects.get(index(object_id))?;
    if !is_text(object) {
        return None;
    }
    let drawn = TextEdit::of(first_text(lines, object_id)?);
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

/// The first text object `object_id` of `lines` draws.
fn first_text(lines: &UnderlayLines, object_id: u32) -> Option<&UnderlayText> {
    let object = lines.objects().objects.get(index(object_id))?;
    object.parts.iter().find_map(|part| {
        let texts = &lines.layers.get(index(part.layer))?.texts;
        texts
            .get(index(part.texts.start))
            .filter(|_| !part.texts.is_empty())
    })
}

/// `edit` of text object `object_id` of `lines`; as read, of a text its drawing sets in a
/// font Kečup draws, in that font as bold as read. So it is written in Kečup's style of
/// that font, upright or italic as asked, and opened again as it is drawn, also where its
/// font file is italic of its own, as `ariali.ttf` (capability review 1489).
pub(super) fn in_read_font(lines: &UnderlayLines, object_id: u32, edit: TextEdit) -> TextEdit {
    if edit.font != TextFont::AsRead {
        return edit;
    }
    let read =
        first_text(lines, object_id).map(|text| TextFace::of_font(&lines.style(text.style).font));
    match read {
        Some(read) if read.font != TextFont::AsRead => TextEdit {
            font: read.font,
            bold: read.bold,
            ..edit
        },
        _ => edit,
    }
}

/// One batch, so one Undo step, that makes the text object `object_id` of the drawing of
/// underlay `id`, whose lines as drawn now are `lines`, `edit`. A leader takes the
/// letters, height and face of `edit` as its text's, its text staying level (capability
/// review 1481).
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
    let object = match placing_insert(objects, object_id) {
        Some(_) => &objects[index(object_id)],
        None => top_level(objects, object_id)?,
    };
    if let Some(leader) = lines.leader(&underlay.edits, object_id) {
        if !edit.is_valid() {
            return Err(UnderlayObjectError::InvalidText);
        }
        let leader = leader.with_text(&edit);
        return super::leader::plan_underlay_leader_edit(snapshot, id, lines, object_id, leader);
    }
    if !is_text(object) {
        return Err(UnderlayObjectError::NotAText(object_id));
    }
    // An attribute is written as one line.
    if !edit.is_valid() || (is_attribute(object) && edit.text.contains('\n')) {
        return Err(UnderlayObjectError::InvalidText);
    }
    let mut edits = underlay.edits.clone();
    let edit = in_read_font(lines, object_id, edit);
    edits.retexted_objects.insert(object_id, edit);
    Ok(with_edits(underlay, edits))
}

/// One batch, so one Undo step, that sets every text of the drawing of underlay `id` in
/// `font` ([`DrawingFont`]): the texts changed before and the leaders drawn or edited take
/// it too, keeping their letters, height, angle and italic.
pub fn plan_underlay_text_font(
    snapshot: &Snapshot,
    id: UnderlayId,
    font: DrawingFont,
) -> Result<CommandBatch, UnderlayObjectError> {
    use super::drawn::AddedObject;
    use super::read_dimension::ReadDimension;
    let underlay = snapshot
        .underlay(id)
        .ok_or(UnderlayObjectError::Plan(UnderlayPlanError::NotFound(id)))?;
    if !font.is_valid() {
        return Err(UnderlayObjectError::InvalidText);
    }
    let mut edits = underlay.edits.clone();
    edits.text_font = Some(font);
    for edit in edits.retexted_objects.values_mut() {
        edit.font = font.font;
        edit.bold = font.bold;
    }
    let read_leaders = edits
        .redimensioned_objects
        .values_mut()
        .filter_map(|now| match now {
            ReadDimension::Leader(leader) => Some(leader),
            _ => None,
        });
    let added_leaders = edits.added.iter_mut().filter_map(|added| match added {
        AddedObject::Redimensioned {
            dimension: ReadDimension::Leader(leader),
            ..
        }
        | AddedObject::Leader { leader, .. } => Some(leader),
        _ => None,
    });
    for leader in read_leaders.chain(added_leaders) {
        leader.font = font.font;
        leader.bold = font.bold;
    }
    Ok(with_edits(underlay, edits))
}

/// The top-level insert that placed attribute `object_id` of `objects`, neither taken out;
/// `None` for another object.
pub(crate) fn placing_insert(objects: &[UnderlayObject], object_id: u32) -> Option<u32> {
    let object = objects.get(index(object_id))?;
    let parent = object.parent?;
    let insert = objects.get(index(parent))?;
    let placed = object.kind.name() == "ATTRIB"
        && !object.removed
        && !insert.removed
        && insert.parent.is_none()
        && insert.kind.name() == "INSERT";
    placed.then_some(parent)
}

/// The attributes insert `object` of `objects` placed, one for each ATTRIB that follows it
/// in the drawing, in that order.
pub(crate) fn attribute_ids(objects: &[UnderlayObject], object: u32) -> Vec<u32> {
    ((0_u32..).zip(objects))
        .filter(|(_, child)| child.parent == Some(object) && child.kind.name() == "ATTRIB")
        .map(|(id, _)| id)
        .collect()
}

/// Gives the text changes of the attributes of `object`, moved by `map`, the move; of a
/// copy of it, whose first object is `copy`, when `copy` is given: its attributes are as
/// many objects past it as they are past `object`.
pub(super) fn carry_attribute_edits(
    edits: &mut UnderlayEdits,
    objects: &[UnderlayObject],
    object: u32,
    map: &Affine,
    copy: Option<u32>,
) {
    for attribute in attribute_ids(objects, object) {
        let Some(edit) = edits.retexted_objects.get(&attribute) else {
            continue;
        };
        let moved = edit.transformed(map);
        match copy {
            Some(copy) => {
                let at = copy.saturating_add(attribute.saturating_sub(object));
                edits.retexted_objects.insert(at, moved);
            }
            None => {
                edits.retexted_objects.insert(attribute, moved);
            }
        }
    }
}

/// Whether every text change of `edits` is one a drawing can hold.
pub(super) fn are_valid(edits: &UnderlayEdits) -> bool {
    edits.retexted_objects.values().all(TextEdit::is_valid)
}

impl UnderlayLines {
    /// Draws every text in `edits.text_font` where it is given, then each text object of
    /// `edits.retexted_objects` not taken out as it is now.
    pub(super) fn retexted(&mut self, edits: &UnderlayEdits) {
        if let Some(font) = edits.text_font {
            for text in self.layers.iter_mut().flat_map(|layer| &mut layer.texts) {
                text.face.font = font.font;
                text.face.bold = font.bold;
            }
        }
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
