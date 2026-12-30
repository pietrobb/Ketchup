//! Declared intent: conditions a program states about its own geometry
//! ("the back is flush with the seat", "3 mm between the doors"). Each is a
//! comparison of a sum of generic measurements on the final model, so the
//! library states new kinds of intent without Rust changes. A condition that
//! does not hold is an error with the measured and required numbers; one that
//! what was measured does not settle is unverified, neither met nor failed.

use crate::certain_overlap::{certain_overlap_mm3, facing_mm2};
use crate::contact::contact;
use crate::exact::{ExactShapes, box_is_solid};
use crate::extent::finished_reach;
use crate::frame;
use crate::measured::{Bound, Measured};
use crate::model::{Part, ProgramModel};
use crate::relations::polygon_area;
use crate::validate::{Issue, Severity};
use ketchup_model::tolerance::CONTACT_FIT_MM;
use ketchup_tolerance::ROUNDING;
use serde::{Deserialize, Serialize};

/// A stated condition the measurements at hand do not settle.
pub const EXPECTATION_UNVERIFIED: &str = "expectation_unverified";

/// A stated condition on a part or face the final model does not have.
pub(crate) const EXPECTATION_UNMEASURABLE: &str = "expectation_unmeasurable";

/// The advice for a condition the exact check settles once it has run.
pub const MEASURE_THE_SOLIDS: &str = "Do not move the parts for this: the Kečup window (program \
     apply or validate) measures the exact solids; a box-only check cannot.";

/// The advice for what is open because a bought part's STEP file was not read.
pub const READ_THE_FILE: &str = "Check the program from its file, or apply it, so Kečup reads the \
     STEP file next to it.";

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
    /// How far the finished `part` reaches along `direction`, its cuts and
    /// booleans taken off.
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

    /// Nothing is known of it.
    const ANY: Self = Self {
        low: f64::NEG_INFINITY,
        high: f64::INFINITY,
    };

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

impl Expectation {
    /// What the measured sum has to be, in words.
    pub(crate) fn requirement(&self) -> String {
        let unit = &self.unit;
        format!(
            "{} {} {unit} (tolerance {} {unit})",
            self.comparison.symbol(),
            round(self.value),
            round(self.tolerance)
        )
    }

    /// Whether whatever holds here would hold for `other`, a condition on the
    /// same measurements, too.
    pub(crate) fn asks_no_less_than(&self, other: &Self) -> bool {
        let ends = |stated: &Self| {
            let (low, high) = (
                stated.value - stated.tolerance,
                stated.value + stated.tolerance,
            );
            match stated.comparison {
                Comparison::Equal => (low, high),
                Comparison::AtMost => (f64::NEG_INFINITY, high),
                Comparison::AtLeast => (low, f64::INFINITY),
                Comparison::Above => (high, f64::INFINITY),
            }
        };
        let ((low, high), (other_low, other_high)) = (ends(self), ends(other));
        let slack = ROUNDING * other.value.abs().max(1.0);
        // The end of what lies above a value is not in it.
        let end_left_out = other.comparison != Comparison::Above
            || self.comparison == Comparison::Above
            || low > other_low + slack;
        low >= other_low - slack && high <= other_high + slack && end_left_out
    }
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

/// The part of `measure` whose STEP file was not read yet: it is a point until
/// then, which measures nothing of the part.
fn unread<'m>(model: &'m ProgramModel, measure: &Measure) -> Option<&'m Part> {
    let names = match measure {
        Measure::Reach { part, .. } => [part, part],
        Measure::Distance { a, b } | Measure::ContactArea { a, b, .. } => [a, b],
    };
    (names.into_iter())
        .filter_map(|name| find(model, name))
        .find(|part| part.unread_import().is_some())
}

fn measure(model: &ProgramModel, exact: &ExactShapes, measure: &Measure) -> Option<Known> {
    let open = unread(model, measure).is_some();
    Some(match measure {
        Measure::Reach { part, direction: d } => {
            let (part, direction) = (find(model, part)?, direction(model, d)?);
            if open {
                return Some(Known::ANY);
            }
            let (low, high) = finished_reach(part, direction);
            Known { low, high }
        }
        Measure::Distance { a, b } => {
            let (a, b) = (find(model, a)?, find(model, b)?);
            if open {
                return Some(Known::ANY);
            }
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
            if open {
                return Some(Known::ANY);
            }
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

/// What was found, for the message of a condition that does not hold and as a
/// number, and the hint when it is not the condition's own.
fn found(
    model: &ProgramModel,
    exact: &ExactShapes,
    expectation: &Expectation,
    known: Known,
) -> (String, Measured, Option<&'static str>) {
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
        // The limit is one of a gap or an area, not of a volume.
        return (
            text,
            Measured::of(volume, "mm³").bounded((!measured).then_some(Bound::AtLeast)),
            Some("Move or resize one part so they no longer overlap, then check again."),
        );
    }
    let unit = &expectation.unit;
    let (text, value, bound) = if known.low == known.high {
        let text = format!("measured {} {unit}", round(known.low));
        (text, known.low, None)
    } else if known.high <= expectation.value + expectation.tolerance {
        let text = format!("at most {} {unit} by the bounding boxes", round(known.high));
        (text, known.high, Some(Bound::AtMost))
    } else {
        let text = format!("at least {} {unit} by the bounding boxes", round(known.low));
        (text, known.low, Some(Bound::AtLeast))
    };
    let measured = Measured::of(value, unit)
        .bounded(bound)
        .required(expectation.comparison, expectation.value)
        .within(expectation.tolerance);
    (text, measured, None)
}

fn unverified(model: &ProgramModel, exact: &ExactShapes, expectation: &Expectation) -> Issue {
    let point = (expectation.terms.iter()).find_map(|(_, term)| unread(model, term));
    if let Some((part, file)) = point.and_then(|part| Some((part, part.unread_import()?))) {
        return Issue {
            measured: None,
            source_lines: Vec::new(),
            subject: Some(expectation.name.clone()),
            severity: Severity::Warning,
            kind: EXPECTATION_UNVERIFIED,
            parts: expectation.parts.clone(),
            message: format!(
                "{}: {} is read from {file:?}, which was not read yet, so nothing of it is measured",
                expectation.name, part.name
            ),
            where_mm: None,
            hint: READ_THE_FILE.to_owned(),
        };
    }
    let open = pairs(model, expectation).find(|(a, b)| {
        shaped(a, b)
            && exact
                .decides(a, b)
                .is_none_or(|pair| pair.gap_mm().is_none())
    });
    // A part whose end a cut shaped: no check measures how far it reaches.
    let cut = expectation.terms.iter().find_map(|(_, term)| {
        let Measure::Reach { part, .. } = term else {
            return None;
        };
        let known = measure(model, exact, term)?;
        (known.low < known.high).then_some(part)
    });
    let what = match (open, cut) {
        (None, Some(part)) => format!(
            "how far {part} reaches once its cuts, booleans and edge finishes are made is not known"
        ),
        (Some((a, b)), _) if exact.decides(a, b).is_none() => format!(
            "the exact solids of {} and {} were not measured, and their bounding boxes do not \
             settle it",
            a.name, b.name
        ),
        _ => "the exact solids are apart, but their distance was not measured".to_owned(),
    };
    let tool = open.is_some_and(|(a, b)| model.part(&a.name).and(model.part(&b.name)).is_none());
    Issue {
        measured: None,
        source_lines: Vec::new(),
        subject: Some(expectation.name.clone()),
        severity: Severity::Warning,
        kind: EXPECTATION_UNVERIFIED,
        parts: expectation.parts.clone(),
        message: format!("{}: {what}", expectation.name),
        where_mm: None,
        hint: if open.is_none() && cut.is_some() {
            "Do not move the parts for this, and validate does not settle it. State it between \
             the finished solids, which are measured: expect_contact() or expect_gap()."
        } else if tool {
            "Do not move the parts for this. A tool is never measured: state the condition \
             between parts."
        } else {
            MEASURE_THE_SOLIDS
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
                measured: None,
                source_lines: Vec::new(),
                subject: Some(expectation.name.clone()),
                severity: Severity::Error,
                kind: EXPECTATION_UNMEASURABLE,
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
        let (found, measured, hint) = found(model, exact, expectation, known);
        issues.push(Issue {
            measured: Some(measured),
            source_lines: Vec::new(),
            subject: Some(expectation.name.clone()),
            severity: Severity::Error,
            kind: "expectation_failed",
            parts: expectation.parts.clone(),
            message: format!(
                "{}: {found}, required {}",
                expectation.name,
                expectation.requirement()
            ),
            where_mm: None,
            hint: hint.map_or_else(|| expectation.hint.clone(), str::to_owned),
        });
    }
}
