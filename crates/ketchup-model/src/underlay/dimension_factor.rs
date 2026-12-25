//! The factor a drawing names for a dimension of its own (`DIMLFAC` of its override), kept
//! where no usual unit or scale is it ([`super::dimension_value`]): the text alone tells
//! 49.87 from 50 too poorly to write another length by it. Kečup writes one for a drawing
//! placed by two points picked a little off, or plotted to a scale of its own.

use std::collections::BTreeMap;

use super::dimension::{DimensionStyle, LinearDimension};
use super::dimension_value::{Factor, Read, Seen};
use super::edits::UnderlayEdits;
use super::elevation_mark::ElevationMark;
use super::objects::{ObjectDetail, UnderlayObjects};
use super::radial_dimension::RadialDimension;
use super::{Reader, UnderlayLines, UnderlayLinesError, push_count};

/// What a millimetre counts for in the dimensions as read, by their object.
pub(super) type DimensionFactors = BTreeMap<u32, f64>;

impl UnderlayLines {
    /// Keeps the factors the drawing `named` for its dimensions, of those whose number is
    /// written by one no usual unit or scale is.
    pub(crate) fn set_dimension_factors(&mut self, mut named: BTreeMap<u32, f64>) {
        named.retain(|_, factor| Factor::own(*factor).is_some());
        if !named.is_empty() {
            let children = self.children_index();
            named.retain(|id, factor| self.is_written_by(*id, *factor, &children));
        }
        self.dimension_factors = named;
    }

    fn is_written_by(&self, id: u32, factor: f64, children: &[Vec<u32>]) -> bool {
        let Some(object) = self.objects.objects.get(super::index(id)) else {
            return false;
        };
        let detail = object.detail.with_plain_override();
        let style = DimensionStyle::default();
        if ElevationMark::from_detail(&detail, style).is_some() {
            return true;
        }
        let shown = self.dimension_texts(id, children).0;
        let [shown] = &shown[..] else {
            return false;
        };
        let by_it = |read: Read<'_>| {
            let read = read.with_own(Some(factor));
            read.is_valued()
                && (read.digits(shown))
                    .and_then(|digits| Seen::of(read.value, &digits, read.factors()))
                    .is_some_and(|seen| Some(seen.factor) == Factor::own(factor))
        };
        (LinearDimension::from_detail(&detail, style)).is_some_and(|linear| by_it(linear.read(1.0)))
            || (RadialDimension::from_detail(&detail, style))
                .is_some_and(|radial| by_it(radial.read(1.0)))
    }

    /// The factor the drawing names for its dimension `id`, or for the one `id` is a copy of,
    /// where it is unusual.
    pub(super) fn own_factor(&self, edits: &UnderlayEdits, id: u32) -> Option<f64> {
        let of = match self.objects.objects.get(super::index(id))?.added_by {
            Some(added_by) => edits.added.get(super::index(added_by))?.copy_of()?,
            None => id,
        };
        self.read_factor(of)
    }

    /// The factor the drawing names for its dimension `id` as read, where it is unusual.
    pub(super) fn read_factor(&self, id: u32) -> Option<f64> {
        self.dimension_factors.get(&id).copied()
    }
}

pub(super) fn encode(factors: &DimensionFactors, bytes: &mut Vec<u8>) {
    push_count(bytes, factors.len());
    for (id, factor) in factors {
        bytes.extend_from_slice(&id.to_le_bytes());
        bytes.extend_from_slice(&factor.to_le_bytes());
    }
}

/// At least one, each of a dimension of `objects`.
pub(super) fn decode(
    reader: &mut Reader<'_>,
    objects: &UnderlayObjects,
) -> Result<DimensionFactors, UnderlayLinesError> {
    let mut factors = DimensionFactors::new();
    let count = reader.count()?;
    if count == 0 || count > objects.objects.len() {
        return Err(UnderlayLinesError::InvalidObject);
    }
    for _ in 0..count {
        let at = reader.count()?;
        let [factor] = reader.curve_values::<1>()?;
        let measures = (objects.objects.get(at))
            .is_some_and(|object| matches!(object.detail, ObjectDetail::Dimension { .. }));
        let id = u32::try_from(at)
            .ok()
            .filter(|_| measures && Factor::own(factor).is_some())
            .ok_or(UnderlayLinesError::InvalidObject)?;
        if factors.insert(id, factor).is_some() {
            return Err(UnderlayLinesError::InvalidObject);
        }
    }
    Ok(factors)
}
