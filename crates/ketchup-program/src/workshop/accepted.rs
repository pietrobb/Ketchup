//! Deviations from a workshop's limits that the program states as meant
//! (`accept_limit()`), as `expect_gap()` states a gap. One names the part, the
//! operations, the kind and the value it is accepted down (or up) to, so every
//! other finding, and this one once it gets worse, is still reported. What was
//! accepted is listed, never silent (review run 1730).

use super::{
    CUTTER_TOO_WIDE, DRILL_MISSING, INNER_CORNER_TOO_TIGHT, TOOL_TOO_SHORT, WALL_TOO_THIN, shop_of,
    text,
};
use crate::expect::Comparison;
use crate::measured::{Bound, Measured};
use crate::model::ProgramModel;
use crate::opposing_holes::WALL_TOO_THIN as OPPOSING_WALL_TOO_THIN;
use crate::validate::{HOLE_WALL_TOO_THIN, Issue, Severity};
use ketchup_model::tolerance::CONTACT_FIT_MM;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// An `accept_limit()` that no finding matches any more.
pub const ACCEPTED_LIMIT_UNUSED: &str = "accepted_limit_unused";

/// The kinds a deviation can be accepted for.
pub(crate) const KINDS: [&str; 7] = [
    DRILL_MISSING,
    TOOL_TOO_SHORT,
    CUTTER_TOO_WIDE,
    INNER_CORNER_TOO_TIGHT,
    WALL_TOO_THIN,
    HOLE_WALL_TOO_THIN,
    OPPOSING_WALL_TOO_THIN,
];

/// Where a thin wall of one operation stands.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WallSide {
    Beside,
    Under,
}

impl WallSide {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Beside => "beside",
            Self::Under => "under",
        }
    }
}

/// One deviation the program accepts.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct AcceptedLimit {
    pub part: String,
    /// The operation, or the two a wall stands between.
    pub operations: BTreeSet<String>,
    pub kind: String,
    /// Of a `wall_too_thin` at one operation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side: Option<WallSide>,
    /// Of a `wall_too_thin` the face of the part it ends at, or the two sides it
    /// stands between; without it the thinnest is meant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face: Option<String>,
    /// The worst measured value that is still accepted.
    pub value_mm: f64,
    pub reason: String,
}

/// The value found against the limit of a finding of `kind`: how deep and how
/// round it is at most, how thick or wide at least.
fn against_limit(
    kind: &str,
    (measured_mm, bound): (f64, Option<Bound>),
    limit_mm: Option<f64>,
) -> Measured {
    let measured = Measured::of(measured_mm, "mm").bounded(bound);
    let comparison = match kind {
        TOOL_TOO_SHORT | INNER_CORNER_TOO_TIGHT => Comparison::AtMost,
        _ => Comparison::AtLeast,
    };
    match limit_mm {
        Some(limit) => measured.required(comparison, limit),
        None => measured,
    }
}

/// An accepted deviation as it was found.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct LimitAccepted {
    #[serde(flatten)]
    pub accepted: AcceptedLimit,
    /// The same part in instances of its component.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub also_in: BTreeSet<String>,
    pub measured_mm: f64,
    /// Which way the true value may be off, where it was not measured whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bound: Option<Bound>,
    /// The face the accepted wall ends at or the sides it stands between, where the declaration names none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wall_to: Option<String>,
    /// What the workshop keeps or reaches; a missing drill has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit_mm: Option<f64>,
    /// The tool taken for the one the workshop lacks: with it, not with a
    /// declared one, the depth and the inner corners were checked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assumes: Option<String>,
}

impl LimitAccepted {
    /// Whether it is what `told`, an issue of `part`, tells of.
    pub(crate) fn is_of(&self, told: &Issue, part: &str) -> bool {
        let one = &self.accepted;
        let operations: Vec<&str> = one.operations.iter().map(String::as_str).collect();
        let place = place(&operations, one.side);
        let face = one.face.as_deref().or(self.wall_to.as_deref());
        one.kind == told.kind
            && (one.part == part || self.also_in.contains(part))
            && (told.subject.as_ref()).is_some_and(|subject| {
                *subject == place.clone() + &to_face(face)
                    // Like findings of several operations are one issue.
                    || subject.split(", ").any(|name| name == place)
            })
    }

    pub(crate) fn measured(&self) -> Measured {
        against_limit(
            &self.accepted.kind,
            (self.measured_mm, self.bound),
            self.limit_mm,
        )
    }

    /// What was accepted, in place of the issue it leaves out.
    pub(crate) fn told(&self) -> String {
        let limit = (self.limit_mm).map_or_else(String::new, |limit| {
            format!(" against the limit of {} mm", text(limit))
        });
        format!(
            "accepted, not put right: accept_limit() takes {} mm{limit} as meant ({})",
            text(self.measured_mm),
            self.accepted.reason
        )
    }
}

/// A limit missed at an operation, or between two.
#[derive(Clone)]
pub(crate) struct Miss {
    pub kind: &'static str,
    pub operations: Vec<String>,
    pub side: Option<WallSide>,
    /// What a wall ends at or stands between; none between two holes.
    pub face: Option<String>,
    pub measured_mm: f64,
    pub bound: Option<Bound>,
    pub limit_mm: Option<f64>,
    pub assumes: Option<String>,
}

fn to_face(face: Option<&str>) -> String {
    face.map_or_else(String::new, |face| format!(" to {face}"))
}

/// The `operations`, which are in order, and the side of them.
fn place(operations: &[&str], side: Option<WallSide>) -> String {
    let side = side.map_or_else(String::new, |side| format!(" {}", side.name()));
    operations.join(" and ") + &side
}

impl Miss {
    /// The operations, the side and the face it is at, whatever was measured
    /// there.
    pub fn subject(&self) -> String {
        self.place() + &to_face(self.face.as_deref())
    }

    pub fn measured(&self) -> Measured {
        against_limit(self.kind, (self.measured_mm, self.bound), self.limit_mm)
    }

    /// The operations and the side it is at.
    pub fn place(&self) -> String {
        let mut operations: Vec<&str> = self.operations.iter().map(String::as_str).collect();
        operations.sort_unstable();
        place(&operations, self.side)
    }

    /// The declaration that accepts this one, for its hint.
    pub fn offer(&self, part: &str) -> String {
        let operations = match self.operations.as_slice() {
            [one] => format!("{one:?}"),
            more => format!("{more:?}"),
        };
        let side = (self.side).map_or_else(String::new, |side| format!(", side={:?}", side.name()));
        let face = (self.face.as_ref()).map_or_else(String::new, |face| format!(", face={face:?}"));
        format!(
            " If it is meant, state it with accept_limit({part:?}, {operations}, kind={:?}{side}{face}, value={}, reason=…).",
            self.kind,
            text(self.measured_mm)
        )
    }
}

/// How much worse `measured` is than `accepted`, in mm; a hole of another
/// diameter is not the accepted one either way.
fn excess(kind: &str, measured: f64, accepted: f64) -> f64 {
    match kind {
        DRILL_MISSING => (measured - accepted).abs(),
        TOOL_TOO_SHORT | INNER_CORNER_TOO_TIGHT => measured - accepted,
        _ => accepted - measured,
    }
}

/// What the checks found of one declaration.
#[derive(Clone, Default)]
struct Seen {
    matched: bool,
    /// The worst accepted.
    worst: Option<Miss>,
    also_in: BTreeSet<String>,
}

/// The accepted deviations of a program, and which of them the checks met.
pub(crate) struct Exceptions<'a> {
    accepted: &'a [AcceptedLimit],
    seen: Vec<Seen>,
    /// The parts of instances, which are made as their component's are, by the
    /// name of the part they repeat.
    repeated: BTreeMap<String, &'a str>,
}

impl<'a> Exceptions<'a> {
    pub fn of(model: &'a ProgramModel) -> Self {
        let accepted = &model.accepted_limits;
        let repeated = (model.instances.iter().filter(|_| !accepted.is_empty()))
            .flat_map(|instance| {
                (model.components.iter())
                    .filter(|component| component.name == instance.component)
                    .flat_map(|component| &component.parts)
                    .map(|part| {
                        (
                            format!("{}/{}", instance.name, part.name),
                            part.name.as_str(),
                        )
                    })
            })
            .collect();
        Self {
            accepted,
            seen: vec![Seen::default(); accepted.len()],
            repeated,
        }
    }

    /// Whether `part` is the part `named`, or repeats it in an instance.
    fn is(repeated: &BTreeMap<String, &str>, part: &str, named: &str) -> bool {
        std::iter::successors(Some(part), |name| repeated.get(*name).copied())
            .any(|name| name == named)
    }

    pub fn names(&self, part: &str) -> bool {
        (self.accepted.iter()).any(|one| Self::is(&self.repeated, part, &one.part))
    }

    /// Whether `one` is about `miss` in `part`, at whatever face.
    fn about(
        repeated: &BTreeMap<String, &str>,
        one: &AcceptedLimit,
        part: &str,
        miss: &Miss,
    ) -> bool {
        one.kind == miss.kind
            && one.side == miss.side
            && one.operations.len() == miss.operations.len()
            && (miss.operations.iter()).all(|name| one.operations.contains(name))
            && Self::is(repeated, part, &one.part)
    }

    /// Whether a declaration names the face `miss` is at.
    pub fn names_face(&self, part: &str, miss: &Miss) -> bool {
        (self.accepted.iter())
            .any(|one| one.face == miss.face && Self::about(&self.repeated, one, part, miss))
    }

    /// `None` when the program accepts `miss` in `part` by a declaration for
    /// `face`; else what its message adds: the value that was accepted, when it
    /// is worse than that.
    pub fn missed(&mut self, part: &str, miss: &Miss, face: Option<&str>) -> Option<String> {
        let matching = self.accepted.iter().zip(&mut self.seen).find(|(one, _)| {
            one.face.as_deref() == face && Self::about(&self.repeated, one, part, miss)
        });
        let Some((one, seen)) = matching else {
            return Some(String::new());
        };
        seen.matched = true;
        let over = |measured: f64| excess(miss.kind, measured, one.value_mm);
        if over(miss.measured_mm) > CONTACT_FIT_MM {
            return Some(format!("; {} mm was accepted", text(one.value_mm)));
        }
        if (seen.worst.as_ref())
            .is_none_or(|worst| over(miss.measured_mm) > over(worst.measured_mm))
        {
            seen.worst = Some(miss.clone());
        }
        if one.part != part {
            seen.also_in.insert(part.to_owned());
        }
        None
    }

    /// What was accepted, with the measured value and the limit.
    pub fn found(self) -> Vec<LimitAccepted> {
        let round = |value: f64| (value * 1000.0).round() / 1000.0;
        (self.accepted.iter().zip(self.seen))
            .filter_map(|(one, seen)| {
                let worst = seen.worst?;
                Some(LimitAccepted {
                    accepted: one.clone(),
                    also_in: seen.also_in,
                    wall_to: worst.face.filter(|_| one.face.is_none()),
                    measured_mm: round(worst.measured_mm),
                    bound: worst.bound,
                    limit_mm: worst.limit_mm.map(round),
                    assumes: worst.assumes,
                })
            })
            .collect()
    }

    /// A warning for each declaration that matched nothing in a checked part.
    pub fn unused(&self, model: &ProgramModel, issues: &mut Vec<Issue>) {
        for (one, _) in (self.accepted.iter().zip(&self.seen)).filter(|(_, seen)| !seen.matched) {
            let checked = model.part(&one.part).is_some_and(|part| {
                part.made()
                    && model.in_production(part)
                    && (shop_of(model, part).is_some()
                        || [HOLE_WALL_TOO_THIN, OPPOSING_WALL_TOO_THIN]
                            .contains(&one.kind.as_str()))
            });
            if !checked {
                continue;
            }
            let operations = one
                .operations
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(" and ");
            let side = (one.side).map_or_else(String::new, |side| format!(" {} it", side.name()))
                + &to_face(one.face.as_deref());
            issues.push(Issue {
                measured: None,
                source_lines: Vec::new(),
                subject: None,
                severity: Severity::Warning,
                kind: ACCEPTED_LIMIT_UNUSED,
                parts: vec![one.part.clone()],
                message: format!(
                    "accept_limit() of {} mm for {operations} in {} accepts nothing: no {}{side} was found there",
                    text(one.value_mm),
                    one.part,
                    one.kind
                ),
                where_mm: None,
                hint: "Remove it when the part keeps the limit now; else correct the operations, kind, side or face to those the warning names."
                    .to_owned(),
            });
        }
    }
}
