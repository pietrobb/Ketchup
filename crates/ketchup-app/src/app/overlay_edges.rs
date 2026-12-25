//! The overlay edges of a hovered, selected or dimmed exact part. They are
//! kept while the camera stands still, and a large part's are projected on
//! another thread: on a 655k-triangle import one part's took ~13 ms, every
//! frame it was hovered.

use super::screen_projector::{OverlayVertices, ScreenProjector, mesh_index};
use super::section::clip_segment;
use crate::delivery::Deliver;
use crate::*;
use std::sync::mpsc::{self, Receiver};

/// A part with at least this many feature edges has them projected on
/// another thread; the frames meanwhile show the part without them.
const BACKGROUND_OVERLAY_EDGES: usize = 20_000;

/// How many occurrences keep their projected edges, and how many may be
/// projected elsewhere at once.
const KEPT: usize = 4;

/// A result a test holds back: the worker's receiver, and the sender of the
/// receiver the frames poll.
#[cfg(test)]
pub(crate) type Held<T> = (Receiver<T>, mpsc::Sender<T>);

/// The receiver the frames poll for `worker`'s result: `worker` itself, or
/// while `held` is `Some` one fed only when the test lets the result through.
#[cfg(test)]
pub(crate) fn held_back<T>(held: &mut Option<Vec<Held<T>>>, worker: Receiver<T>) -> Receiver<T> {
    let Some(held) = held else {
        return worker;
    };
    let (sender, polled) = mpsc::channel();
    held.push((worker, sender));
    polled
}

/// Waits until the results `held` back are done, and lets them through to
/// the receivers the frames poll.
#[cfg(test)]
pub(crate) fn let_through<T>(held: &mut Option<Vec<Held<T>>>) {
    for (worker, sender) in held.take().into_iter().flatten() {
        if let Ok(result) = worker.recv() {
            Deliver::deliver(&sender, result);
        }
    }
}

/// One edge of an exact part as one face element using it shows it.
#[derive(Clone)]
pub(crate) struct ProjectedEdge {
    pub(crate) selection: SelectionId,
    pub(crate) points: [Pos2; 2],
    pub(crate) depth: f64,
    pub(crate) dominant_axis: Option<Axis>,
}

/// Everything one occurrence's overlay edges are projected from.
pub(crate) struct OverlayEdgeJob {
    pub(crate) definition_id: DefinitionId,
    pub(crate) instance_path: InstancePath,
    pub(crate) package: Arc<ExactBodyPackage>,
    /// The mesh's feature edges and the triangles using each.
    pub(crate) feature_edges: Arc<Vec<([u32; 2], Vec<u32>)>>,
    pub(crate) transform: Transform,
    pub(crate) projector: ScreenProjector,
    pub(crate) section: Option<SectionPlane>,
    /// The view direction the edges' depths are measured along.
    pub(crate) forward: Vec3,
}

/// [`OverlayEdgeJob`] without the shared data, to tell one from another.
#[derive(PartialEq)]
pub(crate) struct JobKey {
    definition_id: DefinitionId,
    instance_path: InstancePath,
    /// The package's mesh, as the triangle index store tells parts apart.
    package: (ketchup_model::exact_product::ExactResultKey, usize, usize),
    transform: [u64; 16],
    projector: [u64; 17],
    section: Option<SectionPlane>,
    forward: [u64; 3],
}

impl OverlayEdgeJob {
    pub(crate) fn key(&self) -> JobKey {
        JobKey {
            definition_id: self.definition_id,
            instance_path: self.instance_path.clone(),
            package: (
                self.package.content_key(),
                self.package.vertices().len(),
                self.package.triangles().len(),
            ),
            transform: self.transform.matrix().map(f64::to_bits),
            projector: self.projector.bits(),
            section: self.section,
            forward: [self.forward.x, self.forward.y, self.forward.z].map(f64::to_bits),
        }
    }
}

impl JobKey {
    /// The occurrence projected.
    pub(crate) fn occurrence(&self) -> (DefinitionId, &InstancePath) {
        (self.definition_id, &self.instance_path)
    }
}

impl OverlayEdgeJob {
    /// The edges, one per edge and face element using it, from `vertices`:
    /// the package's vertices placed by the job's transform and projected by
    /// its projector.
    pub(crate) fn project(&self, vertices: &OverlayVertices) -> Arc<[ProjectedEdge]> {
        let world_mm = |index: u32| vertices.world_mm[mesh_index(index)];
        let triangles = self.package.triangles();
        project_feature_edges(
            &self.feature_edges,
            vertices,
            (&self.projector, self.section.as_ref(), self.forward),
            (self.definition_id, &self.instance_path),
            |index| {
                let triangle = &triangles[mesh_index(index)];
                triangle
                    .face_role
                    .and_then(exact_face_element)
                    .unwrap_or_else(|| {
                        face_element_from_normal(triangle_normal(
                            triangle.vertex_indices.map(world_mm),
                        ))
                    })
            },
        )
    }
}

impl KetchupApp {
    /// Visible canonical open profiles in world space, each line, arc and curve as the
    /// points it runs through.
    #[must_use]
    pub fn open_profile_edges(&self) -> Vec<(SelectionId, Vec<Vec3>)> {
        let snapshot = self.document.current();
        let mut edges = Vec::new();
        for occurrence in snapshot.scene_query() {
            let definition =
                (snapshot.definition(occurrence.definition_id)).filter(|_| occurrence.visible);
            let features = definition.map_or(&[][..], |definition| definition.feature_ids());
            for feature in features.iter().filter_map(|id| snapshot.feature(*id)) {
                let FeatureKind::Profile {
                    segments,
                    closed: false,
                } = feature.kind()
                else {
                    continue;
                };
                for (index, segment) in (0..).zip(segments) {
                    let Some(points) = profile_segment_polyline(segment, PROFILE_CURVE_STEPS)
                    else {
                        continue;
                    };
                    let world = |[x, y]: [f64; 2]| {
                        transform_model_point(occurrence.transform, Vec3::new(x, y, 0.0))
                    };
                    edges.push((
                        SelectionId {
                            definition_id: occurrence.definition_id,
                            instance_path: occurrence.instance_path.clone(),
                            element: ElementId::Edge(index),
                        },
                        points.into_iter().map(world).collect(),
                    ));
                }
            }
        }
        edges
    }

    /// Those edges as they are painted; the pieces of a curve are one edge.
    pub(crate) fn projected_open_profiles(&self, rect: Rect, forward: Vec3) -> Vec<ProjectedEdge> {
        let mut projected = Vec::new();
        for (selection, points) in self.open_profile_edges() {
            let straight = points.len() == 2;
            for ends in points.windows(2) {
                let Some(points_mm) = self.section_edge([ends[0], ends[1]]) else {
                    continue;
                };
                projected.push(ProjectedEdge {
                    selection: selection.clone(),
                    points: points_mm.map(|point| self.project(point, rect)),
                    depth: points_mm
                        .map(|point| point_depth(point, forward))
                        .iter()
                        .sum::<f64>()
                        / 2.0,
                    dominant_axis: straight.then(|| dominant_edge_axis(points_mm)).flatten(),
                });
            }
        }
        projected
    }
}

/// `feature_edges`, one per edge and face element using it (`element` of a
/// triangle), from `vertices` placed and projected by `projector`, clipped by
/// `section` and with depths along `forward`.
pub(crate) fn project_feature_edges(
    feature_edges: &[([u32; 2], Vec<u32>)],
    vertices: &OverlayVertices,
    (projector, section, forward): (&ScreenProjector, Option<&SectionPlane>, Vec3),
    (definition_id, instance_path): (DefinitionId, &InstancePath),
    element: impl Fn(u32) -> ElementId,
) -> Arc<[ProjectedEdge]> {
    let world_mm = |index: u32| vertices.world_mm[mesh_index(index)];
    let mut edges = Vec::new();
    for (edge, uses) in feature_edges {
        let points_mm = edge.map(world_mm);
        let Some(points_mm) = (match section {
            Some(section) => clip_segment(section, points_mm),
            None => Some(points_mm),
        }) else {
            continue;
        };
        let points = match &vertices.screen {
            Some(screen) => edge.map(|index| screen[mesh_index(index)]),
            None => points_mm.map(|point| projector.project(point)),
        };
        // This edge's elements, each once, without a list per edge.
        let first = edges.len();
        for element in uses.iter().map(|index| element(*index)) {
            if edges[first..]
                .iter()
                .any(|edge: &ProjectedEdge| edge.selection.element == element)
            {
                continue;
            }
            edges.push(ProjectedEdge {
                selection: SelectionId {
                    definition_id,
                    instance_path: instance_path.clone(),
                    element,
                },
                points,
                depth: points_mm
                    .into_iter()
                    .map(|point| point_depth(point, forward))
                    .sum::<f64>()
                    / 2.0,
                dominant_axis: dominant_edge_axis(points_mm),
            });
        }
    }
    edges.into()
}

/// The overlay edges kept from earlier frames, newest first, and those
/// another thread is projecting.
pub(crate) struct ProjectedOverlayEdges {
    kept: Vec<(JobKey, Arc<[ProjectedEdge]>)>,
    projecting: Vec<(JobKey, Receiver<Arc<[ProjectedEdge]>>)>,
    /// Parts with at least this many feature edges are projected elsewhere.
    background_edges: usize,
    /// While `Some`, the edges projected elsewhere reach no frame until
    /// `let_projections_finish`, however soon their threads are done.
    #[cfg(test)]
    held: Option<Vec<Held<Arc<[ProjectedEdge]>>>>,
}

impl Default for ProjectedOverlayEdges {
    fn default() -> Self {
        Self {
            kept: Vec::new(),
            projecting: Vec::new(),
            background_edges: BACKGROUND_OVERLAY_EDGES,
            #[cfg(test)]
            held: None,
        }
    }
}

impl ProjectedOverlayEdges {
    /// `job`'s edges: kept from an earlier frame, projected now from
    /// `vertices`, or — for a large part — `None` while another thread
    /// projects them.
    pub(crate) fn get(
        &mut self,
        job: OverlayEdgeJob,
        vertices: &OverlayVertices,
    ) -> Option<Arc<[ProjectedEdge]>> {
        let key = job.key();
        self.receive();
        if let Some((_, edges)) = self.kept.iter().find(|(kept, _)| *kept == key) {
            return Some(Arc::clone(edges));
        }
        if job.feature_edges.len() < self.background_edges {
            let edges = job.project(vertices);
            self.keep(key, Arc::clone(&edges));
            return Some(edges);
        }
        // No more threads than `KEPT`: the newest camera is started once one
        // of them is done.
        if self.projecting.len() < KEPT
            && !self
                .projecting
                .iter()
                .any(|(projecting, _)| *projecting == key)
        {
            let (sender, receiver) = mpsc::channel();
            std::thread::spawn(move || {
                let vertices = OverlayVertices::new(
                    &job.package,
                    job.transform,
                    job.section.is_none().then_some(&job.projector),
                );
                // Nobody waits for edges of a camera or part gone meanwhile.
                Deliver::deliver(&sender, job.project(&vertices));
            });
            #[cfg(test)]
            let receiver = held_back(&mut self.held, receiver);
            self.projecting.insert(0, (key, receiver));
        }
        None
    }

    /// Receives the edges projected elsewhere; whether any were still
    /// awaited. The frame after they arrive must be painted although nothing
    /// else changed; edges no frame paints any more are kept all the same, so
    /// the waiting ends.
    pub(crate) fn poll(&mut self) -> bool {
        let waiting = !self.projecting.is_empty();
        self.receive();
        waiting
    }

    #[cfg(test)]
    pub(crate) fn is_projecting(&self) -> bool {
        !self.projecting.is_empty()
    }

    fn receive(&mut self) {
        let mut index = 0;
        while index < self.projecting.len() {
            match self.projecting[index].1.try_recv() {
                Ok(edges) => {
                    let (key, _) = self.projecting.remove(index);
                    self.keep(key, edges);
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.projecting.remove(index);
                }
                Err(mpsc::TryRecvError::Empty) => index += 1,
            }
        }
    }

    fn keep(&mut self, key: JobKey, edges: Arc<[ProjectedEdge]>) {
        self.kept.retain(|(kept, _)| *kept != key);
        self.kept.insert(0, (key, edges));
        self.kept.truncate(KEPT);
    }

    /// Drops the kept edges and stops waiting for those being projected, as
    /// when the document goes.
    pub(crate) fn clear(&mut self) {
        self.kept.clear();
        self.projecting.clear();
    }

    #[cfg(test)]
    pub(crate) fn kept_count(&self) -> usize {
        self.kept.len()
    }

    /// Projects every part elsewhere, however few its edges.
    #[cfg(test)]
    pub(crate) fn project_all_elsewhere(&mut self) {
        self.background_edges = 0;
    }

    /// Waits until the edges projected elsewhere have arrived.
    #[cfg(test)]
    pub(crate) fn wait_for_projections(&mut self) {
        for (key, receiver) in std::mem::take(&mut self.projecting) {
            if let Ok(edges) = receiver.recv() {
                self.keep(key, edges);
            }
        }
    }

    /// Holds back the edges projected elsewhere from now on: no frame
    /// receives them before `let_projections_finish`.
    #[cfg(test)]
    pub(crate) fn hold_projections(&mut self) {
        self.held = Some(Vec::new());
    }

    /// Waits until the edges held back are done, and leaves them for `poll`
    /// to receive.
    #[cfg(test)]
    pub(crate) fn let_projections_finish(&mut self) {
        let_through(&mut self.held);
    }
}
