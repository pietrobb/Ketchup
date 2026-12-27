//! The objects of a drawing read as an underlay ([`crate::underlay::objects`]): each entity
//! read is one, with its kind, handle and layer, and claims the lines, texts and fills it
//! drew. An insert or a dimension also places the objects of its block as its children,
//! their details carried to where it places them. What an object holds beyond that is
//! read from its record and never refuses the entity: a value it cannot read is left out.

use super::style::UNCLAIMED;
use super::*;
use crate::tolerance::APPROXIMATION;
use crate::underlay::dimension::apart;
use crate::underlay::objects::{Affine, ObjectDetail, ObjectKind};
use ketchup_geometry::linalg::{dot2, sub2};

/// An object as read, in the coordinates of what it was read in (the drawing or a block).
#[derive(Clone)]
pub(super) struct SourceObject {
    pub(super) kind: ObjectKind,
    pub(super) handle: u64,
    pub(super) layer: String,
    /// An object read before it with it.
    pub(super) parent: Option<u32>,
    pub(super) detail: ObjectDetail,
    /// Of a dimension that names one, what a millimetre it measures counts for.
    pub(super) dimension_factor: Option<f64>,
}

/// Where an insert places the points of its block, as [`super::place_point`] does: from
/// `base_mm`, scaled, turned and moved to `insertion_mm`.
pub(super) fn placement(
    base_mm: [f64; 2],
    insertion_mm: [f64; 2],
    scale: [f64; 2],
    rotation_sin: f64,
    rotation_cos: f64,
) -> Affine {
    let linear = [
        [rotation_cos * scale[0], -rotation_sin * scale[1]],
        [rotation_sin * scale[0], rotation_cos * scale[1]],
    ];
    [0, 1].map(|row| {
        let moved = linear[row][0] * base_mm[0] + linear[row][1] * base_mm[1];
        [linear[row][0], linear[row][1], insertion_mm[row] - moved]
    })
}

/// Whether the LWPOLYLINE `record`, read as `profiles`, draws its vertices as they are
/// ([`ObjectDetail::Corners`]): one profile of straight sides only, one side for each
/// vertex but the last of an open one (none repeated and dropped), seen from above.
fn corners_are_points(record: &[DxfPair<'_>], profiles: &[OrderedProfile]) -> bool {
    let [profile] = profiles else {
        return false;
    };
    let vertices = record.iter().filter(|pair| pair.code == 10).count();
    let sides = if profile.closed {
        vertices
    } else {
        vertices.saturating_sub(1)
    };
    let from_above = parse_optional_number(record, 230)
        .ok()
        .flatten()
        .is_none_or(|z| z > 0.0);
    from_above
        && profile.segments.len() == sides
        && profile
            .segments
            .iter()
            .all(|segment| matches!(segment, ProfileSegment::Line { .. }))
}

/// Makes an entity of `kind` that could not be read an object that draws nothing: it is
/// still an entity of the drawing, and an edit of a drawing without handles finds each
/// entity by its place among the objects (review 2026-11-01 CD-101). What it placed
/// before it failed is not its.
pub(super) fn claim_unread(output: &mut ParsedEntities, kind: &str, record: &[DxfPair<'_>]) {
    output.placements.clear();
    let Some(kind) = ObjectKind::from_dxf(kind) else {
        return;
    };
    let handle = parse_optional_text(record, 5)
        .ok()
        .flatten()
        .and_then(|handle| u64::from_str_radix(handle.trim(), 16).ok())
        .unwrap_or(0);
    output.objects.push(SourceObject {
        kind,
        handle,
        layer: parse_layer(record).unwrap_or_else(|_| "0".to_owned()),
        parent: None,
        detail: ObjectDetail::None,
        dimension_factor: None,
    });
}

/// Makes the entity of `kind` just read — its groups and what follows it up to its SEQEND
/// in `span` — an object of `output`, and gives it what it drew since `counts`; what an
/// insert or dimension placed from its block goes to the objects of the block, placed as
/// its children.
pub(super) fn claim(
    output: &mut ParsedEntities,
    counts: [usize; 4],
    kind: &str,
    span: &[DxfPair<'_>],
    blocks: Option<&BTreeMap<String, BlockDefinition>>,
    units: ImportUnitDecision,
) -> Result<(), DxfImportError> {
    let placements = std::mem::take(&mut output.placements);
    let placement = placements.first().map(|(map, _)| *map);
    let Some(object_kind) = ObjectKind::from_dxf(kind) else {
        return Ok(());
    };
    let places = matches!(kind, "INSERT" | "DIMENSION");
    // An entity that draws nothing (a line of no length) is still an object: an edit
    // of a drawing without handles finds each entity by its place among the objects
    // (review 2026-11-01 CD-101).
    let record_end = span
        .iter()
        .position(|pair| pair.code == 0)
        .unwrap_or(span.len());
    let (record, following) = span.split_at(record_end);
    let text = |code| parse_optional_text(record, code).ok().flatten();
    let handle = text(5)
        .and_then(|handle| u64::from_str_radix(handle.trim(), 16).ok())
        .unwrap_or(0);
    let detail = match kind {
        "INSERT" => insert_detail(record, following, placement),
        "DIMENSION" => dimension_detail(record, units),
        "LEADER" => leader_detail(record, units),
        "HATCH" => ObjectDetail::Hatch {
            pattern: parse_optional_string(record, 2)
                .ok()
                .flatten()
                .unwrap_or_default(),
            solid: parse_optional_i64(record, 70).ok().flatten() == Some(1),
            rings: output
                .fills
                .get_mut(counts[3])
                .map(|fill| std::mem::take(&mut fill.outline))
                .unwrap_or_default(),
            read: output
                .fills
                .get_mut(counts[3])
                .and_then(|fill| fill.read.take()),
        },
        "LWPOLYLINE"
            if corners_are_points(
                record,
                output.explicit_profiles.get(counts[1]..).unwrap_or(&[]),
            ) =>
        {
            ObjectDetail::Corners
        }
        _ => ObjectDetail::None,
    };
    let block = text(2)
        .and_then(|name| block_name_key(name).ok())
        .and_then(|key| blocks?.get(&key));
    // Each array copy owns its own child tree and geometry ranges. Nested inserts
    // then compose with that copy's map, not the first placement of the array.
    for copy in 0..placements.len().max(1) {
        let map = placements.get(copy).map(|(map, _)| *map);
        let start = placements.get(copy).map_or(counts, |(_, offset)| {
            std::array::from_fn(|axis| counts[axis] + offset[axis])
        });
        let end = placements
            .get(copy + 1)
            .map_or(output.counts(), |(_, offset)| {
                std::array::from_fn(|axis| counts[axis] + offset[axis])
            });
        let own = count(output.objects.len())?;
        let mut detail = detail.clone();
        if let ObjectDetail::Insert {
            transform, copies, ..
        } = &mut detail
        {
            if let Some(map) = map {
                *transform = map;
            }
            *copies = [1, 1];
        }
        output.objects.push(SourceObject {
            kind: object_kind,
            handle,
            layer: parse_layer(record)?,
            parent: None,
            detail,
            dimension_factor: (kind == "DIMENSION")
                .then(|| dimension_factor(record, units))
                .flatten(),
        });
        let children = own + 1;
        if let (true, Some(map), Some(block)) = (places, map, block) {
            for child in &block.objects {
                output.objects.push(SourceObject {
                    parent: Some(child.parent.map_or(own, |parent| parent + children)),
                    detail: child.detail.transformed(&map),
                    ..child.clone()
                });
            }
        }
        let assign = |object: &mut u32| {
            *object = if *object == UNCLAIMED {
                own
            } else {
                *object + children
            };
        };
        output.loose[start[0]..end[0]]
            .iter_mut()
            .for_each(|loose| assign(&mut loose.style.object));
        output.explicit_profiles[start[1]..end[1]]
            .iter_mut()
            .for_each(|profile| assign(&mut profile.style.object));
        output.texts[start[2]..end[2]]
            .iter_mut()
            .for_each(|text| assign(&mut text.style.object));
        output.fills[start[3]..end[3]]
            .iter_mut()
            .for_each(|fill| assign(&mut fill.style.object));
        if kind == "INSERT" && placements.len() <= 1 {
            claim_attributes(output, own, record, following, start[2]..end[2])?;
        }
    }
    Ok(())
}

/// Makes each ATTRIB that follows the INSERT `record`, object `own`, an object it placed,
/// with its handle and layer, and gives it its text among `texts` (capability review 1496):
/// a title block's field or a door's tag is a text one picks and changes alone.
fn claim_attributes(
    output: &mut ParsedEntities,
    own: u32,
    record: &[DxfPair<'_>],
    following: &[DxfPair<'_>],
    texts: std::ops::Range<usize>,
) -> Result<(), DxfImportError> {
    let first = count(output.objects.len())?;
    let insert_layer = parse_layer(record)?;
    let kind = ObjectKind::ATTRIB;
    let mut rest = following;
    while let Some((head, tail)) = rest.split_first() {
        let end = (tail.iter())
            .position(|pair| pair.code == 0)
            .unwrap_or(tail.len());
        let (attribute, after) = tail.split_at(end);
        if head.value.eq_ignore_ascii_case("ATTRIB") {
            let handle = parse_optional_text(attribute, 5)
                .ok()
                .flatten()
                .and_then(|handle| u64::from_str_radix(handle.trim(), 16).ok())
                .unwrap_or(0);
            // Read once already: the insert would have failed on an unreadable one.
            let layer = parse_layer(attribute)?;
            output.objects.push(SourceObject {
                kind,
                handle,
                layer: if layer == "0" {
                    insert_layer.clone()
                } else {
                    layer
                },
                parent: Some(own),
                detail: ObjectDetail::None,
                dimension_factor: None,
            });
        }
        rest = after;
    }
    let attributes = count(output.objects.len())? - first;
    for text in &mut output.texts[texts] {
        if let Some(attribute) = text.attribute.filter(|at| *at < attributes)
            && text.style.object == own
        {
            text.style.object = first + attribute;
        }
    }
    Ok(())
}

fn count(value: usize) -> Result<u32, DxfImportError> {
    u32::try_from(value)
        .map_err(|_out_of_range: std::num::TryFromIntError| DxfImportError::TooManyEntities)
}

/// The block an INSERT `record` places at `placement`, how often, and the tags and values
/// of the ATTRIBs that follow it.
fn insert_detail(
    record: &[DxfPair<'_>],
    following: &[DxfPair<'_>],
    placement: Option<Affine>,
) -> ObjectDetail {
    let copies = [70, 71].map(|code| {
        parse_optional_i64(record, code)
            .ok()
            .flatten()
            .and_then(|copies| u32::try_from(copies).ok())
            .unwrap_or(1)
    });
    let mut attributes = Vec::new();
    let mut rest = following;
    while let Some((head, tail)) = rest.split_first() {
        let end = tail
            .iter()
            .position(|pair| pair.code == 0)
            .unwrap_or(tail.len());
        let (attribute, after) = tail.split_at(end);
        if head.value.eq_ignore_ascii_case("ATTRIB") {
            let value = |code| {
                parse_optional_string(attribute, code)
                    .ok()
                    .flatten()
                    .unwrap_or_default()
            };
            attributes.push((value(2), value(1)));
        }
        rest = after;
    }
    ObjectDetail::Insert {
        block: parse_optional_string(record, 2)
            .ok()
            .flatten()
            .unwrap_or_default(),
        transform: placement.unwrap_or([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]),
        copies,
        attributes,
    }
}

/// The points, arrow, text height and MTEXT of a LEADER `record` drawn as it is read:
/// straight (72 0), a hook line (75 1) being the last piece of its points, as AutoCAD's
/// QLEADER draws its landing; [`ObjectDetail::None`] for a spline.
fn leader_detail(record: &[DxfPair<'_>], units: ImportUnitDecision) -> ObjectDetail {
    let whole = |code| parse_optional_i64(record, code).ok().flatten();
    if whole(72).unwrap_or(0) != 0 {
        return ObjectDetail::None;
    }
    let scale = units.millimetres_per_unit();
    // Points that do not read were refused with their error by its import (`parse_leader`).
    let points = match parse_spline_points(record, 10, 20, 30) {
        Ok(points) if points.len() >= 2 => points,
        _ => return ObjectDetail::None,
    };
    ObjectDetail::Leader {
        points_mm: points.iter().map(|[x, y]| [x * scale, y * scale]).collect(),
        arrow: whole(71) == Some(1),
        text_height_mm: parse_optional_number(record, 40)
            .ok()
            .flatten()
            .map_or(0.0, |height| height * scale),
        annotation: parse_optional_text(record, 340)
            .ok()
            .flatten()
            .and_then(|handle| u64::from_str_radix(handle.trim(), 16).ok())
            .unwrap_or(0),
    }
}

/// Puts point 10 of a rotated dimension, any point of its line along `angle_deg` (50),
/// where AutoCAD writes it: across from the second point measured (14), or from the first
/// (13) when the second lies on the line. The two then tell the way the line runs, which
/// the objects of an underlay do not keep (R1223og-AN-2).
fn lay_across(points_mm: &mut [(u8, [f64; 2])], angle_deg: f64) {
    let at = |code: u8| (points_mm.iter()).find_map(|(own, at)| (*own == code).then_some(*at));
    let (Some(line), Some(first), Some(second)) = (at(10), at(13), at(14)) else {
        return;
    };
    let (sin, cos) = angle_deg.to_radians().sin_cos();
    let foot = |point: [f64; 2]| {
        let t = dot2(sub2(point, line), [cos, sin]);
        [line[0] + t * cos, line[1] + t * sin]
    };
    let across = [second, first]
        .into_iter()
        .find(|point| apart(foot(*point), *point));
    if let Some(from) = across
        && let Some((_, line)) = points_mm.iter_mut().find(|(code, _)| *code == 10)
    {
        *line = foot(from);
    }
}

/// The type, measurement, text and definition points of a DIMENSION `record`.
fn dimension_detail(record: &[DxfPair<'_>], units: ImportUnitDecision) -> ObjectDetail {
    let number = |code| parse_optional_number(record, code).ok().flatten();
    let scale = units.millimetres_per_unit();
    let dimension_type = parse_optional_i64(record, 70)
        .ok()
        .flatten()
        .and_then(|flags| u8::try_from(flags & 7).ok())
        .unwrap_or(0);
    let angular = matches!(dimension_type, 2 | 5);
    // The drawing records an angle in radians.
    let measurement = number(42).map(|value| {
        if angular {
            value.to_degrees()
        } else {
            value * scale
        }
    });
    let mut points_mm = [10_u8, 11, 13, 14, 15, 16]
        .into_iter()
        .filter_map(|code| {
            let x = number(i16::from(code))?;
            let y = number(i16::from(code) + 10)?;
            Some((code, [x * scale, y * scale]))
        })
        .collect::<Vec<_>>();
    if dimension_type == 0 {
        // One that does not say runs along X, unless what it measures lies another way.
        let [first, second] = [13, 14]
            .map(|code| (points_mm.iter()).find_map(|(own, [x, _])| (*own == code).then_some(*x)));
        let level = (measurement.filter(|value| *value > 0.0))
            .zip(first.zip(second))
            .is_none_or(|(value, (first, second))| {
                ((second - first).abs() - value).abs() <= APPROXIMATION * value.max(1.0)
            });
        if let Some(angle_deg) = number(50).or(level.then_some(0.0)) {
            lay_across(&mut points_mm, angle_deg);
        }
    }
    ObjectDetail::Dimension {
        dimension_type,
        measurement,
        text_override: parse_optional_string(record, 1)
            .ok()
            .flatten()
            .unwrap_or_default(),
        points_mm,
    }
}

/// What a millimetre a DIMENSION `record` measures counts for by the DIMLFAC of its own
/// override (`DSTYLE` in the extended data of ACAD), if it has one.
fn dimension_factor(record: &[DxfPair<'_>], units: ImportUnitDecision) -> Option<f64> {
    let style = record
        .iter()
        .position(|pair| pair.code == 1000 && pair.value.trim() == "DSTYLE")?;
    // Each variable is its number, then its value; the braces are of code 1002.
    let mut variables = (record[style..].iter())
        .skip_while(|pair| pair.code != 1070)
        .take_while(|pair| pair.code != 1002);
    while let (Some(variable), Some(value)) = (variables.next(), variables.next()) {
        if variable.value.trim() == "144" && value.code == 1040 {
            // One it cannot read is left out, as the other values here are.
            return parse_number(value.value.trim())
                .ok()
                .map(|factor| factor / units.millimetres_per_unit());
        }
    }
    None
}
