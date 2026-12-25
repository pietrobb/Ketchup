//! The points of dimensions that lie on nothing any more (R1223og-AN-G1): a drawing keeps no
//! link from a dimension to what it measures, so a point is loose when it lies on no line,
//! arc, circle or centre of any drawing. Asked about are the dimensions drawn or changed in
//! Kečup; of those only read, a point is loose only when it lay on something in the drawing
//! as read, since files hold many a little off their lines. A leader measures nothing.

use std::sync::Arc;

use super::dimension_places::{across_vertex, beside_vertex, lie_on};
use super::follow_dimensions::measured_points;
use super::object_query::{ObjectIndex, ObjectTree};
use super::objects::ObjectDetail;
use super::read_dimension::ReadDimension;
use super::rehatch::same;
use super::{Underlay, UnderlayId, UnderlayLines};

/// A drawing as it is shown: its lines now, with the tree of their objects, and as read.
#[derive(Clone)]
pub struct ShownDrawing<'a> {
    pub underlay: &'a Underlay,
    pub lines: Arc<UnderlayLines>,
    pub tree: Arc<ObjectTree>,
    pub read: Arc<UnderlayLines>,
}

/// A point that a dimension or elevation mark of a drawing measures.
#[derive(Clone, Debug, PartialEq)]
pub struct MeasuredEnd {
    pub underlay: UnderlayId,
    pub object: u32,
    /// Which of its points: the first or second of a linear dimension or of an angle's arms.
    pub end: usize,
    /// Where it lies, in the millimetres of the drawing's lines.
    pub point_mm: [f64; 2],
    /// The points of which one on a line is enough: itself, and for an arm of an angle those
    /// along it and across its vertex.
    places_mm: Vec<[f64; 2]>,
    /// Where it lay in the drawing as read, for a point not changed in Kečup itself.
    as_read_mm: Option<[f64; 2]>,
}

/// The points that the dimensions and elevation marks of `drawing` measure.
#[must_use]
pub fn measured_ends(drawing: &ShownDrawing<'_>) -> Vec<MeasuredEnd> {
    let underlay = drawing.underlay;
    let mut ends = Vec::new();
    for (object, id) in drawing.lines.objects().objects.iter().zip(0_u32..) {
        let ObjectDetail::Dimension {
            dimension_type,
            points_mm,
            ..
        } = &object.detail
        else {
            continue;
        };
        if object.removed || object.parent.is_some() {
            continue;
        }
        let as_read = (object.added_by.is_none())
            .then(|| drawing.read.objects().objects.get(super::index(id)))
            .flatten()
            .map_or_else(Vec::new, |read| match &read.detail {
                ObjectDetail::Dimension { points_mm, .. } => {
                    measured_points(*dimension_type, points_mm)
                }
                _ => Vec::new(),
            });
        let mut add = |end, point_mm, places_mm: Vec<[f64; 2]>, as_read_mm| {
            ends.push(MeasuredEnd {
                underlay: underlay.id,
                object: id,
                end,
                point_mm,
                places_mm,
                as_read_mm,
            });
        };
        let changed = underlay.edits.redimensioned_objects.contains_key(&id);
        if object.added_by.is_none() && !changed {
            let now = measured_points(*dimension_type, points_mm);
            for (end, (point, read)) in now.into_iter().zip(as_read).enumerate() {
                add(end, point, vec![point], Some(read));
            }
            continue;
        }
        // A point of one changed that is where it was read counts as read still.
        let mut add = |end, point: [f64; 2], places_mm| {
            let as_read_mm = as_read.iter().copied().find(|read| same(*read, point));
            add(end, point, places_mm, as_read_mm);
        };
        match (drawing.lines).redrawn(&underlay.edits, id, underlay.scale()) {
            Some(ReadDimension::Linear(own)) => {
                for (end, point) in [own.first_mm, own.second_mm].into_iter().enumerate() {
                    add(end, point, vec![point]);
                }
            }
            Some(ReadDimension::Angular(own)) => {
                for (end, arm) in [own.first_mm, own.second_mm].into_iter().enumerate() {
                    let mut places = vec![arm, across_vertex(own.vertex_mm, arm)];
                    places.extend(beside_vertex(own.vertex_mm, arm));
                    add(end, arm, places);
                }
            }
            Some(ReadDimension::Radial(own)) => add(0, own.chord_mm, vec![own.chord_mm]),
            Some(ReadDimension::Elevation(own)) => add(0, own.point_mm, vec![own.point_mm]),
            Some(ReadDimension::Leader(_)) | None => {}
        }
    }
    ends
}

/// Those points of the dimensions of `drawings`, all the drawings of a document, that lie on
/// nothing in any of them. A drawing standing as a view is asked alone.
#[must_use]
pub fn loose_ends(drawings: &[ShownDrawing<'_>]) -> Vec<MeasuredEnd> {
    let index = |drawing: &ShownDrawing<'_>, points: &[[f64; 2]]| {
        let index = ObjectIndex::with_tree(&drawing.lines, Arc::clone(&drawing.tree));
        lie_on(points, &index, &drawing.lines, &drawing.underlay.edits)
    };
    let mut loose = Vec::new();
    for (at, drawing) in drawings.iter().enumerate() {
        // Nothing of a drawing shown as read came to lie on nothing since.
        if drawing.underlay.edits.draws_as_read() {
            continue;
        }
        let mut ends = measured_ends(drawing);
        ends = still_loose(ends, |points| index(drawing, points));
        let as_read = |end: &MeasuredEnd| end.as_read_mm.is_some();
        if ends.iter().any(as_read) {
            let held = lie_on(
                &(ends.iter())
                    .map(|end| end.as_read_mm.unwrap_or(end.point_mm))
                    .collect::<Vec<_>>(),
                &ObjectIndex::new(&drawing.read),
                &drawing.read,
                &super::edits::UnderlayEdits::default(),
            );
            let mut held = held.into_iter();
            ends.retain(|end| held.next() == Some(true) || !as_read(end));
        }
        if drawing.underlay.lies_flat() {
            for (_, other) in (drawings.iter().enumerate())
                .filter(|(other, drawing)| *other != at && drawing.underlay.lies_flat())
            {
                ends = still_loose(ends, |points| {
                    let there = (points.iter())
                        .map(|point| {
                            other
                                .underlay
                                .to_local(drawing.underlay.to_document(*point))
                        })
                        .collect::<Vec<_>>();
                    index(other, &there)
                });
            }
        }
        loose.extend(ends);
    }
    loose
}

/// Those of `ends` none of whose places `held` holds.
fn still_loose(
    mut ends: Vec<MeasuredEnd>,
    held: impl Fn(&[[f64; 2]]) -> Vec<bool>,
) -> Vec<MeasuredEnd> {
    let places = (ends.iter().flat_map(|end| &end.places_mm))
        .copied()
        .collect::<Vec<_>>();
    if places.is_empty() {
        return ends;
    }
    let mut held = held(&places).into_iter();
    ends.retain(|end| {
        let held = held.by_ref().take(end.places_mm.len()).collect::<Vec<_>>();
        !held.contains(&true)
    });
    ends
}

/// Those of `after`, the loose points once an edit was made, that lay on something before it:
/// the same point was measured, and is not among `before`, those loose then. `drawings` are
/// the drawings before it.
#[must_use]
pub fn newly_loose<'a>(
    before: &[MeasuredEnd],
    after: &'a [MeasuredEnd],
    drawings: &[ShownDrawing<'_>],
) -> Vec<&'a MeasuredEnd> {
    let alike = |a: &MeasuredEnd, b: &MeasuredEnd| {
        (a.underlay, a.object, a.end) == (b.underlay, b.object, b.end)
            && same(a.point_mm, b.point_mm)
    };
    let new = (after.iter())
        .filter(|end| !before.iter().any(|was| alike(was, end)))
        .collect::<Vec<_>>();
    if new.is_empty() {
        return new;
    }
    let measured = drawings.iter().flat_map(measured_ends).collect::<Vec<_>>();
    (new.into_iter())
        .filter(|end| measured.iter().any(|was| alike(was, end)))
        .collect()
}
