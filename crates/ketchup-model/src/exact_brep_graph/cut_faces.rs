//! Which cut of a body made one of its faces, or which Union brought it, read from the graph the
//! body is built by. The names of the faces do not tell: after a cut every face of the body is of
//! the last one.
use super::bounds::{planar_geometry_contains, planar_geometry_distance};
use super::{
    ExactBRepBooleanOperation, ExactBRepGraph, ExactBRepLinearInterval, ExactBRepNodeId,
    ExactBRepOperation, ExactBRepPlanarGeometry, ExactBRepPlanarLoop, ExactBRepPlanarSegment,
    ExactBRepProfile, ExactBRepProfileId,
};
use crate::document::{FeatureId, Transform};
use ketchup_geometry::linalg::{add, cross, dot, level_axes, normalize, scale, sub};
use ketchup_tolerance::ROUNDING;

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

/// What a face comes from; neither for one of the body itself, before anything was cut.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FaceOrigin {
    pub cut: Option<CutOfFace>,
    /// The bodies joined to another that the face came with, the innermost last.
    pub joined: Vec<JoinedWith>,
}

/// A body that was joined to another.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JoinedWith {
    /// The feature that joined it.
    pub feature_id: FeatureId,
    /// From the coordinates the face is given in to those the body had before it was placed.
    pub placed_back: Transform,
}

/// A picked face.
#[derive(Clone)]
struct Face {
    /// Of its triangles, three by three.
    corners: Vec<[f64; 3]>,
    /// A point off the face, on the side the material is not on.
    outside: [f64; 3],
    /// Where it was clicked, when only what is there is looked for.
    clicked: Option<[f64; 3]>,
    /// A point in the material under the clicked one of a flat face.
    beneath: Option<[f64; 3]>,
}

impl Face {
    /// How far around a clicked point the face is looked at, in tolerances.
    const CLICKED_REACH: f64 = 10.0;

    fn new(corners: &[[f64; 3]]) -> Option<Self> {
        let (corner, normal) = Self::plane(corners)?;
        Some(Self {
            corners: corners.to_vec(),
            outside: add(corner, normal),
            clicked: None,
            beneath: None,
        })
    }

    /// A corner of the largest triangle and the way it looks.
    fn plane(corners: &[[f64; 3]]) -> Option<([f64; 3], [f64; 3])> {
        let (corner, across) = (corners.as_chunks::<3>().0.iter())
            .map(|[a, b, c]| (*a, cross(sub(*b, *a), sub(*c, *a))))
            .max_by(|(_, one), (_, other)| dot(*one, *one).total_cmp(&dot(*other, *other)))?;
        Some((corner, normalize(across)?))
    }

    /// What of the face is at `point`: a small piece of a flat one. A round one stays whole, for
    /// the triangle that was clicked lies inside it, but only its height at `point` counts.
    fn at(corners: &[[f64; 3]], point: [f64; 3], tolerance_mm: f64) -> Option<Self> {
        let (corner, normal) = Self::plane(corners)?;
        let off = |point: [f64; 3]| dot(sub(point, corner), normal);
        if (corners.iter()).any(|corner| off(*corner).abs() > tolerance_mm) {
            return Some(Self {
                clicked: Some(point),
                ..Self::new(corners)?
            });
        }
        let point = sub(point, scale(normal, off(point)));
        let reach = tolerance_mm * Self::CLICKED_REACH;
        let [across, up] = level_axes(normal)?.map(|axis| scale(axis, reach));
        Some(Self {
            corners: vec![
                add(point, across),
                add(point, up),
                sub(point, across),
                sub(point, up),
            ],
            outside: add(point, normal),
            clicked: Some(point),
            beneath: Some(sub(point, scale(normal, reach))),
        })
    }

    /// The face before the body was placed by `placement`.
    fn placed_back(&self, placement: Transform) -> Option<Self> {
        let back = placement.inverse()?;
        Some(Self {
            corners: (self.corners.iter())
                .map(|corner| back.transform_point(*corner))
                .collect(),
            outside: back.transform_point(self.outside),
            clicked: self.clicked.map(|point| back.transform_point(point)),
            beneath: self.beneath.map(|point| back.transform_point(point)),
        })
    }
}

/// How far the faces a later Push/Pull moved may lie from where the cut left them, along the way
/// they look: each sum of some of the distances.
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

    /// How far the picked face itself may have been moved.
    fn of_face(&self, aside: bool) -> &[f64] {
        if aside { &self.0 } else { &[0.0] }
    }
}

/// Whether one of `places` is `off_mm`.
fn is_one_of(places: &[f64], off_mm: f64, tolerance_mm: f64) -> bool {
    (places.iter()).any(|place| (place - off_mm).abs() <= tolerance_mm)
}

/// The face looked for on the surfaces of a graph.
struct Sought<'a> {
    face: &'a Face,
    moved: &'a Moved,
    /// Whether the face itself may have been moved, or only those around it.
    aside: bool,
    tolerance_mm: f64,
}

/// A straight side of an outline, which leaves a flat wall. The graph does not tell which face a
/// Push/Pull moved, but a flat wall only moves square to its side.
struct FlatSide {
    start: [f64; 2],
    direction: [f64; 2],
    length: f64,
    /// 1 when the wall looks to the right of `direction`, -1 when to the left.
    looks: f64,
}

impl FlatSide {
    /// The walls look into the outline when it is `hollow`, out of it otherwise.
    fn all_of(geometry: &ExactBRepPlanarGeometry, hollow: bool, tolerance_mm: f64) -> Vec<Self> {
        let of_segments = |segments: &[ExactBRepPlanarSegment]| {
            let mut sides = Self::of_segments(segments);
            // The inside is on the same hand of every side of a loop.
            if let Some(first) = sides.first() {
                let middle = first.length / 2.0;
                let [x, y] = first.direction;
                let right = [
                    first.start[0] + x * middle + y * tolerance_mm,
                    first.start[1] + y * middle - x * tolerance_mm,
                ];
                if planar_geometry_contains(geometry, right) != hollow {
                    for side in &mut sides {
                        side.looks = -1.0;
                    }
                }
            }
            sides
        };
        let of_loop = |planar_loop: &ExactBRepPlanarLoop| match planar_loop {
            ExactBRepPlanarLoop::Boundary { segments } => of_segments(segments),
            ExactBRepPlanarLoop::Circle { .. } => Vec::new(),
        };
        match geometry {
            ExactBRepPlanarGeometry::Boundary { segments, .. } => of_segments(segments),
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
                    looks: 1.0,
                })
            })
            .collect()
    }

    /// How far before the wall `point` lies, and how far along it.
    fn place(&self, point: [f64; 2]) -> [f64; 2] {
        let [x, y] = [point[0] - self.start[0], point[1] - self.start[1]];
        let [along_x, along_y] = self.direction;
        [
            (x * along_y - y * along_x) * self.looks,
            x * along_x + y * along_y,
        ]
    }

    /// Whether `point` lies on the side, moved to one of `places` and longer by as much as its
    /// neighbours moved.
    fn may_hold(&self, point: [f64; 2], places: &[f64], reach: f64, tolerance_mm: f64) -> bool {
        let [off, along] = self.place(point);
        is_one_of(places, off, tolerance_mm) && (-reach..=self.length + reach).contains(&along)
    }

    /// Whether the flat wall through `points` lies on the side, whichever way it looks. Beyond
    /// the cut the body itself can have a face in the same plane, so it has to run along some of
    /// the side.
    fn may_carry(
        &self,
        points: &[[f64; 2]],
        places: &[f64],
        reach: f64,
        tolerance_mm: f64,
    ) -> bool {
        let Some(first) = points.first() else {
            return false;
        };
        let [off, _] = self.place(*first);
        let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
        for point in points {
            let [beside, along] = self.place(*point);
            if (beside - off).abs() > tolerance_mm
                || !self.may_hold(*point, places, reach, tolerance_mm)
            {
                return false;
            }
            (low, high) = (low.min(along), high.max(along));
        }
        low < self.length - tolerance_mm && high > tolerance_mm
    }

    /// Whether the flat wall through `points` is a step left at an end of the side. A Push/Pull
    /// moves the side straight, so beside a neighbour that is not square to it the side leaves a
    /// wall from where it was to where it went. `outside` is a point the wall looks to.
    fn may_leave(
        &self,
        points: &[[f64; 2]],
        outside: [f64; 2],
        sides: &[Self],
        places: &[f64],
        reach: f64,
        tolerance_mm: f64,
    ) -> bool {
        let Some(first) = points.first() else {
            return false;
        };
        let [_, at] = self.place(*first);
        let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
        for point in points {
            let [off, along] = self.place(*point);
            if (along - at).abs() > tolerance_mm {
                return false;
            }
            (low, high) = (low.min(off), high.max(off));
        }
        // Another moved wall can hide where the step starts, but not where it goes to.
        let (gone_to, outward) = if high <= tolerance_mm {
            (low, true)
        } else if low >= -tolerance_mm {
            (high, false)
        } else {
            return false;
        };
        if gone_to.abs() <= tolerance_mm || !is_one_of(places, gone_to, tolerance_mm) {
            return false;
        }
        let on_side = |along: f64| {
            [
                self.start[0] + self.direction[0] * along,
                self.start[1] + self.direction[1] * along,
            ]
        };
        let looks_on = self.place(outside)[1] > at;
        [(0.0, true), (self.length, false)]
            .into_iter()
            .any(|(end, is_start)| {
                // The recess behind the side looks to its middle, the ledge before it away.
                looks_on == (is_start == outward)
                    && ((at - end).abs() <= tolerance_mm
                        // The neighbour was moved first, so the side ended where that went.
                        || sides.iter().any(|other| {
                            let [x, y] = other.direction;
                            let turn = x * self.direction[1] - y * self.direction[0];
                            turn.abs() > ROUNDING
                                && other.may_hold(on_side(end), &[0.0], tolerance_mm, tolerance_mm)
                                && other.may_hold(on_side(at), places, reach, tolerance_mm)
                        }))
            })
    }
}

/// The placement a node of the graph holds; its validation lets no other matrix in.
fn placement(matrix_bits: &[u64; 16]) -> Option<Transform> {
    Transform::from_matrix(matrix_bits.map(f64::from_bits)).ok()
}

impl ExactBRepGraph {
    /// The cut [`Self::origin_of_face`] finds.
    #[must_use]
    pub fn cut_of_face(&self, corners: &[[f64; 3]], tolerance_mm: f64) -> Option<CutOfFace> {
        self.origin_of_face(corners, tolerance_mm)?.cut
    }

    /// The latest cut with a wall or a floor the whole face with triangles of these `corners` lies
    /// on, in the coordinates of the definition, and the joined bodies it came with. A face that
    /// several bodies share came with none; `None` when nothing tells what made it.
    #[must_use]
    pub fn origin_of_face(&self, corners: &[[f64; 3]], tolerance_mm: f64) -> Option<FaceOrigin> {
        self.origin_of(&Face::new(corners)?, tolerance_mm)
    }

    /// What [`Self::origin_of_face`] finds for the one of the bodies sharing the face that is at
    /// `point` of it.
    #[must_use]
    pub fn origin_at(
        &self,
        corners: &[[f64; 3]],
        point: [f64; 3],
        tolerance_mm: f64,
    ) -> Option<FaceOrigin> {
        self.origin_of(&Face::at(corners, point, tolerance_mm)?, tolerance_mm)
    }

    fn origin_of(&self, face: &Face, tolerance_mm: f64) -> Option<FaceOrigin> {
        let last = self.nodes.last()?.id;
        // A wall can have been moved to where the body has a face, so what the face lies on as it
        // was made comes first.
        [false, true].into_iter().find_map(|aside| {
            let unmoved = Moved(vec![0.0]);
            self.made_within(last, face.clone(), unmoved, aside, tolerance_mm)
        })
    }

    fn made_within(
        &self,
        mut at: ExactBRepNodeId,
        mut face: Face,
        mut moved: Moved,
        aside: bool,
        tolerance_mm: f64,
    ) -> Option<FaceOrigin> {
        let mut since = SinceCut::default();
        let mut placements = Vec::new();
        let mut of_body = false;
        let mut joined = None::<Vec<JoinedWith>>;
        let mut placed_back = Transform::identity();
        let mut came_with = Vec::new();
        loop {
            let node = self.nodes.get(at.index())?;
            let sought = Sought {
                face: &face,
                moved: &moved,
                aside,
                tolerance_mm,
            };
            let found = match &node.operation {
                ExactBRepOperation::ProfileCut {
                    profile,
                    depth_bits,
                    interval,
                    ..
                } => {
                    let blind = depth_bits.is_some();
                    (self.swept(*profile, *interval, blind, true, &sought)).then(|| {
                        let geometry = self.profile(*profile).map(|profile| &profile.geometry);
                        CutOfFace {
                            feature_id: FeatureId(node.source_feature_id),
                            diameter_mm: match geometry {
                                Some(ExactBRepPlanarGeometry::Circle { radius_bits, .. }) => {
                                    Some(f64::from_bits(*radius_bits) * 2.0)
                                }
                                _ => None,
                            },
                            blind: depth_bits.map(|depth_bits| BlindCut {
                                depth_mm: f64::from_bits(depth_bits),
                                along: interval.direction(),
                            }),
                            since,
                        }
                    })
                }
                ExactBRepOperation::Boolean {
                    operation: ExactBRepBooleanOperation::Cut,
                    tool,
                    ..
                } => (self.is_on_sweep(*tool, true, &sought)).then_some(CutOfFace {
                    feature_id: FeatureId(node.source_feature_id),
                    diameter_mm: None,
                    blind: None,
                    since,
                }),
                ExactBRepOperation::Boolean {
                    operation, tool, ..
                } => {
                    let within =
                        self.made_within(*tool, face.clone(), moved.clone(), aside, tolerance_mm);
                    within.and_then(|within| {
                        let own = match self.nodes.get(tool.index()).map(|node| &node.operation) {
                            Some(ExactBRepOperation::RigidTransform { matrix_bits, .. }) => {
                                placement(matrix_bits)?.inverse()?.compose(placed_back)
                            }
                            _ => placed_back,
                        };
                        let with = matches!(operation, ExactBRepBooleanOperation::Union)
                            .then_some(JoinedWith {
                                feature_id: FeatureId(node.source_feature_id),
                                placed_back: own,
                            })
                            .into_iter()
                            .chain(within.joined.into_iter().map(|inner| JoinedWith {
                                placed_back: inner.placed_back.compose(placed_back),
                                ..inner
                            }))
                            .collect::<Vec<_>>();
                        if let Some(found) = within.cut {
                            came_with = with;
                            return Some(CutOfFace {
                                since: SinceCut {
                                    stretched: since.stretched || found.since.stretched,
                                    reshaped: true,
                                    finish_mm: since.finish_mm.max(found.since.finish_mm),
                                },
                                ..found
                            });
                        }
                        // Of a face that two bodies share neither is told.
                        if with.is_empty() || joined.is_some() {
                            of_body = true;
                        } else {
                            joined = Some(with);
                        }
                        None
                    })
                }
                ExactBRepOperation::Extrude {
                    profile, interval, ..
                } => {
                    of_body |= self.swept(*profile, *interval, true, false, &sought);
                    None
                }
                ExactBRepOperation::Revolve {
                    profile,
                    axis_start_bits,
                    axis_end_bits,
                    ..
                } => {
                    let axis = [axis_start_bits, axis_end_bits].map(|end| end.map(f64::from_bits));
                    of_body |= self.turned(*profile, axis, &sought);
                    None
                }
                _ => None,
            };
            if let Some(mut found) = found {
                if let Some(blind) = &mut found.blind {
                    for placement in placements.iter().rev() {
                        blind.along = Transform::transform_vector(*placement, blind.along);
                    }
                }
                return Some(FaceOrigin {
                    cut: Some(found),
                    joined: came_with,
                });
            }
            match &node.operation {
                ExactBRepOperation::RigidTransform { matrix_bits, .. }
                | ExactBRepOperation::Scale { matrix_bits, .. } => {
                    let placed = placement(matrix_bits)?;
                    face = face.placed_back(placed)?;
                    placed_back = placed.inverse()?.compose(placed_back);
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
            // Where a cut took the material away, what is there now came later.
            let is_later = moved.0.len() == 1
                && (face.beneath).is_some_and(|point| match &node.operation {
                    ExactBRepOperation::ProfileCut {
                        profile,
                        depth_bits,
                        interval,
                        ..
                    } => self.sweeps_over(
                        *profile,
                        *interval,
                        depth_bits.is_some(),
                        point,
                        tolerance_mm,
                    ),
                    ExactBRepOperation::Boolean {
                        operation: ExactBRepBooleanOperation::Cut,
                        tool,
                        ..
                    } => self.encloses(*tool, point, tolerance_mm),
                    _ => false,
                });
            // The body it changes comes first.
            let before = node.operation.dependencies().first().copied();
            let Some(target) = before.filter(|_| !is_later) else {
                return if of_body {
                    Some(FaceOrigin::default())
                } else {
                    joined.map(|joined| FaceOrigin { cut: None, joined })
                };
            };
            at = target;
        }
    }

    /// Whether `point` is in what `profile` sweeps along `interval`, however far when it is not
    /// `blind`, and not on its outline.
    fn sweeps_over(
        &self,
        profile: ExactBRepProfileId,
        interval: ExactBRepLinearInterval,
        blind: bool,
        point: [f64; 3],
        tolerance_mm: f64,
    ) -> bool {
        self.profile(profile).is_some_and(|profile| {
            let [origin, x_axis, y_axis, _] = profile.frame().to_vectors();
            let relative = sub(point, origin);
            let local = [dot(relative, x_axis), dot(relative, y_axis)];
            let along = dot(relative, interval.direction());
            planar_geometry_contains(&profile.geometry, local)
                && planar_geometry_distance(&profile.geometry, local)
                    .is_some_and(|distance| distance > tolerance_mm)
                && (!blind || (interval.start_mm()..=interval.end_mm()).contains(&along))
        })
    }

    /// Whether `point` is in the extruded body `at`, or in one made of such.
    fn encloses(&self, at: ExactBRepNodeId, point: [f64; 3], tolerance_mm: f64) -> bool {
        let Some(node) = self.nodes.get(at.index()) else {
            return false;
        };
        match &node.operation {
            ExactBRepOperation::Extrude {
                profile, interval, ..
            } => self.sweeps_over(*profile, *interval, true, point, tolerance_mm),
            ExactBRepOperation::Boolean {
                operation,
                target,
                tool,
                ..
            } => {
                let [target, tool] =
                    [target, tool].map(|body| self.encloses(*body, point, tolerance_mm));
                match operation {
                    ExactBRepBooleanOperation::Cut => target && !tool,
                    ExactBRepBooleanOperation::Union => target || tool,
                    ExactBRepBooleanOperation::Intersect => target && tool,
                    ExactBRepBooleanOperation::Split => false,
                }
            }
            ExactBRepOperation::RigidTransform {
                target,
                matrix_bits,
            } => placement(matrix_bits)
                .and_then(Transform::inverse)
                .is_some_and(|back| {
                    self.encloses(*target, back.transform_point(point), tolerance_mm)
                }),
            _ => false,
        }
    }

    /// Whether the face lies on a side or an end of the extruded body `at`, or of one it is made
    /// of. Of a `hollow` body only the space it took away is left.
    fn is_on_sweep(&self, at: ExactBRepNodeId, hollow: bool, sought: &Sought<'_>) -> bool {
        let Some(node) = self.nodes.get(at.index()) else {
            return false;
        };
        match &node.operation {
            ExactBRepOperation::Extrude {
                profile, interval, ..
            } => self.swept(*profile, *interval, true, hollow, sought),
            ExactBRepOperation::ProfileCut {
                target,
                profile,
                depth_bits,
                interval,
                ..
            } => {
                self.swept(*profile, *interval, depth_bits.is_some(), !hollow, sought)
                    || self.is_on_sweep(*target, hollow, sought)
            }
            ExactBRepOperation::Boolean {
                operation,
                target,
                tool,
                ..
            } => {
                let is_cut = matches!(operation, ExactBRepBooleanOperation::Cut);
                self.is_on_sweep(*target, hollow, sought)
                    || self.is_on_sweep(*tool, hollow != is_cut, sought)
            }
            ExactBRepOperation::RigidTransform {
                target,
                matrix_bits,
            } => placement(matrix_bits)
                .and_then(|placed| sought.face.placed_back(placed))
                .is_some_and(|face| {
                    let sought = Sought {
                        face: &face,
                        ..*sought
                    };
                    self.is_on_sweep(*target, hollow, &sought)
                }),
            _ => false,
        }
    }

    /// Whether the face lies on the surface `profile` leaves when it is turned about `axis`, not on
    /// an end of less than a whole turn.
    fn turned(
        &self,
        profile: ExactBRepProfileId,
        [start, end]: [[f64; 2]; 2],
        sought: &Sought<'_>,
    ) -> bool {
        let Some(profile) = self.profile(profile) else {
            return false;
        };
        let [dx, dy] = [end[0] - start[0], end[1] - start[1]];
        let length = dx.hypot(dy);
        let along = [dx / length, dy / length];
        let [origin, x_axis, y_axis, normal] = profile.frame().to_vectors();
        (sought.face.corners.iter()).all(|corner| {
            let relative = sub(*corner, origin);
            let [x, y] = [
                dot(relative, x_axis) - start[0],
                dot(relative, y_axis) - start[1],
            ];
            let height = x * along[0] + y * along[1];
            let radius = (x * along[1] - y * along[0]).hypot(dot(relative, normal));
            // The outline lies on one side of the axis.
            [radius, -radius].into_iter().any(|radius| {
                let turned_back = [
                    start[0] + height * along[0] + radius * along[1],
                    start[1] + height * along[1] - radius * along[0],
                ];
                planar_geometry_distance(&profile.geometry, turned_back)
                    .is_some_and(|distance| distance <= sought.tolerance_mm)
            })
        })
    }

    fn profile(&self, id: ExactBRepProfileId) -> Option<&ExactBRepProfile> {
        self.profiles.iter().find(|profile| profile.id == id)
    }

    /// Whether the face lies on the wall `profile` sweeps along `interval` or, when it is
    /// `blind`, on an end of it, and looks into the outline when it is `hollow` or out of it when
    /// not. A Push/Pull lengthens or shortens the wall, moves the end, and moves a flat wall aside,
    /// which can leave a step at each end of it.
    fn swept(
        &self,
        profile: ExactBRepProfileId,
        interval: ExactBRepLinearInterval,
        blind: bool,
        hollow: bool,
        sought: &Sought<'_>,
    ) -> bool {
        let Some(profile) = self.profile(profile) else {
            return false;
        };
        let Sought {
            face,
            moved,
            aside,
            tolerance_mm,
        } = *sought;
        let places = moved.of_face(aside);
        let reach = moved.furthest() + tolerance_mm;
        let [origin, x_axis, y_axis, _] = profile.frame().to_vectors();
        let place = |point: [f64; 3]| {
            let relative = sub(point, origin);
            let local = [dot(relative, x_axis), dot(relative, y_axis)];
            (local, dot(relative, interval.direction()))
        };
        let (start, end) = (interval.start_mm(), interval.end_mm());
        let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
        let (mut on_outline, mut inside) = (true, true);
        let sides = FlatSide::all_of(&profile.geometry, hollow, tolerance_mm);
        let mut points = Vec::with_capacity(face.corners.len());
        for corner in &face.corners {
            let (local, along) = place(*corner);
            (low, high) = (low.min(along), high.max(along));
            let near = planar_geometry_distance(&profile.geometry, local)
                .is_some_and(|distance| distance <= tolerance_mm);
            on_outline &= near;
            // The walls around an end can have been moved though the end was not.
            inside &= near
                || planar_geometry_contains(&profile.geometry, local)
                || (sides.iter()).any(|side| side.may_hold(local, &moved.0, reach, tolerance_mm));
            points.push(local);
        }
        let Some(first) = points.first() else {
            return false;
        };
        let (outside, outside_along) = place(face.outside);
        let mut carrying = (sides.iter())
            .filter(|side| side.may_carry(&points, places, reach, tolerance_mm))
            .peekable();
        let on_wall = if carrying.peek().is_some() {
            carrying.any(|side| side.place(outside)[0] > side.place(*first)[0])
        } else {
            on_outline
                || (sides.iter()).any(|side| {
                    side.may_leave(&points, outside, &sides, places, reach, tolerance_mm)
                })
        };
        let is_level = high - low <= tolerance_mm;
        let level = low;
        if let Some(clicked) = face.clicked {
            let (_, along) = place(clicked);
            (low, high) = (along, along);
        }
        // Beyond the cut the side of the body itself can go on in the plane of a flat wall.
        let meets = matches!(profile.geometry, ExactBRepPlanarGeometry::Circle { .. })
            || (low < end - tolerance_mm && high > start + tolerance_mm);
        let within = !blind || (meets && low >= start - reach && high <= end + reach);
        let at_an_end = blind
            && is_level
            && [(start, hollow), (end, !hollow)]
                .into_iter()
                .any(|(at, forward)| {
                    let looks = if forward { 1.0 } else { -1.0 };
                    (outside_along - level) * looks > 0.0
                        && is_one_of(places, (level - at) * looks, tolerance_mm)
                });
        (within && on_wall && !is_level) || (at_an_end && inside)
    }
}
