//! One mesh body's CPU overlay — the hover, selection and dimmed-context
//! feedback the GPU scene does not paint: its vertices placed and projected,
//! the face element of each triangle and its feature edges projected. It is
//! kept while the camera, the viewport and the mesh stand still, and a
//! large mesh's is worked out on another thread: worked out every frame, a
//! hovered 2.6M-triangle scan took ~2 s a frame.

use super::occurrence_overlay::{OccurrenceKey, OccurrenceOverlay, OverlayBytes};
use super::overlay_edges::{ProjectedEdge, project_feature_edges};
use super::screen_projector::{OverlayVertices, mesh_index};
use super::viewport_paint::facing;
use crate::*;
use ketchup_interaction::projection::ProjectedOccurrence;
use ketchup_model::document::Feature;

pub(crate) struct MeshOverlay {
    pub(crate) overlay: OccurrenceOverlay,
    pub(crate) edges: Arc<[ProjectedEdge]>,
    /// The mesh's feature edges, derived once for every later camera.
    feature_edges: Arc<Vec<([u32; 2], Vec<u32>)>>,
}

/// The mesh feature an overlay is worked out from. It stays the same while
/// edits leave the mesh alone, and is held, so it cannot change in place.
pub(crate) struct SameMesh(Arc<Feature>);

impl PartialEq for SameMesh {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// What one occurrence's mesh overlay is worked out from.
#[derive(PartialEq)]
pub(crate) struct MeshOverlayKey {
    definition_id: DefinitionId,
    instance_path: InstancePath,
    /// The mesh, not the whole document: an edit elsewhere kept nothing of a
    /// large mesh's overlay and worked its edges out again (review R1202ac §4).
    mesh: SameMesh,
    transform: [u64; 16],
    projector: [u64; 17],
    section: Option<SectionPlane>,
    viewport: [u32; 4],
}

impl OccurrenceKey for MeshOverlayKey {
    fn occurrence(&self) -> (DefinitionId, &InstancePath) {
        (self.definition_id, &self.instance_path)
    }
}

impl OverlayBytes for MeshOverlay {
    /// Its overlay and projected edges; the feature edges are the mesh's, shared by
    /// every camera's.
    fn bytes(&self) -> usize {
        self.overlay.bytes() + self.edges.len() * size_of::<ProjectedEdge>()
    }

    /// At most: each of a triangle's three edges, shared by two triangles, projected
    /// once for each of their elements.
    fn reckoned_bytes(triangles: usize, vertices: usize) -> usize {
        OccurrenceOverlay::reckoned_bytes(triangles, vertices)
            + 3 * triangles * size_of::<ProjectedEdge>()
    }
}

impl KetchupApp {
    /// `occurrence`'s mesh overlay placed by `transform`: `None` while another
    /// thread works a large mesh's out, or when the body holds no mesh. A
    /// mesh the CPU fills (`cpu_fill`) would vanish meanwhile, so its is
    /// worked out here.
    pub(crate) fn mesh_overlay(
        &self,
        snapshot: &Snapshot,
        occurrence: &ProjectedOccurrence,
        transform: Transform,
        (rect, forward): (Rect, Vec3),
        cpu_fill: bool,
    ) -> Option<Arc<MeshOverlay>> {
        let definition_id = occurrence.body.definition_id;
        let mesh = definition_mesh_body(snapshot, definition_id)?;
        let size = (mesh.triangles.len(), mesh.vertices_mm.len());
        let mesh_feature = Arc::clone(mesh_feature(snapshot, definition_id)?);
        let cached_edges = self
            .render
            .overlay_edge_cache
            .borrow()
            .get(&definition_id)
            .filter(|cached| {
                cached
                    .mesh
                    .as_ref()
                    .is_some_and(|mesh| Arc::ptr_eq(mesh, &mesh_feature))
            })
            .map(|cached| Arc::clone(&cached.edges));
        let projector = self.screen_projector(rect);
        let section = self.section;
        let key = MeshOverlayKey {
            definition_id,
            instance_path: occurrence.instance_path.clone(),
            mesh: SameMesh(Arc::clone(&mesh_feature)),
            transform: transform.matrix().map(f64::to_bits),
            projector: projector.bits(),
            section,
            viewport: [rect.min.x, rect.min.y, rect.max.x, rect.max.y].map(f32::to_bits),
        };
        let build = {
            let snapshot = snapshot.clone();
            let instance_path = occurrence.instance_path.clone();
            let feature_edges = cached_edges.clone();
            move || {
                // Read from this very snapshot above; were it gone, nothing shows.
                let Some(mesh) = definition_mesh_body(&snapshot, definition_id) else {
                    let vertices =
                        OverlayVertices::from_points(std::iter::empty(), transform, None);
                    return MeshOverlay {
                        overlay: OccurrenceOverlay::with_elements(vertices, Vec::new()),
                        edges: Arc::from(Vec::new()),
                        feature_edges: Arc::default(),
                    };
                };
                let feature_edges = feature_edges.unwrap_or_else(|| {
                    let positions = mesh
                        .vertices_mm
                        .iter()
                        .map(|point| point.map(|value| value as f32))
                        .collect::<Vec<_>>();
                    Arc::new(renderer::feature_edge_triangles(
                        &positions,
                        &mesh.triangles,
                        &vec![None::<u8>; mesh.triangles.len()],
                    ))
                });
                let vertices = OverlayVertices::from_points(
                    mesh.vertices_mm.iter().copied(),
                    transform,
                    section.is_none().then_some(&projector),
                );
                let normal = |index: usize| {
                    triangle_normal(
                        mesh.triangles[index].map(|vertex| vertices.world_mm[mesh_index(vertex)]),
                    )
                };
                let edges = project_feature_edges(
                    &feature_edges,
                    &vertices,
                    (&projector, section.as_ref(), forward),
                    (definition_id, &instance_path),
                    |index| face_element_from_normal(normal(mesh_index(index))),
                );
                // A sheet's triangle shows the side in view.
                let elements = (0..mesh.triangles.len())
                    .map(|index| {
                        face_element_from_normal(facing(normal(index), forward, mesh.is_sheet()).1)
                    })
                    .collect();
                MeshOverlay {
                    overlay: OccurrenceOverlay::with_elements(vertices, elements),
                    edges,
                    feature_edges,
                }
            }
        };
        let overlay =
            self.render
                .mesh_overlays
                .borrow_mut()
                .get(key, (!cpu_fill, size.0, size.1), build)?;
        if cached_edges.is_none() {
            self.render.overlay_edge_cache.borrow_mut().insert(
                definition_id,
                OverlayEdges {
                    identity: "mesh".to_owned(),
                    mesh: Some(mesh_feature),
                    edges: Arc::clone(&overlay.feature_edges),
                },
            );
        }
        Some(overlay)
    }

    /// The `copies` of Rotate's preview the GPU scene draws as one more instance of
    /// their mesh body, so no frame projects them: projected on the CPU every
    /// pointer move, a 10M-triangle copy took seconds a frame (review 2026-12-02
    /// R1202ac-MESH-1300). Without an interaction cache none: the CPU draws them.
    pub(crate) fn gpu_mesh_copies(
        &self,
        copies: &BTreeMap<InstancePath, Transform>,
        use_wgpu_scene: bool,
    ) -> BTreeMap<InstancePath, Transform> {
        if !use_wgpu_scene {
            return BTreeMap::new();
        }
        let cache = self.hover.projection_cache.borrow();
        let Some(cache) = cache.as_ref() else {
            return BTreeMap::new();
        };
        let mesh = &cache.mesh;
        copies
            .iter()
            .filter(|(path, _)| mesh.contains_occurrence(path))
            .map(|(path, transform)| (path.clone(), *transform))
            .collect()
    }

    /// The elements of `occurrence` painted without a fill or a dimmed
    /// context: the hovered and the primary-selected one. Pushing every
    /// triangle of a hovered 2.6M-triangle scan cost seconds a frame.
    pub(crate) fn painted_mesh_elements(
        &self,
        occurrence: &ProjectedOccurrence,
    ) -> Vec<&ElementId> {
        let is_target = |target: &&SelectionId| {
            target.definition_id == occurrence.body.definition_id
                && target.instance_path == occurrence.instance_path
        };
        self.painted_hover_target()
            .into_iter()
            .chain(self.selection.primary.as_ref())
            .filter(is_target)
            .map(|target| &target.element)
            .collect()
    }
}

/// The feature holding the mesh body of `definition_id`, the one
/// `definition_mesh_body` reads.
fn mesh_feature(snapshot: &Snapshot, definition_id: DefinitionId) -> Option<&Arc<Feature>> {
    snapshot
        .definition(definition_id)?
        .feature_ids()
        .iter()
        .filter_map(|feature_id| snapshot.shared_feature(*feature_id))
        .find(|feature| matches!(feature.kind(), FeatureKind::MeshBody(_)))
}
