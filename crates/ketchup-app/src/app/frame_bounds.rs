//! The boxes around what is shown: what framing the view takes, and where parts stand.

use crate::*;
use ketchup_model::underlay::loose_dimensions::MeasuredEnd;
use std::cell::OnceCell;

/// What was worked out once of the shown boxes, kept with the interaction projection.
#[derive(Default)]
pub(crate) struct FrameCache {
    all: OnceCell<Vec<(Vec3, Vec3)>>,
    /// The loose ends of the dimensions of the drawings ([`KetchupApp::loose_dimension_ends`]).
    pub(crate) loose_dimensions: OnceCell<Arc<Vec<MeasuredEnd>>>,
}

impl KetchupApp {
    /// The world box of every shown part and drawing, as its origin and size.
    pub(crate) fn active_frame_bounds(&self) -> Vec<(Vec3, Vec3)> {
        let snapshot = self.document.current();
        self.refresh_interaction_projection_cache(&snapshot);
        if let Some(bounds) =
            (self.hover.projection_cache.borrow().as_ref()).and_then(|cache| cache.frame.all.get())
        {
            return bounds.clone();
        }
        let mut bounds = self.shown_part_bounds(&snapshot);
        bounds.extend(self.shown_underlay_bounds(&snapshot));
        if let Some(cache) = self.hover.projection_cache.borrow().as_ref() {
            cache.frame.all.get_or_init(|| bounds.clone());
        }
        bounds
    }

    /// The world box of every shown part, as its origin and size.
    pub(crate) fn shown_part_bounds(&self, snapshot: &Snapshot) -> Vec<(Vec3, Vec3)> {
        let mut bounds = self
            .active_boxes()
            .into_iter()
            .map(|item| (item.origin_mm, item.size_mm))
            .collect::<Vec<_>>();
        for occurrence in self.active_scene_query() {
            let Some(definition) = snapshot.definition(occurrence.definition_id) else {
                continue;
            };
            let matrix = occurrence.transform.matrix();
            let mut mesh_vertices = definition
                .feature_ids()
                .iter()
                .filter_map(|feature_id| snapshot.feature(*feature_id))
                .filter_map(|feature| match feature.kind() {
                    FeatureKind::MeshBody(mesh) => Some(mesh.vertices_mm.iter()),
                    _ => None,
                })
                .flatten()
                .map(|vertex| {
                    Vec3::new(
                        matrix[0] * vertex[0]
                            + matrix[1] * vertex[1]
                            + matrix[2] * vertex[2]
                            + matrix[3],
                        matrix[4] * vertex[0]
                            + matrix[5] * vertex[1]
                            + matrix[6] * vertex[2]
                            + matrix[7],
                        matrix[8] * vertex[0]
                            + matrix[9] * vertex[1]
                            + matrix[10] * vertex[2]
                            + matrix[11],
                    )
                });
            let Some(first) = mesh_vertices.next() else {
                continue;
            };
            let (minimum, maximum) =
                mesh_vertices.fold((first, first), |(minimum, maximum), point| {
                    (
                        Vec3::new(
                            minimum.x.min(point.x),
                            minimum.y.min(point.y),
                            minimum.z.min(point.z),
                        ),
                        Vec3::new(
                            maximum.x.max(point.x),
                            maximum.y.max(point.y),
                            maximum.z.max(point.z),
                        ),
                    )
                });
            bounds.push((minimum, maximum - minimum));
        }
        bounds
    }
}
