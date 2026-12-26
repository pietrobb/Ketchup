//! Assistant spatial line, arc and cubic segments in canonical model form.

use super::AssistantSpatialPathSegment;
use crate::request_invalid::{AssistantRequestInvalid, AssistantRequestProblem};
use ketchup_model::document::SpatialPathSegment;
use ketchup_model::mitred_path::{MitreRefusal, SweepPath, SweepPathRefusal};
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
    let segments = segments
        .iter()
        .map(AssistantSpatialPathSegment::canonical)
        .collect::<Vec<_>>();
    SweepPath::new(&segments, None, tolerance_mm).map_err(path_refusal)?;
    Ok(segments)
}

fn path_refusal(refusal: SweepPathRefusal) -> AssistantRequestInvalid {
    let (rule, piece) = match refusal {
        SweepPathRefusal::NoPath => (
            "its segments must have a length, follow each other without a gap and never double back",
            None,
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
    match piece {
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
