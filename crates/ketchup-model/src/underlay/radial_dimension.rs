//! Radius and diameter dimensions of a drawing as live objects (Peťo Brieda 2026-12-08,
//! bod 9), as AutoCAD's DIMRADIUS and DIMDIAMETER: the centre of a circle or arc, a point
//! of it and how far from it its text lies along the line through both. Its dimension line
//! runs from the centre (a radius) or from the point across it (a diameter) to the point,
//! marked there, and on under its text when that lies outside; the text is `R` or `Ø` and
//! the value. What it draws is made from these and its [`DimensionStyle`], so the value
//! follows its points.

use std::f64::consts::SQRT_2;

use ketchup_geometry::linalg::{dot2, sub2 as sub};

use super::dimension::{
    DimensionDrawing, DimensionMark, DimensionStyle, DimensionTextPlace, estimated_width,
    n_readable, readable_angle,
};
use super::drawn::AddedObject;
use super::edits::{UnderlayObjectError, drawable_layer, top_level, with_edits, with_edits_on};
use super::objects::{Affine, ObjectDetail, apply};
use super::read_dimension::ReadDimension;
use super::text::{TextHorizontal, TextVertical, UnderlayText};
use super::{UnderlayId, UnderlayLines, UnderlayPlanError};
use crate::document::{CommandBatch, Snapshot};
use crate::tolerance::NEGLIGIBLE;

/// What a radial dimension measures.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum RadialKind {
    /// The radius, `R` before its value (DIMRADIUS, DXF type 4).
    Radius,
    /// The diameter, `Ø` before its value (DIMDIAMETER, DXF type 3).
    Diameter,
}

impl RadialKind {
    /// The sign before its value.
    #[must_use]
    pub fn sign(self) -> &'static str {
        match self {
            Self::Radius => "R",
            Self::Diameter => "Ø",
        }
    }
}

/// A radius or diameter dimension of the circle about `center_mm` through `chord_mm`.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RadialDimension {
    pub kind: RadialKind,
    /// The centre of the circle or arc.
    pub center_mm: [f64; 2],
    /// The point of the circle or arc the dimension line ends at, marked (DXF group 15).
    pub chord_mm: [f64; 2],
    /// How far the middle of its text lies beyond the circle along the dimension line,
    /// less than nothing inside it.
    pub text_beyond_mm: f64,
    /// The text it is given instead of its value, empty for none; `<>` in it stands for
    /// the value.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text_override: String,
    pub style: DimensionStyle,
}

/// One of the grips of a radial dimension.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RadialGrip {
    /// The centre: moved, the dimension measures from there.
    Center,
    /// The point of the circle: moved freely.
    Chord,
    /// The text: the dimension line turns about the centre toward it, its length kept,
    /// and the text goes along it to where it is dragged.
    Text,
}

impl RadialGrip {
    pub const ALL: [Self; 3] = [Self::Center, Self::Chord, Self::Text];
}

fn add(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] + b[0], a[1] + b[1]]
}

fn scaled(a: [f64; 2], by: f64) -> [f64; 2] {
    [a[0] * by, a[1] * by]
}

impl RadialDimension {
    /// A dimension of `kind` of the circle about `center_mm` through `chord_mm`, its text
    /// along the line through both where `text_mm` lies across it.
    #[must_use]
    pub fn new(
        kind: RadialKind,
        center_mm: [f64; 2],
        chord_mm: [f64; 2],
        text_mm: [f64; 2],
        style: DimensionStyle,
    ) -> Self {
        let mut dimension = Self {
            kind,
            center_mm,
            chord_mm,
            text_beyond_mm: 0.0,
            text_override: String::new(),
            style,
        };
        let (u, radius) = dimension.axis();
        let along = sub(text_mm, center_mm);
        dimension.text_beyond_mm = dot2(along, u) - radius;
        dimension
    }

    /// The direction from the centre to the point of the circle and the radius.
    fn axis(&self) -> ([f64; 2], f64) {
        let [x, y] = sub(self.chord_mm, self.center_mm);
        let radius = x.hypot(y);
        if radius > NEGLIGIBLE {
            ([x / radius, y / radius], radius)
        } else {
            ([1.0, 0.0], radius)
        }
    }

    /// The radius of the circle it measures.
    #[must_use]
    pub fn radius(&self) -> f64 {
        self.axis().1
    }

    /// The value it measures: the radius or the diameter.
    #[must_use]
    pub fn measurement(&self) -> f64 {
        match self.kind {
            RadialKind::Radius => self.radius(),
            RadialKind::Diameter => 2.0 * self.radius(),
        }
    }

    /// Whether its numbers are finite, its circle of some size and its style sound.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        let finite = |point: [f64; 2]| point.iter().all(|value| value.is_finite());
        finite(self.center_mm)
            && finite(self.chord_mm)
            && self.text_beyond_mm.is_finite()
            && self.radius() > NEGLIGIBLE
            && self.style.is_valid()
    }

    /// What it, read and drawn `scale` times larger than read, measured in its drawing.
    pub(super) fn read(&self, scale: f64) -> super::dimension_value::Read<'_> {
        super::dimension_value::Read {
            text_override: &self.text_override,
            before: self.kind.sign(),
            after: "",
            value: self.measurement() / scale,
            angle: false,
            own_factor: None,
        }
    }

    /// The text it shows: `R` or `Ø` and its value with its style's decimals and a decimal
    /// comma, or its own text with `<>` standing for that.
    #[must_use]
    pub fn text(&self) -> String {
        let value = self.style.length_text(self.measurement());
        let value = format!("{}{value}", self.kind.sign());
        if self.text_override.is_empty() {
            value
        } else {
            self.text_override.replace("<>", &value)
        }
    }

    /// The direction of its dimension line in degrees, counterclockwise from +X.
    fn angle_deg(&self) -> f64 {
        let (u, _) = self.axis();
        u[1].atan2(u[0]).to_degrees()
    }

    /// The point of the dimension line under the middle of its text.
    fn text_foot(&self) -> [f64; 2] {
        let (u, radius) = self.axis();
        add(self.center_mm, scaled(u, radius + self.text_beyond_mm))
    }

    /// The middle of its text.
    #[must_use]
    pub fn text_middle(&self) -> [f64; 2] {
        let (u, _) = self.axis();
        let n = [-u[1], u[0]];
        let up = n_readable(self.angle_deg(), n);
        let off = self.style.text_gap_mm + self.style.text_height_mm / 2.0;
        let foot = self.text_foot();
        match self.style.text_place {
            DimensionTextPlace::Above => add(foot, scaled(n, up * off)),
            DimensionTextPlace::On => foot,
            DimensionTextPlace::Below => add(foot, scaled(n, -up * off)),
        }
    }

    /// Where `grip` is.
    #[must_use]
    pub fn grip(&self, grip: RadialGrip) -> [f64; 2] {
        match grip {
            RadialGrip::Center => self.center_mm,
            RadialGrip::Chord => self.chord_mm,
            RadialGrip::Text => self.text_foot(),
        }
    }

    /// The same with `grip` dragged to `to`.
    #[must_use]
    pub fn with_grip_at(&self, grip: RadialGrip, to: [f64; 2]) -> Self {
        let mut moved = self.clone();
        match grip {
            RadialGrip::Center => moved.center_mm = to,
            RadialGrip::Chord => moved.chord_mm = to,
            RadialGrip::Text => {
                let [x, y] = sub(to, self.center_mm);
                let distance = x.hypot(y);
                if distance > NEGLIGIBLE {
                    let radius = self.radius();
                    moved.chord_mm = add(self.center_mm, scaled([x, y], radius / distance));
                    moved.text_beyond_mm = distance - radius;
                }
            }
        }
        if grip != RadialGrip::Text {
            let measured = [self.measurement(), moved.measurement()];
            super::dimension::drop_untrue(&mut moved.text_override, measured);
        }
        moved
    }

    /// The same mapped by `map`, a similarity: its points mapped, its sizes scaled.
    #[must_use]
    pub fn transformed(&self, map: &Affine) -> Self {
        let scale = (map[0][0] * map[1][1] - map[0][1] * map[1][0]).abs().sqrt();
        let style = &self.style;
        Self {
            kind: self.kind,
            center_mm: apply(map, self.center_mm),
            chord_mm: apply(map, self.chord_mm),
            text_beyond_mm: self.text_beyond_mm * scale,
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

    /// Where its dimension line starts: the centre for a radius, the point across the
    /// circle from its point for a diameter.
    #[must_use]
    pub fn start(&self) -> [f64; 2] {
        match self.kind {
            RadialKind::Radius => self.center_mm,
            RadialKind::Diameter => sub(scaled(self.center_mm, 2.0), self.chord_mm),
        }
    }

    /// What an object drawing it holds: a radius (type 4) or diameter (type 3) dimension
    /// with its value and its points 10 (the centre or the point across), 11 (the middle of
    /// the text) and 15 (the point of the circle).
    #[must_use]
    pub fn detail(&self) -> ObjectDetail {
        ObjectDetail::Dimension {
            dimension_type: match self.kind {
                RadialKind::Radius => 4,
                RadialKind::Diameter => 3,
            },
            measurement: Some(self.measurement()),
            text_override: self.text_override.clone(),
            points_mm: vec![
                (10, self.start()),
                (11, self.text_middle()),
                (15, self.chord_mm),
            ],
        }
    }

    /// What it draws.
    #[must_use]
    pub fn drawing(&self) -> DimensionDrawing {
        let style = &self.style;
        let (u, radius) = self.axis();
        let n = [-u[1], u[0]];
        let text = self.text();
        let half = estimated_width(&text, style.text_height_mm) / 2.0;
        // Along the line from the centre: from its start to the point, on under its text.
        let first = match self.kind {
            RadialKind::Radius => 0.0,
            RadialKind::Diameter => -radius,
        };
        let at = radius + self.text_beyond_mm;
        let (low, high) = (first.min(at - half), radius.max(at + half));
        let along = |t: f64| add(self.center_mm, scaled(u, t));
        let mut lines = Vec::new();
        if style.text_place == DimensionTextPlace::On {
            let (gap_low, gap_high) =
                (at - half - style.text_gap_mm, at + half + style.text_gap_mm);
            if gap_low > low {
                lines.push(vec![along(low), along(gap_low.min(high))]);
            }
            if gap_high < high {
                lines.push(vec![along(gap_high.max(low)), along(high)]);
            }
        } else {
            lines.push(vec![along(low), along(high)]);
        }
        let mut fills = Vec::new();
        let mut marks = vec![(self.chord_mm, scaled(u, -1.0))];
        if self.kind == RadialKind::Diameter {
            marks.push((self.start(), u));
        }
        for (foot, toward) in marks {
            match style.mark {
                DimensionMark::Tick => {
                    let slant = scaled(add(u, n), style.mark_size_mm / 2.0 / SQRT_2);
                    lines.push(vec![sub(foot, slant), add(foot, slant)]);
                }
                DimensionMark::Arrow => {
                    let base = add(foot, scaled(toward, style.mark_size_mm));
                    let side = scaled(n, style.mark_size_mm / 6.0);
                    fills.push([foot, add(base, side), sub(base, side)]);
                }
            }
        }
        let mut drawn = UnderlayText::new(text, self.text_middle(), style.text_height_mm);
        drawn.face = style.face();
        drawn.rotation_rad = readable_angle(self.angle_deg()).to_radians();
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
pub fn plan_underlay_radial_dimension(
    snapshot: &Snapshot,
    id: UnderlayId,
    layer: &str,
    dimension: RadialDimension,
) -> Result<CommandBatch, UnderlayObjectError> {
    let underlay = snapshot
        .underlay(id)
        .ok_or(UnderlayObjectError::Plan(UnderlayPlanError::NotFound(id)))?;
    drawable_layer(underlay, layer)?;
    if !dimension.is_valid() {
        return Err(UnderlayObjectError::InvalidDimension);
    }
    let mut edits = underlay.edits.clone();
    edits.added.push(AddedObject::Radial {
        layer: layer.to_owned(),
        dimension,
    });
    with_edits_on(snapshot, underlay, edits, layer)
}

/// One batch, so one Undo step, that makes the radial dimension `object` of the drawing of
/// underlay `id`, whose lines as drawn now are `lines`, `dimension`: one of its grips
/// moved. One read from the drawing is then drawn anew.
pub fn plan_underlay_radial_dimension_edit(
    snapshot: &Snapshot,
    id: UnderlayId,
    lines: &UnderlayLines,
    object: u32,
    dimension: RadialDimension,
) -> Result<CommandBatch, UnderlayObjectError> {
    let underlay = snapshot
        .underlay(id)
        .ok_or(UnderlayObjectError::Plan(UnderlayPlanError::NotFound(id)))?;
    if !dimension.is_valid() {
        return Err(UnderlayObjectError::InvalidDimension);
    }
    let found = top_level(&lines.objects().objects, object)?;
    if lines.radial_dimension(&underlay.edits, object).is_none() {
        return Err(UnderlayObjectError::NotADimension(object));
    }
    let mut edits = underlay.edits.clone();
    match found.added_by {
        Some(added_by) => match edits.added.get_mut(super::index(added_by)) {
            Some(
                AddedObject::Radial { dimension: own, .. }
                | AddedObject::Redimensioned {
                    dimension: ReadDimension::Radial(own),
                    ..
                },
            ) => *own = dimension,
            _ => return Err(UnderlayObjectError::NotADimension(object)),
        },
        None => edits.place_read(
            object,
            &AddedObject::Redimensioned {
                of: object,
                dimension: ReadDimension::Radial(dimension),
            },
        ),
    }
    Ok(with_edits(underlay, edits))
}

impl UnderlayLines {
    /// Object `id` of these lines, drawn now with `edits`, as a radial dimension: as it was
    /// drawn or edited in Kečup, or as the drawing records it ([`RadialDimension::from_detail`])
    /// in the style its block draws in; `None` for any other object.
    #[must_use]
    pub fn radial_dimension(
        &self,
        edits: &super::edits::UnderlayEdits,
        id: u32,
    ) -> Option<RadialDimension> {
        let object = self.objects.objects.get(super::index(id))?;
        if object.removed {
            return None;
        }
        if let Some(added_by) = object.added_by {
            return match edits.added.get(super::index(added_by))? {
                AddedObject::Radial { dimension, .. }
                | AddedObject::Redimensioned {
                    dimension: ReadDimension::Radial(dimension),
                    ..
                } => Some(dimension.clone()),
                _ => None,
            };
        }
        match edits.redimensioned_objects.get(&id) {
            Some(ReadDimension::Radial(dimension)) => Some(dimension.clone()),
            Some(_) => None,
            None => {
                let (style, shown) = self.read_dimension_style(id);
                let mut read =
                    RadialDimension::from_detail(&object.detail.with_plain_override(), style)?;
                let numbers = self.dimension_numbers();
                let own = read
                    .read(edits.moved_scale(id))
                    .with_own(self.own_factor(id));
                read.style = own.style(read.style, &shown, numbers)?;
                Some(read)
            }
        }
    }
}
