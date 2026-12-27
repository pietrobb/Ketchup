//! Line patterns of hatches (Peťo 2026-12-08, bod 11): ANSI31 and ANSI37 as AutoCAD's
//! `acadiso.pat` defines them, those of an AutoCAD `.PAT` file (a `CSN_BETON` of a Czech
//! one) or of a drawing's HATCH, and the dashes such a pattern draws in an area.
//!
//! A pattern is a few families of parallel lines. Each family is given as a HATCH gives it
//! (groups 53, 43-46 and 49): its angle, a point one of its lines runs through, the step
//! from one line to the next in the drawing's axes, and the dashes (> 0), gaps (< 0) and
//! dots (0) each line repeats from that point, in millimetres at scale 1 and angle 0. A
//! `.PAT` file gives the step along and across the line instead; [`parse_pat`] turns it.

use crate::tolerance::APPROXIMATION;
use ketchup_geometry::linalg::{dot2, sub2};

/// The most line families one pattern holds.
pub const MAX_PATTERN_LINES: usize = 256;
/// The most dashes, gaps and dots one line family repeats.
pub const MAX_LINE_DASHES: usize = 64;
/// The most dashes one hatch drawn in Kečup draws; a denser one is refused.
pub const MAX_DRAWN_DASHES: usize = 200_000;

/// How long a dot (a dash of length 0) of a pattern is drawn, as a share of how long the
/// pattern repeats: a dot of no length would not show.
const DOT_SHARE_OF_PERIOD: f64 = 0.02;

/// The spacing of ANSI31's lines, 1/8 inch: the same in the inch and the metric pattern
/// file.
const ANSI_SPACING_MM: f64 = 3.175;

/// Steps between lines no longer than this are lines on one another.
const STACKED_MM: f64 = crate::tolerance::ROUNDING;

/// One family of parallel pattern lines.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PatternLine {
    pub angle_deg: f64,
    /// A point one of the lines runs through.
    pub base_mm: [f64; 2],
    /// The step from one line to the next, in the drawing's axes.
    pub offset_mm: [f64; 2],
    /// Dashes (> 0), gaps (< 0) and dots (0) from the base on; none for continuous lines.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dashes_mm: Vec<f64>,
}

/// A named hatch pattern at scale 1 and angle 0.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct HatchPattern {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    pub lines: Vec<PatternLine>,
}

impl HatchPattern {
    /// Whether it can be drawn and written: a name a drawing can hold, 1 to
    /// [`MAX_PATTERN_LINES`] families of finite numbers with some step between their lines
    /// and up to [`MAX_LINE_DASHES`] dashes each, not all of them gaps.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        let finite = |values: &[f64]| values.iter().all(|value| value.is_finite());
        super::linetypes::is_record_name(&self.name)
            && !self.description.contains(['\n', '\r'])
            && (1..=MAX_PATTERN_LINES).contains(&self.lines.len())
            && self.lines.iter().all(|line| {
                line.angle_deg.is_finite()
                    && finite(&line.base_mm)
                    && finite(&line.offset_mm)
                    && finite(&line.dashes_mm)
                    && line.dashes_mm.len() <= MAX_LINE_DASHES
                    && (line.dashes_mm.is_empty() || line.dashes_mm.iter().any(|dash| *dash >= 0.0))
                    && spacing(line).abs() > STACKED_MM
            })
    }

    /// Its lines as drawn at `scale` and turned by `angle_deg` about the origin.
    #[must_use]
    pub fn placed(&self, scale: f64, angle_deg: f64) -> Vec<PatternLine> {
        let turn = |at: [f64; 2]| turned(at, scale, angle_deg);
        self.lines
            .iter()
            .map(|line| PatternLine {
                angle_deg: line.angle_deg + angle_deg,
                base_mm: turn(line.base_mm),
                offset_mm: turn(line.offset_mm),
                dashes_mm: line.dashes_mm.iter().map(|dash| dash * scale).collect(),
            })
            .collect()
    }

    /// Where its origin lies in `other` when that is this pattern laid elsewhere: the same
    /// families of lines in the same order, all moved by one step; `None` when it is not.
    #[must_use]
    pub fn laid_as(&self, other: &Self) -> Option<[f64; 2]> {
        let near = |a: f64, b: f64, size: f64| (a - b).abs() <= APPROXIMATION * size.max(1.0);
        let base = sub2(other.lines.first()?.base_mm, self.lines.first()?.base_mm);
        let same = |own: &PatternLine, other: &PatternLine| {
            let size = own.offset_mm[0].hypot(own.offset_mm[1]);
            let moved = sub2(sub2(other.base_mm, own.base_mm), base);
            let turn = (own.angle_deg - other.angle_deg).to_radians();
            near(turn.cos(), 1.0, 1.0)
                && near(turn.sin(), 0.0, 1.0)
                && moved.iter().all(|left| near(*left, 0.0, size))
                && (own.offset_mm.iter().zip(&other.offset_mm)).all(|(a, b)| near(*a, *b, size))
                && own.dashes_mm.len() == other.dashes_mm.len()
                && (own.dashes_mm.iter().zip(&other.dashes_mm)).all(|(a, b)| near(*a, *b, size))
        };
        let all = self.lines.len() == other.lines.len()
            && (self.lines.iter().zip(&other.lines)).all(|(own, other)| same(own, other));
        all.then_some(base)
    }

    /// Its lines as a `.PAT` file writes them, `angle, x, y, step along, step across,
    /// dash, gap, ...`, which [`parse_pat`] reads back under a `*NAME,description` line.
    #[must_use]
    pub fn pat_lines(&self) -> Vec<String> {
        self.lines
            .iter()
            .map(|line| {
                let (sin, cos) = line.angle_deg.to_radians().sin_cos();
                let along = dot2(line.offset_mm, [cos, sin]);
                let mut values = vec![
                    line.angle_deg,
                    line.base_mm[0],
                    line.base_mm[1],
                    along,
                    spacing(line),
                ];
                values.extend(&line.dashes_mm);
                (values.iter().map(f64::to_string))
                    .collect::<Vec<_>>()
                    .join(",")
            })
            .collect()
    }
}

/// `at` scaled by `scale` and turned by `angle_deg` about the origin.
pub(super) fn turned([x, y]: [f64; 2], scale: f64, angle_deg: f64) -> [f64; 2] {
    let (sin, cos) = angle_deg.to_radians().sin_cos();
    [(x * cos - y * sin) * scale, (x * sin + y * cos) * scale]
}

/// How far apart the lines of `line` lie, signed: its step across its own direction.
fn spacing(line: &PatternLine) -> f64 {
    let (sin, cos) = line.angle_deg.to_radians().sin_cos();
    line.offset_mm[1] * cos - line.offset_mm[0] * sin
}

/// The patterns Kečup offers without a file, in millimetres as `acadiso.pat` has them.
#[must_use]
pub fn standard_patterns() -> Vec<HatchPattern> {
    let family = |angle_deg: f64| {
        let (sin, cos) = angle_deg.to_radians().sin_cos();
        PatternLine {
            angle_deg,
            base_mm: [0.0; 2],
            offset_mm: [-ANSI_SPACING_MM * sin, ANSI_SPACING_MM * cos],
            dashes_mm: Vec::new(),
        }
    };
    vec![
        HatchPattern {
            name: "ANSI31".to_owned(),
            description: "ANSI Iron, Brick, Stone masonry".to_owned(),
            lines: vec![family(45.0)],
        },
        HatchPattern {
            name: "ANSI37".to_owned(),
            description: "ANSI Lead, Zinc, Magnesium, Sound/Heat/Elec Insulation".to_owned(),
            lines: vec![family(45.0), family(135.0)],
        },
    ]
}

/// Why a `.PAT` file was not read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PatError {
    /// Line `line` (from 1) is no pattern's name or line as a `.PAT` file writes them.
    Malformed { line: usize },
    /// Line `line` has a number that is none.
    NotANumber {
        line: usize,
        source: std::num::ParseFloatError,
    },
    /// Pattern `name` is none Kečup can draw or a drawing can hold.
    InvalidPattern { name: String },
    /// The file defines no pattern.
    NoPattern,
}

impl std::fmt::Display for PatError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Malformed { line } => write!(
                formatter,
                "line {line} is not a hatch pattern as a .PAT file writes one: *NAME,description and then lines angle,x,y,step along,step across,dash,gap,..."
            ),
            Self::NotANumber { line, source } => {
                write!(
                    formatter,
                    "line {line} has a value that is no number: {source}"
                )
            }
            Self::InvalidPattern { name } => write!(
                formatter,
                "pattern {name} needs 1 to {MAX_PATTERN_LINES} lines of finite numbers, each with a step between its lines and at most {MAX_LINE_DASHES} dashes"
            ),
            Self::NoPattern => formatter.write_str("the file defines no hatch pattern"),
        }
    }
}

impl std::error::Error for PatError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::NotANumber { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// Reads `text`, an AutoCAD `.PAT` file in millimetres (as `acadiso.pat`): each pattern a
/// line `*NAME,description` and then its lines `angle, x, y, step along, step across,
/// dash, gap, ...`; `;` starts a comment. Names are upper case; one defined twice keeps the
/// first definition, as AutoCAD loads it.
pub fn parse_pat(text: &str) -> Result<Vec<HatchPattern>, PatError> {
    let mut patterns: Vec<HatchPattern> = Vec::new();
    let mut open: Option<(usize, HatchPattern)> = None;
    let mut close = |open: Option<(usize, HatchPattern)>| -> Result<(), PatError> {
        let Some((line, pattern)) = open else {
            return Ok(());
        };
        if pattern.lines.is_empty() {
            return Err(PatError::Malformed { line });
        }
        if !pattern.is_valid() {
            return Err(PatError::InvalidPattern { name: pattern.name });
        }
        if !patterns.iter().any(|known| known.name == pattern.name) {
            patterns.push(pattern);
        }
        Ok(())
    };
    for (at, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let number = at + 1;
        let line = line.split_once(';').map_or(line, |(kept, _)| kept).trim();
        if line.is_empty() {
            continue;
        }
        if let Some(head) = line.strip_prefix('*') {
            close(open.take())?;
            let (name, description) = head.split_once(',').unwrap_or((head, ""));
            let name = name.trim().to_ascii_uppercase();
            if !super::linetypes::is_record_name(&name) {
                return Err(PatError::Malformed { line: number });
            }
            open = Some((
                number,
                HatchPattern {
                    name,
                    description: description.trim().to_owned(),
                    lines: Vec::new(),
                },
            ));
            continue;
        }
        let Some((_, pattern)) = open.as_mut() else {
            return Err(PatError::Malformed { line: number });
        };
        let values = line
            .split(',')
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::parse::<f64>)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|source| PatError::NotANumber {
                line: number,
                source,
            })?;
        let [angle_deg, x, y, along, across, dashes @ ..] = values.as_slice() else {
            return Err(PatError::Malformed { line: number });
        };
        let (sin, cos) = angle_deg.to_radians().sin_cos();
        pattern.lines.push(PatternLine {
            angle_deg: *angle_deg,
            base_mm: [*x, *y],
            offset_mm: [along * cos - across * sin, along * sin + across * cos],
            dashes_mm: dashes.to_vec(),
        });
    }
    close(open.take())?;
    if patterns.is_empty() {
        return Err(PatError::NoPattern);
    }
    Ok(patterns)
}

/// Why a pattern draws no dashes in an area.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PatternError {
    /// Pattern lines with no step between them.
    StackedLines,
    /// More lines than dashes are left of the budget.
    TooManyLines { lines: f64, left: usize },
    /// More dashes than are left of the budget.
    TooManyDashes { left: usize },
}

impl std::fmt::Display for PatternError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::StackedLines => formatter.write_str("pattern lines that lie on one another"),
            Self::TooManyLines { lines, left } => write!(
                formatter,
                "a pattern of more lines ({lines}) than the {left} dashes left"
            ),
            Self::TooManyDashes { left } => {
                write!(formatter, "a pattern of more dashes than the {left} left")
            }
        }
    }
}

/// `lines` counts whole lines, never NaN.
impl Eq for PatternError {}

impl std::error::Error for PatternError {}

/// The dashes of `lines` inside the even-odd area of `rings`, at most `budget` of them;
/// or why there are none to draw. The lines of a family are swept across the area from
/// its lowest edge up, each meeting only the edges that span its height.
pub fn pattern_pieces(
    rings: &[Vec<[f64; 2]>],
    lines: &[PatternLine],
    budget: usize,
) -> Result<Vec<[[f64; 2]; 2]>, PatternError> {
    let budget_lines = f64::from(u32::try_from(budget).unwrap_or(u32::MAX));
    let mut pieces = Vec::new();
    for line in lines {
        let (sin, cos) = line.angle_deg.to_radians().sin_cos();
        // Along the lines, and across them towards the next.
        let along = [cos, sin];
        let mut across = [-sin, cos];
        let mut spacing = dot2(across, line.offset_mm);
        if spacing.abs() <= STACKED_MM {
            return Err(PatternError::StackedLines);
        }
        if spacing < 0.0 {
            across = [0.0 - across[0], 0.0 - across[1]];
            spacing = 0.0 - spacing;
        }
        // Each edge in (along, across) coordinates, from its lower end across.
        let mut edges = rings
            .iter()
            .flat_map(|ring| ring.iter().zip(ring.iter().cycle().skip(1)))
            .map(|(start, end)| {
                let [start, end] =
                    [start, end].map(|point| [dot2(along, *point), dot2(across, *point)]);
                if start[1] <= end[1] {
                    (start, end)
                } else {
                    (end, start)
                }
            })
            .collect::<Vec<_>>();
        edges.sort_by(|left, right| left.0[1].total_cmp(&right.0[1]));
        let low = edges.first().map_or(0.0, |edge| edge.0[1]);
        let high = edges.iter().map(|edge| edge.1[1]).fold(low, f64::max);
        let base_across = dot2(across, line.base_mm);
        let base_along = dot2(along, line.base_mm);
        let step_along = dot2(along, line.offset_mm);
        // The lines over the area, by how many steps they lie from the base.
        let mut index = ((low - base_across) / spacing).ceil();
        let last = ((high - base_across) / spacing).floor();
        if last - index + 1.0 > budget_lines {
            return Err(PatternError::TooManyLines {
                lines: last - index + 1.0,
                left: budget,
            });
        }
        let period = line.dashes_mm.iter().map(|dash| dash.abs()).sum::<f64>();
        let continuous = period <= STACKED_MM;
        let dot = period * DOT_SHARE_OF_PERIOD;
        // A line of gaps alone draws nothing.
        let drawn = continuous || line.dashes_mm.iter().any(|dash| *dash >= 0.0);
        let mut active = Vec::<usize>::new();
        let mut next = 0;
        let mut crossings = Vec::new();
        while drawn && index <= last {
            let height = base_across + index * spacing;
            // Where along it its dashes start.
            let origin = base_along + index * step_along;
            index += 1.0;
            while next < edges.len() && edges[next].0[1] <= height {
                active.push(next);
                next += 1;
            }
            active.retain(|edge| edges[*edge].1[1] > height);
            crossings.clear();
            crossings.extend(active.iter().map(|edge| {
                let (start, end) = edges[*edge];
                start[0] + (end[0] - start[0]) * (height - start[1]) / (end[1] - start[1])
            }));
            crossings.sort_by(f64::total_cmp);
            let point = |at: f64| {
                [
                    along[0] * at + across[0] * height,
                    along[1] * at + across[1] * height,
                ]
            };
            for inside in crossings.chunks_exact(2) {
                let (from, to) = (inside[0], inside[1]);
                if continuous {
                    pieces.push([point(from), point(to)]);
                } else {
                    let mut start = origin + ((from - origin) / period).floor() * period;
                    while start < to {
                        let mut dash_start = start;
                        for dash in &line.dashes_mm {
                            if *dash >= 0.0 {
                                let dash_end = dash_start + dash.max(dot);
                                let (clipped_start, clipped_end) =
                                    (dash_start.max(from), dash_end.min(to));
                                if clipped_end > clipped_start {
                                    pieces.push([point(clipped_start), point(clipped_end)]);
                                }
                            }
                            dash_start += dash.abs();
                        }
                        start += period;
                        if pieces.len() > budget {
                            return Err(PatternError::TooManyDashes { left: budget });
                        }
                    }
                }
                if pieces.len() > budget {
                    return Err(PatternError::TooManyDashes { left: budget });
                }
            }
        }
    }
    Ok(pieces)
}

/// The zigzag of a soft insulation layer inside the even-odd area of `rings`, at most
/// `budget` strokes; or why there are none to draw. The layer runs along the edge across
/// which the area is thinnest; each stroke goes from one face to the other, half the
/// layer's thickness further along, so the band reads the same at any scale.
pub fn band_pieces(
    rings: &[Vec<[f64; 2]>],
    budget: usize,
) -> Result<Vec<[[f64; 2]; 2]>, PatternError> {
    let points = rings.iter().flatten().copied().collect::<Vec<_>>();
    let extent = |direction: [f64; 2]| {
        points
            .iter()
            .map(|point| dot2(direction, *point))
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), at| {
                (low.min(at), high.max(at))
            })
    };
    let mut layer: Option<([f64; 2], f64)> = None;
    for (start, end) in rings
        .iter()
        .flat_map(|ring| ring.iter().zip(ring.iter().cycle().skip(1)))
    {
        let length = (end[0] - start[0]).hypot(end[1] - start[1]);
        if length <= STACKED_MM {
            continue;
        }
        let along = [(end[0] - start[0]) / length, (end[1] - start[1]) / length];
        let (low, high) = extent([-along[1], along[0]]);
        if layer.is_none_or(|(_, thickness)| high - low < thickness) {
            layer = Some((along, high - low));
        }
    }
    let Some((along, thickness)) = layer.filter(|(_, thickness)| *thickness > STACKED_MM) else {
        return Ok(Vec::new());
    };
    let across = [-along[1], along[0]];
    let (low, high) = extent(across);
    let (first, last) = extent(along);
    let step = thickness / 2.0;
    let strokes = ((last - first - STACKED_MM) / step).ceil();
    let budget_strokes = f64::from(u32::try_from(budget).unwrap_or(u32::MAX));
    if strokes > budget_strokes {
        return Err(PatternError::TooManyLines {
            lines: strokes,
            left: budget,
        });
    }
    let point = |at: f64, height: f64| {
        [
            along[0] * at + across[0] * height,
            along[1] * at + across[1] * height,
        ]
    };
    let mut pieces = Vec::new();
    let (mut at, mut faces) = (first, (low, high));
    while at < last - STACKED_MM {
        let start = point(at, faces.0);
        let end = point(at + step, faces.1);
        clip_into(rings, [start, end], &mut pieces);
        at += step;
        faces = (faces.1, faces.0);
    }
    Ok(pieces)
}

/// The parts of the segment `[start, end]` inside the even-odd area of `rings`, added to
/// `pieces`.
fn clip_into(
    rings: &[Vec<[f64; 2]>],
    [start, end]: [[f64; 2]; 2],
    pieces: &mut Vec<[[f64; 2]; 2]>,
) {
    let direction = [end[0] - start[0], end[1] - start[1]];
    let at = |share: f64| {
        [
            start[0] + direction[0] * share,
            start[1] + direction[1] * share,
        ]
    };
    let mut shares = vec![0.0, 1.0];
    for (a, b) in rings
        .iter()
        .flat_map(|ring| ring.iter().zip(ring.iter().cycle().skip(1)))
    {
        let edge = [b[0] - a[0], b[1] - a[1]];
        let denominator = direction[0] * edge[1] - direction[1] * edge[0];
        if denominator.abs() <= f64::EPSILON {
            continue;
        }
        let offset = [a[0] - start[0], a[1] - start[1]];
        let share = (offset[0] * edge[1] - offset[1] * edge[0]) / denominator;
        let on_edge = (offset[0] * direction[1] - offset[1] * direction[0]) / denominator;
        if (0.0..=1.0).contains(&share) && (0.0..=1.0).contains(&on_edge) {
            shares.push(share);
        }
    }
    shares.sort_by(f64::total_cmp);
    for pair in shares.windows(2) {
        let (from, to) = (pair[0], pair[1]);
        if (to - from) * direction[0].hypot(direction[1]) > STACKED_MM
            && inside(rings, at((from + to) / 2.0))
        {
            pieces.push([at(from), at(to)]);
        }
    }
}

/// Whether `point` lies in the even-odd area of `rings`.
fn inside(rings: &[Vec<[f64; 2]>], point: [f64; 2]) -> bool {
    rings
        .iter()
        .flat_map(|ring| ring.iter().zip(ring.iter().cycle().skip(1)))
        .filter(|(a, b)| {
            (a[1] > point[1]) != (b[1] > point[1])
                && point[0] < a[0] + (b[0] - a[0]) * (point[1] - a[1]) / (b[1] - a[1])
        })
        .count()
        % 2
        == 1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(size: f64) -> Vec<[f64; 2]> {
        vec![[0.0, 0.0], [size, 0.0], [size, size], [0.0, size]]
    }

    /// A Czech concrete pattern as such a `.PAT` file writes it: dashed lines at 45° and
    /// dots between them.
    const CSN_BETON: &str = "\
;; Kečup test file
*CSN_BETON, Beton dle CSN
45, 0,0, 0,4, 3,-1.5
135, 1,0, 2,4, 0,-2.5 ; dots

*ANSI31, defined again
0, 0,0, 0,1
";

    #[test]
    fn a_pat_file_gives_its_patterns_with_steps_in_the_drawings_axes() {
        let patterns = parse_pat(CSN_BETON).expect("the file reads");
        assert_eq!(patterns.len(), 2);
        let beton = &patterns[0];
        assert_eq!(beton.name, "CSN_BETON");
        assert_eq!(beton.description, "Beton dle CSN");
        assert_eq!(beton.lines.len(), 2);
        // 0 along and 4 across a 45° line: 4 to its upper left.
        let step = beton.lines[0].offset_mm;
        let half = 4.0 * std::f64::consts::FRAC_1_SQRT_2;
        assert!((step[0] + half).abs() < 1e-9 && (step[1] - half).abs() < 1e-9);
        assert_eq!(beton.lines[0].dashes_mm, [3.0, -1.5]);
        assert_eq!(beton.lines[1].base_mm, [1.0, 0.0]);
        assert!((spacing(&beton.lines[1]) - 4.0).abs() < 1e-9);
        assert!(beton.is_valid());
    }

    #[test]
    fn a_pattern_written_as_pat_lines_reads_back_the_same() {
        let beton = parse_pat(CSN_BETON).expect("the file reads").remove(0);
        let written = format!("*{},{}\n{}\n", beton.name, beton.description, {
            beton.pat_lines().join("\n")
        });
        let read = parse_pat(&written).expect("its lines read").remove(0);
        assert_eq!(
            (&read.name, &read.description),
            (&beton.name, &beton.description)
        );
        assert_eq!(read.lines.len(), beton.lines.len());
        for (read, given) in read.lines.iter().zip(&beton.lines) {
            assert_eq!(read.angle_deg, given.angle_deg);
            assert_eq!(read.base_mm, given.base_mm);
            assert_eq!(read.dashes_mm, given.dashes_mm);
            for axis in 0..2 {
                assert!((read.offset_mm[axis] - given.offset_mm[axis]).abs() < 1e-9);
            }
        }
    }

    #[test]
    fn a_pat_file_that_is_none_is_refused_by_line() {
        assert_eq!(
            parse_pat("0, 0,0, 0,1\n"),
            Err(PatError::Malformed { line: 1 })
        );
        assert_eq!(
            parse_pat("*A,a\n0, 0,0\n"),
            Err(PatError::Malformed { line: 2 })
        );
        assert!(matches!(
            parse_pat("*A,a\n0, 0,0, 0,x\n"),
            Err(PatError::NotANumber { line: 2, .. })
        ));
        // Lines on one another.
        assert_eq!(
            parse_pat("*FLAT\n0, 0,0, 5,0\n"),
            Err(PatError::InvalidPattern {
                name: "FLAT".to_owned()
            })
        );
        assert_eq!(parse_pat("*EMPTY\n"), Err(PatError::Malformed { line: 1 }));
        assert_eq!(parse_pat("; nothing\n"), Err(PatError::NoPattern));
    }

    #[test]
    fn ansi31_at_scale_10_draws_its_lines_inside_the_area_10_times_as_far_apart() {
        let ansi31 = &standard_patterns()[0];
        let square = square(1000.0);
        let lines = ansi31.placed(10.0, 0.0);
        let pieces = pattern_pieces(std::slice::from_ref(&square), &lines, MAX_DRAWN_DASHES)
            .expect("the pattern draws");
        // Lines 31.75 mm apart across the 1414 mm diagonal: about 45 of them.
        assert!((44..=46).contains(&pieces.len()), "{}", pieces.len());
        for [start, end] in &pieces {
            for point in [start, end] {
                assert!(
                    point
                        .iter()
                        .all(|value| (-1e-6..=1000.0 + 1e-6).contains(value))
                );
            }
            let angle = (end[1] - start[1]).atan2(end[0] - start[0]).to_degrees();
            assert!((angle - 45.0).abs() < 1e-6 || (angle + 135.0).abs() < 1e-6);
        }
        // Turned by 45° the lines stand upright.
        let turned = pattern_pieces(&[square], &ansi31.placed(10.0, 45.0), MAX_DRAWN_DASHES)
            .expect("the pattern draws");
        assert!(
            turned
                .iter()
                .all(|[start, end]| (start[0] - end[0]).abs() < 1e-6)
        );
        assert!((31..=32).contains(&turned.len()), "{}", turned.len());
    }

    #[test]
    fn a_dashed_pattern_draws_its_dashes_and_dots_and_a_dense_one_is_refused() {
        let beton = &parse_pat(CSN_BETON).expect("the file reads")[0];
        let pieces = pattern_pieces(&[square(100.0)], &beton.lines, MAX_DRAWN_DASHES)
            .expect("the pattern draws");
        let long = |[start, end]: &[[f64; 2]; 2]| (end[0] - start[0]).hypot(end[1] - start[1]);
        assert!(pieces.iter().all(|piece| long(piece) <= 3.0 + 1e-9));
        // Dots are drawn short, 2 % of their 2.5 mm period.
        assert!(pieces.iter().any(|piece| (long(piece) - 0.05).abs() < 1e-9));
        assert!(matches!(
            pattern_pieces(&[square(100_000.0)], &beton.lines, 1_000),
            Err(PatternError::TooManyLines { left: 1_000, .. })
        ));
    }

    #[test]
    fn a_band_zigzags_from_face_to_face_along_its_layer_however_it_lies() {
        // A layer 10 thick and 100 long, turned 30°.
        let (sin, cos) = 30f64.to_radians().sin_cos();
        let turn = |[x, y]: [f64; 2]| [x * cos - y * sin, x * sin + y * cos];
        let layer = [[0.0, 0.0], [100.0, 0.0], [100.0, 10.0], [0.0, 10.0]].map(turn);
        let pieces = band_pieces(&[layer.to_vec()], MAX_DRAWN_DASHES).expect("the band draws");
        // One stroke from face to face every half thickness along it.
        assert_eq!(pieces.len(), 20);
        let unturn = |[x, y]: [f64; 2]| [x * cos + y * sin, -x * sin + y * cos];
        for piece in &pieces {
            let [start, end] = piece.map(unturn);
            assert!((end[0] - start[0] - 5.0).abs() < 1e-9, "{piece:?}");
            assert!(((end[1] - start[1]).abs() - 10.0).abs() < 1e-9, "{piece:?}");
            for [_, across] in [start, end] {
                assert!((-1e-9..=10.0 + 1e-9).contains(&across), "{piece:?}");
            }
        }
        // The strokes of a cut that is not a rectangle stay inside it.
        let notched = vec![
            [0.0, 0.0],
            [100.0, 0.0],
            [100.0, 10.0],
            [60.0, 10.0],
            [60.0, 5.0],
            [40.0, 5.0],
            [40.0, 10.0],
            [0.0, 10.0],
        ];
        let pieces = band_pieces(&[notched], MAX_DRAWN_DASHES).expect("the band draws");
        for [start, end] in &pieces {
            let middle = [(start[0] + end[0]) / 2.0, (start[1] + end[1]) / 2.0];
            assert!(
                !(middle[0] > 40.0 && middle[0] < 60.0 && middle[1] > 5.0),
                "{start:?} {end:?} crosses the notch"
            );
        }
        assert!(matches!(
            band_pieces(&[layer.to_vec()], 10),
            Err(PatternError::TooManyLines { left: 10, .. })
        ));
    }
}
