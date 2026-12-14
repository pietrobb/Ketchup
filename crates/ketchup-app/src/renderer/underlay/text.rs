//! Underlay texts as lines: every letter in the face its text is drawn in, laid out at the
//! text's anchor, height, rotation and alignment in the XY plane. A glyph's outline is made
//! once, in font units; each letter only says where it stands and how large and turned it
//! is, so many texts cost little memory. They are not underlay lines, so nothing snaps to
//! them.
//!
//! A text whose drawing sets it in Arial or Times New Roman (its style's font or one its
//! MTEXT switches to), or one changed so in Kečup, bold or italic (Peťo 2026-12-08, bod 10;
//! capability review 1462), is drawn in that face as
//! the system has it (Arial and Times New Roman on Windows and macOS, Liberation Sans and
//! Serif on Linux); a face the system lacks falls back to the family's regular, then to
//! egui's font. Any other font of a drawing is drawn in egui's own font. Italic without an
//! italic face is the upright one slanted. A text in the ISO 3098 technical lettering, which
//! no system has (ISOCP and ISOCT of a drawing too), is drawn in Kečup's own strokes of it
//! ([`lettering`]), slanted 15° when italic as the standard's sloped type; bold (ISOCT)
//! fills each stroke as wide as the print's bold stroke ([`glyph_fill`]).

use ab_glyph::{Font as _, FontArc, GlyphId, OutlineCurve};
use eframe::egui::{FontDefinitions, FontFamily};
use ketchup_geometry::linalg::{cross2, dot2, sub2};
use ketchup_model::underlay::lettering::{self, Lettering};
use ketchup_model::underlay::retext::{TextFace, TextFont};
use ketchup_model::underlay::text::{TextFit, TextHorizontal, TextVertical, UnderlayText};
use std::path::PathBuf;
use std::sync::OnceLock;

/// Straight pieces a quadratic letter curve is drawn with, and a cubic one.
const QUAD_PIECES: u16 = 3;
const CUBIC_PIECES: u16 = 4;
/// How far an italic drawn by slanting leans: the tangent of 12°, AutoCAD's usual oblique.
const SLANT: f64 = 0.212_556_56;
/// Face 9 of [`face`]: Kečup's technical lettering, and face 10 the same bold.
const LETTERING_FACE: u8 = 9;
const LETTERING_BOLD_FACE: u8 = 10;
/// How far a [`backdrop`] stands off a text's letter cells, of a cell's height.
const BACKDROP_PAD: f64 = 0.15;

/// What a face's letters are: a font's glyphs or the technical lettering's strokes.
enum Shapes {
    Font(FontArc),
    Lettering(&'static Lettering),
}

/// A face texts are drawn in, with the heights its letters are measured by.
struct Face {
    shapes: Shapes,
    /// The height of a capital letter, in font units: a text's height is this high.
    cap_units: f64,
    /// How far the descenders reach below the baseline, in font units.
    descent_units: f64,
}

impl Face {
    fn new(font: FontArc) -> Self {
        let cap_units =
            font.outline(font.glyph_id('H'))
                .map_or(f64::from(font.ascent_unscaled()), |outline| {
                    // ab_glyph's outline bounds are flipped in y; the curves are y-up.
                    f64::from(outline.bounds.min.y.max(outline.bounds.max.y))
                });
        let descent_units = f64::from(-font.descent_unscaled());
        Self {
            shapes: Shapes::Font(font),
            cap_units,
            descent_units,
        }
    }

    /// The glyph `character` is drawn with.
    fn glyph(&self, character: char) -> u16 {
        match &self.shapes {
            Shapes::Font(font) => font.glyph_id(character).0,
            Shapes::Lettering(lettering) => lettering.number(character),
        }
    }

    /// How far along the baseline the letter after `glyph` starts, in font units.
    fn advance(&self, glyph: u16) -> f64 {
        match &self.shapes {
            Shapes::Font(font) => f64::from(font.h_advance_unscaled(GlyphId(glyph))),
            Shapes::Lettering(lettering) => f64::from(lettering.letter(glyph).advance),
        }
    }

    /// How much closer `glyph` stands after `previous`, negative, in font units.
    fn kern(&self, previous: u16, glyph: u16) -> f64 {
        match &self.shapes {
            Shapes::Font(font) => f64::from(font.kern_unscaled(GlyphId(previous), GlyphId(glyph))),
            Shapes::Lettering(_) => 0.0,
        }
    }

    /// Whether `glyph` draws anything.
    fn draws(&self, glyph: u16) -> bool {
        match &self.shapes {
            Shapes::Font(font) => font.outline(GlyphId(glyph)).is_some(),
            Shapes::Lettering(lettering) => !lettering.letter(glyph).strokes.is_empty(),
        }
    }
}

/// Kečup's technical lettering, face [`LETTERING_FACE`] of [`face`].
fn lettering_face() -> &'static Face {
    static FACE: OnceLock<Face> = OnceLock::new();
    FACE.get_or_init(|| Face {
        shapes: Shapes::Lettering(lettering::lettering()),
        cap_units: lettering::CAP_HEIGHT,
        descent_units: lettering::DESCENT,
    })
}

/// egui's own font, face 0 of [`face`].
fn egui_face() -> &'static Face {
    static FONT: OnceLock<Face> = OnceLock::new();
    FONT.get_or_init(|| {
        let definitions = FontDefinitions::default();
        let data = definitions
            .families
            .get(&FontFamily::Proportional)
            .and_then(|names| names.first())
            .and_then(|name| definitions.font_data.get(name))
            .expect("egui's default fonts have a proportional font");
        Face::new(FontArc::try_from_vec(data.font.to_vec()).expect("egui's own font parses"))
    })
}

/// Faces 1 to 8 of [`face`]: Sans and Serif, each regular, bold, italic and bold italic,
/// `None` where the system has no such font.
fn system_faces() -> &'static [Option<Face>; 8] {
    static FACES: OnceLock<[Option<Face>; 8]> = OnceLock::new();
    FACES.get_or_init(|| {
        std::array::from_fn(|at| {
            system_font_paths(at / 4, at % 4)
                .into_iter()
                .filter(|path| path.is_file())
                .find_map(|path| std::fs::read(path).ok())
                .and_then(|bytes| FontArc::try_from_vec(bytes).ok())
                .map(Face::new)
        })
    })
}

/// Where the system keeps family `family` (0 Sans, 1 Serif) in style `style` (0 regular,
/// 1 bold, 2 italic, 3 bold italic): Windows, macOS, then Linux's Liberation fonts.
fn system_font_paths(family: usize, style: usize) -> Vec<PathBuf> {
    const WINDOWS: [[&str; 4]; 2] = [
        ["arial.ttf", "arialbd.ttf", "ariali.ttf", "arialbi.ttf"],
        ["times.ttf", "timesbd.ttf", "timesi.ttf", "timesbi.ttf"],
    ];
    const MAC: [&str; 2] = ["Arial", "Times New Roman"];
    const MAC_STYLES: [&str; 4] = ["", " Bold", " Italic", " Bold Italic"];
    const LINUX: [&str; 2] = ["LiberationSans", "LiberationSerif"];
    const LINUX_STYLES: [&str; 4] = ["Regular", "Bold", "Italic", "BoldItalic"];
    let windows =
        std::env::var_os("WINDIR").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    let linux = format!("{}-{}.ttf", LINUX[family], LINUX_STYLES[style]);
    vec![
        windows.join("Fonts").join(WINDOWS[family][style]),
        PathBuf::from(format!(
            "/System/Library/Fonts/Supplemental/{}{}.ttf",
            MAC[family], MAC_STYLES[style]
        )),
        PathBuf::from("/usr/share/fonts/truetype/liberation").join(&linux),
        PathBuf::from("/usr/share/fonts/liberation").join(&linux),
    ]
}

/// The face (0 egui's font, 1 + 4 × family + style a system one, [`LETTERING_FACE`] the
/// technical lettering) `face` is drawn in, and whether it is to be slanted: the face
/// itself, else the upright one of its weight slanted, else the family's regular, else
/// egui's font.
fn face_index(face: TextFace) -> (u8, bool) {
    let family: u8 = match face.font {
        TextFont::Sans => 0,
        TextFont::Serif => 1,
        TextFont::Technical if face.bold => return (LETTERING_BOLD_FACE, face.italic),
        TextFont::Technical => return (LETTERING_FACE, face.italic),
        TextFont::AsRead => return (0, face.italic),
    };
    let bold = u8::from(face.bold);
    let faces = system_faces();
    let has = |style: u8| faces[usize::from(family * 4 + style)].is_some();
    let at = |style: u8| 1 + family * 4 + style;
    let style = bold + 2 * u8::from(face.italic);
    if has(style) {
        (at(style), false)
    } else if has(bold) {
        (at(bold), face.italic)
    } else if has(0) {
        (at(0), face.italic)
    } else {
        (0, face.italic)
    }
}

/// Whether `face` is drawn in a font of the system's, not slanted egui's.
#[cfg(test)]
pub(crate) fn has_system_face(face: TextFace) -> bool {
    !matches!(face_index(face).0, 0 | LETTERING_FACE | LETTERING_BOLD_FACE)
}

/// Face `index` of [`face_index`], egui's font where the system lacks it.
fn face(index: u8) -> &'static Face {
    if matches!(index, LETTERING_FACE | LETTERING_BOLD_FACE) {
        return lettering_face();
    }
    usize::from(index)
        .checked_sub(1)
        .and_then(|at| system_faces().get(at)?.as_ref())
        .unwrap_or_else(egui_face)
}

/// A glyph of one of the faces texts are drawn in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Glyph {
    pub face: u8,
    pub id: u16,
}

/// One letter of a text where the drawing puts it: its glyph's outline, in font units, is
/// drawn from `origin_mm` along `x_axis` and `y_axis`, in millimetres per font unit;
/// `advance` font units along `x_axis` is where the next letter starts, and its capitals
/// are `cap_units` along `y_axis` high.
#[derive(Clone, Copy, Debug)]
pub(super) struct PlacedLetter {
    pub glyph: Glyph,
    pub origin_mm: [f64; 2],
    pub x_axis: [f64; 2],
    pub y_axis: [f64; 2],
    pub advance: f64,
    pub cap_units: f64,
}

/// Every letter of `text`, spaces too, in reading order.
pub(super) fn lay_out(text: &UnderlayText, letter: &mut impl FnMut(PlacedLetter)) {
    let (face_at, slanted) = face_index(text.face);
    let font = face(face_at);
    let mut height_scale = text.height_mm / font.cap_units;
    let mut width_scale = height_scale * text.width_factor;
    let first_line = text.text.lines().next().unwrap_or_default();
    let natural_units = line_units(font, first_line);
    match text.fit {
        TextFit::Width(width) if natural_units > 0.0 => width_scale = width / natural_units,
        TextFit::Scaled(width) if natural_units > 0.0 => {
            width_scale = width / natural_units;
            height_scale = width_scale / text.width_factor;
        }
        _ => {}
    }
    let lines = text
        .text
        .lines()
        .flat_map(|line| wrap(font, line, text.wrap_width_mm / width_scale))
        .collect::<Vec<_>>();
    let height_mm = font.cap_units * height_scale;
    let pitch_mm = text.line_pitch_mm * height_scale / (text.height_mm / font.cap_units);
    let below_first = lines.iter().skip(1).map(|_| pitch_mm).sum::<f64>();
    let first_baseline = match text.vertical {
        TextVertical::Baseline => below_first,
        TextVertical::Bottom => below_first + font.descent_units * height_scale,
        TextVertical::Middle => (height_mm + below_first) / 2.0 - height_mm,
        TextVertical::Top => -height_mm,
    };
    let (sin, cos) = text.rotation_rad.sin_cos();
    let place = |[x, y]: [f64; 2]| {
        [
            text.anchor_mm[0] + x * cos - y * sin,
            text.anchor_mm[1] + x * sin + y * cos,
        ]
    };
    let x_axis = [width_scale * cos, width_scale * sin];
    let mut y_axis = [-height_scale * sin, height_scale * cos];
    if slanted {
        // Each point leans forward by the slant of its height above the baseline.
        let slant = if matches!(face_at, LETTERING_FACE | LETTERING_BOLD_FACE) {
            lettering::SLOPE
        } else {
            SLANT
        };
        y_axis =
            [0, 1].map(|axis| y_axis[axis] + x_axis[axis] * slant * height_scale / width_scale);
    }
    let mut baseline = first_baseline;
    for line in &lines {
        let width_mm = line_units(font, line) * width_scale;
        let start = match text.horizontal {
            TextHorizontal::Left => 0.0,
            TextHorizontal::Center => -width_mm / 2.0,
            TextHorizontal::Right => -width_mm,
        };
        let mut pen = start;
        let mut previous = None;
        for character in line.chars() {
            let glyph = font.glyph(character);
            if let Some(previous) = previous {
                pen += font.kern(previous, glyph) * width_scale;
            }
            let advance = font.advance(glyph);
            letter(PlacedLetter {
                glyph: Glyph {
                    face: face_at,
                    id: glyph,
                },
                origin_mm: place([pen, baseline]),
                x_axis,
                y_axis,
                advance,
                cap_units: font.cap_units,
            });
            pen += advance * width_scale;
            previous = Some(glyph);
        }
        baseline -= pitch_mm;
    }
}

/// The cell of each of its letters, spaces too, from the bottom of the descenders to the
/// top of the capitals, laid out as it is drawn: the corners of each in turn around.
pub(crate) fn cells(text: &UnderlayText) -> Vec<[[f64; 2]; 4]> {
    let font = face(face_index(text.face).0);
    let below = -font.descent_units / font.cap_units;
    let mut cells = Vec::new();
    lay_out(text, &mut |letter| {
        let along = [
            letter.x_axis[0] * letter.advance,
            letter.x_axis[1] * letter.advance,
        ];
        let up = [
            letter.y_axis[0] * font.cap_units,
            letter.y_axis[1] * font.cap_units,
        ];
        let at = |s: f64, t: f64| {
            [
                letter.origin_mm[0] + along[0] * s + up[0] * t,
                letter.origin_mm[1] + along[1] * s + up[1] * t,
            ]
        };
        cells.push([at(0.0, below), at(1.0, below), at(1.0, 1.0), at(0.0, 1.0)]);
    });
    cells
}

/// One box around all its letter [`cells`], square to its baseline and a little apart from
/// them, corners in turn around: what a highlight shades behind a text, so it frames none
/// of its letters (Peťo bod 10, príloha 26343). `None` for a text of no letters.
pub(crate) fn backdrop(text: &UnderlayText) -> Option<[[f64; 2]; 4]> {
    let cells = cells(text);
    let first = cells.first()?;
    let along = sub2(first[1], first[0]);
    let length = along[0].hypot(along[1]);
    if length < f64::EPSILON {
        return None;
    }
    let along = [along[0] / length, along[1] / length];
    let up = [-along[1], along[0]];
    let mut low = [f64::MAX; 2];
    let mut high = [f64::MIN; 2];
    for corner in cells.iter().flatten() {
        let offset = sub2(*corner, first[0]);
        for (axis, direction) in [along, up].into_iter().enumerate() {
            let at = dot2(offset, direction);
            low[axis] = low[axis].min(at);
            high[axis] = high[axis].max(at);
        }
    }
    let height = sub2(first[3], first[0]);
    let pad = BACKDROP_PAD * height[0].hypot(height[1]);
    let at = |s: f64, t: f64| {
        [
            first[0][0] + along[0] * s + up[0] * t,
            first[0][1] + along[1] * s + up[1] * t,
        ]
    };
    let ([s0, t0], [s1, t1]) = (low.map(|v| v - pad), high.map(|v| v + pad));
    Some([at(s0, t0), at(s1, t0), at(s1, t1), at(s0, t1)])
}

/// Whether `point_mm` lies in the cell of one of its letters, spaces too, from the bottom
/// of the descenders to the top of the capitals, laid out as it is drawn.
pub(crate) fn holds(text: &UnderlayText, point_mm: [f64; 2]) -> bool {
    let font = face(face_index(text.face).0);
    let below = -font.descent_units / font.cap_units;
    let mut found = false;
    lay_out(text, &mut |letter| {
        if found {
            return;
        }
        let along = [
            letter.x_axis[0] * letter.advance,
            letter.x_axis[1] * letter.advance,
        ];
        let up = [
            letter.y_axis[0] * font.cap_units,
            letter.y_axis[1] * font.cap_units,
        ];
        let determinant = cross2(along, up);
        if determinant.abs() < f64::EPSILON {
            return;
        }
        let offset = sub2(point_mm, letter.origin_mm);
        let s = cross2(offset, up) / determinant;
        let t = cross2(along, offset) / determinant;
        found = (0.0..=1.0).contains(&s) && (below..=1.0).contains(&t);
    });
    found
}

/// Layout-cell centres of visible letters, using the same alignment, wrapping and rotation as rendering.
pub(crate) fn letter_centres(text: &UnderlayText) -> Vec<[f64; 2]> {
    let mut points = Vec::new();
    lay_out(text, &mut |letter| {
        let glyph = letter.glyph;
        if face(glyph.face).draws(glyph.id) {
            points.push([0, 1].map(|axis| {
                letter.origin_mm[axis]
                    + letter.x_axis[axis] * letter.advance / 2.0
                    + letter.y_axis[axis] * letter.cap_units / 2.0
            }));
        }
    });
    points
}

/// The outline of a glyph in font units, two points per straight piece; empty for one
/// that draws nothing, such as a space.
pub(super) fn glyph_outline(glyph: Glyph) -> Vec<[f32; 2]> {
    let mut points = Vec::new();
    match &face(glyph.face).shapes {
        Shapes::Font(font) => {
            if let Some(outline) = font.outline(GlyphId(glyph.id)) {
                for curve in &outline.curves {
                    push_curve(curve, &mut points);
                }
            }
        }
        Shapes::Lettering(lettering) => {
            points.extend(lettering.letter(glyph.id).strokes.iter().flatten());
        }
    }
    points
}

/// The triangles, three points each in font units, that fill the strokes of a bold
/// letter of the technical lettering as wide as bold adds to type B's one unit, each
/// stroke reaching half that past its ends so its joints are filled too; none for any
/// other glyph. Copies of the stroke side by side parted into a bundle of thin lines
/// when zoomed in (Peťo #16428 k44459, bod 10, bod10_text_model.png).
pub(super) fn glyph_fill(glyph: Glyph) -> Vec<[f32; 2]> {
    let Shapes::Lettering(lettering) = &face(glyph.face).shapes else {
        return Vec::new();
    };
    if glyph.face != LETTERING_BOLD_FACE {
        return Vec::new();
    }
    let half = (lettering::BOLD_WEIGHT - 1.0) / 2.0;
    let mut points = Vec::new();
    for &[from, to] in &lettering.letter(glyph.id).strokes {
        let along = [to[0] - from[0], to[1] - from[1]];
        let length = along[0].hypot(along[1]);
        let [dx, dy] = if length > 0.0 {
            [along[0] / length * half, along[1] / length * half]
        } else {
            [half, 0.0]
        };
        let [start, end] = [[from[0] - dx, from[1] - dy], [to[0] + dx, to[1] + dy]];
        let side = |p: [f32; 2], by: f32| [p[0] - dy * by, p[1] + dx * by];
        let [a, b, c, d] = [
            side(start, -1.0),
            side(end, -1.0),
            side(end, 1.0),
            side(start, 1.0),
        ];
        points.extend([a, b, c, a, c, d]);
    }
    points
}

/// The straight pieces of one curve of a letter's outline.
fn push_curve(curve: &OutlineCurve, points: &mut Vec<[f32; 2]>) {
    let mut polyline = |samples: &mut dyn Iterator<Item = ab_glyph::Point>| {
        let mut last = None;
        for point in samples {
            let point = [point.x, point.y];
            if let Some(last) = last {
                points.extend([last, point]);
            }
            last = Some(point);
        }
    };
    match *curve {
        OutlineCurve::Line(from, to) => polyline(&mut [from, to].into_iter()),
        OutlineCurve::Quad(from, control, to) => polyline(&mut (0..=QUAD_PIECES).map(|step| {
            let t = f32::from(step) / f32::from(QUAD_PIECES);
            let u = 1.0 - t;
            blend(&[from, control, to], [u * u, 2.0 * u * t, t * t])
        })),
        OutlineCurve::Cubic(from, first, second, to) => {
            polyline(&mut (0..=CUBIC_PIECES).map(|step| {
                let t = f32::from(step) / f32::from(CUBIC_PIECES);
                let u = 1.0 - t;
                blend(
                    &[from, first, second, to],
                    [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t],
                )
            }));
        }
    }
}

/// The point of a Bézier curve with these control points and Bernstein weights.
fn blend<const N: usize>(controls: &[ab_glyph::Point; N], weights: [f32; N]) -> ab_glyph::Point {
    let mut point = ab_glyph::point(0.0, 0.0);
    for (control, weight) in controls.iter().zip(weights) {
        point.x += control.x * weight;
        point.y += control.y * weight;
    }
    point
}

/// The width of one line of text in font units, its kerning included.
fn line_units(font: &Face, line: &str) -> f64 {
    let mut width = 0.0;
    let mut previous = None;
    for character in line.chars() {
        let glyph = font.glyph(character);
        if let Some(previous) = previous {
            width += font.kern(previous, glyph);
        }
        width += font.advance(glyph);
        previous = Some(glyph);
    }
    width
}

/// `line` broken at spaces into lines at most `width_units` wide; a word wider than that
/// stays whole on its own line. No wrapping when `width_units` is not positive.
fn wrap<'a>(font: &Face, line: &'a str, width_units: f64) -> Vec<&'a str> {
    if width_units <= 0.0 || line_units(font, line) <= width_units {
        return vec![line];
    }
    let mut lines = Vec::new();
    let mut start = 0;
    let mut last_break = None;
    for (at, character) in line.char_indices() {
        if character != ' ' {
            continue;
        }
        if line_units(font, &line[start..at]) > width_units
            && let Some(previous) = last_break
        {
            lines.push(&line[start..previous]);
            start = previous + 1;
        }
        last_break = Some(at);
    }
    if line_units(font, &line[start..]) > width_units
        && let Some(previous) = last_break.filter(|previous| *previous >= start)
    {
        lines.push(&line[start..previous]);
        start = previous + 1;
    }
    lines.push(&line[start..]);
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(points: &[[f64; 2]]) -> [[f64; 2]; 2] {
        points.iter().fold(
            [[f64::MAX, f64::MAX], [f64::MIN, f64::MIN]],
            |[low, high], point| {
                [
                    [low[0].min(point[0]), low[1].min(point[1])],
                    [high[0].max(point[0]), high[1].max(point[1])],
                ]
            },
        )
    }

    fn drawn(text: &UnderlayText) -> [[f64; 2]; 2] {
        let mut points = Vec::new();
        lay_out(text, &mut |letter| {
            for [x, y] in glyph_outline(letter.glyph)
                .into_iter()
                .map(|p| p.map(f64::from))
            {
                points.push([0, 1].map(|axis| {
                    letter.origin_mm[axis] + letter.x_axis[axis] * x + letter.y_axis[axis] * y
                }));
            }
        });
        assert!(!points.is_empty() && points.len() % 2 == 0);
        bounds(&points)
    }

    #[test]
    fn a_capital_is_as_high_as_the_text_and_starts_at_its_anchor() {
        let [low, high] = drawn(&UnderlayText::new("H", [100.0, 50.0], 10.0));
        assert!((high[1] - 60.0).abs() < 0.01, "{high:?}");
        assert!((low[1] - 50.0).abs() < 0.01, "{low:?}");
        assert!(low[0] >= 100.0 && low[0] < 103.0, "{low:?}");
    }

    #[test]
    fn alignment_rotation_and_fit_place_the_letters() {
        let mut text = UnderlayText::new("HH", [0.0, 0.0], 10.0);
        let left = drawn(&text);
        text.horizontal = TextHorizontal::Right;
        text.vertical = TextVertical::Top;
        let [low, high] = drawn(&text);
        // Right and top: the letters end at the anchor and hang below it.
        assert!(high[0] <= 0.01 && high[0] > -3.0, "{high:?}");
        assert!(
            (high[1]).abs() < 0.01 && (low[1] + 10.0).abs() < 0.01,
            "{low:?} {high:?}"
        );

        text.horizontal = TextHorizontal::Left;
        text.vertical = TextVertical::Baseline;
        text.rotation_rad = std::f64::consts::FRAC_PI_2;
        let [low, high] = drawn(&text);
        // Turned a quarter: the letters run up +Y and stand to the left of the anchor.
        assert!(
            (low[0] + 10.0).abs() < 0.01 && high[0].abs() < 0.01,
            "{low:?} {high:?}"
        );
        assert!((high[1] - low[1] - (left[1][0] - left[0][0])).abs() < 0.01);

        text.rotation_rad = 0.0;
        text.fit = TextFit::Width(100.0);
        let [low, high] = drawn(&text);
        // Stretched to 100 mm: as high as before, about 100 mm wide.
        assert!((high[1] - 10.0).abs() < 0.01, "{high:?}");
        assert!(
            high[0] - low[0] > 80.0 && high[0] <= 100.01,
            "{low:?} {high:?}"
        );
    }

    #[test]
    fn a_face_changed_in_ketchup_draws_other_letters_and_an_italic_leans() {
        let upright = UnderlayText::new("H", [0.0, 0.0], 10.0);
        let mut italic = upright.clone();
        italic.face.italic = true;
        // egui's font has no italic: slanted 12°.
        let [low, high] = drawn(&upright);
        let [slanted_low, slanted_high] = drawn(&italic);
        assert!((slanted_high[1] - high[1]).abs() < 0.01);
        let lean = (slanted_high[0] - high[0]) - (slanted_low[0] - low[0]);
        assert!((lean - 10.0 * SLANT).abs() < 0.3, "{lean}");

        // Arial and Times New Roman are their own faces where the system has them.
        for font in [TextFont::Sans, TextFont::Serif] {
            for (bold, italic) in [(false, false), (true, false), (false, true), (true, true)] {
                let face = TextFace { font, bold, italic };
                let mut text = upright.clone();
                text.face = face;
                let mut glyphs = Vec::new();
                lay_out(&text, &mut |letter| glyphs.push(letter.glyph));
                let [glyph] = glyphs[..] else {
                    panic!("one letter")
                };
                assert_eq!(glyph.face != 0, has_system_face(face));
                // As high as the text whatever the face.
                let [_, high] = drawn(&text);
                assert!((high[1] - 10.0).abs() < 0.05, "{face:?} {high:?}");
            }
        }
        #[cfg(windows)]
        {
            let face = |font, bold, italic| face_index(TextFace { font, bold, italic });
            assert_eq!(face(TextFont::Sans, false, false), (1, false));
            assert_eq!(face(TextFont::Serif, true, true), (8, false));
        }
    }

    /// Peťo 2026-12-08, bod 10: technical lettering, chosen in Kečup or read as ISOCP, is
    /// drawn in Kečup's own ISO 3098 strokes, as high as the text, sloped 15° when italic.
    #[test]
    fn technical_lettering_is_drawn_in_kecups_own_strokes() {
        let mut text = UnderlayText::new("H", [100.0, 50.0], 10.0);
        text.face.font = TextFont::Technical;
        let mut glyphs = Vec::new();
        lay_out(&text, &mut |letter| glyphs.push(letter.glyph));
        assert_eq!(glyphs.len(), 1);
        assert_eq!(glyphs[0].face, LETTERING_FACE);
        // H of type B: 10 high, 6 wide, from the anchor.
        let [low, high] = drawn(&text);
        assert!((low[0] - 100.0).abs() < 0.01 && (low[1] - 50.0).abs() < 0.01);
        assert!((high[0] - 106.0).abs() < 0.01 && (high[1] - 60.0).abs() < 0.01);
        assert!(holds(&text, [103.0, 55.0]) && !holds(&text, [103.0, 62.0]));

        text.face.italic = true;
        let [slanted_low, slanted_high] = drawn(&text);
        assert!((slanted_low[0] - 100.0).abs() < 0.01);
        assert!((slanted_high[0] - 106.0 - 10.0 * lettering::SLOPE).abs() < 0.01);

        // Capability review 1486: bold widens every stroke. Peťo #16428 k44459, bod 10: as
        // one filled stroke, two triangles a stroke, not a bundle of thin lines.
        text.face.italic = false;
        let regular = outline_of(&text);
        let mut glyphs = Vec::new();
        lay_out(&text, &mut |letter| glyphs.push(letter.glyph));
        assert!(glyph_fill(glyphs[0]).is_empty(), "regular is not filled");
        text.face.bold = true;
        assert_eq!(outline_of(&text), regular);
        let mut glyphs = Vec::new();
        lay_out(&text, &mut |letter| glyphs.push(letter.glyph));
        let fill = glyph_fill(glyphs[0]);
        assert_eq!(fill.len(), 3 * regular.len());
        // H's left stroke, x = 0 from y = 0 to 10: filled 0.3 to each side and past its ends.
        let half = (lettering::BOLD_WEIGHT - 1.0) / 2.0;
        let left = fill.iter().filter(|p| p[0].abs() <= half + 1e-4);
        let [low, high] = left.fold([f32::MAX, f32::MIN], |[low, high], p| {
            [low.min(p[1]), high.max(p[1])]
        });
        assert!((low + half).abs() < 1e-4 && (high - 10.0 - half).abs() < 1e-4);

        // Slovak letters are its own, not the question mark of a missing one.
        let lettering = lettering::lettering();
        assert!(
            "Ťažký ľad, ŇÔ ä ô ř ů ⌀ ± ° m²"
                .chars()
                .all(|c| lettering.has(c))
        );

        let source = "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n4\n\
             0\nENDSEC\n0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nSTYLE\n70\n1\n\
             0\nSTYLE\n2\nISO\n70\n0\n40\n0\n41\n1\n50\n0\n71\n0\n42\n2.5\n3\nisocp.shx\n\
             4\n\n0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n\
             0\nTEXT\n8\nwalls\n10\n0\n20\n0\n40\n10\n1\nTEPELNÁ\n7\nISO\n\
             0\nENDSEC\n0\nEOF\n";
        let read = ketchup_model::import::read_dxf_underlay(
            source.as_bytes(),
            ketchup_model::import::DxfImportOptions::new(None),
        )
        .unwrap()
        .lines;
        let [read] = read.layers()[0].texts() else {
            panic!("one text")
        };
        let mut faces = Vec::new();
        lay_out(read, &mut |letter| faces.push(letter.glyph.face));
        assert_eq!(faces, vec![LETTERING_FACE; 7]);
        // ISOCT is the bold of it.
        let source = source.replace("isocp.shx", "isoct.shx");
        let read = ketchup_model::import::read_dxf_underlay(
            source.as_bytes(),
            ketchup_model::import::DxfImportOptions::new(None),
        )
        .unwrap()
        .lines;
        let [read] = read.layers()[0].texts() else {
            panic!("one text")
        };
        let mut faces = Vec::new();
        lay_out(read, &mut |letter| faces.push(letter.glyph.face));
        assert_eq!(faces, vec![LETTERING_BOLD_FACE; 7]);
    }

    /// Peťo bod 10 (príloha 26343): a highlight shades one box behind the whole text, on
    /// two lines and turned too, standing off every letter cell.
    #[test]
    fn a_backdrop_is_one_box_around_all_letter_cells() {
        let mut text = UnderlayText::new("TERASY\nPLOCHY", [100.0, 50.0], 10.0);
        for turn in [0.0, 0.5] {
            text.rotation_rad = turn;
            let backdrop = backdrop(&text).expect("a box");
            let (sin, cos) = turn.sin_cos();
            // In the text's own frame: along its baseline and up.
            let frame = |point: [f64; 2]| {
                let offset = sub2(point, [100.0, 50.0]);
                [dot2(offset, [cos, sin]), dot2(offset, [-sin, cos])]
            };
            let corners = backdrop.map(frame);
            let (low, high) = (corners[0], corners[2]);
            assert!(
                (corners[1][1] - low[1]).abs() < 1e-9,
                "square to the baseline"
            );
            assert!((corners[3][0] - low[0]).abs() < 1e-9);
            for corner in cells(&text).into_iter().flatten().map(frame) {
                assert!((0..2).all(|axis| low[axis] < corner[axis] - 1.0));
                assert!((0..2).all(|axis| corner[axis] + 1.0 < high[axis]));
            }
        }
        assert!(backdrop(&UnderlayText::new("", [0.0, 0.0], 10.0)).is_none());
    }

    /// Every point of `text`'s letter outlines, letter by letter.
    fn outline_of(text: &UnderlayText) -> Vec<[f32; 2]> {
        let mut points = Vec::new();
        lay_out(text, &mut |letter| {
            points.extend(glyph_outline(letter.glyph))
        });
        points
    }

    /// Capability review 1462: a TEXT and an MTEXT its drawing sets in Arial are drawn in the
    /// face of a text changed to Arial in Kečup, not in egui's.
    #[test]
    fn a_text_its_drawing_sets_in_arial_is_drawn_as_one_changed_to_arial() {
        use ketchup_model::import::{DxfImportOptions, read_dxf_underlay};
        let source = "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n4\n\
             0\nENDSEC\n0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nSTYLE\n70\n1\n\
             0\nSTYLE\n2\nARIAL_2.5\n70\n0\n40\n0\n41\n1\n50\n0\n71\n0\n42\n2.5\n3\narial.ttf\n\
             4\n\n0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n\
             0\nTEXT\n8\nwalls\n10\n0\n20\n0\n40\n10\n1\nTEPELNÁ\n7\nARIAL_2.5\n\
             0\nMTEXT\n8\nwalls\n10\n0\n20\n50\n40\n10\n71\n7\n1\n\\fArial|b0|i0;TEPELNÁ\n\
             0\nENDSEC\n0\nEOF\n";
        let read = read_dxf_underlay(source.as_bytes(), DxfImportOptions::new(None))
            .unwrap()
            .lines;
        let glyphs = |text: &UnderlayText| {
            let mut glyphs = Vec::new();
            lay_out(text, &mut |letter| glyphs.push(letter.glyph));
            glyphs
        };
        let texts = read.layers()[0].texts();
        assert_eq!(texts.len(), 2);
        for text in texts {
            let mut changed = UnderlayText::new(text.text.clone(), text.anchor_mm, 10.0);
            changed.face = TextFace {
                font: TextFont::Sans,
                bold: false,
                italic: false,
            };
            let drawn = glyphs(text);
            assert_eq!(drawn, glyphs(&changed), "{}", text.text);
            assert_eq!(
                drawn.iter().all(|glyph| glyph.face != 0),
                has_system_face(changed.face)
            );
        }
    }

    #[test]
    fn lines_break_at_line_feeds_and_wrap_at_spaces() {
        let mut text = UnderlayText::new("HH\nHH", [0.0, 0.0], 10.0);
        let [low, high] = drawn(&text);
        // Two lines on baselines one pitch apart, the last on the anchor.
        assert!((low[1]).abs() < 0.01, "{low:?}");
        assert!(
            (high[1] - 10.0 - text.line_pitch_mm).abs() < 0.01,
            "{high:?}"
        );
        text.text = "HH HH".to_owned();
        let one_line = drawn(&text);
        text.wrap_width_mm = (one_line[1][0] - one_line[0][0]) * 0.7;
        let [low, high] = drawn(&text);
        assert!(
            (high[1] - 10.0 - text.line_pitch_mm).abs() < 0.01,
            "{low:?} {high:?}"
        );
        assert!(high[0] - low[0] < one_line[1][0] - one_line[0][0]);
    }
}
