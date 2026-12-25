//! Quick dimensions of a drawing (Peťo Brieda 2026-12-08, bod 9), as AutoCAD's QDIM: the
//! objects picked give the points a chain of dimensions measures — the corners of lines and
//! polylines of straight sides, the ends of arcs and other curves, the centres of circles —
//! and one point where the dimension line goes draws the chain along X or Y, each dimension
//! from one point to the next, all on one line, as one Undo step.

use super::dimension::{DimensionStyle, LinearDimension};
use super::drawn::{AddedObject, DrawnShape};
use super::edits::{UnderlayEdits, UnderlayObjectError, drawable_layer, with_edits_on};
use super::object_query::ObjectIndex;
use super::objects::ObjectDetail;
use super::trim::circles_of;
use super::{UnderlayId, UnderlayLines, UnderlayPlanError};
use crate::document::{CommandBatch, Snapshot};

/// Points closer than this along the chain, in the drawing's millimetres, are one point:
/// no dimension between them would have a direction.
const SAME_POINT_MM: f64 = ketchup_tolerance::MIN_DIMENSION_MM;

/// The points a quick dimension measures of object `id`, in the millimetres of the drawing:
/// every corner of a line or a polyline of straight sides, the centre of a circle, the ends
/// of any other run it draws itself; none of a text, hatch, insert or dimension.
#[must_use]
pub fn dimensioned_points(
    index: &ObjectIndex<'_>,
    lines: &UnderlayLines,
    edits: &UnderlayEdits,
    id: u32,
) -> Vec<[f64; 2]> {
    let Some(object) = index.object(id) else {
        return Vec::new();
    };
    let kind = object.kind.name();
    if kind == "CIRCLE" {
        // Its own centre: the middle of its bounds is that of the chords it is drawn by.
        return (circles_of(index, lines, edits, id).into_iter())
            .map(|(center, _)| center)
            .collect();
    }
    if !matches!(
        kind,
        "LINE" | "ARC" | "ELLIPSE" | "SPLINE" | "LWPOLYLINE" | "POLYLINE"
    ) {
        return Vec::new();
    }
    let added = object
        .added_by
        .and_then(|added_by| edits.added.get(super::index(added_by)));
    let straight = kind == "LINE"
        || object.detail == ObjectDetail::Corners
        || matches!(
            added,
            Some(
                AddedObject::Drawn {
                    shape: DrawnShape::Polyline { .. },
                    ..
                } | AddedObject::Reshaped { .. }
            )
        );
    let mut points = Vec::new();
    for run in index.own_polylines(id) {
        match (straight, run.first(), run.last()) {
            (true, _, _) => points.extend_from_slice(run),
            (false, Some(first), Some(last)) => points.extend([*first, *last]),
            _ => {}
        }
    }
    points
}

/// The chain of dimensions measuring `points` with their line through `line_mm`: along X
/// when `line_mm` lies further above or below the points than beside them, along Y the
/// other way round, and along the longer of their spans when it lies among them. Points at
/// one place along the chain count once, by the one nearest the line. Empty for fewer than
/// two places.
#[must_use]
pub fn quick_dimensions(
    points: &[[f64; 2]],
    line_mm: [f64; 2],
    style: DimensionStyle,
) -> Vec<LinearDimension> {
    let Some(first) = points.first() else {
        return Vec::new();
    };
    let (low, high) = points.iter().fold((*first, *first), |(low, high), p| {
        (
            [low[0].min(p[0]), low[1].min(p[1])],
            [high[0].max(p[0]), high[1].max(p[1])],
        )
    });
    let half = [(high[0] - low[0]) / 2.0, (high[1] - low[1]) / 2.0];
    let middle = [(low[0] + high[0]) / 2.0, (low[1] + high[1]) / 2.0];
    let beside = ((line_mm[0] - middle[0]).abs() - half[0]).max(0.0);
    let above = ((line_mm[1] - middle[1]).abs() - half[1]).max(0.0);
    let horizontal = if above == beside {
        half[0] >= half[1]
    } else {
        above > beside
    };
    let (along, across, angle) = if horizontal {
        (0, 1, 0.0)
    } else {
        (1, 0, 90.0)
    };
    let mut sorted = points.to_vec();
    sorted.sort_by(|a, b| a[along].total_cmp(&b[along]));
    let mut places: Vec<[f64; 2]> = Vec::new();
    for point in sorted {
        match places.last_mut() {
            Some(last) if (point[along] - last[along]).abs() <= SAME_POINT_MM => {
                if (point[across] - line_mm[across]).abs() < (last[across] - line_mm[across]).abs()
                {
                    *last = point;
                }
            }
            _ => places.push(point),
        }
    }
    places
        .windows(2)
        .map(|pair| LinearDimension::new(pair[0], pair[1], line_mm, angle, style))
        .filter(LinearDimension::is_valid)
        .collect()
}

/// One batch, so one Undo step, that draws `dimensions` as new objects on the layer named
/// `layer` of the drawing of underlay `id`, in their order.
pub fn plan_underlay_dimensions(
    snapshot: &Snapshot,
    id: UnderlayId,
    layer: &str,
    dimensions: Vec<LinearDimension>,
) -> Result<CommandBatch, UnderlayObjectError> {
    let underlay = snapshot
        .underlay(id)
        .ok_or(UnderlayObjectError::Plan(UnderlayPlanError::NotFound(id)))?;
    drawable_layer(underlay, layer)?;
    if dimensions.is_empty() || !dimensions.iter().all(LinearDimension::is_valid) {
        return Err(UnderlayObjectError::InvalidDimension);
    }
    let mut edits = underlay.edits.clone();
    edits.added.extend(
        dimensions
            .into_iter()
            .map(|dimension| AddedObject::Dimension {
                layer: layer.to_owned(),
                dimension,
            }),
    );
    with_edits_on(snapshot, underlay, edits, layer)
}
