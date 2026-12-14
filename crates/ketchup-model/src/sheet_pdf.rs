//! A vector drawing sheet and its PDF: filled and stroked paths and text in
//! page millimetres (origin top left, y down), written with an embedded
//! TrueType font so every letter, Slovak diacritics included, prints as drawn.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::sync::{Arc, OnceLock};

mod pdfa;

const POINTS_PER_MM: f64 = 72.0 / 25.4;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Anchor {
    Start,
    Middle,
    End,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stroke {
    pub width_mm: f64,
    pub color: [u8; 3],
    /// Dash and gap lengths in mm; empty for a solid line.
    pub dash_mm: Vec<f64>,
}

impl Stroke {
    #[must_use]
    pub fn solid(width_mm: f64) -> Self {
        Self {
            width_mm,
            color: [0, 0, 0],
            dash_mm: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    /// Polygons filled even-odd (a loop inside another is a hole), optionally outlined.
    Fill {
        loops: Vec<Vec<[f64; 2]>>,
        color: [u8; 3],
        outline: Option<Stroke>,
    },
    Line {
        points: Vec<[f64; 2]>,
        closed: bool,
        stroke: Stroke,
    },
    /// Text whose capital letters are `height_mm` tall, turned `angle_deg`
    /// counter-clockwise about its anchor point.
    Text {
        at: [f64; 2],
        text: String,
        height_mm: f64,
        anchor: Anchor,
        angle_deg: f64,
        bold: bool,
    },
    /// A raster image, an orthophoto beneath a site plan: its upper-left, upper-right
    /// and lower-left corners at `corners`, painted only inside the rectangle `clip`
    /// (least and greatest corner) when there is one.
    Image {
        image: Arc<SheetImage>,
        corners: [[f64; 2]; 3],
        clip: Option<[[f64; 2]; 2]>,
    },
}

/// The pixels of an image on a sheet: 8-bit RGB, rows from the top.
#[derive(Clone, PartialEq)]
pub struct SheetImage {
    pub width_px: u32,
    pub height_px: u32,
    pub rgb: Vec<u8>,
    /// The same pixels as a JPEG file, which a PDF embeds in their place: an
    /// orthophoto deflated was 13 MB of a 14 MB drawing set (Vratimov VRAT-10).
    pub jpeg: Option<Vec<u8>>,
}

impl std::fmt::Debug for SheetImage {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "SheetImage({} × {} px)",
            self.width_px, self.height_px
        )
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Page {
    pub size_mm: [f64; 2],
    pub marks: Vec<Mark>,
}

impl Page {
    pub fn line(&mut self, points: Vec<[f64; 2]>, stroke: Stroke) {
        self.marks.push(Mark::Line {
            points,
            closed: false,
            stroke,
        });
    }

    pub fn rect(&mut self, min: [f64; 2], max: [f64; 2], stroke: Stroke) {
        self.marks.push(Mark::Line {
            points: vec![min, [max[0], min[1]], max, [min[0], max[1]]],
            closed: true,
            stroke,
        });
    }

    pub fn text(&mut self, at: [f64; 2], text: &str, height_mm: f64, anchor: Anchor) {
        self.marks.push(Mark::Text {
            at,
            text: text.to_owned(),
            height_mm,
            anchor,
            angle_deg: 0.0,
            bold: false,
        });
    }

    /// Every text on the page, in drawing order.
    pub fn texts(&self) -> impl Iterator<Item = &str> {
        self.marks.iter().filter_map(|mark| match mark {
            Mark::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
    }

    /// The characters of the page's texts the sheet typeface lacks, each once,
    /// in code point order: the PDF prints every one of them as "?".
    #[must_use]
    pub fn printed_as_question_mark(&self) -> Vec<char> {
        let font = SheetFont::standard();
        self.texts()
            .flat_map(str::chars)
            .filter(|character| font.drawn(*character).is_none())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }
}

/// The sheet typeface: Ubuntu Light, bundled with the application.
pub struct SheetFont {
    face: ttf_parser::Face<'static>,
    data: &'static [u8],
    units: f64,
}

impl SheetFont {
    /// The bundled typeface, parsed once.
    #[must_use]
    pub fn standard() -> &'static Self {
        static FONT: OnceLock<SheetFont> = OnceLock::new();
        FONT.get_or_init(|| {
            let data = epaint_default_fonts::UBUNTU_LIGHT;
            let face = ttf_parser::Face::parse(data, 0).expect("the bundled typeface parses");
            Self {
                units: f64::from(face.units_per_em()),
                face,
                data,
            }
        })
    }

    /// The glyph that draws `character`, None when the typeface has none. The
    /// diameter sign, which Ubuntu lacks, is drawn with the letter Ø.
    fn drawn(&self, character: char) -> Option<u16> {
        self.face
            .glyph_index(character)
            .or_else(|| {
                (character == '⌀')
                    .then(|| self.face.glyph_index('Ø'))
                    .flatten()
            })
            .map(|glyph| glyph.0)
    }

    fn glyph(&self, character: char) -> u16 {
        self.drawn(character)
            .or_else(|| self.drawn('?'))
            .unwrap_or(0)
    }

    /// The glyph that draws `character` and the character a reader copies
    /// from it: for a character the font lacks, the "?" it shows, so that
    /// glyph never copies as anything but "?".
    fn shown(&self, character: char) -> (u16, char) {
        match self.drawn(character) {
            Some(glyph) => (glyph, character),
            None => (self.glyph('?'), '?'),
        }
    }

    /// Advance of `text` in em.
    #[must_use]
    pub fn advance_em(&self, text: &str) -> f64 {
        text.chars()
            .map(|character| self.advance(self.glyph(character)))
            .sum()
    }

    /// Advance of a glyph in em.
    fn advance(&self, glyph: u16) -> f64 {
        self.face
            .glyph_hor_advance(ttf_parser::GlyphId(glyph))
            .map_or(0.0, |advance| f64::from(advance) / self.units)
    }

    /// Height of a capital letter in em.
    fn cap_height(&self) -> f64 {
        self.face
            .capital_height()
            .filter(|height| *height > 0)
            .map_or(0.7, |height| f64::from(height) / self.units)
    }

    /// The font size whose capitals are `height_mm` tall.
    #[must_use]
    pub fn size_for(&self, height_mm: f64) -> f64 {
        height_mm / self.cap_height()
    }

    /// Width of `text` with capitals `height_mm` tall.
    #[must_use]
    pub fn width_mm(&self, text: &str, height_mm: f64) -> f64 {
        self.advance_em(text) * self.size_for(height_mm)
    }

    fn postscript_name(&self) -> String {
        self.face
            .names()
            .into_iter()
            .filter(|name| name.name_id == ttf_parser::name_id::POST_SCRIPT_NAME)
            .find_map(|name| name.to_string())
            .filter(|name| name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
            .unwrap_or_else(|| "SheetSans".to_owned())
    }

    /// A font-unit value in thousandths of an em, as a whole number.
    fn per_mille(&self, value: i16) -> String {
        number((f64::from(value) * 1000.0 / self.units).round())
    }
}

/// Document information shown by PDF viewers.
#[derive(Clone, Debug, Default)]
pub struct PdfInfo {
    pub title: String,
    pub author: String,
    pub subject: String,
}

fn number(value: f64) -> String {
    let mut text = format!("{value:.3}");
    while text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    if text == "-0" { "0".to_owned() } else { text }
}

fn rgb(color: [u8; 3]) -> String {
    color
        .map(|channel| number(f64::from(channel) / 255.0))
        .join(" ")
}

/// Graphics state already set in the content stream, so runs of marks of one
/// style write it once.
#[derive(Default)]
struct State {
    fill: Option<[u8; 3]>,
    stroke: Option<[u8; 3]>,
    width: Option<f64>,
    dash: Option<Vec<f64>>,
}

impl State {
    fn fill(&mut self, out: &mut String, color: [u8; 3]) {
        if self.fill != Some(color) {
            writeln!(out, "{} rg", rgb(color)).expect("a String takes every write");
            self.fill = Some(color);
        }
    }

    fn stroke(&mut self, out: &mut String, stroke: &Stroke) {
        if self.stroke != Some(stroke.color) {
            writeln!(out, "{} RG", rgb(stroke.color)).expect("a String takes every write");
            self.stroke = Some(stroke.color);
        }
        if self.width != Some(stroke.width_mm) {
            writeln!(out, "{} w", number(stroke.width_mm)).expect("a String takes every write");
            self.width = Some(stroke.width_mm);
        }
        if self.dash.as_ref() != Some(&stroke.dash_mm) {
            let dashes = stroke
                .dash_mm
                .iter()
                .map(|value| number(*value))
                .collect::<Vec<_>>()
                .join(" ");
            writeln!(out, "[{dashes}] 0 d").expect("a String takes every write");
            self.dash = Some(stroke.dash_mm.clone());
        }
    }
}

struct ContentWriter<'a> {
    font: &'a SheetFont,
    height: f64,
    out: String,
    state: State,
    /// Glyphs used, with the character each stands for.
    glyphs: BTreeMap<u16, char>,
    /// The images the page paints, `/Im0` first.
    images: Vec<Arc<SheetImage>>,
}

impl ContentWriter<'_> {
    /// Paints `image` with its upper-left, upper-right and lower-left corners at
    /// `corners`, inside `clip`: the unit square of a PDF image maps to that
    /// parallelogram, its (0, 0) the lower-left corner.
    fn image(
        &mut self,
        image: &Arc<SheetImage>,
        corners: &[[f64; 2]; 3],
        clip: Option<&[[f64; 2]; 2]>,
    ) {
        let index = match self
            .images
            .iter()
            .position(|known| Arc::ptr_eq(known, image))
        {
            Some(index) => index,
            None => {
                self.images.push(Arc::clone(image));
                self.images.len() - 1
            }
        };
        let [upper_left, upper_right, lower_left] = corners.map(|[x, y]| [x, self.height - y]);
        self.out.push_str("q\n");
        if let Some([least, greatest]) = clip {
            self.out.push_str(&format!(
                "{} {} {} {} re W n\n",
                number(least[0]),
                number(self.height - greatest[1]),
                number(greatest[0] - least[0]),
                number(greatest[1] - least[1]),
            ));
        }
        self.out.push_str(&format!(
            "{} {} {} {} {} {} cm /Im{index} Do\nQ\n",
            number(upper_right[0] - upper_left[0]),
            number(upper_right[1] - upper_left[1]),
            number(upper_left[0] - lower_left[0]),
            number(upper_left[1] - lower_left[1]),
            number(lower_left[0]),
            number(lower_left[1]),
        ));
    }

    fn point(&self, [x, y]: [f64; 2]) -> String {
        format!("{} {}", number(x), number(self.height - y))
    }

    fn path(&mut self, points: &[[f64; 2]], closed: bool) {
        for (index, point) in points.iter().enumerate() {
            let point = self.point(*point);
            writeln!(self.out, "{point} {}", if index == 0 { "m" } else { "l" })
                .expect("a String takes every write");
        }
        if closed {
            self.out.push_str("h\n");
        }
    }

    fn mark(&mut self, mark: &Mark) {
        match mark {
            Mark::Fill {
                loops,
                color,
                outline,
            } => {
                self.state.fill(&mut self.out, *color);
                if let Some(stroke) = outline {
                    self.state.stroke(&mut self.out, stroke);
                }
                for points in loops.iter().filter(|points| points.len() >= 3) {
                    self.path(points, true);
                }
                self.out
                    .push_str(if outline.is_some() { "B*\n" } else { "f*\n" });
            }
            Mark::Line {
                points,
                closed,
                stroke,
            } => {
                if points.len() < 2 {
                    return;
                }
                self.state.stroke(&mut self.out, stroke);
                self.path(points, *closed);
                self.out.push_str("S\n");
            }
            Mark::Text {
                at,
                text,
                height_mm,
                anchor,
                angle_deg,
                bold,
            } => self.text(*at, text, *height_mm, *anchor, *angle_deg, *bold),
            Mark::Image {
                image,
                corners,
                clip,
            } => self.image(image, corners, clip.as_ref()),
        }
    }

    fn text(
        &mut self,
        at: [f64; 2],
        text: &str,
        height_mm: f64,
        anchor: Anchor,
        angle_deg: f64,
        bold: bool,
    ) {
        if text.is_empty() {
            return;
        }
        let (sin, cos) = angle_deg.to_radians().sin_cos();
        let shift = match anchor {
            Anchor::Start => 0.0,
            Anchor::Middle => self.font.width_mm(text, height_mm) / 2.0,
            Anchor::End => self.font.width_mm(text, height_mm),
        };
        let x = at[0] - shift * cos;
        let y = self.height - at[1] - shift * sin;
        let mut hex = String::with_capacity(text.len() * 4);
        for character in text.chars() {
            let (glyph, shown) = self.font.shown(character);
            self.glyphs.entry(glyph).or_insert(shown);
            write!(hex, "{glyph:04X}").expect("a String takes every write");
        }
        self.state.fill(&mut self.out, [0, 0, 0]);
        let size = self.font.size_for(height_mm);
        let mode = if bold {
            self.state
                .stroke(&mut self.out, &Stroke::solid(size * 0.03));
            "2 Tr"
        } else {
            "0 Tr"
        };
        writeln!(
            self.out,
            "BT /F1 {} Tf {mode} {} {} {} {} {} {} Tm <{hex}> Tj ET",
            number(size),
            number(cos),
            number(sin),
            number(-sin),
            number(cos),
            number(x),
            number(y),
        )
        .expect("a String takes every write");
    }
}

fn pdf_text(value: &str) -> String {
    let mut hex = String::from("<FEFF");
    for unit in value.encode_utf16() {
        write!(hex, "{unit:04X}").expect("a String takes every write");
    }
    hex.push('>');
    hex
}

fn stream(dictionary: &str, data: &[u8]) -> Vec<u8> {
    let compressed = miniz_oxide::deflate::compress_to_vec_zlib(data, 6);
    let mut object = format!(
        "<< {dictionary} /Filter /FlateDecode /Length {} >>\nstream\n",
        compressed.len()
    )
    .into_bytes();
    object.extend_from_slice(&compressed);
    object.extend_from_slice(b"\nendstream");
    object
}

fn jpeg_stream(dictionary: &str, jpeg: &[u8]) -> Vec<u8> {
    let mut object = format!(
        "<< {dictionary} /Filter /DCTDecode /Length {} >>\nstream\n",
        jpeg.len()
    )
    .into_bytes();
    object.extend_from_slice(jpeg);
    object.extend_from_slice(b"\nendstream");
    object
}

fn to_unicode(glyphs: &BTreeMap<u16, char>) -> String {
    let mut cmap = String::from(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
    );
    let entries = glyphs.iter().collect::<Vec<_>>();
    for chunk in entries.chunks(100) {
        writeln!(cmap, "{} beginbfchar", chunk.len()).expect("a String takes every write");
        for (glyph, character) in chunk {
            let mut units = [0_u16; 2];
            let target = character
                .encode_utf16(&mut units)
                .iter()
                .map(|unit| format!("{unit:04X}"))
                .collect::<String>();
            writeln!(cmap, "<{glyph:04X}> <{target}>").expect("a String takes every write");
        }
        cmap.push_str("endbfchar\n");
    }
    cmap.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
    cmap
}

/// The five objects that embed the sheet typeface for `glyphs`, numbered from
/// `first`: the Type0 font a page names, its CID font, descriptor, font file
/// and ToUnicode map.
fn font_objects(font: &SheetFont, glyphs: &BTreeMap<u16, char>, first: usize) -> [Vec<u8>; 5] {
    let name = font.postscript_name();
    let widths = glyphs
        .keys()
        .map(|glyph| {
            format!(
                "{glyph} [{}]",
                number((font.advance(*glyph) * 1000.0).round())
            )
        })
        .collect::<Vec<_>>()
        .join(" ");
    let bbox = font.face.global_bounding_box();
    let [cid, descriptor, file, to_unicode_map] = [1, 2, 3, 4].map(|offset| first + offset);
    [
        format!(
            "<< /Type /Font /Subtype /Type0 /BaseFont /{name} /Encoding /Identity-H /DescendantFonts [{cid} 0 R] /ToUnicode {to_unicode_map} 0 R >>"
        )
        .into_bytes(),
        format!(
            "<< /Type /Font /Subtype /CIDFontType2 /BaseFont /{name} /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /FontDescriptor {descriptor} 0 R /DW 500 /W [{widths}] /CIDToGIDMap /Identity >>"
        )
        .into_bytes(),
        format!(
            "<< /Type /FontDescriptor /FontName /{name} /Flags 32 /FontBBox [{} {} {} {}] /ItalicAngle 0 /Ascent {} /Descent {} /CapHeight {} /StemV 80 /FontFile2 {file} 0 R >>",
            font.per_mille(bbox.x_min),
            font.per_mille(bbox.y_min),
            font.per_mille(bbox.x_max),
            font.per_mille(bbox.y_max),
            font.per_mille(font.face.ascender()),
            font.per_mille(font.face.descender()),
            font.per_mille(font.face.capital_height().unwrap_or(700)),
        )
        .into_bytes(),
        stream(&format!("/Length1 {}", font.data.len()), font.data),
        stream("", to_unicode(glyphs).as_bytes()),
    ]
}

/// Text in the sheet typeface for a PDF writer that lays out its own pages:
/// each string becomes the hex string of its glyphs, and the glyphs used are
/// embedded once by [`EmbeddedText::font_objects`].
#[derive(Debug, Default)]
pub struct EmbeddedText {
    glyphs: BTreeMap<u16, char>,
}

impl EmbeddedText {
    /// `text` as a hex string of glyph ids for a font with Identity-H
    /// encoding. Refuses with the first character the typeface lacks.
    pub fn hex(&mut self, text: &str) -> Result<String, char> {
        let font = SheetFont::standard();
        let mut hex = String::with_capacity(text.len() * 4);
        for character in text.chars() {
            let glyph = font.drawn(character).ok_or(character)?;
            self.glyphs.entry(glyph).or_insert(character);
            write!(hex, "{glyph:04X}").expect("a String takes every write");
        }
        Ok(hex)
    }

    /// The objects embedding the glyphs used, numbered from `first`: the font
    /// a page names is object `first`, then the four it refers to.
    #[must_use]
    pub fn font_objects(&self, first: usize) -> [Vec<u8>; 5] {
        font_objects(SheetFont::standard(), &self.glyphs, first)
    }
}

/// The pages as one PDF, a page each in their order, with the sheet typeface
/// embedded once.
#[must_use]
pub fn pages_pdf(pages: &[&Page], info: &PdfInfo) -> Vec<u8> {
    let font = SheetFont::standard();
    let mut glyphs = BTreeMap::new();
    let mut streams = Vec::with_capacity(pages.len());
    // Each image once, after the pages, though several pages paint it.
    let mut images: Vec<Arc<SheetImage>> = Vec::new();
    let mut page_images = Vec::with_capacity(pages.len());
    for page in pages {
        let mut content = ContentWriter {
            font,
            height: page.size_mm[1],
            out: format!("{0} 0 0 {0} 0 0 cm\n1 J 1 j\n", number(POINTS_PER_MM)),
            state: State::default(),
            glyphs: std::mem::take(&mut glyphs),
            images: Vec::new(),
        };
        for mark in &page.marks {
            content.mark(mark);
        }
        glyphs = content.glyphs;
        streams.push(content.out);
        page_images.push(
            content
                .images
                .iter()
                .map(|image| {
                    images
                        .iter()
                        .position(|known| Arc::ptr_eq(known, image))
                        .unwrap_or_else(|| {
                            images.push(Arc::clone(image));
                            images.len() - 1
                        })
                })
                .collect::<Vec<_>>(),
        );
    }
    // Objects 1–8 are the catalog, the page tree, the font, its information
    // and the document information; then a page and its content per page,
    // then the images, then the XMP metadata and the sRGB profile PDF/A-2b
    // asks for.
    let first_page = 9;
    let first_image = first_page + 2 * pages.len();
    let metadata = first_image + images.len();
    let profile = metadata + 1;
    let kids = (0..pages.len())
        .map(|index| format!("{} 0 R", first_page + 2 * index))
        .collect::<Vec<_>>()
        .join(" ");
    let mut objects: Vec<Vec<u8>> = vec![
        format!(
            "<< /Type /Catalog /Pages 2 0 R /Metadata {metadata} 0 R /OutputIntents [<< /Type /OutputIntent /S /GTS_PDFA1 /OutputConditionIdentifier (sRGB IEC61966-2.1) /DestOutputProfile {profile} 0 R >>] >>"
        )
        .into_bytes(),
        format!("<< /Type /Pages /Kids [{kids}] /Count {} >>", pages.len()).into_bytes(),
    ];
    objects.extend(font_objects(font, &glyphs, 3));
    let [title, author, subject] =
        [&info.title, &info.author, &info.subject].map(|text| pdfa::metadata_text(text));
    let mut information = String::from("<<");
    for (key, value) in [
        ("Title", &title),
        ("Author", &author),
        ("Subject", &subject),
    ] {
        if !value.is_empty() {
            information.push_str(&format!(" /{key} {}", pdf_text(value)));
        }
    }
    information.push_str(" /Creator (Ketchup) /Producer (Ketchup) >>");
    objects.push(information.into_bytes());
    for (index, ((page, content), painted)) in
        pages.iter().zip(&streams).zip(&page_images).enumerate()
    {
        let [width, height] = page.size_mm;
        let x_objects = if painted.is_empty() {
            String::new()
        } else {
            let names = painted
                .iter()
                .enumerate()
                .map(|(name, image)| format!("/Im{name} {} 0 R", first_image + image))
                .collect::<Vec<_>>()
                .join(" ");
            format!(" /XObject << {names} >>")
        };
        objects.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Resources << /Font << /F1 3 0 R >>{x_objects} >> /Contents {} 0 R >>",
                number(width * POINTS_PER_MM),
                number(height * POINTS_PER_MM),
                first_page + 2 * index + 1
            )
            .into_bytes(),
        );
        objects.push(stream("", content.as_bytes()));
    }
    for image in &images {
        let dictionary = format!(
            "/Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8",
            image.width_px, image.height_px
        );
        objects.push(match &image.jpeg {
            Some(jpeg) => jpeg_stream(&dictionary, jpeg),
            None => stream(&dictionary, &image.rgb),
        });
    }
    // PDF/A keeps the metadata stream unfiltered, readable without a PDF
    // reader.
    let packet = pdfa::xmp(&title, &author, &subject);
    let mut metadata_object = format!(
        "<< /Type /Metadata /Subtype /XML /Length {} >>\nstream\n",
        packet.len()
    )
    .into_bytes();
    metadata_object.extend_from_slice(packet.as_bytes());
    metadata_object.extend_from_slice(b"\nendstream");
    objects.push(metadata_object);
    objects.push(stream("/N 3", &pdfa::srgb_profile()));
    let mut pdf = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = Vec::with_capacity(objects.len());
    for (index, object) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.extend_from_slice(format!("{} 0 obj\n", index + 1).as_bytes());
        pdf.extend_from_slice(object);
        pdf.extend_from_slice(b"\nendobj\n");
    }
    let xref = pdf.len();
    let mut table = format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for offset in offsets {
        writeln!(table, "{offset:010} 00000 n ").expect("a String takes every write");
    }
    let id = pdfa::file_id(&pdf);
    write!(
        table,
        "trailer\n<< /Size {} /Root 1 0 R /Info 8 0 R /ID [<{id}> <{id}>] >>\nstartxref\n{xref}\n%%EOF\n",
        objects.len() + 1
    )
    .expect("a String takes every write");
    pdf.extend_from_slice(table.as_bytes());
    pdf
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_font_measures_wider_text_wider() {
        let font = SheetFont::standard();
        assert!(font.width_mm("Pôdorys", 2.5) > font.width_mm("Rez", 2.5));
        assert!((font.width_mm("MMMM", 5.0) - 2.0 * font.width_mm("MMMM", 2.5)).abs() < 1e-9);
        for character in "áäčďéíĺľňóôŕšťúýžÁÄČĎÉÍĹĽŇÓÔŔŠŤÚÝŽ–×±°".chars()
        {
            assert_ne!(
                font.face.glyph_index(character),
                None,
                "{character} is in the font"
            );
        }
    }

    /// An image maps the unit square of PDF to its parallelogram, the top row of its
    /// pixels at its upper corners, clipped to its rectangle; two pages painting one
    /// image embed it once.
    #[test]
    fn an_image_lies_on_its_corners_inside_its_clip_and_embeds_once() {
        let image = Arc::new(SheetImage {
            width_px: 2,
            height_px: 1,
            rgb: vec![255, 0, 0, 0, 0, 255],
            jpeg: None,
        });
        let mut page = Page {
            size_mm: [210.0, 100.0],
            marks: Vec::new(),
        };
        page.marks.push(Mark::Image {
            image: Arc::clone(&image),
            corners: [[10.0, 20.0], [50.0, 20.0], [10.0, 40.0]],
            clip: Some([[15.0, 25.0], [45.0, 35.0]]),
        });
        let mut content = ContentWriter {
            font: SheetFont::standard(),
            height: page.size_mm[1],
            out: String::new(),
            state: State::default(),
            glyphs: BTreeMap::new(),
            images: Vec::new(),
        };
        content.mark(&page.marks[0]);
        // y up from the bottom: the upper left (10, 80), the lower left (10, 60).
        assert_eq!(
            content.out,
            "q\n15 65 30 10 re W n\n40 0 0 20 10 60 cm /Im0 Do\nQ\n"
        );
        let pdf = pages_pdf(&[&page, &page], &PdfInfo::default());
        let text = String::from_utf8_lossy(&pdf);
        assert_eq!(text.matches("/Subtype /Image").count(), 1, "{text}");
        assert_eq!(
            text.matches("/XObject << /Im0 13 0 R >>").count(),
            2,
            "{text}"
        );
    }

    /// Vratimov VRAT-10: an image with its JPEG embeds that file as it is, not
    /// its pixels deflated.
    #[test]
    fn an_image_with_its_jpeg_embeds_the_jpeg() {
        let jpeg = b"\xFF\xD8 not really a JPEG \xFF\xD9".to_vec();
        let mut page = Page {
            size_mm: [210.0, 100.0],
            marks: Vec::new(),
        };
        page.marks.push(Mark::Image {
            image: Arc::new(SheetImage {
                width_px: 2,
                height_px: 1,
                rgb: vec![7; 6],
                jpeg: Some(jpeg.clone()),
            }),
            corners: [[10.0, 20.0], [50.0, 20.0], [10.0, 40.0]],
            clip: None,
        });
        let pdf = pages_pdf(&[&page], &PdfInfo::default());
        let text = String::from_utf8_lossy(&pdf);
        assert!(
            text.contains(&format!(
                "/Filter /DCTDecode /Length {} >>\nstream\n",
                jpeg.len()
            )),
            "{text}"
        );
        assert!(pdf.windows(jpeg.len()).any(|window| window == jpeg));
    }

    /// P3-V: a character the font lacks is drawn with its "?" glyph, and the
    /// copy map gave each glyph the first character that reached it, so after
    /// an emoji every real "?" of the sheet pasted as that emoji.
    #[test]
    fn a_character_the_font_lacks_copies_as_the_question_mark_it_shows() {
        let font = SheetFont::standard();
        assert_eq!(font.face.glyph_index('😀'), None);
        let question = font.glyph('?');
        for text in ["😀 Prečo?", "Prečo? 😀"] {
            let mut page = Page {
                size_mm: [210.0, 297.0],
                marks: Vec::new(),
            };
            page.text([20.0, 20.0], text, 3.5, Anchor::Start);
            let mut content = ContentWriter {
                font,
                height: page.size_mm[1],
                out: String::new(),
                state: State::default(),
                glyphs: BTreeMap::new(),
                images: Vec::new(),
            };
            for mark in &page.marks {
                content.mark(mark);
            }
            let cmap = to_unicode(&content.glyphs);
            let entry = cmap
                .lines()
                .find(|line| line.starts_with(&format!("<{question:04X}> ")))
                .unwrap();
            assert_eq!(entry, format!("<{question:04X}> <003F>"), "{text}");
        }
    }

    /// Permit WP-1.10: the sheets are a PDF/A-2b file. Its catalog carries the
    /// XMP metadata, unfiltered, naming part 2 level B and repeating the
    /// document information, and an output intent with the sRGB profile the
    /// colours are meant in; its trailer carries the file identifier.
    #[test]
    fn a_pdf_is_pdf_a_2b_with_its_metadata_output_intent_and_identifier() {
        let mut page = Page {
            size_mm: [420.0, 297.0],
            marks: Vec::new(),
        };
        page.text([20.0, 20.0], "Pôdorys", 3.5, Anchor::Start);
        let info = PdfInfo {
            title: "Dom & garáž – Pôdorys".to_owned(),
            author: String::new(),
            subject: "Stavebné povolenie".to_owned(),
        };
        let pdf = pages_pdf(&[&page], &info);
        let text = String::from_utf8_lossy(&pdf);
        let catalog = text
            .lines()
            .find(|line| line.contains("/Type /Catalog"))
            .expect("a catalog");
        assert!(catalog.contains("/Metadata 11 0 R"), "{catalog}");
        assert!(
            catalog.contains("/OutputIntents [<< /Type /OutputIntent /S /GTS_PDFA1 /OutputConditionIdentifier (sRGB IEC61966-2.1) /DestOutputProfile 12 0 R >>]"),
            "{catalog}"
        );
        assert!(
            text.contains("11 0 obj\n<< /Type /Metadata /Subtype /XML /Length "),
            "the metadata is not filtered"
        );
        assert!(text.contains("<pdfaid:part>2</pdfaid:part>"));
        assert!(text.contains("<pdfaid:conformance>B</pdfaid:conformance>"));
        assert!(text.contains("<rdf:li xml:lang=\"x-default\">Dom &amp; garáž – Pôdorys</rdf:li>"));
        assert!(text.contains("<pdf:Producer>Ketchup</pdf:Producer>"));
        assert!(text.contains("12 0 obj\n<< /N 3 /Filter /FlateDecode"));
        // No author: neither the information nor the XMP names one.
        assert!(!text.contains("/Author"), "{text}");
        assert!(!text.contains("dc:creator"));
        let trailer = &text[text.rfind("trailer").expect("a trailer")..];
        let id = trailer
            .split("/ID [<")
            .nth(1)
            .and_then(|rest| rest.split('>').next())
            .expect("the trailer names the file");
        assert_eq!(id.len(), 32);
        assert!(trailer.contains(&format!("/ID [<{id}> <{id}>]")));
        assert_eq!(
            pdf,
            pages_pdf(&[&page], &info),
            "the same sheets, the same file"
        );
    }

    #[test]
    fn a_page_becomes_a_pdf_with_the_font_and_the_text_embedded() {
        let mut page = Page {
            size_mm: [420.0, 297.0],
            marks: Vec::new(),
        };
        page.rect([10.0, 10.0], [410.0, 287.0], Stroke::solid(0.7));
        page.text([20.0, 20.0], "Pôdorys – ľavá časť", 3.5, Anchor::Start);
        page.marks.push(Mark::Fill {
            loops: vec![vec![[50.0, 50.0], [80.0, 50.0], [80.0, 70.0]]],
            color: [200, 100, 50],
            outline: Some(Stroke::solid(0.5)),
        });
        let mut second = Page {
            size_mm: [594.0, 420.0],
            marks: Vec::new(),
        };
        second.text([20.0, 20.0], "Rez A–A", 3.5, Anchor::Start);
        let pdf = pages_pdf(&[&page, &second], &PdfInfo::default());
        let find = |needle: &[u8]| {
            pdf.windows(needle.len())
                .rposition(|window| window == needle)
        };
        let count = |needle: &[u8]| {
            pdf.windows(needle.len())
                .filter(|window| *window == needle)
                .count()
        };
        assert!(pdf.starts_with(b"%PDF-1.7"));
        assert!(find(b"/FontFile2 6 0 R").is_some());
        assert_eq!(
            count(b"/Subtype /CIDFontType2"),
            1,
            "the font is embedded once"
        );
        assert!(find(b"/Kids [9 0 R 11 0 R] /Count 2").is_some());
        assert!(find(b"/MediaBox [0 0 1190.551 841.89]").is_some());
        assert!(find(b"/MediaBox [0 0 1683.78 1190.551]").is_some());
        // The cross-reference table points at each object.
        let xref = find(b"\nxref\n").expect("the PDF has a cross-reference table") + 1;
        let tail = String::from_utf8_lossy(&pdf[xref..]).into_owned();
        let start = tail[tail.find("startxref\n").expect("startxref") + 10..]
            .lines()
            .next()
            .and_then(|line| line.parse::<usize>().ok());
        assert_eq!(start, Some(xref));
        for (index, line) in tail.lines().skip(3).take(12).enumerate() {
            let offset = line[..10].parse::<usize>().expect("an offset");
            let header = format!("{} 0 obj", index + 1);
            assert!(pdf[offset..].starts_with(header.as_bytes()), "{line}");
        }
    }
}
