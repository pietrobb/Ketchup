//! Quasi-static equilibrium of a planar mechanism (mechanism checks, roadmap C1): rigid
//! bodies that move in one plane (x along, z up, turning about the third axis), held by
//! springs, pins and one-sided contacts with friction, under permanent loads and loads
//! ramped from 0 to 100 %. Newton iterations settle every load step, and an active set lets
//! contacts lift off, touch and slip and lets pull-only drives (chains, belts, ropes) go
//! slack, so the result says at which load each of these starts.
//!
//! A step that leaves some motion unresisted ends as a free motion ("it moves here"), and a
//! step that does not settle within the iteration budget ends as unknown; neither is ever
//! reported as settled. A balance the loads push further away from, such as a cart balanced
//! on one wheel, is a free motion too; [`slope_limits`] uses this to find the slope at which
//! a machine tips over or slides. Pins and closed contacts are very stiff springs, so their forces
//! come out of the same equations as the springs'. A frame bends through its members:
//! Euler–Bernoulli members built into the bodies at their ends (the in-plane part of the
//! FEA `Frame2` element), so a frame is a chain of bodies joined by members.

mod dense;
mod equations;
mod input;
mod member;
mod slope;

use dense::Solved;
use equations::{States, System};
pub use input::{InputProblem, MechanismInputError};
pub use slope::{SlopeCheck, SlopeFailure, SlopeLimit, SlopeSettings, slope_limits};

/// A part that moves in the plane; its points are given where they are drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct PlanarBody {
    pub name: String,
    /// The point the body turns about in the reported poses, usually its centre of mass.
    pub centre_mm: [f64; 2],
}

/// What a point is fixed to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    Ground,
    /// The body at this index of [`PlanarMechanism::bodies`].
    Body(usize),
}

/// A point fixed to the ground or to a body, at its drawn position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlanarPoint {
    pub on: Anchor,
    pub at_mm: [f64; 2],
}

/// Whether a spring pushes as well as pulls. A chain, belt or rope only pulls: shorter
/// than its free length it is slack and carries nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Carries {
    PushAndPull,
    PullOnly,
}

/// A straight spring between two points: tension = stiffness × (length − free length).
#[derive(Clone, Debug, PartialEq)]
pub struct PlanarSpring {
    pub name: String,
    pub ends: [PlanarPoint; 2],
    pub stiffness_n_per_mm: f64,
    pub free_length_mm: f64,
    pub carries: Carries,
}

/// Two points that stay together; either may turn about the other.
#[derive(Clone, Debug, PartialEq)]
pub struct PlanarPin {
    pub name: String,
    pub ends: [PlanarPoint; 2],
}

/// A point that may press on a surface but not pull on it, with Coulomb friction along the
/// surface. The surface passes through `surface` with `normal` pointing to the side the
/// point stays on; both turn with the surface's body.
#[derive(Clone, Debug, PartialEq)]
pub struct PlanarContact {
    pub name: String,
    pub point: PlanarPoint,
    pub surface: PlanarPoint,
    pub normal: [f64; 2],
    /// μ; 0 for a rolling wheel or a frictionless guide.
    pub friction_coefficient: f64,
}

/// A straight flexible member between two points, built into what holds each end: both
/// ends turn with their body. It stretches by `E·A` and bends about the axis out of the
/// plane by `E·I`; the bodies' turns may be large, its own bending stays small.
#[derive(Clone, Debug, PartialEq)]
pub struct PlanarMember {
    pub name: String,
    pub ends: [PlanarPoint; 2],
    pub youngs_modulus_n_per_mm2: f64,
    pub area_mm2: f64,
    /// About the axis normal to the plane.
    pub second_moment_mm4: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PlanarLoad {
    /// A force in N at a point of a body; it keeps its direction as the body moves.
    Force {
        body: usize,
        at_mm: [f64; 2],
        force_n: [f64; 2],
    },
    /// Mass × gravity at the centre of mass.
    Weight {
        body: usize,
        centre_of_mass_mm: [f64; 2],
        mass_kg: f64,
        gravity_m_per_s2: [f64; 2],
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlanarMechanism {
    pub bodies: Vec<PlanarBody>,
    pub springs: Vec<PlanarSpring>,
    pub pins: Vec<PlanarPin>,
    pub contacts: Vec<PlanarContact>,
    pub members: Vec<PlanarMember>,
    /// Loads present in every step, such as the machine's own weight.
    pub permanent_loads: Vec<PlanarLoad>,
    /// Loads raised from 0 to 100 % over the load steps, such as the contents.
    pub ramped_loads: Vec<PlanarLoad>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SolveSettings {
    /// The ramped loads go up in this many equal steps after the step at 0 %.
    pub load_steps: u32,
    /// Newton iterations allowed for each solve within a step.
    pub max_iterations: u32,
}

impl Default for SolveSettings {
    fn default() -> Self {
        Self {
            load_steps: 10,
            max_iterations: 50,
        }
    }
}

/// Where a body is after a load step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BodyPose {
    pub centre_mm: [f64; 2],
    pub displacement_mm: [f64; 2],
    pub rotation_rad: f64,
}

impl BodyPose {
    /// Where the point drawn at `drawn_mm` on this body is now.
    #[must_use]
    pub fn position_of(&self, drawn_mm: [f64; 2]) -> [f64; 2] {
        let (sine, cosine) = self.rotation_rad.sin_cos();
        let offset = [
            drawn_mm[0] - self.centre_mm[0],
            drawn_mm[1] - self.centre_mm[1],
        ];
        [
            self.centre_mm[0] + self.displacement_mm[0] + cosine * offset[0] - sine * offset[1],
            self.centre_mm[1] + self.displacement_mm[1] + sine * offset[0] + cosine * offset[1],
        ]
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpringForce {
    /// Positive when pulling, negative when pushing, 0 when slack.
    pub tension_n: f64,
    pub length_mm: f64,
    pub slack: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PinForce {
    /// The force the pin puts on its second end (the first end gets the opposite).
    pub force_on_second_n: [f64; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContactCondition {
    Lifted,
    Holds,
    Slips,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContactForce {
    /// The push of the surface on the point, 0 when lifted.
    pub normal_n: f64,
    /// The friction on the point along the surface's tangent (the normal turned clockwise).
    pub friction_n: f64,
    pub condition: ContactCondition,
}

/// The settled state at one load fraction.
#[derive(Clone, Debug, PartialEq)]
pub struct LoadStep {
    pub load_fraction: f64,
    pub iterations: u32,
    /// The largest out-of-balance force left on a body.
    pub residual_n: f64,
    pub poses: Vec<BodyPose>,
    pub springs: Vec<SpringForce>,
    pub pins: Vec<PinForce>,
    pub contacts: Vec<ContactForce>,
    pub members: Vec<MemberForce>,
}

/// The inner forces of a member, along its present chord.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MemberForce {
    /// Positive when pulling.
    pub axial_n: f64,
    /// The force on the second end across the chord, along the chord turned
    /// counter-clockwise.
    pub shear_n: f64,
    /// The moment the member puts on the body at each end, counter-clockwise positive.
    pub end_moments_nmm: [f64; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    LiftsOff,
    Touches,
    StartsSlipping,
    StopsSlipping,
    GoesSlack,
    Tightens,
}

/// The first load fraction at which a contact or a pull-only spring changed what it does.
#[derive(Clone, Debug, PartialEq)]
pub struct StateChange {
    pub element: String,
    pub load_fraction: f64,
    pub change: Change,
}

/// How one body moves along a motion nothing resists, scaled so that its largest move is
/// at most 1 mm (turns count as the arc at the body's size).
#[derive(Clone, Debug, PartialEq)]
pub struct BodyMotion {
    pub body: String,
    pub centre_mm: [f64; 2],
    pub translation: [f64; 2],
    pub rotation_rad: f64,
}

impl BodyMotion {
    /// How the point drawn at `drawn_mm` on this body moves along the motion.
    #[must_use]
    pub fn motion_of(&self, drawn_mm: [f64; 2]) -> [f64; 2] {
        [
            self.translation[0] - self.rotation_rad * (drawn_mm[1] - self.centre_mm[1]),
            self.translation[1] + self.rotation_rad * (drawn_mm[0] - self.centre_mm[0]),
        ]
    }
}

/// "It moves here": a motion of some bodies that nothing resists at this load.
#[derive(Clone, Debug, PartialEq)]
pub struct FreeMotion {
    pub load_fraction: f64,
    pub bodies: Vec<BodyMotion>,
    /// Contacts sliding when the motion appeared.
    pub slipping: Vec<String>,
}

/// A load step that did not settle: the result is unknown.
#[derive(Clone, Debug, PartialEq)]
pub struct NotConverged {
    pub load_fraction: f64,
    pub iterations: u32,
    pub residual_n: f64,
    /// Contacts and springs that kept switching between states.
    pub switching: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Settled,
    Moves(FreeMotion),
    Unknown(NotConverged),
}

#[derive(Clone, Debug, PartialEq)]
pub struct MechanismSolution {
    /// Every settled step, from 0 % up to the last one that settled.
    pub steps: Vec<LoadStep>,
    pub changes: Vec<StateChange>,
    pub outcome: Outcome,
}

/// Times one element may switch within a step before the step is unknown.
const MAX_SWITCHES: u32 = 4;
const MAX_ACTIVE_SET_ROUNDS: u32 = 25;
const MAX_TURN_PER_ITERATION_RAD: f64 = 0.2;

/// Settles the mechanism at 0 % of the ramped loads and then at each load step up to 100 %.
pub fn solve_planar_mechanism(
    model: &PlanarMechanism,
    settings: &SolveSettings,
) -> Result<MechanismSolution, MechanismInputError> {
    input::validate(model, settings)?;
    let system = System::new(model);
    let mut moves = vec![0.0; system.unknowns()];
    let mut states = system.initial_states(&moves);
    let mut solution = MechanismSolution {
        steps: Vec::new(),
        changes: Vec::new(),
        outcome: Outcome::Settled,
    };
    for step in 0..=settings.load_steps {
        let fraction = f64::from(step) / f64::from(settings.load_steps);
        let before = states.clone();
        system.stick_slipping(&moves, &mut states);
        let settled = settle(&system, &mut moves, &mut states, fraction, settings);
        record_changes(model, &before, &states, fraction, &mut solution.changes);
        match settled {
            Settle::Settled {
                iterations,
                residual_n,
            } => solution
                .steps
                .push(system.load_step(&moves, &states, fraction, iterations, residual_n)),
            Settle::Moves(mode) => {
                solution.outcome = Outcome::Moves(system.free_motion(&mode, fraction, &states));
                return Ok(solution);
            }
            Settle::Unknown(unknown) => {
                solution.outcome = Outcome::Unknown(NotConverged {
                    load_fraction: fraction,
                    ..unknown
                });
                return Ok(solution);
            }
        }
    }
    Ok(solution)
}

enum Settle {
    Settled { iterations: u32, residual_n: f64 },
    Moves(Vec<f64>),
    Unknown(NotConverged),
}

enum Newton {
    Settled {
        moves: Vec<f64>,
        iterations: u32,
        residual_n: f64,
    },
    Moves(Vec<f64>),
    Unknown {
        iterations: u32,
        residual_n: f64,
    },
}

/// Newton solves under a fixed active set, repeated until the active set agrees with the
/// settled state.
fn settle(
    system: &System<'_>,
    moves: &mut Vec<f64>,
    states: &mut States,
    fraction: f64,
    settings: &SolveSettings,
) -> Settle {
    let names = system.element_names();
    let mut switches = vec![0_u32; names.len()];
    let mut iterations = 0;
    let mut residual_n = 0.0;
    for _ in 0..MAX_ACTIVE_SET_ROUNDS {
        match newton(system, moves, states, fraction, settings.max_iterations) {
            Newton::Settled {
                moves: settled,
                iterations: used,
                residual_n: left,
            } => {
                iterations += used;
                residual_n = left;
                *moves = settled;
                let changed = system.update(moves, states);
                if changed.is_empty() {
                    return Settle::Settled {
                        iterations,
                        residual_n,
                    };
                }
                for element in changed {
                    switches[element] += 1;
                }
                if switches.iter().any(|count| *count > MAX_SWITCHES) {
                    break;
                }
            }
            Newton::Moves(mode) => return Settle::Moves(mode),
            Newton::Unknown {
                iterations: used,
                residual_n,
            } => {
                return Settle::Unknown(NotConverged {
                    load_fraction: fraction,
                    iterations: iterations + used,
                    residual_n,
                    switching: Vec::new(),
                });
            }
        }
    }
    Settle::Unknown(NotConverged {
        load_fraction: fraction,
        iterations,
        residual_n,
        switching: names
            .iter()
            .zip(&switches)
            .filter(|(_, count)| **count > 1)
            .map(|(name, _)| (*name).to_owned())
            .collect(),
    })
}

fn newton(
    system: &System<'_>,
    start: &[f64],
    states: &States,
    fraction: f64,
    max_iterations: u32,
) -> Newton {
    let tolerance = system.tolerance_n();
    let mut moves = start.to_vec();
    let mut iteration = 0;
    loop {
        let residual = system.residual(&moves, states, fraction);
        let size = largest(&residual);
        let jacobian = system.jacobian(&moves, states, fraction);
        let singular = System::singular_stiffness(&jacobian);
        // A balance that the loads push further away from as soon as it moves is "it moves
        // here", like a motion nothing resists: past its tip-over angle a cart balanced on
        // its lower wheel would otherwise settle there or be pushed back into the ground.
        // With a contact sliding the stiffness is not symmetric and this test does not apply.
        if size <= tolerance
            && !states.any_slipping()
            && let Some(mode) = dense::unstable_motion(&jacobian, singular)
        {
            return Newton::Moves(mode);
        }
        let rhs = residual.iter().map(|value| -value).collect();
        let step = match dense::solve(jacobian, rhs, singular) {
            Solved::Singular(mode) => return Newton::Moves(mode),
            Solved::Step(step) => step,
        };
        if size <= tolerance {
            return Newton::Settled {
                moves,
                iterations: iteration,
                residual_n: size,
            };
        }
        if iteration >= max_iterations {
            return Newton::Unknown {
                iterations: iteration,
                residual_n: size,
            };
        }
        // No line search on the out-of-balance force: a full step that turns a pinned body
        // leaves its pin apart by the square of the turn, which the stiff pin multiplies
        // into a large force the next step removes. Only the turn per step is limited.
        let share = (MAX_TURN_PER_ITERATION_RAD / system.largest_turn(&step)).min(1.0);
        for (value, change) in moves.iter_mut().zip(&step) {
            *value += share * change;
        }
        iteration += 1;
    }
}

fn largest(values: &[f64]) -> f64 {
    values
        .iter()
        .fold(0.0_f64, |most, value| most.max(value.abs()))
}

fn record_changes(
    model: &PlanarMechanism,
    before: &States,
    after: &States,
    load_fraction: f64,
    changes: &mut Vec<StateChange>,
) {
    for ((contact, old), new) in model
        .contacts
        .iter()
        .zip(&before.contacts)
        .zip(&after.contacts)
    {
        let change = match (old.condition(), new.condition()) {
            (ContactCondition::Holds | ContactCondition::Slips, ContactCondition::Lifted) => {
                Some(Change::LiftsOff)
            }
            (ContactCondition::Lifted, ContactCondition::Holds | ContactCondition::Slips) => {
                Some(Change::Touches)
            }
            (ContactCondition::Holds, ContactCondition::Slips) => Some(Change::StartsSlipping),
            (ContactCondition::Slips, ContactCondition::Holds) => Some(Change::StopsSlipping),
            _ => None,
        };
        if let Some(change) = change {
            changes.push(StateChange {
                element: contact.name.clone(),
                load_fraction,
                change,
            });
        }
    }
    for ((spring, old), new) in model.springs.iter().zip(&before.slack).zip(&after.slack) {
        let change = match (old, new) {
            (false, true) => Some(Change::GoesSlack),
            (true, false) => Some(Change::Tightens),
            _ => None,
        };
        if let Some(change) = change {
            changes.push(StateChange {
                element: spring.name.clone(),
                load_fraction,
                change,
            });
        }
    }
}
