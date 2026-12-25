//! Declared intent: conditions a program states about its own geometry
//! ("the back is flush with the seat", "3 mm between the doors"). Each is a
//! comparison of a sum of generic measurements on the final model, so the
//! library states new kinds of intent without Rust changes. A condition that
//! does not hold is an error with the measured and required numbers; one that
//! what was measured does not settle is unverified, neither met nor failed.

use crate::certain_overlap::{certain_overlap_mm3, facing_mm2};
use crate::contact::contact;
use crate::exact::{ExactShapes, box_is_solid};
use crate::frame;
use crate::model::{Part, ProgramModel};
use crate::relations::polygon_area;
use crate::validate::{Issue, Severity};
use ketchup_model::tolerance::CONTACT_FIT_MM;
use serde::{Deserialize, Serialize};

/// A stated condition the measurements at hand do not settle.
pub const EXPECTATION_UNVERIFIED: &str = "expectation_unverified";

/// A world direction, fixed or following a face of a part wherever the part
/// ends up.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    World([f64; 3]),
    Face { part: String, face: String },
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(tag = "measure", rename_all = "snake_case")]
pub enum Measure {
    /// How far `part` reaches along `direction` (see `reach()`).
    Reach { part: String, direction: Direction },
    /// Clearance between the parts; negative: how deep they overlap.
    Distance { a: String, b: String },
    /// Area over which the parts touch face to face (only through `face` of
    /// `a` when given).
    ContactArea {
        a: String,
        b: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        face: Option<String>,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub enum Comparison {
    #[serde(rename = "==")]
    Equal,
    #[serde(rename = "<=")]
    AtMost,
    #[serde(rename = ">=")]
    AtLeast,
    #[serde(rename = ">")]
    Above,
}

impl Comparison {
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "==" => Some(Self::Equal),
            "<=" => Some(Self::AtMost),
            ">=" => Some(Self::AtLeast),
            ">" => Some(Self::Above),
            _ => None,
        }
    }

    const fn symbol(self) -> &'static str {
        match self {
            Self::Equal => "==",
            Self::AtMost => "<=",
            Self::AtLeast => ">=",
            Self::Above => ">",
        }
    }

    fn holds(self, measured: f64, required: f64, tolerance: f64) -> bool {
        match self {
            Self::Equal => (measured - required).abs() <= tolerance,
            Self::AtMost => measured <= required + tolerance,
            Self::AtLeast => measured >= required - tolerance,
            Self::Above => measured > required + tolerance,
        }
    }

    /// Whether every value `known` allows holds, or none does; `None` when
    /// some would and some would not.
    fn settled(self, known: Known, required: f64, tolerance: f64) -> Option<bool> {
        let low = self.holds(known.low, required, tolerance);
        let high = self.holds(known.high, required, tolerance);
        let (met, failed) = match self {
            Self::Equal => (
                low && high,
                (known.low > required && !low) || (known.high < required && !high),
            ),
            Self::AtMost => (high, !low),
            Self::AtLeast | Self::Above => (low, !high),
        };
        (met || failed).then_some(met)
    }
}

/// The values a measure can have: one when it was measured, a range when only
/// the boxes of shaped solids are known.
#[derive(Clone, Copy, Debug)]
struct Known {
    low: f64,
    high: f64,
}

impl Known {
    const fn exactly(value: f64) -> Self {
        Self {
            low: value,
            high: value,
        }
    }

    const fn at_least(low: f64) -> Self {
        Self {
            low,
            high: f64::INFINITY,
        }
    }

    fn plus(self, coefficient: f64, term: Self) -> Self {
        if coefficient == 0.0 {
            return self;
        }
        let (a, b) = (coefficient * term.low, coefficient * term.high);
        Self {
            low: self.low + a.min(b),
            high: self.high + a.max(b),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Expectation {
    pub name: String,
    /// `Σ coefficient · measure`.
    pub terms: Vec<(f64, Measure)>,
    pub comparison: Comparison,
    pub value: f64,
    pub tolerance: f64,
    /// Unit of the measured sum, for the message ("mm", "mm²").
    pub unit: String,
    pub parts: Vec<String>,
    pub hint: String,
}

fn find<'m>(model: &'m ProgramModel, name: &str) -> Option<&'m Part> {
    model.part(name).or_else(|| model.tool(name))
}

fn direction(model: &ProgramModel, direction: &Direction) -> Option<[f64; 3]> {
    match direction {
        Direction::World(vector) => frame::normalized(*vector),
        Direction::Face { part, face } => {
            let part = find(model, part)?;
            Some(part.world_face(&part.face_frame(face).ok()?).normal)
        }
    }
}

fn shaped(a: &Part, b: &Part) -> bool {
    !box_is_solid(a) || !box_is_solid(b)
}

/// The volume the solids of a shaped pair share, and whether it was measured
/// or is the least their boxes prove; `None` when they are not known to
/// overlap.
fn shared_mm3(exact: &ExactShapes, a: &Part, b: &Part) -> Option<(f64, bool)> {
    if !shaped(a, b) {
        return None;
    }
    match exact.decides(a, b) {
        Some(pair) => pair.penetrating().then_some((pair.common_volume_mm3, true)),
        None => certain_overlap_mm3(a, b).map(|volume| (volume, false)),
    }
}

fn measure(model: &ProgramModel, exact: &ExactShapes, measure: &Measure) -> Option<Known> {
    Some(match measure {
        Measure::Reach { part, direction: d } => {
            Known::exactly(find(model, part)?.reach(direction(model, d)?))
        }
        Measure::Distance { a, b } => {
            let (a, b) = (find(model, a)?, find(model, b)?);
            let (box_a, box_b) = (a.obb(), b.obb());
            let separation = box_a.separation(&box_b);
            let boxes = if separation > CONTACT_FIT_MM {
                box_a.distance(&box_b)
            } else {
                separation.min(0.0)
            };
            // How deep solids overlap is not measured: the boxes' depth only
            // decides, and `check` names the shared volume instead.
            if !shaped(a, b) || shared_mm3(exact, a, b).is_some() {
                return Some(Known::exactly(boxes));
            }
            // Solids lie within their boxes: no nearer, perhaps further apart.
            match exact.decides(a, b) {
                Some(pair) => pair.gap_mm().map_or_else(
                    || Known::at_least(boxes.max(CONTACT_FIT_MM)),
                    Known::exactly,
                ),
                None if facing_mm2(a, b).is_some() => Known::exactly(boxes),
                None => Known::at_least(boxes),
            }
        }
        Measure::ContactArea { a, b, face } => {
            let (a, b) = (find(model, a)?, find(model, b)?);
            let patch = contact(a, b);
            let on_face = face
                .as_ref()
                .is_none_or(|face| patch.as_ref().is_some_and(|p| &p.face_a == face));
            if shaped(a, b)
                && exact.decides(a, b).is_none()
                && a.obb().separation(&b.obb()) <= CONTACT_FIT_MM
            {
                let least = facing_mm2(a, b).filter(|_| on_face);
                return Some(Known::at_least(least.unwrap_or(0.0)));
            }
            Known::exactly(match (exact.decides(a, b), patch) {
                (Some(pair), _) if on_face => pair.contact_area_mm2,
                (Some(_), _) => 0.0,
                (None, Some(patch)) if on_face => polygon_area(&patch.points_mm),
                (None, _) => 0.0,
            })
        }
    })
}

/// The pairs of parts whose solids `expectation` measures.
fn pairs<'m>(
    model: &'m ProgramModel,
    expectation: &Expectation,
) -> impl Iterator<Item = (&'m Part, &'m Part)> {
    expectation.terms.iter().filter_map(|(_, term)| match term {
        Measure::Distance { a, b } | Measure::ContactArea { a, b, .. } => {
            find(model, a).zip(find(model, b))
        }
        Measure::Reach { .. } => None,
    })
}

/// What was found, for the message of a condition that does not hold, and the
/// hint when it is not the condition's own.
fn found(
    model: &ProgramModel,
    exact: &ExactShapes,
    expectation: &Expectation,
    known: Known,
) -> (String, Option<&'static str>) {
    let overlap = pairs(model, expectation)
        .find_map(|(a, b)| shared_mm3(exact, a, b).map(|shared| (a, b, shared)));
    if let Some((a, b, (volume, measured))) = overlap {
        let text = format!(
            "the solids of {} and {} overlap by {}{} mm³",
            a.name,
            b.name,
            if measured { "" } else { "at least " },
            (volume * 10.0).round() / 10.0
        );
        return (
            text,
            Some("Move or resize one part so they no longer overlap, then check again."),
        );
    }
    let unit = &expectation.unit;
    let text = if known.low == known.high {
        format!("measured {} {unit}", round(known.low))
    } else if known.low.is_finite() {
        format!("at least {} {unit} by the bounding boxes", round(known.low))
    } else {
        format!("at most {} {unit} by the bounding boxes", round(known.high))
    };
    (text, None)
}

fn unverified(model: &ProgramModel, exact: &ExactShapes, expectation: &Expectation) -> Issue {
    let open = pairs(model, expectation).find(|(a, b)| {
        shaped(a, b)
            && exact
                .decides(a, b)
                .is_none_or(|pair| pair.gap_mm().is_none())
    });
    let what = match open {
        Some((a, b)) if exact.decides(a, b).is_none() => format!(
            "the exact solids of {} and {} were not measured, and their bounding boxes do not \
             settle it",
            a.name, b.name
        ),
        _ => "the exact solids are apart, but their distance was not measured".to_owned(),
    };
    let tool = open.is_some_and(|(a, b)| model.part(&a.name).and(model.part(&b.name)).is_none());
    Issue {
        source_lines: Vec::new(),
        severity: Severity::Warning,
        kind: EXPECTATION_UNVERIFIED,
        parts: expectation.parts.clone(),
        message: format!("{}: {what}", expectation.name),
        where_mm: None,
        hint: if tool {
            "Do not move the parts for this. A tool is never measured: state the condition \
             between parts."
        } else {
            "Do not move the parts for this: the Kečup window (program apply or validate) \
             measures the exact solids; a box-only check cannot."
        }
        .to_owned(),
    }
}

fn round(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0 + 0.0
}

/// One error per condition that does not hold, one warning per condition that
/// is not settled.
pub fn check(model: &ProgramModel, exact: &ExactShapes, issues: &mut Vec<Issue>) {
    for expectation in &model.expectations {
        let known = expectation
            .terms
            .iter()
            .try_fold(Known::exactly(0.0), |sum, (coefficient, term)| {
                Some(sum.plus(*coefficient, measure(model, exact, term)?))
            });
        let Some(known) = known else {
            // A part or face the final model does not have: the condition
            // cannot be measured and must not look met.
            issues.push(Issue {
                source_lines: Vec::new(),
                severity: Severity::Error,
                kind: "expectation_unmeasurable",
                parts: expectation.parts.clone(),
                message: format!(
                    "{}: a measure names a part or face the model does not have",
                    expectation.name
                ),
                where_mm: None,
                hint: "Name an existing part and one of its faces.".to_owned(),
            });
            continue;
        };
        match (expectation.comparison).settled(known, expectation.value, expectation.tolerance) {
            Some(true) => continue,
            Some(false) => {}
            None => {
                issues.push(unverified(model, exact, expectation));
                continue;
            }
        }
        let (found, hint) = found(model, exact, expectation, known);
        let unit = &expectation.unit;
        issues.push(Issue {
            source_lines: Vec::new(),
            severity: Severity::Error,
            kind: "expectation_failed",
            parts: expectation.parts.clone(),
            message: format!(
                "{}: {found}, required {} {} {unit} (tolerance {} {unit})",
                expectation.name,
                expectation.comparison.symbol(),
                round(expectation.value),
                round(expectation.tolerance),
            ),
            where_mm: None,
            hint: hint.map_or_else(|| expectation.hint.clone(), str::to_owned),
        });
    }
}
