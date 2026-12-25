//! Elevation marks of a drawing as live objects (Peťo Brieda 2026-12-08, bod 9): the
//! triangle a section or elevation marks a level with, its tip on the level, a baseline over it
//! and on it the level in metres from a datum, `±0,000`, `+3,150` or `-0,450`. The level is
//! measured up the drawing from the datum point, so it follows the mark when that is moved
//! alone; moved with other objects of the drawing, a section to another place on the sheet,
//! it takes its datum along and keeps its level.
//! It is written as an ordinate dimension measuring Y from the datum (DXF type 6).

use super::dimension::{DimensionDrawing, DimensionMark, DimensionStyle, estimated_width};
use super::dimension_value::ValueFormat;
use super::drawn::AddedObject;
use super::edits::{
    UnderlayEdits, UnderlayObjectError, drawable_layer, top_level, with_edits, with_edits_on,
};
use super::objects::{Affine, ObjectDetail, UnderlayObject, apply};
use super::read_dimension::ReadDimension;
use super::text::{TextHorizontal, TextVertical, UnderlayText};
use super::{UnderlayId, UnderlayLines, UnderlayPlanError};
use crate::document::{CommandBatch, Snapshot};
use crate::tolerance::{ACCUMULATED_ROUNDING, ROUNDING};

/// An elevation mark of the level through `point_mm`.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ElevationMark {
    /// The level marked: the tip of the triangle.
    pub point_mm: [f64; 2],
    /// A point of the datum level, whose level is `datum_level_m`.
    pub datum_mm: [f64; 2],
    /// The level of the datum in metres, `0` for `±0,000`.
    pub datum_level_m: f64,
    /// How far right of the tip the middle of its text lies, less than nothing to the left.
    pub text_offset_mm: f64,
    /// The text it is given instead of its value, empty for none; `<>` in it stands for
    /// the value.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text_override: String,
    pub style: DimensionStyle,
}

/// One of the grips of an elevation mark.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ElevationGrip {
    /// The tip: moved, the mark measures the level there.
    Point,
    /// The text: it slides along its baseline, left or right of the tip.
    Text,
}

impl ElevationGrip {
    pub const ALL: [Self; 2] = [Self::Point, Self::Text];
}

impl ElevationMark {
    /// A mark of the level through `point_mm` measured from `datum_mm` at `datum_level_m`,
    /// its text over `text_mm` (only how far left or right counts).
    #[must_use]
    pub fn new(
        point_mm: [f64; 2],
        datum_mm: [f64; 2],
        datum_level_m: f64,
        text_mm: [f64; 2],
        style: DimensionStyle,
    ) -> Self {
        Self {
            point_mm,
            datum_mm,
            datum_level_m,
            text_offset_mm: text_mm[0] - point_mm[0],
            text_override: String::new(),
            style,
        }
    }

    /// A mark of the level through `point_mm` as [`Self::new`] makes it, its text right of
    /// its triangle.
    #[must_use]
    pub fn beside(
        point_mm: [f64; 2],
        datum_mm: [f64; 2],
        datum_level_m: f64,
        style: DimensionStyle,
    ) -> Self {
        let mut mark = Self::new(point_mm, datum_mm, datum_level_m, point_mm, style);
        let half_text = estimated_width(&mark.text(), mark.style.text_height_mm) / 2.0;
        mark.text_offset_mm = mark.height() / 3.0_f64.sqrt() + mark.style.text_gap_mm + half_text;
        mark
    }

    /// How far above the datum the level lies, in millimetres of the drawing's lines.
    #[must_use]
    pub fn rise_mm(&self) -> f64 {
        self.point_mm[1] - self.datum_mm[1]
    }

    /// The level it marks in metres.
    #[must_use]
    pub fn level_m(&self) -> f64 {
        self.datum_level_m + self.rise_mm() * self.style.value.factor / 1000.0
    }

    /// The same level with a millimetre of the lines counted for `scale` once it moves.
    fn counted(mut self, scale: f64) -> Self {
        let level_m = self.level_m();
        self.style.value.factor = scale;
        self.datum_level_m = level_m - self.rise_mm() * scale / 1000.0;
        self
    }

    /// Whether its numbers are finite and its style sound.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        let finite = |point: [f64; 2]| point.iter().all(|value| value.is_finite());
        finite(self.point_mm)
            && finite(self.datum_mm)
            && self.datum_level_m.is_finite()
            && self.text_offset_mm.is_finite()
            && self.style.is_valid()
    }

    /// The text it shows: the level in metres to the millimetre with a decimal comma and
    /// its sign, `±0,000` at the datum's zero, or its own text with `<>` standing for that.
    #[must_use]
    pub fn text(&self) -> String {
        let level = self.level_m();
        let metres = ValueFormat::default().write(level.abs(), 3);
        let sign = match metres.as_str() {
            "0,000" => '±',
            _ if level < 0.0 => '-',
            _ => '+',
        };
        let value = format!("{sign}{metres}");
        if self.text_override.is_empty() {
            value
        } else {
            self.text_override.replace("<>", &value)
        }
    }

    /// How high its triangle is: as its text.
    fn height(&self) -> f64 {
        self.style.text_height_mm
    }

    /// Where its baseline runs: its height above the tip.
    fn baseline_y(&self) -> f64 {
        self.point_mm[1] + self.height()
    }

    /// The point of the baseline under the middle of its text.
    fn text_foot(&self) -> [f64; 2] {
        [self.point_mm[0] + self.text_offset_mm, self.baseline_y()]
    }

    /// The middle of its text, over its baseline.
    #[must_use]
    pub fn text_middle(&self) -> [f64; 2] {
        let [x, y] = self.text_foot();
        [
            x,
            y + self.style.text_gap_mm + self.style.text_height_mm / 2.0,
        ]
    }

    /// Where `grip` is.
    #[must_use]
    pub fn grip(&self, grip: ElevationGrip) -> [f64; 2] {
        match grip {
            ElevationGrip::Point => self.point_mm,
            ElevationGrip::Text => self.text_foot(),
        }
    }

    /// The same with `grip` dragged to `to`.
    #[must_use]
    pub fn with_grip_at(&self, grip: ElevationGrip, to: [f64; 2]) -> Self {
        let mut moved = self.clone();
        match grip {
            ElevationGrip::Point => moved.point_mm = to,
            ElevationGrip::Text => moved.text_offset_mm = to[0] - self.point_mm[0],
        }
        moved
    }

    /// The same moved by `map` to another level of the drawing, which stays: it marks that
    /// level then, from the datum where it was. None when `map` turns or scales, or moves
    /// along the level only.
    #[must_use]
    pub fn moved_alone(&self, map: &Affine) -> Option<Self> {
        let [[a, b, _], [c, d, up]] = *map;
        let turned = [a - 1.0, b, c, d - 1.0];
        let moves = turned.iter().all(|value| value.abs() <= ROUNDING);
        (moves && up.abs() > ACCUMULATED_ROUNDING)
            .then(|| self.with_grip_at(ElevationGrip::Point, apply(map, self.point_mm)))
    }

    /// The same mapped by `map`, a similarity: its points mapped, its sizes scaled.
    #[must_use]
    pub fn transformed(&self, map: &Affine) -> Self {
        let scale = (map[0][0] * map[1][1] - map[0][1] * map[1][0]).abs().sqrt();
        let point_mm = apply(map, self.point_mm);
        let style = &self.style;
        Self {
            point_mm,
            datum_mm: apply(map, self.datum_mm),
            datum_level_m: self.datum_level_m,
            text_offset_mm: apply(map, self.text_foot())[0] - point_mm[0],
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

    /// What an object drawing it holds: an ordinate dimension (type 6) of its rise over the
    /// datum, its points 10 (the datum), 11 (the middle of the text), 13 (the tip) and 14
    /// (the baseline under the text).
    #[must_use]
    pub fn detail(&self) -> ObjectDetail {
        ObjectDetail::Dimension {
            dimension_type: 6,
            measurement: Some(self.rise_mm()),
            text_override: self.text_override.clone(),
            points_mm: vec![
                (10, self.datum_mm),
                (11, self.text_middle()),
                (13, self.point_mm),
                (14, self.text_foot()),
            ],
        }
    }

    /// What it draws: its triangle, filled when its style marks with arrows, the baseline
    /// from over the triangle on under its text, and the text.
    #[must_use]
    pub fn drawing(&self) -> DimensionDrawing {
        let style = &self.style;
        let text = self.text();
        let half_text = estimated_width(&text, style.text_height_mm) / 2.0;
        let tip = self.point_mm;
        let height = self.height();
        let half = height / 3.0_f64.sqrt();
        let left = [tip[0] - half, tip[1] + height];
        let right = [tip[0] + half, tip[1] + height];
        let middle = self.text_foot()[0];
        let baseline = [
            [left[0].min(middle - half_text), left[1]],
            [right[0].max(middle + half_text), right[1]],
        ];
        let mut lines = vec![baseline.to_vec()];
        let mut fills = Vec::new();
        match style.mark {
            DimensionMark::Tick => lines.push(vec![left, tip, right]),
            DimensionMark::Arrow => fills.push([tip, right, left]),
        }
        let mut drawn = UnderlayText::new(text, self.text_middle(), style.text_height_mm);
        drawn.face = style.face();
        drawn.horizontal = TextHorizontal::Center;
        drawn.vertical = TextVertical::Middle;
        DimensionDrawing {
            lines,
            fills,
            text: drawn,
        }
    }
}

/// One batch, so one Undo step, that draws `mark` as a new object on the layer named `layer`
/// of the drawing of underlay `id`.
pub fn plan_underlay_elevation_mark(
    snapshot: &Snapshot,
    id: UnderlayId,
    layer: &str,
    mark: ElevationMark,
) -> Result<CommandBatch, UnderlayObjectError> {
    let underlay = snapshot
        .underlay(id)
        .ok_or(UnderlayObjectError::Plan(UnderlayPlanError::NotFound(id)))?;
    drawable_layer(underlay, layer)?;
    if !mark.is_valid() {
        return Err(UnderlayObjectError::InvalidDimension);
    }
    let mut edits = underlay.edits.clone();
    edits.added.push(AddedObject::Elevation {
        layer: layer.to_owned(),
        mark,
    });
    with_edits_on(snapshot, underlay, edits, layer)
}

/// One batch, so one Undo step, that makes the elevation mark `object` of the drawing of
/// underlay `id`, whose lines as drawn now are `lines`, `mark`: one of its grips moved.
/// One read from the drawing is then drawn anew.
pub fn plan_underlay_elevation_mark_edit(
    snapshot: &Snapshot,
    id: UnderlayId,
    lines: &UnderlayLines,
    object: u32,
    mark: ElevationMark,
) -> Result<CommandBatch, UnderlayObjectError> {
    let underlay = snapshot
        .underlay(id)
        .ok_or(UnderlayObjectError::Plan(UnderlayPlanError::NotFound(id)))?;
    if !mark.is_valid() {
        return Err(UnderlayObjectError::InvalidDimension);
    }
    let found = top_level(&lines.objects().objects, object)?;
    if lines
        .elevation_mark(&underlay.edits, object, underlay.scale())
        .is_none()
    {
        return Err(UnderlayObjectError::NotADimension(object));
    }
    let mut edits = underlay.edits.clone();
    edits.place_mark(found, object, mark)?;
    Ok(with_edits(underlay, edits))
}

impl UnderlayEdits {
    /// Makes the elevation mark `object`, of id `id`, `mark`; one read from the drawing is
    /// then drawn anew.
    pub(super) fn place_mark(
        &mut self,
        object: &UnderlayObject,
        id: u32,
        mark: ElevationMark,
    ) -> Result<(), UnderlayObjectError> {
        let Some(added_by) = object.added_by else {
            self.place_read(
                id,
                &AddedObject::Redimensioned {
                    of: id,
                    dimension: ReadDimension::Elevation(mark),
                },
            );
            return Ok(());
        };
        match self.added.get_mut(super::index(added_by)) {
            Some(
                AddedObject::Elevation { mark: own, .. }
                | AddedObject::Redimensioned {
                    dimension: ReadDimension::Elevation(own),
                    ..
                },
            ) => *own = mark,
            _ => return Err(UnderlayObjectError::NotADimension(id)),
        }
        Ok(())
    }
}

impl UnderlayLines {
    /// Object `id` of these lines, drawn now with `edits` and placed `scale` times larger, as
    /// an elevation mark: as it was drawn or edited in Kečup, or as the drawing records it
    /// ([`ElevationMark::from_detail`]) in the style its block draws in; `None` for any other
    /// object. One of the drawing keeps the level it shows, and moved it counts the lines as
    /// the levels of the drawing do where they tell, else as the drawing is placed.
    #[must_use]
    pub fn elevation_mark(
        &self,
        edits: &UnderlayEdits,
        id: u32,
        scale: f64,
    ) -> Option<ElevationMark> {
        let object = self.objects.objects.get(super::index(id))?;
        if object.removed {
            return None;
        }
        let counted = |mark: ElevationMark| {
            let of = match object.added_by {
                Some(added_by) => edits
                    .added
                    .get(super::index(added_by))
                    .and_then(AddedObject::copy_of),
                None => Some(id),
            };
            let told =
                (self.dimension_numbers().levels).or_else(|| of.and_then(|of| self.own_factor(of)));
            mark.counted(told.unwrap_or(scale))
        };
        if let Some(added_by) = object.added_by {
            return match edits.added.get(super::index(added_by))? {
                AddedObject::Elevation { mark, .. } => Some(mark.clone()),
                AddedObject::Redimensioned {
                    dimension: ReadDimension::Elevation(mark),
                    ..
                } => Some(counted(mark.clone())),
                _ => None,
            };
        }
        match edits.redimensioned_objects.get(&id) {
            Some(ReadDimension::Elevation(mark)) => Some(mark.clone()),
            Some(_) => None,
            None => ElevationMark::from_detail(&object.detail, self.read_dimension_style(id).0),
        }
        .map(counted)
    }
}
