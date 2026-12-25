//! Lines and arcs drawn on their own, and the outline one more of them closes. It reads a
//! snapshot and knows nothing of the window; `edge_drawing` draws what it finds.

use super::flat_face::ShapePlane;
use super::new_outline::ShapeRefusal;
use crate::drawing_plane::arc_geometry;
use crate::drawn_shape::without_scale;
use crate::line_geometry::{planar_points, plane_through};
use crate::*;
use ketchup_model::edge_chain::EdgeNet;
use ketchup_model::profile_offset::{OutlineFault, closed_outline_fault};
use ketchup_model::tolerance::PICK_MATCH_MM;

/// A line or an arc in the world.
#[derive(Clone, Copy, Debug)]
pub(crate) struct EdgeCurve {
    pub(crate) ends: [Vec3; 2],
    /// The point halfway along the arc; none for a line.
    middle: Option<Vec3>,
}

/// An edge drawn on its own, as a part of one line or arc.
pub(crate) struct LooseEdge {
    pub(crate) occurrence: OccurrenceId,
    pub(crate) curve: EdgeCurve,
}

/// What an edge makes with the loose ones.
pub(crate) enum Closing {
    /// It leads back to nothing.
    Open,
    Outline(ClosedOutline),
    /// It leads back to where it began, but no face fits between: they are not in one
    /// plane, cross, or lie on one line.
    NoFace(ShapeRefusal),
}

pub(crate) struct ClosedOutline {
    pub(crate) world: Transform,
    pub(crate) segments: Vec<ProfileSegment>,
    /// The loose edges it takes, by their place in the list.
    pub(crate) used: Vec<usize>,
}

impl EdgeCurve {
    pub(crate) const fn line(ends: [Vec3; 2]) -> Self {
        Self { ends, middle: None }
    }

    /// The arc between `ends` with `middle` halfway along it.
    pub(crate) const fn arc(ends: [Vec3; 2], middle: Vec3) -> Self {
        Self {
            ends,
            middle: Some(middle),
        }
    }

    /// The stored `segment` where `world` places it; `None` for a curve that is no arc.
    fn placed(segment: &ProfileSegment, world: Transform) -> Option<Self> {
        let at = |[x, y]: [f64; 2]| transform_model_point(world, Vec3::new(x, y, 0.0));
        let ends = [segment.start_mm(), segment.end_mm()].map(at);
        match segment {
            ProfileSegment::Line { .. } => Some(Self::line(ends)),
            ProfileSegment::CircularArc { .. } => {
                // An arc stretched one way is none any more.
                without_scale(world)?;
                let middle = profile_segment_polyline(segment, 2)?.get(1).copied()?;
                Some(Self::arc(ends, at(middle)))
            }
            ProfileSegment::CubicBezier { .. } | ProfileSegment::Spline { .. } => None,
        }
    }

    fn points(&self) -> impl Iterator<Item = Vec3> {
        self.ends.into_iter().chain(self.middle)
    }

    fn reversed(self) -> Self {
        let [start, end] = self.ends;
        Self {
            ends: [end, start],
            ..self
        }
    }

    /// Whether `other` runs where this one does, either way.
    pub(crate) fn runs_as(&self, other: &Self) -> bool {
        let same = |a: Vec3, b: Vec3| a.distance(b) <= limits::MIN_LENGTH_MM;
        let [start, end] = other.ends;
        let ends = |a, b| same(self.ends[0], a) && same(self.ends[1], b);
        (ends(start, end) || ends(end, start))
            && match (self.middle, other.middle) {
                (None, None) => true,
                (Some(own), Some(others)) => same(own, others),
                _ => false,
            }
    }

    /// How far it leaves the line through `from` in the direction `way`.
    fn off_line(&self, from: Vec3, way: Vec3) -> Vec3 {
        (self.points().map(|point| cross(way, point - from)))
            .max_by(|a, b| length(*a).total_cmp(&length(*b)))
            .unwrap_or(Vec3::ZERO)
    }
}

/// The lines and arcs of `snapshot` that are parts of their own in the group `parent`, seen,
/// and used by nothing: the program of the document, which `is_made` tells by name, makes its
/// own again, and a part something else names has to stay.
pub(crate) fn loose_edges(
    snapshot: &Snapshot,
    parent: Option<GroupId>,
    is_made: impl Fn(&str) -> bool,
) -> Vec<LooseEdge> {
    let edge = |part: &ketchup_model::document::Occurrence| {
        let [feature] = snapshot.definition(part.definition_id())?.feature_ids() else {
            return None;
        };
        let FeatureKind::Profile {
            segments,
            closed: false,
        } = snapshot.feature(*feature)?.kind()
        else {
            return None;
        };
        let [segment] = &segments[..] else {
            return None;
        };
        (snapshot.occurrence_effectively_visible(part.id())? && !is_made(part.name()))
            .then_some(())?;
        let world = snapshot.world_transform_for_occurrence(part.id())?;
        Some(LooseEdge {
            occurrence: part.id(),
            curve: EdgeCurve::placed(segment, world)?,
        })
    };
    let mut edges = (snapshot
        .occurrences()
        .filter(|part| part.parent() == parent))
    .filter_map(edge)
    .collect::<Vec<_>>();
    let held = {
        let found = (edges.iter().map(|edge| edge.occurrence)).collect::<BTreeSet<_>>();
        snapshot.held_parts(|path| found.contains(&path.root_occurrence()))
    };
    edges.retain(|edge| (held.iter()).all(|held| held.path.root_occurrence() != edge.occurrence));
    edges
}

/// The outline of lines and arcs that run one after the other, each from where the one
/// before it ends, in the plane they lie in; `None` when they lie in none.
pub(crate) fn outline_of(
    run: &[EdgeCurve],
    drawn_in: Option<ShapePlane>,
) -> Option<(Transform, Vec<ProfileSegment>)> {
    let points = (run.iter().flat_map(EdgeCurve::points)).collect::<Vec<_>>();
    let (world, flat) = planar_points(&points, drawn_in)?;
    let mut flat = flat.into_iter();
    let segments = run
        .iter()
        .map(|curve| {
            let (start, end) = (flat.next()?, flat.next()?);
            let ends = [[start.x, start.y], [end.x, end.y]];
            let Some(_) = curve.middle else {
                return Some(ProfileSegment::Line {
                    start_mm: ends[0],
                    end_mm: ends[1],
                });
            };
            let arc = arc_geometry(start, end, flat.next()?)?;
            Some(ProfileSegment::CircularArc {
                start_mm: ends[0],
                end_mm: ends[1],
                center_mm: [arc.center.x, arc.center.y],
                clockwise: arc.clockwise,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    Some((world, segments))
}

/// Finds the outline `new` closes with `edges`: over the fewest of them, in the plane it was
/// drawn in before any other. Ends no farther apart than the shortest edge are one corner.
pub(crate) fn close_with(
    edges: &[EdgeCurve],
    new: &EdgeCurve,
    drawn_in: Option<ShapePlane>,
) -> Closing {
    let curves = [&[*new][..], edges].concat();
    let ends = curves.iter().map(|curve| curve.ends).collect::<Vec<_>>();
    let net = EdgeNet::new(&ends, limits::MIN_LENGTH_MM);
    let [start, end] = net.ends_of(0);
    let Some(any) = net.shortest_way(end, start, |edge| edge != 0) else {
        return Closing::Open;
    };
    if start == end {
        return Closing::Open;
    }
    let way_in = |plane: WorkplaneFrame| {
        let lies_in = |edge: usize| {
            (curves[edge].points()).all(|point| {
                let off = point - Vec3::from(plane.origin_mm);
                dot(off, Vec3::from(plane.normal)).abs() <= PICK_MATCH_MM
            })
        };
        (lies_in(0))
            .then(|| net.shortest_way(end, start, |edge| edge != 0 && lies_in(edge)))
            .flatten()
    };
    let through_new = drawn_in.map(|plane| WorkplaneFrame {
        origin_mm: new.ends[0].to_array(),
        ..plane.frame
    });
    let way = through_new.and_then(way_in).or_else(|| {
        (planes_with(&net, &curves).into_iter())
            .filter_map(way_in)
            .min_by_key(Vec::len)
    });
    let Some(way) = way else {
        let mut points = (any.iter()).flat_map(|step| curves[step.edge].points());
        let line = new.ends[1] - new.ends[0];
        let on_line = |point: Vec3| {
            length(cross(line, point - new.ends[0])) <= limits::MIN_LENGTH_MM * length(line)
        };
        return Closing::NoFace(if new.middle.is_none() && points.all(on_line) {
            ShapeRefusal::NoArea
        } else {
            ShapeRefusal::NotFlat
        });
    };
    if way.len() >= limits::PLANAR_PROFILE_SEGMENTS {
        return Closing::Open;
    }
    // Every corner is one point, the same for both edges that meet there. The outline begins
    // where the new edge ends, which for a chain is its first point.
    let mut run = Vec::with_capacity(way.len() + 1);
    let mut corner = end;
    for step in &way {
        let curve = curves[step.edge];
        let curve = if step.reversed {
            curve.reversed()
        } else {
            curve
        };
        let [first, second] = net.ends_of(step.edge);
        let next = if step.reversed { first } else { second };
        run.push(EdgeCurve {
            ends: [net.point(corner), net.point(next)],
            ..curve
        });
        corner = next;
    }
    run.push(*new);
    let Some((world, segments)) = outline_of(&run, drawn_in) else {
        return Closing::NoFace(ShapeRefusal::NotFlat);
    };
    match closed_outline_fault(&segments) {
        Some(OutlineFault::Crosses) => Closing::NoFace(ShapeRefusal::Crosses),
        Some(OutlineFault::NoArea) => Closing::NoFace(ShapeRefusal::NoArea),
        None => Closing::Outline(ClosedOutline {
            world,
            segments,
            used: way.iter().map(|step| step.edge - 1).collect(),
        }),
    }
}

/// The planes an outline over the first of `curves` can lie in. An arc has one. An outline
/// leaves a line somewhere, at its end or past others on the same line, and the edge it
/// leaves by tells the plane.
fn planes_with(net: &EdgeNet, curves: &[EdgeCurve]) -> Vec<WorkplaneFrame> {
    let new = &curves[0];
    if new.middle.is_some() {
        let points = new.points().collect::<Vec<_>>();
        return plane_through(&points, None).into_iter().collect();
    }
    let [from, to] = new.ends;
    let Some(way) = (to - from).normalized() else {
        return Vec::new();
    };
    let mut planes = Vec::new();
    let [start, end] = net.ends_of(0);
    let mut seen = BTreeSet::from([start, end]);
    let mut next = vec![end];
    while let Some(joint) = next.pop() {
        for &edge in net.edges_at(joint).iter().filter(|edge| **edge != 0) {
            let aside = curves[edge].off_line(from, way);
            if let Some(normal) = (length(aside) > limits::MIN_LENGTH_MM)
                .then(|| aside.normalized())
                .flatten()
            {
                planes.push(WorkplaneFrame {
                    origin_mm: from.to_array(),
                    x_axis: way.to_array(),
                    y_axis: cross(normal, way).to_array(),
                    normal: normal.to_array(),
                });
            } else {
                next.extend(
                    net.ends_of(edge)
                        .into_iter()
                        .filter(|other| seen.insert(*other)),
                );
            }
        }
    }
    planes
}

#[cfg(test)]
#[path = "loose_edges_tests.rs"]
mod tests;
