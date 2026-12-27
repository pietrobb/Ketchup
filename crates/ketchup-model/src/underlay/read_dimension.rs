//! Dimensions of a drawing as read, as live objects (Peťo Brieda 2026-12-08, bod 9, "aj z
//! DWG podkladu"; capability review 1473-1475): a rotated or aligned (types 0 and 1),
//! angular (2 and 5) or radius and diameter (4 and 3) DIMENSION, and a Y ordinate (6)
//! whose text is a level, becomes the dimension or elevation mark Kečup draws of that
//! kind, in a style taken from what its block draws, so its grips move it as they move one
//! drawn in Kečup. One a grip moved is kept as a
//! [`ReadDimension`] ([`super::edits::UnderlayEdits::redimensioned_objects`]).

use std::cell::OnceCell;

use ketchup_geometry::linalg::sub2 as sub;

use super::angular_dimension::AngularDimension;
use super::dimension::{
    DimensionDrawing, DimensionMark, DimensionStyle, DimensionTextPlace, LinearDimension,
};
use super::dimension_value::{Numbers, ValueFormat};
use super::drawn::AddedObject;
use super::edits::{IDENTITY, UnderlayEdits, UnderlayObjectError, top_level, with_edits};
use super::elevation_mark::ElevationMark;
use super::leader::Leader;
use super::objects::{Affine, ObjectDetail, ObjectKind};
use super::radial_dimension::{RadialDimension, RadialKind};
use super::retext::TextFont;
use super::weights::carry_to_copies;
use super::{Underlay, UnderlayId, UnderlayLines, UnderlayPlanError};
use crate::document::{CommandBatch, Snapshot};

/// A dimension of the drawing as read with one of its grips moved: drawn anew as this,
/// written back into its own entity.
///
/// Untagged, so a linear one is kept as format 130 first kept it; the kinds differ in
/// the fields they need.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum ReadDimension {
    Linear(LinearDimension),
    Angular(AngularDimension),
    Radial(RadialDimension),
    Elevation(ElevationMark),
    /// A LEADER with the MTEXT it carries (capability review 1477).
    Leader(Leader),
}

/// The children of every object of a drawing, once they are asked for.
pub(super) type Children = OnceCell<Vec<Vec<u32>>>;

/// How a dimension, elevation mark or leader of a drawing is kept.
pub(super) enum KeptDimension<'e> {
    /// As it was drawn in Kečup.
    Drawn(&'e AddedObject),
    /// One of the drawing, or a copy of one, as it was drawn anew.
    Redimensioned(&'e ReadDimension),
    /// One of the drawing, or a copy of one, as it was read, `scale` times larger.
    AsRead { scale: f64 },
}

impl ReadDimension {
    /// What an object drawing it holds.
    #[must_use]
    pub fn detail(&self) -> ObjectDetail {
        match self {
            Self::Linear(dimension) => dimension.detail(),
            Self::Angular(dimension) => dimension.detail(),
            Self::Radial(dimension) => dimension.detail(),
            Self::Elevation(mark) => mark.detail(),
            Self::Leader(leader) => leader.detail(),
        }
    }

    /// The kind of object drawing it: a LEADER for a leader, else a DIMENSION.
    #[must_use]
    pub fn kind(&self) -> ObjectKind {
        match self {
            Self::Leader(_) => ObjectKind::LEADER,
            Self::Linear(_) | Self::Angular(_) | Self::Radial(_) | Self::Elevation(_) => {
                ObjectKind::DIMENSION
            }
        }
    }

    /// What it draws.
    #[must_use]
    pub fn drawing(&self) -> DimensionDrawing {
        match self {
            Self::Linear(dimension) => dimension.drawing(),
            Self::Angular(dimension) => dimension.drawing(),
            Self::Radial(dimension) => dimension.drawing(),
            Self::Elevation(mark) => mark.drawing(),
            Self::Leader(leader) => leader.drawing(),
        }
    }

    /// The style it is drawn in; a leader has none.
    #[must_use]
    pub fn style(&self) -> Option<&DimensionStyle> {
        match self {
            Self::Linear(dimension) => Some(&dimension.style),
            Self::Angular(dimension) => Some(&dimension.style),
            Self::Radial(dimension) => Some(&dimension.style),
            Self::Elevation(mark) => Some(&mark.style),
            Self::Leader(_) => None,
        }
    }

    #[must_use]
    pub fn is_valid(&self) -> bool {
        match self {
            Self::Linear(dimension) => dimension.is_valid(),
            Self::Angular(dimension) => dimension.is_valid(),
            Self::Radial(dimension) => dimension.is_valid(),
            Self::Elevation(mark) => mark.is_valid(),
            Self::Leader(leader) => leader.is_valid(),
        }
    }

    /// Whether `other` is of its kind.
    pub(super) fn is_like(&self, other: &Self) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }

    /// The refusal of object `id`, which is not of its kind.
    pub(super) const fn not_one(&self, id: u32) -> UnderlayObjectError {
        match self {
            Self::Leader(_) => UnderlayObjectError::NotALeader(id),
            _ => UnderlayObjectError::NotADimension(id),
        }
    }

    /// The same mapped by `map`, a similarity.
    #[must_use]
    pub fn transformed(&self, map: &Affine) -> Self {
        match self {
            Self::Linear(dimension) => Self::Linear(dimension.transformed(map)),
            Self::Angular(dimension) => Self::Angular(dimension.transformed(map)),
            Self::Radial(dimension) => Self::Radial(dimension.transformed(map)),
            Self::Elevation(mark) => Self::Elevation(mark.transformed(map)),
            Self::Leader(leader) => Self::Leader(leader.transformed(map)),
        }
    }
}

/// One batch, so one Undo step, that makes the dimension, elevation mark or leader `object`
/// of the drawing of underlay `id`, whose lines as drawn now are `lines`, `dimension`, one of
/// its kind: a grip moved or a text changed. One read from the drawing is then drawn anew.
pub(super) fn plan_redimension(
    snapshot: &Snapshot,
    id: UnderlayId,
    lines: &UnderlayLines,
    object: u32,
    dimension: ReadDimension,
) -> Result<CommandBatch, UnderlayObjectError> {
    let underlay = snapshot
        .underlay(id)
        .ok_or(UnderlayObjectError::Plan(UnderlayPlanError::NotFound(id)))?;
    if !dimension.is_valid() {
        return Err(match dimension {
            ReadDimension::Leader(_) => UnderlayObjectError::InvalidLeader,
            _ => UnderlayObjectError::InvalidDimension,
        });
    }
    top_level(&lines.objects().objects, object)?;
    let now = lines.redrawn(&underlay.edits, object, underlay.scale());
    if !now.is_some_and(|now| now.is_like(&dimension)) {
        return Err(dimension.not_one(object));
    }
    let mut edits = underlay.edits.clone();
    redimension(&mut edits, underlay, lines, object, dimension)?;
    Ok(with_edits(underlay, edits))
}

/// Makes the dimension, elevation mark or leader `object` of `underlay`, its lines `lines`,
/// `dimension` in `edits`, one of its kind. A copy of one of the drawing places all its block
/// does, so it is taken out and drawn anew as the last object, with all it was given.
pub(super) fn redimension(
    edits: &mut UnderlayEdits,
    underlay: &Underlay,
    lines: &UnderlayLines,
    object: u32,
    dimension: ReadDimension,
) -> Result<(), UnderlayObjectError> {
    let added_by = top_level(&lines.objects().objects, object)?.added_by;
    let Some(added_by) = added_by else {
        edits.place_read(
            object,
            &AddedObject::Redimensioned {
                of: object,
                dimension,
            },
        );
        return Ok(());
    };
    if let Some(AddedObject::Copy { of, .. }) = edits.added.get(super::index(added_by)) {
        let of = *of;
        // What the edit added so far is one object each.
        let added = edits.added.len() - underlay.edits.added.len();
        let next = u32::try_from(lines.objects().objects.len() + added).unwrap_or(u32::MAX);
        carry_to_copies(
            &underlay.edits,
            lines,
            &[(object, 1)],
            &IDENTITY,
            edits,
            next,
        );
        for group in &mut edits.groups {
            if group.contains(&object) {
                group.insert(next);
            }
        }
        edits.removed_objects.insert(object);
        edits
            .added
            .push(AddedObject::Redimensioned { of, dimension });
        return Ok(());
    }
    match (edits.added.get_mut(super::index(added_by)), dimension) {
        (Some(AddedObject::Dimension { dimension: own, .. }), ReadDimension::Linear(now)) => {
            *own = now;
        }
        (Some(AddedObject::Angular { dimension: own, .. }), ReadDimension::Angular(now)) => {
            *own = now;
        }
        (Some(AddedObject::Radial { dimension: own, .. }), ReadDimension::Radial(now)) => {
            *own = now;
        }
        (Some(AddedObject::Elevation { mark: own, .. }), ReadDimension::Elevation(now)) => {
            *own = now;
        }
        (Some(AddedObject::Leader { leader: own, .. }), ReadDimension::Leader(now)) => {
            *own = now;
        }
        (Some(AddedObject::Redimensioned { dimension: own, .. }), now) if own.is_like(&now) => {
            *own = now;
        }
        (_, now) => return Err(now.not_one(object)),
    }
    Ok(())
}

/// The definition point `code` of a dimension's `points_mm`.
fn point(points_mm: &[(u8, [f64; 2])], code: u8) -> Option<[f64; 2]> {
    points_mm
        .iter()
        .find(|(own, _)| *own == code)
        .map(|(_, point)| *point)
}

/// Where a text `off` from the line it labels lies, `up` the side its text reads upward:
/// on it, above or below.
fn text_place(off: f64, up: f64, style: &DimensionStyle) -> DimensionTextPlace {
    if off.abs() < style.text_height_mm / 4.0 {
        DimensionTextPlace::On
    } else if off * up > 0.0 {
        DimensionTextPlace::Above
    } else {
        DimensionTextPlace::Below
    }
}

impl RadialDimension {
    /// A radius (type 4: the centre 10, the point of the circle 15) or diameter (type 3:
    /// the two points 10 and 15 across the circle) dimension a drawing records, drawn in
    /// `style`, its text along its line where the drawing puts it (11); `None` for another
    /// kind or one missing its points.
    #[must_use]
    pub fn from_detail(detail: &ObjectDetail, style: DimensionStyle) -> Option<Self> {
        let ObjectDetail::Dimension {
            dimension_type: dimension_type @ (3 | 4),
            text_override,
            points_mm,
            ..
        } = detail
        else {
            return None;
        };
        let (start, chord) = (point(points_mm, 10)?, point(points_mm, 15)?);
        let (kind, center) = if *dimension_type == 4 {
            (RadialKind::Radius, start)
        } else {
            let middle = [(start[0] + chord[0]) / 2.0, (start[1] + chord[1]) / 2.0];
            (RadialKind::Diameter, middle)
        };
        let text = point(points_mm, 11).unwrap_or(chord);
        let mut dimension = Self::new(kind, center, chord, text, style);
        dimension.text_override = text_override.clone();
        if let Some(text) = point(points_mm, 11) {
            let [x, y] = sub(chord, center);
            let radius = x.hypot(y);
            if radius > 0.0 {
                let n = [-y / radius, x / radius];
                let up = super::dimension::n_readable(y.atan2(x).to_degrees(), n);
                let [dx, dy] = sub(text, center);
                let off = dx * n[0] + dy * n[1];
                dimension.style.text_place = text_place(off, up, &dimension.style);
            }
        }
        dimension.is_valid().then_some(dimension)
    }
}

impl AngularDimension {
    /// An angular dimension a drawing records, drawn in `style`: of two lines (type 2: one
    /// through 13 and 14, the other through 15 and 10, its arc through 16) or of three
    /// points (type 5: the vertex 15, the arms through 13 and 14, its arc through 10). Its
    /// text is on, outside or inside its arc as the drawing puts it (11). `None` for
    /// another kind, one missing its points, or two lines that do not cross.
    #[must_use]
    pub fn from_detail(detail: &ObjectDetail, style: DimensionStyle) -> Option<Self> {
        let ObjectDetail::Dimension {
            dimension_type: dimension_type @ (2 | 5),
            text_override,
            points_mm,
            ..
        } = detail
        else {
            return None;
        };
        let at = |code| point(points_mm, code);
        let mut dimension = if *dimension_type == 2 {
            Self::of_lines([at(13)?, at(14)?], [at(15)?, at(10)?], at(16)?, style)?
        } else {
            Self::new(at(15)?, at(13)?, at(14)?, at(10)?, style)
        };
        dimension.text_override = text_override.clone();
        if let Some(text) = at(11) {
            let [x, y] = sub(text, dimension.vertex_mm);
            let off = x.hypot(y) - dimension.radius();
            dimension.style.text_place = text_place(off, 1.0, &dimension.style);
        }
        dimension.is_valid().then_some(dimension)
    }
}

/// The level in metres a text names as an elevation mark writes it: a sign or `±` (`%%p`,
/// `\U+00B1`) and metres with three decimals after a comma or point, `+3,150`, `±0,000`; `None` for
/// any other text.
fn level_of(text: &str) -> Option<f64> {
    let text = text.trim();
    let unsigned = ["±", "%%p", "%%P", "\\U+00B1", "\\u+00b1"]
        .into_iter()
        .find_map(|sign| text.strip_prefix(sign))
        .unwrap_or(text);
    let (whole, decimals) = unsigned.split_once([',', '.'])?;
    let digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    let whole_digits = whole.strip_prefix(['+', '-']).unwrap_or(whole);
    if whole_digits.is_empty() || !digits(whole_digits) || decimals.len() != 3 || !digits(decimals)
    {
        return None;
    }
    format!("{whole}.{decimals}").parse().ok()
}

impl ElevationMark {
    /// An elevation mark a drawing records as a Y ordinate dimension (type 6) whose text is
    /// a level ([`level_of`]), as Kečup writes one: its datum 10, its tip 13 and its text
    /// over 14 (else 11), drawn in `style`; its datum's level is what the text names less
    /// the rise. `None` for another kind, an X ordinate (its value is the run along X), an
    /// ordinate whose text is no level (a coordinate in millimetres stays as read), or one
    /// missing its points.
    #[must_use]
    pub fn from_detail(detail: &ObjectDetail, style: DimensionStyle) -> Option<Self> {
        let ObjectDetail::Dimension {
            dimension_type: 6,
            measurement,
            text_override,
            points_mm,
        } = detail
        else {
            return None;
        };
        let (datum, tip) = (point(points_mm, 10)?, point(points_mm, 13)?);
        let (rise, run) = (tip[1] - datum[1], tip[0] - datum[0]);
        if measurement.is_some_and(|value| (value - rise).abs() > (value - run).abs()) {
            return None;
        }
        let level = level_of(text_override)?;
        let text = point(points_mm, 14).or_else(|| point(points_mm, 11))?;
        let mark = Self::new(tip, datum, level - rise / 1000.0, text, style);
        mark.is_valid().then_some(mark)
    }
}

impl UnderlayLines {
    /// Object `id` of these lines, drawn now with `edits` and placed `scale` times larger, as
    /// the dimension, elevation mark or leader Kečup draws of it; `None` for any other object
    /// and for one it cannot draw anew as the drawing shows it.
    #[must_use]
    pub fn redrawn(&self, edits: &UnderlayEdits, id: u32, scale: f64) -> Option<ReadDimension> {
        self.redrawn_with(edits, id, scale, &OnceCell::new())
    }

    /// [`Self::redrawn`] of many objects, whose `children` ([`Self::children_index`]) are
    /// found once.
    pub(super) fn redrawn_with(
        &self,
        edits: &UnderlayEdits,
        id: u32,
        scale: f64,
        children: &Children,
    ) -> Option<ReadDimension> {
        let object = self.objects.objects.get(super::index(id))?;
        let mark =
            || (self.elevation_mark_with(edits, id, scale, children)).map(ReadDimension::Elevation);
        match &object.detail {
            ObjectDetail::Dimension { dimension_type, .. } => match dimension_type {
                0 | 1 => {
                    (self.linear_dimension_with(edits, id, children)).map(ReadDimension::Linear)
                }
                2 | 5 => {
                    (self.angular_dimension_with(edits, id, children)).map(ReadDimension::Angular)
                }
                3 | 4 => {
                    (self.radial_dimension_with(edits, id, children)).map(ReadDimension::Radial)
                }
                6 => mark(),
                _ => None,
            },
            _ if object.kind == ObjectKind::LEADER => {
                self.leader(edits, id).map(ReadDimension::Leader)
            }
            _ => None,
        }
    }

    /// How the dimension, elevation mark or leader `id` of these lines, drawn now with `edits`,
    /// is kept; `None` for one taken out and for any other object drawn in Kečup.
    pub(super) fn kept_dimension<'e>(
        &self,
        edits: &'e UnderlayEdits,
        id: u32,
    ) -> Option<KeptDimension<'e>> {
        let object = self.objects.objects.get(super::index(id))?;
        if object.removed {
            return None;
        }
        let Some(added_by) = object.added_by else {
            return Some(match edits.redimensioned_objects.get(&id) {
                Some(dimension) => KeptDimension::Redimensioned(dimension),
                None => KeptDimension::AsRead {
                    scale: edits.moved_scale(id),
                },
            });
        };
        match edits.added.get(super::index(added_by))? {
            AddedObject::Redimensioned { dimension, .. } => {
                Some(KeptDimension::Redimensioned(dimension))
            }
            AddedObject::Copy { map, .. } => Some(KeptDimension::AsRead {
                scale: super::drawn::scale_of(map),
            }),
            drawn => Some(KeptDimension::Drawn(drawn)),
        }
    }

    /// The style a dimension of the drawing as read, object `id`, is drawn in: taken from
    /// what its block draws (the height and font of its text; arrows when it fills any, else
    /// ticks) with the other sizes in Peťo's proportions to that height; and every text it
    /// draws.
    pub(super) fn read_dimension_style(
        &self,
        id: u32,
        children: &Children,
    ) -> (DimensionStyle, Vec<String>) {
        let children = children.get_or_init(|| self.children_index());
        let (shown, text, fills) = self.dimension_texts(id, children);
        // Peťo's style is 2.5 mm text at 1 : 50; the drawing's text gives its scale.
        let mut style = DimensionStyle::for_scale(text.map_or(50.0, |(height, _)| height / 2.5));
        // A text its block sets in a font Kečup draws stays in it, drawn anew.
        style.font = text.map_or_else(Default::default, |(_, font)| font);
        if fills {
            style.mark = DimensionMark::Arrow;
        }
        (style, shown)
    }

    /// Every text object `id`, a dimension as read, and what its block placed draw, the
    /// height and font of the first, and whether they fill any area; `children` as
    /// [`Self::children_index`] gives them.
    pub(super) fn dimension_texts(
        &self,
        id: u32,
        children: &[Vec<u32>],
    ) -> (Vec<String>, Option<(f64, TextFont)>, bool) {
        let mut text = None;
        let mut shown = Vec::new();
        let mut fills = false;
        let mut queue = vec![id];
        while let Some(at) = queue.pop() {
            let Some(own) = self.objects.objects.get(super::index(at)) else {
                continue;
            };
            for part in &own.parts {
                let Some(layer) = self.layers.get(super::index(part.layer)) else {
                    continue;
                };
                let texts = super::index(part.texts.start)..super::index(part.texts.end);
                for drawn in (layer.texts.get(texts).into_iter().flatten())
                    .filter(|text| text.height_mm > 0.0)
                {
                    text.get_or_insert((drawn.height_mm, drawn.face.font));
                    shown.push(drawn.text.clone());
                }
                fills |= part.fills.start < part.fills.end;
            }
            queue.extend(children.get(super::index(at)).into_iter().flatten());
        }
        (shown, text, fills)
    }

    /// The `style` of a new dimension of the drawing, of an angle or a length, with its
    /// number written as most of the drawing's own write theirs (R1223og-AN-13): the length
    /// of the model in the unit theirs is in, `style` counting a millimetre of a line for as
    /// many as it spans in the drawing as placed.
    #[must_use]
    pub fn new_dimension_style(&self, angle: bool, style: DimensionStyle) -> DimensionStyle {
        let value = ValueFormat {
            factor: 1.0,
            ..style.value
        };
        let plain = DimensionStyle { value, ..style };
        (self.dimension_numbers()).new_style(angle, style.value.factor, plain)
    }

    /// Whether the drawing's own dimensions show the lengths of the model once it is placed
    /// `scale` times larger, as those of a plan plotted at 1 : 100 do at 100: one that goes
    /// on from them counts as they do then.
    #[must_use]
    pub fn numbers_are_true_at(&self, scale: f64) -> bool {
        self.dimension_numbers().are_true_at(scale)
    }

    /// The scale of the drawing of `underlay` at which its linear dimension `object`,
    /// `dimension` now, shows the length of the model: as placed for one drawn in Kečup, 1
    /// for one read, which shows the number of its drawing, unless that is plotted to
    /// scale. A read one that was edited and pasted counts as many times more than the one
    /// it copies as the drawing grew between the copy and the paste. These are the lines
    /// of the drawing now, `read` those it was read with.
    #[must_use]
    pub fn counts_the_model_at(
        &self,
        read: &Self,
        underlay: &Underlay,
        object: u32,
        dimension: &LinearDimension,
    ) -> f64 {
        let (placed, edits) = (underlay.scale(), &underlay.edits);
        let as_read = if self.numbers_are_true_at(placed) {
            placed
        } else {
            1.0
        };
        let own = self.objects.objects.get(super::index(object));
        let added = (own.and_then(|own| own.added_by))
            .and_then(|added_by| edits.added.get(super::index(added_by)));
        match added {
            Some(AddedObject::Dimension { .. }) => placed,
            Some(AddedObject::Redimensioned { of, .. }) => {
                let original = (self.linear_dimension(edits, *of))
                    .or_else(|| read.linear_dimension(&UnderlayEdits::default(), *of));
                original.map_or(as_read, |original| {
                    as_read * dimension.style.value.factor / original.style.value.factor
                })
            }
            _ => as_read,
        }
    }

    /// How the dimensions of the drawing as read write their numbers.
    pub(super) fn dimension_numbers(&self) -> &Numbers {
        self.dimension_numbers.get_or_init(|| Numbers::of(self))
    }
}

impl ObjectDetail {
    /// The same with the text a dimension is given as the drawing shows it, without its
    /// codes (`%%c`, `\\A1;`); `<>` alone is no text given.
    pub(super) fn with_plain_override(&self) -> Self {
        let mut plain = self.clone();
        if let Self::Dimension { text_override, .. } = &mut plain {
            *text_override = crate::import::dxf::text::shown_text(text_override);
            if text_override == "<>" {
                text_override.clear();
            }
        }
        plain
    }
}
