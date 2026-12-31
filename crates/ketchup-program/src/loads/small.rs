//! How large a part is across a member, and a grounded part smaller across the
//! member it braces than the member is deep.

use super::Frame;
use crate::clearance::fills_its_box;
use crate::expect::Comparison;
use crate::measured::{Bound, Measured};
use crate::model::Part;
use crate::validate::{Issue, Severity};
use ketchup_geometry::linalg::{self, cross, dot};
use serde::{Deserialize, Serialize};

/// Issue kind of a member braced from a grounded part smaller than it is deep.
pub const ANCHORAGE_SMALL: &str = "anchorage_small";

/// A grounded part bracing `member` that is smaller across it than it is deep.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct SmallAnchorage {
    pub member: String,
    pub anchorage: String,
    /// Its size across the member against the depth of the member.
    pub measured: Measured,
}

impl SmallAnchorage {
    /// `part` anchoring a brace of `member`, whose frame is `frame`, where it is
    /// the smaller one.
    pub(super) fn of(part: &Part, member: &Part, frame: &Frame) -> Option<Self> {
        let measured = less_than(depth(part, frame), depth(member, frame))?;
        Some(Self {
            member: member.name.clone(),
            anchorage: part.name.clone(),
            measured: measured.bounded((!fills_its_box(part)).then_some(Bound::AtMost)),
        })
    }

    pub(super) fn issue(&self) -> Issue {
        let Self {
            member,
            anchorage,
            measured,
        } = self;
        let size = measured.value;
        let deep = measured.required.as_ref().map_or(0.0, |deep| deep.value);
        Issue {
            measured: Some(measured.clone()),
            severity: Severity::Warning,
            kind: ANCHORAGE_SMALL,
            parts: vec![member.clone(), anchorage.clone()],
            message: format!(
                "{member} is braced sideways from {anchorage}, which measured across {member} is {size} mm, less than {member} is deep ({deep} mm); the check of {member} is not verified."
            ),
            where_mm: None,
            hint: format!(
                "Brace {member} from a wall, post or frame at least {deep} mm across it, or make sure {anchorage} is anchored to hold it."
            ),
            source_lines: Vec::new(),
            subject: None,
        }
    }
}

/// `size` against `deep`, the depth of a member, in mm, where it is less. Compared as
/// told, to three decimals: no size reads as less than itself (review run 2020).
pub(super) fn less_than(size: f64, deep: f64) -> Option<Measured> {
    let [size, deep] = [size, deep].map(|mm| Measured::of(mm, "mm"));
    (size.value < deep.value).then(|| size.required(Comparison::AtLeast, deep.value))
}

/// The largest size of `part` across the axis of the member of `frame`, mm:
/// its box measured along the two directions square to the axis, so a part
/// turned to the member counts with all its sides (review 2026-11-07 P3: one
/// at 45° was measured by its height alone). A side lying nearly along the
/// axis is its length, not its depth, and is left out (r26 P3: a rod 5 900 mm
/// long turned 4.2° was 432 mm across).
pub(super) fn depth(part: &Part, frame: &Frame) -> f64 {
    const ALONG: f64 = 0.9;
    let obb = part.obb();
    let seed = if frame.axis[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let Some(across) = linalg::normalize(cross(frame.axis, seed)) else {
        return 0.0;
    };
    [across, cross(frame.axis, across)]
        .into_iter()
        .map(|direction| {
            (0..3)
                .filter(|axis| dot(obb.axes[*axis], frame.axis).abs() <= ALONG)
                .map(|axis| 2.0 * dot(obb.axes[axis], direction).abs() * obb.half[axis])
                .sum::<f64>()
        })
        .fold(0.0, f64::max)
}
