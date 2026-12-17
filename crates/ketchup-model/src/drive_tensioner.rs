//! A tensioner on a belt or chain drive: an idler that slides or swings into the slack
//! span, fixed where it was set or pushed by a spring (mechanism check A2).
//!
//! The idler lives in the plane of the drive, in millimetres from the input shaft: x runs
//! towards the output shaft and y towards the slack span, so the tensioner stays where it
//! is mounted with the input shaft while the output shaft moves. [`AssemblyTensioner::state_at`]
//! wraps the loop round the idler where it actually is: where it was set, or, with a
//! spring, where the loop has gone taut. When the spring cannot take up the slack even at
//! the end of the travel the tensioner is on its stop, and [`TensionerStop`] says how much
//! travel it lacks. [`tensioner_state_in_pose`] and [`tensioner_over_motion`] do so with the
//! shafts where a pose of the assembly puts them.

use crate::assembly_joint::{AssemblyKinematicSolution, AssemblyMotionPath};
use crate::assembly_spring::{AssemblySpring, AssemblySpringId};
use crate::document::Snapshot;
use crate::flexible_drive::{
    FlexibleDrive, FlexibleDriveLength, FlexibleDrivePoseError, FlexibleDriveState,
    FlexibleDriveVerdict, LENGTH_TOLERANCE_MM, Wheel, centre_distance_in_pose, positive_length,
    pulley, sprocket,
};
use crate::mechanical_coupling::{AssemblyMotionCouplingId, AssemblyTransmissionKind};
use crate::tolerance::MAX_COORDINATE_MM;
use ketchup_geometry::linalg::{add, dot, length, scale, sub};
use std::f64::consts::PI;
use std::fmt;

const MAX_IDLER_TEETH: u32 = 10_000;
const MAX_PIVOT_DEGREES: f64 = 360.0;
const MAX_SPRING_SHORTENING_PER_TRAVEL_MM: f64 = 1.0e3;
/// How far past its stop the idler is followed to say how much travel it lacks: this many
/// twentieths of its travel.
const SEARCH_STEPS: u32 = 400;
const BISECTION_STEPS: u32 = 200;

/// How the idler moves.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum TensionerMotion {
    /// Along a straight line from `start_mm`; a travel of t mm puts the idler's centre t mm
    /// along `direction`.
    Sliding {
        start_mm: [f64; 2],
        direction: [f64; 2],
    },
    /// On an arm about `pivot_mm`; a travel of t degrees puts the idler's centre at that
    /// angle from x, counter-clockwise.
    Pivoting { pivot_mm: [f64; 2], arm_mm: f64 },
}

impl TensionerMotion {
    fn centre_at(self, travel: f64) -> [f64; 3] {
        match self {
            Self::Sliding {
                start_mm,
                direction,
            } => {
                let direction = [direction[0], direction[1], 0.0];
                add(
                    [start_mm[0], start_mm[1], 0.0],
                    scale(direction, travel / length(direction)),
                )
            }
            Self::Pivoting { pivot_mm, arm_mm } => {
                let angle = travel.to_radians();
                [
                    pivot_mm[0] + arm_mm * angle.cos(),
                    pivot_mm[1] + arm_mm * angle.sin(),
                    0.0,
                ]
            }
        }
    }

    fn is_valid(self) -> bool {
        match self {
            Self::Sliding {
                start_mm,
                direction,
            } => {
                let size = length([direction[0], direction[1], 0.0]);
                start_mm.iter().all(|value| coordinate(*value)) && size.is_finite() && size > 0.0
            }
            Self::Pivoting { pivot_mm, arm_mm } => {
                pivot_mm.iter().all(|value| coordinate(*value)) && positive_length(arm_mm)
            }
        }
    }

    fn is_valid_travel(self, travel: f64) -> bool {
        match self {
            Self::Sliding { .. } => coordinate(travel),
            Self::Pivoting { .. } => travel.is_finite() && travel.abs() <= MAX_PIVOT_DEGREES,
        }
    }

    const fn travel(self, value: f64) -> TensionerTravel {
        match self {
            Self::Sliding { .. } => TensionerTravel::Millimetres(value),
            Self::Pivoting { .. } => TensionerTravel::Degrees(value),
        }
    }

    const fn search_limit(self) -> f64 {
        match self {
            Self::Sliding { .. } => MAX_COORDINATE_MM,
            Self::Pivoting { .. } => MAX_PIVOT_DEGREES,
        }
    }
}

/// The idler wheel: a sprocket of the chain's pitch or a pulley.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum TensionerIdler {
    Sprocket { teeth: u32 },
    Pulley { pitch_diameter_mm: f64 },
}

impl TensionerIdler {
    fn is_valid(self) -> bool {
        match self {
            Self::Sprocket { teeth } => (3..=MAX_IDLER_TEETH).contains(&teeth),
            Self::Pulley { pitch_diameter_mm } => positive_length(pitch_diameter_mm),
        }
    }

    fn wheel(self, length: FlexibleDriveLength) -> Option<Wheel> {
        match (self, length) {
            (Self::Sprocket { teeth }, FlexibleDriveLength::ChainLinks { pitch_mm, .. }) => {
                sprocket(pitch_mm, teeth)
            }
            (Self::Pulley { pitch_diameter_mm }, FlexibleDriveLength::BeltLength { .. }) => {
                Some(pulley(pitch_diameter_mm))
            }
            _ => None,
        }
    }
}

/// Which side of the slack span the idler runs on.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum IdlerSide {
    /// Outside the loop, pressing the span in.
    Outside,
    /// Inside the loop, pressing the span out.
    Inside,
}

/// The spring from the assembly that pushes the idler along its travel.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TensionerSpring {
    pub spring_id: AssemblySpringId,
    /// How much shorter the spring gets per unit of travel (mm, or mm per degree): at the
    /// set travel it has its installed length.
    pub shortening_per_travel_mm: f64,
}

/// A prismatic or pivoting idler on the slack span of a belt or chain, with its own travel
/// and an optional spring.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AssemblyTensioner {
    pub motion: TensionerMotion,
    pub idler: TensionerIdler,
    pub side: IdlerSide,
    /// The travel in mm for a slide, in degrees for a pivot.
    pub min_travel: f64,
    pub max_travel: f64,
    /// Where the idler was set; with a spring, where the spring has its installed length.
    pub set_travel: f64,
    /// Without a spring the idler stays where it was set; with one it follows the slack.
    pub spring: Option<TensionerSpring>,
}

/// A travel of the idler.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TensionerTravel {
    Millimetres(f64),
    Degrees(f64),
}

impl fmt::Display for TensionerTravel {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Millimetres(value) => write!(formatter, "{value:.3} mm"),
            Self::Degrees(value) => write!(formatter, "{value:.3}°"),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TravelEnd {
    Min,
    Max,
}

/// The idler on an end of its travel with the loop still slack, or still too short.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TensionerStop {
    pub end: TravelEnd,
    /// Positive: slack the idler cannot take up; negative: how much too short the loop is.
    pub excess_length_mm: f64,
    /// How much further past the stop the idler would have to go, when any travel would do.
    pub missing_travel: Option<TensionerTravel>,
}

impl fmt::Display for TensionerStop {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let excess = self.excess_length_mm.abs();
        match (self.excess_length_mm > 0.0, self.missing_travel) {
            (true, Some(missing)) => write!(
                formatter,
                "the tensioner is at its stop: it lacks {missing} of travel to take up the \
                 last {excess:.3} mm of slack"
            ),
            (true, None) => write!(
                formatter,
                "the tensioner is at its stop with {excess:.3} mm of slack it cannot take up"
            ),
            (false, Some(missing)) => write!(
                formatter,
                "the tensioner is at its stop and the loop is {excess:.3} mm too short: it \
                 lacks {missing} of travel to free it"
            ),
            (false, None) => write!(
                formatter,
                "the tensioner is at its stop and the loop is {excess:.3} mm too short"
            ),
        }
    }
}

/// The tensioner's spring where the idler is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TensionerSpringState {
    pub length_mm: f64,
    /// Positive pushes the idler on along its travel.
    pub force_n: f64,
    /// Whether the length is within the compression and extension the spring allows.
    pub within_allowed_travel: bool,
}

/// The drive with the idler where it actually is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TensionerState {
    pub travel: f64,
    /// Whether the idler deflects the slack span; clear of it, the drive is the two wheels.
    pub idler_in_contact: bool,
    /// With the idler in contact, `span_mm` is the longer span beside it.
    pub drive: FlexibleDriveState,
    pub stop: Option<TensionerStop>,
    pub spring: Option<TensionerSpringState>,
}

impl AssemblyTensioner {
    #[must_use]
    pub fn is_valid_for(&self, transmission: AssemblyTransmissionKind) -> bool {
        self.problems_for(transmission).is_empty()
    }

    /// Everything that keeps the tensioner from belonging to this transmission.
    #[must_use]
    pub fn problems_for(&self, transmission: AssemblyTransmissionKind) -> Vec<TensionerProblem> {
        AssemblyTensionerInput::from(*self).problems_for(transmission)
    }

    /// The idler's centre in the drive plane at this travel.
    #[must_use]
    pub fn idler_centre_mm(&self, travel: f64) -> [f64; 2] {
        let centre = self.motion.centre_at(travel);
        [centre[0], centre[1]]
    }

    /// The drive with its shafts `centre_distance_mm` apart and the idler where it is: at
    /// its set travel, or with a spring where the loop is taut, but no further than its
    /// travel allows. `spring` is the assembly spring the tensioner names; without it the
    /// state has no spring force. `None` when the idler or the length does not fit the
    /// transmission, or a wheel would overlap another.
    #[must_use]
    pub fn state_at(
        &self,
        drive: &FlexibleDrive,
        transmission: AssemblyTransmissionKind,
        centre_distance_mm: f64,
        spring: Option<&AssemblySpring>,
    ) -> Option<TensionerState> {
        let (input, output, crossed) = drive.wheels(transmission)?;
        let idler = self.idler.wheel(drive.length)?;
        if crossed
            || !centre_distance_mm.is_finite()
            || centre_distance_mm <= input.radius_mm + output.radius_mm
        {
            return None;
        }
        let frame = DriveFrame {
            drive,
            transmission,
            input,
            output,
            idler,
            centre_distance_mm,
            side: self.side,
        };
        let at = |travel: f64| frame.at(self.motion.centre_at(travel));
        let excess_at = |travel: f64| at(travel).map(|(state, _)| state.excess_length_mm);
        let at_min = excess_at(self.min_travel)?;
        let at_max = excess_at(self.max_travel)?;
        // The end that leaves the least slack takes it up; the other lets the loop go.
        let ((take_end, take_travel, take_excess), (loose_end, loose_travel, loose_excess)) =
            if at_max <= at_min {
                (
                    (TravelEnd::Max, self.max_travel, at_max),
                    (TravelEnd::Min, self.min_travel, at_min),
                )
            } else {
                (
                    (TravelEnd::Min, self.min_travel, at_min),
                    (TravelEnd::Max, self.max_travel, at_max),
                )
            };
        let travel = if self.spring.is_none() {
            self.set_travel
        } else if take_excess > LENGTH_TOLERANCE_MM {
            take_travel
        } else if loose_excess <= LENGTH_TOLERANCE_MM {
            loose_travel
        } else {
            bisect(take_travel, loose_travel, |travel| {
                excess_at(travel).map(|excess| excess > 0.0)
            })?
        };
        let (state, idler_in_contact) = at(travel)?;
        let excess = state.excess_length_mm;
        let stop = if travel == take_travel && excess > LENGTH_TOLERANCE_MM {
            Some((take_end, take_travel - loose_travel))
        } else if travel == loose_travel && excess < -LENGTH_TOLERANCE_MM {
            Some((loose_end, loose_travel - take_travel))
        } else {
            None
        }
        .map(|(end, outward)| TensionerStop {
            end,
            excess_length_mm: excess,
            missing_travel: self
                .travel_to_taut(&excess_at, travel, outward.signum(), excess)
                .map(|missing| self.motion.travel(missing)),
        });
        let spring = self.spring.zip(spring).map(|(link, spring)| {
            let length_mm = spring.installed_length_mm()
                - link.shortening_per_travel_mm * (travel - self.set_travel);
            TensionerSpringState {
                length_mm,
                force_n: spring.force_n_at_length(length_mm),
                within_allowed_travel: (spring.min_length_mm()..=spring.max_length_mm())
                    .contains(&length_mm),
            }
        });
        Some(TensionerState {
            travel,
            idler_in_contact,
            drive: state,
            stop,
            spring,
        })
    }

    /// How far past `from` the idler would have to go for the loop to be just taut, or
    /// `None` when no travel within reach makes it so.
    fn travel_to_taut(
        &self,
        excess_at: &impl Fn(f64) -> Option<f64>,
        from: f64,
        outward: f64,
        excess_from: f64,
    ) -> Option<f64> {
        let taut = |excess: f64| {
            if excess_from > 0.0 {
                excess <= 0.0
            } else {
                excess >= 0.0
            }
        };
        let step = (self.max_travel - self.min_travel).max(1.0) / 20.0;
        let mut inner = from;
        for index in 1..=SEARCH_STEPS {
            let outer = from + outward * step * f64::from(index);
            if (outer - from).abs() > self.motion.search_limit() {
                return None;
            }
            if taut(excess_at(outer)?) {
                let root = bisect(inner, outer, |travel| excess_at(travel).map(taut))?;
                return Some((root - from).abs());
            }
            inner = outer;
        }
        None
    }
}

/// Where between `outside` (predicate false) and `inside` (predicate true) the predicate
/// turns true.
fn bisect(
    mut outside: f64,
    mut inside: f64,
    predicate: impl Fn(f64) -> Option<bool>,
) -> Option<f64> {
    for _ in 0..BISECTION_STEPS {
        let middle = 0.5 * (outside + inside);
        if middle == outside || middle == inside {
            break;
        }
        if predicate(middle)? {
            inside = middle;
        } else {
            outside = middle;
        }
    }
    Some(0.5 * (outside + inside))
}

/// The drive plane: the input wheel at the origin, the output wheel on x.
struct DriveFrame<'a> {
    drive: &'a FlexibleDrive,
    transmission: AssemblyTransmissionKind,
    input: Wheel,
    output: Wheel,
    idler: Wheel,
    centre_distance_mm: f64,
    side: IdlerSide,
}

/// A wheel the loop runs round: `rho` is its pitch radius, negative when the loop bends
/// the other way round it, as round an idler outside the loop.
#[derive(Clone, Copy)]
struct LoopWheel {
    centre: [f64; 3],
    rho: f64,
    perimeter_mm: f64,
}

impl DriveFrame<'_> {
    /// The drive with the idler's centre here, and whether the idler touches the loop.
    fn at(&self, idler_centre: [f64; 3]) -> Option<(FlexibleDriveState, bool)> {
        let centre_distance = self.centre_distance_mm;
        let input = LoopWheel {
            centre: [0.0, 0.0, 0.0],
            rho: self.input.radius_mm,
            perimeter_mm: self.input.perimeter_mm,
        };
        let output = LoopWheel {
            centre: [centre_distance, 0.0, 0.0],
            rho: self.output.radius_mm,
            perimeter_mm: self.output.perimeter_mm,
        };
        let idler_radius = self.idler.radius_mm;
        if [input, output]
            .iter()
            .any(|wheel| length(sub(idler_centre, wheel.centre)) <= idler_radius + wheel.rho)
        {
            return None;
        }
        // The slack span runs from the output wheel back to the input wheel.
        let (normal, span) = tangent(output, input)?;
        let start = add(output.centre, scale(normal, output.rho));
        let end = add(input.centre, scale(normal, input.rho));
        let offset = sub(idler_centre, start);
        let along = dot(offset, scale(sub(end, start), 1.0 / span));
        let height = dot(offset, normal);
        // An idler that only touches the span does not bend it: counting it in would wrap
        // the loop a whole turn round it when rounding puts its wrap just below zero.
        let deflection = match self.side {
            IdlerSide::Outside => idler_radius - height,
            IdlerSide::Inside => height + idler_radius,
        };
        let contact = along > 0.0 && along < span && deflection > LENGTH_TOLERANCE_MM;
        if !contact {
            return Some((
                self.drive.state_at(self.transmission, centre_distance)?,
                false,
            ));
        }
        let idler = LoopWheel {
            centre: idler_centre,
            rho: match self.side {
                IdlerSide::Outside => -idler_radius,
                IdlerSide::Inside => idler_radius,
            },
            perimeter_mm: self.idler.perimeter_mm,
        };
        let wheels = [input, output, idler];
        let mut normals = [[0.0; 3]; 3];
        let mut spans = [0.0; 3];
        for index in 0..3 {
            let (normal, span) = tangent(wheels[index], wheels[(index + 1) % 3])?;
            normals[index] = normal;
            spans[index] = span;
        }
        let mut required = spans.iter().sum::<f64>();
        for (index, wheel) in wheels.iter().enumerate() {
            let incoming = angle(normals[(index + 2) % 3]);
            let outgoing = angle(normals[index]);
            let turn = if wheel.rho > 0.0 {
                outgoing - incoming
            } else {
                incoming - outgoing
            };
            required += wheel.perimeter_mm * turn.rem_euclid(2.0 * PI) / (2.0 * PI);
        }
        let slack_span = spans[1].max(spans[2]);
        Some((
            self.drive
                .state_of_loop(centre_distance, slack_span, required),
            true,
        ))
    }
}

/// The straight run of the loop from `from` to `to`, going round the loop counter-clockwise:
/// the unit normal to its right, from each wheel's centre (scaled by its signed radius) to
/// its tangent point, and its length.
fn tangent(from: LoopWheel, to: LoopWheel) -> Option<([f64; 3], f64)> {
    let between = sub(to.centre, from.centre);
    let distance = length(between);
    let cosine = (from.rho - to.rho) / distance;
    if !cosine.is_finite() || cosine.abs() >= 1.0 {
        return None;
    }
    let direction = between[1].atan2(between[0]) - cosine.acos();
    let span = (distance * distance - (from.rho - to.rho).powi(2)).sqrt();
    Some(([direction.cos(), direction.sin(), 0.0], span))
}

fn angle(normal: [f64; 3]) -> f64 {
    normal[1].atan2(normal[0])
}

fn coordinate(value: f64) -> bool {
    value.is_finite() && value.abs() <= MAX_COORDINATE_MM
}

/// A value of an [`AssemblyTensioner`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TensionerField {
    Motion,
    Idler,
    Side,
    MinTravel,
    MaxTravel,
    SetTravel,
    Spring,
}

impl TensionerField {
    const fn words(self) -> &'static str {
        match self {
            Self::Motion => "the idler's slide or pivot",
            Self::Idler => "the idler wheel",
            Self::Side => "the side of the loop the idler runs on",
            Self::MinTravel => "the shortest travel",
            Self::MaxTravel => "the longest travel",
            Self::SetTravel => "the set travel",
            Self::Spring => "the spring's shortening per unit of travel",
        }
    }
}

/// One thing that keeps a tensioner from being built.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TensionerProblem {
    Missing(TensionerField),
    Invalid(TensionerField),
    /// The shortest travel is not less than the longest.
    TravelOutOfOrder,
    SetTravelOutsideTravel,
    /// An idler sprocket on a belt, a pulley on a chain, or a coupling of another kind.
    IdlerDoesNotMatchTransmission,
    CrossedBelt,
}

impl fmt::Display for TensionerProblem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing(field) => write!(formatter, "{} is missing", field.words()),
            Self::Invalid(field) => write!(formatter, "{} is not valid", field.words()),
            Self::TravelOutOfOrder => write!(
                formatter,
                "the shortest travel must be less than the longest"
            ),
            Self::SetTravelOutsideTravel => {
                write!(formatter, "the set travel must lie within the travel")
            }
            Self::IdlerDoesNotMatchTransmission => write!(
                formatter,
                "a chain needs an idler sprocket and a belt an idler pulley"
            ),
            Self::CrossedBelt => write!(formatter, "a crossed belt takes no tensioner"),
        }
    }
}

/// Why a tensioner could not be built: every problem found, in field order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TensionerInputError {
    pub problems: Vec<TensionerProblem>,
}

impl fmt::Display for TensionerInputError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "the tensioner cannot be built: ")?;
        for (index, problem) in self.problems.iter().enumerate() {
            if index > 0 {
                write!(formatter, "; ")?;
            }
            write!(formatter, "{problem}")?;
        }
        Ok(())
    }
}

impl std::error::Error for TensionerInputError {}

/// The values of a tensioner as given, any of them possibly not given yet. The spring is
/// optional.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AssemblyTensionerInput {
    pub motion: Option<TensionerMotion>,
    pub idler: Option<TensionerIdler>,
    pub side: Option<IdlerSide>,
    pub min_travel: Option<f64>,
    pub max_travel: Option<f64>,
    pub set_travel: Option<f64>,
    pub spring: Option<TensionerSpring>,
}

impl From<AssemblyTensioner> for AssemblyTensionerInput {
    fn from(tensioner: AssemblyTensioner) -> Self {
        Self {
            motion: Some(tensioner.motion),
            idler: Some(tensioner.idler),
            side: Some(tensioner.side),
            min_travel: Some(tensioner.min_travel),
            max_travel: Some(tensioner.max_travel),
            set_travel: Some(tensioner.set_travel),
            spring: tensioner.spring,
        }
    }
}

impl AssemblyTensionerInput {
    /// The tensioner for this transmission, or every value that is missing or wrong.
    pub fn build(
        self,
        transmission: AssemblyTransmissionKind,
    ) -> Result<AssemblyTensioner, TensionerInputError> {
        let problems = self.problems_for(transmission);
        match (
            self.motion,
            self.idler,
            self.side,
            self.min_travel,
            self.max_travel,
            self.set_travel,
        ) {
            (
                Some(motion),
                Some(idler),
                Some(side),
                Some(min_travel),
                Some(max_travel),
                Some(set_travel),
            ) if problems.is_empty() => Ok(AssemblyTensioner {
                motion,
                idler,
                side,
                min_travel,
                max_travel,
                set_travel,
                spring: self.spring,
            }),
            _ => Err(TensionerInputError { problems }),
        }
    }

    fn problems_for(self, transmission: AssemblyTransmissionKind) -> Vec<TensionerProblem> {
        fn check(problems: &mut Vec<TensionerProblem>, field: TensionerField, value: Option<bool>) {
            match value {
                None => problems.push(TensionerProblem::Missing(field)),
                Some(false) => problems.push(TensionerProblem::Invalid(field)),
                Some(true) => {}
            }
        }
        let mut problems = Vec::new();
        let motion = self.motion.filter(|motion| motion.is_valid());
        let travel_ok =
            |travel: f64| motion.map_or(coordinate(travel), |m| m.is_valid_travel(travel));
        check(
            &mut problems,
            TensionerField::Motion,
            self.motion.map(TensionerMotion::is_valid),
        );
        check(
            &mut problems,
            TensionerField::Idler,
            self.idler.map(TensionerIdler::is_valid),
        );
        check(&mut problems, TensionerField::Side, self.side.map(|_| true));
        check(
            &mut problems,
            TensionerField::MinTravel,
            self.min_travel.map(travel_ok),
        );
        check(
            &mut problems,
            TensionerField::MaxTravel,
            self.max_travel.map(travel_ok),
        );
        check(
            &mut problems,
            TensionerField::SetTravel,
            self.set_travel.map(travel_ok),
        );
        if let Some(spring) = self.spring {
            let shortening = spring.shortening_per_travel_mm;
            let valid = spring.spring_id.0 != 0
                && shortening.is_finite()
                && shortening != 0.0
                && shortening.abs() <= MAX_SPRING_SHORTENING_PER_TRAVEL_MM;
            if !valid {
                problems.push(TensionerProblem::Invalid(TensionerField::Spring));
            }
        }
        let valid = |value: Option<f64>| value.filter(|travel| travel_ok(*travel));
        if let (Some(min), Some(max)) = (valid(self.min_travel), valid(self.max_travel)) {
            if min >= max {
                problems.push(TensionerProblem::TravelOutOfOrder);
            } else if valid(self.set_travel).is_some_and(|set| !(min..=max).contains(&set)) {
                problems.push(TensionerProblem::SetTravelOutsideTravel);
            }
        }
        if let Some(idler) = self.idler.filter(|idler| idler.is_valid()) {
            match (idler, transmission) {
                (TensionerIdler::Sprocket { .. }, AssemblyTransmissionKind::Chain { .. })
                | (
                    TensionerIdler::Pulley { .. },
                    AssemblyTransmissionKind::Belt { crossed: false, .. },
                ) => {}
                (
                    TensionerIdler::Pulley { .. },
                    AssemblyTransmissionKind::Belt { crossed: true, .. },
                ) => problems.push(TensionerProblem::CrossedBelt),
                _ => problems.push(TensionerProblem::IdlerDoesNotMatchTransmission),
            }
        }
        problems
    }
}

/// Why a tensioner has no state in a pose of the assembly.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TensionerPoseError {
    Drive(FlexibleDrivePoseError),
    NoTensioner(AssemblyMotionCouplingId),
    SpringNotFound(AssemblySpringId),
    /// The idler runs into a wheel, or the wheels into each other.
    DoesNotFit {
        centre_distance_mm: f64,
    },
}

impl fmt::Display for TensionerPoseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Drive(error) => write!(formatter, "{error}"),
            Self::NoTensioner(id) => {
                write!(formatter, "motion coupling {} has no tensioner", id.0)
            }
            Self::SpringNotFound(id) => write!(formatter, "spring {} not found", id.0),
            Self::DoesNotFit { centre_distance_mm } => write!(
                formatter,
                "the idler does not fit between the wheels with their shafts \
                 {centre_distance_mm:.3} mm apart"
            ),
        }
    }
}

impl std::error::Error for TensionerPoseError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Drive(error) => Some(error),
            _ => None,
        }
    }
}

/// The tensioner of a coupling with the shafts where a pose of the assembly puts them.
pub fn tensioner_state_in_pose(
    snapshot: &Snapshot,
    pose: &AssemblyKinematicSolution,
    coupling_id: AssemblyMotionCouplingId,
) -> Result<TensionerState, TensionerPoseError> {
    let (coupling, drive, centre_distance_mm) =
        centre_distance_in_pose(snapshot, pose, coupling_id).map_err(TensionerPoseError::Drive)?;
    let tensioner = coupling
        .tensioner()
        .ok_or(TensionerPoseError::NoTensioner(coupling_id))?;
    let spring = tensioner
        .spring
        .map(|link| {
            snapshot
                .assembly_spring(link.spring_id)
                .ok_or(TensionerPoseError::SpringNotFound(link.spring_id))
        })
        .transpose()?;
    tensioner
        .state_at(&drive, coupling.transmission(), centre_distance_mm, spring)
        .ok_or(TensionerPoseError::DoesNotFit { centre_distance_mm })
}

/// The tensioner in one sampled pose of a motion study.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TensionerMotionSample {
    pub progress: f64,
    pub state: TensionerState,
}

/// The tensioner through a motion study, one state per sampled pose.
#[derive(Clone, Debug, PartialEq)]
pub struct TensionerOverMotion {
    samples: Vec<TensionerMotionSample>,
}

impl TensionerOverMotion {
    #[must_use]
    pub fn samples(&self) -> &[TensionerMotionSample] {
        &self.samples
    }

    /// The worst verdict of any pose: too short before too slack before fits.
    #[must_use]
    pub fn verdict(&self) -> FlexibleDriveVerdict {
        let verdicts = || self.samples.iter().map(|sample| sample.state.drive.verdict);
        if verdicts().any(|verdict| verdict == FlexibleDriveVerdict::TooShort) {
            FlexibleDriveVerdict::TooShort
        } else if verdicts().any(|verdict| verdict == FlexibleDriveVerdict::TooSlack) {
            FlexibleDriveVerdict::TooSlack
        } else {
            FlexibleDriveVerdict::Fits
        }
    }

    /// The first pose with the tensioner on its stop.
    #[must_use]
    pub fn first_stop(&self) -> Option<TensionerMotionSample> {
        self.samples
            .iter()
            .copied()
            .find(|sample| sample.state.stop.is_some())
    }
}

/// Why a tensioner has no state at some point of a motion study.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TensionerMotionError {
    /// Where in the study, from 0 to 1.
    pub progress: f64,
    pub cause: TensionerPoseError,
}

impl fmt::Display for TensionerMotionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "at {:.1} % of the motion: {}",
            self.progress * 100.0,
            self.cause
        )
    }
}

impl std::error::Error for TensionerMotionError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.cause)
    }
}

/// The tensioner of a coupling in every sampled pose of a motion study, as
/// [`tensioner_state_in_pose`] gives it. The first pose without a state stops the sweep.
pub fn tensioner_over_motion(
    snapshot: &Snapshot,
    path: &AssemblyMotionPath,
    coupling_id: AssemblyMotionCouplingId,
) -> Result<TensionerOverMotion, TensionerMotionError> {
    let samples = path
        .samples()
        .iter()
        .map(|sample| {
            tensioner_state_in_pose(snapshot, sample.solution(), coupling_id)
                .map(|state| TensionerMotionSample {
                    progress: sample.progress(),
                    state,
                })
                .map_err(|cause| TensionerMotionError {
                    progress: sample.progress(),
                    cause,
                })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(TensionerOverMotion { samples })
}
