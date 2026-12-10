//! A window of the drawings printed to one PDF sheet at a scale, as Peťo prints from
//! AutoCAD (2026-12-08, bod 14): two corners in the document, a paper format and a scale
//! such as 1:50; what lies inside is drawn on the sheet that many times smaller, centred,
//! with each line's weight on paper and its linetype's dashes at the scale, and nothing
//! outside it. A window larger at the scale than the paper is refused, never folded or
//! shrunk.

use std::fmt;

use super::UnderlayLines;
use super::drawn::scale_of;
use super::lettering;
use super::objects::{Affine, apply};
use super::retext::TextFont;
use super::style::LineStyle;
use super::text::{TextHorizontal, TextVertical, UnderlayText};
use crate::sheet_pdf::{Anchor, Mark, Page, Stroke};
use crate::tolerance::{MIN_DIMENSION_MM, ROUNDING};

/// The ISO 216 A formats, upright, in millimetres.
pub const PAPER_FORMATS: [(&str, [f64; 2]); 5] = [
    ("A4", [210.0, 297.0]),
    ("A3", [297.0, 420.0]),
    ("A2", [420.0, 594.0]),
    ("A1", [594.0, 841.0]),
    ("A0", [841.0, 1189.0]),
];

/// The scales offered, as the denominator of 1:N.
pub const SCALES: [f64; 9] = [1.0, 5.0, 10.0, 20.0, 25.0, 50.0, 100.0, 200.0, 500.0];

/// How much lower than its capitals' height a text's descenders reach.
const DESCENT_PER_HEIGHT: f64 = 0.3;

/// One drawing to print from: its lines as drawn, where they lie in the document and
/// which of its layers are shown.
pub struct PrintedDrawing<'a> {
    pub lines: &'a UnderlayLines,
    /// From its lines to the document ([`super::Underlay::plane_map`]).
    pub to_document: Affine,
    /// Per layer of its lines, whether it is shown; a layer past the end is.
    pub shown_layers: Vec<bool>,
}

/// What is printed: the window between two corners in the document, in millimetres, on
/// a sheet of `paper_mm` (width, height) at 1:`scale`.
#[derive(Clone, Debug, PartialEq)]
pub struct PrintWindow {
    pub corners_mm: [[f64; 2]; 2],
    pub paper_mm: [f64; 2],
    pub scale: f64,
    /// Everything in black, as a monochrome plot style prints it; else in its colors.
    pub monochrome: bool,
}

impl PrintWindow {
    /// The least and the greatest corner of the window.
    #[must_use]
    pub fn bounds_mm(&self) -> [[f64; 2]; 2] {
        let [a, b] = self.corners_mm;
        [
            [a[0].min(b[0]), a[1].min(b[1])],
            [a[0].max(b[0]), a[1].max(b[1])],
        ]
    }

    /// How large the window is on paper at its scale.
    #[must_use]
    pub fn on_paper_mm(&self) -> [f64; 2] {
        let [min, max] = self.bounds_mm();
        [
            (max[0] - min[0]) / self.scale,
            (max[1] - min[1]) / self.scale,
        ]
    }
}

/// Why a window cannot be printed.
#[derive(Clone, Debug, PartialEq)]
pub enum PrintWindowError {
    /// Its two corners do not span an area.
    NoArea,
    /// The scale is not a positive number.
    NoScale,
    /// The paper has no area.
    NoPaper,
    /// At the scale the window is larger than the paper.
    LargerThanPaper {
        on_paper_mm: [f64; 2],
        paper_mm: [f64; 2],
    },
    /// No line, fill or text of a shown layer lies in it.
    Empty,
}

impl fmt::Display for PrintWindowError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoArea => formatter.write_str("the window's corners span no area"),
            Self::NoScale => formatter.write_str("the scale is not a positive number"),
            Self::NoPaper => formatter.write_str("the paper has no area"),
            Self::LargerThanPaper {
                on_paper_mm,
                paper_mm,
            } => write!(
                formatter,
                "at the scale the window is {:.0} × {:.0} mm, larger than the paper's {:.0} × {:.0} mm",
                on_paper_mm[0], on_paper_mm[1], paper_mm[0], paper_mm[1]
            ),
            Self::Empty => formatter.write_str("nothing of a shown layer lies in the window"),
        }
    }
}

impl std::error::Error for PrintWindowError {}

/// The sheet `window` prints of `drawings`: their shown lines, fills and texts inside the
/// window, centred on the paper at the window's scale.
pub fn print_window(
    drawings: &[PrintedDrawing<'_>],
    window: &PrintWindow,
) -> Result<Page, PrintWindowError> {
    if !(window.scale.is_finite() && window.scale > 0.0) {
        return Err(PrintWindowError::NoScale);
    }
    let paper = window.paper_mm;
    if !paper.iter().all(|side| side.is_finite() && *side > 0.0) {
        return Err(PrintWindowError::NoPaper);
    }
    let [min, max] = window.bounds_mm();
    if !(min.iter().chain(&max).all(|value| value.is_finite())
        && max[0] - min[0] >= MIN_DIMENSION_MM
        && max[1] - min[1] >= MIN_DIMENSION_MM)
    {
        return Err(PrintWindowError::NoArea);
    }
    let on_paper_mm = window.on_paper_mm();
    if (0..2).any(|axis| on_paper_mm[axis] > paper[axis] * (1.0 + ROUNDING)) {
        return Err(PrintWindowError::LargerThanPaper {
            on_paper_mm,
            paper_mm: paper,
        });
    }
    let sheet = Sheet {
        min,
        max,
        scale: window.scale,
        middle: [(min[0] + max[0]) / 2.0, (min[1] + max[1]) / 2.0],
        paper,
        monochrome: window.monochrome,
    };
    let mut page = Page {
        size_mm: paper,
        marks: Vec::new(),
    };
    for drawing in drawings {
        sheet.print(drawing, &mut page);
    }
    if page.marks.is_empty() {
        return Err(PrintWindowError::Empty);
    }
    Ok(page)
}

/// The window and where it goes on the paper.
struct Sheet {
    min: [f64; 2],
    max: [f64; 2],
    scale: f64,
    middle: [f64; 2],
    paper: [f64; 2],
    monochrome: bool,
}

impl Sheet {
    fn print(&self, drawing: &PrintedDrawing<'_>, page: &mut Page) {
        let lines = drawing.lines;
        // Millimetres of paper one millimetre of the drawing's lines spans.
        let factor = scale_of(&drawing.to_document) / self.scale;
        for (layer, layer_lines) in lines.layers().iter().enumerate() {
            if !drawing.shown_layers.get(layer).copied().unwrap_or(true) {
                continue;
            }
            for fill in layer_lines.fills() {
                let loops = fill
                    .rings()
                    .map(|ring| {
                        let document = ring
                            .iter()
                            .map(|point| apply(&drawing.to_document, *point))
                            .collect::<Vec<_>>();
                        self.clip_ring(&document)
                            .into_iter()
                            .map(|point| self.on_paper(point))
                            .collect::<Vec<_>>()
                    })
                    .filter(|ring| ring.len() >= 3)
                    .collect::<Vec<_>>();
                if !loops.is_empty() {
                    page.marks.push(Mark::Fill {
                        loops,
                        color: self.color(lines.style(fill.style())),
                        outline: None,
                    });
                }
            }
            for (style, polyline) in layer_lines.styled_polylines() {
                let style = lines.style(style);
                let stroke = self.stroke(style, factor);
                let document = polyline
                    .iter()
                    .map(|point| apply(&drawing.to_document, *point))
                    .collect::<Vec<_>>();
                for run in self.clip_polyline(&document) {
                    page.line(
                        run.into_iter().map(|point| self.on_paper(point)).collect(),
                        stroke.clone(),
                    );
                }
            }
            for text in layer_lines.texts() {
                self.text(text, &drawing.to_document, factor, page);
            }
        }
    }

    /// Where `point` of the document lies on the paper (origin top left, y down).
    fn on_paper(&self, point: [f64; 2]) -> [f64; 2] {
        [
            self.paper[0] / 2.0 + (point[0] - self.middle[0]) / self.scale,
            self.paper[1] / 2.0 - (point[1] - self.middle[1]) / self.scale,
        ]
    }

    fn inside(&self, point: [f64; 2]) -> bool {
        (0..2).all(|axis| point[axis] >= self.min[axis] && point[axis] <= self.max[axis])
    }

    fn color(&self, style: &LineStyle) -> [u8; 3] {
        if self.monochrome {
            [0, 0, 0]
        } else {
            style.color.unwrap_or([0, 0, 0])
        }
    }

    /// `style` on paper: its weight as plotted, its pattern `factor` times as long.
    fn stroke(&self, style: &LineStyle, factor: f64) -> Stroke {
        Stroke {
            width_mm: f64::from(style.weight_hmm) / 100.0,
            color: self.color(style),
            dash_mm: dashes(&style.pattern_mm, factor),
        }
    }

    /// The runs of `points` inside the window, each piece clipped to its edge.
    fn clip_polyline(&self, points: &[[f64; 2]]) -> Vec<Vec<[f64; 2]>> {
        let mut runs: Vec<Vec<[f64; 2]>> = Vec::new();
        let mut run: Vec<[f64; 2]> = Vec::new();
        for pair in points.windows(2) {
            match self.clip_segment(pair[0], pair[1]) {
                Some((start, end, reaches_end)) => {
                    if run.last() != Some(&start) {
                        if run.len() >= 2 {
                            runs.push(std::mem::take(&mut run));
                        }
                        run.clear();
                        run.push(start);
                    }
                    run.push(end);
                    if !reaches_end {
                        runs.push(std::mem::take(&mut run));
                    }
                }
                None => {
                    if run.len() >= 2 {
                        runs.push(std::mem::take(&mut run));
                    }
                    run.clear();
                }
            }
        }
        if run.len() >= 2 {
            runs.push(run);
        }
        runs
    }

    /// The piece of `a`–`b` inside the window (Liang–Barsky) and whether it reaches `b`.
    fn clip_segment(&self, a: [f64; 2], b: [f64; 2]) -> Option<([f64; 2], [f64; 2], bool)> {
        let delta = [b[0] - a[0], b[1] - a[1]];
        let (mut enter, mut leave) = (0.0_f64, 1.0_f64);
        for axis in 0..2 {
            for (p, q) in [
                (-delta[axis], a[axis] - self.min[axis]),
                (delta[axis], self.max[axis] - a[axis]),
            ] {
                if p == 0.0 {
                    if q < 0.0 {
                        return None;
                    }
                } else {
                    let t = q / p;
                    if p < 0.0 {
                        enter = enter.max(t);
                    } else {
                        leave = leave.min(t);
                    }
                }
            }
        }
        if enter > leave {
            return None;
        }
        let at = |t: f64| [a[0] + t * delta[0], a[1] + t * delta[1]];
        let start = if enter > 0.0 { at(enter) } else { a };
        let (end, reaches_end) = if leave < 1.0 {
            (at(leave), false)
        } else {
            (b, true)
        };
        Some((start, end, reaches_end))
    }

    /// `ring` cut to the window (Sutherland–Hodgman).
    fn clip_ring(&self, ring: &[[f64; 2]]) -> Vec<[f64; 2]> {
        let mut points = ring.to_vec();
        for axis in 0..2 {
            for (bound, keep_above) in [(self.min[axis], true), (self.max[axis], false)] {
                let inside = |point: &[f64; 2]| {
                    if keep_above {
                        point[axis] >= bound
                    } else {
                        point[axis] <= bound
                    }
                };
                let mut kept = Vec::with_capacity(points.len());
                for (index, current) in points.iter().enumerate() {
                    let previous = points[(index + points.len() - 1) % points.len()];
                    let crossing = |from: [f64; 2], to: [f64; 2]| {
                        let t = (bound - from[axis]) / (to[axis] - from[axis]);
                        [
                            from[0] + t * (to[0] - from[0]),
                            from[1] + t * (to[1] - from[1]),
                        ]
                    };
                    match (inside(&previous), inside(current)) {
                        (true, true) => kept.push(*current),
                        (true, false) => kept.push(crossing(previous, *current)),
                        (false, true) => {
                            kept.push(crossing(previous, *current));
                            kept.push(*current);
                        }
                        (false, false) => {}
                    }
                }
                points = kept;
                if points.is_empty() {
                    return points;
                }
            }
        }
        points
    }

    /// `text`, when its anchor lies in the window, line by line on its baseline.
    fn text(&self, text: &UnderlayText, to_document: &Affine, factor: f64, page: &mut Page) {
        let anchor = apply(to_document, text.anchor_mm);
        if !self.inside(anchor) || text.text.trim().is_empty() {
            return;
        }
        let along = apply(
            to_document,
            [
                text.anchor_mm[0] + text.rotation_rad.cos(),
                text.anchor_mm[1] + text.rotation_rad.sin(),
            ],
        );
        let angle = (along[1] - anchor[1]).atan2(along[0] - anchor[0]);
        let lines = text.text.lines().collect::<Vec<_>>();
        let height = text.height_mm * factor;
        let pitch = text.line_pitch_mm * factor;
        // From the first line's baseline down to the last one's.
        let below: f64 = lines.iter().skip(1).map(|_| pitch).sum();
        // From the anchor up to the first line's baseline, on paper.
        let first_baseline_up = match text.vertical {
            TextVertical::Baseline if lines.len() <= 1 => 0.0,
            TextVertical::Baseline => below,
            TextVertical::Bottom => below + height * DESCENT_PER_HEIGHT,
            TextVertical::Middle => (below - height) / 2.0,
            TextVertical::Top => -height,
        };
        let anchor_kind = match text.horizontal {
            TextHorizontal::Left => Anchor::Start,
            TextHorizontal::Center => Anchor::Middle,
            TextHorizontal::Right => Anchor::End,
        };
        let start = self.on_paper(anchor);
        // Up across the baseline on paper, whose y runs down.
        let up = [-angle.sin(), -angle.cos()];
        let mut rise = first_baseline_up;
        for line in lines {
            let at = [start[0] + up[0] * rise, start[1] + up[1] * rise];
            rise -= pitch;
            if text.face.font == TextFont::Technical {
                let shape = LetteredLine {
                    at,
                    angle,
                    height_mm: height,
                    width_factor: text.width_factor,
                    italic: text.face.italic,
                    bold: text.face.bold,
                    anchor: anchor_kind,
                };
                shape.print(line, page);
                continue;
            }
            page.marks.push(Mark::Text {
                at,
                text: line.to_owned(),
                height_mm: height,
                anchor: anchor_kind,
                angle_deg: angle.to_degrees(),
                bold: text.face.bold,
            });
        }
    }
}

/// Where and how one line of a text in the technical lettering is printed: its baseline
/// from `at` on paper at `angle` (anticlockwise, paper y down), its capitals `height_mm`
/// high.
struct LetteredLine {
    at: [f64; 2],
    angle: f64,
    height_mm: f64,
    width_factor: f64,
    italic: bool,
    bold: bool,
    anchor: Anchor,
}

impl LetteredLine {
    /// `line` in Kečup's ISO 3098 strokes, as the window draws it, each stroke as wide as
    /// type B's: a tenth of the capitals' height, [`lettering::BOLD_WEIGHT`] times that bold.
    fn print(&self, line: &str, page: &mut Page) {
        let lettering = lettering::lettering();
        let letters = line
            .chars()
            .map(|character| lettering.letter(lettering.number(character)))
            .collect::<Vec<_>>();
        let high = self.height_mm / lettering::CAP_HEIGHT;
        let wide = high * self.width_factor;
        let width = letters
            .iter()
            .map(|letter| f64::from(letter.advance))
            .sum::<f64>()
            * wide;
        let mut pen = match self.anchor {
            Anchor::Start => 0.0,
            Anchor::Middle => -width / 2.0,
            Anchor::End => -width,
        };
        let lean = if self.italic { lettering::SLOPE } else { 0.0 };
        let along = [self.angle.cos(), -self.angle.sin()];
        let up = [-self.angle.sin(), -self.angle.cos()];
        let weight = if self.bold {
            f64::from(lettering::BOLD_WEIGHT)
        } else {
            1.0
        };
        let stroke = Stroke::solid(high * weight);
        for letter in letters {
            let place = |point: [f32; 2]| {
                let [x, y] = point.map(f64::from);
                let forward = pen + x * wide + y * high * lean;
                [0, 1].map(|axis| self.at[axis] + along[axis] * forward + up[axis] * y * high)
            };
            let mut run: Vec<[f64; 2]> = Vec::new();
            for &[from, to] in &letter.strokes {
                let (from, to) = (place(from), place(to));
                if run.last() != Some(&from) {
                    if run.len() >= 2 {
                        page.line(std::mem::take(&mut run), stroke.clone());
                    }
                    run = vec![from];
                }
                run.push(to);
            }
            if run.len() >= 2 {
                page.line(run, stroke.clone());
            }
            pen += f64::from(letter.advance) * wide;
        }
    }
}

/// A linetype's `pattern` (dashes > 0, gaps < 0, dots 0, in millimetres of the drawing)
/// as a PDF dash array `factor` times as long: on and off lengths in turn, from on.
fn dashes(pattern: &[f64], factor: f64) -> Vec<f64> {
    let mut array: Vec<f64> = Vec::new();
    for element in pattern {
        let on = *element >= 0.0;
        let length = element.abs() * factor;
        // `array` holds an on length at even places and an off one at odd places.
        if array.len() % 2 == usize::from(!on) {
            array.push(length);
        } else if let Some(last) = array.last_mut() {
            *last += length;
        } else {
            array.extend([0.0, length]);
        }
    }
    if array.len() % 2 == 1 {
        array.push(0.0);
    }
    if array.iter().all(|length| *length == 0.0) {
        Vec::new()
    } else {
        array
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pattern_is_on_and_off_from_on_at_the_scale() {
        assert_eq!(dashes(&[], 0.02), Vec::<f64>::new());
        // A dash 500, a gap 250 at 1:50: 10 and 5 mm on paper.
        assert_eq!(dashes(&[500.0, -250.0], 0.02), vec![10.0, 5.0]);
        // A dot is a dash of no length, drawn by the round cap.
        assert_eq!(
            dashes(&[500.0, -100.0, 0.0, -100.0], 0.02),
            vec![10.0, 2.0, 0.0, 2.0]
        );
        // Starting with a gap: an on length of none first.
        assert_eq!(dashes(&[-100.0, 500.0], 0.02), vec![0.0, 2.0, 10.0, 0.0]);
    }
}
