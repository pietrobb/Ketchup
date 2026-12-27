//! Linear dimensions of a drawing as live objects (Peťo Brieda 2026-12-08, bod 9): the two
//! points measured, where the dimension line lies and which way it runs, and where its text
//! sits along it. What it draws (extension lines, the dimension line, its two marks and the
//! text of its value) is made from these and its [`DimensionStyle`], so a grip moved makes
//! it anew and the value follows.
//!
//! Six grips as Peťo drew them: the middle of the dimension line moves the line and its
//! text across, toward the object no further than where the extension lines start, away
//! from it without limit; the two ends of the dimension line move only along it; the two
//! points measured move freely (along the line the dimension grows, across it the extension
//! lines lengthen); the text moves only along the line.

use std::cell::OnceCell;

use ketchup_geometry::linalg::{dot2 as dot, sub2 as sub};

use super::dimension_value::ValueFormat;
use super::drawn::AddedObject;
use super::edits::{UnderlayEdits, UnderlayObjectError, drawable_layer, with_edits_on};
use super::objects::{Affine, ObjectDetail, apply};
use super::read_dimension::{Children, KeptDimension, ReadDimension, plan_redimension};
use super::retext::{TextFace, TextFont};
use super::text::{TextHorizontal, TextVertical, UnderlayText};
use super::{UnderlayId, UnderlayLines, UnderlayPlanError};
use crate::document::{CommandBatch, Snapshot};
use crate::tolerance::{APPROXIMATION, NEGLIGIBLE, same_coordinate_mm};

/// What marks the ends of the dimension line.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DimensionMark {
    /// A slanted tick across each end (Peťo's default, 2026-12-08).
    #[default]
    Tick,
    /// A closed filled arrow pointing at each extension line.
    Arrow,
}

/// Where the text sits against the dimension line.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DimensionTextPlace {
    #[default]
    Above,
    /// Across the middle of the line, which leaves a gap for it.
    On,
    Below,
}

/// How a dimension is drawn, in the millimetres of the drawing's lines.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DimensionStyle {
    pub mark: DimensionMark,
    /// How long a tick is, or an arrow.
    pub mark_size_mm: f64,
    /// The height of the text's capitals.
    pub text_height_mm: f64,
    pub text_place: DimensionTextPlace,
    /// Between the dimension line and its text above or below, and around the text on it.
    pub text_gap_mm: f64,
    /// Between a point measured and where its extension line starts.
    pub extension_gap_mm: f64,
    /// How far an extension line runs on past the dimension line.
    pub extension_beyond_mm: f64,
    /// Decimal places of the value.
    pub decimals: u8,
    /// How the value is written; millimetres with a decimal comma unless its drawing
    /// writes it otherwise.
    #[serde(default, skip_serializing_if = "ValueFormat::is_default")]
    pub value: ValueFormat,
    /// The font its text is drawn and written in (Peťo #16414 bod 9: a font for one
    /// dimension); as read, the one its drawing gives it.
    #[serde(default, skip_serializing_if = "is_as_read")]
    pub font: TextFont,
}

fn is_as_read(font: &TextFont) -> bool {
    *font == TextFont::AsRead
}

impl DimensionStyle {
    /// The style of a drawing plotted at 1 : `scale`: text 2.5 mm high on the paper, ticks
    /// 2 mm, extension lines starting 1 mm from the object and running 2 mm past the line.
    #[must_use]
    pub fn for_scale(scale: f64) -> Self {
        Self {
            mark: DimensionMark::Tick,
            mark_size_mm: 2.0 * scale,
            text_height_mm: 2.5 * scale,
            text_place: DimensionTextPlace::Above,
            text_gap_mm: 1.0 * scale,
            extension_gap_mm: 1.0 * scale,
            extension_beyond_mm: 2.0 * scale,
            decimals: 0,
            value: ValueFormat::default(),
            font: TextFont::AsRead,
        }
    }

    /// The face its text is drawn in: its font, upright and not bold.
    #[must_use]
    pub fn face(&self) -> TextFace {
        TextFace {
            font: self.font,
            ..TextFace::default()
        }
    }

    pub(super) fn is_valid(&self) -> bool {
        let positive = |value: f64| value.is_finite() && value > 0.0;
        let not_negative = |value: f64| value.is_finite() && value >= 0.0;
        positive(self.mark_size_mm)
            && positive(self.text_height_mm)
            && not_negative(self.text_gap_mm)
            && not_negative(self.extension_gap_mm)
            && not_negative(self.extension_beyond_mm)
            && self.decimals <= 8
            && self.value.is_valid()
    }
}

impl Default for DimensionStyle {
    /// For a drawing plotted at 1 : 50.
    fn default() -> Self {
        Self::for_scale(50.0)
    }
}

/// How far apart the lines of dimensions measured from one base lie, in heights of their
/// text.
const BASELINE_STEP: f64 = 3.0;

/// A linear dimension: the distance of two points along a direction.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LinearDimension {
    /// The first point measured, where the first extension line starts (DXF group 13).
    pub first_mm: [f64; 2],
    /// The second point measured (DXF group 14).
    pub second_mm: [f64; 2],
    /// A point of the dimension line (DXF group 10).
    pub line_mm: [f64; 2],
    /// The direction of the dimension line, counterclockwise from +X (DXF group 50).
    pub angle_deg: f64,
    /// How far along the line the middle of the text is from the middle of the line.
    #[serde(default)]
    pub text_shift_mm: f64,
    /// The text it is given instead of its value, empty for none; `<>` in it stands for
    /// the value.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text_override: String,
    pub style: DimensionStyle,
}

/// One of the six grips of a dimension.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DimensionGrip {
    /// The first point measured: moves freely.
    First,
    /// The second point measured: moves freely.
    Second,
    /// The end of the dimension line at the first extension line: moves only along it.
    FirstEnd,
    /// The end at the second extension line: moves only along it.
    SecondEnd,
    /// The middle of the dimension line: moves the line and text across it.
    Line,
    /// The middle of the text: moves it only along the line.
    Text,
}

impl DimensionGrip {
    pub const ALL: [Self; 6] = [
        Self::First,
        Self::Second,
        Self::FirstEnd,
        Self::SecondEnd,
        Self::Line,
        Self::Text,
    ];
}

/// What a dimension draws: its lines, the arrows it fills, and its text.
#[derive(Clone, Debug, PartialEq)]
pub struct DimensionDrawing {
    /// Extension lines, the dimension line (in two pieces when the text is on it) and
    /// ticks, each a run of straight pieces.
    pub lines: Vec<Vec<[f64; 2]>>,
    /// Arrows, each a triangle.
    pub fills: Vec<[[f64; 2]; 3]>,
    pub text: UnderlayText,
}

fn add(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] + b[0], a[1] + b[1]]
}

fn scaled(a: [f64; 2], by: f64) -> [f64; 2] {
    [a[0] * by, a[1] * by]
}

impl LinearDimension {
    /// A dimension of `first_mm` to `second_mm` along `angle_deg`, its line through
    /// `line_mm`.
    #[must_use]
    pub fn new(
        first_mm: [f64; 2],
        second_mm: [f64; 2],
        line_mm: [f64; 2],
        angle_deg: f64,
        style: DimensionStyle,
    ) -> Self {
        Self {
            first_mm,
            second_mm,
            line_mm,
            angle_deg,
            text_shift_mm: 0.0,
            text_override: String::new(),
            style,
        }
    }

    /// A rotated or aligned dimension a drawing records (types 0 and 1), drawn in `style`;
    /// `None` for another kind, or one missing its points. Its direction is that of its
    /// points for an aligned one, else across its second extension line (from 14 to 10) or
    /// its first, whichever measures nearest what the drawing says (42), and where the drawing puts its text (11) gives the text's shift and place.
    #[must_use]
    pub fn from_detail(detail: &ObjectDetail, style: DimensionStyle) -> Option<Self> {
        let ObjectDetail::Dimension {
            dimension_type: dimension_type @ (0 | 1),
            text_override,
            points_mm,
            measurement,
        } = detail
        else {
            return None;
        };
        let point = |code: u8| {
            points_mm
                .iter()
                .find(|(own, _)| *own == code)
                .map(|(_, point)| *point)
        };
        let (first, second, line) = (point(13)?, point(14)?, point(10)?);
        let along = |from: [f64; 2], to: [f64; 2]| {
            let [x, y] = sub(to, from);
            apart(from, to).then(|| y.atan2(x).to_degrees())
        };
        let across = |from: [f64; 2]| along(from, line).map(|angle| angle - 90.0);
        let angle_deg = if *dimension_type == 1 {
            along(first, second)?
        } else {
            let span = sub(second, first);
            let value = measurement.filter(|value| *value > 0.0);
            let off = |angle: f64| {
                let (sin, cos) = angle.to_radians().sin_cos();
                value.map_or(0.0, |value| (dot(span, [cos, sin]).abs() - value).abs())
            };
            // The first of those that measure alike.
            [across(second), across(first), along(first, second)]
                .into_iter()
                .flatten()
                .reduce(|best, next| {
                    let nearer =
                        off(best) - off(next) > APPROXIMATION * span[0].hypot(span[1]).max(1.0);
                    if nearer { next } else { best }
                })?
        };
        let angle_deg = readable_angle(angle_deg);
        let mut dimension = Self::new(first, second, line, angle_deg, style);
        dimension.text_override = text_override.clone();
        if let Some(text) = point(11) {
            let (u, n) = dimension.axes();
            let [start, end] = dimension.ends();
            dimension.text_shift_mm = dot(sub(text, scaled(add(start, end), 0.5)), u);
            let off = dot(sub(text, dimension.line_mm), n);
            let up = n_readable(dimension.angle_deg, n);
            dimension.style.text_place = if off.abs() < dimension.style.text_height_mm / 4.0 {
                DimensionTextPlace::On
            } else if off * up > 0.0 {
                DimensionTextPlace::Above
            } else {
                DimensionTextPlace::Below
            };
        }
        dimension.is_valid().then_some(dimension)
    }

    /// The next dimension of a chain continued from this one, as AutoCAD's DIMCONTINUE:
    /// from its second point to `next_mm`, its line on the same line, in its direction
    /// and style.
    #[must_use]
    pub fn continued(&self, next_mm: [f64; 2]) -> Self {
        Self::new(
            self.second_mm,
            next_mm,
            self.line_mm,
            self.angle_deg,
            self.style,
        )
    }

    /// The next dimension measured from the same base as this one, as AutoCAD's
    /// DIMBASELINE: from its first point to `next_mm`, in its direction and style, its line
    /// [`BASELINE_STEP`] text heights farther from that point.
    #[must_use]
    pub fn from_base(&self, next_mm: [f64; 2]) -> Self {
        let (_, n) = self.axes();
        let step = BASELINE_STEP * self.style.text_height_mm;
        let away = dot(sub(self.line_mm, self.first_mm), n) >= 0.0;
        Self::new(
            self.first_mm,
            next_mm,
            add(self.line_mm, scaled(n, if away { step } else { -step })),
            self.angle_deg,
            self.style,
        )
    }

    /// The same mapped by `map`, a similarity: its points mapped, its direction turned,
    /// its sizes scaled.
    #[must_use]
    pub fn transformed(&self, map: &Affine) -> Self {
        let (u, _) = self.axes();
        let along = [
            map[0][0] * u[0] + map[0][1] * u[1],
            map[1][0] * u[0] + map[1][1] * u[1],
        ];
        let scale = along[0].hypot(along[1]);
        let style = &self.style;
        Self {
            first_mm: apply(map, self.first_mm),
            second_mm: apply(map, self.second_mm),
            line_mm: apply(map, self.line_mm),
            angle_deg: along[1].atan2(along[0]).to_degrees(),
            text_shift_mm: self.text_shift_mm * scale,
            text_override: self.text_override.clone(),
            style: DimensionStyle {
                mark_size_mm: style.mark_size_mm * scale,
                text_height_mm: style.text_height_mm * scale,
                text_gap_mm: style.text_gap_mm * scale,
                extension_gap_mm: style.extension_gap_mm * scale,
                extension_beyond_mm: style.extension_beyond_mm * scale,
                ..*style
            },
        }
    }

    /// What an object drawing it holds: a rotated dimension (type 0) with its value and
    /// its points 10 (the end of the line at the second extension line), 11 (the middle
    /// of the text), 13 and 14.
    #[must_use]
    pub fn detail(&self) -> ObjectDetail {
        let [_, end] = self.ends();
        ObjectDetail::Dimension {
            dimension_type: 0,
            measurement: Some(self.measurement()),
            text_override: self.text_override.clone(),
            points_mm: vec![
                (10, end),
                (11, self.text_middle()),
                (13, self.first_mm),
                (14, self.second_mm),
            ],
        }
    }

    /// Whether its numbers are finite, its points apart along it, its style sound and the
    /// text it is given one line without control characters.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        let finite = |point: [f64; 2]| point.iter().all(|value| value.is_finite());
        !self.text_override.chars().any(char::is_control)
            && finite(self.first_mm)
            && finite(self.second_mm)
            && finite(self.line_mm)
            && self.angle_deg.is_finite()
            && self.text_shift_mm.is_finite()
            && self.style.is_valid()
            && self.measurement() > NEGLIGIBLE
    }

    /// Along the line, and across it (to its left).
    fn axes(&self) -> ([f64; 2], [f64; 2]) {
        let (sin, cos) = self.angle_deg.to_radians().sin_cos();
        ([cos, sin], [-sin, cos])
    }

    /// Where the extension lines meet the dimension line, of the first and the second.
    #[must_use]
    pub fn ends(&self) -> [[f64; 2]; 2] {
        let (u, _) = self.axes();
        [self.first_mm, self.second_mm]
            .map(|point| add(self.line_mm, scaled(u, dot(sub(point, self.line_mm), u))))
    }

    /// The distance it measures, in millimetres.
    #[must_use]
    pub fn measurement(&self) -> f64 {
        let (u, _) = self.axes();
        dot(sub(self.second_mm, self.first_mm), u).abs()
    }

    /// The text it shows: its value as its style writes it, or its own text with `<>` standing for the value.
    #[must_use]
    pub fn text(&self) -> String {
        let value = self.value_text();
        if self.text_override.is_empty() {
            value
        } else {
            self.text_override.replace("<>", &value)
        }
    }

    fn value_text(&self) -> String {
        self.style.length_text(self.measurement())
    }

    /// What it, read and drawn `scale` times larger than read, measured in its drawing.
    pub(super) fn read(&self, scale: f64) -> super::dimension_value::Read<'_> {
        super::dimension_value::Read {
            text_override: &self.text_override,
            before: "",
            after: "",
            value: self.measurement() / scale,
            angle: false,
            own_factor: None,
        }
    }

    /// The middle of its text.
    #[must_use]
    pub fn text_middle(&self) -> [f64; 2] {
        let (u, n) = self.axes();
        let [start, end] = self.ends();
        let middle = add(scaled(add(start, end), 0.5), scaled(u, self.text_shift_mm));
        let up = n_readable(self.angle_deg, n);
        let off = self.style.text_gap_mm + self.style.text_height_mm / 2.0;
        match self.style.text_place {
            DimensionTextPlace::Above => add(middle, scaled(n, up * off)),
            DimensionTextPlace::On => middle,
            DimensionTextPlace::Below => add(middle, scaled(n, -up * off)),
        }
    }

    /// Where `grip` is.
    #[must_use]
    pub fn grip(&self, grip: DimensionGrip) -> [f64; 2] {
        let [start, end] = self.ends();
        match grip {
            DimensionGrip::First => self.first_mm,
            DimensionGrip::Second => self.second_mm,
            DimensionGrip::FirstEnd => start,
            DimensionGrip::SecondEnd => end,
            DimensionGrip::Line => scaled(add(start, end), 0.5),
            DimensionGrip::Text => self.text_middle(),
        }
    }

    /// The same with `grip` dragged to `to`, as far as it may go there.
    #[must_use]
    pub fn with_grip_at(&self, grip: DimensionGrip, to: [f64; 2]) -> Self {
        let (u, n) = self.axes();
        let shift = sub(to, self.grip(grip));
        let mut moved = self.clone();
        match grip {
            DimensionGrip::First => moved.first_mm = to,
            DimensionGrip::Second => moved.second_mm = to,
            DimensionGrip::FirstEnd => {
                moved.first_mm = add(self.first_mm, scaled(u, dot(shift, u)));
            }
            DimensionGrip::SecondEnd => {
                moved.second_mm = add(self.second_mm, scaled(u, dot(shift, u)));
            }
            DimensionGrip::Line => {
                let across = self.line_limited(dot(to, n));
                moved.line_mm = add(self.line_mm, scaled(n, across - dot(self.line_mm, n)));
            }
            DimensionGrip::Text => moved.text_shift_mm += dot(shift, u),
        }
        let measures = matches!(
            grip,
            DimensionGrip::First
                | DimensionGrip::Second
                | DimensionGrip::FirstEnd
                | DimensionGrip::SecondEnd
        );
        if measures {
            let same = self.measures_as(&moved);
            drop_untrue(&mut moved.text_override, same);
        }
        moved
    }

    /// The same measuring from `first` to `second` instead, its line where it was. An aligned
    /// one, whose line runs aslant along its points, stays along them, its line as far from
    /// them as before; one that runs level or upright stays so.
    #[must_use]
    pub(super) fn measuring(&self, [first, second]: [[f64; 2]; 2]) -> Self {
        let mut moved = Self {
            first_mm: first,
            second_mm: second,
            ..self.clone()
        };
        let (u, n) = self.axes();
        let was = sub(self.second_mm, self.first_mm);
        let quarter = self.angle_deg.rem_euclid(90.0);
        let aslant = quarter.min(90.0 - quarter) > APPROXIMATION;
        if aslant && same_coordinate_mm(dot(was, n), 0.0) && apart(first, second) {
            let along = scaled(sub(second, first), dot(was, u).signum());
            moved.angle_deg = along[1].atan2(along[0]).to_degrees();
            let away = dot(sub(self.line_mm, self.first_mm), n);
            moved.line_mm = add(first, scaled(moved.axes().1, away));
        }
        let same = self.measures_as(&moved);
        drop_untrue(&mut moved.text_override, same);
        moved
    }

    /// Whether `other` measures the same length, but for the rounding of its points.
    fn measures_as(&self, other: &Self) -> bool {
        let points = [
            self.first_mm,
            self.second_mm,
            other.first_mm,
            other.second_mm,
        ];
        same_length([self.measurement(), other.measurement()], &points)
    }

    /// `wanted`, where the dimension line would lie across it, held back so the line comes
    /// no nearer the points measured than where their extension lines start; away from
    /// them it goes without limit. A line already nearer stays where it is at most.
    fn line_limited(&self, wanted: f64) -> f64 {
        let (_, n) = self.axes();
        let now = dot(self.line_mm, n);
        let offsets = [self.first_mm, self.second_mm].map(|point| now - dot(point, n));
        let side = if offsets[0] + offsets[1] >= 0.0 {
            1.0
        } else {
            -1.0
        };
        let bound = [self.first_mm, self.second_mm]
            .map(|point| side * dot(point, n) + self.style.extension_gap_mm)
            .into_iter()
            .fold(f64::NEG_INFINITY, f64::max)
            .min(side * now);
        side * (side * wanted).max(bound)
    }

    /// What it draws.
    #[must_use]
    pub fn drawing(&self) -> DimensionDrawing {
        let style = &self.style;
        let (u, n) = self.axes();
        let [start, end] = self.ends();
        let mut lines = Vec::new();
        for (point, foot) in [(self.first_mm, start), (self.second_mm, end)] {
            let off = dot(sub(foot, point), n);
            if off.abs() > style.extension_gap_mm {
                let out = off.signum();
                lines.push(vec![
                    add(point, scaled(n, out * style.extension_gap_mm)),
                    add(foot, scaled(n, out * style.extension_beyond_mm)),
                ]);
            }
        }
        let text = self.text();
        let middle = self.text_middle();
        // The dimension line, broken around a text on it.
        if style.text_place == DimensionTextPlace::On {
            let half = estimated_width(&text, style.text_height_mm) / 2.0 + style.text_gap_mm;
            let at = dot(sub(middle, start), u);
            let length = dot(sub(end, start), u);
            let (low, high) = (at - half, at + half);
            let along = |t: f64| add(start, scaled(u, t));
            let (a, b) = (length.min(0.0), length.max(0.0));
            if low > a {
                lines.push(vec![along(a), along(low.min(b))]);
            }
            if high < b {
                lines.push(vec![along(high.max(a)), along(b)]);
            }
        } else {
            lines.push(vec![start, end]);
        }
        let mut fills = Vec::new();
        let inward = sub(end, start);
        let length = inward[0].hypot(inward[1]);
        let inward = if length > NEGLIGIBLE {
            scaled(inward, 1.0 / length)
        } else {
            u
        };
        for (foot, toward) in [(start, inward), (end, scaled(inward, -1.0))] {
            match style.mark {
                DimensionMark::Tick => {
                    // The same slant at both ends, 45° to the line.
                    let slant = scaled(
                        add(u, n),
                        style.mark_size_mm / 2.0 / std::f64::consts::SQRT_2,
                    );
                    lines.push(vec![sub(foot, slant), add(foot, slant)]);
                }
                DimensionMark::Arrow => {
                    let base = add(foot, scaled(toward, style.mark_size_mm));
                    let half = scaled(n, style.mark_size_mm / 6.0);
                    fills.push([foot, add(base, half), sub(base, half)]);
                }
            }
        }
        let mut drawn = UnderlayText::new(text, middle, style.text_height_mm);
        drawn.face = style.face();
        drawn.rotation_rad = readable_angle(self.angle_deg).to_radians();
        drawn.horizontal = TextHorizontal::Center;
        drawn.vertical = TextVertical::Middle;
        DimensionDrawing {
            lines,
            fills,
            text: drawn,
        }
    }
}

/// One batch, so one Undo step, that draws `dimension` as a new object on the layer named
/// `layer` of the drawing of underlay `id`.
pub fn plan_underlay_dimension(
    snapshot: &Snapshot,
    id: UnderlayId,
    layer: &str,
    dimension: LinearDimension,
) -> Result<CommandBatch, UnderlayObjectError> {
    let underlay = snapshot
        .underlay(id)
        .ok_or(UnderlayObjectError::Plan(UnderlayPlanError::NotFound(id)))?;
    drawable_layer(underlay, layer)?;
    if !dimension.is_valid() {
        return Err(UnderlayObjectError::InvalidDimension);
    }
    let mut edits = underlay.edits.clone();
    edits.added.push(AddedObject::Dimension {
        layer: layer.to_owned(),
        dimension,
    });
    with_edits_on(snapshot, underlay, edits, layer)
}

/// One batch, so one Undo step, that makes the dimension `object` of the drawing of
/// underlay `id`, whose lines as drawn now are `lines`, `dimension`: one of its grips
/// moved. A rotated or aligned dimension read from the drawing is then drawn anew.
pub fn plan_underlay_dimension_edit(
    snapshot: &Snapshot,
    id: UnderlayId,
    lines: &UnderlayLines,
    object: u32,
    dimension: LinearDimension,
) -> Result<CommandBatch, UnderlayObjectError> {
    plan_redimension(
        snapshot,
        id,
        lines,
        object,
        ReadDimension::Linear(dimension),
    )
}

impl super::UnderlayLines {
    /// Object `id` of these lines, drawn now with `edits`, as a linear dimension: as it was
    /// drawn or edited in Kečup, or as the drawing records it, in a style taken from what
    /// its block draws (the height of its text; arrows when it fills any, else ticks) with
    /// the other sizes in Peťo's proportions to that height. `None` for any other object,
    /// and for one whose text Kečup would write otherwise than the drawing does
    /// ([`super::dimension_value`]).
    #[must_use]
    pub fn linear_dimension(&self, edits: &UnderlayEdits, id: u32) -> Option<LinearDimension> {
        self.linear_dimension_with(edits, id, &OnceCell::new())
    }

    pub(super) fn linear_dimension_with(
        &self,
        edits: &UnderlayEdits,
        id: u32,
        children: &Children,
    ) -> Option<LinearDimension> {
        let scale = match self.kept_dimension(edits, id)? {
            KeptDimension::Drawn(AddedObject::Dimension { dimension, .. })
            | KeptDimension::Redimensioned(ReadDimension::Linear(dimension)) => {
                return Some(dimension.clone());
            }
            KeptDimension::Drawn(_) | KeptDimension::Redimensioned(_) => return None,
            KeptDimension::AsRead { scale } => scale,
        };
        let object = self.objects.objects.get(super::index(id))?;
        let mut detail = object.detail.with_plain_override();
        let ObjectDetail::Dimension {
            dimension_type: 0 | 1,
            measurement,
            ..
        } = &mut detail
        else {
            return None;
        };
        // Kept as read, while its points are where it was moved.
        *measurement = measurement.map(|value| value * scale);
        let measured = *measurement;
        let (style, shown) = self.read_dimension_style(id, children);
        let mut read = LinearDimension::from_detail(&detail, style)?;
        let numbers = self.dimension_numbers();
        let own = read.read(scale).with_own(self.own_factor(edits, id));
        read.style = own.style(read.style, &shown, numbers)?;
        // A text given instead of the value does not show that the points were
        // understood; what the drawing says it measures does.
        let agrees = read.read(scale).is_valued()
            || (measured.filter(|value| *value > 0.0))
                .is_none_or(|value| read.style.length_text(value) == read.value_text());
        agrees.then_some(read)
    }
}

/// Takes away the text a dimension is given instead of its value unless it measures the
/// `same` still: it shows its true value again (Peťo #16414 bod 9). A text naming the value by
/// `<>` follows it.
pub(super) fn drop_untrue(text_override: &mut String, same: bool) {
    if !text_override.contains("<>") && !same {
        text_override.clear();
    }
}

/// Whether two lengths between `points` are the same: they are as exact as the coordinates
/// they are worked out from.
pub(super) fn same_length([a, b]: [f64; 2], points: &[[f64; 2]]) -> bool {
    let size = (points.iter().flatten()).fold(0.0_f64, |size, value| size.max(value.abs()));
    same_coordinate_mm(size + a, size + b)
}

/// Whether two points lie apart by more than the rounding of their coordinates.
pub(crate) fn apart(a: [f64; 2], b: [f64; 2]) -> bool {
    let [x, y] = sub(a, b);
    let size = (a.iter().chain(&b)).fold(1.0_f64, |size, value| size.max(value.abs()));
    x.hypot(y) > NEGLIGIBLE * size
}

/// `angle_deg` turned half round when the text along it would read upside down.
pub(super) fn readable_angle(angle_deg: f64) -> f64 {
    let angle = angle_deg.rem_euclid(360.0);
    if angle > 90.0 + NEGLIGIBLE && angle <= 270.0 + NEGLIGIBLE {
        angle - 180.0
    } else {
        angle
    }
}

/// `1` when `n`, across a line at `angle_deg`, points to where its readable text's top is,
/// else `-1`.
pub(super) fn n_readable(angle_deg: f64, n: [f64; 2]) -> f64 {
    let (sin, cos) = readable_angle(angle_deg).to_radians().sin_cos();
    if dot(n, [-sin, cos]) >= 0.0 {
        1.0
    } else {
        -1.0
    }
}

/// About how wide `text` is drawn `height_mm` high: the dimension line leaves this gap.
pub(super) fn estimated_width(text: &str, height_mm: f64) -> f64 {
    let letters = u32::try_from(text.chars().count()).unwrap_or(u32::MAX);
    f64::from(letters) * 0.75 * height_mm
}
