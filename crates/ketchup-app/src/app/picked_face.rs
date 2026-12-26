//! A face or an edge of a solid picked in the view, read off its exact body: the outline of a
//! flat face where the model has it, and the plane it is drawn on in.
use super::flat_face::frame_along;
use crate::drawing_plane::placement_of;
use crate::planar_push_pull::element_ordinal;
use crate::*;
use ketchup_interaction::exact_projection::{
    SnapshotBoundTopologicalSelection, TopologicalPickError,
};
use ketchup_model::exact_face_outline::FaceOutline;
use ketchup_model::path_chain::PlaneAxes;

/// Why what was picked cannot be read now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum PickedBodyRefusal {
    /// The exact solid is still being evaluated.
    Pending,
    /// It is no longer there.
    Gone(TopologicalPickError),
}

impl KetchupApp {
    /// The body `pick` is of and its number there; a part may show several bodies.
    pub(crate) fn picked_body(
        &self,
        snapshot: &Snapshot,
        definition_id: DefinitionId,
        pick: &SnapshotBoundTopologicalSelection,
    ) -> Result<(Arc<ExactBodyPackage>, u32), PickedBodyRefusal> {
        let results =
            (self.topology_results_for_snapshot(snapshot)).ok_or(PickedBodyRefusal::Pending)?;
        let target = (pick.resolve_current(snapshot, results)).map_err(PickedBodyRefusal::Gone)?;
        let projection = self.exact_projection(snapshot);
        (results.get_render(snapshot, definition_id).into_iter())
            .chain(projection.render_packages(definition_id))
            .find_map(|package| {
                Some((
                    package.clone(),
                    element_ordinal(package, &target.reference)?,
                ))
            })
            .ok_or(PickedBodyRefusal::Pending)
    }
}

/// The plane of a face of the model, turned to its straight edges, and where a shape drawn in
/// it stands; it begins at a corner of the outline.
pub(crate) fn plane_of_outline(outline: &FaceOutline) -> Option<(PlaneAxes, Transform)> {
    let edges = (outline.outer.iter())
        .filter(|piece| matches!(piece, SpatialPathSegment::Line { .. }))
        .map(|piece| Vec3::from(piece.end_mm()) - Vec3::from(piece.start_mm()))
        .collect::<Vec<_>>();
    let origin = Vec3::from(outline.outer.first()?.start_mm());
    let frame = frame_along(Vec3::from(outline.normal), &edges, origin);
    let world = match placement_of(frame, origin) {
        Ok(world) => world,
        Err(error) => {
            ketchup_rejection::log!("the plane of a picked face: {error}");
            return None;
        }
    };
    let axes = PlaneAxes {
        origin_mm: frame.origin_mm,
        x_axis: frame.x_axis,
        y_axis: frame.y_axis,
    };
    Some((axes, world))
}
