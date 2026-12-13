//! Fillets and chamfers that Shaper Origin leaves out of a part: it cuts
//! straight down into a face, so a rounded or chamfered cap edge is finished
//! afterwards and only counted in the report.

use super::*;
use ketchup_model::exact_brep_graph::ExactBRepProfileFaceReference;

/// The fillets and chamfers Shaper Origin leaves out of a part, and its cuts
/// that enter through no face.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EdgeFinishes {
    pub count: usize,
    /// The largest radius or chamfer distance on the part's own edges (not
    /// on a cut's tool); infinite for a fillet of varying radius.
    pub largest_body_mm: f64,
    /// Boolean cuts by a prism tool that no operation describes, each by the
    /// tool's name: a slot milled into an edge that stays inside the part
    /// along the tool's extrusion (a slot cutter's groove with a round
    /// bottom), entering through no face. Their tools as placed, unclipped.
    pub left_out: Vec<(Option<String>, GeneralManufacturingOperation)>,
}

/// The size of `operation` if it fillets or chamfers only edges where a side
/// of `target` meets one of its two cap faces (the outline seen along the
/// extrusion stays as it is), or, by at most [`EDGE_BREAK_MM`], a corner
/// where two sides meet (the outline is cut with that corner sharp).
pub(super) fn cap_edge_finish(
    operation: &ExactBRepOperation,
    target: ExactBRepNodeId,
) -> Option<f64> {
    let ExactBRepOperation::EdgeFinish {
        target: finished,
        edges,
        profile_edges,
        amount_bits,
        fillet_radius_stations,
        ..
    } = operation
    else {
        return None;
    };
    let amount = if fillet_radius_stations.is_empty() {
        f64::from_bits(*amount_bits)
    } else {
        f64::INFINITY
    };
    let edge_break = amount <= EDGE_BREAK_MM;
    let cap = |face: &ExactBRepProfileFaceReference| {
        matches!(
            face,
            ExactBRepProfileFaceReference::Start | ExactBRepProfileFaceReference::End
        )
    };
    (*finished == target
        && edges.is_empty()
        && !profile_edges.is_empty()
        && profile_edges
            .iter()
            .all(|edge| edge_break || cap(&edge.first) != cap(&edge.second)))
    .then_some(amount)
}

/// The largest fillet or chamfer of a corner between two sides that is left
/// to finish by hand: an edge break, not a shape of the outline.
pub(super) const EDGE_BREAK_MM: f64 = 2.0;
