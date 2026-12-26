//! Hatches of an underlay's drawing, read or drawn in Kečup, as live objects (Peťo
//! 2026-12-08, bod 11): their boundary, and whether painted solid or drawn in a line
//! pattern at a scale and angle, kept in [`UnderlayEdits::rehatched_objects`] as they are
//! now. A hatch so kept is drawn anew from it; moved, turned or scaled after, its pattern
//! goes with it.

use std::collections::BTreeSet;

use super::drawn::{AddedObject, DrawnShape, scale_of};
use super::edits::{
    UnderlayEdits, UnderlayObjectError, drawable_layer, top_level, with_edits, with_edits_on,
};
use super::hatch_pattern::{HatchPattern, MAX_DRAWN_DASHES, PatternError, pattern_pieces, turned};
use super::objects::{Affine, ObjectDetail, UnderlayObject, apply, ring_contains};
use super::{UnderlayId, UnderlayLines, UnderlayPlanError, index};
use crate::document::{CommandBatch, Snapshot};
use crate::tolerance::{DEFAULT_LINEAR_TOLERANCE_MM, NEGLIGIBLE, same_coordinate_mm};
use ketchup_geometry::linalg::{cross2, dot2, sub2};

/// The pattern name a drawing gives a solid fill.
pub const SOLID: &str = "SOLID";

/// What a hatch is now: the area inside an odd number of its rings, painted solid or drawn
/// in `pattern` at `scale`, turned by `angle_deg` about `origin_mm`.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Hatch {
    /// Each ring at least three points, not closed by a repeat.
    pub rings_mm: Vec<Vec<[f64; 2]>>,
    /// Its line pattern at scale 1 and angle 0; none paints it solid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<HatchPattern>,
    pub scale: f64,
    pub angle_deg: f64,
    /// Where the pattern's own origin lies: it moves with the hatch.
    pub origin_mm: [f64; 2],
}

impl Hatch {
    /// A solid fill of `rings`.
    #[must_use]
    pub fn solid(rings_mm: Vec<Vec<[f64; 2]>>) -> Self {
        Self {
            rings_mm,
            pattern: None,
            scale: 1.0,
            angle_deg: 0.0,
            origin_mm: [0.0; 2],
        }
    }

    /// Whether a drawing can hold it: rings of three finite points or more, the first of
    /// some area, a finite scale above zero, a finite angle and origin and a pattern that
    /// can be drawn.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        rings_are_valid(&self.rings_mm)
            && self.scale.is_finite()
            && self.scale > 0.0
            && self.angle_deg.is_finite()
            && self.origin_mm.iter().all(|value| value.is_finite())
            && self.pattern.as_ref().is_none_or(HatchPattern::is_valid)
    }

    /// The same once mapped by `map`, a similarity: its rings, the origin of its pattern,
    /// its scale and the angle the pattern's X axis turns to. A mirror turns the pattern,
    /// as it cannot mirror the lines of one.
    #[must_use]
    pub fn transformed(&self, map: &Affine) -> Self {
        let (sin, cos) = self.angle_deg.to_radians().sin_cos();
        let axis = [
            map[0][0] * cos + map[0][1] * sin,
            map[1][0] * cos + map[1][1] * sin,
        ];
        Self {
            rings_mm: self
                .rings_mm
                .iter()
                .map(|ring| ring.iter().map(|point| apply(map, *point)).collect())
                .collect(),
            pattern: self.pattern.clone(),
            scale: self.scale * scale_of(map),
            angle_deg: axis[1].atan2(axis[0]).to_degrees(),
            origin_mm: apply(map, self.origin_mm),
        }
    }

    /// The pattern's name, [`SOLID`] for a solid fill.
    #[must_use]
    pub fn pattern_name(&self) -> &str {
        self.pattern.as_ref().map_or(SOLID, |pattern| &pattern.name)
    }

    /// The dashes its pattern draws in its area, none for a solid fill; refused past
    /// [`MAX_DRAWN_DASHES`].
    pub fn dashes(&self) -> Result<Vec<[[f64; 2]; 2]>, PatternError> {
        let Some(pattern) = &self.pattern else {
            return Ok(Vec::new());
        };
        let mut lines = pattern.placed(self.scale, self.angle_deg);
        for line in &mut lines {
            line.base_mm = [
                line.base_mm[0] + self.origin_mm[0],
                line.base_mm[1] + self.origin_mm[1],
            ];
        }
        pattern_pieces(&self.rings_mm, &lines, MAX_DRAWN_DASHES)
    }

    pub(super) fn detail(&self) -> ObjectDetail {
        ObjectDetail::Hatch {
            pattern: self.pattern_name().to_owned(),
            solid: self.pattern.is_none(),
            rings: self.rings_mm.clone(),
            read: None,
        }
    }
}

/// Whether `rings` bound a hatch: one or more, each of three finite points or more, the
/// first of some area.
#[must_use]
pub fn rings_are_valid(rings: &[Vec<[f64; 2]>]) -> bool {
    let area = |ring: &Vec<[f64; 2]>| {
        let mut twice = 0.0;
        for (at, point) in ring.iter().enumerate() {
            twice += cross2(*point, ring[(at + 1) % ring.len()]);
        }
        twice.abs() / 2.0
    };
    !rings.is_empty()
        && rings
            .iter()
            .all(|ring| ring.len() >= 3 && ring.iter().flatten().all(|value| value.is_finite()))
        && area(&rings[0]) > NEGLIGIBLE
}

/// Whether `object` is a hatch, which alone takes a [`Hatch`].
#[must_use]
pub fn is_hatch(object: &UnderlayObject) -> bool {
    object.kind.name() == "HATCH"
}

/// What hatch object `object_id` of `lines`, the lines of an underlay drawn with `edits`,
/// is now: as kept in `edits`, or else its boundary, solid or drawn in the pattern the
/// drawing laid in it, at its scale and angle: the one of `known` of its name when the
/// drawing drew just that, else as the drawing drew it (R1223og-AN-1). `None` for an object
/// that is no hatch. A pattern of no lines kept is left `None` ([`is_kept_as_read`]).
#[must_use]
pub fn hatch_of(
    lines: &UnderlayLines,
    edits: &UnderlayEdits,
    object_id: u32,
    known: &[HatchPattern],
) -> Option<Hatch> {
    if let Some(hatch) = edits.rehatched_objects.get(&object_id) {
        return Some(hatch.clone());
    }
    let object = lines.objects().objects.get(index(object_id))?;
    let ObjectDetail::Hatch {
        pattern,
        rings,
        read,
        ..
    } = &object.detail
    else {
        return None;
    };
    let mut hatch = Hatch::solid(rings.clone());
    if let Some(read) = read {
        let own = HatchPattern {
            name: pattern.clone(),
            description: String::new(),
            lines: read.unit_lines(),
        };
        let known = known
            .iter()
            .filter(|known| known.name.eq_ignore_ascii_case(pattern))
            .find_map(|known| Some((known.clone(), known.laid_as(&own)?)));
        if let Some((known, base)) = known {
            hatch.pattern = Some(known);
            hatch.origin_mm = turned(base, read.scale, read.angle_deg);
        } else if own.is_valid() {
            hatch.pattern = Some(own);
        }
        if hatch.pattern.is_some() {
            hatch.scale = read.scale;
            hatch.angle_deg = read.angle_deg;
        }
    }
    Some(hatch)
}

/// Whether hatch `object`, now `hatch` ([`hatch_of`]), is drawn in a pattern whose lines
/// Kečup does not have: it stays as it was read, for nothing can draw it anew.
#[must_use]
pub fn is_kept_as_read(object: &UnderlayObject, hatch: &Hatch) -> bool {
    hatch.pattern.is_none()
        && matches!(&object.detail, ObjectDetail::Hatch { pattern, solid: false, .. } if pattern != SOLID)
}

/// One batch, so one Undo step, that makes the hatch object `object_id` of the drawing of
/// underlay `id`, whose lines as drawn now are `lines`, `hatch`.
pub fn plan_underlay_hatch_edit(
    snapshot: &Snapshot,
    id: UnderlayId,
    lines: &UnderlayLines,
    object_id: u32,
    hatch: Hatch,
) -> Result<CommandBatch, UnderlayObjectError> {
    let underlay = snapshot
        .underlay(id)
        .ok_or(UnderlayObjectError::Plan(UnderlayPlanError::NotFound(id)))?;
    let objects = &lines.objects().objects;
    if objects.is_empty() {
        return Err(UnderlayObjectError::NoObjects);
    }
    if !is_hatch(top_level(objects, object_id)?) {
        return Err(UnderlayObjectError::NotAHatch(object_id));
    }
    if !hatch.is_valid() {
        return Err(UnderlayObjectError::InvalidHatch);
    }
    hatch.dashes().map_err(UnderlayObjectError::HatchTooDense)?;
    let mut edits = underlay.edits.clone();
    edits.rehatched_objects.insert(object_id, hatch);
    Ok(with_edits(underlay, edits))
}

/// One batch, so one Undo step, that draws `hatch` as a new HATCH on the layer named
/// `layer` of the drawing of underlay `id`, whose lines as drawn now are `lines`: its
/// rings, and its pattern, scale and angle unless it is solid. `outlined`, each ring is
/// drawn there too as a closed polyline the hatch then follows (Peťo 2026-12-11, bod 11:
/// an area drawn in the model has no lines in the drawing).
pub fn plan_underlay_hatch_drawing(
    snapshot: &Snapshot,
    id: UnderlayId,
    lines: &UnderlayLines,
    layer: &str,
    hatch: Hatch,
    outlined: bool,
) -> Result<CommandBatch, UnderlayObjectError> {
    let underlay = snapshot
        .underlay(id)
        .ok_or(UnderlayObjectError::Plan(UnderlayPlanError::NotFound(id)))?;
    drawable_layer(underlay, layer)?;
    if !hatch.is_valid() {
        return Err(UnderlayObjectError::InvalidHatch);
    }
    hatch.dashes().map_err(UnderlayObjectError::HatchTooDense)?;
    let mut edits = underlay.edits.clone();
    let outlines = outlined.then_some(&hatch.rings_mm).into_iter().flatten();
    for ring in outlines {
        edits.added.push(AddedObject::Drawn {
            layer: layer.to_owned(),
            shape: DrawnShape::Polyline {
                points_mm: ring.clone(),
                closed: true,
            },
        });
    }
    // The hatch comes after those drawn now and its outlines, of ids a drawing keeps in a
    // u32.
    let outline_count = if outlined { hatch.rings_mm.len() } else { 0 };
    let added = u32::try_from(lines.objects().objects.len() + outline_count).unwrap_or(u32::MAX);
    edits.added.push(AddedObject::Drawn {
        layer: layer.to_owned(),
        shape: DrawnShape::Hatch {
            rings_mm: hatch.rings_mm.clone(),
        },
    });
    if hatch.pattern.is_some() {
        edits.rehatched_objects.insert(added, hatch);
    }
    with_edits_on(snapshot, underlay, edits, layer)
}

/// The corners of a closed polyline before it was changed and after, one for each.
pub(super) type MovedOutline = (Vec<[f64; 2]>, Vec<[f64; 2]>);

/// Whether `p` and `q` are one point of a drawing.
pub(super) fn same(p: [f64; 2], q: [f64; 2]) -> bool {
    same_coordinate_mm(p[0], q[0]) && same_coordinate_mm(p[1], q[1])
}

/// Where the point `point` of the polyline `before` goes as that becomes `after`: a corner
/// with the corner, one on a side along it, at the same fraction of the side; `None` off it.
fn followed((before, after): &MovedOutline, point: [f64; 2]) -> Option<[f64; 2]> {
    if let Some(corner) = before.iter().position(|at| same(*at, point)) {
        return after.get(corner).copied();
    }
    (0..before.len()).find_map(|side| {
        let next = (side + 1) % before.len();
        let t = along_side([before[side], before[next]], point)?;
        Some(at_share([*after.get(side)?, *after.get(next)?], t))
    })
}

/// How far along the straight piece `side` the point `point` of it lies: 0 at its first end,
/// 1 at its other; `None` off it and for one of no length.
pub(super) fn along_side(side: [[f64; 2]; 2], point: [f64; 2]) -> Option<f64> {
    let way = sub2(side[1], side[0]);
    let length2 = dot2(way, way);
    if length2 == 0.0 {
        return None;
    }
    let share = (dot2(sub2(point, side[0]), way) / length2).clamp(0.0, 1.0);
    same(at_share(side, share), point).then_some(share)
}

/// The point `share` of the way along the straight piece `side`.
pub(super) fn at_share([from, to]: [[f64; 2]; 2], share: f64) -> [f64; 2] {
    [
        from[0] + share * (to[0] - from[0]),
        from[1] + share * (to[1] - from[1]),
    ]
}

/// Keeps in `edits` each hatch of `lines` with a ring through all the corners of one of
/// `outlines` as it was, in any order, with those corners where they are after (Peťo
/// 2026-12-11, bod 11: a hatch follows the polyline around it). Its other points on a side
/// go along that side; those off the polylines, where another shape cuts into the area, stay
/// (capability review run 1533: a footing crossing the side). Outlines all moved whole by
/// `whole` take what they hold of the area along, such a notch too, and leave a hatch it
/// would tear as it is ([`moved_whole`]). A hatch whose pattern Kečup
/// cannot draw anew ([`is_kept_as_read`]) stays as it is, and so do those of `but`. The
/// outlines are changed together, so one that comes to lie where another was leaves the
/// hatch of that one to it.
pub(super) fn follow_boundaries(
    edits: &mut UnderlayEdits,
    lines: &UnderlayLines,
    outlines: &[MovedOutline],
    but: &BTreeSet<u32>,
    known: &[HatchPattern],
    whole: Option<&Affine>,
) {
    if outlines.is_empty() {
        return;
    }
    for (object, id) in lines.objects().objects.iter().zip(0_u32..) {
        if object.removed || object.parent.is_some() || !is_hatch(object) || but.contains(&id) {
            continue;
        }
        let Some(mut hatch) = hatch_of(lines, edits, id, known) else {
            continue;
        };
        if is_kept_as_read(object, &hatch) {
            continue;
        }
        if let Some(map) = whole {
            if let Some(rings_mm) = moved_whole(&hatch.rings_mm, outlines, map) {
                hatch.rings_mm = rings_mm;
                if hatch.is_valid() {
                    edits.rehatched_objects.insert(id, hatch);
                }
            }
            continue;
        }
        let mut follows = false;
        for ring in &mut hatch.rings_mm {
            let around = (outlines.iter())
                .filter(|(before, _)| {
                    (before.iter()).all(|at| ring.iter().any(|point| same(*at, *point)))
                })
                .collect::<Vec<_>>();
            for point in ring.iter_mut() {
                *point = (around.iter())
                    .find_map(|outline| followed(outline, *point))
                    .unwrap_or(*point);
            }
            follows |= !around.is_empty();
        }
        if follows && hatch.is_valid() {
            edits.rehatched_objects.insert(id, hatch);
        }
    }
}

/// `rings` of a hatch as the closed polylines `outlines` they run through are moved whole by
/// `map`; `None` when none of them is, or when the hatch would be torn: a point that stays
/// and one that goes would no longer lie along the side between them. A ring through all the
/// corners of an outline goes with it, and so does what cuts into it there or bounds a hole
/// in it, unless the hole lies in it still.
fn moved_whole(
    rings: &[Vec<[f64; 2]>],
    outlines: &[MovedOutline],
    map: &Affine,
) -> Option<Vec<Vec<[f64; 2]>>> {
    let within = |outline: &MovedOutline, point: [f64; 2]| {
        followed(outline, point).is_some() || ring_contains(&outline.0, point)
    };
    let through = |ring: &[[f64; 2]], outline: &MovedOutline| {
        (outline.0.iter()).all(|at| ring.iter().any(|point| same(*at, *point)))
    };
    let around = (outlines.iter())
        .filter(|outline| rings.iter().any(|ring| through(ring, outline)))
        .collect::<Vec<_>>();
    if around.is_empty() {
        return None;
    }
    let mut moved = Vec::with_capacity(rings.len());
    for ring in rings {
        let own = (outlines.iter()).any(|outline| through(ring, outline));
        let goes = (ring.iter())
            .map(|point| {
                if own {
                    (outlines.iter()).any(|outline| followed(outline, *point).is_some())
                        || (around.iter()).any(|outline| within(outline, *point))
                } else {
                    // A hole of an area that goes stays while it is one.
                    (around.iter()).any(|outline| {
                        ring.iter().all(|point| within(outline, *point))
                            && !ring.iter().all(|point| ring_contains(&outline.1, *point))
                    })
                }
            })
            .collect::<Vec<_>>();
        let after = (ring.iter().zip(&goes))
            .map(|(point, goes)| if *goes { apply(map, *point) } else { *point })
            .collect::<Vec<_>>();
        let torn = (0..ring.len()).any(|at| {
            let next = (at + 1) % ring.len();
            let side = |ring: &[[f64; 2]]| sub2(ring[next], ring[at]);
            let (was, now) = (side(ring), side(&after));
            let off = cross2(was, now).abs() > DEFAULT_LINEAR_TOLERANCE_MM * dot2(was, was).sqrt();
            goes[at] != goes[next] && (off || dot2(was, now) < 0.0)
        });
        if torn {
            return None;
        }
        moved.push(after);
    }
    Some(moved)
}

/// Whether every hatch change of `edits` is one a drawing can hold.
pub(super) fn are_valid(edits: &UnderlayEdits) -> bool {
    edits.rehatched_objects.values().all(Hatch::is_valid)
}

impl UnderlayLines {
    /// Draws each hatch object of `edits.rehatched_objects` not taken out anew as it is
    /// now, on the layer and in the style it was drawn: solid, or its pattern's dashes. A
    /// pattern past [`MAX_DRAWN_DASHES`], which a plan refuses, draws its rings' outline.
    pub(super) fn rehatched(&mut self, edits: &UnderlayEdits) {
        let mut redrawn = Vec::new();
        for (id, hatch) in &edits.rehatched_objects {
            let Some(object) = self.objects.objects.get(index(*id)) else {
                continue;
            };
            if object.removed || !is_hatch(object) {
                continue;
            }
            let Some(part) = object.parts.first() else {
                continue;
            };
            redrawn.push((*id, index(part.layer), self.part_style(part), hatch));
        }
        if redrawn.is_empty() {
            return;
        }
        let mut gone = vec![false; self.objects.objects.len()];
        for (id, ..) in &redrawn {
            gone[index(*id)] = true;
        }
        self.cut(&gone);
        for (id, layer, style, hatch) in redrawn {
            self.objects.objects[index(id)].detail = hatch.detail();
            self.draw_hatch(id, layer, style, hatch);
        }
    }

    /// The style the first piece of `part` is drawn in: its first fill's, or its first
    /// line's.
    fn part_style(&self, part: &super::objects::ObjectPart) -> u32 {
        let Some(layer) = self.layers.get(index(part.layer)) else {
            return 0;
        };
        if !part.fills.is_empty()
            && let Some(fill) = layer.fills.get(index(part.fills.start))
        {
            return fill.style;
        }
        let start = index(part.points.start);
        let polyline = layer.ends.partition_point(|&end| end <= start);
        layer.styles.get(polyline).copied().unwrap_or(0)
    }
}
