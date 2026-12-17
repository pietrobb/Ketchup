//! The equilibrium equations of a planar mechanism: where each point is for given body
//! moves, what every spring, pin and contact pushes with, and the out-of-balance force on
//! every body. Each body has three unknowns: its move along x and z and its turn, the turn
//! stored as the arc it sweeps at the body's size (`arm`), so that all three are in mm and
//! their stiffnesses compare.

use super::member::{MemberLoads, bending_stiffness, drawn_length, member_loads};
use super::{
    Anchor, BodyMotion, BodyPose, Carries, ContactCondition, ContactForce, FreeMotion, LoadStep,
    PinForce, PlanarLoad, PlanarMechanism, PlanarPoint, SpringForce,
};
use ketchup_geometry::linalg::{cross2, dot2, sub2};
use ketchup_model::tolerance::{FINITE_DIFFERENCE_STEP, NEGLIGIBLE, ROUNDING};

const DOFS: usize = 3;
/// Pins and closed contacts are this many times stiffer than the stiffest spring or member
/// bending (a member's stretch is far stiffer still and is left out).
const PENALTY_FACTOR: f64 = 1.0e5;

/// What a contact does within one Newton solve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum ContactState {
    Open,
    /// Held sideways at the place along the surface where it last stuck.
    Stick {
        along_mm: f64,
    },
    /// Sliding: friction μ·N along the surface's tangent times `direction` (±1).
    Slip {
        direction: f64,
    },
    /// Closed, with no friction.
    Frictionless,
}

impl ContactState {
    pub(super) fn condition(self) -> ContactCondition {
        match self {
            Self::Open => ContactCondition::Lifted,
            Self::Stick { .. } | Self::Frictionless => ContactCondition::Holds,
            Self::Slip { .. } => ContactCondition::Slips,
        }
    }
}

/// The active set: what each contact does and which pull-only springs are slack.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct States {
    pub(super) contacts: Vec<ContactState>,
    pub(super) slack: Vec<bool>,
}

impl States {
    /// Whether a contact slides: its friction follows its normal force, so the tangent
    /// stiffness is not symmetric.
    pub(super) fn any_slipping(&self) -> bool {
        self.contacts
            .iter()
            .any(|state| matches!(state, ContactState::Slip { .. }))
    }
}

pub(super) struct System<'a> {
    model: &'a PlanarMechanism,
    arms: Vec<f64>,
    penalty: f64,
    length_scale: f64,
    force_scale: f64,
    stiffness_scale: f64,
}

struct ContactPlace {
    point: [f64; 2],
    normal: [f64; 2],
    tangent: [f64; 2],
    gap_mm: f64,
    along_mm: f64,
}

struct Tension {
    tension_n: f64,
    length_mm: f64,
    ends: [[f64; 2]; 2],
    direction: [f64; 2],
}

impl<'a> System<'a> {
    pub(super) fn new(model: &'a PlanarMechanism) -> Self {
        let points = body_points(model);
        // A member's end turns its body against the member's bending, so the member's
        // length is an arm of that body too: a frame's joints are often bare points.
        let member_ends: Vec<(Anchor, f64)> = model
            .members
            .iter()
            .flat_map(|member| member.ends.map(|end| (end.on, drawn_length(member))))
            .collect();
        let arms = model
            .bodies
            .iter()
            .enumerate()
            .map(|(index, body)| {
                let on = Anchor::Body(index);
                points
                    .iter()
                    .filter(|(at, _)| *at == on)
                    .map(|(_, point)| distance(*point, body.centre_mm))
                    .chain(
                        member_ends
                            .iter()
                            .filter(|(at, _)| *at == on)
                            .map(|(_, length)| *length),
                    )
                    .fold(1.0, f64::max)
            })
            .collect();
        let length_scale = points
            .iter()
            .map(|(_, point)| point)
            .chain(model.bodies.iter().map(|body| &body.centre_mm))
            .flat_map(|point| point.iter())
            .fold(1.0, |largest: f64, value| largest.max(value.abs()));
        let stiffest = model
            .springs
            .iter()
            .map(|spring| spring.stiffness_n_per_mm)
            .chain(model.members.iter().map(bending_stiffness))
            .fold(1.0, f64::max);
        let penalty = PENALTY_FACTOR * stiffest;
        let stiffness_scale = if model.pins.is_empty() && model.contacts.is_empty() {
            stiffest
        } else {
            penalty
        };
        let force_scale = 1.0
            + model
                .permanent_loads
                .iter()
                .chain(&model.ramped_loads)
                .map(|load| {
                    let [x, z] = load_force(load);
                    x.hypot(z)
                })
                .sum::<f64>();
        Self {
            model,
            arms,
            penalty,
            length_scale,
            force_scale,
            stiffness_scale,
        }
    }

    pub(super) fn unknowns(&self) -> usize {
        DOFS * self.model.bodies.len()
    }

    /// The out-of-balance force below which a body counts as settled.
    pub(super) fn tolerance_n(&self) -> f64 {
        (ROUNDING * self.force_scale).max(NEGLIGIBLE * self.stiffness_scale * self.length_scale)
    }

    /// A pivot below this is a motion nothing resists. The Jacobian's central differences
    /// carry about `ε / FINITE_DIFFERENCE_STEP` of its largest entry as noise, a tenth of
    /// this; anything stiffer is real, such as a soft spring under a stiff frame.
    pub(super) fn singular_stiffness(jacobian: &[Vec<f64>]) -> f64 {
        let largest = jacobian
            .iter()
            .flatten()
            .fold(0.0_f64, |most, value| most.max(value.abs()));
        ROUNDING * largest
    }

    /// The largest turn of any body in `moves`, in rad.
    pub(super) fn largest_turn(&self, moves: &[f64]) -> f64 {
        (0..self.arms.len())
            .map(|body| self.turn(moves, body).abs())
            .fold(0.0, f64::max)
    }

    fn turn(&self, moves: &[f64], body: usize) -> f64 {
        moves[DOFS * body + 2] / self.arms[body]
    }

    fn moved_centre(&self, moves: &[f64], body: usize) -> [f64; 2] {
        let centre = self.model.bodies[body].centre_mm;
        [
            centre[0] + moves[DOFS * body],
            centre[1] + moves[DOFS * body + 1],
        ]
    }

    fn place(&self, moves: &[f64], point: PlanarPoint) -> [f64; 2] {
        match point.on {
            Anchor::Ground => point.at_mm,
            Anchor::Body(body) => {
                let offset = rotated(
                    sub2(point.at_mm, self.model.bodies[body].centre_mm),
                    self.turn(moves, body),
                );
                let centre = self.moved_centre(moves, body);
                [centre[0] + offset[0], centre[1] + offset[1]]
            }
        }
    }

    /// Adds `force` acting at the moved point `at` of `on` to the body's three equations.
    fn push(&self, balance: &mut [f64], moves: &[f64], on: Anchor, at: [f64; 2], force: [f64; 2]) {
        if let Anchor::Body(body) = on {
            let arm = sub2(at, self.moved_centre(moves, body));
            balance[DOFS * body] += force[0];
            balance[DOFS * body + 1] += force[1];
            balance[DOFS * body + 2] += cross2(arm, force) / self.arms[body];
        }
    }

    /// Adds a moment (N·mm, counter-clockwise) to the body's turning equation.
    fn push_moment(&self, balance: &mut [f64], on: Anchor, moment_nmm: f64) {
        if let Anchor::Body(body) = on {
            balance[DOFS * body + 2] += moment_nmm / self.arms[body];
        }
    }

    fn anchor_turn(&self, moves: &[f64], on: Anchor) -> f64 {
        match on {
            Anchor::Ground => 0.0,
            Anchor::Body(body) => self.turn(moves, body),
        }
    }

    fn member_loads(&self, moves: &[f64], index: usize) -> MemberLoads {
        let member = &self.model.members[index];
        member_loads(
            member,
            member.ends.map(|end| self.place(moves, end)),
            member.ends.map(|end| self.anchor_turn(moves, end.on)),
        )
    }

    fn tension(&self, moves: &[f64], index: usize, slack: bool) -> Tension {
        let spring = &self.model.springs[index];
        let ends = spring.ends.map(|end| self.place(moves, end));
        let span = sub2(ends[1], ends[0]);
        let length_mm = span[0].hypot(span[1]);
        let direction = if length_mm > 0.0 {
            [span[0] / length_mm, span[1] / length_mm]
        } else {
            [0.0, 0.0]
        };
        let tension_n = if slack && spring.carries == Carries::PullOnly {
            0.0
        } else {
            spring.stiffness_n_per_mm * (length_mm - spring.free_length_mm)
        };
        Tension {
            tension_n,
            length_mm,
            ends,
            direction,
        }
    }

    fn pin_force(&self, moves: &[f64], index: usize) -> [[f64; 2]; 2] {
        let pin = &self.model.pins[index];
        let [first, second] = pin.ends.map(|end| self.place(moves, end));
        let gap = sub2(first, second);
        [
            [-self.penalty * gap[0], -self.penalty * gap[1]],
            [self.penalty * gap[0], self.penalty * gap[1]],
        ]
    }

    fn contact_place(&self, moves: &[f64], index: usize) -> ContactPlace {
        let contact = &self.model.contacts[index];
        let point = self.place(moves, contact.point);
        let surface = self.place(moves, contact.surface);
        let turn = self.anchor_turn(moves, contact.surface.on);
        let size = contact.normal[0].hypot(contact.normal[1]);
        let normal = rotated([contact.normal[0] / size, contact.normal[1] / size], turn);
        let tangent = [normal[1], -normal[0]];
        let offset = sub2(point, surface);
        ContactPlace {
            point,
            normal,
            tangent,
            gap_mm: dot2(normal, offset),
            along_mm: dot2(tangent, offset),
        }
    }

    /// The normal force (pushing apart when positive) and the friction along the tangent.
    fn reaction(&self, place: &ContactPlace, state: ContactState, friction: f64) -> [f64; 2] {
        let normal = -self.penalty * place.gap_mm;
        match state {
            ContactState::Open => [0.0, 0.0],
            ContactState::Frictionless => [normal, 0.0],
            ContactState::Stick { along_mm } => {
                [normal, -self.penalty * (place.along_mm - along_mm)]
            }
            ContactState::Slip { direction } => [normal, direction * friction * normal],
        }
    }

    pub(super) fn residual(&self, moves: &[f64], states: &States, fraction: f64) -> Vec<f64> {
        let mut balance = vec![0.0; self.unknowns()];
        for (index, spring) in self.model.springs.iter().enumerate() {
            let pull = self.tension(moves, index, states.slack[index]);
            let force = [
                pull.tension_n * pull.direction[0],
                pull.tension_n * pull.direction[1],
            ];
            self.push(&mut balance, moves, spring.ends[0].on, pull.ends[0], force);
            self.push(
                &mut balance,
                moves,
                spring.ends[1].on,
                pull.ends[1],
                [-force[0], -force[1]],
            );
        }
        for (index, pin) in self.model.pins.iter().enumerate() {
            let forces = self.pin_force(moves, index);
            for (end, force) in pin.ends.iter().zip(forces) {
                let at = self.place(moves, *end);
                self.push(&mut balance, moves, end.on, at, force);
            }
        }
        for (index, contact) in self.model.contacts.iter().enumerate() {
            let place = self.contact_place(moves, index);
            let [normal, friction] =
                self.reaction(&place, states.contacts[index], contact.friction_coefficient);
            let force = [
                normal * place.normal[0] + friction * place.tangent[0],
                normal * place.normal[1] + friction * place.tangent[1],
            ];
            self.push(&mut balance, moves, contact.point.on, place.point, force);
            self.push(
                &mut balance,
                moves,
                contact.surface.on,
                place.point,
                [-force[0], -force[1]],
            );
        }
        for (index, member) in self.model.members.iter().enumerate() {
            let loads = self.member_loads(moves, index);
            for ((end, force), moment) in member
                .ends
                .iter()
                .zip(loads.end_forces_n)
                .zip(loads.force.end_moments_nmm)
            {
                let at = self.place(moves, *end);
                self.push(&mut balance, moves, end.on, at, force);
                self.push_moment(&mut balance, end.on, moment);
            }
        }
        for (loads, factor) in [
            (&self.model.permanent_loads, 1.0),
            (&self.model.ramped_loads, fraction),
        ] {
            for load in loads {
                let (body, at_mm) = load_place(load);
                let on = Anchor::Body(body);
                let at = self.place(moves, PlanarPoint { on, at_mm });
                let [x, z] = load_force(load);
                self.push(&mut balance, moves, on, at, [factor * x, factor * z]);
            }
        }
        balance
    }

    /// The tangent stiffness `∂residual/∂moves` by central differences.
    pub(super) fn jacobian(&self, moves: &[f64], states: &States, fraction: f64) -> Vec<Vec<f64>> {
        let step = FINITE_DIFFERENCE_STEP * self.length_scale;
        let columns: Vec<Vec<f64>> = (0..moves.len())
            .map(|unknown| {
                let mut ahead = moves.to_vec();
                ahead[unknown] += step;
                let mut behind = moves.to_vec();
                behind[unknown] -= step;
                let forward = self.residual(&ahead, states, fraction);
                let backward = self.residual(&behind, states, fraction);
                forward
                    .iter()
                    .zip(&backward)
                    .map(|(ahead, behind)| (ahead - behind) / (2.0 * step))
                    .collect()
            })
            .collect();
        (0..moves.len())
            .map(|row| columns.iter().map(|column| column[row]).collect())
            .collect()
    }

    /// Contacts touching in the drawn pose start closed and stuck where they are; a
    /// pull-only spring shorter than its free length starts slack.
    pub(super) fn initial_states(&self, moves: &[f64]) -> States {
        let contacts = (0..self.model.contacts.len())
            .map(|index| {
                let place = self.contact_place(moves, index);
                if place.gap_mm > ROUNDING * self.length_scale {
                    ContactState::Open
                } else {
                    self.closed(index, place.along_mm)
                }
            })
            .collect();
        let slack = (0..self.model.springs.len())
            .map(|index| {
                let spring = &self.model.springs[index];
                spring.carries == Carries::PullOnly
                    && self.tension(moves, index, false).length_mm < spring.free_length_mm
            })
            .collect();
        States { contacts, slack }
    }

    fn closed(&self, index: usize, along_mm: f64) -> ContactState {
        if self.model.contacts[index].friction_coefficient > 0.0 {
            ContactState::Stick { along_mm }
        } else {
            ContactState::Frictionless
        }
    }

    /// At the start of a load step a sliding contact sticks again where it is now; the
    /// active set lets it slide again if the new load asks for it.
    pub(super) fn stick_slipping(&self, moves: &[f64], states: &mut States) {
        for (index, state) in states.contacts.iter_mut().enumerate() {
            if let ContactState::Slip { .. } = state {
                *state = ContactState::Stick {
                    along_mm: self.contact_place(moves, index).along_mm,
                };
            }
        }
    }

    /// Updates the active set to the settled `moves`; returns the elements that changed,
    /// contacts first, then springs offset by the number of contacts.
    pub(super) fn update(&self, moves: &[f64], states: &mut States) -> Vec<usize> {
        let force_tolerance = ROUNDING * self.force_scale;
        let length_tolerance = NEGLIGIBLE * self.length_scale;
        let mut changed = Vec::new();
        for (index, contact) in self.model.contacts.iter().enumerate() {
            let place = self.contact_place(moves, index);
            let state = states.contacts[index];
            let [normal, friction] = self.reaction(&place, state, contact.friction_coefficient);
            let next = match state {
                ContactState::Open if place.gap_mm < -length_tolerance => {
                    self.closed(index, place.along_mm)
                }
                ContactState::Open => state,
                _ if normal < -force_tolerance => ContactState::Open,
                ContactState::Stick { .. }
                    if friction.abs() > contact.friction_coefficient * normal + force_tolerance =>
                {
                    ContactState::Slip {
                        direction: friction.signum(),
                    }
                }
                _ => state,
            };
            if next != state {
                states.contacts[index] = next;
                changed.push(index);
            }
        }
        let contacts = self.model.contacts.len();
        for (index, spring) in self.model.springs.iter().enumerate() {
            if spring.carries != Carries::PullOnly {
                continue;
            }
            let slack = states.slack[index];
            let pull = self.tension(moves, index, false);
            let next_slack = if slack {
                pull.length_mm <= spring.free_length_mm + length_tolerance
            } else {
                pull.tension_n < -force_tolerance
            };
            if next_slack != slack {
                states.slack[index] = next_slack;
                changed.push(contacts + index);
            }
        }
        changed
    }

    /// The names of the elements in the numbering of [`System::update`].
    pub(super) fn element_names(&self) -> Vec<&'a str> {
        let model: &'a PlanarMechanism = self.model;
        model
            .contacts
            .iter()
            .map(|contact| contact.name.as_str())
            .chain(model.springs.iter().map(|spring| spring.name.as_str()))
            .collect()
    }

    pub(super) fn load_step(
        &self,
        moves: &[f64],
        states: &States,
        fraction: f64,
        iterations: u32,
        residual_n: f64,
    ) -> LoadStep {
        let poses = self
            .model
            .bodies
            .iter()
            .enumerate()
            .map(|(index, body)| BodyPose {
                centre_mm: body.centre_mm,
                displacement_mm: [moves[DOFS * index], moves[DOFS * index + 1]],
                rotation_rad: self.turn(moves, index),
            })
            .collect();
        let springs = (0..self.model.springs.len())
            .map(|index| {
                let slack = states.slack[index];
                let pull = self.tension(moves, index, slack);
                SpringForce {
                    tension_n: pull.tension_n,
                    length_mm: pull.length_mm,
                    slack,
                }
            })
            .collect();
        let pins = (0..self.model.pins.len())
            .map(|index| PinForce {
                force_on_second_n: self.pin_force(moves, index)[1],
            })
            .collect();
        let contacts = self
            .model
            .contacts
            .iter()
            .enumerate()
            .map(|(index, contact)| {
                let state = states.contacts[index];
                let place = self.contact_place(moves, index);
                let [normal_n, friction_n] =
                    self.reaction(&place, state, contact.friction_coefficient);
                ContactForce {
                    normal_n,
                    friction_n,
                    condition: state.condition(),
                }
            })
            .collect();
        let members = (0..self.model.members.len())
            .map(|index| self.member_loads(moves, index).force)
            .collect();
        LoadStep {
            load_fraction: fraction,
            iterations,
            residual_n,
            poses,
            springs,
            pins,
            contacts,
            members,
        }
    }

    pub(super) fn free_motion(&self, mode: &[f64], fraction: f64, states: &States) -> FreeMotion {
        let bodies = self
            .model
            .bodies
            .iter()
            .enumerate()
            .filter(|(index, _)| {
                mode[DOFS * index..DOFS * index + DOFS]
                    .iter()
                    .any(|value| value.abs() > ROUNDING)
            })
            .map(|(index, body)| BodyMotion {
                body: body.name.clone(),
                centre_mm: body.centre_mm,
                translation: [mode[DOFS * index], mode[DOFS * index + 1]],
                rotation_rad: mode[DOFS * index + 2] / self.arms[index],
            })
            .collect();
        let slipping = self
            .model
            .contacts
            .iter()
            .zip(&states.contacts)
            .filter(|(_, state)| matches!(state, ContactState::Slip { .. }))
            .map(|(contact, _)| contact.name.clone())
            .collect();
        FreeMotion {
            load_fraction: fraction,
            bodies,
            slipping,
        }
    }
}

/// Every point given on a body, with the body it is on.
fn body_points(model: &PlanarMechanism) -> Vec<(Anchor, [f64; 2])> {
    let ends = model
        .springs
        .iter()
        .flat_map(|spring| spring.ends)
        .chain(model.pins.iter().flat_map(|pin| pin.ends))
        .chain(model.members.iter().flat_map(|member| member.ends))
        .chain(
            model
                .contacts
                .iter()
                .flat_map(|contact| [contact.point, contact.surface]),
        )
        .map(|point| (point.on, point.at_mm));
    let loads = model
        .permanent_loads
        .iter()
        .chain(&model.ramped_loads)
        .map(|load| {
            let (body, at) = load_place(load);
            (Anchor::Body(body), at)
        });
    ends.chain(loads).collect()
}

fn load_place(load: &PlanarLoad) -> (usize, [f64; 2]) {
    match load {
        PlanarLoad::Force { body, at_mm, .. } => (*body, *at_mm),
        PlanarLoad::Weight {
            body,
            centre_of_mass_mm,
            ..
        } => (*body, *centre_of_mass_mm),
    }
}

/// The load in N: a weight is its mass times gravity.
fn load_force(load: &PlanarLoad) -> [f64; 2] {
    match load {
        PlanarLoad::Force { force_n, .. } => *force_n,
        PlanarLoad::Weight {
            mass_kg,
            gravity_m_per_s2,
            ..
        } => [mass_kg * gravity_m_per_s2[0], mass_kg * gravity_m_per_s2[1]],
    }
}

fn rotated(vector: [f64; 2], angle: f64) -> [f64; 2] {
    let (sine, cosine) = angle.sin_cos();
    [
        cosine * vector[0] - sine * vector[1],
        sine * vector[0] + cosine * vector[1],
    ]
}

fn distance(left: [f64; 2], right: [f64; 2]) -> f64 {
    let span = sub2(left, right);
    span[0].hypot(span[1])
}
