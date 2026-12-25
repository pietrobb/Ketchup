//! What a dimension on the model measures: the part a point was clicked on, and where on
//! it, kept beside the points as they were when it was drawn. Where the point is now is
//! never stored; [`super::follow`] works it out from the current model, so no edit has to
//! remember the dimensions and none depends on the order of edits.
//!
//! No topological reference is used: those name faces and edges, never corners, most side
//! faces of a box have none that lasts, and they change with the feature that made the face,
//! so they would break exactly at a Push/Pull.

use super::bodies::Bodies;
use crate::document::{BodyId, InstancePath, Snapshot};
use crate::exact_product::ExactResultRegistry;
use crate::tolerance::MAX_COORDINATE_MM;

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
    /// Which side of the body it was on along each axis of the definition.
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
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    Corner,
    /// The centre of a circle or an arc.
    Centre,
    Surface,
    /// Nothing of it, but within its extent.
    OnPart,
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
    pub(super) fn is_storable(&self) -> bool {
        self.local_mm
            .iter()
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

/// The point `world_mm` of the part `path`, for a dimension to follow. None where the
/// document has no such part or cannot place one there.
#[must_use]
pub fn anchor_at(
    snapshot: &Snapshot,
    registry: &ExactResultRegistry,
    path: &InstancePath,
    world_mm: [f64; 3],
) -> Option<PointAnchor> {
    let placed = match snapshot.resolve_instance_path(path) {
        Ok(placed) => placed,
        Err(error) => {
            ketchup_rejection::log!("A dimension follows no part: {error}");
            return None;
        }
    };
    let local_mm = placed.world_transform.inverse()?.transform_point(world_mm);
    let tolerance = snapshot.tolerance().linear_mm();
    let mut bodies = Bodies::new(snapshot, registry);
    let on = bodies
        .of(placed.definition_id)
        .iter()
        .filter_map(|(id, body)| Some((*id, body.as_ref()?)))
        .filter_map(|(id, body)| {
            let place = [Place::Corner, Place::Centre, Place::Surface, Place::OnPart]
                .into_iter()
                .find(|place| body.find(*place, local_mm, tolerance).is_some())?;
            Some((id, body, place))
        })
        .min_by_key(|(_, _, place)| *place);
    let (body, sides, place) = match on {
        Some((id, body, place)) => (
            id,
            body.extent().map_or([Side::Free; 3], |extent| {
                extent.sides_of(local_mm, tolerance)
            }),
            place,
        ),
        None => (None, [Side::Free; 3], Place::OnPart),
    };
    let anchor = PointAnchor {
        part: Some(path.clone()),
        part_name: snapshot.part_name(path)?.to_owned(),
        body,
        local_mm,
        sides,
        place,
    };
    anchor.is_storable().then_some(anchor)
}
