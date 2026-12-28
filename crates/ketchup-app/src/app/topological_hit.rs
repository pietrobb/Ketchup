//! The exact face or edge under the pointer and, on a face, the place on it.

use crate::*;

impl KetchupApp {
    pub(crate) fn topological_selection_at_screen(
        &self,
        pointer: Pos2,
        rect: Rect,
        selection: &SelectionId,
    ) -> Option<SnapshotBoundTopologicalSelection> {
        self.topological_hit_at_screen(pointer, rect, selection)
            .map(|(picked, _)| picked)
    }

    /// [`Self::topological_selection_at_screen`] and, on a face, where it was hit in the frame
    /// of its part.
    pub(crate) fn topological_hit_at_screen(
        &self,
        pointer: Pos2,
        rect: Rect,
        selection: &SelectionId,
    ) -> Option<(SnapshotBoundTopologicalSelection, Option<[f64; 3]>)> {
        let ray = self.view_ray(pointer, rect)?;
        let snapshot = self.document.current();
        let topology_results = self.topology_results_for_snapshot(&snapshot)?;
        let projection = ExactInteractionProjection::from_snapshot(&snapshot, topology_results);
        if let ElementId::TopologicalEdge {
            feature_id,
            ordinal,
        } = selection.element
        {
            return projection
                .topological_pick_current(
                    &snapshot,
                    topology_results,
                    &TopologicalPickLocator {
                        instance_path: selection.instance_path.clone(),
                        producer_feature_id: feature_id,
                        kind: TopologicalElementKind::Edge,
                        ordinal,
                    },
                )
                .ok()
                .map(|edge| (edge, None));
        }
        let hit = projection
            .exact_surface_picks(ray)
            .into_iter()
            .find(|hit| {
                let element = self.exact_hit_element(hit);
                hit.definition_id == selection.definition_id
                    && hit.instance_path == selection.instance_path
                    && (!matches!(
                        selection.element,
                        ElementId::Face { .. } | ElementId::TopologicalFace(_)
                    ) || element.as_ref() == Some(&selection.element))
            })?;
        match selection.element {
            ElementId::Face { .. } | ElementId::TopologicalFace(_) => {
                let face = hit.topological_target?;
                let point = match snapshot.resolve_instance_path(&hit.instance_path) {
                    Ok(placed) => inverse_transform_point(placed.world_transform, hit.position_mm),
                    Err(error) => {
                        ketchup_rejection::log!("A clicked face has no place in its part: {error}");
                        None
                    }
                };
                Some((face, point.map(Vec3::to_array)))
            }
            ElementId::Edge(ordinal) | ElementId::EdgeMidpoint(ordinal) => {
                let producer_feature_id = topology_results
                    .get_render(&snapshot, selection.definition_id)?
                    .producer_feature_id();
                projection
                    .topological_pick_current(
                        &snapshot,
                        topology_results,
                        &TopologicalPickLocator {
                            instance_path: selection.instance_path.clone(),
                            producer_feature_id,
                            kind: TopologicalElementKind::Edge,
                            ordinal,
                        },
                    )
                    .ok()
                    .map(|edge| (edge, None))
            }
            _ => None,
        }
    }
}
