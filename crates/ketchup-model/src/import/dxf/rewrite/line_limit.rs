//! A drawing written back held to what a DXF line holds: each character beyond ASCII
//! escaped where the drawing is read so, and a value line too long cut, for an MTEXT, or
//! refused.

use super::super::code_page::CodePage;
use super::super::text::unicode_escapes;
use super::{DxfEditRefusal, TextWritten};

/// `dxf`, written in `code_page` or else in UTF-8 under a header naming a code page, with
/// each character beyond ASCII written as `\U+XXXX` (each UTF-16 unit), which reads alike
/// in any code page however few texts are left to tell the encoding by (review 2026-11-06
/// UL-180, r23 UL-200). A byte order mark stays as it is; so does what is not UTF-8, or
/// a drawing the code page does not read. A line other than a text that escaping would
/// make longer than a DXF line holds keeps its bytes as read, as a layer of 150 „𝔸“
/// (review 2026-11-07 r26 P3: no save of such a drawing was written); a text is left to
/// [`within_line_limit`], which cuts an MTEXT and names any other.
pub(super) fn escaped_beyond_ascii(dxf: &[u8], code_page: Option<CodePage>) -> Vec<u8> {
    if code_page.is_some_and(|page| page.decode(dxf).is_none()) {
        return dxf.to_vec();
    }
    let (mark, rest) = match dxf.strip_prefix(super::super::BYTE_ORDER_MARK) {
        Some(rest) => (super::super::BYTE_ORDER_MARK, rest),
        None => (&[][..], dxf),
    };
    let mut out = Vec::with_capacity(dxf.len());
    out.extend_from_slice(mark);
    let mut block = false;
    let mut code = None;
    for line in rest.split_inclusive(|byte| *byte == b'\n') {
        let value_of = code.take();
        if value_of.is_none() {
            code = Some(
                std::str::from_utf8(line)
                    .ok()
                    .and_then(|code| code.trim().parse::<i32>().ok()),
            );
        }
        if line.is_ascii() {
            if value_of == Some(Some(0)) {
                block = line.trim_ascii() == b"BLOCK";
            }
            out.extend_from_slice(line);
            continue;
        }
        let decoded;
        let bytes = match code_page.map(|page| page.decode(line)) {
            Some(Some(text)) => {
                decoded = text;
                decoded.as_bytes()
            }
            Some(None) => {
                out.extend_from_slice(line);
                continue;
            }
            None => line,
        };
        let start = out.len();
        let mut characters = 0;
        for chunk in bytes.utf8_chunks() {
            characters += chunk.invalid().len();
            for character in chunk.valid().chars() {
                if character.is_ascii() {
                    out.extend_from_slice(character.encode_utf8(&mut [0; 4]).as_bytes());
                    characters += usize::from(!character.is_ascii_control());
                } else {
                    for unit in character.encode_utf16(&mut [0; 2]) {
                        out.extend_from_slice(format!("\\U+{unit:04X}").as_bytes());
                        characters += "\\U+XXXX".len();
                    }
                }
            }
            out.extend_from_slice(chunk.invalid());
        }
        let text = matches!(value_of, Some(Some(1))) || (value_of == Some(Some(3)) && !block);
        if characters > super::super::MAX_DXF_LINE_CHARS && !text {
            out.truncate(start);
            out.extend_from_slice(line);
        }
    }
    out
}

/// The characters of a piece of an MTEXT's text, as AutoCAD writes a long one.
const MTEXT_PIECE_CHARS: usize = 250;

/// `dxf` with each value line longer than a DXF line holds, as [`escaped_beyond_ascii`]
/// can make one (seven characters for each not ASCII): an MTEXT's text in pieces of group 3
/// before its last, group 1, as AutoCAD writes it and the reader joins it; any other
/// text refused, naming its entity (review 2026-11-07 UL-220: Kečup wrote a drawing it
/// could not read back), each of them at once (r26 P3: the first only). A line holds
/// characters as read: in `code_page`, else UTF-8; an MTEXT in a code page is cut only
/// where it is ASCII, so no character is cut in two. An entity of handle `new_from` or
/// later was made in Kečup, drawn or copied, and is named by its text, not by a handle no
/// file of the user's has (review 2026-11-08 CD-241).
pub(super) fn within_line_limit(
    dxf: Vec<u8>,
    code_page: Option<CodePage>,
    written: TextWritten,
    new_from: Option<u64>,
) -> Result<Vec<u8>, DxfEditRefusal> {
    let value = |line: &[u8]| {
        let line = line.strip_suffix(b"\n").unwrap_or(line);
        line.strip_suffix(b"\r").unwrap_or(line).len()
    };
    let characters = |text: &[u8]| match code_page {
        Some(page) => page
            .decode(text)
            .map_or(text.len(), |text| text.chars().count()),
        None => std::str::from_utf8(text).map_or(text.len(), |text| text.chars().count()),
    };
    let too_long = |text: &[u8]| {
        text.len() > super::super::MAX_DXF_LINE_CHARS
            && characters(text) > super::super::MAX_DXF_LINE_CHARS
    };
    // Every drawing written passes here, so its lines are walked, not held: a drawing
    // within the limit takes nothing more (review 2026-10-29 CD-63).
    if !(dxf.split_inclusive(|byte| *byte == b'\n')).any(|line| too_long(&line[..value(line)])) {
        return Ok(dxf);
    }
    let mut out = Vec::with_capacity(dxf.len() + dxf.len() / MTEXT_PIECE_CHARS * 8);
    let mut refused = Vec::new();
    let mut kind: &[u8] = b"";
    let mut handle = 0;
    let mut lines = dxf.split_inclusive(|byte| *byte == b'\n');
    while let Some(code_line) = lines.next() {
        let Some(value_line) = lines.next() else {
            out.extend_from_slice(code_line);
            break;
        };
        let code = std::str::from_utf8(code_line).ok().and_then(|code| {
            code.trim()
                .trim_start_matches('\u{FEFF}')
                .parse::<i32>()
                .ok()
        });
        let text = &value_line[..value(value_line)];
        match code {
            Some(0) => (kind, handle) = (text, 0),
            Some(5) => {
                handle = std::str::from_utf8(text)
                    .ok()
                    .and_then(|hex| u64::from_str_radix(hex.trim(), 16).ok())
                    .unwrap_or(0);
            }
            _ => {}
        }
        if !too_long(text) {
            out.extend_from_slice(code_line);
            out.extend_from_slice(value_line);
            continue;
        }
        let code = code.ok_or(DxfEditRefusal::Malformed)?;
        let cuttable = code_page.is_none() || text.is_ascii();
        if !(matches!(code, 1 | 3) && kind == b"MTEXT" && cuttable) {
            if handle != 0 && new_from.is_some_and(|first| handle >= first) {
                let characters = characters(text);
                let text = match code_page {
                    Some(page) => page.decode(text).map(|text| text.into_owned()),
                    None => std::str::from_utf8(text).map(str::to_owned).ok(),
                }
                .unwrap_or_else(|| String::from_utf8_lossy(text).into_owned());
                refused.push(DxfEditRefusal::DrawnTextTooLong {
                    starts: unicode_escapes(&text).chars().take(20).collect(),
                    characters,
                    written: Some(written),
                });
                continue;
            }
            refused.push(DxfEditRefusal::TextTooLong {
                kind: String::from_utf8_lossy(kind).into_owned(),
                handle,
                code,
                characters: characters(text),
                written,
            });
            continue;
        }
        let end = &value_line[text.len()..];
        let pieces = mtext_pieces(text);
        for (index, piece) in pieces.iter().enumerate() {
            let last = code == 1 && index + 1 == pieces.len();
            out.extend(with_code(code_line, if last { b"1" } else { b"3" }));
            out.extend_from_slice(piece);
            out.extend_from_slice(end);
        }
    }
    match refused.len() {
        0 => Ok(out),
        1 => Err(refused.remove(0)),
        _ => Err(DxfEditRefusal::Several(refused)),
    }
}

/// `text` in pieces of [`MTEXT_PIECE_CHARS`], each cut before the format code the cut
/// would split, `\U+XXXX` or `\fArial|b1|i0;` alike (review 2026-11-08 CD-243: only a
/// backslash in the last seven bytes was looked for, so a font code was cut in two), and
/// never inside a character of UTF-8. Only a code longer than a piece is cut.
fn mtext_pieces(mut text: &[u8]) -> Vec<&[u8]> {
    let mut pieces = Vec::with_capacity(text.len() / MTEXT_PIECE_CHARS + 1);
    while text.len() > MTEXT_PIECE_CHARS {
        let mut cut = MTEXT_PIECE_CHARS;
        let mut at = 0;
        while at < MTEXT_PIECE_CHARS {
            if text[at] != b'\\' {
                at += 1;
                continue;
            }
            let end = format_code_end(text, at);
            if end > MTEXT_PIECE_CHARS {
                if at > 0 {
                    cut = at;
                }
                break;
            }
            at = end;
        }
        // A character of UTF-8 has at most three bytes after its first.
        let first = cut.saturating_sub(3);
        while cut > first && text[cut] & 0xC0 == 0x80 {
            cut -= 1;
        }
        let (piece, rest) = text.split_at(cut);
        pieces.push(piece);
        text = rest;
    }
    pieces.push(text);
    pieces
}

/// Where the MTEXT format code of the backslash at `at` in `text` ends: a code of
/// arguments at its `;`, `\U+XXXX` and `\M+NXXXX` after their digits, any other (`\P`,
/// `\\`, `\{`) after its letter.
fn format_code_end(text: &[u8], at: usize) -> usize {
    let code = &text[at..];
    let length = match (code.get(1), code.get(2)) {
        (Some(b'U'), Some(b'+')) => "\\U+XXXX".len(),
        (Some(b'M'), Some(b'+')) => "\\M+NXXXX".len(),
        (Some(b'f' | b'F' | b'H' | b'C' | b'c' | b'A' | b'Q' | b'T' | b'W' | b'p' | b'S'), _) => {
            code.iter()
                .position(|byte| *byte == b';')
                .map_or(code.len(), |end| end + 1)
        }
        (Some(_), _) => 2,
        (None, _) => 1,
    };
    (at + length).min(text.len())
}

/// `line`, a group code line, with its code replaced by `code`, its spaces and line end
/// kept.
fn with_code(line: &[u8], code: &[u8]) -> Vec<u8> {
    let start = line.iter().position(u8::is_ascii_digit).unwrap_or(0);
    let digits = line[start..]
        .iter()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    [&line[..start], code, &line[start + digits..]].concat()
}
