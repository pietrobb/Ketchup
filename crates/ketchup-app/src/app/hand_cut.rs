//! What a click says of a hole, slot or other cut no program made: one drilled or pushed into the
//! part in the window, or by a connected AI. The document tells what it is and how big; there is
//! nothing to tell what it is for. A body joined with Union is told as the part it was, see
//! `joined_bodies`.
use super::feature_card::FeatureCard;
use crate::live_bridge::program_pick;
use crate::transform_operation::resolved;
use crate::*;
use ketchup_geometry::linalg::dot;
use ketchup_model::exact_brep_graph::{CutOfFace, ExactBRepGraph, FaceOrigin};
use ketchup_model::exact_product::ExactBodyPackage;
use ketchup_model::tolerance::PICK_MATCH_MM;
use ketchup_model::topology::TopologicalElementRef;
use ketchup_program::{FaceSample, FeatureKind as CardKind};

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

/// The face moved by `placement`.
fn placed<'a>(face: &FaceSample<'a>, placement: Transform) -> FaceSample<'a> {
    FaceSample {
        corners: (face.corners.iter())
            .map(|corner| placement.transform_point(*corner))
            .collect(),
        point: placement.transform_point(face.point),
        normal: placement.transform_vector(face.normal),
        label: None,
    }
}

impl KetchupApp {
    /// The cut or the joined body the picked face comes from. An edge is of the one beside it;
    /// where two meet, of the round cut, as a hole in the floor of a pocket. A joined body is told
    /// as the part it was, with the features the program gave that. Of a part the program gave
    /// features, a joined body nothing is kept of may be one of those. A face that bodies ending
    /// flush share is of the one at `point`, where it was clicked.
    pub(super) fn made_by_hand(
        &self,
        snapshot: &Snapshot,
        path: &InstancePath,
        reference: &TopologicalElementRef,
        point: Option<[f64; 3]>,
        has_features: bool,
    ) -> Option<FeatureCard> {
        let (solid, faces) = program_pick::picked_faces(self, snapshot, path, reference)?;
        let ExactBodyPackage::Graph(package) = solid else {
            return None;
        };
        let clicked = point.filter(|_| faces.len() == 1);
        let made = (faces.iter())
            .filter_map(|face| {
                let whole = package.graph.origin_of_face(&face.corners, PICK_MATCH_MM);
                let origin = match clicked {
                    Some(point) if whole.as_ref().is_none_or(|whole| whole.cut.is_none()) => {
                        (package.graph)
                            .origin_at(&face.corners, point, PICK_MATCH_MM)
                            .or(whole)
                    }
                    _ => whole,
                }?;
                let feature_id = match (&origin.cut, origin.joined.last()) {
                    (Some(cut), _) => cut.feature_id,
                    (None, Some(with)) => with.feature_id,
                    (None, None) => return None,
                };
                Some((face, origin, feature_id))
            })
            .collect::<Vec<_>>();
        let bodies = self.joined_bodies();
        // The part joined by hand that a face came with, the innermost of them.
        let came_with = |origin: &FaceOrigin| {
            (origin.joined.iter().rev()).find_map(|with| {
                let body = bodies.iter().find(|body| body.feature == with.feature_id)?;
                Some((body, with.placed_back))
            })
        };
        let of_part = |origin: &FaceOrigin| came_with(origin).map(|(body, _)| body.feature);
        let one_part = (made.first())
            .and_then(|(_, first, _)| of_part(first))
            .filter(|part| (made.iter()).all(|(_, other, _)| of_part(other) == Some(*part)));
        let the_one = |found: &[&(&FaceSample<'_>, FaceOrigin, FeatureId)]| {
            let first = found.first()?.2;
            (found.iter())
                .all(|other| other.2 == first)
                .then_some(first)
        };
        let all = made.iter().collect::<Vec<_>>();
        let one = the_one(&all).or_else(|| {
            let is_round = |cut: &CutOfFace| cut.diameter_mm.is_some();
            let round =
                (made.iter()).filter(|(_, origin, _)| origin.cut.as_ref().is_some_and(is_round));
            the_one(&round.collect::<Vec<_>>())
        });
        let told = (made.iter())
            .filter(|(_, _, feature_id)| one_part.is_some() || one == Some(*feature_id))
            .collect::<Vec<_>>();
        let origin = &told.first()?.1;
        let joined = came_with(origin);
        if let Some((body, placed_back)) = joined {
            let sides = (told.iter())
                .map(|(face, ..)| placed(face, placed_back))
                .collect::<Vec<_>>();
            let point = point.map(|point| placed_back.transform_point(point));
            match self.feature_of_joined_body(body, &sides, point) {
                Some(Some(card)) => return Some(card),
                Some(None) => return Some(self.joined_body_card(body)),
                None => {}
            }
        }
        // Where two features of a joined part meet, it is of the part.
        let cut = match (one.and(origin.cut), joined) {
            (Some(cut), _) => cut,
            (None, Some((body, _))) => return Some(self.joined_body_card(body)),
            (None, None) if has_features => return None,
            (None, None) => {
                return Some(FeatureCard {
                    body: snapshot.feature(one?)?.name().to_owned(),
                    kind: CardKind::Joined,
                    size_mm: [0.0; 3],
                    title: None,
                    note: None,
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
