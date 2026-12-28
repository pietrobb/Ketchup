//! Which cut of a body made one of its faces, read from the graph the body is built by. The names
//! of the faces do not tell: after a cut every face of the body is of the last one.
use super::bounds::{planar_geometry_contains, planar_geometry_distance};
use super::{
    ExactBRepBooleanOperation, ExactBRepGraph, ExactBRepLinearInterval, ExactBRepNodeId,
    ExactBRepOperation, ExactBRepPlanarGeometry, ExactBRepPlanarLoop, ExactBRepPlanarSegment,
    ExactBRepProfile, ExactBRepProfileId,
};
use crate::document::{FeatureId, Transform};
use ketchup_geometry::linalg::{dot, sub};

/// A cut that made a face.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CutOfFace {
    /// The feature that cuts.
    pub feature_id: FeatureId,
    /// Of a round cut, in the measure it was made in.
    pub diameter_mm: Option<f64>,
    /// `None` through the whole body.
    pub blind: Option<BlindCut>,
    pub since: SinceCut,
}

/// How deep a cut was made.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlindCut {
    pub depth_mm: f64,
    /// The line it was made along, in the coordinates of the definition.
    pub along: [f64; 3],
}

/// What was done to the body after the cut.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SinceCut {
    /// Its sizes are not those of the cut now.
    pub stretched: bool,
    /// A face was moved or something cut or joined, so the cut may have another depth now.
    pub reshaped: bool,
    /// The largest fillet or chamfer: the wall of the cut may end at one instead of at the face.
    pub finish_mm: f64,
}

/// How far the faces a later Push/Pull moved may lie from where the cut left them: each sum of
/// some of the distances.
#[derive(Clone)]
struct Moved(Vec<f64>);

impl Moved {
    /// Of faces moved more times than this only some places are looked at.
    const MOST: usize = 1024;

    fn by(&mut self, distance_mm: f64) {
        if self.0.len() < Self::MOST {
            let further = self.0.iter().map(|moved| moved + distance_mm);
            self.0.extend(further.collect::<Vec<_>>());
        }
    }

    fn furthest(&self) -> f64 {
        self.0.iter().fold(0.0, |most, moved| moved.abs().max(most))
    }

    /// Whether a face can lie `off_mm` to either side of where the cut left it.
    fn reaches(&self, off_mm: f64, tolerance_mm: f64) -> bool {
        (self.0.iter()).any(|moved| (moved.abs() - off_mm.abs()).abs() <= tolerance_mm)
    }
}

/// A straight side of the outline of a cut, which leaves a flat wall. The graph does not tell
/// which way a Push/Pull moved a face, but a flat wall only moves square to its side.
struct FlatSide {
    start: [f64; 2],
    direction: [f64; 2],
    length: f64,
}

impl FlatSide {
    fn all_of(geometry: &ExactBRepPlanarGeometry) -> Vec<Self> {
        let of_loop = |planar_loop: &ExactBRepPlanarLoop| match planar_loop {
            ExactBRepPlanarLoop::Boundary { segments } => Self::of_segments(segments),
            ExactBRepPlanarLoop::Circle { .. } => Vec::new(),
        };
        match geometry {
            ExactBRepPlanarGeometry::Boundary { segments, .. } => Self::of_segments(segments),
            ExactBRepPlanarGeometry::Region { outer, holes } => std::iter::once(outer)
                .chain(holes)
                .flat_map(of_loop)
                .collect(),
            ExactBRepPlanarGeometry::Circle { .. } | ExactBRepPlanarGeometry::Spline { .. } => {
                Vec::new()
            }
        }
    }

    fn of_segments(segments: &[ExactBRepPlanarSegment]) -> Vec<Self> {
        (segments.iter())
            .filter_map(|segment| {
                let ExactBRepPlanarSegment::Line {
                    start_bits,
                    end_bits,
                } = segment
                else {
                    return None;
                };
                let [start, end] = [start_bits, end_bits].map(|bits| bits.map(f64::from_bits));
                let edge = [end[0] - start[0], end[1] - start[1]];
                let length = edge[0].hypot(edge[1]);
                (length > 0.0).then(|| Self {
                    start,
                    direction: edge.map(|part| part / length),
                    length,
                })
            })
            .collect()
    }

    /// How far beside the side `point` lies, and how far along it.
    fn place(&self, point: [f64; 2]) -> [f64; 2] {
        let [x, y] = [point[0] - self.start[0], point[1] - self.start[1]];
        let [along_x, along_y] = self.direction;
        [x * along_y - y * along_x, x * along_x + y * along_y]
    }

    /// Whether `point` lies on the side as later moves may have left it: beside where it was, and
    /// longer by as much as its neighbours moved.
    fn may_hold(&self, point: [f64; 2], moved: &Moved, tolerance_mm: f64) -> bool {
        let [off, along] = self.place(point);
        let reach = moved.furthest() + tolerance_mm;
        moved.reaches(off, tolerance_mm) && (-reach..=self.length + reach).contains(&along)
    }

    /// Whether the flat wall through `points` is that of this side. Beyond the cut the body itself
    /// can have a face in the same plane, so it has to run along some of the side.
    fn may_be_wall(&self, points: &[[f64; 2]], moved: &Moved, tolerance_mm: f64) -> bool {
        let Some(first) = points.first() else {
            return false;
        };
        let [off, _] = self.place(*first);
        let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
        for point in points {
            let [beside, along] = self.place(*point);
            if (beside - off).abs() > tolerance_mm || !self.may_hold(*point, moved, tolerance_mm) {
                return false;
            }
            (low, high) = (low.min(along), high.max(along));
        }
        low < self.length - tolerance_mm && high > tolerance_mm
    }
}

/// The placement a node of the graph holds; its validation lets no other matrix in.
fn placement(matrix_bits: &[u64; 16]) -> Option<Transform> {
    Transform::from_matrix(matrix_bits.map(f64::from_bits)).ok()
}

/// `corners` before the body was placed by `placement`.
fn placed_back(corners: &[[f64; 3]], placement: Transform) -> Option<Vec<[f64; 3]>> {
    let back = placement.inverse()?;
    Some((corners.iter().map(|corner| back.transform_point(*corner))).collect())
}

impl ExactBRepGraph {
    /// The latest cut with a wall or a floor the whole face with these `corners` lies on, in the
    /// coordinates of the definition; `None` for a face of the body itself.
    #[must_use]
    pub fn cut_of_face(&self, corners: &[[f64; 3]], tolerance_mm: f64) -> Option<CutOfFace> {
        let last = self.nodes.last()?.id;
        (!corners.is_empty()).then(|| {
            let unmoved = Moved(vec![0.0]);
            self.cut_within(last, corners.to_vec(), unmoved, tolerance_mm)
        })?
    }

    fn cut_within(
        &self,
        mut at: ExactBRepNodeId,
        mut corners: Vec<[f64; 3]>,
        mut moved: Moved,
        tolerance_mm: f64,
    ) -> Option<CutOfFace> {
        let mut since = SinceCut::default();
        let mut placements = Vec::new();
        loop {
            let node = self.nodes.get(at.index())?;
            let found = match &node.operation {
                ExactBRepOperation::ProfileCut {
                    profile,
                    depth_bits,
                    interval,
                    ..
                } => {
                    let blind = depth_bits.is_some();
                    (self.swept(*profile, *interval, blind, &corners, &moved, tolerance_mm)).then(
                        || {
                            let geometry = self.profile(*profile).map(|profile| &profile.geometry);
                            CutOfFace {
                                feature_id: FeatureId(node.source_feature_id),
                                diameter_mm: match geometry {
                                    Some(ExactBRepPlanarGeometry::Circle {
                                        radius_bits, ..
                                    }) => Some(f64::from_bits(*radius_bits) * 2.0),
                                    _ => None,
                                },
                                blind: depth_bits.map(|depth_bits| BlindCut {
                                    depth_mm: f64::from_bits(depth_bits),
                                    along: interval.direction(),
                                }),
                                since,
                            }
                        },
                    )
                }
                ExactBRepOperation::Boolean {
                    operation: ExactBRepBooleanOperation::Cut,
                    tool,
                    ..
                } => {
                    (self.is_on_sweep(*tool, &corners, &moved, tolerance_mm)).then_some(CutOfFace {
                        feature_id: FeatureId(node.source_feature_id),
                        diameter_mm: None,
                        blind: None,
                        since,
                    })
                }
                ExactBRepOperation::Boolean { tool, .. } => self
                    .cut_within(*tool, corners.clone(), moved.clone(), tolerance_mm)
                    .map(|found| CutOfFace {
                        since: SinceCut {
                            stretched: since.stretched || found.since.stretched,
                            reshaped: true,
                            finish_mm: since.finish_mm.max(found.since.finish_mm),
                        },
                        ..found
                    }),
                _ => None,
            };
            if let Some(mut found) = found {
                if let Some(blind) = &mut found.blind {
                    for placement in placements.iter().rev() {
                        blind.along = Transform::transform_vector(*placement, blind.along);
                    }
                }
                return Some(found);
            }
            match &node.operation {
                ExactBRepOperation::RigidTransform { matrix_bits, .. }
                | ExactBRepOperation::Scale { matrix_bits, .. } => {
                    let placed = placement(matrix_bits)?;
                    corners = placed_back(&corners, placed)?;
                    placements.push(placed);
                    since.stretched |= matches!(node.operation, ExactBRepOperation::Scale { .. });
                }
                ExactBRepOperation::EdgeFinish { amount_bits, .. } => {
                    since.finish_mm = since.finish_mm.max(f64::from_bits(*amount_bits));
                }
                ExactBRepOperation::FaceOffset { distance_bits, .. } => {
                    moved.by(f64::from_bits(*distance_bits));
                    since.reshaped = true;
                }
                _ => since.reshaped = true,
            }
            // The body it changes comes first.
            at = *node.operation.dependencies().first()?;
        }
    }

    /// Whether the face lies on a side or an end of the extruded body `at`, or of one it is made
    /// of.
    fn is_on_sweep(
        &self,
        at: ExactBRepNodeId,
        corners: &[[f64; 3]],
        moved: &Moved,
        tolerance_mm: f64,
    ) -> bool {
        let Some(node) = self.nodes.get(at.index()) else {
            return false;
        };
        match &node.operation {
            ExactBRepOperation::Extrude {
                profile, interval, ..
            } => self.swept(*profile, *interval, true, corners, moved, tolerance_mm),
            ExactBRepOperation::ProfileCut {
                target,
                profile,
                depth_bits,
                interval,
                ..
            } => {
                let blind = depth_bits.is_some();
                self.swept(*profile, *interval, blind, corners, moved, tolerance_mm)
                    || self.is_on_sweep(*target, corners, moved, tolerance_mm)
            }
            ExactBRepOperation::Boolean { target, tool, .. } => [target, tool]
                .into_iter()
                .any(|body| self.is_on_sweep(*body, corners, moved, tolerance_mm)),
            ExactBRepOperation::RigidTransform {
                target,
                matrix_bits,
            } => placement(matrix_bits)
                .and_then(|placed| placed_back(corners, placed))
                .is_some_and(|corners| self.is_on_sweep(*target, &corners, moved, tolerance_mm)),
            _ => false,
        }
    }

    fn profile(&self, id: ExactBRepProfileId) -> Option<&ExactBRepProfile> {
        self.profiles.iter().find(|profile| profile.id == id)
    }

    /// Whether the face lies on the wall `profile` sweeps along `interval` or, when it is
    /// `blind`, on an end of it. A Push/Pull lengthens or shortens the wall, moves the end, and
    /// moves a flat wall aside.
    fn swept(
        &self,
        profile: ExactBRepProfileId,
        interval: ExactBRepLinearInterval,
        blind: bool,
        corners: &[[f64; 3]],
        moved: &Moved,
        tolerance_mm: f64,
    ) -> bool {
        let Some(profile) = self.profile(profile) else {
            return false;
        };
        let [origin, x_axis, y_axis, _] = profile.frame().to_vectors();
        let (start, end) = (interval.start_mm(), interval.end_mm());
        let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
        let (mut on_outline, mut inside) = (true, true);
        let sides = if moved.furthest() > 0.0 {
            FlatSide::all_of(&profile.geometry)
        } else {
            Vec::new()
        };
        let mut points = Vec::with_capacity(corners.len());
        for corner in corners {
            let relative = sub(*corner, origin);
            let along = dot(relative, interval.direction());
            (low, high) = (low.min(along), high.max(along));
            let local = [dot(relative, x_axis), dot(relative, y_axis)];
            let near = planar_geometry_distance(&profile.geometry, local)
                .is_some_and(|distance| distance <= tolerance_mm);
            on_outline &= near;
            inside &= near
                || planar_geometry_contains(&profile.geometry, local)
                || (sides.iter()).any(|side| side.may_hold(local, moved, tolerance_mm));
            points.push(local);
        }
        let on_wall =
            on_outline || (sides.iter()).any(|side| side.may_be_wall(&points, moved, tolerance_mm));
        let reach = moved.furthest() + tolerance_mm;
        // Beyond the cut the side of the body itself can go on in the plane of a flat wall.
        let meets = matches!(profile.geometry, ExactBRepPlanarGeometry::Circle { .. })
            || (low < end - tolerance_mm && high > start + tolerance_mm);
        let within = !blind || (meets && low >= start - reach && high <= end + reach);
        let is_level = high - low <= tolerance_mm;
        let at_an_end = blind
            && is_level
            && (moved.0.iter())
                .flat_map(|moved| [start - moved, start + moved, end - moved, end + moved])
                .any(|at| (low - at).abs() <= tolerance_mm);
        (within && on_wall && !is_level) || (at_an_end && inside)
    }
}
