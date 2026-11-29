//! One exact part's CPU overlay as a frame paints it: its vertices placed and
//! projected, the face element of each triangle and the triangles of each
//! element. It is kept while the camera, the viewport and the part's exact
//! result stand still: worked out every frame, a large imported part took
//! ~5 ms of each frame it was hovered.

use super::overlay_edges::{JobKey, OverlayEdgeJob, ProjectedEdge};
use super::screen_projector::{OverlayVertices, mesh_index};
use crate::*;
use ketchup_interaction::projection::ProjectedOccurrence;
use ketchup_model::exact_product::ExactResultKey;

/// How many occurrences keep their overlay.
const KEPT: usize = 4;

pub(crate) struct OccurrenceOverlay {
    pub(crate) vertices: OverlayVertices,
    /// The face element of each triangle.
    elements: Vec<ElementId>,
    /// The triangles of each element, in mesh order.
    by_element: BTreeMap<ElementId, Vec<usize>>,
}

impl OccurrenceOverlay {
    fn new(package: &ExactBodyPackage, vertices: OverlayVertices) -> Self {
        let face_ordinals = planar_push_pull::canonical_face_ordinals(package);
        let elements = package
            .triangles()
            .iter()
            .enumerate()
            .map(|(index, triangle)| {
                let normal = triangle_normal(
                    triangle
                        .vertex_indices
                        .map(|vertex| vertices.world_mm[mesh_index(vertex)]),
                );
                planar_push_pull::triangle_element(package, &face_ordinals, index, normal)
            })
            .collect::<Vec<_>>();
        let mut by_element = BTreeMap::<_, Vec<_>>::new();
        for (index, element) in elements.iter().enumerate() {
            by_element.entry(element.clone()).or_default().push(index);
        }
        Self {
            vertices,
            elements,
            by_element,
        }
    }

    pub(crate) fn element(&self, triangle: usize) -> &ElementId {
        &self.elements[triangle]
    }

    /// Every triangle when `all`, otherwise those of `elements`; each once,
    /// in mesh order.
    pub(crate) fn triangles(
        &self,
        all: bool,
        elements: &[&ElementId],
    ) -> Box<dyn Iterator<Item = usize> + '_> {
        if all {
            return Box::new(0..self.elements.len());
        }
        let mut triangles = elements
            .iter()
            .filter_map(|element| self.by_element.get(*element))
            .flatten()
            .copied()
            .collect::<Vec<_>>();
        triangles.sort_unstable();
        triangles.dedup();
        Box::new(triangles.into_iter())
    }
}

/// What one occurrence's overlay is worked out from.
#[derive(PartialEq)]
struct OverlayKey {
    /// The part, its placement, the camera, the section and the view direction.
    job: JobKey,
    /// The exact result with the revision it is bound to: an edit or a rebind
    /// works the overlay out again.
    result: ExactResultKey,
    viewport: [u32; 4],
}

/// The overlays kept from earlier frames, newest first.
#[derive(Default)]
pub(crate) struct OccurrenceOverlays {
    kept: Vec<(OverlayKey, Arc<OccurrenceOverlay>)>,
    #[cfg(test)]
    builds: usize,
}

impl OccurrenceOverlays {
    fn get(
        &mut self,
        key: OverlayKey,
        build: impl FnOnce() -> OccurrenceOverlay,
    ) -> Arc<OccurrenceOverlay> {
        if let Some(index) = self.kept.iter().position(|(kept, _)| *kept == key) {
            let kept = self.kept.remove(index);
            let overlay = Arc::clone(&kept.1);
            self.kept.insert(0, kept);
            return overlay;
        }
        #[cfg(test)]
        {
            self.builds += 1;
        }
        let overlay = Arc::new(build());
        self.kept.insert(0, (key, Arc::clone(&overlay)));
        self.kept.truncate(KEPT);
        overlay
    }

    /// Drops the kept overlays, as when the document goes.
    pub(crate) fn clear(&mut self) {
        self.kept.clear();
    }

    /// How many overlays were worked out rather than kept.
    #[cfg(test)]
    pub(crate) fn builds(&self) -> usize {
        self.builds
    }
}

impl KetchupApp {
    /// `occurrence`'s overlay from `package` placed by `transform`, and its
    /// overlay edges: `None` while another thread projects them. A previewed
    /// part changes every frame, so nothing of it is kept.
    pub(crate) fn occurrence_overlay(
        &self,
        occurrence: &ProjectedOccurrence,
        package: &Arc<ExactBodyPackage>,
        transform: Transform,
        (rect, forward): (Rect, Vec3),
        previewed: bool,
    ) -> (Arc<OccurrenceOverlay>, Option<Arc<[ProjectedEdge]>>) {
        let definition_id = occurrence.body.definition_id;
        // The render plan already derived the edges of a part it draws.
        let feature_edges = self
            .render
            .cache
            .exact_overlay_edges(package)
            .unwrap_or_else(|| {
                self.overlay_feature_edges(
                    definition_id,
                    &format!("exact:{}", package.result_fingerprint()),
                    || {
                        (
                            package
                                .vertices()
                                .iter()
                                .map(|vertex| vertex.position_mm.map(|value| value as f32))
                                .collect(),
                            package
                                .triangles()
                                .iter()
                                .map(|triangle| triangle.vertex_indices)
                                .collect(),
                            package
                                .triangles()
                                .iter()
                                .map(|triangle| triangle.face_role)
                                .collect(),
                        )
                    },
                )
            });
        let job = OverlayEdgeJob {
            definition_id,
            instance_path: occurrence.instance_path.clone(),
            package: Arc::clone(package),
            feature_edges,
            transform,
            projector: self.screen_projector(rect),
            section: self.section,
            forward,
        };
        let build =
            || OccurrenceOverlay::new(package, self.overlay_vertices(package, transform, rect));
        if previewed {
            let overlay = build();
            let edges = job.project(&overlay.vertices);
            return (Arc::new(overlay), Some(edges));
        }
        let key = OverlayKey {
            job: job.key(),
            result: package.result_key(),
            viewport: [rect.min.x, rect.min.y, rect.max.x, rect.max.y].map(f32::to_bits),
        };
        let overlay = self.render.occurrence_overlays.borrow_mut().get(key, build);
        let edges = self
            .render
            .projected_overlay_edges
            .borrow_mut()
            .get(job, &overlay.vertices);
        (overlay, edges)
    }
}
