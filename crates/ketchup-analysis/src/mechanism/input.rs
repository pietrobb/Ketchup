//! What a planar mechanism must satisfy before it is solved. Every problem is listed at
//! once, so the caller fixes them in one go.

use super::member::drawn_length;
use super::{Anchor, PlanarLoad, PlanarMechanism, PlanarPoint, SolveSettings};
use ketchup_geometry::linalg::dot2;

#[derive(Clone, Debug, PartialEq)]
pub enum InputProblem {
    NoBodies,
    NoLoadSteps,
    UnknownBody {
        element: String,
        body: usize,
    },
    GroundToGround {
        element: String,
    },
    NotFinite {
        element: String,
        quantity: &'static str,
    },
    NotPositive {
        element: String,
        quantity: &'static str,
        value: f64,
    },
    NoNormal {
        element: String,
    },
    NegativeFriction {
        element: String,
        value: f64,
    },
    /// A member with both ends on one body bends nothing.
    OneBody {
        element: String,
    },
    /// A slope check must lean the ground by more than 0° and less than 90°.
    SteepestSlope {
        value_rad: f64,
    },
}

/// Every problem of a mechanism that keeps it from being solved.
#[derive(Clone, Debug, PartialEq)]
pub struct MechanismInputError {
    pub problems: Vec<InputProblem>,
}

impl std::fmt::Display for InputProblem {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoBodies => write!(
                formatter,
                "the mechanism has no moving body; add at least one part that can move"
            ),
            Self::NoLoadSteps => write!(
                formatter,
                "the load is applied in 0 steps; apply it in at least 1 step"
            ),
            Self::UnknownBody { element, body } => write!(
                formatter,
                "\"{element}\" is attached to body {body}, which the mechanism does not have; \
                 attach it to one of its bodies or to the ground"
            ),
            Self::GroundToGround { element } => write!(
                formatter,
                "both ends of \"{element}\" are on the ground, so it holds nothing; attach one \
                 end to a moving body"
            ),
            Self::NotFinite { element, quantity } => write!(
                formatter,
                "the {quantity} of \"{element}\" is not a finite number; enter a finite value"
            ),
            Self::NotPositive {
                element,
                quantity,
                value,
            } => write!(
                formatter,
                "the {quantity} of \"{element}\" is {value}; it must be greater than zero"
            ),
            Self::NoNormal { element } => write!(
                formatter,
                "the contact surface of \"{element}\" has no direction (its normal is zero); \
                 give the direction in which the surface pushes"
            ),
            Self::NegativeFriction { element, value } => write!(
                formatter,
                "the friction coefficient of \"{element}\" is {value}; it must be 0 or more"
            ),
            Self::OneBody { element } => write!(
                formatter,
                "both ends of \"{element}\" are on the same part, so it bends nothing; attach \
                 its ends to two different parts or to a part and the ground"
            ),
            Self::SteepestSlope { value_rad } => write!(
                formatter,
                "the steepest slope to check is {}°; it must be more than 0° and less than 90°",
                value_rad.to_degrees()
            ),
        }
    }
}

impl std::fmt::Display for MechanismInputError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "the mechanism cannot be solved:")?;
        for problem in &self.problems {
            write!(formatter, " {problem};")?;
        }
        Ok(())
    }
}

impl std::error::Error for MechanismInputError {}

pub(super) fn validate(
    model: &PlanarMechanism,
    settings: &SolveSettings,
) -> Result<(), MechanismInputError> {
    let mut problems = Vec::new();
    if model.bodies.is_empty() {
        problems.push(InputProblem::NoBodies);
    }
    if settings.load_steps == 0 {
        problems.push(InputProblem::NoLoadSteps);
    }
    let bodies = model.bodies.len();
    for body in &model.bodies {
        finite(&mut problems, &body.name, "centre", &body.centre_mm);
    }
    for spring in &model.springs {
        ends(&mut problems, &spring.name, &spring.ends, bodies);
        positive(
            &mut problems,
            &spring.name,
            "stiffness",
            spring.stiffness_n_per_mm,
        );
        positive(
            &mut problems,
            &spring.name,
            "free length",
            spring.free_length_mm,
        );
    }
    for pin in &model.pins {
        ends(&mut problems, &pin.name, &pin.ends, bodies);
    }
    for contact in &model.contacts {
        let name = &contact.name;
        ends(
            &mut problems,
            name,
            &[contact.point, contact.surface],
            bodies,
        );
        finite(&mut problems, name, "normal", &contact.normal);
        if contact.normal.iter().all(|value| value.is_finite())
            && dot2(contact.normal, contact.normal) <= f64::EPSILON
        {
            problems.push(InputProblem::NoNormal {
                element: name.clone(),
            });
        }
        if !contact.friction_coefficient.is_finite() {
            problems.push(not_finite(name, "friction coefficient"));
        } else if contact.friction_coefficient < 0.0 {
            problems.push(InputProblem::NegativeFriction {
                element: name.clone(),
                value: contact.friction_coefficient,
            });
        }
    }
    for member in &model.members {
        let name = &member.name;
        ends(&mut problems, name, &member.ends, bodies);
        if let [Anchor::Body(first), Anchor::Body(second)] = member.ends.map(|end| end.on)
            && first == second
        {
            problems.push(InputProblem::OneBody {
                element: name.clone(),
            });
        }
        if member
            .ends
            .iter()
            .all(|end| end.at_mm.iter().all(|value| value.is_finite()))
        {
            positive(&mut problems, name, "length", drawn_length(member));
        }
        positive(
            &mut problems,
            name,
            "Young's modulus",
            member.youngs_modulus_n_per_mm2,
        );
        positive(&mut problems, name, "cross-section area", member.area_mm2);
        positive(
            &mut problems,
            name,
            "second moment of area",
            member.second_moment_mm4,
        );
    }
    for (kind, loads) in [
        ("permanent", &model.permanent_loads),
        ("ramped", &model.ramped_loads),
    ] {
        for (index, load) in loads.iter().enumerate() {
            load_problems(
                &mut problems,
                &format!("{kind} load {}", index + 1),
                load,
                bodies,
            );
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(MechanismInputError { problems })
    }
}

fn load_problems(problems: &mut Vec<InputProblem>, name: &str, load: &PlanarLoad, bodies: usize) {
    match load {
        PlanarLoad::Force {
            body,
            at_mm,
            force_n,
        } => {
            known_body(problems, name, *body, bodies);
            finite(problems, name, "point", at_mm);
            finite(problems, name, "force", force_n);
        }
        PlanarLoad::Weight {
            body,
            centre_of_mass_mm,
            mass_kg,
            gravity_m_per_s2,
        } => {
            known_body(problems, name, *body, bodies);
            finite(problems, name, "centre of mass", centre_of_mass_mm);
            positive(problems, name, "mass", *mass_kg);
            finite(problems, name, "gravity", gravity_m_per_s2);
        }
    }
}

fn ends(problems: &mut Vec<InputProblem>, name: &str, ends: &[PlanarPoint; 2], bodies: usize) {
    for end in ends {
        if let Anchor::Body(body) = end.on {
            known_body(problems, name, body, bodies);
        }
        finite(problems, name, "attachment point", &end.at_mm);
    }
    if ends.iter().all(|end| end.on == Anchor::Ground) {
        problems.push(InputProblem::GroundToGround {
            element: name.to_owned(),
        });
    }
}

fn known_body(problems: &mut Vec<InputProblem>, name: &str, body: usize, bodies: usize) {
    if body >= bodies {
        problems.push(InputProblem::UnknownBody {
            element: name.to_owned(),
            body,
        });
    }
}

fn finite(problems: &mut Vec<InputProblem>, name: &str, quantity: &'static str, values: &[f64]) {
    if !values.iter().all(|value| value.is_finite()) {
        problems.push(not_finite(name, quantity));
    }
}

pub(super) fn positive(
    problems: &mut Vec<InputProblem>,
    name: &str,
    quantity: &'static str,
    value: f64,
) {
    if !value.is_finite() {
        problems.push(not_finite(name, quantity));
    } else if value <= 0.0 {
        problems.push(InputProblem::NotPositive {
            element: name.to_owned(),
            quantity,
            value,
        });
    }
}

fn not_finite(name: &str, quantity: &'static str) -> InputProblem {
    InputProblem::NotFinite {
        element: name.to_owned(),
        quantity,
    }
}
