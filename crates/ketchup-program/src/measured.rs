//! What a check measured and what it asks for, as numbers beside the sentence
//! of its issue: a reader compares them, also before and after an edit, without
//! taking the sentence apart (review run 2012).

use crate::expect::Comparison;
use serde::{Deserialize, Serialize};

/// How the value bounds the true one, where only the boxes of the parts or the
/// thickness of the body were read.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Bound {
    AtLeast,
    AtMost,
}

/// What the measured value has to be, in its unit.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Required {
    pub comparison: Comparison,
    pub value: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tolerance: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Measured {
    pub value: f64,
    pub unit: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bound: Option<Bound>,
    /// None where no limit in the same unit goes with it: solids that overlap.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required: Option<Required>,
}

/// Three decimals, as in the messages; `+ 0.0` folds `-0.0` into `0.0`.
fn round(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0 + 0.0
}

impl Measured {
    #[must_use]
    pub fn of(value: f64, unit: &str) -> Self {
        Self {
            value: round(value),
            unit: unit.to_owned(),
            bound: None,
            required: None,
        }
    }

    #[must_use]
    pub fn bounded(mut self, bound: Option<Bound>) -> Self {
        self.bound = bound;
        self
    }

    #[must_use]
    pub fn required(mut self, comparison: Comparison, value: f64) -> Self {
        self.required = Some(Required {
            comparison,
            value: round(value),
            tolerance: None,
        });
        self
    }

    /// The tolerance of what is required.
    #[must_use]
    pub fn within(mut self, tolerance: f64) -> Self {
        if let Some(required) = &mut self.required {
            required.tolerance = Some(round(tolerance));
        }
        self
    }
}
