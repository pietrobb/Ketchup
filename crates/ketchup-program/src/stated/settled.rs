//! What a report found and does not tell as an issue, as what the program states
//! settles it.

use super::space::Smaller;
use crate::eval::{number_text, range_text};
use crate::measured::Measured;
use std::fmt;

/// What allows two parts to overlap.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Allowed {
    /// The volume of the joint of this name.
    Joint(String),
    Alternatives,
}

impl fmt::Display for Allowed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Joint(joint) => write!(f, "the volume of the joint {joint:?} allows it"),
            Self::Alternatives => {
                write!(f, "alternatives() allows it: only one of them is made")
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Settled {
    Gap {
        parts: [String; 2],
        /// `None` where it was not measured.
        gap_mm: Option<f64>,
        /// The conditions and joints that state it.
        by: Vec<String>,
    },
    Held {
        part: String,
        touches_none: bool,
        /// The part whose hold is declared, if it is another one.
        by: Option<String>,
        /// The declared floor it stands on; `None` where it is declared grounded.
        floor_mm: Option<f64>,
    },
    Overlap {
        parts: [String; 2],
        depth_mm: f64,
        by: Allowed,
    },
    Position {
        joint: String,
        position: f64,
        unit: &'static str,
        range: [f64; 2],
    },
    /// The shortest way the part has to move to be out of the space as it was.
    Space { smaller: Smaller, out_mm: f64 },
    Param {
        name: String,
        value: Measured,
        min: Option<f64>,
        max: Option<f64>,
    },
}

impl Settled {
    /// The number of what is there: how far apart the two are, how deep they overlap,
    /// or the position or value itself.
    pub fn measured(&self) -> Option<Measured> {
        match self {
            Self::Gap { gap_mm, .. } => gap_mm.map(|gap| Measured::of(gap, "mm")),
            Self::Overlap { depth_mm, .. } => Some(Measured::of(*depth_mm, "mm")),
            Self::Space { out_mm, .. } => Some(Measured::of(*out_mm, "mm")),
            Self::Position { position, unit, .. } => Some(Measured::of(*position, unit)),
            Self::Param { value, .. } => Some(value.clone()),
            Self::Held { .. } => None,
        }
    }
}

impl fmt::Display for Settled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Gap {
                parts: [a, b],
                gap_mm,
                by,
            } => {
                match gap_mm {
                    Some(gap) => write!(f, "{a} and {b} are {} mm apart", number_text(*gap))?,
                    None => write!(f, "how far apart {a} and {b} are was not measured")?,
                }
                write!(f, "; {}", by.join("; "))
            }
            Self::Held {
                part,
                touches_none,
                by,
                floor_mm,
            } => {
                write!(f, "{part} ")?;
                if *touches_none {
                    write!(f, "touches no other part and ")?;
                }
                let held = by.as_deref().unwrap_or("it");
                match floor_mm {
                    None => write!(f, "is held only because {held} is declared grounded"),
                    Some(floor) => write!(
                        f,
                        "is held only because the floor is declared at z = {} mm, where {held} stands",
                        number_text(*floor)
                    ),
                }
            }
            Self::Overlap {
                parts: [a, b],
                depth_mm,
                by,
            } => write!(
                f,
                "{a} and {b} overlap by {} mm; {by}",
                number_text(*depth_mm)
            ),
            Self::Space { smaller, out_mm } => write!(
                f,
                "{} would have to move {} mm to be out of {smaller}",
                smaller.part,
                number_text(Measured::of(*out_mm, "mm").value)
            ),
            Self::Position {
                joint,
                position,
                range: [from, to],
                ..
            } => write!(
                f,
                "joint {joint} position is {}; its range is {}",
                number_text(*position),
                range_text(Some(*from), Some(*to))
            ),
            Self::Param {
                name,
                value,
                min,
                max,
            } => write!(
                f,
                "param {name} is {}; its range is {}",
                number_text(value.value),
                range_text(*min, *max)
            ),
        }
    }
}
