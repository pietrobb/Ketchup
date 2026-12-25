//! An arc of an underlay's drawing as its grips take it (R1223og-UL-12): its centre, radius
//! and ends, read back from the chords a drawing keeps it by or as it was drawn in Kečup.

use std::collections::BTreeSet;

use super::drawn::{AddedObject, DrawnShape, whole_turn};
use super::edits::{IDENTITY, UnderlayEdits, UnderlayObjectError, with_edits};
use super::follow_dimensions::{Moved, follow_dimensions};
use super::object_query::ObjectIndex;
use super::trim::{Arc, replace_with_drawn};
use super::{Underlay, UnderlayLines};
use crate::document::CommandBatch;
use ketchup_geometry::linalg::sub2 as sub;

/// An arc counterclockwise from `start_deg` to `end_deg`, in the millimetres of the
/// drawing's lines, its ends apart.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArcShape {
    pub center_mm: [f64; 2],
    pub radius_mm: f64,
    pub start_deg: f64,
    pub end_deg: f64,
}

impl ArcShape {
    fn of(shape: &DrawnShape) -> Option<Self> {
        match *shape {
            DrawnShape::Arc {
                center_mm,
                radius_mm,
                start_deg,
                end_deg,
            } if shape.is_valid() && !whole_turn(start_deg, end_deg) => Some(Self {
                center_mm,
                radius_mm,
                start_deg,
                end_deg,
            }),
            _ => None,
        }
    }

    /// The degrees it runs through.
    #[must_use]
    pub fn sweep_deg(&self) -> f64 {
        (self.end_deg - self.start_deg).rem_euclid(360.0)
    }

    /// Its point `share` of the way from its start to its end: 0 the start, 1 the end.
    #[must_use]
    pub fn point_at(&self, share: f64) -> [f64; 2] {
        let (sin, cos) = (self.start_deg + self.sweep_deg() * share)
            .to_radians()
            .sin_cos();
        [
            self.center_mm[0] + self.radius_mm * cos,
            self.center_mm[1] + self.radius_mm * sin,
        ]
    }

    /// The same with its end nearer `end_mm` turned about its centre toward `to_mm`; `None`
    /// at the centre, which is no way to turn, and where the other end is.
    #[must_use]
    pub fn with_end_toward(&self, end_mm: [f64; 2], to_mm: [f64; 2]) -> Option<Self> {
        let distance = |p: [f64; 2]| (p[0] - end_mm[0]).hypot(p[1] - end_mm[1]);
        let [x, y] = sub(to_mm, self.center_mm);
        if x == 0.0 && y == 0.0 {
            return None;
        }
        let degrees = y.atan2(x).to_degrees();
        let turned = if distance(self.point_at(0.0)) <= distance(self.point_at(1.0)) {
            Self {
                start_deg: degrees,
                ..*self
            }
        } else {
            Self {
                end_deg: degrees,
                ..*self
            }
        };
        turned.shape().is_valid().then_some(turned)
    }

    pub(super) const fn shape(&self) -> DrawnShape {
        DrawnShape::Arc {
            center_mm: self.center_mm,
            radius_mm: self.radius_mm,
            start_deg: self.start_deg,
            end_deg: self.end_deg,
        }
    }
}

impl UnderlayLines {
    /// Object `id` of these lines, drawn now with `edits`, as an arc; `None` for any other
    /// object, an arc of a whole turn and one seen aslant, which is a piece of an ellipse.
    #[must_use]
    pub fn arc(&self, edits: &UnderlayEdits, id: u32) -> Option<ArcShape> {
        let object = self.objects().objects.get(super::index(id))?;
        if object.removed || object.kind.name() != "ARC" {
            return None;
        }
        let added = (object.added_by).and_then(|at| edits.added.get(super::index(at)));
        let (read, map) = match added {
            None => (id, edits.map_of(id).map_or(IDENTITY, |(map, _)| map)),
            Some(AddedObject::Copy { of, map }) => (*of, *map),
            Some(AddedObject::Drawn { shape, .. }) => return ArcShape::of(shape),
            Some(_) => return None,
        };
        if let Some(read) = self.read_arc(read) {
            return ArcShape::of(&read.transformed(&map));
        }
        // Lines kept by an older Kečup have its chords alone.
        let index = ObjectIndex::new(self);
        let [points] = index.own_polylines(id)[..] else {
            return None;
        };
        let arc = Arc::fit(points, false)?;
        let start_deg = arc.start.to_degrees();
        ArcShape::of(&DrawnShape::Arc {
            center_mm: arc.c,
            radius_mm: arc.r,
            start_deg,
            end_deg: start_deg + arc.span.to_degrees(),
        })
    }
}

/// The arc `object_id` of `underlay` with its end nearer `end_mm` turned toward `to_mm`. One
/// drawn in Kečup keeps its id; one of the drawing is drawn anew on its layer in its color,
/// linetype and weight, as the last object of the drawing. The dimensions of the end go along.
pub(super) fn plan_arc_end(
    underlay: &Underlay,
    lines: &UnderlayLines,
    index: &ObjectIndex<'_>,
    object_id: u32,
    arc: &ArcShape,
    [end_mm, to_mm]: [[f64; 2]; 2],
) -> Result<CommandBatch, UnderlayObjectError> {
    let turned = arc
        .with_end_toward(end_mm, to_mm)
        .ok_or(UnderlayObjectError::InvalidShape(0))?;
    let shape = turned.shape();
    let mut edits = underlay.edits.clone();
    let added = (index.object(object_id))
        .and_then(|object| object.added_by)
        .and_then(|at| edits.added.get_mut(super::index(at)));
    if let Some(AddedObject::Drawn { shape: drawn, .. }) = added {
        *drawn = shape;
    } else {
        edits = replace_with_drawn(underlay, lines, index, object_id, vec![shape])?;
    }
    let ends = |arc: &ArcShape| [arc.point_at(0.0), arc.point_at(1.0)];
    let moved = Moved::Ends {
        before: ends(arc),
        after: ends(&turned),
    };
    let ids = BTreeSet::from([object_id]);
    follow_dimensions(&mut edits, underlay, (lines, index), &ids, &moved)?;
    Ok(with_edits(underlay, edits))
}
