//! How a dimension writes the value it measures: the drawing's unit or detail scale, its
//! decimals and its decimal sign. Read from the text the drawing shows, so a dimension
//! drawn anew keeps the number and its form (R1223og-AN-5), and where its own text does not
//! tell (`3` may stand for `3,00` or `3,000`) from those of the drawing's other dimensions;
//! one whose text tells no such form is not drawn anew at all.

use super::UnderlayLines;
use super::angular_dimension::AngularDimension;
use super::dimension::{DimensionStyle, LinearDimension};
use super::elevation_mark::ElevationMark;
use super::objects::ObjectDetail;
use super::radial_dimension::RadialDimension;
use crate::tolerance::APPROXIMATION;

/// How a length in millimetres is written.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ValueFormat {
    /// What a millimetre measured counts for: 0.001 in a drawing dimensioned in metres,
    /// 0.2 on a detail drawn five times larger.
    pub factor: f64,
    /// Zeros at the end of the decimals are left out: `3,5` for `3,500`.
    pub trims_zeros: bool,
    /// A decimal point in place of a comma.
    pub point: bool,
}

impl Default for ValueFormat {
    /// Millimetres with a decimal comma.
    fn default() -> Self {
        Self {
            factor: 1.0,
            trims_zeros: false,
            point: false,
        }
    }
}

/// The factors a drawing's dimensions are read with, millimetres first, each with the
/// decimals that write a whole millimetre exactly: units of ten, the scales of details and
/// those a sheet is plotted at, in millimetres and metres.
const FACTORS: [(f64, u8); 25] = [
    (1.0, 0),
    (0.1, 1),
    (0.01, 2),
    (0.001, 3),
    (0.5, 1),
    (0.2, 1),
    (0.05, 2),
    (0.02, 2),
    (0.005, 3),
    (0.002, 3),
    (2.0, 0),
    (5.0, 0),
    (10.0, 0),
    (20.0, 0),
    (25.0, 0),
    (50.0, 0),
    (100.0, 0),
    (200.0, 0),
    (250.0, 0),
    (500.0, 0),
    (1000.0, 0),
    (0.025, 3),
    (0.25, 2),
    (2.5, 1),
    (2000.0, 0),
];

/// How many of [`FACTORS`], from the first, are units a drawing is dimensioned in.
const UNITS: usize = 4;

/// What a millimetre counts for in a number a dimension shows: one of [`FACTORS`], or one
/// its drawing names for it ([`super::dimension_factor`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Factor {
    /// The index of it in [`FACTORS`], after all of them one a drawing names.
    rank: usize,
    of: f64,
    /// The decimals that write a whole millimetre.
    whole_mm: u8,
}

impl Factor {
    /// `factor` a drawing names, where it can be one and none of [`FACTORS`] is it.
    pub(super) fn own(factor: f64) -> Option<Self> {
        let apart = |usual: f64| (factor / usual).ln().abs();
        let (usual, whole_mm) = (FACTORS.iter().copied())
            .min_by(|(a, _), (b, _)| apart(*a).total_cmp(&apart(*b)))
            .filter(|_| factor.is_normal() && factor > 0.0)?;
        (apart(usual) > APPROXIMATION).then_some(Self {
            rank: FACTORS.len(),
            of: factor,
            whole_mm,
        })
    }

    /// The first `count` of [`FACTORS`].
    fn usual(count: usize) -> impl Iterator<Item = Self> {
        (0..)
            .zip(FACTORS)
            .take(count)
            .map(|(rank, (of, whole_mm))| Self { rank, of, whole_mm })
    }

    fn unit(self) -> (f64, u8) {
        (self.of, self.whole_mm)
    }
}

/// How far a drawing placed by two picked points may be off the scale it was plotted at, as
/// a share of it.
const PLACED_OFF: f64 = 0.01;

/// The unit, of the first [`UNITS`] of [`FACTORS`] with its decimals, in which numbers that
/// count a millimetre of the lines for `factor` name true lengths in a drawing placed
/// `placed` times larger: metres for 0.1 in one plotted at 1 : 100.
fn true_unit(factor: f64, placed: f64) -> Option<(f64, u8)> {
    (FACTORS[..UNITS].iter().copied())
        .find(|(unit, _)| (factor / placed / unit - 1.0).abs() <= PLACED_OFF)
}

/// How many times larger than the lines the levels `marks` name are, each a rise over its
/// datum in millimetres and the level it shows in metres: 50 for a rise of 63 mm marked
/// 3,150. Only two rises of one such scale tell it, as one alone may start from a datum
/// that is not zero.
fn scale_of_levels(marks: &[[f64; 2]]) -> Option<f64> {
    let written = |metres: f64| ValueFormat::default().write(metres, 3);
    let raised = || marks.iter().filter(|[rise, _]| *rise != 0.0);
    let first = raised().next()?;
    if raised().all(|[rise, _]| (rise - first[0]).abs() <= APPROXIMATION * rise.abs().max(1.0)) {
        return None;
    }
    (FACTORS.iter().map(|(factor, _)| *factor)).find(|factor| {
        raised().all(|[rise, level]| written(rise * factor / 1000.0) == written(*level))
    })
}

impl ValueFormat {
    pub(super) fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// The same in a drawing placed `ratio` times larger: the length of the model is shown,
    /// not that of the line (R1223og-AN-6). One placed as large stays exactly as it is, so a
    /// drawing only turned keeps its plain form.
    #[must_use]
    pub fn scaled(self, ratio: f64) -> Self {
        let same = |value: f64, as_one: f64| {
            if (value - 1.0).abs() <= APPROXIMATION {
                as_one
            } else {
                value
            }
        };
        Self {
            factor: same(self.factor * same(ratio, 1.0), 1.0),
            ..self
        }
    }

    pub(super) fn is_valid(&self) -> bool {
        self.factor.is_finite() && self.factor > 0.0
    }

    /// `value` with `decimals`, in this form; one halfway between two is rounded up, as CAD
    /// programs round it.
    pub(super) fn write(&self, value: f64, decimals: u8) -> String {
        let step = 10_f64.powi(i32::from(decimals));
        let rounded = (value * step + 0.5 + APPROXIMATION).floor() / step;
        let mut text = format!("{:.*}", usize::from(decimals), rounded);
        if self.trims_zeros && text.contains('.') {
            text.truncate(text.trim_end_matches('0').trim_end_matches('.').len());
        }
        if self.point {
            text
        } else {
            text.replace('.', ",")
        }
    }
}

impl DimensionStyle {
    /// `length_mm` as a dimension of this style writes it.
    pub(super) fn length_text(&self, length_mm: f64) -> String {
        self.value
            .write(length_mm * self.value.factor, self.decimals)
    }

    /// `degrees` as a dimension of this style writes them.
    pub(super) fn angle_text(&self, degrees: f64) -> String {
        self.value.write(degrees, self.decimals)
    }
}

/// How the dimensions of a drawing that show one factor write their numbers.
#[derive(Clone, Copy, Debug)]
struct Form {
    factor: Factor,
    count: usize,
    /// The most decimals shown.
    most: u8,
    /// The fewest shown of a value they write exactly; one rounded to fewer than the rest
    /// is written otherwise, not without its zeros.
    least: Option<u8>,
    /// A number ends in a decimal zero: zeros are written.
    keeps_zeros: bool,
    /// A number was rounded to its decimals.
    rounds: bool,
    commas: usize,
    points: usize,
}

/// One number a dimension shows, read as the value it measures.
#[derive(Clone, Copy, Debug)]
pub(super) struct Seen {
    pub(super) factor: Factor,
    decimals: u8,
    /// It is the value, not the value rounded.
    exact: bool,
    ends_in_zero: bool,
    /// Its decimal sign is a point; `None` without decimals.
    point: Option<bool>,
}

impl Seen {
    /// `digits` read as `value` by the first of `factors` that writes it so.
    pub(super) fn of(
        value: f64,
        digits: &str,
        mut factors: impl Iterator<Item = Factor>,
    ) -> Option<Self> {
        let (whole, part) = digits.split_once([',', '.']).unwrap_or((digits, ""));
        let decimals = (0..=u8::MAX).nth(part.len())?;
        let shown = (whole.chars().chain(part.chars())).try_fold(0.0, |sum, digit| {
            Some(sum * 10.0 + f64::from(digit.to_digit(10)?))
        })? / 10_f64.powi(i32::from(decimals));
        let point = (!part.is_empty()).then(|| digits.contains('.'));
        let factor = factors.find(|factor| {
            let format = ValueFormat {
                factor: factor.of,
                trims_zeros: false,
                point: point.unwrap_or(false),
            };
            shown > 0.0 && format.write(value * factor.of, decimals) == digits
        })?;
        Some(Self {
            factor,
            decimals,
            exact: (value * factor.of - shown).abs() <= APPROXIMATION * shown.max(1.0),
            ends_in_zero: part.ends_with('0'),
            point,
        })
    }
}

impl Form {
    fn of(seen: &Seen) -> Self {
        Self {
            factor: seen.factor,
            count: 1,
            most: seen.decimals,
            least: seen.exact.then_some(seen.decimals),
            keeps_zeros: seen.ends_in_zero,
            rounds: !seen.exact,
            commas: usize::from(seen.point == Some(false)),
            points: usize::from(seen.point == Some(true)),
        }
    }

    fn add(&mut self, seen: &Seen) {
        let other = Self::of(seen);
        self.count += other.count;
        self.most = self.most.max(other.most);
        self.least = (self.least.iter().chain(&other.least)).min().copied();
        self.keeps_zeros |= other.keeps_zeros;
        self.rounds |= other.rounds;
        self.commas += other.commas;
        self.points += other.points;
    }

    /// `style` writing numbers in this form, as most that have it do.
    fn style_of_most(&self, style: DimensionStyle) -> DimensionStyle {
        self.new_style(self.factor.unit(), style)
    }

    /// The same for a new dimension that counts a millimetre for `factor` and writes a
    /// whole one with `whole_mm` decimals.
    fn new_style(&self, (factor, whole_mm): (f64, u8), style: DimensionStyle) -> DimensionStyle {
        let seen = Seen {
            factor: self.factor,
            decimals: self.most,
            exact: false,
            ends_in_zero: false,
            point: None,
        };
        self.written(&seen, (factor, whole_mm), style)
    }

    /// `style` writing numbers in this form, as one that shows `seen` does.
    fn style(&self, seen: &Seen, style: DimensionStyle) -> DimensionStyle {
        self.written(seen, self.factor.unit(), style)
    }

    fn written(
        &self,
        seen: &Seen,
        (factor, whole_mm): (f64, u8),
        style: DimensionStyle,
    ) -> DimensionStyle {
        let fewer = |decimals: u8| self.least.is_some_and(|least| least < decimals);
        let (decimals, trims_zeros) = if self.keeps_zeros {
            // One of fewer decimals beside them leaves its zeros out itself.
            let short = seen.exact && seen.decimals < self.most;
            (if short { self.most } else { seen.decimals }, short)
        } else if self.rounds {
            (self.most, fewer(self.most))
        } else {
            // Every number is exact and none ends in zero: zeros may be left out, and the
            // next value is written to the millimetre.
            let decimals = self.most.max(whole_mm);
            (decimals, fewer(decimals))
        };
        DimensionStyle {
            decimals,
            value: ValueFormat {
                factor,
                trims_zeros,
                point: seen.point.unwrap_or(self.points > self.commas),
            },
            ..style
        }
    }
}

/// How the dimensions of a drawing as read write their numbers.
#[derive(Clone, Debug, Default)]
pub(super) struct Numbers {
    /// One [`Form`] for each factor the lengths show.
    lengths: Vec<Form>,
    /// One, or none when no angle tells it.
    angles: Vec<Form>,
    /// What the levels of its elevation marks count a millimetre of the lines for, where
    /// they tell ([`scale_of_levels`]).
    pub(super) levels: Option<f64>,
}

fn add(forms: &mut Vec<Form>, seen: &Seen) {
    match forms.iter_mut().find(|form| form.factor == seen.factor) {
        Some(form) => form.add(seen),
        None => forms.push(Form::of(seen)),
    }
}

impl Numbers {
    fn of_kind(&self, angle: bool) -> &[Form] {
        if angle { &self.angles } else { &self.lengths }
    }

    /// The form most of the lengths, or of the angles, have.
    fn main(&self, angle: bool) -> Option<&Form> {
        (self.of_kind(angle).iter())
            .max_by_key(|form| (form.count, std::cmp::Reverse(form.factor.rank)))
    }

    /// The form of the lengths most of the drawing's have that are in one of the units a
    /// drawing is dimensioned in, and that unit where they are true lengths in the drawing
    /// placed `placed` times larger: one plotted to scale, or read without its unit.
    fn main_unit(&self, placed: f64) -> Option<(&Form, Option<(f64, u8)>)> {
        (self.lengths.iter())
            .map(|form| (form, true_unit(form.factor.of, placed)))
            .filter(|(form, unit)| unit.is_some() || form.factor.rank < UNITS)
            .max_by_key(|(form, unit)| {
                let first = std::cmp::Reverse(form.factor.rank);
                (form.count, unit.is_some(), first)
            })
    }

    /// Whether the lengths most of the drawing's dimensions show are those of the model once
    /// it is placed `placed` times larger, not those of its lines.
    pub(super) fn are_true_at(&self, placed: f64) -> bool {
        self.main_unit(placed)
            .is_some_and(|(_, unit)| unit.is_some())
    }

    /// `style` writing angles as most of the drawing's do, or lengths of the model, of which
    /// a millimetre of the lines spans `placed`, in the unit and form most of the drawing's
    /// have, a detail's scale never taken over; in its own form when none tells.
    pub(super) fn new_style(
        &self,
        angle: bool,
        placed: f64,
        style: DimensionStyle,
    ) -> DimensionStyle {
        let form = if angle {
            self.angles.first().map(|form| form.style_of_most(style))
        } else {
            self.main_unit(placed).map(|(form, unit)| {
                let (unit, whole_mm) = unit.unwrap_or(form.factor.unit());
                form.new_style((unit, whole_mm), style)
            })
        };
        let mut new = form.unwrap_or(style);
        // Degrees are the same however large the drawing is placed.
        if !angle {
            new.value = new.value.scaled(placed);
        }
        new
    }

    /// The forms the dimensions of `lines`, as read, show: of those that show their value,
    /// or of the lengths given it as a text when none does and most given a number are
    /// given the value in one unit.
    pub(super) fn of(lines: &UnderlayLines) -> Self {
        let children = lines.children_index();
        let (mut valued, mut typed) = (Self::default(), Vec::new());
        let mut typed_numbers = 0;
        let mut levels = Vec::new();
        for (id, object) in (0_u32..).zip(&lines.objects.objects) {
            if object.removed || !matches!(object.detail, ObjectDetail::Dimension { .. }) {
                continue;
            }
            let style = DimensionStyle::default();
            if let Some(mark) = ElevationMark::from_detail(&object.detail, style) {
                levels.push([mark.rise_mm(), mark.level_m()]);
                continue;
            }
            let shown = lines.dimension_texts(id, &children).0;
            let detail = object.detail.with_plain_override();
            let linear = LinearDimension::from_detail(&detail, style);
            let radial = RadialDimension::from_detail(&detail, style);
            let angular = AngularDimension::from_detail(&detail, style);
            let read = match (&linear, &radial, &angular) {
                (Some(linear), ..) => linear.read(1.0),
                (_, Some(radial), _) => radial.read(1.0),
                (.., Some(angular)) => angular.read(),
                _ => continue,
            }
            .with_own(lines.read_factor(id));
            let [shown] = &shown[..] else {
                continue;
            };
            let Some(digits) = read.digits(shown) else {
                continue;
            };
            if read.is_valued() {
                if let Some(seen) = Seen::of(read.value, &digits, read.factors()) {
                    let forms = if read.angle {
                        &mut valued.angles
                    } else {
                        &mut valued.lengths
                    };
                    add(forms, &seen);
                }
            } else if !read.angle && digits.contains(|c: char| c.is_ascii_digit()) {
                typed_numbers += 1;
                if let Some(seen) = Seen::of(read.value, &digits, Factor::usual(UNITS)) {
                    add(&mut typed, &seen);
                }
            }
        }
        if valued.lengths.is_empty() {
            typed.retain(|form| 2 * form.count > typed_numbers);
            valued.lengths = typed;
        }
        valued.levels = scale_of_levels(&levels);
        valued
    }
}

/// What a dimension of a drawing measures and the signs written around its value.
pub(super) struct Read<'a> {
    /// The text it is given instead of its value, `<>` standing for the value.
    pub(super) text_override: &'a str,
    pub(super) before: &'a str,
    pub(super) after: &'a str,
    /// In millimetres, or degrees.
    pub(super) value: f64,
    pub(super) angle: bool,
    /// The factor its drawing names for it, where that is unusual.
    pub(super) own_factor: Option<f64>,
}

impl Read<'_> {
    pub(super) fn with_own(self, own_factor: Option<f64>) -> Self {
        Self { own_factor, ..self }
    }

    /// Whether it shows its value, not a text given instead.
    pub(super) fn is_valued(&self) -> bool {
        self.text_override.is_empty() || self.text_override.contains("<>")
    }

    /// The factors it may show its value times, the one its drawing names first: an angle is
    /// in degrees.
    pub(super) fn factors(&self) -> impl Iterator<Item = Factor> + use<> {
        let own = self.own_factor.filter(|_| !self.angle);
        let usual = if self.angle { 1 } else { FACTORS.len() };
        own.and_then(Factor::own)
            .into_iter()
            .chain(Factor::usual(usual))
    }

    /// `style` writing the value as the texts `shown` do, all the drawing draws of the
    /// dimension, and otherwise as the other dimensions of the drawing, `numbers`; `None`
    /// when they show what no style writes: another value, a tolerance, a prefix, digits
    /// set apart. With no text shown it is written as the others alone.
    pub(super) fn style(
        &self,
        style: DimensionStyle,
        shown: &[String],
        numbers: &Numbers,
    ) -> Option<DimensionStyle> {
        let shown = match shown {
            [] => None,
            [shown] => Some(shown.trim()).filter(|shown| !shown.is_empty()),
            _ => return None,
        };
        let digits = shown.and_then(|shown| self.digits(shown));
        if shown.is_none() || !self.is_valued() {
            if shown.is_some_and(|shown| !same(self.text_override.trim(), shown)) {
                return None;
            }
            // What it is given is shown, whatever number it is: its value, once shown, is
            // written as the other dimensions of the drawing write theirs.
            let Some(form) = numbers.main(self.angle) else {
                return Some(style);
            };
            let own = digits
                .and_then(|digits| Seen::of(self.value, &digits, self.factors()))
                .filter(|seen| seen.factor == form.factor);
            return Some(match own {
                Some(seen) => form.style(&seen, style),
                None => form.style_of_most(style),
            });
        }
        let digits = digits?;
        let seen = Seen::of(self.value, &digits, self.factors())?;
        let shared = (numbers.of_kind(self.angle).iter()).find(|form| form.factor == seen.factor);
        let written = shared.map(|form| form.style(&seen, style));
        // One rounded to a number of fewer decimals may be the only one that shows zeros
        // are left out (`7` for 7.04 beside `4,4`).
        let trimmed =
            (shared.zip(written).filter(|(form, _)| !form.keeps_zeros)).map(|(form, mut style)| {
                style.decimals = form.most;
                style.value.trims_zeros = true;
                style
            });
        // One written otherwise than the rest keeps its own form.
        let own = Form::of(&seen).style(&seen, style);
        ([written, trimmed, Some(own)].into_iter().flatten()).find(|read| {
            let value = self.value * read.value.factor;
            read.value.write(value, read.decimals) == digits && read.is_valid()
        })
    }

    /// The number in the text `shown`, without the signs and the given text around it.
    pub(super) fn digits(&self, shown: &str) -> Option<String> {
        let (first, last) = self.text_override.split_once("<>").unwrap_or(("", ""));
        let [first, last, before, after] =
            [first.trim_start(), last.trim_end(), self.before, self.after].map(plain);
        plain(shown.trim())
            .strip_prefix(&first)?
            .strip_suffix(&last)?
            .strip_prefix(&before)?
            .strip_suffix(&after)
            .map(str::to_owned)
    }
}

/// `text` with the one diameter sign Kečup writes.
fn plain(text: &str) -> String {
    text.replace(['⌀', '∅', 'ø'], "Ø")
}

fn same(a: &str, b: &str) -> bool {
    plain(a) == plain(b)
}
