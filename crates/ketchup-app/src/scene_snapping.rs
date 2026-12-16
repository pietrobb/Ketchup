use super::*;
use ketchup_model::tolerance::{
    ACCUMULATED_ROUNDING, APPROXIMATION, DEFAULT_LINEAR_TOLERANCE_MM, ROUNDING,
};

#[derive(Default)]
pub(super) struct SceneSnapGeometry {
    points: Vec<(SelectionId, SnapKind, Vec3)>,
    edges: Vec<(SelectionId, Vec<Vec3>)>,
    circles: Vec<(SelectionId, Vec3, Vec3, Vec3, f64)>,
    /// Spatial group trees of `points`, of runs of `edges` segments and of
    /// `circles`. A group whose box projects away from the pointer is skipped
    /// with everything under it: on a 19-part import testing every point and
    /// segment took ~120 ms per hover frame.
    point_groups: Vec<SnapGroup>,
    edge_groups: Vec<SnapGroup>,
    circle_groups: Vec<SnapGroup>,
}

/// A scene with at least this many exact triangles builds its snap geometry
/// on another thread: on a 19-part, 655k-triangle import the build took
/// ~0.7 s, and the first hover frame waited for it.
pub(super) const BACKGROUND_SNAP_TRIANGLES: usize = 20_000;

/// The snap geometry of one interaction cache. A small scene builds it on
/// first use; a large one starts building it on another thread as soon as
/// the cache is rebuilt and offers hovers no snaps until it is ready; a
/// click waits for it. Dropping the slot stops a build still running.
#[derive(Default)]
pub(super) struct SnapGeometrySlot {
    ready: std::cell::OnceCell<SceneSnapGeometry>,
    building: RefCell<Option<Receiver<SceneSnapGeometry>>>,
    alive: Arc<()>,
    /// Lets a held build deliver.
    #[cfg(test)]
    gate: RefCell<Option<mpsc::Sender<()>>>,
}

impl SnapGeometrySlot {
    pub(super) fn new(
        snapshot: &Snapshot,
        results: &ExactResultRegistry,
        background_triangles: usize,
    ) -> Self {
        let slot = Self::default();
        let triangles: usize = results
            .render_values(snapshot)
            .map(|package| package.triangles().len())
            .sum::<usize>()
            + visible_mesh_triangles(snapshot);
        if triangles >= background_triangles {
            let (sender, receiver) = mpsc::channel();
            let alive = Arc::downgrade(&slot.alive);
            let (snapshot, results) = (snapshot.clone(), results.clone());
            std::thread::spawn(move || {
                let geometry =
                    build_scene_snap_geometry(&snapshot, &results, &|| alive.strong_count() > 0);
                // The slot may have been dropped and want nothing.
                crate::delivery::Deliver::deliver(&sender, geometry);
            });
            *slot.building.borrow_mut() = Some(receiver);
        }
        slot
    }

    /// The geometry, built now by `build` unless a background build was
    /// started; `None` while that build is still running.
    fn get(&self, build: impl FnOnce() -> SceneSnapGeometry) -> Option<&SceneSnapGeometry> {
        if let Some(geometry) = self.ready.get() {
            return Some(geometry);
        }
        let received = self.building.borrow().as_ref().map(Receiver::try_recv);
        match received {
            Some(Err(TryRecvError::Empty)) => None,
            Some(Ok(geometry)) => {
                self.building.borrow_mut().take();
                Some(self.ready.get_or_init(|| geometry))
            }
            None | Some(Err(TryRecvError::Disconnected)) => {
                self.building.borrow_mut().take();
                Some(self.ready.get_or_init(build))
            }
        }
    }

    /// A background build that delivers only once `wait_for_build` asks, so
    /// a test sees it still running however small its scene.
    #[cfg(test)]
    pub(super) fn held(snapshot: &Snapshot, results: &ExactResultRegistry) -> Self {
        let slot = Self::default();
        let (sender, receiver) = mpsc::channel();
        let (open, gate) = mpsc::channel::<()>();
        let (snapshot, results) = (snapshot.clone(), results.clone());
        std::thread::spawn(move || {
            let geometry = build_scene_snap_geometry(&snapshot, &results, &|| true);
            // Without a signal the slot was dropped and wants nothing.
            if gate.recv().is_ok() {
                crate::delivery::Deliver::deliver(&sender, geometry);
            }
        });
        *slot.building.borrow_mut() = Some(receiver);
        *slot.gate.borrow_mut() = Some(open);
        slot
    }

    #[cfg(test)]
    pub(super) fn is_building(&self) -> bool {
        self.building.borrow().is_some()
    }

    /// Waits for a background build still running to finish and keeps what
    /// it built; returns at once when there is none.
    pub(super) fn wait_for_build(&self) {
        #[cfg(test)]
        if let Some(gate) = self.gate.borrow_mut().take() {
            crate::delivery::Deliver::deliver(&gate, ());
        }
        let receiver = self.building.borrow_mut().take();
        if let Some(Ok(geometry)) = receiver.map(|receiver| receiver.recv()) {
            self.ready.get_or_init(|| geometry);
        }
    }
}

/// Up to this many points or segment runs share one bounding box.
pub(super) const SNAP_GROUP_SIZE: usize = 16;
/// Segments per edge run, so a long polyline lands in several groups.
const SNAP_RUN_SEGMENTS: usize = 4;

/// A world box around `items`: point indices, `(edge, first point, end
/// point)` runs whose consecutive points form the segments, or circle
/// indices. A group that was split holds no items but its two `halves`.
struct SnapGroup {
    corners: [Vec3; 8],
    items: Vec<[usize; 3]>,
    halves: Option<[usize; 2]>,
}

/// Splits `items` (box min, box max, payload) at the median of the box centres
/// along the widest axis until each part holds at most `size` items. The
/// first group pushed is the root.
fn snap_groups(items: &mut [(Vec3, Vec3, [usize; 3])], size: usize, groups: &mut Vec<SnapGroup>) {
    let Some(&(first_min, first_max, _)) = items.first() else {
        return;
    };
    let (min, max) = items.iter().fold((first_min, first_max), |(lo, hi), item| {
        (
            Vec3::new(lo.x.min(item.0.x), lo.y.min(item.0.y), lo.z.min(item.0.z)),
            Vec3::new(hi.x.max(item.1.x), hi.y.max(item.1.y), hi.z.max(item.1.z)),
        )
    });
    let group = groups.len();
    groups.push(SnapGroup {
        corners: [0, 1, 2, 3, 4, 5, 6, 7].map(|i| {
            Vec3::new(
                if i & 1 == 0 { min.x } else { max.x },
                if i & 2 == 0 { min.y } else { max.y },
                if i & 4 == 0 { min.z } else { max.z },
            )
        }),
        items: Vec::new(),
        halves: None,
    });
    if items.len() <= size {
        groups[group].items = items.iter().map(|item| item.2).collect();
        return;
    }
    let extent = max - min;
    let axis = |p: Vec3| {
        if extent.x >= extent.y && extent.x >= extent.z {
            p.x
        } else if extent.y >= extent.z {
            p.y
        } else {
            p.z
        }
    };
    let middle = items.len() / 2;
    items.select_nth_unstable_by(middle, |a, b| axis(a.0 + a.1).total_cmp(&axis(b.0 + b.1)));
    let (low, high) = items.split_at_mut(middle);
    let low_group = groups.len();
    snap_groups(low, size, groups);
    let high_group = groups.len();
    snap_groups(high, size, groups);
    groups[group].halves = Some([low_group, high_group]);
}

/// Members of the groups whose box may project within `reach_px` of
/// `pointer`; a box reaching behind the eye is always kept. A half's box lies
/// inside its parent's, so so does its projection: a parent projecting away
/// from the pointer rules out its whole subtree.
fn members_near(
    app: &KetchupApp,
    groups: &[SnapGroup],
    pointer: Pos2,
    rect: Rect,
    reach_px: f32,
) -> Vec<[usize; 3]> {
    // The camera is set up once for the walk, not once per projected corner.
    let projector = app.screen_projector(rect);
    let mut members = Vec::new();
    let mut pending = if groups.is_empty() {
        Vec::new()
    } else {
        vec![0]
    };
    while let Some(group) = pending.pop() {
        let group = &groups[group];
        if projector
            .hull_bounds(&group.corners)
            .is_some_and(|bounds| !bounds.expand(reach_px).contains(pointer))
        {
            continue;
        }
        match group.halves {
            Some(halves) => pending.extend(halves),
            None => members.extend_from_slice(&group.items),
        }
    }
    members
}

/// A snap the pointer is near enough to take.
struct SnapCandidate {
    /// The snap hover holds already, which keeps it from farther away.
    locked: bool,
    /// From the pointer, in pixels.
    distance: f32,
    snap: SnapResult,
    /// Its place in a full scan (points, edge segments, circles, underlay,
    /// tangents): it breaks exact ties the same way however the spatial
    /// groups are visited.
    order: [usize; 3],
    /// For an underlay snap, which of the asked tolerances it was searched for.
    underlay: Option<usize>,
}

/// Corners of the square in the circle's plane that the circle lies inside.
fn circle_square(center: Vec3, x: Vec3, y: Vec3, radius: f64) -> [Vec3; 4] {
    [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)]
        .map(|(s, t)| center + x * (radius * s) + y * (radius * t))
}

fn point_box(points: &[Vec3]) -> (Vec3, Vec3) {
    points
        .iter()
        .skip(1)
        .fold((points[0], points[0]), |(lo, hi), p| {
            (
                Vec3::new(lo.x.min(p.x), lo.y.min(p.y), lo.z.min(p.z)),
                Vec3::new(hi.x.max(p.x), hi.y.max(p.y), hi.z.max(p.z)),
            )
        })
}

fn boundary_paths(
    edges: &[[u32; 2]],
    positions: &[[f64; 3]],
    split_corners: bool,
) -> Vec<Vec<u32>> {
    let mut neighbors = BTreeMap::<u32, Vec<u32>>::new();
    let mut unused = BTreeSet::new();
    for &[a, b] in edges {
        neighbors.entry(a).or_default().push(b);
        neighbors.entry(b).or_default().push(a);
        unused.insert([a.min(b), a.max(b)]);
    }
    let corner = |v: u32| {
        let n = &neighbors[&v];
        if n.len() != 2 {
            return true;
        }
        if !split_corners {
            return false;
        }
        let p = positions[v as usize];
        let a = positions[n[0] as usize];
        let b = positions[n[1] as usize];
        let a = Vec3::new(a[0] - p[0], a[1] - p[1], a[2] - p[2]);
        let b = Vec3::new(b[0] - p[0], b[1] - p[1], b[2] - p[2]);
        dot(a, b) > -0.95 * a.length() * b.length()
    };
    let mut starts: Vec<_> = neighbors.keys().copied().filter(|v| corner(*v)).collect();
    starts.extend(neighbors.keys().copied());
    let mut paths = Vec::new();
    for start in starts {
        for &next in &neighbors[&start] {
            if !unused.remove(&[start.min(next), start.max(next)]) {
                continue;
            }
            let mut path = vec![start, next];
            let mut previous = start;
            let mut current = next;
            while current != start && !corner(current) {
                let Some(&next) = neighbors[&current].iter().find(|n| **n != previous) else {
                    break;
                };
                if !unused.remove(&[current.min(next), current.max(next)]) {
                    break;
                }
                path.push(next);
                previous = current;
                current = next;
            }
            paths.push(path);
        }
    }
    paths
}

impl SceneSnapGeometry {
    fn index(&mut self, group_size: usize) {
        self.point_groups.clear();
        self.edge_groups.clear();
        self.circle_groups.clear();
        let mut points: Vec<_> = self
            .points
            .iter()
            .enumerate()
            .map(|(index, (_, _, p))| (*p, *p, [index, 0, 0]))
            .collect();
        snap_groups(&mut points, group_size, &mut self.point_groups);
        let mut runs = Vec::new();
        for (edge, (_, points)) in self.edges.iter().enumerate() {
            let mut start = 0;
            while start + 1 < points.len() {
                let end = (start + SNAP_RUN_SEGMENTS + 1).min(points.len());
                let (min, max) = point_box(&points[start..end]);
                runs.push((min, max, [edge, start, end]));
                start = end - 1;
            }
        }
        snap_groups(&mut runs, group_size, &mut self.edge_groups);
        let mut circles: Vec<_> = self
            .circles
            .iter()
            .enumerate()
            .map(|(index, (_, center, x, y, radius))| {
                let (min, max) = point_box(&circle_square(*center, *x, *y, *radius));
                (min, max, [index, 0, 0])
            })
            .collect();
        snap_groups(&mut circles, group_size, &mut self.circle_groups);
    }

    fn edge(&mut self, reference: &SelectionId, points: Vec<Vec3>, endpoints: bool) {
        let (first, last) = match points.as_slice() {
            [first, .., last] => (*first, *last),
            _ => return,
        };
        let mut reference = reference.clone();
        if let ElementId::Snap { index, .. } = &mut reference.element {
            *index = self.edges.len() as u32 * 4;
        }
        if endpoints {
            self.points
                .push((reference.clone(), SnapKind::Endpoint, first));
            let mut end = reference.clone();
            if let ElementId::Snap { index, .. } = &mut end.element {
                *index += 1;
            }
            self.points.push((end, SnapKind::Endpoint, last));
        }
        let length: f64 = points.windows(2).map(|s| s[0].distance(s[1])).sum();
        let mut remaining = length * 0.5;
        for segment in points.windows(2).filter(|_| endpoints) {
            let length = segment[0].distance(segment[1]);
            if remaining <= length && length > ROUNDING {
                let mut midpoint = reference.clone();
                if let ElementId::Snap { index, .. } = &mut midpoint.element {
                    *index += 2;
                }
                self.points.push((
                    midpoint,
                    SnapKind::Midpoint,
                    segment[0] + (segment[1] - segment[0]) * (remaining / length),
                ));
                break;
            }
            remaining -= length;
        }
        if let ElementId::Snap { index, .. } = &mut reference.element {
            *index += 3;
        }
        self.edges.push((reference, points));
    }

    fn surface(
        &mut self,
        reference: &SelectionId,
        transform: Transform,
        positions: &[[f64; 3]],
        triangles: &[[u32; 3]],
        groups: &[Option<u32>],
        evidence: &[ketchup_model::exact_product::ExactBRepGraphEdgeEvidence],
    ) {
        let positions_f32: Vec<_> = positions.iter().map(|p| p.map(|v| v as f32)).collect();
        let mut boundaries = BTreeMap::<Option<u32>, Vec<[u32; 2]>>::new();
        // Candidate evidence per face: a drilled solid has thousands of mesh
        // edges and hundreds of B-rep edges, so testing every pair took ~0.1 s.
        let evidence_faces: Vec<BTreeSet<u32>> = evidence
            .iter()
            .map(|e| e.adjacent_face_ordinals.iter().copied().collect())
            .collect();
        let mut evidence_by_face = BTreeMap::<u32, Vec<usize>>::new();
        for (index, faces) in evidence_faces.iter().enumerate() {
            for face in faces {
                evidence_by_face.entry(*face).or_default().push(index);
            }
        }
        for (edge, uses) in renderer::feature_edge_triangles(&positions_f32, triangles, groups) {
            let faces: BTreeSet<_> = uses.iter().filter_map(|i| groups[*i as usize]).collect();
            let candidates = faces
                .first()
                .and_then(|face| evidence_by_face.get(face))
                .map_or(&[][..], Vec::as_slice);
            let mut matches = candidates.iter().filter_map(|index| {
                let e = &evidence[*index];
                (faces.is_subset(&evidence_faces[*index])
                    && edge.iter().all(|i| {
                        (0..3).all(|axis| {
                            positions[*i as usize][axis] >= e.bounds_mm[0][axis] - APPROXIMATION
                                && positions[*i as usize][axis]
                                    <= e.bounds_mm[1][axis] + APPROXIMATION
                        })
                    }))
                .then_some(e.edge_ordinal)
            });
            let ordinal = matches.next().filter(|_| matches.next().is_none());
            boundaries.entry(ordinal).or_default().push(edge);
        }
        for (ordinal, edges) in boundaries {
            if ordinal.is_some_and(|ordinal| {
                evidence.iter().any(|e| {
                    e.edge_ordinal == ordinal
                        && e.closed
                        && e.circle_radius_mm.is_some()
                        && e.axis_origin_mm.is_some()
                        && e.unit_axis_direction.is_some()
                })
            }) {
                continue;
            }
            for path in boundary_paths(&edges, positions, ordinal.is_none()) {
                let closed = path.first() == path.last();
                let mut edge_ref = reference.clone();
                if let (Some(ordinal), ElementId::Snap { feature_id, .. }) =
                    (ordinal, &reference.element)
                {
                    edge_ref.element = ElementId::TopologicalEdge {
                        feature_id: *feature_id,
                        ordinal,
                    };
                }
                let points: Vec<_> = path
                    .iter()
                    .map(|i| {
                        let p = positions[*i as usize];
                        transform_model_point(transform, Vec3::new(p[0], p[1], p[2]))
                    })
                    .collect();
                let linear = points
                    .windows(3)
                    .all(|p| cross(p[1] - p[0], p[2] - p[1]).length() <= ACCUMULATED_ROUNDING);
                self.edge(&edge_ref, points, !closed && linear);
            }
        }
        for e in evidence {
            let (Some(radius), Some(c), Some(n)) =
                (e.circle_radius_mm, e.axis_origin_mm, e.unit_axis_direction)
            else {
                continue;
            };
            let center = Vec3::new(c[0], c[1], c[2]);
            let normal = Vec3::new(n[0], n[1], n[2]);
            let seed = if normal.x.abs() < 0.9 {
                Vec3::new(1.0, 0.0, 0.0)
            } else {
                Vec3::new(0.0, 1.0, 0.0)
            };
            let x = cross(normal, seed);
            let x = x * (1.0 / x.length());
            let y = cross(normal, x);
            let world_center = transform_model_point(transform, center);
            let x = transform_model_point(transform, center + x) - world_center;
            let y = transform_model_point(transform, center + y) - world_center;
            let mut circle_ref = reference.clone();
            if let ElementId::Snap { feature_id, .. } = reference.element {
                circle_ref.element = ElementId::TopologicalEdge {
                    feature_id,
                    ordinal: e.edge_ordinal,
                };
            }
            self.points
                .push((circle_ref.clone(), SnapKind::Center, world_center));
            if e.closed {
                self.circles.push((circle_ref, world_center, x, y, radius));
            }
        }
    }

    fn profile(
        &mut self,
        snapshot: &Snapshot,
        id: FeatureId,
        reference: &SelectionId,
        transform: Transform,
        offset: Vec3,
    ) -> bool {
        let Some(feature) = snapshot.feature(id) else {
            return false;
        };
        let mut frame = WorkplaneFrame {
            origin_mm: [0.0; 3],
            x_axis: [1.0, 0.0, 0.0],
            y_axis: [0.0, 1.0, 0.0],
            normal: [0.0, 0.0, 1.0],
        };
        let segments = match feature.kind() {
            FeatureKind::Profile { segments, .. } => segments.clone(),
            FeatureKind::Sketch(sketch) => {
                let Some(workplane) = snapshot.feature(sketch.workplane) else {
                    return false;
                };
                let FeatureKind::Workplane(workplane) = workplane.kind() else {
                    return false;
                };
                frame = workplane.frame;
                let Ok(solved) = sketch.solve_geometry() else {
                    return false;
                };
                solved
                    .entities
                    .iter()
                    .flat_map(|entity| match entity {
                        SketchEntity::Line {
                            start_mm, end_mm, ..
                        } => vec![ProfileSegment::Line {
                            start_mm: *start_mm,
                            end_mm: *end_mm,
                        }],
                        SketchEntity::Arc {
                            start_mm,
                            end_mm,
                            center_mm,
                            clockwise,
                            ..
                        } => vec![ProfileSegment::CircularArc {
                            start_mm: *start_mm,
                            end_mm: *end_mm,
                            center_mm: *center_mm,
                            clockwise: *clockwise,
                        }],
                        SketchEntity::CubicBezier {
                            start_mm,
                            control_1_mm,
                            control_2_mm,
                            end_mm,
                            ..
                        } => vec![ProfileSegment::CubicBezier {
                            start_mm: *start_mm,
                            control_1_mm: *control_1_mm,
                            control_2_mm: *control_2_mm,
                            end_mm: *end_mm,
                        }],
                        SketchEntity::Circle {
                            center_mm: c,
                            radius_mm: r,
                            ..
                        } => vec![
                            ProfileSegment::CircularArc {
                                start_mm: [c[0] + r, c[1]],
                                end_mm: [c[0] - r, c[1]],
                                center_mm: *c,
                                clockwise: false,
                            },
                            ProfileSegment::CircularArc {
                                start_mm: [c[0] - r, c[1]],
                                end_mm: [c[0] + r, c[1]],
                                center_mm: *c,
                                clockwise: false,
                            },
                        ],
                    })
                    .collect()
            }
            _ => return false,
        };
        let world = |p: [f64; 2]| {
            transform_model_point(
                transform,
                Vec3::new(
                    frame.origin_mm[0] + frame.x_axis[0] * p[0] + frame.y_axis[0] * p[1],
                    frame.origin_mm[1] + frame.x_axis[1] * p[0] + frame.y_axis[1] * p[1],
                    frame.origin_mm[2] + frame.x_axis[2] * p[0] + frame.y_axis[2] * p[1],
                ) + offset,
            )
        };
        let circle = exact_circle_geometry(&segments, true);
        for segment in segments.iter().filter(|_| circle.is_none()) {
            let Some(points) = profile_segment_polyline(segment, PROFILE_CURVE_STEPS) else {
                continue;
            };
            self.edge(
                reference,
                points.into_iter().map(world).collect(),
                circle.is_none(),
            );
        }
        if let Some((center, radius)) = circle {
            let center_world = world(center);
            let x = (world([center[0] + radius, center[1]]) - center_world) * (1.0 / radius);
            let y = (world([center[0], center[1] + radius]) - center_world) * (1.0 / radius);
            let mut center_ref = reference.clone();
            if let ElementId::Snap { index, .. } = &mut center_ref.element {
                *index = 0x8000_0000 + self.circles.len() as u32;
            }
            self.points
                .push((center_ref.clone(), SnapKind::Center, center_world));
            self.circles.push((center_ref, center_world, x, y, radius));
        }
        true
    }
}

/// Triangles of the imported meshes the snap build walks: a 2.6M-triangle
/// STL has no exact package, and its ~1.5 s build ran inside a hover frame.
fn visible_mesh_triangles(snapshot: &Snapshot) -> usize {
    snapshot
        .scene_query()
        .into_iter()
        .filter(|occurrence| occurrence.visible)
        .filter_map(|occurrence| {
            let definition = snapshot.definition(occurrence.definition_id)?;
            let id = definition
                .feature_ids()
                .iter()
                .rev()
                .find(|id| !snapshot.feature_is_suppressed(**id))?;
            match snapshot.feature(*id)?.kind() {
                FeatureKind::MeshBody(mesh) => Some(mesh.triangles.len()),
                _ => None,
            }
        })
        .sum()
}

/// Snap points, edges and circles of every visible occurrence. Stops early,
/// with what it has, once `keep_going` turns false.
fn build_scene_snap_geometry(
    snapshot: &Snapshot,
    results: &ExactResultRegistry,
    keep_going: &dyn Fn() -> bool,
) -> SceneSnapGeometry {
    let mut geometry = SceneSnapGeometry::default();
    // One freshness pass over every package, not one per occurrence.
    let mut packages_by_definition = BTreeMap::<_, Vec<_>>::new();
    for package in results.render_values(snapshot) {
        packages_by_definition
            .entry(package.definition_id())
            .or_default()
            .push(package);
    }
    for occurrence in snapshot.scene_query().into_iter().filter(|o| o.visible) {
        if !keep_going() {
            break;
        }
        let Some(definition) = snapshot.definition(occurrence.definition_id) else {
            continue;
        };
        let Some(&id) = definition
            .feature_ids()
            .iter()
            .rev()
            .find(|id| !snapshot.feature_is_suppressed(**id))
        else {
            continue;
        };
        let reference = SelectionId {
            definition_id: occurrence.definition_id,
            instance_path: occurrence.instance_path.clone(),
            element: ElementId::Snap {
                feature_id: id,
                index: 0,
            },
        };
        let Some(feature) = snapshot.feature(id) else {
            continue;
        };
        let semantic = match feature.kind() {
            FeatureKind::Pad(PadSpec {
                profile: PadProfile::Feature(profile),
                direction,
                extent: FeatureExtent::Blind(height),
                operation: PadOperation::NewBody,
            }) => {
                let first_point = geometry.points.len();
                let bottom = geometry.profile(
                    snapshot,
                    *profile,
                    &reference,
                    occurrence.transform,
                    Vec3::ZERO,
                );
                let normal = match snapshot.feature(*profile).map(|f| f.kind()) {
                    Some(FeatureKind::Sketch(sketch)) => {
                        match snapshot.feature(sketch.workplane).map(|f| f.kind()) {
                            Some(FeatureKind::Workplane(w)) => w.frame.normal,
                            _ => continue,
                        }
                    }
                    _ => [0.0, 0.0, 1.0],
                };
                let Some([x, y, z]) = direction.vector(normal) else {
                    continue;
                };
                let offset = Vec3::new(x, y, z) * height.millimetres();
                let corners: Vec<_> = geometry.points[first_point..]
                    .iter()
                    .filter(|(_, kind, _)| *kind == SnapKind::Endpoint)
                    .map(|(_, _, p)| *p)
                    .collect();
                geometry.profile(snapshot, *profile, &reference, occurrence.transform, offset);
                let world_offset = transform_model_point(occurrence.transform, offset)
                    - transform_model_point(occurrence.transform, Vec3::ZERO);
                for corner in corners {
                    geometry.edge(&reference, vec![corner, corner + world_offset], true);
                }
                bottom
            }
            _ => geometry.profile(snapshot, id, &reference, occurrence.transform, Vec3::ZERO),
        };
        if let Some(packages) = packages_by_definition.get(&occurrence.definition_id) {
            for package in packages {
                let positions: Vec<_> = package.vertices().iter().map(|v| v.position_mm).collect();
                let triangles: Vec<_> = package
                    .triangles()
                    .iter()
                    .map(|t| t.vertex_indices)
                    .collect();
                let groups: Vec<_> = (0..triangles.len())
                    .map(|i| match package.as_ref() {
                        ExactBodyPackage::Graph(p) => p.triangle_face_ordinals.get(i).copied(),
                        ExactBodyPackage::Imported(p) => p.triangle_face_ordinals.get(i).copied(),
                    })
                    .collect();
                let mut reference = reference.clone();
                reference.element = ElementId::Snap {
                    feature_id: package.producer_feature_id(),
                    index: 0,
                };
                geometry.surface(
                    &reference,
                    occurrence.transform,
                    &positions,
                    &triangles,
                    &groups,
                    package.edge_evidence(),
                );
            }
            continue;
        }
        if !semantic && let FeatureKind::MeshBody(mesh) = feature.kind() {
            geometry.surface(
                &reference,
                occurrence.transform,
                &mesh.vertices_mm,
                &mesh.triangles,
                &vec![None; mesh.triangles.len()],
                &[],
            );
        }
    }
    geometry.index(SNAP_GROUP_SIZE);
    geometry
}

fn tangent_points(anchor: Vec3, center: Vec3, radius: f64) -> Vec<Vec3> {
    let delta = anchor - center;
    let distance_squared = delta.x * delta.x + delta.y * delta.y;
    if !radius.is_finite() || radius <= 0.0 || distance_squared <= radius * radius + ROUNDING {
        return Vec::new();
    }
    let base_scale = radius * radius / distance_squared;
    let perpendicular_scale =
        radius * (distance_squared - radius * radius).sqrt() / distance_squared;
    let base = Vec3::new(
        center.x + delta.x * base_scale,
        center.y + delta.y * base_scale,
        center.z,
    );
    let offset = Vec3::new(
        -delta.y * perpendicular_scale,
        delta.x * perpendicular_scale,
        0.0,
    );
    vec![base + offset, base - offset]
}

#[cfg(test)]
thread_local! {
    static SCENE_SNAP_WAITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl KetchupApp {
    /// The cached scene snap geometry; `None` while a background build runs.
    fn scene_snap_geometry<'a>(
        &self,
        cache: &'a InteractionProjectionCache,
        snapshot: &Snapshot,
    ) -> Option<&'a SceneSnapGeometry> {
        cache.snap_geometry.get(|| {
            build_scene_snap_geometry(
                snapshot,
                &self.interaction_exact_registry(snapshot),
                &|| true,
            )
        })
    }

    /// Waits for the current scene's snaps if they are still being built on
    /// another thread: a click snaps to what the hovers after the build
    /// would, and only a click within the build's ~0.7 s waits. So does it
    /// for the triangle indices of the meshes it may pick. A camera
    /// tool's press snaps nothing and moves the camera at once.
    pub(super) fn wait_for_scene_snaps(&self) {
        if matches!(
            self.active_tool,
            ActiveTool::Orbit | ActiveTool::Pan | ActiveTool::ZoomWindow
        ) {
            return;
        }
        #[cfg(test)]
        SCENE_SNAP_WAITS.with(|waits| waits.set(waits.get() + 1));
        self.refresh_interaction_projection_cache(&self.document.current());
        if let Some(cache) = self.hover.projection_cache.borrow().as_ref() {
            cache.snap_geometry.wait_for_build();
            // A hover skips a mesh whose index is still being built; a click
            // picks it (R1202ac-MESH-1300).
            cache.mesh.finish_indexing();
        }
        if let Some(mesh) = self.hover.mesh_projection_cache.borrow().as_ref() {
            mesh.finish_indexing();
        }
    }

    /// How many presses and releases on this thread took the path that waits
    /// for the scene's snaps, whether or not a build was still running.
    #[cfg(test)]
    pub(super) fn scene_snap_waits() -> usize {
        SCENE_SNAP_WAITS.with(std::cell::Cell::get)
    }

    /// Makes the current scene's snaps a build that is still running until
    /// something waits for it.
    #[cfg(test)]
    pub(super) fn hold_scene_snap_build(&self) {
        let snapshot = self.document.current();
        self.refresh_interaction_projection_cache(&snapshot);
        let results = self.interaction_exact_registry(&snapshot);
        if let Some(cache) = self.hover.projection_cache.borrow_mut().as_mut() {
            cache.snap_geometry = SnapGeometrySlot::held(&snapshot, &results);
        }
    }

    /// Regroups the cached snap geometry; `usize::MAX` makes one group, so
    /// every point and segment is tested as before the grouping existed.
    #[cfg(test)]
    pub(super) fn regroup_scene_snaps(&self, group_size: usize) {
        let snapshot = self.document.current();
        self.refresh_interaction_projection_cache(&snapshot);
        if let Some(cache) = self.hover.projection_cache.borrow().as_ref() {
            self.scene_snap_geometry(cache, &snapshot)
                .expect("a test scene builds its snaps at once");
        }
        let mut cache = self.hover.projection_cache.borrow_mut();
        cache
            .as_mut()
            .expect("interaction cache was built")
            .snap_geometry
            .ready
            .get_mut()
            .expect("snap geometry was built")
            .index(group_size);
    }

    /// World-space polylines of the selected topological edges. A hole mouth
    /// split into several open arcs is returned whole: every edge sharing the
    /// selected edge's circle centre on the same instance is included.
    pub(super) fn selected_topological_edge_paths(&self) -> Vec<Vec<Vec3>> {
        let selected: Vec<_> = self
            .selection
            .topological
            .iter()
            .map(|(selection, _)| selection)
            .filter(|selection| matches!(selection.element, ElementId::TopologicalEdge { .. }))
            .collect();
        if selected.is_empty() {
            return Vec::new();
        }
        let snapshot = self.document.current();
        self.refresh_interaction_projection_cache(&snapshot);
        let cache = self.hover.projection_cache.borrow();
        let Some(cache) = cache.as_ref() else {
            return Vec::new();
        };
        let Some(geometry) = self.scene_snap_geometry(cache, &snapshot) else {
            return Vec::new();
        };
        let centers: Vec<_> = geometry
            .points
            .iter()
            .filter(|(reference, kind, _)| {
                *kind == SnapKind::Center && selected.contains(&reference)
            })
            .map(|(reference, _, center)| (&reference.instance_path, *center))
            .collect();
        // Collected once: asking the snap points for every edge of a large
        // scene took seconds.
        let concentric: BTreeSet<&SelectionId> = geometry
            .points
            .iter()
            .filter(|(candidate, kind, center)| {
                *kind == SnapKind::Center
                    && centers.iter().any(|(path, selected_center)| {
                        **path == candidate.instance_path
                            && (*center - *selected_center).length() <= APPROXIMATION
                    })
            })
            .map(|(candidate, _, _)| candidate)
            .collect();
        let highlighted = |reference: &SelectionId| {
            selected.contains(&reference) || concentric.contains(reference)
        };
        let mut paths: Vec<Vec<Vec3>> = geometry
            .edges
            .iter()
            .filter(|(reference, _)| highlighted(reference))
            .map(|(_, points)| points.clone())
            .collect();
        for (reference, center, x, y, radius) in &geometry.circles {
            if highlighted(reference) {
                paths.push(
                    (0..=48)
                        .map(|step| {
                            let angle = std::f64::consts::TAU * f64::from(step) / 48.0;
                            *center + (*x * angle.cos() + *y * angle.sin()) * *radius
                        })
                        .collect(),
                );
            }
        }
        paths
    }

    pub(super) fn select_circle_center_at_screen(
        &self,
        pointer: Pos2,
        rect: Rect,
    ) -> Option<SnapResult> {
        let hovered = self.hover.target.as_ref()?;
        let snapshot = self.document.current();
        self.refresh_interaction_projection_cache(&snapshot);
        let cache = self.hover.projection_cache.borrow();
        let geometry = self.scene_snap_geometry(cache.as_ref()?, &snapshot)?;
        // In scan order, so an exact tie picks the same centre as a full scan.
        let mut near = members_near(self, &geometry.point_groups, pointer, rect, 4.0);
        near.sort_unstable();
        near.into_iter()
            .map(|[index, _, _]| &geometry.points[index])
            .filter(|(reference, kind, _)| {
                *kind == SnapKind::Center
                    && matches!(reference.element, ElementId::TopologicalEdge { .. })
                    && reference.instance_path == hovered.instance_path
            })
            .filter_map(|(reference, kind, position_mm)| {
                let distance = self.project(*position_mm, rect).distance(pointer);
                (distance <= 3.0).then(|| {
                    (
                        distance,
                        SnapResult {
                            kind: *kind,
                            reference: reference.clone(),
                            position_mm: *position_mm,
                            distance_mm: distance.into(),
                        },
                    )
                })
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, snap)| snap)
    }

    pub(super) fn scene_snap_at_screen(
        &self,
        pointer: Pos2,
        rect: Rect,
        tolerance_px: f32,
        frame: Option<WorkplaneFrame>,
    ) -> Option<SnapResult> {
        let [snap] = self.scene_snaps_at_screen(pointer, rect, [tolerance_px], frame);
        snap
    }

    /// Every snap of the model within `tolerance_px` of `pointer` with its distance in
    /// pixels, for a tool that chooses among them itself.
    pub(super) fn scene_snaps_near(
        &self,
        pointer: Pos2,
        rect: Rect,
        tolerance_px: f32,
    ) -> Vec<(f32, SnapResult)> {
        self.scene_snap_candidates(pointer, rect, [tolerance_px], None)
            .into_iter()
            .flatten()
            .filter(|candidate| candidate.underlay.is_none() && candidate.distance <= tolerance_px)
            .map(|candidate| (candidate.distance, candidate.snap))
            .collect()
    }

    /// [`Self::scene_snap_at_screen`] for each of `tolerances_px`, from one
    /// search of the snap geometry: hover asks for two every frame.
    pub(super) fn scene_snaps_at_screen<const N: usize>(
        &self,
        pointer: Pos2,
        rect: Rect,
        tolerances_px: [f32; N],
        frame: Option<WorkplaneFrame>,
    ) -> [Option<SnapResult>; N] {
        self.scene_snap_candidates(pointer, rect, tolerances_px, frame)
            .map_or_else(
                || std::array::from_fn(|_| None),
                |candidates| {
                    std::array::from_fn(|index| {
                        let tolerance_px = tolerances_px[index];
                        candidates
                            .iter()
                            .filter(|candidate| {
                                candidate.underlay.is_none_or(|asked| asked == index)
                                    && candidate.distance
                                        <= tolerance_px * if candidate.locked { 1.5 } else { 1.0 }
                            })
                            .min_by(|a, b| {
                                b.locked
                                    .cmp(&a.locked)
                                    .then_with(|| {
                                        a.snap.score().kind_rank.cmp(&b.snap.score().kind_rank)
                                    })
                                    .then_with(|| a.distance.total_cmp(&b.distance))
                                    .then_with(|| a.snap.reference.cmp(&b.snap.reference))
                                    .then_with(|| a.order.cmp(&b.order))
                            })
                            .map(|candidate| candidate.snap.clone())
                    })
                },
            )
    }

    /// Every snap within the widest of `tolerances_px`, half as far again when
    /// locked.
    fn scene_snap_candidates<const N: usize>(
        &self,
        pointer: Pos2,
        rect: Rect,
        tolerances_px: [f32; N],
        frame: Option<WorkplaneFrame>,
    ) -> Option<Vec<SnapCandidate>> {
        if !self.face_workflow.snaps_enabled() {
            return None;
        }
        let tolerance_px = tolerances_px.into_iter().fold(0.0_f32, f32::max);
        let snapshot = self.document.current();
        self.refresh_interaction_projection_cache(&snapshot);
        let cache = self.hover.projection_cache.borrow();
        let geometry = self.scene_snap_geometry(cache.as_ref()?, &snapshot)?;
        let projector = self.screen_projector(rect);
        let retained = self.hover.snap.as_ref().filter(|s| {
            self.active_tool != ActiveTool::Rectangle
                && !matches!(s.kind, SnapKind::Edge | SnapKind::Face)
        });
        let pointer_ray = self.view_ray(pointer, rect)?;
        let frame = frame.or_else(|| {
            self.uses_drawing_plane()
                .then(|| {
                    self.gesture
                        .sketch
                        .start
                        .map(|p| self.drawing_frame(Some(p)))
                })
                .flatten()
        });
        let line_axis = (self.active_tool == ActiveTool::Line)
            .then(|| self.gesture.sketch.start.zip(self.gesture.sketch.axis_lock))
            .flatten();
        let move_drag = self.move_session().map(|(drag, _)| drag);
        if self.active_tool == ActiveTool::Move && move_drag.is_some_and(|d| d.axis.is_some()) {
            return None;
        }
        let mut candidates = Vec::new();
        let mut add = |reference: &SelectionId,
                       kind: SnapKind,
                       point: Vec3,
                       order: [usize; 3],
                       underlay: Option<usize>| {
            if line_axis.is_some_and(|(start, axis)| {
                cross(point - start, axis_direction(axis)).length() > DEFAULT_LINEAR_TOLERANCE_MM
            }) || move_drag
                .is_some_and(|drag| self.move_drag_applies_to_path(drag, &reference.instance_path))
            {
                return;
            }
            if dot(point - pointer_ray.origin, pointer_ray.direction) < 0.0
                || !self.section_keeps(point)
                || frame.is_some_and(|f| !drawing_plane::point_in_frame(point, f))
            {
                return;
            }
            let distance = projector.project(point).distance(pointer);
            let locked = retained.is_some_and(|s| s.reference == *reference && s.kind == kind);
            if distance <= tolerance_px * if locked { 1.5 } else { 1.0 } {
                candidates.push(SnapCandidate {
                    locked,
                    distance,
                    snap: SnapResult {
                        kind,
                        reference: reference.clone(),
                        position_mm: point,
                        distance_mm: cross(point - pointer_ray.origin, pointer_ray.direction)
                            .length(),
                    },
                    order,
                    underlay,
                });
            }
        };
        let reach_px = tolerance_px * 1.5 + 1.0;
        for [index, _, _] in members_near(self, &geometry.point_groups, pointer, rect, reach_px) {
            let (reference, kind, point) = &geometry.points[index];
            add(reference, *kind, *point, [0, index, 0], None);
        }
        for [edge_index, start, end] in
            members_near(self, &geometry.edge_groups, pointer, rect, reach_px)
        {
            let (reference, points) = &geometry.edges[edge_index];
            for (offset, segment) in points[start..end].windows(2).enumerate() {
                let from = projector.project(segment[0]);
                let to = projector.project(segment[1]);
                let direction = to - from;
                if direction.length_sq() <= f32::EPSILON {
                    continue;
                }
                let factor =
                    ((pointer - from).dot(direction) / direction.length_sq()).clamp(0.0, 1.0);
                let screen = from.lerp(to, factor);
                // A screen interpolation is not affine in perspective. Resolve the world point from its ray.
                let Some(ray) = self.view_ray(screen, rect) else {
                    continue;
                };
                let edge = segment[1] - segment[0];
                let w = segment[0] - ray.origin;
                let b = dot(edge, ray.direction);
                let a = dot(edge, edge);
                let denominator = a - b * b;
                if denominator <= ROUNDING {
                    continue;
                }
                let t = if self.camera.projection_mode == ProjectionMode::Perspective {
                    ((b * dot(w, ray.direction) - dot(edge, w)) / denominator).clamp(0.0, 1.0)
                } else {
                    f64::from(factor)
                };
                add(
                    reference,
                    SnapKind::Edge,
                    segment[0] + edge * t,
                    [1, edge_index, start + offset],
                    None,
                );
            }
        }
        for [circle, _, _] in members_near(self, &geometry.circle_groups, pointer, rect, reach_px) {
            let (reference, center, x, y, radius) = &geometry.circles[circle];
            // The circle lies inside its bounding square. A pointer farther
            // than the widest (locked) tolerance from the square's projection
            // cannot snap to it, so skip the ~250 projections of the search.
            let corners = circle_square(*center, *x, *y, *radius);
            if projector
                .hull_bounds(&corners)
                .is_some_and(|bounds| !bounds.expand(tolerance_px * 1.5).contains(pointer))
            {
                continue;
            }
            let at =
                |angle: f64| *center + *x * (*radius * angle.cos()) + *y * (*radius * angle.sin());
            let distance = |angle: f64| projector.project(at(angle)).distance_sq(pointer);
            let step = std::f64::consts::TAU / 128.0;
            let best = (0..128)
                .map(|i| f64::from(i) * step)
                .min_by(|a, b| distance(*a).total_cmp(&distance(*b)))
                .expect("the circle is sampled at 128 angles");
            let (mut low, mut high) = (best - step, best + step);
            for _ in 0..24 {
                let a = low + (high - low) / 3.0;
                let b = high - (high - low) / 3.0;
                if distance(a) < distance(b) {
                    high = b;
                } else {
                    low = a;
                }
            }
            add(
                reference,
                SnapKind::Edge,
                at((low + high) * 0.5),
                [2, circle, 0],
                None,
            );
        }
        // Underlay snaps are searched for each tolerance: what a wider search
        // finds is not always a superset of what a narrower one finds.
        for (asked, tolerance_px) in tolerances_px.into_iter().enumerate() {
            for (index, (reference, kind, point)) in self
                .underlay_snaps_at_screen(pointer, rect, tolerance_px * 1.5)
                .into_iter()
                .enumerate()
            {
                add(&reference, kind, point, [3, index, 0], Some(asked));
            }
        }
        if self.active_tool == ActiveTool::Arc
            && self.gesture.sketch.end.is_none()
            && let Some(anchor) = self.gesture.sketch.start
        {
            for (circle, (reference, center, x, y, radius)) in geometry.circles.iter().enumerate() {
                let xx = dot(*x, *x);
                let yy = dot(*y, *y);
                if (xx - yy).abs() > ACCUMULATED_ROUNDING
                    || dot(*x, *y).abs() > ACCUMULATED_ROUNDING
                    || xx <= ROUNDING
                {
                    continue;
                }
                let delta = anchor - *center;
                if dot(delta, cross(*x, *y)).abs() > DEFAULT_LINEAR_TOLERANCE_MM {
                    continue;
                }
                let local = Vec3::new(dot(delta, *x) / xx, dot(delta, *y) / yy, 0.0);
                for (index, p) in tangent_points(local, Vec3::ZERO, *radius)
                    .into_iter()
                    .enumerate()
                {
                    add(
                        reference,
                        SnapKind::Tangent,
                        *center + *x * p.x + *y * p.y,
                        [4, circle, index],
                        None,
                    );
                }
            }
        }
        Some(candidates)
    }

    /// The whole visible edge nearest the pointer within `tolerance_px`, as a
    /// world polyline, and its length in millimetres. A full circle reports
    /// its exact circumference; other edges the length of their polyline.
    pub(super) fn edge_at_screen(
        &self,
        pointer: Pos2,
        rect: Rect,
        tolerance_px: f32,
    ) -> Option<(Vec<Vec3>, f64)> {
        let snapshot = self.document.current();
        self.refresh_interaction_projection_cache(&snapshot);
        let cache = self.hover.projection_cache.borrow();
        let geometry = self.scene_snap_geometry(cache.as_ref()?, &snapshot)?;
        let ray = self.view_ray(pointer, rect)?;
        let shown = |p: Vec3| dot(p - ray.origin, ray.direction) >= 0.0 && self.section_keeps(p);
        let screen_distance = |points: &[Vec3]| {
            points
                .windows(2)
                .filter(|s| shown(s[0]) && shown(s[1]))
                .filter_map(|s| {
                    let from = self.project(s[0], rect);
                    let to = self.project(s[1], rect);
                    let direction = to - from;
                    let factor = if direction.length_sq() <= f32::EPSILON {
                        0.0
                    } else {
                        ((pointer - from).dot(direction) / direction.length_sq()).clamp(0.0, 1.0)
                    };
                    let distance = from.lerp(to, factor).distance(pointer);
                    distance.is_finite().then_some(distance)
                })
                .min_by(f32::total_cmp)
        };
        let nearest_edge = geometry
            .edges
            .iter()
            .filter_map(|(_, points)| Some((screen_distance(points)?, points)))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(distance, points)| {
                let length = points.windows(2).map(|s| s[0].distance(s[1])).sum();
                (distance, points.clone(), length)
            });
        let nearest_circle = geometry
            .circles
            .iter()
            .filter_map(|(_, center, x, y, radius)| {
                let points: Vec<_> = (0..=96)
                    .map(|step| {
                        let angle = std::f64::consts::TAU * f64::from(step) / 96.0;
                        *center + (*x * angle.cos() + *y * angle.sin()) * *radius
                    })
                    .collect();
                let distance = screen_distance(&points)?;
                // The circle's axes carry the occurrence scale.
                let length = std::f64::consts::TAU * *radius * x.length();
                Some((distance, points, length))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let nearest_underlay = self
            .underlay_pieces_at_screen(pointer, rect, tolerance_px)
            .into_iter()
            .filter_map(|(points, length)| Some((screen_distance(&points)?, points, length)));
        nearest_edge
            .into_iter()
            .chain(nearest_circle)
            .chain(nearest_underlay)
            .filter(|(distance, _, _)| *distance <= tolerance_px)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, points, length)| (points, length))
    }

    pub(super) fn datum_snap_at_screen(
        &self,
        pointer: Pos2,
        rect: Rect,
        frame: Option<WorkplaneFrame>,
    ) -> Option<(Vec3, Option<Axis>)> {
        self.datum_snap_with_position(pointer, rect, frame, None)
    }

    pub(super) fn datum_snap_with_position(
        &self,
        pointer: Pos2,
        rect: Rect,
        frame: Option<WorkplaneFrame>,
        position: Option<Vec3>,
    ) -> Option<(Vec3, Option<Axis>)> {
        if !self.face_workflow.snaps_enabled() {
            return None;
        }
        let in_plane = |p| frame.is_none_or(|f| drawing_plane::point_in_frame(p, f));
        if in_plane(Vec3::ZERO) && self.project(Vec3::ZERO, rect).distance(pointer) <= 8.0 {
            return Some((Vec3::ZERO, None));
        }
        let ray = self.view_ray(pointer, rect)?;
        [
            (Axis::X, Vec3::new(1.0, 0.0, 0.0)),
            (Axis::Y, Vec3::new(0.0, 1.0, 0.0)),
            (Axis::Z, Vec3::new(0.0, 0.0, 1.0)),
        ]
        .into_iter()
        .filter_map(|(axis, d)| {
            let b = dot(d, ray.direction);
            let denominator = 1.0 - b * b;
            if denominator <= ACCUMULATED_ROUNDING {
                return None;
            }
            let t = (dot(d, ray.origin) - b * dot(ray.direction, ray.origin)) / denominator;
            let point = d * position.map_or(t, |p| dot(p, d));
            let distance = self.project(point, rect).distance(pointer);
            (in_plane(point) && dot(point - ray.origin, ray.direction) >= 0.0 && distance <= 8.0)
                .then_some((distance, point, axis))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, p, a)| (p, Some(a)))
    }
}
