//! Angular dimensions of a drawing as live objects (Peťo Brieda 2026-12-08, bod 9), as
//! AutoCAD's DIMANGULAR by three points: the vertex of the angle, a point on each of its
//! two arms, and a point the dimension arc goes through. Of the two angles the arms make,
//! it measures the one that point lies in. What it draws (extension lines along the arms,
//! the arc, its two marks and the text of its value in degrees) is made from these and its
//! [`DimensionStyle`], so the value follows its points.

use std::cell::OnceCell;
use std::f64::consts::{PI, SQRT_2, TAU};

use ketchup_geometry::linalg::{dot2, sub2 as sub};

use super::dimension::{
    DimensionDrawing, DimensionMark, DimensionStyle, DimensionTextPlace, estimated_width,
    readable_angle,
};
use super::drawn::AddedObject;
use super::edits::{UnderlayEdits, UnderlayObjectError, drawable_layer, with_edits_on};
use super::objects::{Affine, ObjectDetail, apply};
use super::read_dimension::{Children, KeptDimension, ReadDimension, plan_redimension};
use super::text::{TextHorizontal, TextVertical, UnderlayText};
use super::{UnderlayId, UnderlayLines, UnderlayPlanError};
use crate::document::{CommandBatch, Snapshot};
use crate::tolerance::{NEGLIGIBLE, ROUNDING};

/// An angular dimension: the angle at `vertex_mm` between its arms through `first_mm` and
/// `second_mm`, its arc through `arc_mm`.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AngularDimension {
    /// The vertex of the angle (DXF group 15).
    pub vertex_mm: [f64; 2],
    /// A point of the first arm, where its extension line starts (DXF group 13).
    pub first_mm: [f64; 2],
    /// A point of the second arm (DXF group 14).
    pub second_mm: [f64; 2],
    /// A point the dimension arc goes through (DXF group 10).
    pub arc_mm: [f64; 2],
    /// The text it is given instead of its value, empty for none; `<>` in it stands for
    /// the value.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text_override: String,
    pub style: DimensionStyle,
}

/// One of the grips of an angular dimension, as AutoCAD's: each moves its point freely.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AngularGrip {
    /// The vertex of the angle.
    Vertex,
    /// The point of the first arm.
    First,
    /// The point of the second arm.
    Second,
    /// The point of the arc: its radius, and which of the two angles is measured.
    Arc,
}

impl AngularGrip {
    pub const ALL: [Self; 4] = [Self::Vertex, Self::First, Self::Second, Self::Arc];
}

fn add(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] + b[0], a[1] + b[1]]
}

fn scaled(a: [f64; 2], by: f64) -> [f64; 2] {
    [a[0] * by, a[1] * by]
}

fn direction(radians: f64) -> [f64; 2] {
    let (sin, cos) = radians.sin_cos();
    [cos, sin]
}

impl AngularDimension {
    #[must_use]
    pub fn new(
        vertex_mm: [f64; 2],
        first_mm: [f64; 2],
        second_mm: [f64; 2],
        arc_mm: [f64; 2],
        style: DimensionStyle,
    ) -> Self {
        Self {
            vertex_mm,
            first_mm,
            second_mm,
            arc_mm,
            text_override: String::new(),
            style,
        }
    }

    /// The angle between the lines `first` and `second`, each two points, as AutoCAD's
    /// DIMANGULAR of two lines: its vertex where they cross, each arm to the end of its line
    /// furthest that way, or past the vertex as far as the line reaches on its other side,
    /// its arc through `arc`. Of the four angles they make it measures the one `arc` lies
    /// in. `None` for lines that do not cross.
    #[must_use]
    pub fn of_lines(
        first: [[f64; 2]; 2],
        second: [[f64; 2]; 2],
        arc: [f64; 2],
        style: DimensionStyle,
    ) -> Option<Self> {
        let along = |line: [[f64; 2]; 2]| sub(line[1], line[0]);
        let (u, v) = (along(first), along(second));
        let cross = u[0] * v[1] - u[1] * v[0];
        if cross.abs() <= NEGLIGIBLE * u[0].hypot(u[1]) * v[0].hypot(v[1]) {
            return None;
        }
        let w = sub(second[0], first[0]);
        let t = (w[0] * v[1] - w[1] * v[0]) / cross;
        let vertex = add(first[0], scaled(u, t));
        // The arc point as a·u + b·v: the signs of a and b give the arms of the angle it
        // lies in.
        let p = sub(arc, vertex);
        let a = (p[0] * v[1] - p[1] * v[0]) / cross;
        let b = (u[0] * p[1] - u[1] * p[0]) / cross;
        let arm = |ends: [[f64; 2]; 2], share: f64| {
            let way = scaled(along(ends), if share >= 0.0 { 1.0 } else { -1.0 });
            let reach = ends.map(|end| dot2(sub(end, vertex), way));
            let [near, far] = if reach[0] <= reach[1] { [0, 1] } else { [1, 0] };
            if reach[far] > 0.0 {
                ends[far]
            } else {
                sub(scaled(vertex, 2.0), ends[near])
            }
        };
        Some(Self::new(vertex, arm(first, a), arm(second, b), arc, style)).filter(Self::is_valid)
    }

    /// Where its arc starts, counterclockwise from +X, and how far it sweeps
    /// counterclockwise, both in radians: of the two angles between the arms, the one the
    /// arc point lies in.
    fn sweep(&self) -> (f64, f64) {
        let angle = |point: [f64; 2]| {
            let [x, y] = sub(point, self.vertex_mm);
            y.atan2(x)
        };
        let (first, second, arc) = (
            angle(self.first_mm),
            angle(self.second_mm),
            angle(self.arc_mm),
        );
        let span = (second - first).rem_euclid(TAU);
        if (arc - first).rem_euclid(TAU) <= span {
            (first, span)
        } else {
            (second, TAU - span)
        }
    }

    /// The radius of its arc.
    #[must_use]
    pub fn radius(&self) -> f64 {
        let [x, y] = sub(self.arc_mm, self.vertex_mm);
        x.hypot(y)
    }

    /// The angle it measures, in degrees.
    #[must_use]
    pub fn measurement(&self) -> f64 {
        self.sweep().1.to_degrees()
    }

    /// Whether its numbers are finite, its arms and arc of some length, its angle neither
    /// none nor a whole turn and its style sound.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        let finite = |point: [f64; 2]| point.iter().all(|value| value.is_finite());
        let apart = |point: [f64; 2]| {
            let [x, y] = sub(point, self.vertex_mm);
            x.hypot(y) > NEGLIGIBLE
        };
        let points = [self.vertex_mm, self.first_mm, self.second_mm, self.arc_mm];
        if !points.into_iter().all(finite) || !self.style.is_valid() {
            return false;
        }
        if ![self.first_mm, self.second_mm, self.arc_mm]
            .into_iter()
            .all(apart)
        {
            return false;
        }
        let (_, span) = self.sweep();
        let least = ROUNDING * TAU;
        span > least && span < TAU - least
    }

    /// The text it shows: its value in degrees with its style's decimals, a decimal comma
    /// and `°`, or its own text with `<>` standing for the value.
    #[must_use]
    pub fn text(&self) -> String {
        let value = format!("{}°", self.style.angle_text(self.measurement()));
        if self.text_override.is_empty() {
            value
        } else {
            self.text_override.replace("<>", &value)
        }
    }

    /// The middle of its text: at the middle of the arc, outside it when above, inside it
    /// when below.
    #[must_use]
    pub fn text_middle(&self) -> [f64; 2] {
        let (start, span) = self.sweep();
        let out = direction(start + span / 2.0);
        let off = self.style.text_gap_mm + self.style.text_height_mm / 2.0;
        let radius = match self.style.text_place {
            DimensionTextPlace::Above => self.radius() + off,
            DimensionTextPlace::On => self.radius(),
            DimensionTextPlace::Below => (self.radius() - off).max(0.0),
        };
        add(self.vertex_mm, scaled(out, radius))
    }

    /// Where `grip` is.
    #[must_use]
    pub const fn grip(&self, grip: AngularGrip) -> [f64; 2] {
        match grip {
            AngularGrip::Vertex => self.vertex_mm,
            AngularGrip::First => self.first_mm,
            AngularGrip::Second => self.second_mm,
            AngularGrip::Arc => self.arc_mm,
        }
    }

    /// The same with `grip` dragged to `to`.
    #[must_use]
    pub fn with_grip_at(&self, grip: AngularGrip, to: [f64; 2]) -> Self {
        let mut moved = self.clone();
        *match grip {
            AngularGrip::Vertex => &mut moved.vertex_mm,
            AngularGrip::First => &mut moved.first_mm,
            AngularGrip::Second => &mut moved.second_mm,
            AngularGrip::Arc => &mut moved.arc_mm,
        } = to;
        if grip != AngularGrip::Arc {
            let same = self.measures_as(&moved);
            super::dimension::drop_untrue(&mut moved.text_override, same);
        }
        moved
    }

    /// Whether `other` measures the same angle, but for the rounding of its points, which
    /// turns a short arm more than a long one.
    fn measures_as(&self, other: &Self) -> bool {
        let points = [self, other].map(|own| [own.vertex_mm, own.first_mm, own.second_mm]);
        let arm = (points.iter())
            .flat_map(|[vertex, first, second]| [sub(*first, *vertex), sub(*second, *vertex)])
            .fold(f64::INFINITY, |least, [x, y]| least.min(x.hypot(y)));
        let turned = (self.sweep().1 - other.sweep().1).abs();
        super::dimension::same_length([turned * arm, 0.0], points.as_flattened())
    }

    /// The same with its vertex and arms there instead, measuring the angle on the same side
    /// of them, its arc as far from the vertex as before. One of less than half a turn stays
    /// so where an arm passes over the other, as the angle of two lines is, and one of more
    /// stays more.
    #[must_use]
    pub(super) fn measuring(&self, [vertex, first, second]: [[f64; 2]; 3]) -> Self {
        let mut moved = Self {
            vertex_mm: vertex,
            first_mm: first,
            second_mm: second,
            ..self.clone()
        };
        let angle = |from: [f64; 2], to: [f64; 2]| {
            let [x, y] = sub(to, from);
            y.atan2(x)
        };
        let from_first = self.sweep().0 == angle(self.vertex_mm, self.first_mm);
        let (from, to) = if from_first {
            (first, second)
        } else {
            (second, first)
        };
        let mut start = angle(vertex, from);
        let mut span = (angle(vertex, to) - start).rem_euclid(TAU);
        let wide = |span: f64| span > PI * (1.0 + ROUNDING);
        if wide(span) != wide(self.sweep().1) {
            start = angle(vertex, to);
            span = TAU - span;
        }
        moved.arc_mm = add(vertex, scaled(direction(start + span / 2.0), self.radius()));
        let same = self.measures_as(&moved);
        super::dimension::drop_untrue(&mut moved.text_override, same);
        moved
    }

    /// What it, as read, measured in its drawing.
    pub(super) fn read(&self) -> super::dimension_value::Read<'_> {
        super::dimension_value::Read {
            text_override: &self.text_override,
            before: "",
            after: "°",
            value: self.measurement(),
            angle: true,
            own_factor: None,
        }
    }

    /// The same mapped by `map`, a similarity: its points mapped, its sizes scaled.
    #[must_use]
    pub fn transformed(&self, map: &Affine) -> Self {
        let scale = (map[0][0] * map[1][1] - map[0][1] * map[1][0]).abs().sqrt();
        let style = &self.style;
        Self {
            vertex_mm: apply(map, self.vertex_mm),
            first_mm: apply(map, self.first_mm),
            second_mm: apply(map, self.second_mm),
            arc_mm: apply(map, self.arc_mm),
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

    /// What an object drawing it holds: an angular dimension by three points (type 5) with
    /// its value in degrees and its points 10 (on the arc), 11 (the middle of the text),
    /// 13, 14 and 15 (the vertex).
    #[must_use]
    pub fn detail(&self) -> ObjectDetail {
        ObjectDetail::Dimension {
            dimension_type: 5,
            measurement: Some(self.measurement()),
            text_override: self.text_override.clone(),
            points_mm: vec![
                (10, self.arc_mm),
                (11, self.text_middle()),
                (13, self.first_mm),
                (14, self.second_mm),
                (15, self.vertex_mm),
            ],
        }
    }

    /// What it draws.
    #[must_use]
    pub fn drawing(&self) -> DimensionDrawing {
        let style = &self.style;
        let (start, span) = self.sweep();
        let radius = self.radius();
        let mut lines = Vec::new();
        // An extension line along each arm, from near its point to past the arc.
        for (point, angle) in [(self.first_mm, start), (self.second_mm, start + span)] {
            let out = direction(angle);
            let [x, y] = sub(point, self.vertex_mm);
            let distance = x.hypot(y);
            let off = radius - distance;
            if off.abs() > style.extension_gap_mm {
                let side = off.signum();
                lines.push(vec![
                    add(
                        self.vertex_mm,
                        scaled(out, distance + side * style.extension_gap_mm),
                    ),
                    add(
                        self.vertex_mm,
                        scaled(out, radius + side * style.extension_beyond_mm),
                    ),
                ]);
            }
        }
        let text = self.text();
        let at = |angle: f64| add(self.vertex_mm, scaled(direction(angle), radius));
        let arc = |from: f64, to: f64| {
            // A step of at most 2°, at most 180 steps.
            let degrees = (to - from).to_degrees();
            let count = (1..=180_u32)
                .find(|count| f64::from(*count) * 2.0 >= degrees)
                .unwrap_or(180);
            (0..=count)
                .map(|step| at(from + (to - from) * f64::from(step) / f64::from(count)))
                .collect::<Vec<_>>()
        };
        // The arc, broken around a text on it.
        if style.text_place == DimensionTextPlace::On && radius > NEGLIGIBLE {
            let half =
                (estimated_width(&text, style.text_height_mm) / 2.0 + style.text_gap_mm) / radius;
            let middle = start + span / 2.0;
            if middle - half > start {
                lines.push(arc(start, middle - half));
            }
            if middle + half < start + span {
                lines.push(arc(middle + half, start + span));
            }
        } else {
            lines.push(arc(start, start + span));
        }
        let mut fills = Vec::new();
        for (angle, inward) in [(start, 1.0), (start + span, -1.0)] {
            let foot = at(angle);
            let out = direction(angle);
            // Along the arc, toward its other end.
            let toward = scaled([-out[1], out[0]], inward);
            match style.mark {
                DimensionMark::Tick => {
                    let slant = scaled(add(toward, out), style.mark_size_mm / 2.0 / SQRT_2);
                    lines.push(vec![sub(foot, slant), add(foot, slant)]);
                }
                DimensionMark::Arrow => {
                    let base = add(foot, scaled(toward, style.mark_size_mm));
                    let half = scaled(out, style.mark_size_mm / 6.0);
                    fills.push([foot, add(base, half), sub(base, half)]);
                }
            }
        }
        let middle = start + span / 2.0;
        let mut drawn = UnderlayText::new(text, self.text_middle(), style.text_height_mm);
        drawn.face = style.face();
        drawn.rotation_rad = readable_angle(middle.to_degrees() - 90.0).to_radians();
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
pub fn plan_underlay_angular_dimension(
    snapshot: &Snapshot,
    id: UnderlayId,
    layer: &str,
    dimension: AngularDimension,
) -> Result<CommandBatch, UnderlayObjectError> {
    let underlay = snapshot
        .underlay(id)
        .ok_or(UnderlayObjectError::Plan(UnderlayPlanError::NotFound(id)))?;
    drawable_layer(underlay, layer)?;
    if !dimension.is_valid() {
        return Err(UnderlayObjectError::InvalidDimension);
    }
    let mut edits = underlay.edits.clone();
    edits.added.push(AddedObject::Angular {
        layer: layer.to_owned(),
        dimension,
    });
    with_edits_on(snapshot, underlay, edits, layer)
}

/// One batch, so one Undo step, that makes the angular dimension `object` of the drawing of
/// underlay `id`, whose lines as drawn now are `lines`, `dimension`: one of its grips
/// moved. One read from the drawing is then drawn anew.
pub fn plan_underlay_angular_dimension_edit(
    snapshot: &Snapshot,
    id: UnderlayId,
    lines: &UnderlayLines,
    object: u32,
    dimension: AngularDimension,
) -> Result<CommandBatch, UnderlayObjectError> {
    plan_redimension(
        snapshot,
        id,
        lines,
        object,
        ReadDimension::Angular(dimension),
    )
}

impl UnderlayLines {
    /// Object `id` of these lines, drawn now with `edits`, as an angular dimension: as it
    /// was drawn or edited in Kečup, or as the drawing records it
    /// ([`AngularDimension::from_detail`]) in the style its block draws in; `None` for any
    /// other object.
    #[must_use]
    pub fn angular_dimension(&self, edits: &UnderlayEdits, id: u32) -> Option<AngularDimension> {
        self.angular_dimension_with(edits, id, &OnceCell::new())
    }

    pub(super) fn angular_dimension_with(
        &self,
        edits: &UnderlayEdits,
        id: u32,
        children: &Children,
    ) -> Option<AngularDimension> {
        match self.kept_dimension(edits, id)? {
            KeptDimension::Drawn(AddedObject::Angular { dimension, .. })
            | KeptDimension::Redimensioned(ReadDimension::Angular(dimension)) => {
                Some(dimension.clone())
            }
            KeptDimension::Drawn(_) | KeptDimension::Redimensioned(_) => None,
            KeptDimension::AsRead { .. } => {
                let detail = &self.objects.objects.get(super::index(id))?.detail;
                if !matches!(
                    detail,
                    ObjectDetail::Dimension {
                        dimension_type: 2 | 5,
                        ..
                    }
                ) {
                    return None;
                }
                let (style, shown) = self.read_dimension_style(id, children);
                let mut read = AngularDimension::from_detail(&detail.with_plain_override(), style)?;
                let numbers = self.dimension_numbers();
                read.style = read.read().style(read.style, &shown, numbers)?;
                Some(read)
            }
        }
    }
}
