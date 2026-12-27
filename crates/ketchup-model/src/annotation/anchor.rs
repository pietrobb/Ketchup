//! What a dimension on the model measures: the part a point was clicked on, and where on
//! it, kept beside the points as they were when it was drawn. Where the point is now is
//! never stored; [`super::follow`] works it out from the current model, so no edit has to
//! remember the dimensions and none depends on the order of edits.
//!
//! No topological reference is used: those name faces and edges, never corners, most side
//! faces of a box have none that lasts, and they change with the feature that made the face,
//! so they would break exactly at a Push/Pull.

use super::bodies::{Bodies, Body};
use super::follow::{Trouble, found_on};
use crate::document::{BodyId, InstancePath, Snapshot, Transform};
use crate::exact_product::ExactResultRegistry;
use crate::tolerance::MAX_COORDINATE_MM;
use ketchup_geometry::linalg::{distance, sub};

/// The parts the two ends of a dimension follow; an end without one stays where it is.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DimensionAnchors {
    pub from: Option<PointAnchor>,
    pub to: Option<PointAnchor>,
}

/// A point of a part.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PointAnchor {
    /// The part measured; none once it was deleted.
    pub part: Option<InstancePath>,
    /// Its name when the point was clicked, or when it was deleted.
    pub part_name: String,
    /// The body of the part the point is on; none on a part without one.
    pub body: Option<BodyId>,
    /// The point when it was clicked, in the coordinates of the part's definition; once the
    /// part is deleted, where it was then, in the world.
    pub local_mm: [f64; 3],
    /// Which side of the body it was on along each axis of the definition; on a full circle,
    /// which its centre was on.
    pub sides: [Side; 3],
    pub place: Place,
}

/// Where along one axis a point lies between the ends of its body.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    /// On neither end nor in the middle: it keeps its coordinate.
    Free,
    Low,
    High,
    Middle,
}

/// What of the body is at the point, and must still be there for the point to be found; the
/// first that is there counts.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    Rim(RimPlace),
    Corner,
    /// The centre of a circle or an arc.
    Centre,
    /// The middle of a straight edge.
    Midpoint,
    Edge,
    Surface,
    /// Within its extent, on a part with no body to say more.
    OnPart,
}

/// A place on a full circle, as the rim of a hole or of a round top: it stays in its direction
/// from the centre however big the circle becomes.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RimPlace {
    /// From the centre to the point.
    pub arm_mm: [f64; 3],
    /// Of the circles about that centre, how many are smaller and how many larger.
    pub smaller: u32,
    pub larger: u32,
}

/// Why no dimension can follow a point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoAnchor {
    /// What the part has there is not evaluated yet.
    NotEvaluated,
    /// The document has no such part, or the part has nothing there.
    Nothing,
}

impl DimensionAnchors {
    /// Both ends that follow a part.
    pub fn ends(&self) -> impl Iterator<Item = &PointAnchor> {
        self.from.iter().chain(&self.to)
    }

    pub fn ends_mut(&mut self) -> impl Iterator<Item = &mut PointAnchor> {
        self.from.iter_mut().chain(&mut self.to)
    }
}

impl PointAnchor {
    /// The point whose sides are kept: the centre for one on a circle.
    pub(super) fn base_mm(&self) -> [f64; 3] {
        match self.place {
            Place::Rim(rim) => sub(self.local_mm, rim.arm_mm),
            _ => self.local_mm,
        }
    }

    /// Puts it on `part` at the same place in the world: `there` goes from the coordinates it
    /// is in to those of that part.
    pub(crate) fn move_to_part(&mut self, part: InstancePath, name: &str, there: Transform) {
        let centre = there.transform_point(self.base_mm());
        self.local_mm = there.transform_point(self.local_mm);
        if let Place::Rim(rim) = &mut self.place {
            rim.arm_mm = sub(self.local_mm, centre);
        }
        name.clone_into(&mut self.part_name);
        (self.part, self.body, self.sides) = (Some(part), None, [Side::Free; 3]);
    }

    pub(super) fn is_storable(&self) -> bool {
        let arm_mm = match self.place {
            Place::Rim(rim) => rim.arm_mm,
            _ => [0.0; 3],
        };
        self.local_mm
            .iter()
            .chain(&arm_mm)
            .all(|value| value.is_finite() && value.abs() <= MAX_COORDINATE_MM)
    }
}

/// The two ends of a body along each axis of its definition.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Extent {
    pub(super) low: [f64; 3],
    pub(super) high: [f64; 3],
}

impl Extent {
    /// None of no points.
    pub(super) fn of(mut points: impl Iterator<Item = [f64; 3]>) -> Option<Self> {
        let first = points.next()?;
        Some(points.fold(
            Self {
                low: first,
                high: first,
            },
            |extent, point| Self {
                low: std::array::from_fn(|axis| extent.low[axis].min(point[axis])),
                high: std::array::from_fn(|axis| extent.high[axis].max(point[axis])),
            },
        ))
    }

    /// The coordinate `side` has along `axis`; none for one of its own.
    pub(super) fn at(&self, axis: usize, side: Side) -> Option<f64> {
        match side {
            Side::Free => None,
            Side::Low => Some(self.low[axis]),
            Side::High => Some(self.high[axis]),
            Side::Middle => Some((self.low[axis] + self.high[axis]) / 2.0),
        }
    }

    pub(super) fn contains(&self, point: [f64; 3], tolerance: f64) -> bool {
        (0..3).all(|axis| {
            point[axis] >= self.low[axis] - tolerance && point[axis] <= self.high[axis] + tolerance
        })
    }

    fn sides_of(&self, point: [f64; 3], tolerance: f64) -> [Side; 3] {
        std::array::from_fn(|axis| {
            // Flat along it, as an outline before it is pulled up, it has no two sides yet.
            if self.high[axis] - self.low[axis] <= tolerance {
                return Side::Free;
            }
            [Side::Low, Side::High, Side::Middle]
                .into_iter()
                .find(|side| {
                    self.at(axis, *side)
                        .is_some_and(|at| (at - point[axis]).abs() <= tolerance)
                })
                .unwrap_or(Side::Free)
        })
    }
}

/// The point `world_mm` of the part `path`, for a dimension to follow.
pub fn anchor_at(
    snapshot: &Snapshot,
    registry: &ExactResultRegistry,
    path: &InstancePath,
    world_mm: [f64; 3],
) -> Result<PointAnchor, NoAnchor> {
    let placed = match snapshot.resolve_instance_path(path) {
        Ok(placed) => placed,
        Err(error) => {
            ketchup_rejection::log!("A dimension follows no part: {error}");
            return Err(NoAnchor::Nothing);
        }
    };
    let inverse = placed.world_transform.inverse().ok_or(NoAnchor::Nothing)?;
    let local_mm = inverse.transform_point(world_mm);
    let tolerance = snapshot.tolerance().linear_mm();
    let mut bodies = Bodies::new(snapshot, registry);
    let bodies = bodies.of(placed.definition_id);
    let on = bodies
        .iter()
        .filter_map(|(id, body)| Some((*id, body.as_ref()?)))
        .filter_map(|(id, body)| Some((id, body, body.place_at(local_mm, tolerance)?)))
        .min_by_key(|(_, _, place)| rank(*place));
    // A body that is evaluated only later may have more there than what was found.
    let awaited = bodies
        .iter()
        .any(|(id, body)| id.is_some() && matches!(body, None | Some(Body::Drawn(_))));
    let loose = on.is_none_or(|(_, _, place)| matches!(place, Place::Surface | Place::OnPart));
    if awaited && loose {
        return Err(NoAnchor::NotEvaluated);
    }
    if on.is_none() && !bodies.is_empty() {
        return Err(NoAnchor::Nothing);
    }
    let mut anchor = PointAnchor {
        part: Some(path.clone()),
        part_name: snapshot
            .part_name(path)
            .ok_or(NoAnchor::Nothing)?
            .to_owned(),
        body: None,
        local_mm,
        sides: [Side::Free; 3],
        place: Place::OnPart,
    };
    if let Some((id, body, place)) = on {
        (anchor.body, anchor.place) = (id, place);
        if let Some(extent) = body.extent() {
            anchor.sides = extent.sides_of(anchor.base_mm(), tolerance);
        }
        if place == Place::Edge {
            // Only by chance: the middle of an edge has a place of its own.
            anchor.sides = anchor.sides.map(|side| match side {
                Side::Middle => Side::Free,
                side => side,
            });
        }
    }
    // It has to be found where it was clicked, or the dimension would be lost at birth.
    let is_there = matches!(
        found_on(bodies, &anchor, tolerance),
        (found, None | Some(Trouble::Unchecked)) if distance(found, local_mm) <= tolerance
    );
    (is_there && anchor.is_storable())
        .then_some(anchor)
        .ok_or(NoAnchor::Nothing)
}

/// The surest place first.
const fn rank(place: Place) -> u8 {
    match place {
        Place::Rim(_) => 0,
        Place::Corner => 1,
        Place::Centre => 2,
        Place::Midpoint => 3,
        Place::Edge => 4,
        Place::Surface => 5,
        Place::OnPart => 6,
    }
}
