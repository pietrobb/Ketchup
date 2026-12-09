//! The color, linetype and lineweight an object of an underlay's drawing is drawn with,
//! told as a drawing names them: what the Properties card shows of an object not changed
//! in Kečup, and what the brush gives from one (capability review 2026-12-09, run 1450).
//! The lines keep what the drawing resolved, not where it came from: an object ByLayer
//! tells its layer's value.

use super::UnderlayLines;
use super::colors::ObjectColor;
use super::linetypes::{CONTINUOUS, Linetype};
use super::object_query::ObjectIndex;
use super::style::LineStyle;
use crate::tolerance::ROUNDING;

/// How an object is drawn, as a drawing names it.
#[derive(Clone, Debug, PartialEq)]
pub struct DrawnStyle {
    /// The first index drawn in its color, else its sRGB; the foreground is index 7.
    pub color: ObjectColor,
    /// The linetype whose pattern it is drawn with at linetype scale 1, [`CONTINUOUS`]
    /// without dashes; `None` for a pattern none of the linetypes known draws so.
    pub linetype: Option<String>,
    /// In hundredths of a millimetre.
    pub weight: i16,
}

impl DrawnStyle {
    /// `style` told by name, a pattern by one of `known` drawn at `unit_mm` a pattern unit.
    #[must_use]
    pub fn of<'a>(
        style: &LineStyle,
        unit_mm: f64,
        mut known: impl Iterator<Item = (&'a str, &'a Linetype)>,
    ) -> Self {
        let color = style.color.map_or(ObjectColor::Index(7), |rgb| {
            (1..=255u8)
                .find(|aci| crate::import::dxf::style::aci_rgb(*aci) == Some(rgb))
                .map_or(ObjectColor::True(rgb), ObjectColor::Index)
        });
        let linetype = if style.is_dashed() {
            known
                .find(|(_, linetype)| {
                    linetype.pattern.len() == style.pattern_mm.len()
                        && (linetype.pattern.iter().zip(&style.pattern_mm)).all(|(units, mm)| {
                            (units * unit_mm - mm).abs() <= ROUNDING * mm.abs().max(1.0)
                        })
                })
                .map(|(name, _)| name.to_owned())
        } else {
            Some(CONTINUOUS.to_owned())
        };
        Self {
            color,
            linetype,
            weight: i16::try_from(style.weight_hmm).unwrap_or(i16::MAX),
        }
    }
}

/// How object `id` of `index`, built on `lines`, is drawn: as the polylines it draws
/// itself, `None` when it draws none or they are drawn differently.
#[must_use]
pub fn drawn_style<'a>(
    lines: &UnderlayLines,
    index: &ObjectIndex<'_>,
    id: u32,
    known: impl Iterator<Item = (&'a str, &'a Linetype)>,
) -> Option<DrawnStyle> {
    let mut styles = index.own_polyline_styles(id).into_iter();
    let first = lines.style(styles.next()?);
    styles
        .all(|style| lines.style(style) == first)
        .then(|| DrawnStyle::of(first, lines.pattern_unit_mm(), known))
}
