//! What a click says of a hole, slot or other cut no program made: one drilled or pushed into the
//! part in the window, or by a connected AI. The document tells what it is and how big; there is
//! nothing to tell what it is for.
use super::feature_card::FeatureCard;
use crate::live_bridge::program_pick;
use crate::*;
use ketchup_model::exact_brep_graph::CutOfFace;
use ketchup_model::exact_product::ExactBodyPackage;
use ketchup_model::tolerance::PICK_MATCH_MM;
use ketchup_model::topology::TopologicalElementRef;
use ketchup_program::FeatureKind as CardKind;

impl KetchupApp {
    /// The cut the picked face comes from. An edge is of the one cut beside it; where two meet,
    /// of the round one, as a hole in the floor of a pocket.
    pub(super) fn cut_by_hand(
        &self,
        snapshot: &Snapshot,
        path: &InstancePath,
        reference: &TopologicalElementRef,
    ) -> Option<FeatureCard> {
        let (package, faces) = program_pick::picked_faces(self, snapshot, path, reference)?;
        let ExactBodyPackage::Graph(package) = package else {
            return None;
        };
        let cuts = (faces.iter())
            .filter_map(|face| package.graph.cut_of_face(&face.corners, PICK_MATCH_MM))
            .collect::<Vec<_>>();
        let the_one = |found: &[CutOfFace]| {
            let first = *found.first()?;
            (found.iter())
                .all(|other| other.feature_id == first.feature_id)
                .then_some(first)
        };
        let cut = the_one(&cuts).or_else(|| {
            let round = cuts.iter().filter(|cut| cut.diameter_mm.is_some());
            the_one(&round.copied().collect::<Vec<_>>())
        })?;
        let feature = snapshot.feature(cut.feature_id)?;
        let placed = snapshot.resolve_instance_path(path).ok()?.world_transform;
        // A tool pushed through a face reaches past it, and a stretched part has other sizes.
        let is_measured = matches!(feature.kind(), FeatureKind::Pad(_))
            && !cut.stretched
            && placed.rigid_inverse().is_some();
        let (kind, diameter_mm) = match (cut.diameter_mm, cut.depth_mm) {
            _ if !is_measured => (CardKind::Cut, 0.0),
            (Some(diameter), Some(_)) => (CardKind::Hole, diameter),
            (Some(diameter), None) => (CardKind::ThroughHole, diameter),
            (None, Some(_)) => (CardKind::Pocket, 0.0),
            (None, None) => (CardKind::Cut, 0.0),
        };
        Some(FeatureCard {
            body: feature.name().to_owned(),
            kind,
            size_mm: [diameter_mm, diameter_mm, cut.depth_mm.unwrap_or(0.0)],
            title: None,
            note: None,
            by_hand: true,
        })
    }
}
