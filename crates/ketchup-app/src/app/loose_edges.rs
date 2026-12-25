//! Lines and arcs drawn on their own, and the outline one more of them closes. It reads a
//! snapshot and knows nothing of the window; `edge_drawing` draws what it finds.

use super::flat_face::ShapePlane;
use super::new_outline::ShapeRefusal;
use crate::drawing_plane::arc_geometry;
use crate::drawn_shape::without_scale;
use crate::line_geometry::{planar_points, plane_through};
use crate::*;
use ketchup_model::edge_chain::{ChainStep, EdgeNet};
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

    /// The straight line that goes the way the curve ends, up to its end, and whether it only
    /// touches an arc there; `None` without a length.
    pub(crate) fn last_way(&self) -> Option<([Vec3; 2], bool)> {
        let [start, end] = self.ends;
        let Some(middle) = self.middle else {
            return Some((self.ends, false));
        };
        // Half of the arc goes halfway between its chord and the way it ends.
        let (chord, half) = ((end - start).normalized()?, (end - middle).normalized()?);
        let way = half * (2.0 * dot(chord, half)) - chord;
        Some(([end - way * length(end - middle), end], true))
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

    #[cfg(test)]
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

    /// Whether it leads from one of `points` to the next, or back.
    pub(crate) fn joins_next(&self, points: &[Vec3]) -> bool {
        let same = |a: Vec3, b: Vec3| a.distance(b) <= limits::MIN_LENGTH_MM;
        let [start, end] = self.ends;
        points.windows(2).any(|pair| {
            (same(pair[0], start) && same(pair[1], end))
                || (same(pair[0], end) && same(pair[1], start))
        })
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

/// How many ways round are tried before one that crosses itself is refused.
const WAYS_TRIED: usize = 32;

/// Finds the outline `new` closes with `edges`: over `own`, those of the chain it goes on
/// from, by their place in the list, before any other; over the fewest of them, in the plane
/// it was drawn in before any other. A way that makes no face gives way to a longer one. Ends
/// no farther apart than the shortest edge are one corner.
pub(crate) fn close_with(
    edges: &[EdgeCurve],
    new: &EdgeCurve,
    drawn_in: Option<ShapePlane>,
    own: &[usize],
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
    let mut refusal = None;
    let own = own.iter().map(|edge| edge + 1).collect::<BTreeSet<_>>();
    let search = Search::new(&net, &curves, drawn_in);
    for chain in [true, false] {
        match search.outline(|edge| edge != 0 && (!chain || own.contains(&edge))) {
            Ok(outline) => return Closing::Outline(outline),
            Err(why) => refusal = refusal.or(why),
        }
    }
    if let Some(refusal) = refusal {
        return Closing::NoFace(refusal);
    }
    let mut points = (any.iter()).flat_map(|step| curves[step.edge].points());
    let line = new.ends[1] - new.ends[0];
    let on_line = |point: Vec3| {
        length(cross(line, point - new.ends[0])) <= limits::MIN_LENGTH_MM * length(line)
    };
    Closing::NoFace(if new.middle.is_none() && points.all(on_line) {
        ShapeRefusal::NoArea
    } else {
        ShapeRefusal::NotFlat
    })
}

/// The search for the outline that the first of `curves` closes.
struct Search<'a> {
    net: &'a EdgeNet,
    curves: &'a [EdgeCurve],
    drawn_in: Option<ShapePlane>,
    /// The planes it can lie in and which of the curves lie in each, the plane it is drawn
    /// in first.
    planes: Vec<(WorkplaneFrame, Vec<bool>)>,
}

/// A way in one of the planes, from the end of the new edge to its start.
struct WayRound {
    plane: usize,
    steps: Vec<ChainStep>,
    /// The edges it was not to use.
    without: BTreeSet<usize>,
}

impl<'a> Search<'a> {
    fn new(net: &'a EdgeNet, curves: &'a [EdgeCurve], drawn_in: Option<ShapePlane>) -> Self {
        let through_new = drawn_in.map(|plane| WorkplaneFrame {
            origin_mm: curves[0].ends[0].to_array(),
            ..plane.frame
        });
        let planes = (through_new.into_iter().chain(planes_with(net, curves)))
            .map(|plane| {
                let lies_in = |point| height_over(&plane, point).abs() <= PICK_MATCH_MM;
                let lying = (curves.iter())
                    .map(|curve| curve.points().all(lies_in))
                    .collect::<Vec<_>>();
                (plane, lying)
            })
            .filter(|(_, lying)| lying[0])
            .collect();
        Self {
            net,
            curves,
            drawn_in,
            planes,
        }
    }

    fn way(
        &self,
        plane: usize,
        without: BTreeSet<usize>,
        usable: &impl Fn(usize) -> bool,
    ) -> Option<WayRound> {
        let [start, end] = self.net.ends_of(0);
        let lying = &self.planes[plane].1;
        let steps = self.net.shortest_way(end, start, |edge| {
            usable(edge) && lying[edge] && !without.contains(&edge)
        })?;
        Some(WayRound {
            plane,
            steps,
            without,
        })
    }

    /// The outline over the edges `usable` accepts; else why the first way round makes none,
    /// `None` when there is none in one plane.
    fn outline(
        &self,
        usable: impl Fn(usize) -> bool,
    ) -> Result<ClosedOutline, Option<ShapeRefusal>> {
        let mut ways = (0..self.planes.len())
            .filter_map(|plane| self.way(plane, BTreeSet::new(), &usable))
            .collect::<Vec<_>>();
        let mut refusal = None;
        for _ in 0..WAYS_TRIED {
            let drawn_in = |way: &WayRound| self.drawn_in.is_some() && way.plane == 0;
            let next = (ways.iter().enumerate())
                .min_by_key(|(_, way)| (!drawn_in(way), way.steps.len()))
                .map(|(index, _)| index);
            let Some(next) = next else {
                break;
            };
            let way = ways.swap_remove(next);
            match self.outline_over(&way) {
                Ok(outline) => return Ok(outline),
                Err(why) => refusal = refusal.or(Some(why)),
            }
            for step in &way.steps {
                let mut without = way.without.clone();
                without.insert(step.edge);
                let other = self.way(way.plane, without, &usable);
                ways.extend(other.filter(|other| {
                    (ways.iter())
                        .all(|known| known.plane != other.plane || known.steps != other.steps)
                }));
            }
        }
        Err(refusal)
    }

    fn outline_over(&self, way: &WayRound) -> Result<ClosedOutline, ShapeRefusal> {
        if way.steps.len() >= limits::PLANAR_PROFILE_SEGMENTS {
            return Err(ShapeRefusal::TooManyEdges);
        }
        let plane = &self.planes[way.plane].0;
        let flat = |point: Vec3| point - Vec3::from(plane.normal) * height_over(plane, point);
        // Every corner is one point, the same for both edges that meet there. The outline
        // begins where the new edge ends, which for a chain is its first point.
        let mut run = Vec::with_capacity(way.steps.len() + 1);
        let mut corner = self.net.ends_of(0)[1];
        for step in &way.steps {
            let curve = self.curves[step.edge];
            let [first, second] = self.net.ends_of(step.edge);
            let next = if step.reversed { first } else { second };
            run.push(EdgeCurve {
                ends: [corner, next].map(|joint| flat(self.net.point(joint))),
                middle: curve.middle.map(flat),
            });
            corner = next;
        }
        let new = &self.curves[0];
        run.push(EdgeCurve {
            ends: new.ends.map(flat),
            middle: new.middle.map(flat),
        });
        let (world, segments) = outline_of(&run, self.drawn_in).ok_or(ShapeRefusal::NotFlat)?;
        match closed_outline_fault(&segments) {
            Some(OutlineFault::Crosses) => Err(ShapeRefusal::Crosses),
            Some(OutlineFault::NoArea) => Err(ShapeRefusal::NoArea),
            None => Ok(ClosedOutline {
                world,
                segments,
                used: way.steps.iter().map(|step| step.edge - 1).collect(),
            }),
        }
    }
}

/// How far `point` lies over `plane`.
fn height_over(plane: &WorkplaneFrame, point: Vec3) -> f64 {
    dot(
        point - Vec3::from(plane.origin_mm),
        Vec3::from(plane.normal),
    )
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
