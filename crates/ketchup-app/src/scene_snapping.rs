use super::app::directions::is_on_edge;
use super::app::guides_view::{guide_of, names_no_part};
use super::*;
use ketchup_model::tolerance::{
    ACCUMULATED_ROUNDING, APPROXIMATION, DEFAULT_LINEAR_TOLERANCE_MM, ROUNDING,
};
use ketchup_rejection::{Reason, dropped};

#[derive(Default)]
pub(super) struct SceneSnapGeometry {
    points: Vec<(SelectionId, SnapKind, Vec3)>,
    edges: Vec<(SelectionId, Vec<Vec3>)>,
    circles: Vec<(SelectionId, Vec3, Vec3, Vec3, f64)>,
    /// The centres of the `edges` that are arcs, drawn as chords.
    arc_centres: BTreeMap<usize, Vec3>,
    /// Spatial group trees of `points`, of runs of `edges` segments and of
    /// `circles`. A group whose box projects away from the pointer is skipped
    /// with everything under it: on a 19-part import testing every point and
    /// segment took ~120 ms per hover frame.
    point_groups: Vec<SnapGroup>,
    edge_groups: Vec<SnapGroup>,
    circle_groups: Vec<SnapGroup>,
    /// The first number of `ElementId::Snap` edges and how many there are.
    index_base: u32,
    index_limit: u32,
}

mod part_store;
pub(crate) use part_store::SnapPartStore;

/// Exact parts missing from the part store with at least this many
/// triangles together build their snaps on other threads: on a 19-part,
/// 655k-triangle import the build took ~0.7 s, and the first hover frame
/// waited for it. Mid-size parts go too: turning three parts of 10-19k
/// triangles together built them on the hover frame, which took about
/// three times as long as without the part store. A build below this
/// takes a few milliseconds.
pub(super) const BACKGROUND_SNAP_TRIANGLES: usize = 2_000;

/// The snap geometry of one interaction cache: the scene's profiles and
/// mesh bodies and each exact part's, both from the part store's thread.
/// A part the store builds on another thread offers hovers no snaps
/// until it is ready; a click waits for it, and builds it when that build
/// stalls. A hover frame takes no snaps until the store's thread answers
/// them, and they are kept here for every later hover and click.
#[derive(Default)]
pub(super) struct SnapGeometrySlot {
    scene: std::cell::OnceCell<SceneSnapGeometry>,
    parts: std::cell::OnceCell<Vec<part_store::PlacedPart>>,
    /// The parts, from the store's thread, until first used.
    asked: Option<AskedParts>,
    /// A hover frame went without the parts since `parts_to_show` last
    /// said whether a frame must follow.
    missed: std::cell::Cell<bool>,
    /// Offers no snaps until something waits for them.
    #[cfg(test)]
    held: std::cell::Cell<bool>,
}

/// The parts a slot asked the store's thread for, and how to place them
/// on the asking thread instead.
struct AskedParts {
    /// The scene's snaps, built on the store's thread too, and the parts.
    answer: std::sync::mpsc::Receiver<(SceneSnapGeometry, Vec<part_store::PlacedPart>)>,
    /// Set when a click placed the parts itself: an ask not begun by then
    /// walks no scene and places nothing.
    placed_here: std::sync::Arc<std::sync::atomic::AtomicBool>,
    here: Box<dyn Fn() -> Vec<part_store::PlacedPart> + Send>,
}

/// One piece of the scene's snaps and the move that takes it to the world:
/// a part's snaps are built without the move of its placement.
struct SnapLayer<'a> {
    geometry: &'a SceneSnapGeometry,
    offset: Option<Vec3>,
}

impl SnapLayer<'_> {
    fn at(&self, point: Vec3) -> Vec3 {
        moved(point, self.offset)
    }
}

fn moved(point: Vec3, offset: Option<Vec3>) -> Vec3 {
    offset.map_or(point, |offset| point + offset)
}

/// The parts a slot asked for, lost when its ask panicked on the store's
/// thread.
struct PartsLost(std::sync::mpsc::RecvError);

impl std::fmt::Display for PartsLost {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "the part store's ask ended without the parts ({}): this interaction \
             cache offers no part snaps",
            self.0
        )
    }
}

impl SnapGeometrySlot {
    /// Asks the store for the parts on its own thread: the frame that makes
    /// the slot does not walk the scene's parts.
    pub(super) fn new(
        snapshot: &Snapshot,
        results: ExactResultRegistry,
        hover: &crate::app_state::HoverState,
    ) -> Self {
        let scene = Arc::new((snapshot.clone(), results));
        let parts = Arc::clone(&scene);
        Self::asking(
            &hover.snap_parts,
            hover.background_snap_triangles,
            move || build_scene_snap_geometry(&scene.0, &scene.1),
            move || part_sources(&parts.0, &parts.1),
        )
    }

    /// Asks `store` on its thread for the snaps `scene` builds and the
    /// parts of `sources`: the first hover after an edit walks no scene.
    fn asking(
        store: &SnapPartStore,
        background: usize,
        scene: impl FnOnce() -> SceneSnapGeometry + Send + 'static,
        sources: impl Fn() -> Vec<part_store::PartSource> + Clone + Send + 'static,
    ) -> Self {
        let (send, answer) = std::sync::mpsc::channel();
        let placed_here = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let skip = std::sync::Arc::clone(&placed_here);
        let ask = sources.clone();
        store.ask(move |store| {
            if skip.load(std::sync::atomic::Ordering::Acquire) {
                return;
            }
            store.answer(ask(), background, |parts| {
                // Once the parts' builds have started.
                let scene = scene();
                // A slot replaced before its parts came wants them no more.
                dropped(send.send((scene, parts)), Reason::NobodyWaiting);
            });
        });
        let store = store.clone();
        Self {
            asked: Some(AskedParts {
                answer,
                placed_here,
                here: Box::new(move || store.request(sources(), background)),
            }),
            ..Self::default()
        }
    }

    /// The parts, waiting for the store's thread the first time: it answers
    /// within a fraction of a millisecond unless asks queued before it.
    fn parts(&self) -> &[part_store::PlacedPart] {
        self.parts_by(None)
    }

    /// As `parts`, but waiting for the store's thread only until `deadline`:
    /// then they are placed here, from the same scene in the same order,
    /// with the snaps the store has.
    fn parts_by(&self, deadline: Option<std::time::Instant>) -> &[part_store::PlacedPart] {
        self.parts.get_or_init(|| {
            // A slot made without asking has no parts.
            let Some(asked) = &self.asked else {
                return Vec::new();
            };
            let answer = match deadline {
                None => asked.answer.recv().map(|answer| self.took(answer)),
                Some(deadline) => {
                    use std::sync::mpsc::RecvTimeoutError;
                    let left = deadline.saturating_duration_since(std::time::Instant::now());
                    match part_store::waited(deadline, || asked.answer.recv_timeout(left)) {
                        Ok(answer) => Ok(self.took(answer)),
                        // `layers` builds the scene's snaps here then.
                        Err(RecvTimeoutError::Timeout) => {
                            asked
                                .placed_here
                                .store(true, std::sync::atomic::Ordering::Release);
                            Ok((asked.here)())
                        }
                        Err(RecvTimeoutError::Disconnected) => Err(std::sync::mpsc::RecvError),
                    }
                }
            };
            match answer {
                Ok(parts) => parts,
                // The ask panicked on the store's thread: said in the log, and
                // this slot's parts offer no snaps.
                Err(error) => {
                    dropped(Err::<(), _>(PartsLost(error)), Reason::PanicReported);
                    Vec::new()
                }
            }
        })
    }

    /// The parts if the store's thread has answered them, kept for every
    /// later hover and click; `None` while it has not.
    fn answered_parts(&self) -> Option<&[part_store::PlacedPart]> {
        if let Some(parts) = self.parts.get() {
            return Some(parts);
        }
        let Some(asked) = &self.asked else {
            return Some(self.parts());
        };
        match asked.answer.try_recv() {
            Ok(answer) => Some(self.parts.get_or_init(|| self.took(answer))),
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
            // The ask panicked: `parts` says so in the log without waiting.
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(self.parts()),
        }
    }

    /// Keeps the scene's snaps of the store thread's answer; its parts.
    fn took(
        &self,
        (scene, parts): (SceneSnapGeometry, Vec<part_store::PlacedPart>),
    ) -> Vec<part_store::PlacedPart> {
        self.scene.get_or_init(|| scene);
        parts
    }

    /// Whether the viewport must paint another frame for a hover to snap
    /// to the parts with the pointer still: the store's thread has not
    /// answered them yet or another thread still builds one, or a hover
    /// frame went without them since the last call. Builds nothing and
    /// takes no lock.
    pub(super) fn parts_to_show(&self) -> bool {
        let missed = self.missed.take();
        self.answered_parts()
            .is_none_or(|parts| parts.iter().any(part_store::PlacedPart::pending))
            || missed
    }

    /// Whether a search of this frame went without a part's snaps.
    fn went_without_parts(&self) -> bool {
        self.missed.get()
    }

    /// The scene's snaps and every part's that is ready or can be built
    /// here. Unless `wait`, both are those the store's thread has answered,
    /// none before: a hover frame never waits for that thread. The scene's
    /// snaps are built here by `build_scene` only when that thread did not
    /// build them: the slot asked nothing, or a click placed its parts.
    fn layers(
        &self,
        build_scene: impl FnOnce() -> SceneSnapGeometry,
        wait: bool,
    ) -> Option<Vec<SnapLayer<'_>>> {
        #[cfg(test)]
        if self.held.get() {
            return None;
        }
        let parts = if wait {
            self.parts()
        } else if let Some(parts) = self.answered_parts() {
            parts
        } else {
            self.missed.set(true);
            return Some(Vec::new());
        };
        let scene = SnapLayer {
            geometry: self.scene.get_or_init(build_scene),
            offset: None,
        };
        Some(
            std::iter::once(scene)
                .chain(parts.iter().filter_map(|part| {
                    if !wait && part.pending() {
                        self.missed.set(true);
                    }
                    Some(SnapLayer {
                        geometry: part.ready()?,
                        offset: Some(part.offset),
                    })
                }))
                .collect(),
        )
    }

    /// Offers no snaps until `wait_for_build`, so a test sees them still
    /// being built however small its scene.
    #[cfg(test)]
    pub(super) fn hold(&self) {
        self.held.set(true);
    }

    /// Builds here the parts nothing built yet; returns at once when all
    /// are ready. One deadline, `STALL_BUDGET` after the click began, holds
    /// for all its waits: for the store's thread to place the parts and for
    /// their builds on other threads, a build still within its part's
    /// budget aside. Past it the click places here the parts not placed
    /// yet and builds those not built.
    pub(super) fn wait_for_build(&self) {
        let deadline = std::time::Instant::now() + part_store::STALL_BUDGET;
        #[cfg(test)]
        self.held.set(false);
        for part in self.parts_by(Some(deadline)) {
            part.build_unless_built(deadline);
        }
    }
}

/// The feature an occurrence's snaps are referred to: its definition's
/// last one not suppressed.
fn snap_feature(
    snapshot: &Snapshot,
    definition_id: ketchup_model::document::DefinitionId,
) -> Option<FeatureId> {
    let definition = snapshot.definition(definition_id)?;
    let id = *definition
        .feature_ids()
        .iter()
        .rev()
        .find(|id| !snapshot.feature_is_suppressed(**id))?;
    snapshot.feature(id).is_some().then_some(id)
}

/// Every exact body of every visible occurrence, as the part store builds
/// their snaps.
fn part_sources(snapshot: &Snapshot, results: &ExactResultRegistry) -> Vec<part_store::PartSource> {
    // One freshness pass over every package, not one per occurrence.
    let mut packages_by_definition = BTreeMap::<_, Vec<_>>::new();
    for package in results.render_values(snapshot) {
        packages_by_definition
            .entry(package.definition_id())
            .or_default()
            .push(package);
    }
    let mut sources = Vec::new();
    for occurrence in snapshot.scene_query().into_iter().filter(|o| o.visible) {
        let Some(packages) = packages_by_definition.get(&occurrence.definition_id) else {
            continue;
        };
        if snap_feature(snapshot, occurrence.definition_id).is_none() {
            continue;
        }
        for (ordinal, package) in (0_u32..).zip(packages) {
            sources.push(part_store::PartSource {
                package: Arc::clone(package),
                reference: SelectionId {
                    definition_id: occurrence.definition_id,
                    instance_path: occurrence.instance_path.clone(),
                    element: ElementId::Snap {
                        feature_id: package.producer_feature_id(),
                        index: 0,
                    },
                },
                transform: occurrence.transform,
                ordinal,
            });
        }
    }
    sources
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
/// from the pointer rules out its whole subtree. `hull_bounds` is the
/// layer's, which projects the boxes as moved by its offset.
fn members_near(
    hull_bounds: impl Fn(&[Vec3]) -> Option<Rect>,
    groups: &[SnapGroup],
    pointer: Pos2,
    reach_px: f32,
) -> Vec<[usize; 3]> {
    let mut members = Vec::new();
    let mut pending = if groups.is_empty() {
        Vec::new()
    } else {
        vec![0]
    };
    while let Some(group) = pending.pop() {
        let group = &groups[group];
        if hull_bounds(&group.corners)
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
    /// tangents, the snap held, guides; then the layer and the place in it): it breaks
    /// exact ties the same way however the spatial groups are visited.
    order: [usize; 4],
    /// For an underlay snap, which of the asked tolerances it was searched for.
    underlay: Option<usize>,
}

/// Leaves out the snaps on guides where a part has one at the same place: the corner of a
/// part drawn from guides is the part's, to be taken by and measured from, and so is every
/// point of an edge that `runs_on_edge` says a guide runs along, which the two round apart.
fn give_way_to_parts(
    candidates: &mut Vec<SnapCandidate>,
    runs_on_edge: impl Fn(&SelectionId, &[SelectionId]) -> bool,
) {
    let on_guide = |candidate: &SnapCandidate| guide_of(&candidate.snap.reference).is_some();
    if !candidates.iter().any(on_guide) {
        return;
    }
    let of_parts = (candidates.iter())
        .filter(|candidate| !names_no_part(&candidate.snap.reference))
        .map(|candidate| candidate.snap.clone())
        .collect::<Vec<_>>();
    let edges = (of_parts.iter())
        .filter(|snap| snap.kind == SnapKind::Edge)
        .map(|snap| snap.reference.clone())
        .collect::<Vec<_>>();
    candidates.retain(|candidate| {
        let snap = &candidate.snap;
        !on_guide(candidate)
            || !(of_parts.iter().any(|part| {
                (part.kind != SnapKind::Edge || snap.kind == SnapKind::Edge)
                    && part.position_mm.distance(snap.position_mm) <= DEFAULT_LINEAR_TOLERANCE_MM
            }) || snap.kind == SnapKind::Edge && runs_on_edge(&snap.reference, &edges))
    });
}

/// Corners of the square in the circle's plane that the circle lies inside.
fn circle_square(center: Vec3, x: Vec3, y: Vec3, radius: f64) -> [Vec3; 4] {
    [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)]
        .map(|(s, t)| center + x * (radius * s) + y * (radius * t))
}

/// Whether `arm` ends on the circle the `arms` of an arc end on, all from its centre.
fn on_circle(arms: &[Vec3], arm: Vec3) -> bool {
    let [first, second, ..] = arms else {
        return false;
    };
    let radius = first.length();
    let across = cross(*first, *second);
    (arm.length() - radius).abs() <= DEFAULT_LINEAR_TOLERANCE_MM
        && dot(arm, across).abs() <= DEFAULT_LINEAR_TOLERANCE_MM * across.length()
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
    // The edges' vertices sorted, and each vertex's (neighbor, edge) pairs in
    // edge order, all by position in that list: maps keyed by vertex took
    // ~40 ms of the 66,800 feature edges of a 145,200-triangle part.
    let mut vertices: Vec<u32> = edges.iter().flatten().copied().collect();
    vertices.sort_unstable();
    vertices.dedup();
    let local = |v: u32| match vertices.binary_search(&v) {
        Ok(index) | Err(index) => index,
    };
    let ends: Vec<[usize; 2]> = edges.iter().map(|&[a, b]| [local(a), local(b)]).collect();
    let mut starts = vec![0usize; vertices.len() + 1];
    for &[a, b] in &ends {
        starts[a + 1] += 1;
        starts[b + 1] += 1;
    }
    for v in 0..vertices.len() {
        starts[v + 1] += starts[v];
    }
    let mut fill = starts.clone();
    let mut neighbors = vec![(0usize, 0usize); edges.len() * 2];
    for (edge, &[a, b]) in ends.iter().enumerate() {
        neighbors[fill[a]] = (b, edge);
        fill[a] += 1;
        neighbors[fill[b]] = (a, edge);
        fill[b] += 1;
    }
    let around = |v: usize| &neighbors[starts[v]..starts[v + 1]];
    let corner = |v: usize| {
        let n = around(v);
        if n.len() != 2 {
            return true;
        }
        if !split_corners {
            return false;
        }
        let p = positions[vertices[v] as usize];
        let a = positions[vertices[n[0].0] as usize];
        let b = positions[vertices[n[1].0] as usize];
        let a = Vec3::new(a[0] - p[0], a[1] - p[1], a[2] - p[2]);
        let b = Vec3::new(b[0] - p[0], b[1] - p[1], b[2] - p[2]);
        dot(a, b) > -0.95 * a.length() * b.length()
    };
    let mut unused = vec![true; edges.len()];
    let mut paths = Vec::new();
    for start in (0..vertices.len())
        .filter(|v| corner(*v))
        .chain(0..vertices.len())
    {
        for &(next, edge) in around(start) {
            if !std::mem::replace(&mut unused[edge], false) {
                continue;
            }
            let mut path = vec![vertices[start], vertices[next]];
            let mut previous = start;
            let mut current = next;
            while current != start && !corner(current) {
                let Some(&(next, edge)) = around(current).iter().find(|(n, _)| *n != previous)
                else {
                    break;
                };
                if !std::mem::replace(&mut unused[edge], false) {
                    break;
                }
                path.push(vertices[next]);
                previous = current;
                current = next;
            }
            paths.push(path);
        }
    }
    paths
}

/// Whether a point of a mesh is as far from the centre of `edge` as it is round; any point may
/// be on an edge of another kind.
fn may_be_on(
    edge: &ketchup_model::exact_product::ExactBRepGraphEdgeEvidence,
    [x, y, z]: [f64; 3],
) -> bool {
    let (Some(radius), Some([cx, cy, cz])) = (edge.circle_radius_mm, edge.axis_origin_mm) else {
        return true;
    };
    let away = Vec3::new(x, y, z).distance(Vec3::new(cx, cy, cz));
    (away - radius).abs() <= DEFAULT_LINEAR_TOLERANCE_MM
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

    /// [`Self::edge`] of an arc about `centre`, if there is one.
    fn arc_or_edge(
        &mut self,
        reference: SelectionId,
        points: Vec<Vec3>,
        endpoints: bool,
        centre: Option<Vec3>,
    ) {
        let index = self.edges.len();
        let round = centre.filter(|centre| {
            let radius = points[0].distance(*centre);
            // Not so in a placement that scales it to an ellipse.
            (points.iter())
                .all(|p| (p.distance(*centre) - radius).abs() <= DEFAULT_LINEAR_TOLERANCE_MM)
        });
        self.edge(reference, points, endpoints);
        if let Some(centre) = round.filter(|_| self.edges.len() > index) {
            self.arc_centres.insert(index, centre);
        }
    }

    fn edge(&mut self, mut reference: SelectionId, points: Vec<Vec3>, endpoints: bool) {
        let (first, last) = match points.as_slice() {
            [first, .., last] => (*first, *last),
            _ => return,
        };
        if let ElementId::Snap { index, .. } = &mut reference.element {
            // Out of numbers, an edge is left out rather than take another
            // body's numbers.
            let number = u32::try_from(self.edges.len())
                .ok()
                .and_then(|edges| edges.checked_mul(4))
                .filter(|number| {
                    number
                        .checked_add(4)
                        .is_some_and(|end| end <= self.index_limit)
                });
            let Some(number) = number else {
                return;
            };
            *index = self.index_base + number;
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

    /// The edges and circles of a mesh whose points `place` maps out of the
    /// mesh's coordinates.
    fn surface(
        &mut self,
        reference: &SelectionId,
        place: &dyn Fn(Vec3) -> Vec3,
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
            // Without B-rep evidence no edge can match,
            // and a face set per edge cost ~15 ms on a 145,200-triangle part.
            if evidence.is_empty() {
                boundaries.entry(None).or_default().push(edge);
                continue;
            }
            let faces: BTreeSet<_> = uses.iter().filter_map(|i| groups[*i as usize]).collect();
            let candidates = faces
                .first()
                .and_then(|face| evidence_by_face.get(face))
                .map_or(&[][..], Vec::as_slice);
            let ends = edge.map(|vertex| positions[vertex as usize]);
            let mut matches = candidates.iter().filter_map(|index| {
                let e = &evidence[*index];
                let within = |end: &[f64; 3]| {
                    (0..3).all(|axis| {
                        end[axis] >= e.bounds_mm[0][axis] - APPROXIMATION
                            && end[axis] <= e.bounds_mm[1][axis] + APPROXIMATION
                    })
                };
                // A hole lies within the bounds of the round edge about it.
                (faces.is_subset(&evidence_faces[*index])
                    && ends.iter().all(|end| within(end) && may_be_on(e, *end)))
                .then_some(e.edge_ordinal)
            });
            let ordinal = matches.next().filter(|_| matches.next().is_none());
            boundaries.entry(ordinal).or_default().push(edge);
        }
        let circles: BTreeSet<u32> = evidence
            .iter()
            .filter(|e| {
                e.closed
                    && e.circle_radius_mm.is_some()
                    && e.axis_origin_mm.is_some()
                    && e.unit_axis_direction.is_some()
            })
            .map(|e| e.edge_ordinal)
            .collect();
        for (ordinal, edges) in boundaries {
            if ordinal.is_some_and(|ordinal| circles.contains(&ordinal)) {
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
                        place(Vec3::new(p[0], p[1], p[2]))
                    })
                    .collect();
                let linear = points
                    .windows(3)
                    .all(|p| cross(p[1] - p[0], p[2] - p[1]).length() <= ACCUMULATED_ROUNDING);
                let arc = ordinal
                    .and_then(|ordinal| evidence.iter().find(|e| e.edge_ordinal == ordinal))
                    .filter(|e| e.circle_radius_mm.is_some())
                    .and_then(|e| e.axis_origin_mm)
                    .map(|c| place(Vec3::new(c[0], c[1], c[2])));
                self.arc_or_edge(edge_ref, points, !closed && linear, arc);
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
            let world_center = place(center);
            let x = place(center + x) - world_center;
            let y = place(center + y) - world_center;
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
            let arc = match segment {
                ProfileSegment::CircularArc { center_mm, .. } => Some(world(*center_mm)),
                _ => None,
            };
            self.arc_or_edge(
                reference.clone(),
                points.into_iter().map(world).collect(),
                circle.is_none(),
                arc,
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

/// Snap points, edges and circles of every visible occurrence's profiles,
/// and of its mesh body when it has no exact body: the part store has the
/// snaps of exact bodies.
fn build_scene_snap_geometry(
    snapshot: &Snapshot,
    results: &ExactResultRegistry,
) -> SceneSnapGeometry {
    let mut geometry = SceneSnapGeometry {
        index_limit: part_store::PART_INDEX_BASE,
        ..SceneSnapGeometry::default()
    };
    // One freshness pass over every package, not one per occurrence.
    let exact: BTreeSet<_> = results
        .render_values(snapshot)
        .map(|package| package.definition_id())
        .collect();
    for occurrence in snapshot.scene_query().into_iter().filter(|o| o.visible) {
        let Some(id) = snap_feature(snapshot, occurrence.definition_id) else {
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
                    geometry.edge(reference.clone(), vec![corner, corner + world_offset], true);
                }
                bottom
            }
            _ => geometry.profile(snapshot, id, &reference, occurrence.transform, Vec3::ZERO),
        };
        if exact.contains(&occurrence.definition_id) {
            continue;
        }
        if !semantic && let FeatureKind::MeshBody(mesh) = feature.kind() {
            geometry.surface(
                &reference,
                &|point: Vec3| transform_model_point(occurrence.transform, point),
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
    /// The cached scene snap geometry, without the parts still being built
    /// on other threads, and in the viewport's frame without the parts the
    /// store's thread has not answered yet.
    fn scene_snap_layers<'a>(
        &self,
        cache: &'a InteractionProjectionCache,
        snapshot: &Snapshot,
    ) -> Option<Vec<SnapLayer<'a>>> {
        cache.snap_geometry.layers(
            || build_scene_snap_geometry(snapshot, &self.interaction_exact_registry(snapshot)),
            !self.hover.answered_parts_only.get(),
        )
    }

    /// Starts a viewport frame: a `click` first waits for the scene's parts;
    /// from then on the frame's snap searches wait for none, so a hover
    /// snaps to them once they come. `end_snap_frame` ends the frame.
    pub(super) fn start_snap_frame(&self, click: bool) {
        if click {
            self.wait_for_scene_snaps();
        }
        self.hover.answered_parts_only.set(true);
        let revision = self.document.current().revision_id();
        let last = self.hover.snapped_revision.replace(Some(revision));
        self.hover.snap_is_current.set(last == Some(revision));
    }

    /// Ends a viewport frame; asks for another while the current
    /// interaction cache's parts have not come or a hover went without
    /// them: the hover snaps to them on the frame after they come, though
    /// the pointer stays put. Delayed 10 ms past the next frame, so the
    /// window does not spin while they are built.
    pub(super) fn end_snap_frame(&self, ctx: &egui::Context) {
        self.hover.answered_parts_only.set(false);
        if self
            .hover
            .projection_cache
            .borrow()
            .as_ref()
            .is_some_and(|cache| cache.snap_geometry.parts_to_show())
        {
            // egui takes a frame off the delay; 10 ms alone would be now.
            let frame = std::time::Duration::from_secs_f32(ctx.input(|input| input.predicted_dt));
            ctx.request_repaint_after(frame + std::time::Duration::from_millis(10));
        }
    }

    /// Drops the interaction projection of the earlier exact results and
    /// starts building the snaps of the current revision's exact parts the
    /// store does not have, as soon as an evaluation publishes them: a
    /// large edited part is built from then on, not from the first click.
    pub(super) fn start_scene_part_snaps(&mut self) {
        self.hover.projection_cache.get_mut().take();
        let snapshot = self.document.current();
        let results = self.interaction_exact_registry(&snapshot);
        let background = self.hover.background_snap_triangles;
        self.hover.snap_parts.ask(move |store| {
            // Only starts the builds: the slots ask for the placed parts.
            store.request(part_sources(&snapshot, &results), background);
        });
    }

    /// Waits for the current scene's parts whose snaps are still being built
    /// on other threads, and builds those whose build stalls: a click snaps
    /// to what the hovers after the build would. Only a click within the
    /// build of a large part the store did not have waits: after a move or
    /// an undo nothing is built. So does it for the triangle indices of
    /// the meshes it may pick. A camera tool's press snaps nothing and
    /// moves the camera at once.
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
        self.refresh_interaction_projection_cache(&self.document.current());
        if let Some(cache) = self.hover.projection_cache.borrow().as_ref() {
            cache.snap_geometry.hold();
        }
    }

    /// Regroups the cached snap geometry; `usize::MAX` makes one group, so
    /// every point and segment is tested as before the grouping existed.
    #[cfg(test)]
    pub(super) fn regroup_scene_snaps(&self, group_size: usize) {
        let snapshot = self.document.current();
        self.refresh_interaction_projection_cache(&snapshot);
        if let Some(cache) = self.hover.projection_cache.borrow().as_ref() {
            self.scene_snap_layers(cache, &snapshot)
                .expect("a test scene builds its snaps at once");
        }
        let mut cache = self.hover.projection_cache.borrow_mut();
        let slot = &mut cache
            .as_mut()
            .expect("interaction cache was built")
            .snap_geometry;
        slot.scene
            .get_mut()
            .expect("snap geometry was built")
            .index(group_size);
        slot.parts();
        for part in slot.parts.get_mut().expect("the parts came") {
            *part = part.regrouped(group_size);
        }
    }

    /// World-space polylines of the selected topological edges.
    pub(super) fn selected_topological_edge_paths(&self) -> Vec<Vec<Vec3>> {
        let selected: Vec<_> = self
            .selection
            .topological
            .iter()
            .map(|(selection, _)| selection)
            .filter(|selection| matches!(selection.element, ElementId::TopologicalEdge { .. }))
            .collect();
        self.topological_edge_paths(&selected, self.finish_kind().is_none())
    }

    /// World-space polylines of `selected` topological edges. With `whole_mouths` a hole
    /// mouth split into several open arcs is returned whole; Fillet and Chamfer take and
    /// give back one arc of it at a time.
    pub(super) fn topological_edge_paths(
        &self,
        selected: &[&SelectionId],
        whole_mouths: bool,
    ) -> Vec<Vec<Vec3>> {
        if selected.is_empty() {
            return Vec::new();
        }
        let snapshot = self.document.current();
        self.refresh_interaction_projection_cache(&snapshot);
        let cache = self.hover.projection_cache.borrow();
        let Some(cache) = cache.as_ref() else {
            return Vec::new();
        };
        let Some(layers) = self.scene_snap_layers(cache, &snapshot) else {
            return Vec::new();
        };
        // Collected once: asking the snap points for every edge of a large
        // scene took seconds.
        let mut mouths = Vec::new();
        let mut centers = BTreeMap::<&SelectionId, Vec3>::new();
        for layer in layers.iter().filter(|_| whole_mouths) {
            for (reference, kind, center) in &layer.geometry.points {
                if *kind == SnapKind::Center {
                    centers.insert(reference, layer.at(*center));
                }
            }
        }
        for layer in layers.iter().filter(|_| !centers.is_empty()) {
            for (reference, points) in &layer.geometry.edges {
                if selected.contains(&reference)
                    && let Some(&center) = centers.get(reference)
                {
                    let arms = points.iter().map(|p| layer.at(*p) - center).collect();
                    mouths.push((&reference.instance_path, center, arms));
                }
            }
        }
        let of_a_mouth = |reference: &SelectionId, points: &[Vec3], layer: &SnapLayer| {
            centers.get(reference).is_some_and(|center| {
                (mouths.iter()).any(|(path, middle, arms): &(_, Vec3, Vec<Vec3>)| {
                    **path == reference.instance_path
                        && (*center - *middle).length() <= APPROXIMATION
                        && points
                            .iter()
                            .all(|p| on_circle(arms, layer.at(*p) - *middle))
                })
            })
        };
        let mut paths: Vec<Vec<Vec3>> = Vec::new();
        for layer in &layers {
            for (reference, points) in &layer.geometry.edges {
                if selected.contains(&reference) || of_a_mouth(reference, points, layer) {
                    paths.push(points.iter().map(|p| layer.at(*p)).collect());
                }
            }
        }
        for layer in &layers {
            for (reference, center, x, y, radius) in &layer.geometry.circles {
                if selected.contains(&reference) {
                    let center = layer.at(*center);
                    paths.push(
                        (0..=48)
                            .map(|step| {
                                let angle = std::f64::consts::TAU * f64::from(step) / 48.0;
                                center + (*x * angle.cos() + *y * angle.sin()) * *radius
                            })
                            .collect(),
                    );
                }
            }
        }
        paths
    }

    // Test the candidate's own line of sight, not the nearby pointer ray. Even
    // the back edge of the same part can be hidden by its front face.
    fn snap_visible(
        &self,
        cache: &InteractionProjectionCache,
        pointer_ray: Ray,
        point: Vec3,
    ) -> bool {
        let delta = point - pointer_ray.origin;
        let ray = match self.camera.projection_mode {
            ProjectionMode::Perspective => Ray::new(pointer_ray.origin, delta),
            ProjectionMode::Parallel => {
                let forward = pointer_ray.direction;
                Ray::new(point - forward * dot(delta, forward), forward)
            }
        };
        let ray = match ray {
            Ok(ray) => ray,
            Err(error) => {
                ketchup_rejection::log!("Cannot verify snap visibility: {error:?}");
                return false;
            }
        };
        let depth = point.distance(ray.origin) - DEFAULT_LINEAR_TOLERANCE_MM;
        !cache
            .exact
            .exact_surface_picks(ray)
            .iter()
            .any(|hit| hit.ray_distance_mm < depth && self.section_keeps(hit.position_mm))
            && !cache
                .mesh
                .exact_surface_picks(ray)
                .iter()
                .any(|hit| hit.ray_distance_mm < depth && self.section_keeps(hit.position_mm))
            && !cache
                .boxes
                .exact_pick(ray, 0.0)
                .and_then(|pick| self.section_kept_pick(pick))
                .is_some_and(|pick| pick.primary.ray_distance_mm < depth)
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
        let cache = cache.as_ref()?;
        let layers = self.scene_snap_layers(cache, &snapshot)?;
        let ray = self.view_ray(pointer, rect)?;
        // The camera is set up once for the walks, not once per projected corner.
        let projector = self.screen_projector(rect);
        // In scan order, so an exact tie picks the same centre as a full scan.
        let mut near: Vec<_> = layers
            .iter()
            .enumerate()
            .flat_map(|(layer, snaps)| {
                let moved = projector.moved(snaps.offset);
                members_near(
                    |corners| moved.hull_bounds(corners),
                    &snaps.geometry.point_groups,
                    pointer,
                    4.0,
                )
                .into_iter()
                .map(move |[index, _, _]| (layer, index))
            })
            .collect();
        near.sort_unstable();
        near.into_iter()
            .filter_map(|(layer, index)| {
                let layer = &layers[layer];
                let (reference, kind, point) = &layer.geometry.points[index];
                let kind = *kind;
                if kind != SnapKind::Center
                    || !matches!(reference.element, ElementId::TopologicalEdge { .. })
                    || reference.instance_path != hovered.instance_path
                {
                    return None;
                }
                let position_mm = layer.at(*point);
                let screen = projector.project(position_mm);
                let distance = screen.distance(pointer);
                if distance > 3.0 || !self.section_keeps(position_mm) {
                    return None;
                }
                // Edge-on, the centre is virtual: the near lip can project right
                // onto it. Require a visible point of this very arc there.
                if !self.snap_visible(cache, ray, position_mm)
                    && !layer.geometry.edges.iter().any(|(edge, points)| {
                        edge == reference
                            && points.iter().any(|&p| {
                                let rim = layer.at(p);
                                projector.project(rim) == screen
                                    && self.section_keeps(rim)
                                    && self.snap_visible(cache, ray, rim)
                            })
                    })
                {
                    return None;
                }
                Some((
                    distance,
                    SnapResult {
                        kind,
                        reference: reference.clone(),
                        position_mm,
                        distance_mm: distance.into(),
                    },
                ))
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

    /// Every snap of the model and the guides within `tolerance_px` of `pointer` with its
    /// distance in pixels, for a tool that chooses among them itself.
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
        // Fillet and Chamfer find the edge they take here, whether points snap or not.
        if !self.face_workflow.snaps_enabled() && !self.picks_solid_edges() {
            return None;
        }
        let tolerance_px = tolerances_px.into_iter().fold(0.0_f32, f32::max);
        let snapshot = self.document.current();
        let drilled = self.face_to_drill(pointer, rect);
        self.refresh_interaction_projection_cache(&snapshot);
        let cache = self.hover.projection_cache.borrow();
        let cache = cache.as_ref()?;
        let layers = self.scene_snap_layers(cache, &snapshot)?;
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
        let locked_way = self.locked_way();
        let move_drag = self.move_session().map(|(drag, _)| drag);
        let mut candidates = Vec::new();
        let mut add = |reference: &SelectionId,
                       kind: SnapKind,
                       point: Vec3,
                       order: [usize; 4],
                       underlay: Option<usize>,
                       level: &dyn Fn(Vec3) -> bool| {
            if !Self::snap_fits_locked_way(locked_way, point, level)
                || move_drag.is_some_and(|drag| {
                    self.move_drag_applies_to_path(drag, &reference.instance_path)
                })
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
            if distance <= tolerance_px * if locked { 1.5 } else { 1.0 }
                && (kind != SnapKind::Edge
                    || locked_way.is_none_or(|way| self.gives_level(pointer, rect, way, point)))
                && self.tool_takes_snap(reference, kind, point, drilled.as_ref())
            {
                if !names_no_part(reference)
                    && frame.is_none()
                    && !self.snap_visible(cache, pointer_ray, point)
                {
                    return;
                }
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
        // The straight pieces of edges near the pointer, which a guide may cross.
        let mut near_edges = Vec::new();
        for (layer, snaps) in layers.iter().enumerate() {
            let geometry = snaps.geometry;
            let moved = projector.moved(snaps.offset);
            let hull_bounds = |corners: &[Vec3]| moved.hull_bounds(corners);
            for [index, _, _] in
                members_near(hull_bounds, &geometry.point_groups, pointer, reach_px)
            {
                let (reference, kind, point) = &geometry.points[index];
                add(
                    reference,
                    *kind,
                    snaps.at(*point),
                    [0, layer, index, 0],
                    None,
                    &|_| true,
                );
            }
            for [edge_index, start, end] in
                members_near(hull_bounds, &geometry.edge_groups, pointer, reach_px)
            {
                let (reference, points) = &geometry.edges[edge_index];
                let centre = geometry.arc_centres.get(&edge_index);
                let centre = centre.map(|centre| snaps.at(*centre));
                for (offset, segment) in points[start..end].windows(2).enumerate() {
                    let segment = [snaps.at(segment[0]), snaps.at(segment[1])];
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
                    let mut on_edge = segment[0] + edge * t;
                    if centre.is_none() && screen.distance(pointer) <= reach_px {
                        near_edges.push((reference, segment));
                    }
                    // On the arc, not on its chord.
                    if let Some(centre) = centre {
                        let arm = on_edge - centre;
                        let radius = segment[0].distance(centre);
                        on_edge = centre + arm * (radius / arm.length().max(ROUNDING));
                    }
                    add(
                        reference,
                        SnapKind::Edge,
                        on_edge,
                        [1, layer, edge_index, start + offset],
                        None,
                        &|way| dot(edge, way).abs() <= DEFAULT_LINEAR_TOLERANCE_MM,
                    );
                }
            }
            for [circle, _, _] in
                members_near(hull_bounds, &geometry.circle_groups, pointer, reach_px)
            {
                let (reference, center, x, y, radius) = &geometry.circles[circle];
                let center = snaps.at(*center);
                // The circle lies inside its bounding square. A pointer farther
                // than the widest (locked) tolerance from the square's projection
                // cannot snap to it, so skip the ~250 projections of the search.
                let corners = circle_square(center, *x, *y, *radius);
                if projector
                    .hull_bounds(&corners)
                    .is_some_and(|bounds| !bounds.expand(tolerance_px * 1.5).contains(pointer))
                {
                    continue;
                }
                let at = |angle: f64| {
                    center + *x * (*radius * angle.cos()) + *y * (*radius * angle.sin())
                };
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
                    [2, layer, circle, 0],
                    None,
                    &|way| dot(*x, way).abs().max(dot(*y, way).abs()) <= ROUNDING,
                );
            }
        }
        // Underlay snaps are searched for each tolerance: what a wider search
        // finds is not always a superset of what a narrower one finds.
        for (asked, tolerance_px) in tolerances_px.into_iter().enumerate() {
            for (index, (reference, kind, point)) in self
                .underlay_snaps_at_screen(pointer, rect, tolerance_px * 1.5)
                .into_iter()
                .enumerate()
            {
                // The lines of a plan are level, so all of them lie as far up as this point.
                let level = |way: Vec3| {
                    kind != SnapKind::Edge
                        || way.z.abs() >= 1.0 - APPROXIMATION
                        || self
                            .segment_of_drawing(&reference)
                            .is_some_and(|[from, to]| {
                                dot(to - from, way).abs() <= DEFAULT_LINEAR_TOLERANCE_MM
                            })
                };
                add(
                    &reference,
                    kind,
                    point,
                    [3, 0, index, 0],
                    Some(asked),
                    &level,
                );
            }
        }
        let on_guides = self.guide_snaps(pointer, rect, reach_px, frame, &near_edges);
        for (index, snap) in on_guides.into_iter().enumerate() {
            let level =
                |way: Vec3| (snap.along).is_none_or(|along| dot(along, way).abs() <= ROUNDING);
            let order = [6, index, 0, 0];
            add(&snap.reference, snap.kind, snap.point, order, None, &level);
        }
        if self.active_tool == ActiveTool::Arc
            && self.gesture.sketch.end.is_none()
            && let Some(anchor) = self.gesture.sketch.start
        {
            for (layer, snaps) in layers.iter().enumerate() {
                for (circle, (reference, center, x, y, radius)) in
                    snaps.geometry.circles.iter().enumerate()
                {
                    let center = snaps.at(*center);
                    let xx = dot(*x, *x);
                    let yy = dot(*y, *y);
                    if (xx - yy).abs() > ACCUMULATED_ROUNDING
                        || dot(*x, *y).abs() > ACCUMULATED_ROUNDING
                        || xx <= ROUNDING
                    {
                        continue;
                    }
                    let delta = anchor - center;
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
                            center + *x * p.x + *y * p.y,
                            [4, layer, circle, index],
                            None,
                            &|_| true,
                        );
                    }
                }
            }
        }
        // The parts are gathered anew when an evaluation ends, which may be while the pointer
        // rests between the two radii: their snap is held until they come.
        if cache.snap_geometry.went_without_parts()
            && self.hover.snap_is_current.get()
            && self.hover.snapped_revision.get() == Some(snapshot.revision_id())
            && let Some(held) = retained
        {
            add(
                &held.reference,
                held.kind,
                held.position_mm,
                [5, 0, 0, 0],
                None,
                &|_| true,
            );
        }
        give_way_to_parts(&mut candidates, |guide, marked| {
            self.guide_runs_on_edge(guide, &near_edges, marked)
        });
        Some(candidates)
    }

    /// The straight edge of its part, from end to end, that the marked `snap` lies on;
    /// `None` on a curved one and at a point of no edge.
    pub(super) fn segment_at(&self, snap: &SnapResult, rect: Rect) -> Option<[Vec3; 2]> {
        if !matches!(snap.kind, SnapKind::Edge | SnapKind::Midpoint) {
            return None;
        }
        if matches!(snap.reference.element, ElementId::Underlay { .. }) {
            return self.segment_of_drawing(&snap.reference);
        }
        if guide_of(&snap.reference).is_some() {
            return self.segment_of_guide(&snap.reference);
        }
        let snapshot = self.document.current();
        self.refresh_interaction_projection_cache(&snapshot);
        let cache = self.hover.projection_cache.borrow();
        let layers = self.scene_snap_layers(cache.as_ref()?, &snapshot)?;
        let projector = self.screen_projector(rect);
        let at = projector.project(snap.position_mm);
        let edges = layers.iter().flat_map(|layer| {
            let moved = projector.moved(layer.offset);
            let hull_bounds = |corners: &[Vec3]| moved.hull_bounds(corners);
            members_near(hull_bounds, &layer.geometry.edge_groups, at, 1.0)
                .into_iter()
                .filter_map(|[edge, _, _]| {
                    let (reference, points) = &layer.geometry.edges[edge];
                    if reference.instance_path != snap.reference.instance_path {
                        return None;
                    }
                    let ends = [layer.at(*points.first()?), layer.at(*points.last()?)];
                    let on_edge = |point: Vec3| is_on_edge(ends, point);
                    (on_edge(snap.position_mm)
                        && points.iter().all(|point| on_edge(layer.at(*point))))
                    .then_some((*reference == snap.reference, ends))
                })
        });
        edges
            .max_by_key(|(marked, _)| *marked)
            .map(|(_, ends)| ends)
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
        let layers = self.scene_snap_layers(cache.as_ref()?, &snapshot)?;
        let ray = self.view_ray(pointer, rect)?;
        let shown = |p: Vec3| dot(p - ray.origin, ray.direction) >= 0.0 && self.section_keeps(p);
        // Of `points` moved by `offset`.
        let screen_distance = |points: &[Vec3], offset: Option<Vec3>| {
            points
                .windows(2)
                .map(|s| [moved(s[0], offset), moved(s[1], offset)])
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
        let nearest_edge = layers
            .iter()
            .flat_map(|layer| layer.geometry.edges.iter().map(move |edge| (layer, edge)))
            .filter_map(|(layer, (_, points))| {
                Some((screen_distance(points, layer.offset)?, layer, points))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(distance, layer, points)| {
                let points: Vec<_> = points.iter().map(|p| layer.at(*p)).collect();
                let length = points.windows(2).map(|s| s[0].distance(s[1])).sum();
                (distance, points, length)
            });
        let nearest_circle = layers
            .iter()
            .flat_map(|layer| {
                layer
                    .geometry
                    .circles
                    .iter()
                    .map(move |circle| (layer, circle))
            })
            .filter_map(|(layer, (_, center, x, y, radius))| {
                let center = layer.at(*center);
                let points: Vec<_> = (0..=96)
                    .map(|step| {
                        let angle = std::f64::consts::TAU * f64::from(step) / 96.0;
                        center + (*x * angle.cos() + *y * angle.sin()) * *radius
                    })
                    .collect();
                let distance = screen_distance(&points, None)?;
                // The circle's axes carry the occurrence scale.
                let length = std::f64::consts::TAU * *radius * x.length();
                Some((distance, points, length))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let nearest_underlay = self
            .underlay_pieces_at_screen(pointer, rect, tolerance_px)
            .into_iter()
            .filter_map(|(points, length)| Some((screen_distance(&points, None)?, points, length)));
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
