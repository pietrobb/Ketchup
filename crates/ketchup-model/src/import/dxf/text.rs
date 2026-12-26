//! Texts of a drawing read as an underlay: TEXT, MTEXT without its formatting codes, the
//! ATTRIBs of an INSERT and a constant ATTDEF, and so the texts of a block and of the
//! block a DIMENSION draws. Whatever of a text is not drawn as its drawing asks (its font,
//! an alignment, a field left unevaluated, mirroring or slant) is counted and named in the
//! report; the text itself is still drawn.

use super::*;
use crate::underlay::text::{
    LINE_PITCH_PER_HEIGHT, TextFit, TextHorizontal, TextVertical, UnderlayText,
};

/// A text, the layer it is drawn on and the style its record names.
#[derive(Clone)]
pub(super) struct OrderedText {
    pub(super) layer: String,
    pub(super) style: EntityStyle,
    pub(super) text: UnderlayText,
    /// Of an ATTRIB of an INSERT, which of the insert's ATTRIBs it is, from 0: it is the
    /// text of its own object, placed by the insert (capability review 1496).
    pub(super) attribute: Option<u32>,
}

impl OrderedText {
    /// This text as the `attribute`-th ATTRIB of an insert on `insert_layer`, styled by
    /// its own record; one on layer 0 is drawn on the insert's layer.
    pub(super) fn of_insert(
        mut self,
        insert_layer: &str,
        style: EntityStyle,
        attribute: u32,
    ) -> Self {
        if self.layer == "0" {
            insert_layer.clone_into(&mut self.layer);
        }
        // Its font is its own text style's.
        let font = self.style.font.take();
        self.style = style;
        self.style.font = font;
        self.attribute = Some(attribute);
        self
    }
}

/// The text of a TEXT, ATTRIB, ATTDEF or MTEXT record. `None`, counted, for an attribute
/// that is not shown: an invisible one, or a definition its inserts' ATTRIBs replace.
pub(super) fn parse_text(
    kind: &str,
    record: &[DxfPair<'_>],
    units: ImportUnitDecision,
    diagnostics: &mut DiagnosticCounts,
) -> Result<Option<OrderedText>, DxfImportError> {
    if kind == "MTEXT" {
        return parse_mtext(record, units, diagnostics).map(Some);
    }
    let attribute = kind != "TEXT";
    let (record, embedded) = if attribute {
        attribute_parts(record)
    } else {
        (record, None)
    };
    let layer = parse_layer(record)?;
    // Its points are in its own coordinates: seen from below (-Z, as Mirror leaves it)
    // its X is the world's -X (review 2026-10-24 UL-22).
    let mirrored = ensure_planar_ocs(record)?;
    let flip = |[x, y]: [f64; 2]| if mirrored { [0.0 - x, y] } else { [x, y] };
    // An attribute's vertical alignment is group 74; its group 73 is a field length.
    let vertical_code = if attribute { 74 } else { 73 };
    let mut accepted = vec![
        1, 5, 7, 8, 10, 20, 30, 11, 21, 31, 40, 41, 50, 51, 71, 72, 73, 100, 210, 220, 230,
    ];
    if attribute {
        accepted.extend([2, 3, 70, 74, 280]);
    }
    report_ignored_groups(kind, record, &accepted, diagnostics)?;
    if attribute {
        let flags = parse_optional_i64(record, 70)?.unwrap_or(0);
        let tag = parse_optional_string(record, 2)?;
        let hidden = if flags & 1 != 0 {
            Some("dxf.attribute-invisible")
        } else if kind == "ATTDEF" && flags & 2 == 0 {
            Some("dxf.attribute-definition-not-drawn")
        } else {
            None
        };
        if let Some(code) = hidden {
            diagnostics.add(ImportDiagnosticSeverity::Info, code, tag, 1)?;
            return Ok(None);
        }
    }
    if let Some(embedded) = embedded {
        // Its lines are that MTEXT's, on the attribute's layer in its text style.
        let own = (record.iter())
            .filter(|pair| matches!(pair.code, 7 | 8))
            .filter(|pair| !embedded.iter().any(|other| other.code == pair.code));
        let mtext = embedded.iter().chain(own).copied().collect::<Vec<_>>();
        return parse_mtext(&mtext, units, diagnostics).map(Some);
    }
    let scale = units.millimetres_per_unit();
    let raw = parse_optional_text(record, 1)?.ok_or(DxfImportError::MalformedPairs)?;
    report_field(kind, raw, diagnostics)?;
    let height_mm = positive(scale_coordinate(parse_required_number(record, 40)?, scale)?)?;
    let mut text = UnderlayText::new(
        special_characters(&unicode_escapes(raw), diagnostics.code_page),
        flip(parse_xy(record, 10, 20, scale)?),
        height_mm,
    );
    text.width_factor = positive(parse_optional_number(record, 41)?.unwrap_or(1.0))?;
    let rotation_rad = parse_optional_number(record, 50)?
        .unwrap_or(0.0)
        .to_radians();
    text.rotation_rad = if mirrored {
        std::f64::consts::PI - rotation_rad
    } else {
        rotation_rad
    };
    let second = match (
        parse_optional_number(record, 11)?,
        parse_optional_number(record, 21)?,
    ) {
        (Some(x), Some(y)) => Some(flip([
            scale_coordinate(x, scale)?,
            scale_coordinate(y, scale)?,
        ])),
        _ => None,
    };
    justify(
        &mut text,
        kind,
        [
            parse_optional_i64(record, 72)?.unwrap_or(0),
            parse_optional_i64(record, vertical_code)?.unwrap_or(0),
        ],
        second,
        diagnostics,
    )?;
    report_style(kind, record, &[], diagnostics)?;
    // Seen from below its letters read backwards; they are drawn readable.
    if mirrored || parse_optional_i64(record, 71)?.is_some_and(|flags| flags & 6 != 0) {
        diagnostics.add(
            ImportDiagnosticSeverity::Warning,
            "dxf.text-mirroring-ignored",
            Some(kind.to_owned()),
            1,
        )?;
    }
    // Its oblique angle slants its letters: it is drawn italic (capability review 1488); one
    // of 0 keeps it upright in a slanted style (1489).
    let slanted = parse_optional_number(record, 51)?.map(|angle| angle != 0.0);
    Ok(Some(OrderedText {
        layer,
        style: EntityStyle::of_text(text_font(record, &[], slanted)?),
        text,
        attribute: None,
    }))
}

/// The groups of an ATTRIB or ATTDEF and, of one of many lines (AutoCAD 2018 on), the
/// MTEXT it writes its text in again after group 101.
pub(super) fn attribute_parts<'r, 'a>(
    record: &'r [DxfPair<'a>],
) -> (&'r [DxfPair<'a>], Option<&'r [DxfPair<'a>]>) {
    match record.iter().position(|pair| pair.code == 101) {
        Some(at) => (&record[..at], Some(&record[at + 1..])),
        None => (record, None),
    }
}

/// An ATTRIB's own groups (see [`attribute_parts`]) have one tag that is a name and one value.
pub(super) fn validate_insert_attribute(record: &[DxfPair<'_>]) -> Result<(), DxfImportError> {
    let mut tags = record.iter().filter(|pair| pair.code == 2);
    let tag = unicode_escapes(tags.next().ok_or(DxfImportError::MalformedPairs)?.value);
    if tags.next().is_some()
        || tag.is_empty()
        || tag.chars().count() > MAX_DXF_NAME_CHARS
        || tag.chars().any(char::is_control)
    {
        return Err(DxfImportError::MalformedPairs);
    }
    let mut values = record.iter().filter(|pair| pair.code == 1);
    values.next().ok_or(DxfImportError::MalformedPairs)?;
    if values.next().is_some() {
        return Err(DxfImportError::MalformedPairs);
    }
    parse_optional_layer(record)?;
    Ok(())
}

fn parse_mtext(
    record: &[DxfPair<'_>],
    units: ImportUnitDecision,
    diagnostics: &mut DiagnosticCounts,
) -> Result<OrderedText, DxfImportError> {
    let layer = parse_layer(record)?;
    ensure_planar_wcs(record)?;
    report_ignored_groups(
        "MTEXT",
        record,
        &[
            1, 3, 5, 7, 8, 10, 20, 30, 11, 21, 31, 40, 41, 42, 43, 44, 46, 50, 71, 72, 73, 100,
            210, 220, 230,
        ],
        diagnostics,
    )?;
    // Long text comes in pieces of group 3 before its last piece, group 1.
    let last = parse_optional_text(record, 1)?.ok_or(DxfImportError::MalformedPairs)?;
    let raw = record
        .iter()
        .filter(|pair| pair.code == 3)
        .map(|pair| pair.value)
        .chain([last])
        .collect::<String>();
    report_field("MTEXT", &raw, diagnostics)?;
    let mut fonts = Vec::new();
    let mut slanted = None;
    let plain = special_characters(
        &mtext_plain(&raw, &mut fonts, &mut slanted),
        diagnostics.code_page,
    );
    let scale = units.millimetres_per_unit();
    let height_mm = positive(scale_coordinate(parse_required_number(record, 40)?, scale)?)?;
    let mut text = UnderlayText::new(plain, parse_xy(record, 10, 20, scale)?, height_mm);
    // The direction of its baseline, when given, decides over its rotation.
    text.rotation_rad = match (
        parse_optional_number(record, 11)?,
        parse_optional_number(record, 21)?,
    ) {
        (Some(x), Some(y)) if x != 0.0 || y != 0.0 => y.atan2(x),
        _ => parse_optional_number(record, 50)?
            .unwrap_or(0.0)
            .to_radians(),
    };
    text.wrap_width_mm = match parse_optional_number(record, 41)? {
        Some(width) if width > 0.0 => scale_coordinate(width, scale)?,
        _ => 0.0,
    };
    text.line_pitch_mm = height_mm
        * LINE_PITCH_PER_HEIGHT
        * positive(parse_optional_number(record, 44)?.unwrap_or(1.0))?;
    // Its one line keeps the width its drawing measured in its own font (group 42), so
    // the pieces Revit cuts a word into at an accented letter, each placed after the one
    // before, meet as in the drawing: „TEPELN“, „Á“ and „ IZOL“ were drawn apart in a
    // narrower font (Peťo Brieda 2026-12-08). An actual height (group 43) under two lines
    // says a wrapping box did not break it.
    let one_line = !text.text.contains('\n')
        && (text.wrap_width_mm == 0.0
            || parse_optional_number(record, 43)?
                .is_some_and(|actual| actual * scale < text.height_mm + text.line_pitch_mm));
    match parse_optional_number(record, 42)? {
        Some(measured) if one_line && measured > 0.0 => {
            text.fit = TextFit::Width(scale_coordinate(measured, scale)?);
            text.wrap_width_mm = 0.0;
        }
        _ => {}
    }
    let attachment = parse_optional_i64(record, 71)?.unwrap_or(1);
    if (1..=9).contains(&attachment) {
        let index = usize::try_from(attachment - 1)
            .map_err(|_out_of_range: std::num::TryFromIntError| DxfImportError::MalformedPairs)?;
        text.vertical = [
            TextVertical::Top,
            TextVertical::Middle,
            TextVertical::Bottom,
        ][index / 3];
        text.horizontal = [
            TextHorizontal::Left,
            TextHorizontal::Center,
            TextHorizontal::Right,
        ][index % 3];
    } else {
        unsupported_justification(format!("MTEXT 71={attachment}"), diagnostics)?;
        text.vertical = TextVertical::Top;
    }
    let direction = parse_optional_i64(record, 72)?.unwrap_or(1);
    if !matches!(direction, 1 | 5) {
        unsupported_justification(format!("MTEXT 72={direction}"), diagnostics)?;
    }
    report_style("MTEXT", record, &fonts, diagnostics)?;
    Ok(OrderedText {
        layer,
        style: EntityStyle::of_text(text_font(record, &fonts, slanted)?),
        text,
        attribute: None,
    })
}

/// Places a TEXT or attribute by its groups 72 and 73 (74 for an attribute): left on the
/// baseline at its first point, otherwise at its second, or stretched between both.
fn justify(
    text: &mut UnderlayText,
    kind: &str,
    [horizontal, vertical]: [i64; 2],
    second: Option<[f64; 2]>,
    diagnostics: &mut DiagnosticCounts,
) -> Result<(), DxfImportError> {
    if horizontal == 0 && vertical == 0 {
        return Ok(());
    }
    let vertical_kind = match vertical {
        0 => Some(TextVertical::Baseline),
        1 => Some(TextVertical::Bottom),
        2 => Some(TextVertical::Middle),
        3 => Some(TextVertical::Top),
        _ => None,
    };
    let placed = second.and_then(|second| match (horizontal, vertical_kind) {
        (0..=2, Some(vertical)) => {
            text.anchor_mm = second;
            text.horizontal = match horizontal {
                1 => TextHorizontal::Center,
                2 => TextHorizontal::Right,
                _ => TextHorizontal::Left,
            };
            text.vertical = vertical;
            Some(())
        }
        (4, Some(TextVertical::Baseline)) => {
            text.anchor_mm = second;
            text.horizontal = TextHorizontal::Center;
            text.vertical = TextVertical::Middle;
            Some(())
        }
        (3 | 5, Some(TextVertical::Baseline)) => {
            let span = [0, 1].map(|axis| second[axis] - text.anchor_mm[axis]);
            let width = span[0].hypot(span[1]);
            (width > DXF_GEOMETRY_EPSILON_MM).then(|| {
                text.rotation_rad = span[1].atan2(span[0]);
                text.fit = if horizontal == 3 {
                    TextFit::Scaled(width)
                } else {
                    TextFit::Width(width)
                };
            })
        }
        _ => None,
    });
    if placed.is_none() {
        unsupported_justification(format!("{kind} {horizontal}/{vertical}"), diagnostics)?;
    }
    Ok(())
}

/// A text drawn left on its baseline instead of as its alignment asks.
fn unsupported_justification(
    subject: String,
    diagnostics: &mut DiagnosticCounts,
) -> Result<(), DxfImportError> {
    diagnostics.add(
        ImportDiagnosticSeverity::Warning,
        "dxf.text-justification-unsupported",
        Some(subject),
        1,
    )
}

/// The font a text's record names: its text style, STANDARD where it names none, and the
/// fonts it switches to (R1124og-DXF-902: a text set in another font in a revision was
/// taken as unchanged), and whether it slants its letters, where it says.
fn text_font(
    record: &[DxfPair<'_>],
    fonts: &[String],
    slanted: Option<bool>,
) -> Result<super::style::TextFont, DxfImportError> {
    Ok(super::style::TextFont {
        style: parse_optional_string(record, 7)?
            .map_or_else(|| "STANDARD".to_owned(), |style| style.to_ascii_uppercase()),
        switched: fonts.to_vec(),
        slanted,
    })
}

/// Every text is drawn in the program's font: its style's font, and any font the text
/// switches to, is named as substituted.
fn report_style(
    kind: &str,
    record: &[DxfPair<'_>],
    fonts: &[String],
    diagnostics: &mut DiagnosticCounts,
) -> Result<(), DxfImportError> {
    let style = parse_optional_string(record, 7)?.unwrap_or_else(|| "STANDARD".to_owned());
    for font in std::iter::once(format!("style {style}"))
        .chain(fonts.iter().map(|font| format!("{kind} font {font}")))
    {
        diagnostics.add(
            ImportDiagnosticSeverity::Info,
            "dxf.text-font-substituted",
            Some(font),
            1,
        )?;
    }
    Ok(())
}

/// A field (`%<\AcVar …>%`) is drawn as its code: no drawing data evaluates it here.
fn report_field(
    kind: &str,
    raw: &str,
    diagnostics: &mut DiagnosticCounts,
) -> Result<(), DxfImportError> {
    if raw.contains("%<\\") {
        diagnostics.add(
            ImportDiagnosticSeverity::Warning,
            "dxf.text-field-not-evaluated",
            Some(kind.to_owned()),
            1,
        )?;
    }
    Ok(())
}

fn positive(value: f64) -> Result<f64, DxfImportError> {
    if value > 0.0 {
        Ok(value)
    } else {
        Err(DxfImportError::DegenerateGeometry)
    }
}

/// The text of an MTEXT without its formatting codes: `\P` breaks a line, a stacked
/// fraction `\S1^2;` reads `1/2`, `\U+00B0` is its character, and font, height, color,
/// width, spacing and underline codes and `{}` groups are taken out. The fonts it
/// switches to are added to `fonts`; `slanted` is set where it says how its letters slant
/// (`\Q`): true for an angle other than 0.
pub(super) fn mtext_plain(
    raw: &str,
    fonts: &mut Vec<String>,
    slanted: &mut Option<bool>,
) -> String {
    let mut plain = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    let parameter = |chars: &mut std::iter::Peekable<std::str::Chars<'_>>| {
        let mut value = String::new();
        for next in chars.by_ref() {
            if next == ';' {
                break;
            }
            value.push(next);
        }
        value
    };
    while let Some(next) = chars.next() {
        match next {
            '{' | '}' => {}
            '^' if chars.peek() == Some(&'J') => {
                chars.next();
                plain.push('\n');
            }
            '^' if chars.peek() == Some(&'I') => {
                chars.next();
                plain.push(' ');
            }
            '\\' => match chars.next() {
                Some('P' | 'X') => plain.push('\n'),
                Some('~') => plain.push(' '),
                Some(literal @ ('\\' | '{' | '}')) => plain.push(literal),
                Some('S') => plain.push_str(&parameter(&mut chars).replace(['^', '#'], "/")),
                Some(kind @ ('U' | 'M')) if chars.peek() == Some(&'+') => {
                    // Up to a pair of `\U+XXXX`, a character beyond U+FFFF.
                    let escape = std::iter::once(kind)
                        .chain(chars.clone().take(12))
                        .collect::<String>();
                    let (character, used) = escaped_character(&escape)
                        .unwrap_or((char::REPLACEMENT_CHARACTER, if kind == 'U' { 6 } else { 7 }));
                    chars.by_ref().take(used - 1).for_each(drop);
                    plain.push(character);
                }
                Some('F' | 'f') => {
                    // `\fArial|b1|i0|c238|p34;`: its family, then whether bold and italic.
                    let font = parameter(&mut chars);
                    let mut flags = font.split('|');
                    let mut name = flags.next().unwrap_or_default().to_owned();
                    let flags = flags.collect::<Vec<_>>();
                    if !name.is_empty() {
                        for (flag, word) in [("b1", " Bold"), ("i1", " Italic")] {
                            if flags.contains(&flag) {
                                name.push_str(word);
                            }
                        }
                    }
                    if !name.is_empty() && !fonts.contains(&name) {
                        fonts.push(name);
                    }
                }
                Some('Q' | 'q') => {
                    let angle = parameter(&mut chars);
                    let leans = angle.trim().parse::<f64>().is_ok_and(|angle| angle != 0.0);
                    *slanted = Some(slanted.unwrap_or(false) || leans);
                }
                Some('A' | 'C' | 'c' | 'H' | 'h' | 'T' | 't' | 'W' | 'w' | 'p') => {
                    parameter(&mut chars);
                }
                Some(_) | None => {}
            },
            other => plain.push(other),
        }
    }
    plain
}

/// The character an escape `\U+XXXX` (Unicode) or `\M+nXXXX` (a double-byte code page:
/// 1 Japanese, 2 Traditional Chinese, 3 Korean, 4 Johab, 5 Simplified Chinese) at the
/// start of `escape`, the text after its backslash, stands for, and how many bytes of
/// `escape` it takes. DXF before 2007 writes so what its code page has no character for,
/// as Czech and Slovak letters in ANSI_1252 (review 2026-10-24 UL-23).
fn escaped_character(escape: &str) -> Option<(char, usize)> {
    let hex = |digits: &str| {
        (digits.len() == 4 && digits.bytes().all(|byte| byte.is_ascii_hexdigit()))
            .then(|| u32::from_str_radix(digits, 16).ok())
            .flatten()
    };
    if let Some(code) = escape.strip_prefix("U+").and_then(|rest| rest.get(..4)) {
        let unit = hex(code)?;
        // A character beyond U+FFFF is the pair of its UTF-16 units, each escaped.
        if (0xD800..0xDC00).contains(&unit)
            && let Some(low) = escape
                .get(6..)
                .and_then(|rest| rest.strip_prefix("\\U+"))
                .and_then(|rest| rest.get(..4))
                .and_then(hex)
                .filter(|low| (0xDC00..0xE000).contains(low))
        {
            let character = char::from_u32(0x10000 + ((unit - 0xD800) << 10) + (low - 0xDC00))?;
            return Some((character, 13));
        }
        return Some((char::from_u32(unit)?, 6));
    }
    let rest = escape.strip_prefix("M+")?;
    let page = match rest.as_bytes().first()? {
        b'1' => Some(encoding_rs::SHIFT_JIS),
        b'2' => Some(encoding_rs::BIG5),
        b'3' => Some(encoding_rs::EUC_KR),
        b'5' => Some(encoding_rs::GBK),
        b'4' => None,
        _ => return None,
    };
    let number = hex(rest.get(1..5)?)?;
    let bytes = u16::try_from(number).ok()?.to_be_bytes();
    let character = page
        .and_then(|page| {
            let decoded = page.decode_without_bom_handling_and_without_replacement(&bytes)?;
            let mut chars = decoded.chars();
            chars.next().filter(|_| chars.next().is_none())
        })
        .unwrap_or(char::REPLACEMENT_CHARACTER);
    Some((character, 7))
}

/// `raw` with each `\U+XXXX` and `\M+nXXXX` its character ([`escaped_character`]): in a
/// TEXT, a layer's and a style's name, and every string `parse_optional_string` keeps.
pub(super) fn unicode_escapes(raw: &str) -> std::borrow::Cow<'_, str> {
    if !raw.contains("\\U+") && !raw.contains("\\M+") {
        return raw.into();
    }
    let mut text = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(at) = rest.find('\\') {
        text.push_str(&rest[..at]);
        match escaped_character(&rest[at + 1..]) {
            Some((character, used)) => {
                text.push(character);
                rest = &rest[at + 1 + used..];
            }
            None => {
                text.push('\\');
                rest = &rest[at + 1..];
            }
        }
    }
    text.push_str(rest);
    text.into()
}

/// `raw`, the text a dimension is given, as its drawing shows it: without the codes of an
/// MTEXT ([`mtext_plain`]) and of special characters.
pub(crate) fn shown_text(raw: &str) -> String {
    let plain = mtext_plain(raw, &mut Vec::new(), &mut None);
    special_characters(&plain, CodePage::WINDOWS_1252)
}

/// The special characters of a text: `%%c` ⌀, `%%d` °, `%%p` ±, `%%%` %, `%%nnn` the
/// character nnn of the drawing's `code_page` (a number it has no single character for,
/// the Unicode character of that number); the underline and overline switches `%%u` and
/// `%%o` are taken out.
pub(super) fn special_characters(raw: &str, code_page: CodePage) -> String {
    if !raw.contains("%%") {
        return raw.to_owned();
    }
    let mut text = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(at) = rest.find("%%") {
        text.push_str(&rest[..at]);
        let code = &rest[at + 2..];
        let digits = code.bytes().take(3).take_while(u8::is_ascii_digit).count();
        let (replacement, used) = match code.chars().next() {
            Some('c' | 'C') => (Some('\u{2300}'), 1),
            Some('d' | 'D') => (Some('°'), 1),
            Some('p' | 'P') => (Some('±'), 1),
            Some('%') => (Some('%'), 1),
            Some('u' | 'U' | 'o' | 'O') => (None, 1),
            _ if digits == 3 => (
                code[..3]
                    .parse::<u32>()
                    .ok()
                    .and_then(|number| numbered_character(number, code_page)),
                3,
            ),
            _ => (Some('%'), 0),
        };
        text.extend(replacement);
        if used == 0 {
            text.push('%');
        }
        rest = &code[used..];
    }
    text.push_str(rest);
    text
}

/// The character `number` of `code_page`, or, for a number it has no single character
/// for, the Unicode character of that number.
fn numbered_character(number: u32, code_page: CodePage) -> Option<char> {
    u8::try_from(number)
        .ok()
        .and_then(|byte| {
            let bytes = [byte];
            let decoded = code_page.decode(&bytes)?;
            let mut chars = decoded.chars();
            chars.next().filter(|_| chars.next().is_none())
        })
        .or_else(|| char::from_u32(number))
}

/// The texts of a block placed by an INSERT or a DIMENSION: moved, turned and scaled as
/// its lines are; a text on layer 0 takes the layer of what places it.
pub(super) fn place_texts(
    texts: &[OrderedText],
    layer: &str,
    base_mm: [f64; 2],
    insertion_mm: [f64; 2],
    scale: [f64; 2],
    rotation_sin: f64,
    rotation_cos: f64,
) -> Result<Vec<OrderedText>, DxfImportError> {
    texts
        .iter()
        .map(|ordered| {
            let text = &ordered.text;
            let along = [
                text.rotation_rad.cos() * scale[0],
                text.rotation_rad.sin() * scale[1],
            ];
            let direction = [
                along[0] * rotation_cos - along[1] * rotation_sin,
                along[0] * rotation_sin + along[1] * rotation_cos,
            ];
            let stretch = direction[0].hypot(direction[1]);
            let height = scale[1].abs();
            let fit = match text.fit {
                TextFit::None => TextFit::None,
                TextFit::Width(width) => TextFit::Width(width * stretch),
                TextFit::Scaled(width) => TextFit::Scaled(width * stretch),
            };
            Ok(OrderedText {
                layer: if ordered.layer == "0" {
                    layer.to_owned()
                } else {
                    ordered.layer.clone()
                },
                style: ordered.style.placed_on(layer),
                text: UnderlayText {
                    anchor_mm: place_point(
                        text.anchor_mm,
                        base_mm,
                        insertion_mm,
                        scale,
                        rotation_sin,
                        rotation_cos,
                    )?,
                    height_mm: text.height_mm * height,
                    rotation_rad: direction[1].atan2(direction[0]),
                    width_factor: text.width_factor * stretch / height,
                    fit,
                    wrap_width_mm: text.wrap_width_mm * stretch,
                    line_pitch_mm: text.line_pitch_mm * height,
                    ..text.clone()
                },
                // An attribute placed with a block is its insert's, which the block placed.
                attribute: None,
            })
        })
        .collect()
}
