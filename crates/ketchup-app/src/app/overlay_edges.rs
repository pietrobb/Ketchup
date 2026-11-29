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

    /// The edges, one per edge and face element using it, from `vertices`:
    /// the package's vertices placed by the job's transform and projected by
    /// its projector.
    pub(crate) fn project(&self, vertices: &OverlayVertices) -> Arc<[ProjectedEdge]> {
        let world_mm = |index: u32| vertices.world_mm[mesh_index(index)];
        let triangles = self.package.triangles();
        let mut edges = Vec::new();
        for (edge, uses) in self.feature_edges.iter() {
            let points_mm = edge.map(world_mm);
            let Some(points_mm) = (match &self.section {
                Some(section) => clip_segment(section, points_mm),
                None => Some(points_mm),
            }) else {
                continue;
            };
            let points = match &vertices.screen {
                Some(screen) => edge.map(|index| screen[mesh_index(index)]),
                None => points_mm.map(|point| self.projector.project(point)),
            };
            // This edge's elements, each once, without a list per edge.
            let first = edges.len();
            for triangle in uses.iter().map(|index| &triangles[mesh_index(*index)]) {
                let element = triangle
                    .face_role
                    .and_then(exact_face_element)
                    .unwrap_or_else(|| {
                        face_element_from_normal(triangle_normal(
                            triangle.vertex_indices.map(world_mm),
                        ))
                    });
                if edges[first..]
                    .iter()
                    .any(|edge: &ProjectedEdge| edge.selection.element == element)
                {
                    continue;
                }
                edges.push(ProjectedEdge {
                    selection: SelectionId {
                        definition_id: self.definition_id,
                        instance_path: self.instance_path.clone(),
                        element,
                    },
                    points,
                    depth: points_mm
                        .into_iter()
                        .map(|point| point_depth(point, self.forward))
                        .sum::<f64>()
                        / 2.0,
                    dominant_axis: dominant_edge_axis(points_mm),
                });
            }
        }
        edges.into()
    }
}

/// The overlay edges kept from earlier frames, newest first, and those
/// another thread is projecting.
pub(crate) struct ProjectedOverlayEdges {
    kept: Vec<(JobKey, Arc<[ProjectedEdge]>)>,
    projecting: Vec<(JobKey, Receiver<Arc<[ProjectedEdge]>>)>,
    /// Parts with at least this many feature edges are projected elsewhere.
    background_edges: usize,
}

impl Default for ProjectedOverlayEdges {
    fn default() -> Self {
        Self {
            kept: Vec::new(),
            projecting: Vec::new(),
            background_edges: BACKGROUND_OVERLAY_EDGES,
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

    /// Waits until the edges projected elsewhere are done, but leaves them
    /// for `poll` to receive.
    #[cfg(test)]
    pub(crate) fn let_projections_finish(&mut self) {
        for (_, receiver) in &mut self.projecting {
            let (sender, finished) = mpsc::channel();
            if let Ok(edges) = receiver.recv() {
                Deliver::deliver(&sender, edges);
            }
            *receiver = finished;
        }
    }
}
