//! Assistant spatial line, arc and cubic segments in canonical model form.

use super::AssistantSpatialPathSegment;
use crate::request_invalid::{AssistantRequestInvalid, AssistantRequestProblem};
use ketchup_model::document::SpatialPathSegment;
use ketchup_model::mitred_path::{MitreRefusal, SweepPath, SweepPathRefusal};
use ketchup_model::path_chain::without_half_turns;
use ketchup_tolerance::limits;

pub fn validated_spatial_path_segments(
    segments: &[AssistantSpatialPathSegment],
    tolerance_mm: f64,
) -> Result<Vec<SpatialPathSegment>, AssistantRequestInvalid> {
    if !(1..=limits::PATH_SEGMENTS).contains(&segments.len()) {
        return Err(AssistantRequestInvalid::invalid(
            "spatial path segment count",
        ));
    }
    let (segments, given) =
        without_half_turns(segments.iter().map(AssistantSpatialPathSegment::canonical));
    SweepPath::new(&segments, None, tolerance_mm)
        .map_err(|refusal| path_refusal(refusal, &given))?;
    Ok(segments)
}

/// `given` tells which of the segments asked for each piece of the path is of.
fn path_refusal(refusal: SweepPathRefusal, given: &[usize]) -> AssistantRequestInvalid {
    let (rule, piece) = match refusal {
        SweepPathRefusal::Count { .. } => (
            "it has too many segments; an arc of half a turn or more counts as two",
            None,
        ),
        SweepPathRefusal::NoLength { piece } => (
            "a segment needs a length, the ends of an arc must lie on one circle about its centre, and a curve must not turn back on its way",
            Some(piece),
        ),
        SweepPathRefusal::Gap { piece } => (
            "a segment must begin where the one before it ends",
            Some(piece),
        ),
        SweepPathRefusal::Length { .. } => ("it is too short or too long", None),
        SweepPathRefusal::DoublesBack { piece } => (
            "it must not double back where two segments meet; give a curve that comes back past that point in shorter pieces",
            Some(piece),
        ),
        SweepPathRefusal::Unmitred { piece, .. } => ("a sharp corner needs up", Some(piece)),
        SweepPathRefusal::Mitre(refusal) => {
            let rule = match refusal {
                MitreRefusal::Curve { .. } => {
                    "a sharp corner may only join two lines; make the arc or curve tangent where it begins and ends"
                }
                MitreRefusal::Turn { .. } => "a sharp corner turns by at most 150 degrees",
                MitreRefusal::NotFlat { .. } => {
                    "a path with a sharp corner must be flat; round its corners with arcs"
                }
                MitreRefusal::Short { .. } => "a side between two sharp corners is too short",
            };
            (rule, refusal.corner().map(|(piece, _)| piece))
        }
    };
    let refused =
        AssistantRequestInvalid::new("spatial path", AssistantRequestProblem::Violates(rule));
    match piece.and_then(|piece| given.get(piece)) {
        Some(piece) => refused.item(format!("end of segments[{piece}]")),
        None => refused,
    }
}

impl AssistantSpatialPathSegment {
    #[must_use]
    pub fn canonical(&self) -> SpatialPathSegment {
        match self {
            Self::Line { start_mm, end_mm } => SpatialPathSegment::Line {
                start_mm: *start_mm,
                end_mm: *end_mm,
            },
            Self::CircularArc {
                start_mm,
                end_mm,
                center_mm,
                normal,
                clockwise,
            } => SpatialPathSegment::CircularArc {
                start_mm: *start_mm,
                end_mm: *end_mm,
                center_mm: *center_mm,
                normal: *normal,
                clockwise: *clockwise,
            },
            Self::CubicBezier {
                start_mm,
                control_1_mm,
                control_2_mm,
                end_mm,
            } => SpatialPathSegment::CubicBezier {
                start_mm: *start_mm,
                control_1_mm: *control_1_mm,
                control_2_mm: *control_2_mm,
                end_mm: *end_mm,
            },
        }
    }
}
