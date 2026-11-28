use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct StepXdeRejectedPart {
    pub index: u32,
    pub name: String,
    pub reason: String,
}

/// A shape a read part left out, or kept only after a repair: see
/// `ketchup_exact::RejectedShape`. For a repaired shape `reason` says what was
/// wrong and what was done.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct StepXdeRejectedShape {
    pub ordinal: u32,
    pub kind: String,
    pub source_entity: Option<u32>,
    pub reason: String,
}

impl From<&ketchup_exact::RejectedShape> for StepXdeRejectedShape {
    fn from(shape: &ketchup_exact::RejectedShape) -> Self {
        Self {
            ordinal: shape.ordinal,
            kind: shape.kind.clone(),
            source_entity: shape.source_entity,
            reason: shape.reason.clone(),
        }
    }
}
