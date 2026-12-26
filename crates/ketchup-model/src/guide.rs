//! Construction guides: endless dashed lines and points the user sets out to draw and
//! move by (R1223og-SN-G2). A guide is no part and belongs to none: it stays where it was
//! put, in world millimetres, and is in no export, bill of materials, takeoff or check.

use crate::tolerance::{APPROXIMATION, DEFAULT_LINEAR_TOLERANCE_MM, MAX_COORDINATE_MM, ROUNDING};
use ketchup_geometry::linalg::{cross, distance, length, normalize, sub};
use std::fmt;

/// The most guides of one document: more are in the way of what is drawn.
pub const MAX_GUIDES: usize = 1_000;

/// Whether a document has no guides, so its file leaves the field out.
pub(crate) fn none(guides: &std::sync::Arc<Vec<Guide>>) -> bool {
    guides.is_empty()
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Guide {
    /// An endless line through `through_mm` along the unit vector `along`.
    Line {
        through_mm: [f64; 3],
        along: [f64; 3],
    },
    Point {
        at_mm: [f64; 3],
    },
}

impl Guide {
    /// The line through `through_mm` along `along`, which may have any length but zero.
    #[must_use]
    pub fn line(through_mm: [f64; 3], along: [f64; 3]) -> Option<Self> {
        let along = normalize(along)?;
        let guide = Self::Line { through_mm, along };
        guide.problem().is_none().then_some(guide)
    }

    /// Whether both draw the same line or point: a line drawn the other way round or
    /// through another of its points is the same one.
    #[must_use]
    pub fn same_place(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Line { through_mm, along },
                Self::Line {
                    through_mm: other_through,
                    along: other_along,
                },
            ) => {
                length(cross(*along, *other_along)) <= APPROXIMATION
                    && length(cross(sub(*other_through, *through_mm), *along))
                        <= DEFAULT_LINEAR_TOLERANCE_MM
            }
            (Self::Point { at_mm }, Self::Point { at_mm: other }) => {
                distance(*at_mm, *other) <= DEFAULT_LINEAR_TOLERANCE_MM
            }
            _ => false,
        }
    }

    fn problem(&self) -> Option<GuideProblem> {
        let (Self::Line {
            through_mm: point, ..
        }
        | Self::Point { at_mm: point }) = self;
        if point.iter().any(|value| !value.is_finite()) {
            return Some(GuideProblem::NotFinite);
        }
        if point.iter().any(|value| value.abs() > MAX_COORDINATE_MM) {
            return Some(GuideProblem::OutOfRange);
        }
        match self {
            Self::Line { along, .. } => {
                let unit = (length(*along) - 1.0).abs() <= ROUNDING;
                (!unit).then_some(GuideProblem::NoDirection)
            }
            Self::Point { .. } => None,
        }
    }
}

/// Why a document cannot hold a guide.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuideProblem {
    NotFinite,
    OutOfRange,
    /// The direction of a line is no unit vector.
    NoDirection,
    TooMany,
}

impl fmt::Display for GuideProblem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFinite => {
                formatter.write_str("is at no finite point; give it one of finite numbers")
            }
            Self::OutOfRange => write!(
                formatter,
                "lies outside the model; keep its coordinates within ±{MAX_COORDINATE_MM} mm"
            ),
            Self::NoDirection => {
                formatter.write_str("runs in no direction; give it a unit vector to run along")
            }
            Self::TooMany => write!(
                formatter,
                "is one too many: a document holds at most {MAX_GUIDES}; delete those no longer needed"
            ),
        }
    }
}

/// The first of `guides` a document cannot hold, by its place in the list.
#[must_use]
pub fn first_problem(guides: &[Guide]) -> Option<(usize, GuideProblem)> {
    if guides.len() > MAX_GUIDES {
        return Some((MAX_GUIDES, GuideProblem::TooMany));
    }
    guides
        .iter()
        .enumerate()
        .find_map(|(index, guide)| guide.problem().map(|problem| (index, problem)))
}
