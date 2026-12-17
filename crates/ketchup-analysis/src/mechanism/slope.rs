//! Stability on a slope (mechanism checks, roadmap D6): the ground leans by the slope angle
//! about the axis out of the plane, so every weight leans the other way, and the mechanism
//! is settled at growing slopes until it no longer stands. Forces other than weights keep
//! their direction relative to the machine.
//!
//! Each direction is scanned in 1° steps from level ground; the first slope that fails is
//! then narrowed down by bisection. Beyond the limit the machine tips over (a contact lifts
//! off and nothing keeps it from turning about the others), slides (its contacts slip down
//! the slope; for a wheel with no side grip this is rolling away), moves in some other
//! unresisted way, or does not settle, which is unknown and never a pass.

use super::input::{self, InputProblem, MechanismInputError};
use super::{
    Change, FreeMotion, MechanismSolution, NotConverged, Outcome, PlanarLoad, PlanarMechanism,
    SolveSettings, solve_planar_mechanism,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlopeSettings {
    /// The steepest slope checked, more than 0 and less than a right angle.
    pub steepest_rad: f64,
    /// The limit slope is found to within this.
    pub resolution_rad: f64,
    /// How each slope is settled, with the ramped loads (the contents) going up to 100 %.
    pub solve: SolveSettings,
}

/// What happens just beyond the limit slope.
#[derive(Clone, Debug, PartialEq)]
pub enum SlopeFailure {
    /// These contacts lift off and the machine turns over about the others.
    TipsOver { lifted: Vec<String> },
    /// These contacts slip and the machine slides (or rolls) down the slope.
    Slides { slipping: Vec<String> },
    /// Some other motion that nothing resists.
    Moves(FreeMotion),
    /// The solve did not settle: whether it stands is unknown.
    Unknown(NotConverged),
}

#[derive(Clone, Debug, PartialEq)]
pub enum SlopeLimit {
    /// It stands on every slope up to the steepest one checked.
    Holds { steepest_rad: f64 },
    /// It stands up to `holds_up_to_rad` and fails at `fails_at_rad`, at this fraction of
    /// the ramped loads. On level ground both angles are 0.
    Fails {
        holds_up_to_rad: f64,
        fails_at_rad: f64,
        load_fraction: f64,
        failure: SlopeFailure,
    },
}

/// The limit for each way the ground may rise along x.
#[derive(Clone, Debug, PartialEq)]
pub struct SlopeCheck {
    pub rising_towards_plus_x: SlopeLimit,
    pub rising_towards_minus_x: SlopeLimit,
}

const SCAN_STEP_RAD: f64 = std::f64::consts::PI / 180.0;

/// The steepest slope the mechanism stands on, rising each way along x, and what happens
/// beyond it.
pub fn slope_limits(
    model: &PlanarMechanism,
    settings: &SlopeSettings,
) -> Result<SlopeCheck, MechanismInputError> {
    let mut problems = match input::validate(model, &settings.solve) {
        Ok(()) => Vec::new(),
        Err(error) => error.problems,
    };
    if !(settings.steepest_rad > 0.0 && settings.steepest_rad < std::f64::consts::FRAC_PI_2) {
        problems.push(InputProblem::SteepestSlope {
            value_rad: settings.steepest_rad,
        });
    }
    input::positive(
        &mut problems,
        "slope check",
        "resolution",
        settings.resolution_rad,
    );
    if !problems.is_empty() {
        return Err(MechanismInputError { problems });
    }
    Ok(SlopeCheck {
        rising_towards_plus_x: limit(model, settings, 1.0)?,
        rising_towards_minus_x: limit(model, settings, -1.0)?,
    })
}

fn limit(
    model: &PlanarMechanism,
    settings: &SlopeSettings,
    side: f64,
) -> Result<SlopeLimit, MechanismInputError> {
    if let Some((load_fraction, failure)) = attempt(model, settings, 0.0)? {
        return Ok(SlopeLimit::Fails {
            holds_up_to_rad: 0.0,
            fails_at_rad: 0.0,
            load_fraction,
            failure,
        });
    }
    let mut holds = 0.0;
    let (mut fails_at, mut failed) = loop {
        if holds >= settings.steepest_rad {
            return Ok(SlopeLimit::Holds {
                steepest_rad: settings.steepest_rad,
            });
        }
        let next = (holds + SCAN_STEP_RAD).min(settings.steepest_rad);
        match attempt(model, settings, side * next)? {
            None => holds = next,
            Some(failed) => break (next, failed),
        }
    };
    while fails_at - holds > settings.resolution_rad {
        let middle = 0.5 * (holds + fails_at);
        if middle <= holds || middle >= fails_at {
            break;
        }
        match attempt(model, settings, side * middle)? {
            None => holds = middle,
            Some(found) => {
                fails_at = middle;
                failed = found;
            }
        }
    }
    let (load_fraction, failure) = failed;
    Ok(SlopeLimit::Fails {
        holds_up_to_rad: holds,
        fails_at_rad: fails_at,
        load_fraction,
        failure,
    })
}

/// Settles the mechanism on ground rising towards +x by `slope_rad` (towards −x when
/// negative); `None` when it stands.
fn attempt(
    model: &PlanarMechanism,
    settings: &SlopeSettings,
    slope_rad: f64,
) -> Result<Option<(f64, SlopeFailure)>, MechanismInputError> {
    let solution = solve_planar_mechanism(&leaned(model, slope_rad), &settings.solve)?;
    Ok(match &solution.outcome {
        Outcome::Settled => None,
        Outcome::Unknown(unknown) => Some((
            unknown.load_fraction,
            SlopeFailure::Unknown(unknown.clone()),
        )),
        Outcome::Moves(motion) => Some((motion.load_fraction, failure(&solution, motion))),
    })
}

fn failure(solution: &MechanismSolution, motion: &FreeMotion) -> SlopeFailure {
    if !motion.slipping.is_empty() {
        return SlopeFailure::Slides {
            slipping: motion.slipping.clone(),
        };
    }
    // The solve stops at the step that moved, so no change comes after it.
    let lifted: Vec<String> = solution
        .changes
        .iter()
        .filter(|change| {
            change.change == Change::LiftsOff && change.load_fraction >= motion.load_fraction
        })
        .map(|change| change.element.clone())
        .collect();
    if lifted.is_empty() {
        SlopeFailure::Moves(motion.clone())
    } else {
        SlopeFailure::TipsOver { lifted }
    }
}

/// The mechanism with its weights leaned as on ground rising towards +x by `slope_rad`:
/// the ground turns counter-clockwise, so gravity turns clockwise relative to it.
fn leaned(model: &PlanarMechanism, slope_rad: f64) -> PlanarMechanism {
    let (sine, cosine) = slope_rad.sin_cos();
    let lean = |load: &PlanarLoad| match load {
        PlanarLoad::Weight {
            body,
            centre_of_mass_mm,
            mass_kg,
            gravity_m_per_s2: [x, z],
        } => PlanarLoad::Weight {
            body: *body,
            centre_of_mass_mm: *centre_of_mass_mm,
            mass_kg: *mass_kg,
            gravity_m_per_s2: [cosine * x + sine * z, cosine * z - sine * x],
        },
        PlanarLoad::Force { .. } => load.clone(),
    };
    PlanarMechanism {
        permanent_loads: model.permanent_loads.iter().map(lean).collect(),
        ramped_loads: model.ramped_loads.iter().map(lean).collect(),
        ..model.clone()
    }
}
