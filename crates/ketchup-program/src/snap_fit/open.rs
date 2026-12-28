//! Why a tongue is not evaluated.

use ketchup_analysis::fea_plane::PlaneError;
use std::fmt;

#[derive(Debug)]
pub(super) enum Open {
    /// The library's plastics cannot be read.
    Rules(serde_json::Error),
    NoPart(String),
    NoMaterial,
    UnknownPlastic {
        material: String,
        known: Vec<String>,
    },
    NoLayers,
    LayersAslant,
    TipOverRoot,
    /// The solid is not known where the section is taken.
    NotFollowed,
    NothingBetween,
    TooThick {
        thickness_mm: f64,
        length_mm: f64,
    },
    UnevenWidth {
        narrowest_mm: f64,
        widest_mm: f64,
    },
    TooLong,
    /// The section has more cells than can be counted.
    Grid(std::num::TryFromIntError),
    NotReached,
    Bending(PlaneError),
}

impl fmt::Display for Open {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Rules(error) => {
                write!(formatter, "the library's plastics cannot be read: {error}")
            }
            Self::NoPart(part) => write!(formatter, "the program has no part {part:?} any more"),
            Self::NoMaterial => formatter.write_str("the part has no material"),
            Self::UnknownPlastic { material, known } => write!(
                formatter,
                "no values for {material:?}; known are {}",
                known.join(", ")
            ),
            Self::NoLayers => {
                formatter.write_str("no layers=: the direction the part is printed in")
            }
            Self::LayersAslant => formatter.write_str(
                "the layers lie aslant to the tongue; the data sheets give values only along and \
                 across them",
            ),
            Self::TipOverRoot => formatter
                .write_str("the tip lies straight over the root in the direction of bending"),
            Self::NotFollowed => formatter.write_str(
                "the shape of the part is not followed there (a shell of a machined body, a swept \
                 or lofted body, or a pushed face)",
            ),
            Self::NothingBetween => formatter.write_str(
                "half way from root= to tip= there is no material beside the line between them",
            ),
            Self::TooThick {
                thickness_mm,
                length_mm,
            } => write!(
                formatter,
                "the tongue is {thickness_mm:.2} mm thick and only {length_mm:.2} mm long: it \
                 does not bend as a strip"
            ),
            Self::UnevenWidth {
                narrowest_mm,
                widest_mm,
            } => write!(
                formatter,
                "the tongue is {narrowest_mm:.2} to {widest_mm:.2} mm wide; only one of even \
                 width is calculated"
            ),
            Self::TooLong => {
                formatter.write_str("the tongue is too long for its thickness to be calculated")
            }
            Self::Grid(error) => write!(formatter, "the section has too many cells: {error}"),
            Self::NotReached => {
                formatter.write_str("the tongue does not reach from the root to the tip")
            }
            Self::Bending(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for Open {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Rules(error) => Some(error),
            Self::Grid(error) => Some(error),
            Self::Bending(error) => Some(error),
            _ => None,
        }
    }
}
