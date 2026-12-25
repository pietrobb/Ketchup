//! The texts changed in Kečup ([`UnderlayEdits::retexted_objects`], Peťo 2026-12-08 bod 10)
//! written into their entities, kept or added: a TEXT's letters (1), height (40) and angle
//! (50), an MTEXT's (1 and its pieces 3, 40, and 50 or its direction 11). A TEXT given more
//! lines than one is written as an MTEXT, which a DXF 12 drawing has not.
//!
//! The font is a text style (7) named for it, written into the drawing's STYLE table where
//! it has none: Arial and Times New Roman in their TrueType files, bold and italic each in
//! its own, ISO 3098 as AutoCAD's `isocp.shx`, bold `isoct.shx`. An italic text in ISO 3098
//! or in the font its drawing gives it leans 15° (51 of a TEXT, `\Q15;` of an MTEXT).

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use super::super::code_page::CodePage;
use super::super::text::{mtext_plain, special_characters};
use super::linetypes::TableRecords;
use super::{Drawing, DxfEditRefusal, EditedDxfError, Frame, Pair, number, pairs, take_handle};
use crate::tolerance::NEGLIGIBLE;
use crate::underlay::drawn::AddedObject;
use crate::underlay::edits::UnderlayEdits;
use crate::underlay::leader::Leader;
use crate::underlay::read_dimension::ReadDimension;
use crate::underlay::retext::{DrawingFont, TextEdit, TextFace, TextFont};

/// The bytes that replace a range of the drawing's.
type Replacement = (Range<usize>, Vec<u8>);

/// How far an italic text without an italic font of its own leans, in degrees.
pub(super) const LEAN_DEG: &str = "15";

/// The text style `edit` is written in, its name and font file; `None` for the one its
/// drawing gives it. The names are of letters and `_` alone, as DXF 12 takes them.
pub(super) fn style_of(edit: &TextEdit) -> Option<(&'static str, &'static str)> {
    Some(match (edit.font, edit.bold, edit.italic) {
        (TextFont::AsRead, ..) => return None,
        (TextFont::Sans, false, false) => ("KECUP_ARIAL", "arial.ttf"),
        (TextFont::Sans, true, false) => ("KECUP_ARIAL_BOLD", "arialbd.ttf"),
        (TextFont::Sans, false, true) => ("KECUP_ARIAL_ITALIC", "ariali.ttf"),
        (TextFont::Sans, true, true) => ("KECUP_ARIAL_BOLD_ITALIC", "arialbi.ttf"),
        (TextFont::Serif, false, false) => ("KECUP_TIMES", "times.ttf"),
        (TextFont::Serif, true, false) => ("KECUP_TIMES_BOLD", "timesbd.ttf"),
        (TextFont::Serif, false, true) => ("KECUP_TIMES_ITALIC", "timesi.ttf"),
        (TextFont::Serif, true, true) => ("KECUP_TIMES_BOLD_ITALIC", "timesbi.ttf"),
        (TextFont::Technical, false, _) => ("KECUP_ISO3098", "isocp.shx"),
        (TextFont::Technical, true, _) => ("KECUP_ISO3098_BOLD", "isoct.shx"),
    })
}

/// The file of `font`, italic where its family has an italic file and `italic`.
fn font_file(font: DrawingFont, italic: bool) -> Option<&'static str> {
    let edit = TextEdit {
        text: String::new(),
        height_mm: 1.0,
        rotation_deg: 0.0,
        font: font.font,
        bold: font.bold,
        italic,
    };
    style_of(&edit).map(|(_, file)| file)
}

/// The records whose letters may switch fonts of their own: MTEXTs, a dimension's own text
/// and attributes, of many lines too.
const LETTERED: &[&[u8]] = &[b"MTEXT", b"DIMENSION", b"ATTRIB", b"ATTDEF"];

/// The letters of an MTEXT, `raw` as written, without the fonts they switch to (`\f`,
/// `\F`); every other code stays.
fn without_font_codes(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw.len());
    let mut at = 0;
    while let Some(&byte) = raw.get(at) {
        match (byte, raw.get(at + 1)) {
            (b'\\', Some(b'f' | b'F')) => {
                let close = (raw[at..].iter()).position(|&byte| byte == b';');
                at = close.map_or(raw.len(), |close| at + close + 1);
            }
            // Another code or an escaped letter: `\\` is no start of a code.
            (b'\\', Some(&next)) => {
                out.extend_from_slice(&[byte, next]);
                at += 2;
            }
            _ => {
                out.push(byte);
                at += 1;
            }
        }
    }
    out
}

/// `entity` without the extended data of `application` (group 1001 and what follows up to
/// the next) of its first record.
fn without_application_data(entity: &[u8], application: &[u8]) -> Result<Vec<u8>, EditedDxfError> {
    let pairs = pairs(entity)?;
    let record = first_record(&pairs);
    let Some(start) = record.iter().position(|pair| {
        pair.code == 1001
            && entity[pair.value()]
                .trim_ascii()
                .eq_ignore_ascii_case(application)
    }) else {
        return Ok(entity.to_vec());
    };
    let stop = (record[start + 1..].iter())
        .position(|pair| pair.code == 1001)
        .map_or(record.len(), |at| start + 1 + at);
    let mut out = entity[..record[start].start()].to_vec();
    out.extend_from_slice(&entity[record[stop - 1].end()..]);
    Ok(out)
}

/// Whether `edit` is italic in a font without an italic file of its own, so leans.
pub(super) fn leans(edit: &TextEdit) -> bool {
    edit.italic && matches!(edit.font, TextFont::AsRead | TextFont::Technical)
}

/// The code an MTEXT of `edit` starts with: leaning where it [`leans`], upright of its own
/// in the font its drawing gives it where its style, `slanted`, slants (capability review
/// 1489), else none.
fn lean_code(edit: &TextEdit, slanted: bool) -> Vec<u8> {
    if leans(edit) {
        format!("\\Q{LEAN_DEG};").into_bytes()
    } else if slanted && edit.font == TextFont::AsRead {
        b"\\Q0;".to_vec()
    } else {
        Vec::new()
    }
}

/// The pairs of the first record of `pairs`.
fn first_record(pairs: &[Pair]) -> &[Pair] {
    let end = (pairs.iter().skip(1))
        .position(|pair| pair.code == 0)
        .map_or(pairs.len(), |at| at + 1);
    &pairs[..end]
}

/// `entity` with the value of group `code` of its first record `value`: set where it has
/// the group, else put after the last of the groups `after` it has, or at its end.
fn with_set(
    entity: &[u8],
    eol: &[u8],
    code: i32,
    value: &[u8],
    after: &[i32],
) -> Result<Vec<u8>, EditedDxfError> {
    let pairs = pairs(entity)?;
    let record = first_record(&pairs);
    let mut out = Vec::with_capacity(entity.len() + value.len() + 8);
    if let Some(own) = record.iter().find(|pair| pair.code == code) {
        out.extend_from_slice(&entity[..own.value().start]);
        out.extend_from_slice(value);
        out.extend_from_slice(eol);
        out.extend_from_slice(&entity[own.end()..]);
        return Ok(out);
    }
    let at = (record.iter())
        .rposition(|pair| after.contains(&pair.code))
        .map_or_else(|| record.last().map_or(0, Pair::end), |at| record[at].end());
    out.extend_from_slice(&entity[..at]);
    out.extend_from_slice(format!("{code:>3}").as_bytes());
    out.extend_from_slice(eol);
    out.extend_from_slice(value);
    out.extend_from_slice(eol);
    out.extend_from_slice(&entity[at..]);
    Ok(out)
}

/// `entity` without the groups `codes` of its first record.
fn without(entity: &[u8], codes: &[i32]) -> Result<Vec<u8>, EditedDxfError> {
    let pairs = pairs(entity)?;
    let mut out = Vec::with_capacity(entity.len());
    let mut copied = 0;
    for pair in first_record(&pairs)
        .iter()
        .filter(|pair| codes.contains(&pair.code))
    {
        out.extend_from_slice(&entity[copied..pair.start()]);
        copied = pair.end();
    }
    out.extend_from_slice(&entity[copied..]);
    Ok(out)
}

/// The value of the first group `code` of `record`, read as a `T`.
fn value_of<T: std::str::FromStr>(entity: &[u8], record: &[Pair], code: i32) -> Option<T> {
    let pair = record.iter().find(|pair| pair.code == code)?;
    std::str::from_utf8(entity[pair.value()].trim_ascii())
        .ok()
        .and_then(|text| text.parse().ok())
}

/// The value of the first group `code` of `record`, a finite number.
pub(super) fn number_of(entity: &[u8], record: &[Pair], code: i32) -> Option<f64> {
    value_of::<f64>(entity, record, code).filter(|value| value.is_finite())
}

impl Drawing<'_> {
    /// `entity`, the records of text object `object` as written, as `edit` makes it.
    pub(super) fn retexted(
        &self,
        object: u32,
        entity: &[u8],
        edit: &TextEdit,
        frame: &Frame,
    ) -> Result<Vec<u8>, EditedDxfError> {
        let pairs = pairs(entity)?;
        let kind = pairs
            .first()
            .map_or(&b""[..], |pair| entity[pair.value()].trim_ascii());
        let high = edit.height_mm / frame.mm_per_unit;
        let height = number(high);
        if kind.eq_ignore_ascii_case(b"MTEXT") {
            self.retexted_mtext(entity, edit, high)
        } else if kind.eq_ignore_ascii_case(b"ATTDEF") && !edit.text.contains('\n') {
            // Drawn as a text, its default value (1) is what it shows.
            self.retexted_text(entity, edit, &height)
        } else if !kind.eq_ignore_ascii_case(b"TEXT") {
            Err(DxfEditRefusal::NotMappable {
                object,
                kind: String::from_utf8_lossy(kind).into_owned(),
            }
            .into())
        } else if !edit.text.contains('\n') {
            self.retexted_text(entity, edit, &height)
        } else if self.subclassed {
            self.text_as_mtext(entity, edit, &height)
        } else {
            Err(DxfEditRefusal::TextLinesInDxf12 { object }.into())
        }
    }

    /// `entity`, the records of an INSERT as written, its n-th ATTRIB given `edit_of(n)`
    /// where that is one: its value (1), height, angle and style as a TEXT's, its tag, its
    /// other ATTRIBs and its SEQEND as they are (capability review 1496).
    pub(super) fn attributes_retexted<'e>(
        &self,
        entity: &[u8],
        edit_of: impl Fn(usize) -> Option<&'e TextEdit>,
        frame: &Frame,
    ) -> Result<Vec<u8>, EditedDxfError> {
        let pairs = pairs(entity)?;
        let starts = (pairs.iter().enumerate())
            .filter(|(_, pair)| pair.code == 0)
            .map(|(at, _)| at)
            .collect::<Vec<_>>();
        let mut out = Vec::with_capacity(entity.len());
        let (mut copied, mut nth) = (0, 0);
        for (record, &at) in starts.iter().enumerate() {
            if !entity[pairs[at].value()]
                .trim_ascii()
                .eq_ignore_ascii_case(b"ATTRIB")
            {
                continue;
            }
            nth += 1;
            let Some(edit) = edit_of(nth - 1) else {
                continue;
            };
            let start = pairs[at].start();
            let end = (starts.get(record + 1)).map_or(entity.len(), |&next| pairs[next].start());
            let height = number(edit.height_mm / frame.mm_per_unit);
            out.extend_from_slice(&entity[copied..start]);
            out.extend(self.retexted_text(&entity[start..end], edit, &height)?);
            copied = end;
        }
        out.extend_from_slice(&entity[copied..]);
        Ok(out)
    }

    /// A TEXT `entity` given the one line of `edit`, `height` high.
    fn retexted_text(
        &self,
        entity: &[u8],
        edit: &TextEdit,
        height: &str,
    ) -> Result<Vec<u8>, EditedDxfError> {
        let eol = self.eol;
        let pairs = pairs(entity)?;
        // Seen from below (extrusion −Z) its angle is measured the other way.
        let mirrored = number_of(entity, first_record(&pairs), 230).is_some_and(|z| z < 0.0);
        let rotation = if mirrored {
            180.0 - edit.rotation_deg
        } else {
            edit.rotation_deg
        };
        let out = with_set(entity, eol, 1, &self.text(&edit.text), &[40])?;
        let out = with_set(&out, eol, 40, height.as_bytes(), &[30, 20, 10])?;
        let rotation = number(rotation.rem_euclid(360.0));
        let out = with_set(&out, eol, 50, rotation.as_bytes(), &[1, 40])?;
        let out = if leans(edit) {
            with_set(&out, eol, 51, LEAN_DEG.as_bytes(), &[41, 50, 1])?
        } else if edit.font == TextFont::AsRead && self.slants(entity, first_record(&pairs)) {
            // Upright of its own in a style that slants (capability review 1489).
            with_set(&out, eol, 51, b"0", &[41, 50, 1])?
        } else {
            without(&out, &[51])?
        };
        match style_of(edit) {
            Some((name, _)) => with_set(&out, eol, 7, &self.name(name), &[51, 41, 50, 1]),
            None => Ok(out),
        }
    }

    /// An MTEXT `entity` given the lines of `edit`, `height` high. Where `edit` keeps its
    /// letters, their format codes stay ([`Self::formatted_letters`]); else they go with
    /// them. The width and height it measured (42, 43) are its old letters', so they go.
    fn retexted_mtext(
        &self,
        entity: &[u8],
        edit: &TextEdit,
        height: f64,
    ) -> Result<Vec<u8>, EditedDxfError> {
        let eol = self.eol;
        let read = pairs(entity)?;
        let record = first_record(&read);
        let slanted = self.slants(entity, record);
        let letters = self
            .formatted_letters(entity, record, edit, height, slanted)
            .unwrap_or_else(|| self.mtext_of(edit, slanted));
        let out = without(entity, &[3, 42, 43])?;
        let out = with_set(&out, eol, 1, &letters, &[72, 71, 41, 40])?;
        let out = with_set(&out, eol, 40, number(height).as_bytes(), &[30, 20, 10])?;
        let pairs = pairs(&out)?;
        let directed = first_record(&pairs).iter().any(|pair| pair.code == 11);
        let (sin, cos) = edit.rotation_deg.to_radians().sin_cos();
        let out = if directed {
            let out = with_set(&out, eol, 11, number(cos).as_bytes(), &[])?;
            let out = with_set(&out, eol, 21, number(sin).as_bytes(), &[11])?;
            with_set(&out, eol, 31, b"0", &[21])?
        } else {
            out
        };
        let rotation = number(edit.rotation_deg.rem_euclid(360.0));
        // Its direction decides; an angle it has besides is set alike.
        let angled = first_record(&pairs).iter().any(|pair| pair.code == 50);
        let out = if angled || !directed {
            with_set(&out, eol, 50, rotation.as_bytes(), &[7, 1])?
        } else {
            out
        };
        match style_of(edit) {
            Some((name, _)) => with_set(&out, eol, 7, &self.name(name), &[1]),
            None => Ok(out),
        }
    }

    /// Whether the text style of the text `entity`, of first record `record`, slants.
    fn slants(&self, entity: &[u8], record: &[Pair]) -> bool {
        let style = value_of::<String>(entity, record, 7)
            .map_or_else(|| "STANDARD".to_owned(), |style| style.to_ascii_uppercase());
        self.slanted_text_styles.contains(&style)
    }

    /// The text of an MTEXT of `edit`'s lines, leaning where it [`leans`]; upright of its
    /// own in the font its drawing gives it where its style, `slanted`, slants (capability
    /// review 1489).
    pub(super) fn mtext_of(&self, edit: &TextEdit, slanted: bool) -> Vec<u8> {
        let mut letters = lean_code(edit, slanted);
        letters.extend(self.mtext(&edit.text));
        letters
    }

    /// The letters of the MTEXT `entity`, of first record `record`, as written, where
    /// `edit` keeps them, `height` high: what they were set in otherwise than its style
    /// stays (heights `\H`, underline `\L`, stacked fractions `\S`, `%%c`), but the fonts
    /// they switch to (`\f`, `\F`) where `edit` gives a font, and how they slant (`\Q`),
    /// which `edit` decides as [`Self::mtext_of`]; a height set in drawing units
    /// (`\H2.5;`) scales as the text does (Peťo k44420: a legend lost them all). `None`
    /// where `edit` changes its letters.
    fn formatted_letters(
        &self,
        entity: &[u8],
        record: &[Pair],
        edit: &TextEdit,
        height: f64,
        slanted: bool,
    ) -> Option<Vec<u8>> {
        // Long letters come in pieces of group 3 before the last, group 1.
        let raw = (record.iter().filter(|pair| pair.code == 3))
            .chain(record.iter().filter(|pair| pair.code == 1))
            .flat_map(|pair| {
                let value = &entity[pair.value()];
                value.strip_suffix(b"\r").unwrap_or(value).iter().copied()
            })
            .collect::<Vec<_>>();
        let page = self
            .code_page
            .unwrap_or(CodePage::Standard(encoding_rs::UTF_8));
        let read = page.decode(&raw)?;
        let plain = special_characters(&mtext_plain(&read, &mut Vec::new(), &mut None), page);
        if plain != edit.text {
            return None;
        }
        let scale = height / number_of(entity, record, 40)?;
        let mut out = lean_code(edit, slanted);
        let mut at = 0;
        while let Some(&byte) = raw.get(at) {
            let code = raw.get(at + 1).copied();
            if byte != b'\\' || code.is_none() {
                out.push(byte);
                at += 1;
                continue;
            }
            let close = (raw[at + 2..].iter()).position(|&byte| byte == b';');
            let (parameter, end) = match close {
                Some(close) => (&raw[at + 2..at + 2 + close], at + 3 + close),
                None => (&raw[at + 2..], raw.len()),
            };
            match code {
                Some(b'f' | b'F') if edit.font != TextFont::AsRead => {}
                Some(b'Q' | b'q') => {}
                Some(b'H') if (scale - 1.0).abs() > NEGLIGIBLE => {
                    let absolute = std::str::from_utf8(parameter)
                        .ok()
                        .and_then(|value| value.trim().parse::<f64>().ok());
                    match absolute {
                        Some(value) => {
                            out.extend_from_slice(
                                format!("\\H{};", number(value * scale)).as_bytes(),
                            );
                        }
                        // Relative (`\H0.7x;`): as the text.
                        None => out.extend_from_slice(&raw[at..end]),
                    }
                }
                // Another code or an escaped letter: its backslash and the letter after,
                // so that `\\` is not read as the start of a code.
                _ => {
                    out.extend_from_slice(&raw[at..at + 2]);
                    at += 2;
                    continue;
                }
            }
            at = end;
        }
        Some(out)
    }

    /// The TEXT `entity` as an MTEXT of the lines of `edit`, `height` high, at the point and
    /// alignment of the TEXT, in the world (an MTEXT lies in its plane): its handle, owner,
    /// entity groups and extended data kept, and its style where `edit` keeps the font.
    fn text_as_mtext(
        &self,
        entity: &[u8],
        edit: &TextEdit,
        height: &str,
    ) -> Result<Vec<u8>, EditedDxfError> {
        let pairs = pairs(entity)?;
        let record = first_record(&pairs);
        let [horizontal, vertical] =
            [72, 73].map(|code| value_of::<i64>(entity, record, code).unwrap_or(0));
        // Aligned or fit, it starts at its first point; else its second places it.
        let left = horizontal == 0 && vertical == 0 || matches!(horizontal, 3 | 5);
        let point = if left { 10 } else { 11 };
        let coordinate = |code| number_of(entity, record, code).unwrap_or(0.0);
        let mut at = [point, point + 10, point + 20].map(coordinate);
        if number_of(entity, record, 230).is_some_and(|z| z < 0.0) {
            at = [-at[0], at[1], -at[2]];
        }
        // Rows top, middle, bottom by columns left, center, right; on the baseline, as
        // Kečup draws more lines than one there, its last line stands on it.
        let row = match (horizontal, vertical) {
            (4, _) | (_, 2) => 1,
            (_, 3) => 0,
            _ => 2,
        };
        let column = match horizontal {
            1 | 4 => 1,
            2 => 2,
            _ => 0,
        };
        // The head: up to its AcDbText groups (or its first point); the tail: its extended
        // data.
        let body = (record.iter().enumerate())
            .filter(|(_, pair)| pair.code == 100)
            .nth(1)
            .map(|(at, _)| at)
            .or_else(|| record.iter().position(|pair| pair.code == 10))
            .unwrap_or(record.len());
        let tail = (record.iter())
            .position(|pair| pair.code == 1001)
            .unwrap_or(record.len());
        let mut out = Vec::with_capacity(entity.len() + edit.text.len() + 64);
        self.push_pair(&mut out, 0, b"MTEXT");
        let span = |range: Range<usize>| match (record.get(range.start), range.end.checked_sub(1)) {
            (Some(first), Some(last)) if range.start < range.end => {
                &entity[first.start()..record[last].end()]
            }
            _ => &[][..],
        };
        out.extend_from_slice(span(1..body));
        self.push_pair(&mut out, 100, b"AcDbMText");
        for (code, value) in [10, 20, 30].into_iter().zip(at) {
            self.push_pair(&mut out, code, number(value).as_bytes());
        }
        self.push_pair(&mut out, 40, height.as_bytes());
        self.push_pair(&mut out, 71, (row * 3 + column + 1).to_string().as_bytes());
        self.push_pair(&mut out, 72, b"1");
        self.push_pair(
            &mut out,
            1,
            &self.mtext_of(edit, self.slants(entity, record)),
        );
        let style = match style_of(edit) {
            Some((name, _)) => Some(self.name(name)),
            None => (record.iter().find(|pair| pair.code == 7))
                .map(|pair| entity[pair.value()].to_vec()),
        };
        if let Some(style) = style {
            self.push_pair(&mut out, 7, &style);
        }
        let rotation = number(edit.rotation_deg.rem_euclid(360.0));
        self.push_pair(&mut out, 50, rotation.as_bytes());
        out.extend_from_slice(span(tail..record.len()));
        let record_end = record.last().map_or(0, Pair::end);
        out.extend_from_slice(&entity[record_end..]);
        Ok(out)
    }

    /// The STYLE records of the fonts the texts of `edits` still there, and of its leaders
    /// and dimensions, are given that the drawing has no style of ([`style_of`]), each in its TrueType or
    /// shape file, with their handles by name.
    pub(super) fn text_styles_written(
        &self,
        edits: &UnderlayEdits,
        handles: &mut Option<u64>,
    ) -> Option<(TableRecords, BTreeMap<&'static str, u64>)> {
        let read_leaders = (edits.redimensioned_objects.iter())
            .filter(|(id, _)| !edits.removed_objects.contains(id))
            .map(|(_, now)| now);
        let added_leaders = edits.added.iter().filter_map(|added| match added {
            AddedObject::Redimensioned { dimension, .. } => Some(dimension),
            _ => None,
        });
        let (leaders, dimensions): (Vec<_>, Vec<_>) = read_leaders
            .chain(added_leaders)
            .partition(|now| matches!(now, ReadDimension::Leader(_)));
        // The text of a dimension in the font given it (Peťo #16414 bod 9).
        let dimension_texts = (dimensions.into_iter().map(ReadDimension::drawing))
            .chain(edits.added.iter().filter_map(|added| match added {
                AddedObject::Dimension { dimension, .. } => Some(dimension.drawing()),
                AddedObject::Angular { dimension, .. } => Some(dimension.drawing()),
                AddedObject::Radial { dimension, .. } => Some(dimension.drawing()),
                AddedObject::Elevation { mark, .. } => Some(mark.drawing()),
                _ => None,
            }))
            .map(|drawing| TextEdit::of(&drawing.text));
        let leaders = (leaders.into_iter())
            .filter_map(|now| match now {
                ReadDimension::Leader(leader) => Some(leader),
                _ => None,
            })
            .chain(edits.added.iter().filter_map(|added| match added {
                AddedObject::Leader { leader, .. } => Some(leader),
                _ => None,
            }))
            .map(Leader::text_edit)
            .chain(dimension_texts)
            .collect::<Vec<_>>();
        let mut styles = (edits.retexted_objects.iter())
            .filter(|(id, _)| !edits.removed_objects.contains(id))
            .map(|(_, edit)| edit)
            .chain(&leaders)
            .filter_map(style_of)
            .filter(|(name, _)| !self.text_styles.contains(*name))
            .collect::<Vec<_>>();
        styles.sort_unstable();
        styles.dedup();
        if styles.is_empty() {
            return None;
        }
        let table = self.text_style_table.as_ref();
        let mut own = BTreeMap::new();
        let records = self.table_records(
            b"STYLE",
            table,
            styles.len(),
            handles,
            |out, owner, handles| {
                for (name, file) in styles {
                    let handle = self.text_style_record(out, name, file, owner, handles);
                    own.extend(handle.map(|handle| (name, handle)));
                }
            },
        )?;
        Some((records, own))
    }

    /// Writes the STYLE record named `name` of font file `file` to `out`, owned by the table
    /// of handle `owner`: of no fixed height, its letters as wide as the font draws them.
    /// Its handle.
    fn text_style_record(
        &self,
        out: &mut Vec<u8>,
        name: &str,
        file: &str,
        owner: Option<&[u8]>,
        handles: &mut Option<u64>,
    ) -> Option<u64> {
        self.push_pair(out, 0, b"STYLE");
        let handle = take_handle(handles);
        if let Some(handle) = handle {
            self.push_pair(out, 5, format!("{handle:X}").as_bytes());
        }
        if self.subclassed {
            if let Some(owner) = owner {
                self.push_pair(out, 330, owner);
            }
            self.push_pair(out, 100, b"AcDbSymbolTableRecord");
            self.push_pair(out, 100, b"AcDbTextStyleTableRecord");
        }
        self.push_pair(out, 2, &self.name(name));
        for (code, value) in [(70, "0"), (40, "0"), (41, "1"), (50, "0"), (71, "0")] {
            self.push_pair(out, code, value.as_bytes());
        }
        self.push_pair(out, 42, b"2.5");
        self.push_pair(out, 3, file.as_bytes());
        self.push_pair(out, 4, b"");
        handle
    }

    /// With every text in `font` (Peťo k44420), each text style of the drawing set in its
    /// file ([`Self::style_restyled`]) and each MTEXT, dimension and attribute of its blocks
    /// ([`LETTERED`]) without the fonts its letters switch to, but one naming a handle
    /// `removed`, which is written apart: so its
    /// dimensions, whose styles name text styles, and the texts and attributes of its blocks
    /// are in it too. Each item replaces a byte range.
    pub(super) fn fonts_restyled(
        &self,
        font: DrawingFont,
        removed: &BTreeSet<u64>,
    ) -> Result<Vec<Replacement>, EditedDxfError> {
        let mut edits = Vec::new();
        let tables = 0..self.body_start.unwrap_or(self.pairs.len());
        for (start, end) in self.records_named(tables, &[b"STYLE"]) {
            let range = self.pairs[start].start()..self.pairs[end - 1].end();
            let restyled = self.style_restyled(&self.source[range.clone()], font)?;
            edits.extend(restyled.map(|style| (range, style)));
        }
        for block in &self.blocks {
            let Some(endblk) = block.endblk else {
                continue;
            };
            for (start, end) in self.records_named(block.start..endblk, LETTERED) {
                let names_removed = (start..end).any(|index| {
                    (330..=369).contains(&self.pairs[index].code)
                        && super::hex(self.value(index)).is_some_and(|h| removed.contains(&h))
                });
                if names_removed {
                    continue;
                }
                let range = self.pairs[start].start()..self.pairs[end - 1].end();
                let record = self.record_without_fonts(&self.source[range.clone()])?;
                edits.extend(record.map(|record| (range, record)));
            }
        }
        Ok(edits)
    }

    /// The records named one of `names` among the pairs `within`, each by its first pair and
    /// the one past its last.
    pub(super) fn records_named(
        &self,
        within: Range<usize>,
        names: &[&[u8]],
    ) -> Vec<(usize, usize)> {
        let starts = (within.clone())
            .filter(|&index| self.pairs[index].code == 0)
            .collect::<Vec<_>>();
        (starts.iter().enumerate())
            .filter(|(_, at)| {
                let kind = self.value(**at).trim_ascii();
                names.iter().any(|name| kind.eq_ignore_ascii_case(name))
            })
            .map(|(nth, &at)| (at, starts.get(nth + 1).copied().unwrap_or(within.end)))
            .collect()
    }

    /// The STYLE record `style` set in the file of `font`, its big font and the TrueType
    /// family it names (extended data of ACAD) left out; italic as it was: in the italic
    /// file of Arial or Times New Roman, else leaning where it did not. `None` for one it
    /// leaves as it is: a shape style (70 bit 1), one of Kečup's or one in that file already.
    fn style_restyled(
        &self,
        style: &[u8],
        font: DrawingFont,
    ) -> Result<Option<Vec<u8>>, EditedDxfError> {
        let pairs = pairs(style)?;
        let record = first_record(&pairs);
        let named = |code| {
            (record.iter().find(|pair| pair.code == code))
                .map(|pair| String::from_utf8_lossy(style[pair.value()].trim_ascii()))
        };
        let shape = value_of::<i64>(style, record, 70).is_some_and(|flags| flags & 1 != 0);
        let own = named(2).is_some_and(|name| name.to_ascii_uppercase().starts_with("KECUP_"));
        if shape || own {
            return Ok(None);
        }
        let family = (record.iter().position(|pair| {
            pair.code == 1001
                && style[pair.value()]
                    .trim_ascii()
                    .eq_ignore_ascii_case(b"ACAD")
        }))
        .and_then(|at| record.get(at + 1).filter(|pair| pair.code == 1000))
        .map(|pair| String::from_utf8_lossy(style[pair.value()].trim_ascii()));
        let read = format!(
            "{},{}",
            named(3).as_deref().unwrap_or(""),
            family.as_deref().unwrap_or("")
        );
        let italic = TextFace::of_font(&read).italic;
        let slanted = number_of(style, record, 50).is_some_and(|angle| angle != 0.0);
        let lean = italic && !slanted && font.font == TextFont::Technical;
        let Some(file) = font_file(font, italic) else {
            return Ok(None);
        };
        let eol = self.eol;
        let out = with_set(style, eol, 3, file.as_bytes(), &[42])?;
        let out = with_set(&out, eol, 4, b"", &[3])?;
        let out = if lean {
            with_set(&out, eol, 50, LEAN_DEG.as_bytes(), &[41, 40])?
        } else {
            out
        };
        let out = without_application_data(&out, b"ACAD")?;
        Ok((out != style).then_some(out))
    }

    /// Each entity of the ENTITIES section not left out, as `replaced` has it, its MTEXTs,
    /// dimensions and attributes ([`LETTERED`]) without the fonts their letters switch to
    /// (capability review 1536: a dimension's own text and an attribute of many lines kept
    /// theirs).
    pub(super) fn mtexts_without_fonts(
        &self,
        replaced: &mut [Option<Option<Vec<u8>>>],
    ) -> Result<(), EditedDxfError> {
        for (entity, replaced) in self.entities.iter().zip(replaced) {
            let lettered = (entity.records.iter()).any(|(_, kind)| {
                LETTERED
                    .iter()
                    .any(|name| kind.as_bytes().eq_ignore_ascii_case(name))
            });
            let written = match replaced {
                _ if !lettered => continue,
                Some(None) => continue,
                Some(Some(written)) => self.entity_without_fonts(written)?,
                None => {
                    let range = self.pairs[entity.pairs.start].start()
                        ..self.pairs[entity.pairs.end - 1].end();
                    self.entity_without_fonts(&self.source[range])?
                }
            };
            if let Some(written) = written {
                *replaced = Some(Some(written));
            }
        }
        Ok(())
    }

    /// `entity`, each of its records one after another (an insert with its attributes),
    /// without the fonts their letters switch to; `None` where they switch to none.
    fn entity_without_fonts(&self, entity: &[u8]) -> Result<Option<Vec<u8>>, EditedDxfError> {
        let pairs = pairs(entity)?;
        let starts = (pairs.iter())
            .filter(|pair| pair.code == 0)
            .map(Pair::start)
            .chain([entity.len()])
            .collect::<Vec<_>>();
        let mut out = entity[..starts[0]].to_vec();
        let mut changed = false;
        for range in starts.windows(2) {
            let record = &entity[range[0]..range[1]];
            match self.record_without_fonts(record)? {
                Some(written) => {
                    out.extend_from_slice(&written);
                    changed = true;
                }
                None => out.extend_from_slice(record),
            }
        }
        Ok(changed.then_some(out))
    }

    /// The record `record` without the fonts its letters switch to: an MTEXT's
    /// ([`Self::mtext_without_fonts`]); a dimension's own text, or an attribute of many
    /// lines', group 1, and the letters of the MTEXT such an attribute embeds (after group
    /// 101), joined into its group 1 as an MTEXT's are. `None` where they switch to none, or for
    /// a record of another kind.
    fn record_without_fonts(&self, record: &[u8]) -> Result<Option<Vec<u8>>, EditedDxfError> {
        let pairs = pairs(record)?;
        let first = first_record(&pairs);
        let kind = first
            .first()
            .map_or(&b""[..], |pair| record[pair.value()].trim_ascii());
        if kind.eq_ignore_ascii_case(b"MTEXT") {
            return self.mtext_without_fonts(record);
        }
        if !LETTERED.iter().any(|name| kind.eq_ignore_ascii_case(name)) {
            return Ok(None);
        }
        let value = |pair: &Pair| {
            let value = &record[pair.value()];
            value.strip_suffix(b"\r").unwrap_or(value)
        };
        let embedded = first.iter().position(|pair| pair.code == 101);
        let own = &first[..embedded.unwrap_or(first.len())];
        let inner = &first[embedded.map_or(first.len(), |at| at + 1)..];
        let mut out = Vec::with_capacity(record.len());
        let mut copied = 0;
        let mut changed = false;
        // A one-line attribute reads its letters as they are, codes none of them.
        let coded = embedded.is_some() || kind.eq_ignore_ascii_case(b"DIMENSION");
        for pair in own.iter().filter(|pair| coded && pair.code == 1) {
            let letters = without_font_codes(value(pair));
            if letters != value(pair) {
                out.extend_from_slice(&record[copied..pair.value().start]);
                out.extend_from_slice(&letters);
                out.extend_from_slice(self.eol);
                copied = pair.end();
                changed = true;
            }
        }
        let raw = (inner.iter().filter(|pair| pair.code == 3))
            .chain(inner.iter().filter(|pair| pair.code == 1))
            .flat_map(|pair| value(pair).iter().copied())
            .collect::<Vec<_>>();
        let letters = without_font_codes(&raw);
        let last = inner.iter().rfind(|pair| pair.code == 1);
        if let Some(last) = last.filter(|_| letters != raw) {
            for pair in inner.iter().filter(|pair| pair.code == 3 || pair.code == 1) {
                out.extend_from_slice(&record[copied..pair.start()]);
                copied = pair.end();
                if pair.start() == last.start() {
                    out.extend_from_slice(&record[pair.start()..pair.value().start]);
                    out.extend_from_slice(&letters);
                    out.extend_from_slice(self.eol);
                }
            }
            changed = true;
        }
        out.extend_from_slice(&record[copied..]);
        Ok(changed.then_some(out))
    }

    /// The MTEXT `entity` without the fonts its letters switch to ([`without_font_codes`]);
    /// `None` where they switch to none.
    pub(super) fn mtext_without_fonts(
        &self,
        entity: &[u8],
    ) -> Result<Option<Vec<u8>>, EditedDxfError> {
        let pairs = pairs(entity)?;
        let record = first_record(&pairs);
        // Long letters come in pieces of group 3 before the last, group 1.
        let raw = (record.iter().filter(|pair| pair.code == 3))
            .chain(record.iter().filter(|pair| pair.code == 1))
            .flat_map(|pair| {
                let value = &entity[pair.value()];
                value.strip_suffix(b"\r").unwrap_or(value).iter().copied()
            })
            .collect::<Vec<_>>();
        let letters = without_font_codes(&raw);
        if letters == raw {
            return Ok(None);
        }
        let out = without(entity, &[3])?;
        with_set(&out, self.eol, 1, &letters, &[72, 71, 41, 40]).map(Some)
    }
}
