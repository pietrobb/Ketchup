//! What a click says of a hole, slot or other cut no program made: one drilled or pushed into the
//! part in the window, or by a connected AI. The document tells what it is and how big; there is
//! nothing to tell what it is for. A body joined with Union is told as the part it was, see
//! `joined_bodies`.
use super::feature_card::FeatureCard;
use super::part_card::ProgramCard;
use crate::live_bridge::program_pick;
use crate::transform_operation::resolved;
use crate::*;
use ketchup_geometry::linalg::dot;
use ketchup_model::exact_brep_graph::{CutOfFace, ExactBRepGraph, FaceOrigin};
use ketchup_model::exact_product::ExactBodyPackage;
use ketchup_model::tolerance::PICK_MATCH_MM;
use ketchup_model::topology::TopologicalElementRef;
use ketchup_program::FeatureKind as CardKind;

/// How far into the part a cut goes now.
enum Reach {
    Through,
    Blind(f64),
    Unknown,
}

/// Later edits can move the mouth or the floor of a cut or take the floor away, so its depth is
/// then measured on the faces it has now.
fn reach(graph: &ExactBRepGraph, solid: &ExactBodyPackage, cut: &CutOfFace) -> Reach {
    let Some(blind) = cut.blind else {
        return Reach::Through;
    };
    if !cut.since.reshaped {
        return Reach::Blind(blind.depth_mm);
    }
    let along = |corner: &[f64; 3]| dot(*corner, blind.along);
    let same = |a: f64, b: f64| (a - b).abs() <= PICK_MATCH_MM;
    let span = |corners: &mut dyn Iterator<Item = &[f64; 3]>| {
        corners
            .map(along)
            .fold([f64::INFINITY, f64::NEG_INFINITY], |[low, high], at| {
                [low.min(at), high.max(at)]
            })
    };
    let faces = program_pick::face_samples(solid);
    let (own, others) = (faces.iter()).partition::<Vec<_>, _>(|face| {
        (graph.cut_of_face(&face.corners, PICK_MATCH_MM))
            .is_some_and(|other| other.feature_id == cut.feature_id)
    });
    let [low, high] = span(&mut own.iter().flat_map(|face| &face.corners));
    let floor = (own.iter())
        .map(|face| span(&mut face.corners.iter()))
        .find(|[low, high]| same(*low, *high));
    let Some([floor, _]) = floor else {
        let [bottom, top] = span(&mut faces.iter().flat_map(|face| &face.corners));
        return if same(low, bottom) && same(high, top) {
            Reach::Through
        } else {
            Reach::Unknown
        };
    };
    let mouth = if floor - low < high - floor {
        high
    } else {
        low
    };
    let depth = (mouth - floor).abs();
    if cut.since.finish_mm == 0.0 {
        return Reach::Blind(depth);
    }
    // What the wall ends at: the face around it, or the chamfer between the two.
    let rim = (own.iter().flat_map(|face| &face.corners))
        .filter(|corner| same(along(corner), mouth))
        .collect::<Vec<_>>();
    let beside = (others.iter())
        .filter(|face| {
            let mut level = (face.corners.iter()).filter(|corner| same(along(corner), mouth));
            level.any(|corner| {
                (rim.iter()).any(|at| (0..3).all(|axis| same(at[axis], corner[axis])))
            })
        })
        .map(|face| span(&mut face.corners.iter()))
        .collect::<Vec<_>>();
    if beside.iter().any(|[low, high]| same(*low, *high)) {
        return Reach::Blind(depth);
    }
    let further = (beside.iter().flatten())
        .map(|at| (at - floor).abs() - depth)
        .fold(0.0, f64::max);
    if !beside.is_empty() && further <= cut.since.finish_mm + PICK_MATCH_MM {
        Reach::Blind(depth + further)
    } else {
        Reach::Unknown
    }
}

impl KetchupApp {
    /// The cut or the joined body the picked face comes from. An edge is of the one beside it;
    /// where two meet, of the round cut, as a hole in the floor of a pocket. Of a part the program
    /// gave features, a joined body nothing is kept of may be one of those.
    pub(super) fn made_by_hand(
        &self,
        snapshot: &Snapshot,
        path: &InstancePath,
        reference: &TopologicalElementRef,
        has_features: bool,
    ) -> Option<FeatureCard> {
        let (solid, faces) = program_pick::picked_faces(self, snapshot, path, reference)?;
        let ExactBodyPackage::Graph(package) = solid else {
            return None;
        };
        let origins = (faces.iter())
            .filter_map(|face| package.graph.origin_of_face(&face.corners, PICK_MATCH_MM))
            .collect::<Vec<_>>();
        let feature_of = |origin: &FaceOrigin| match origin {
            FaceOrigin::Cut(cut) => cut.feature_id,
            FaceOrigin::Joined(feature_id) => *feature_id,
        };
        let the_one = |found: &[FaceOrigin]| {
            let first = *found.first()?;
            (found.iter())
                .all(|other| feature_of(other) == feature_of(&first))
                .then_some(first)
        };
        let origin = the_one(&origins).or_else(|| {
            let round = (origins.iter()).filter(
                |origin| matches!(origin, FaceOrigin::Cut(cut) if cut.diameter_mm.is_some()),
            );
            the_one(&round.copied().collect::<Vec<_>>())
        })?;
        let cut = match origin {
            FaceOrigin::Cut(cut) => cut,
            FaceOrigin::Joined(feature_id) => {
                let (body, card) = match self.joined_body(feature_id) {
                    Some(joined) => joined,
                    None if has_features => return None,
                    None => (
                        snapshot.feature(feature_id)?.name().to_owned(),
                        ProgramCard::default(),
                    ),
                };
                return Some(FeatureCard {
                    body,
                    kind: CardKind::Joined,
                    size_mm: [0.0; 3],
                    title: card.title,
                    note: card.note,
                    by_hand: true,
                });
            }
        };
        let feature = snapshot.feature(cut.feature_id)?;
        let placed = resolved(snapshot, path)?.world_transform;
        // A tool pushed through a face reaches past it, and a stretched part has other sizes.
        let is_measured = matches!(feature.kind(), FeatureKind::Pad(_))
            && !cut.since.stretched
            && placed.rigid_inverse().is_some();
        let reach = if is_measured {
            reach(&package.graph, solid, &cut)
        } else {
            Reach::Unknown
        };
        let (kind, diameter_mm, depth_mm) = match (cut.diameter_mm, reach) {
            (Some(diameter), Reach::Blind(depth)) => (CardKind::Hole, diameter, depth),
            (Some(diameter), Reach::Through) => (CardKind::ThroughHole, diameter, 0.0),
            (None, Reach::Blind(depth)) => (CardKind::Pocket, 0.0, depth),
            (None, Reach::Through) | (_, Reach::Unknown) => (CardKind::Cut, 0.0, 0.0),
        };
        Some(FeatureCard {
            body: feature.name().to_owned(),
            kind,
            size_mm: [diameter_mm, diameter_mm, depth_mm],
            title: None,
            note: None,
            by_hand: true,
        })
    }
}
