//! How an edited drawing writes a text or a name: its code page, escapes and special codes.

use super::Drawing;

impl Drawing<'_> {
    /// How many characters `text` is as [`Self::text`] writes it, as it is read (and
    /// escaped beyond ASCII where the drawing is).
    pub(super) fn text_characters(&self, text: &str) -> usize {
        let percent = percent_coded(text);
        text.chars()
            .map(|character| match character {
                '%' if percent => 3,
                character if special_code(character).is_some() => 3,
                character if character.is_ascii() || character.is_control() || self.utf8 => 1,
                character
                    if !self.escapes
                        && self
                            .code_page
                            .is_some_and(|page| page.encode(character).is_some()) =>
                {
                    1
                }
                character => "\\U+XXXX".len() * character.len_utf16(),
            })
            .sum()
    }

    /// `text` as the drawing writes an MTEXT's text that reads back as `text`: a backslash
    /// and braces escaped, `^` as its `\U+005E`, a line break `\P`, a tab `^I`, ⌀ ° ±
    /// as [`special_code`]; beyond ASCII UTF-8 from DXF 2007 on, else `\U+XXXX` for each
    /// UTF-16 unit, so that the line limit can cut it into pieces anywhere
    /// ([`super::line_limit::within_line_limit`]).
    pub(super) fn mtext(&self, text: &str) -> Vec<u8> {
        let percent = percent_coded(text);
        let mut out = Vec::with_capacity(text.len());
        for character in text.chars() {
            if let Some(code) = special_code(character) {
                out.extend_from_slice(code);
                continue;
            }
            match character {
                '%' if percent => out.extend_from_slice(b"%%%"),
                '\\' => out.extend_from_slice(b"\\\\"),
                '{' => out.extend_from_slice(b"\\{"),
                '}' => out.extend_from_slice(b"\\}"),
                '^' => out.extend_from_slice(b"\\U+005E"),
                '\n' => out.extend_from_slice(b"\\P"),
                '\t' => out.extend_from_slice(b"^I"),
                character if character.is_control() => out.push(b' '),
                character if character.is_ascii() || self.utf8 => {
                    out.extend_from_slice(character.encode_utf8(&mut [0; 4]).as_bytes());
                }
                character => {
                    for unit in character.encode_utf16(&mut [0; 2]) {
                        out.extend_from_slice(format!("\\U+{unit:04X}").as_bytes());
                    }
                }
            }
        }
        out
    }

    /// `text` as the drawing writes a text: UTF-8 from DXF 2007 on, else what is not
    /// ASCII in the drawing's code page, or where that has no byte for it (review
    /// 2026-11-04 P3: it was always) as `\U+XXXX` for each of its UTF-16 units; a `%%`
    /// that would be read as a special character is kept as written, ⌀ ° ± are written as
    /// [`special_code`], and what would end the line is a space.
    pub(super) fn text(&self, text: &str) -> Vec<u8> {
        self.encoded(text, percent_coded(text))
    }

    /// A name (of a layer) as the drawing writes it: as [`Self::text`], but a name has no
    /// special characters, so `%%` is written as it is (review 2026-11-01 CD-102).
    pub(super) fn name(&self, name: &str) -> Vec<u8> {
        self.encoded(name, false)
    }

    fn encoded(&self, text: &str, percent: bool) -> Vec<u8> {
        let mut out = Vec::with_capacity(text.len());
        for character in text.chars() {
            if let Some(code) = special_code(character).filter(|_| percent) {
                out.extend_from_slice(code);
                continue;
            }
            match character {
                '%' if percent => out.extend_from_slice(b"%%%"),
                character if character.is_control() => out.push(b' '),
                character if character.is_ascii() || self.utf8 => {
                    out.extend_from_slice(character.encode_utf8(&mut [0; 4]).as_bytes());
                }
                character => match self.code_page.and_then(|page| page.encode(character)) {
                    Some(bytes) => out.extend(bytes),
                    // Beyond U+FFFF its two UTF-16 units, as a UTF-16 CAD writes it.
                    None => {
                        for unit in character.encode_utf16(&mut [0; 2]) {
                            out.extend_from_slice(format!("\\U+{unit:04X}").as_bytes());
                        }
                    }
                },
            }
        }
        out
    }
}

/// The special-character code a text writes `character` as: ⌀ `%%c`, ° `%%d`, ± `%%p`.
/// AutoCAD draws them so in a shape (SHX) font, as ISO 3098's `isocp.shx`, where their
/// Unicode character shows `?` (Peťo k44420).
fn special_code(character: char) -> Option<&'static [u8]> {
    match character {
        '\u{2300}' => Some(b"%%c"),
        '°' => Some(b"%%d"),
        '±' => Some(b"%%p"),
        _ => None,
    }
}

/// Whether `text` is written with its `%` as `%%%`: where it has `%%`, or a character
/// written as its [`special_code`], so that a `%` before it is not read with it.
fn percent_coded(text: &str) -> bool {
    text.contains("%%")
        || text
            .chars()
            .any(|character| special_code(character).is_some())
}
