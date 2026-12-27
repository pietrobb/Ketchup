//! The bodies of a part as a dimension reads them: corners, edges, circles and faces, in the
//! coordinates of the part's definition.
//!
//! A corner is a vertex of the body's mesh, so one along a curved edge counts too. The sides
//! of a body come from those vertices and its circles, not from the bounds of the exact
//! kernel, which may have slack; on another round body they may miss its true side, and a
//! point there then keeps its coordinate.

use super::anchor::{Extent, Place, RimPlace};
use crate::document::{
    BodyId, DefinitionId, FeatureId, FeatureKind, MeshBodySpec, ProfileSegment, Snapshot,
};
use crate::exact_product::{
    ExactBRepGraphEdgeEvidence, ExactBodyPackage, ExactResultRegistry, exact_body_terminal_features,
};
use crate::tolerance::ROUNDING;
use crate::underlay::objects;
use ketchup_geometry::linalg::{
    add, cross, distance, dot, normalize, point_triangle_distance, scale, sub,
};
use ketchup_geometry::sketch::{
    FeatureExtent, PadOperation, PadProfile, PadSpec, SketchEntity, SketchError, SketchSpec,
    SolvedSketchRegionProfile, WorkplaneFrame,
};
use std::collections::BTreeMap;

pub(super) enum Body<'a> {
    Exact(&'a ExactBodyPackage),
    Mesh(&'a MeshBodySpec),
    /// Straight lines or a circle, or an outline of straight lines pulled up, whose edges need
    /// no evaluation.
    Drawn(Drawn),
}

/// What is known of an outline before it has a body.
#[derive(Default)]
pub(super) struct Drawn {
    edges: Vec<[[f64; 3]; 2]>,
    circle: Option<Circle>,
}

/// A circle or an arc.
#[derive(Clone, Copy)]
struct Circle {
    centre: [f64; 3],
    /// Square to its plane.
    axis: [f64; 3],
    radius: f64,
    arc: Option<Arc>,
}

#[derive(Clone, Copy)]
struct Arc {
    /// From the centre to its middle, of length one.
    middle: [f64; 3],
    /// How far it goes to either side of it, in radians.
    half: f64,
}

impl Circle {
    /// A full circle, or one arc of it, as the exact kernel tells of the edge.
    fn of_edge(edge: &ExactBRepGraphEdgeEvidence) -> Option<Self> {
        let (centre, radius) = (edge.axis_origin_mm?, edge.circle_radius_mm?);
        let arc = if edge.closed {
            None
        } else {
            Some(Arc {
                middle: normalize(sub(edge.centroid_mm, centre))?,
                half: edge.length_mm / (2.0 * radius),
            })
        };
        Some(Self {
            centre,
            axis: edge.unit_axis_direction?,
            radius,
            arc,
        })
    }

    /// Whether it is about `centre` and is there in the direction of `arm`.
    fn is_about(&self, centre: [f64; 3], arm: [f64; 3], tolerance: f64) -> bool {
        distance(self.centre, centre) <= tolerance && self.reaches(arm, tolerance)
    }

    /// Whether `arm`, from its centre, is in its plane and in the direction of a point of it
    /// that is `inside_mm` or more away from an end; less than none lets it be past one.
    fn has_inside(&self, arm: [f64; 3], tolerance: f64, inside_mm: f64) -> bool {
        dot(arm, self.axis).abs() <= tolerance
            && self.arc.is_none_or(|Arc { middle, half }| {
                normalize(arm).is_some_and(|way| {
                    let turned = dot(way, middle).clamp(-1.0, 1.0).acos();
                    turned * self.radius <= half * self.radius - inside_mm
                })
            })
    }

    fn reaches(&self, arm: [f64; 3], tolerance: f64) -> bool {
        self.has_inside(arm, tolerance, -tolerance)
    }

    /// Its outermost points along each axis.
    fn extremes(self) -> impl Iterator<Item = [f64; 3]> {
        let Self {
            centre,
            axis,
            radius,
            ..
        } = self;
        [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
            .into_iter()
            // None along its own axis, where it is flat.
            .filter_map(move |way| normalize(sub(way, scale(axis, dot(way, axis)))))
            .flat_map(move |way| [radius, -radius].map(|arm| scale(way, arm)))
            .filter(move |arm| self.reaches(*arm, ROUNDING))
            .map(move |arm| add(centre, arm))
    }
}

/// How far two faces of a mesh turn before their common side is an edge, as the cosine, the
/// same as an edge is drawn and marked in the window.
const CREASE: f64 = 0.95;

/// A body by its number; `None` of an outline that is none, and no shape of a body that is
/// not evaluated.
pub(super) type PartBody<'a> = (Option<BodyId>, Option<Body<'a>>);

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
            drawn_outline(snapshot, *last)
        });
        return drawn
            .map(|(drawn, _)| (None, Some(Body::Drawn(drawn))))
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

/// The edges of a new body pulled up from an outline of straight lines.
fn pulled_up(snapshot: &Snapshot, pad: &PadSpec) -> Option<Drawn> {
    let PadSpec {
        profile,
        direction,
        extent: FeatureExtent::Blind(height),
        operation: PadOperation::NewBody,
    } = pad
    else {
        return None;
    };
    let (outline, normal) = pad_outline(snapshot, *profile)?;
    if outline.circle.is_some() {
        return None;
    }
    let up = scale(direction.vector(normal)?, height.millimetres());
    let mut edges = outline.edges;
    for [from, to] in edges.clone() {
        let [above, beyond] = [from, to].map(|end| add(end, up));
        // One upright side at each corner: the lines run round.
        edges.extend([[above, beyond], [from, above]]);
    }
    Some(Drawn {
        edges,
        circle: None,
    })
}

/// An outline and the way its plane faces.
type Outline = (Drawn, [f64; 3]);

/// The outline a pad pulls up; none of one with a curve.
fn pad_outline(snapshot: &Snapshot, profile: PadProfile) -> Option<Outline> {
    let FeatureKind::Sketch(sketch) = snapshot.feature(profile.feature_id())?.kind() else {
        return drawn_outline(snapshot, profile.feature_id());
    };
    let regions = solved(sketch.solved_regions())?;
    let region = match (profile, &regions[..]) {
        (PadProfile::SketchRegion { region, .. }, _) => regions.iter().find(|r| r.id == region)?,
        (PadProfile::Feature(_), [only]) => only,
        (PadProfile::Feature(_), _) => return None,
    };
    let mut lines = Vec::new();
    for profile in std::iter::once(&region.outer).chain(&region.holes) {
        let SolvedSketchRegionProfile::Polyline(corners) = profile else {
            return None;
        };
        let next = corners.iter().cycle().skip(1);
        lines.extend(corners.iter().zip(next).map(|(from, to)| [*from, *to]));
    }
    placed(snapshot, sketch, &lines, None)
}

/// What `feature` draws; none of one with a curve other than one full circle.
fn drawn_outline(snapshot: &Snapshot, feature: FeatureId) -> Option<Outline> {
    match snapshot.feature(feature)?.kind() {
        FeatureKind::Profile { segments, .. } => {
            let up = [0.0, 0.0, 1.0];
            if let Some((centre, radius)) = full_circle(segments) {
                let circle = Circle {
                    centre: [centre[0], centre[1], 0.0],
                    axis: up,
                    radius,
                    arc: None,
                };
                let drawn = Drawn {
                    circle: Some(circle),
                    ..Drawn::default()
                };
                return Some((drawn, up));
            }
            let lines = segments.iter().map(|segment| match segment {
                ProfileSegment::Line { start_mm, end_mm } => {
                    Some([*start_mm, *end_mm].map(|[x, y]| [x, y, 0.0]))
                }
                _ => None,
            });
            let drawn = Drawn {
                edges: lines.collect::<Option<_>>()?,
                circle: None,
            };
            Some((drawn, up))
        }
        FeatureKind::Sketch(sketch) => {
            let solved = solved(sketch.solve_geometry())?;
            if let [
                SketchEntity::Circle {
                    center_mm,
                    radius_mm,
                    ..
                },
            ] = &solved.entities[..]
            {
                return placed(snapshot, sketch, &[], Some((*center_mm, *radius_mm)));
            }
            let lines = solved.entities.iter().map(|entity| match entity {
                SketchEntity::Line {
                    start_mm, end_mm, ..
                } => Some([*start_mm, *end_mm]),
                _ => None,
            });
            placed(snapshot, sketch, &lines.collect::<Option<Vec<_>>>()?, None)
        }
        _ => None,
    }
}

/// The centre and radius of a circle drawn as two halves.
fn full_circle(segments: &[ProfileSegment]) -> Option<([f64; 2], f64)> {
    let [first, second] = segments else {
        return None;
    };
    let [first, second] = [first, second].map(|segment| match segment {
        ProfileSegment::CircularArc {
            start_mm,
            end_mm,
            center_mm,
            clockwise,
        } => Some((*start_mm, *end_mm, *center_mm, *clockwise)),
        _ => None,
    });
    let ((from, to, centre, way), second) = (first?, second?);
    (second == (to, from, centre, way)).then(|| {
        let [x, y] = [from[0] - centre[0], from[1] - centre[1]];
        (centre, x.hypot(y))
    })
}

fn solved<T>(result: Result<T, SketchError>) -> Option<T> {
    result
        .inspect_err(|error| {
            ketchup_rejection::log!("Dimensions follow no unsolved sketch: {error}");
        })
        .ok()
}

/// `lines` or `circle` of `sketch` in the coordinates of its part.
fn placed(
    snapshot: &Snapshot,
    sketch: &SketchSpec,
    lines: &[[[f64; 2]; 2]],
    circle: Option<([f64; 2], f64)>,
) -> Option<Outline> {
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
    let drawn = Drawn {
        edges: lines.iter().map(|ends| ends.map(place)).collect(),
        circle: circle.map(|(centre, radius)| Circle {
            centre: place(centre),
            axis: normal,
            radius,
            arc: None,
        }),
    };
    Some((drawn, normal))
}

impl Body<'_> {
    fn corners(&self) -> Box<dyn Iterator<Item = [f64; 3]> + '_> {
        match self {
            Self::Exact(package) => {
                Box::new(package.vertices().iter().map(|vertex| vertex.position_mm))
            }
            Self::Mesh(mesh) => Box::new(mesh.vertices_mm.iter().copied()),
            Self::Drawn(drawn) => Box::new(drawn.edges.iter().flatten().copied()),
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

    /// The circles and arcs it has.
    fn circles(&self) -> Box<dyn Iterator<Item = Circle> + '_> {
        match self {
            Self::Exact(package) => {
                Box::new(package.edge_evidence().iter().filter_map(Circle::of_edge))
            }
            Self::Mesh(_) => Box::new(std::iter::empty()),
            Self::Drawn(drawn) => Box::new(drawn.circle.into_iter()),
        }
    }

    /// The face triangle `index` is on, where the body has faces.
    fn face_of(&self, index: usize) -> Option<u32> {
        let Self::Exact(package) = self else {
            return None;
        };
        let faces = match package {
            ExactBodyPackage::Graph(package) => &package.triangle_face_ordinals,
            ExactBodyPackage::Imported(package) => &package.triangle_face_ordinals,
        };
        faces.get(index).copied()
    }

    pub(super) fn extent(&self) -> Option<Extent> {
        let round = self.circles().flat_map(Circle::extremes);
        Extent::of(self.corners().chain(round))
    }

    /// Whether what it has at `place` is known before it is evaluated.
    pub(super) fn knows(&self, place: Place) -> bool {
        match self {
            Self::Exact(package) => {
                !matches!(place, Place::Centre | Place::Midpoint | Place::Rim(_))
                    || !package.edge_evidence().is_empty()
            }
            Self::Mesh(_) => true,
            Self::Drawn(_) => place != Place::Surface,
        }
    }

    /// What it has at `local_mm`; [`Place::OnPart`] only of one with no faces.
    pub(super) fn place_at(&self, local_mm: [f64; 3], tolerance: f64) -> Option<Place> {
        let rim = self.circles().find_map(|circle| {
            let arm_mm = sub(local_mm, circle.centre);
            let from_centre = distance(local_mm, circle.centre);
            // The end of an arc is a corner.
            if (from_centre - circle.radius).abs() > tolerance
                || !circle.has_inside(arm_mm, tolerance, tolerance)
            {
                return None;
            }
            let radii = self.radii_about(circle.centre, arm_mm, tolerance);
            let count = |larger: bool| {
                let others = radii.iter().filter(|radius| {
                    (**radius - from_centre).abs() > tolerance && (**radius > from_centre) == larger
                });
                u32::try_from(others.count()).unwrap_or(u32::MAX)
            };
            Some(Place::Rim(RimPlace {
                arm_mm,
                smaller: count(false),
                larger: count(true),
            }))
        });
        let places = [
            Place::Corner,
            Place::Centre,
            Place::Midpoint,
            Place::Edge,
            Place::Surface,
            Place::OnPart,
        ];
        rim.or_else(|| {
            let has_faces = !matches!(self, Self::Drawn(_));
            places
                .into_iter()
                .filter(|place| !(has_faces && *place == Place::OnPart))
                .find(|place| self.find(*place, local_mm, tolerance).is_some())
        })
    }

    /// The radii of the circles about `centre` that are there in the direction of `arm`, the
    /// smallest first.
    fn radii_about(&self, centre: [f64; 3], arm: [f64; 3], tolerance: f64) -> Vec<f64> {
        let about = self
            .circles()
            .filter(|circle| circle.is_about(centre, arm, tolerance));
        let mut radii: Vec<_> = about.map(|circle| circle.radius).collect();
        radii.sort_by(f64::total_cmp);
        radii.dedup_by(|a, b| (*a - *b).abs() <= tolerance);
        radii
    }

    /// The point of `place` at `at`, which is the centre for one on a circle.
    pub(super) fn find(&self, place: Place, at: [f64; 3], tolerance: f64) -> Option<[f64; 3]> {
        let nearest = |points: &mut dyn Iterator<Item = [f64; 3]>| {
            points
                .map(|point| (distance(point, at), point))
                .filter(|(away, _)| *away <= tolerance)
                .min_by(|(left, _), (right, _)| left.total_cmp(right))
                .map(|(_, point)| point)
        };
        match place {
            Place::Rim(rim) => self.on_rim(rim, at, tolerance),
            Place::Corner => nearest(&mut self.corners()),
            Place::Centre => match self {
                Self::Exact(package) => {
                    let edges = package.edge_evidence().iter();
                    nearest(
                        &mut edges
                            .filter(|edge| edge.circle_radius_mm.is_some())
                            .filter_map(|edge| edge.axis_origin_mm),
                    )
                }
                Self::Mesh(_) | Self::Drawn(_) => {
                    nearest(&mut self.circles().map(|circle| circle.centre))
                }
            },
            Place::Midpoint => match self {
                Self::Exact(package) => {
                    let edges = package.edge_evidence().iter();
                    nearest(
                        &mut edges
                            .filter(|edge| edge.curve_kind == "line")
                            .map(|edge| edge.centroid_mm),
                    )
                }
                Self::Mesh(_) => None,
                Self::Drawn(drawn) => {
                    nearest(&mut (drawn.edges.iter()).map(|[from, to]| scale(add(*from, *to), 0.5)))
                }
            },
            Place::Edge => self.is_on_an_edge(at, tolerance).then_some(at),
            Place::Surface => self.is_on_a_face(at, tolerance).then_some(at),
            Place::OnPart => self.extent()?.contains(at, tolerance).then_some(at),
        }
    }

    /// The point in the direction of `rim` on the circle about `centre` it was on: of as many
    /// circles as there were the one with as many smaller ones, else the one of its size.
    fn on_rim(&self, rim: RimPlace, centre: [f64; 3], tolerance: f64) -> Option<[f64; 3]> {
        let radii = self.radii_about(centre, rim.arm_mm, tolerance);
        let before = objects::index(rim.smaller);
        let others = before.checked_add(objects::index(rim.larger))?;
        let clicked = distance(rim.arm_mm, [0.0; 3]);
        let radius = if radii.len() == others + 1 {
            radii.get(before)
        } else {
            (radii.iter()).find(|radius| (**radius - clicked).abs() <= tolerance)
        }?;
        Some(add(centre, scale(normalize(rim.arm_mm)?, *radius)))
    }

    /// The triangles near `local_mm`, each with its number and corners: a body may have
    /// hundreds of thousands, and most are left out by their bounds.
    fn triangles_near(
        &self,
        local_mm: [f64; 3],
        tolerance: f64,
    ) -> impl Iterator<Item = (usize, [[f64; 3]; 3])> {
        let vertices: Vec<_> = self.corners().collect();
        let triangles = self.triangles().enumerate();
        triangles.filter_map(move |(index, corners)| {
            let at = |corner: u32| vertices.get(objects::index(corner)).copied();
            let [a, b, c] = corners.map(at);
            let [a, b, c] = [a?, b?, c?];
            let near = (0..3).all(|axis| {
                let low = a[axis].min(b[axis]).min(c[axis]) - tolerance;
                let high = a[axis].max(b[axis]).max(c[axis]) + tolerance;
                (low..=high).contains(&local_mm[axis])
            });
            near.then_some((index, [a, b, c]))
        })
    }

    fn is_on_a_face(&self, local_mm: [f64; 3], tolerance: f64) -> bool {
        self.triangles_near(local_mm, tolerance)
            .any(|(_, corners)| point_triangle_distance(local_mm, corners) <= tolerance)
    }

    /// Whether `local_mm` is on a line, or where two faces meet or one ends.
    fn is_on_an_edge(&self, local_mm: [f64; 3], tolerance: f64) -> bool {
        let on = |[from, to]: [[f64; 3]; 2]| {
            point_triangle_distance(local_mm, [from, to, to]) <= tolerance
        };
        if let Self::Drawn(drawn) = self {
            return drawn.edges.iter().any(|ends| on(*ends));
        }
        let mut beside = self
            .triangles_near(local_mm, tolerance)
            .filter(|(_, [a, b, c])| [[*a, *b], [*b, *c], [*c, *a]].into_iter().any(on))
            .map(|(index, [a, b, c])| {
                let normal = normalize(cross(sub(b, a), sub(c, a)));
                (self.face_of(index), normal)
            });
        let Some((face, normal)) = beside.next() else {
            return false;
        };
        let mut alone = true;
        let turns = beside.any(|(other, facing)| {
            alone = false;
            match (face, other) {
                (Some(face), Some(other)) => face != other,
                _ => (normal.zip(facing)).is_some_and(|(a, b)| dot(a, b) < CREASE),
            }
        });
        turns || alone
    }
}
