//! How a dimension writes the value it measures: the drawing's unit or detail scale, its
//! decimals and its decimal sign. Read from the text the drawing shows, so a dimension
//! drawn anew keeps the number and its form (R1223og-AN-5); one whose text tells no such
//! form is not drawn anew at all.

use super::dimension::DimensionStyle;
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
/// decimals that write a whole millimetre exactly: units of ten and the scales of details.
const FACTORS: [(f64, u8); 13] = [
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
];

impl ValueFormat {
    pub(super) fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub(super) fn is_valid(&self) -> bool {
        self.factor.is_finite() && self.factor > 0.0
    }

    /// `value` with `decimals`, in this form.
    fn write(&self, value: f64, decimals: u8) -> String {
        let mut text = format!("{:.*}", usize::from(decimals), value);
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

/// What a dimension of a drawing measures and the signs written around its value.
pub(super) struct Read<'a> {
    /// The text it is given instead of its value, `<>` standing for the value.
    pub(super) text_override: &'a str,
    pub(super) before: &'a str,
    pub(super) after: &'a str,
    /// In millimetres, or degrees.
    pub(super) value: f64,
    pub(super) angle: bool,
}

impl Read<'_> {
    /// `style` writing the value as the texts `shown` do, all the drawing draws of the
    /// dimension; `None` when they show what no style writes: another value, a tolerance,
    /// a prefix, digits set apart. With no text shown there is no number to keep.
    pub(super) fn style(&self, style: DimensionStyle, shown: &[String]) -> Option<DimensionStyle> {
        let shown = match shown {
            [] => return Some(style),
            [shown] => shown.trim(),
            _ => return None,
        };
        let valued = self.text_override.is_empty() || self.text_override.contains("<>");
        if !valued {
            // What it is given is shown; a value beside it would only show once it goes.
            return same(self.text_override.trim(), shown)
                .then(|| self.reading(style, shown).unwrap_or(style));
        }
        let (first, last) = self.text_override.split_once("<>").unwrap_or_default();
        let number = plain(shown)
            .strip_prefix(&plain(first.trim_start()))?
            .strip_suffix(&plain(last.trim_end()))?
            .to_owned();
        self.reading(style, &number)
    }

    /// `style` writing the value as `number`, with the signs around it.
    fn reading(&self, style: DimensionStyle, number: &str) -> Option<DimensionStyle> {
        let number = plain(number);
        let digits = number
            .strip_prefix(&plain(self.before))?
            .strip_suffix(&plain(self.after))?;
        let (whole, part) = digits.split_once([',', '.']).unwrap_or((digits, ""));
        let decimals = u8::try_from(part.len()).ok()?;
        let shown = format!("{whole}.{part}0").parse::<f64>().ok()?;
        let factors = if self.angle { &FACTORS[..1] } else { &FACTORS };
        factors.iter().find_map(|&(factor, whole_mm)| {
            let value = self.value * factor;
            let exact = (value - shown).abs() <= APPROXIMATION * shown.max(1.0);
            // A value a whole number of these decimals writes exactly may have had zeros
            // left out: the next one is written to the millimetre.
            let trims_zeros = exact && whole_mm > decimals && !part.ends_with('0');
            let read = DimensionStyle {
                decimals: if trims_zeros { whole_mm } else { decimals },
                value: ValueFormat {
                    factor,
                    trims_zeros,
                    point: digits.contains('.'),
                },
                ..style
            };
            let written = read.value.write(value, read.decimals);
            (shown > 0.0 && written == digits && read.is_valid()).then_some(read)
        })
    }
}

/// `text` with the one diameter sign Kečup writes.
fn plain(text: &str) -> String {
    text.replace(['⌀', '∅', 'ø'], "Ø")
}

fn same(a: &str, b: &str) -> bool {
    plain(a) == plain(b)
}
