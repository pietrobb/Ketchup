//! The bodies of a part as a dimension reads them: corners, centres of circles and faces, in
//! the coordinates of the part's definition.
//!
//! A corner is a vertex of the body's mesh, so one along a curved edge counts too. The sides
//! of a body come from those vertices, not from the bounds of the exact kernel, which may
//! have slack; on a round body they may miss its true side, and a point there then keeps its
//! coordinate.

use super::anchor::{Extent, Place};
use crate::document::{
    BodyId, DefinitionId, FeatureId, FeatureKind, MeshBodySpec, ProfileSegment, Snapshot,
};
use crate::exact_product::{ExactBodyPackage, ExactResultRegistry, exact_body_terminal_features};
use ketchup_geometry::linalg::{add, distance, point_triangle_distance, scale};
use ketchup_geometry::sketch::{
    FeatureExtent, PadOperation, PadProfile, PadSpec, SketchEntity, SketchError, SketchSpec,
    SolvedSketchRegionProfile, WorkplaneFrame,
};
use std::collections::BTreeMap;

pub(super) enum Body<'a> {
    Exact(&'a ExactBodyPackage),
    Mesh(&'a MeshBodySpec),
    /// Straight lines, or such an outline pulled up, whose corners need no evaluation.
    Drawn(Vec<[f64; 3]>),
}

/// A body by its number; `None` of an outline that is none, and no shape of a body that is
/// not evaluated.
type PartBody<'a> = (Option<BodyId>, Option<Body<'a>>);

/// The bodies of the definitions asked for, each read once.
pub(super) struct Bodies<'a> {
    snapshot: &'a Snapshot,
    evaluated: BTreeMap<(DefinitionId, FeatureId), &'a ExactBodyPackage>,
    read: BTreeMap<DefinitionId, Vec<PartBody<'a>>>,
}

impl<'a> Bodies<'a> {
    pub(super) fn new(snapshot: &'a Snapshot, registry: &'a ExactResultRegistry) -> Self {
        let evaluated = match registry.body_values(snapshot) {
            Ok(values) => values
                .into_iter()
                .map(|(key, package)| {
                    let key = (key.definition_id, key.producer_feature_id);
                    (key, package.as_ref())
                })
                .collect(),
            Err(error) => {
                ketchup_rejection::log!("Dimensions follow no exact body: {error}");
                BTreeMap::new()
            }
        };
        Self {
            snapshot,
            evaluated,
            read: BTreeMap::new(),
        }
    }

    /// The bodies of `definition`; none of a component, or of a part only curves are drawn in.
    pub(super) fn of(&mut self, definition: DefinitionId) -> &[PartBody<'a>] {
        let Self {
            snapshot,
            evaluated,
            read,
        } = self;
        read.entry(definition)
            .or_insert_with(|| bodies(snapshot, evaluated, definition))
    }
}

fn bodies<'a>(
    snapshot: &'a Snapshot,
    evaluated: &BTreeMap<(DefinitionId, FeatureId), &'a ExactBodyPackage>,
    definition: DefinitionId,
) -> Vec<PartBody<'a>> {
    let terminals = match exact_body_terminal_features(snapshot, definition) {
        Ok(terminals) => terminals,
        Err(error) => {
            ketchup_rejection::log!("Dimensions follow no body: {error}");
            // As one that is not evaluated.
            return vec![(None, None)];
        }
    };
    if terminals.is_empty() {
        let drawn = snapshot.definition(definition).and_then(|definition| {
            let mut features = definition.feature_ids().iter().rev();
            let last = features.find(|id| !snapshot.feature_is_suppressed(**id))?;
            drawn_corners(snapshot, *last)
        });
        return drawn
            .map(|(corners, _)| (None, Some(Body::Drawn(corners))))
            .into_iter()
            .collect();
    }
    terminals
        .into_iter()
        .map(|(body, feature)| {
            let kind = snapshot.feature(feature).map(|feature| feature.kind());
            let shape = match (evaluated.get(&(definition, feature)), kind) {
                (Some(package), _) => Some(Body::Exact(package)),
                (None, Some(FeatureKind::MeshBody(mesh))) => Some(Body::Mesh(mesh)),
                (None, Some(FeatureKind::Pad(pad))) => pulled_up(snapshot, pad).map(Body::Drawn),
                (None, _) => None,
            };
            (Some(body), shape)
        })
        .collect()
}

/// The corners of a new body pulled up from an outline of straight lines.
fn pulled_up(snapshot: &Snapshot, pad: &PadSpec) -> Option<Vec<[f64; 3]>> {
    let PadSpec {
        profile,
        direction,
        extent: FeatureExtent::Blind(height),
        operation: PadOperation::NewBody,
    } = pad
    else {
        return None;
    };
    let (mut corners, normal) = profile_corners(snapshot, *profile)?;
    let up = scale(direction.vector(normal)?, height.millimetres());
    let top: Vec<_> = corners.iter().map(|corner| add(*corner, up)).collect();
    corners.extend(top);
    Some(corners)
}

/// The corners of an outline and the way its plane faces.
type Outline = (Vec<[f64; 3]>, [f64; 3]);

/// The corners of the outline a pad pulls up; none of one with a curve.
fn profile_corners(snapshot: &Snapshot, profile: PadProfile) -> Option<Outline> {
    let FeatureKind::Sketch(sketch) = snapshot.feature(profile.feature_id())?.kind() else {
        return drawn_corners(snapshot, profile.feature_id());
    };
    let regions = solved(sketch.solved_regions())?;
    let region = match (profile, &regions[..]) {
        (PadProfile::SketchRegion { region, .. }, _) => regions.iter().find(|r| r.id == region)?,
        (PadProfile::Feature(_), [only]) => only,
        (PadProfile::Feature(_), _) => return None,
    };
    let mut points = Vec::new();
    for profile in std::iter::once(&region.outer).chain(&region.holes) {
        let SolvedSketchRegionProfile::Polyline(corners) = profile else {
            return None;
        };
        points.extend_from_slice(corners);
    }
    placed(snapshot, sketch, points)
}

/// The ends of the lines `feature` draws; none of one with a curve.
fn drawn_corners(snapshot: &Snapshot, feature: FeatureId) -> Option<Outline> {
    match snapshot.feature(feature)?.kind() {
        FeatureKind::Profile { segments, .. } => {
            let mut points = Vec::new();
            for segment in segments {
                let ProfileSegment::Line { start_mm, end_mm } = segment else {
                    return None;
                };
                points.extend([*start_mm, *end_mm].map(|[x, y]| [x, y, 0.0]));
            }
            Some((points, [0.0, 0.0, 1.0]))
        }
        FeatureKind::Sketch(sketch) => {
            let mut points = Vec::new();
            for entity in &solved(sketch.solve_geometry())?.entities {
                let SketchEntity::Line {
                    start_mm, end_mm, ..
                } = entity
                else {
                    return None;
                };
                points.extend([*start_mm, *end_mm]);
            }
            placed(snapshot, sketch, points)
        }
        _ => None,
    }
}

fn solved<T>(result: Result<T, SketchError>) -> Option<T> {
    result
        .inspect_err(|error| {
            ketchup_rejection::log!("Dimensions follow no unsolved sketch: {error}");
        })
        .ok()
}

/// `points` of `sketch` in the coordinates of its part.
fn placed(snapshot: &Snapshot, sketch: &SketchSpec, points: Vec<[f64; 2]>) -> Option<Outline> {
    let FeatureKind::Workplane(plane) = snapshot.feature(sketch.workplane)?.kind() else {
        return None;
    };
    let WorkplaneFrame {
        origin_mm,
        x_axis,
        y_axis,
        normal,
    } = plane.frame;
    let place = |[x, y]: [f64; 2]| add(origin_mm, add(scale(x_axis, x), scale(y_axis, y)));
    Some((points.into_iter().map(place).collect(), normal))
}

impl Body<'_> {
    fn corners(&self) -> Box<dyn Iterator<Item = [f64; 3]> + '_> {
        match self {
            Self::Exact(package) => {
                Box::new(package.vertices().iter().map(|vertex| vertex.position_mm))
            }
            Self::Mesh(mesh) => Box::new(mesh.vertices_mm.iter().copied()),
            Self::Drawn(corners) => Box::new(corners.iter().copied()),
        }
    }

    fn triangles(&self) -> Box<dyn Iterator<Item = [u32; 3]> + '_> {
        match self {
            Self::Exact(package) => {
                let triangles = package.triangles().iter();
                Box::new(triangles.map(|triangle| triangle.vertex_indices))
            }
            Self::Mesh(mesh) => Box::new(mesh.triangles.iter().copied()),
            Self::Drawn(_) => Box::new(std::iter::empty()),
        }
    }

    pub(super) fn extent(&self) -> Option<Extent> {
        Extent::of(self.corners())
    }

    /// Whether what it has at `place` is known before it is evaluated.
    pub(super) fn knows(&self, place: Place) -> bool {
        match self {
            Self::Exact(package) => place != Place::Centre || !package.edge_evidence().is_empty(),
            Self::Mesh(_) => true,
            Self::Drawn(_) => matches!(place, Place::Corner | Place::OnPart),
        }
    }

    /// The point of `place` at `local_mm`.
    pub(super) fn find(
        &self,
        place: Place,
        local_mm: [f64; 3],
        tolerance: f64,
    ) -> Option<[f64; 3]> {
        let nearest = |points: &mut dyn Iterator<Item = [f64; 3]>| {
            points
                .map(|point| (distance(point, local_mm), point))
                .filter(|(away, _)| *away <= tolerance)
                .min_by(|(left, _), (right, _)| left.total_cmp(right))
                .map(|(_, point)| point)
        };
        match place {
            Place::Corner => nearest(&mut self.corners()),
            Place::Centre => {
                let Self::Exact(package) = self else {
                    return None;
                };
                let edges = package.edge_evidence().iter();
                nearest(
                    &mut edges
                        .filter(|edge| edge.circle_radius_mm.is_some())
                        .filter_map(|edge| edge.axis_origin_mm),
                )
            }
            Place::Surface => self.is_on_a_face(local_mm, tolerance).then_some(local_mm),
            Place::OnPart => self
                .extent()?
                .contains(local_mm, tolerance)
                .then_some(local_mm),
        }
    }

    fn is_on_a_face(&self, local_mm: [f64; 3], tolerance: f64) -> bool {
        let vertices: Vec<_> = self.corners().collect();
        let at = |index: u32| {
            vertices
                .get(crate::underlay::objects::index(index))
                .copied()
        };
        self.triangles().any(|[a, b, c]| {
            let (Some(a), Some(b), Some(c)) = (at(a), at(b), at(c)) else {
                return false;
            };
            point_triangle_distance(local_mm, [a, b, c]) <= tolerance
        })
    }
}
