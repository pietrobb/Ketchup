//! Colors given in Kečup to the lines, arcs, circles and polylines of an underlay's drawing
//! (Peťo 2026-12-08, bod 8): kept in [`UnderlayEdits::colored_objects`] as AutoCAD names
//! them, drawn in them, and written back as their groups 62 and 420. Texts, dimensions,
//! fills and inserts keep theirs.
//!
//! ByLayer is written as such; drawn, an object set ByLayer takes its layer's color
//! ([`super::by_layer`]), or keeps the one it was read with where the lines do not keep
//! the layers' (a blob before version 11).

use std::collections::BTreeMap;

use super::edits::{UnderlayObjectError, top_level, with_edits};
use super::style::LineStyle;
use super::weights::takes_lineweight;
use super::{UnderlayId, UnderlayLines, UnderlayPlanError};
use crate::document::{CommandBatch, Snapshot};

/// A color an object is given, as a drawing names it.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum ObjectColor {
    /// The color of the object's layer: group 62 `256`.
    ByLayer,
    /// AutoCAD Color Index 1 to 255: group 62; 7 is the foreground, black or white with the
    /// background.
    Index(u8),
    /// sRGB: group 420, with the nearest index in 62 for a program that reads no 420.
    True([u8; 3]),
}

/// The indexes offered to choose from: AutoCAD's nine standard colors.
pub const OFFERED_INDEXES: [u8; 9] = [1, 2, 3, 4, 5, 6, 7, 8, 9];

impl ObjectColor {
    /// Whether a drawing can hold it: an index 1 to 255.
    #[must_use]
    pub fn is_valid(self) -> bool {
        !matches!(self, Self::Index(0))
    }

    /// The sRGB color it is drawn in: `Some(None)` for the foreground, `None` for ByLayer,
    /// which keeps the color the object has.
    #[must_use]
    pub fn drawn(self) -> Option<Option<[u8; 3]>> {
        match self {
            Self::ByLayer => None,
            Self::Index(aci) => Some(crate::import::dxf::style::aci_rgb(aci)),
            Self::True(rgb) => Some(Some(rgb)),
        }
    }

    /// Its group 62: `256` for ByLayer; for a true color, the index nearest it.
    #[must_use]
    pub fn index(self) -> i16 {
        match self {
            Self::ByLayer => 256,
            Self::Index(aci) => i16::from(aci),
            Self::True(rgb) => i16::from(nearest_index(rgb)),
        }
    }
}

/// The index 1 to 255 whose color is nearest `rgb`; 7 for black or white, which the
/// foreground is drawn in.
#[must_use]
pub fn nearest_index(rgb: [u8; 3]) -> u8 {
    if rgb == [0, 0, 0] || rgb == [255, 255, 255] {
        return 7;
    }
    let distance = |other: [u8; 3]| {
        rgb.iter()
            .zip(other)
            .map(|(a, b)| (i32::from(*a) - i32::from(b)).pow(2))
            .sum::<i32>()
    };
    (1..=255u8)
        .filter_map(|aci| Some((aci, crate::import::dxf::style::aci_rgb(aci)?)))
        .min_by_key(|(_, color)| distance(*color))
        .map_or(7, |(aci, _)| aci)
}

/// One batch, so one Undo step, that gives the top-level objects `ids` of the drawing of
/// underlay `id`, whose lines as drawn now are `lines`, the color `color`. Those that take
/// none here (texts, dimensions, fills, inserts) are passed over; refused when none of
/// them takes one, or for an index a drawing cannot hold.
pub fn plan_underlay_color(
    snapshot: &Snapshot,
    id: UnderlayId,
    lines: &UnderlayLines,
    ids: &[u32],
    color: ObjectColor,
) -> Result<CommandBatch, UnderlayObjectError> {
    let underlay = snapshot
        .underlay(id)
        .ok_or(UnderlayObjectError::Plan(UnderlayPlanError::NotFound(id)))?;
    let objects = &lines.objects().objects;
    if objects.is_empty() {
        return Err(UnderlayObjectError::NoObjects);
    }
    if ids.is_empty() {
        return Err(UnderlayObjectError::Empty);
    }
    if !color.is_valid() {
        return Err(UnderlayObjectError::InvalidColor);
    }
    let mut edits = underlay.edits.clone();
    let mut colored = false;
    for object_id in ids {
        if takes_lineweight(top_level(objects, *object_id)?) {
            edits.colored_objects.insert(*object_id, color);
            colored = true;
        }
    }
    if !colored {
        return Err(UnderlayObjectError::NoLineToColor);
    }
    Ok(with_edits(underlay, edits))
}

impl UnderlayLines {
    /// Draws each object of `colors` not taken out, and all it placed, in its color; one
    /// set ByLayer keeps its own.
    pub(super) fn recolored(&mut self, colors: &BTreeMap<u32, ObjectColor>) {
        self.restyled(
            |id| colors.get(&id).and_then(|color| color.drawn()),
            |style, color| LineStyle {
                color,
                ..style.clone()
            },
        );
    }
}
