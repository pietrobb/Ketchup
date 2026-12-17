//! A belt or chain drive that knows its length and centre distance, so it can go slack
//! or be too short (mechanism check A2).
//!
//! A [`crate::mechanical_coupling::AssemblyMotionCoupling`] of kind belt or chain is an
//! ideal ratio. With a [`FlexibleDrive`] it also has a chain of whole links or a belt of
//! a given pitch length, the centre distance it was installed at, and the sag and tension
//! its catalogue allows. [`FlexibleDrive::state_at`] then says, for any centre distance of
//! the two shafts, how much longer the loop is than the wheels need and how far the slack
//! span sags.

use crate::mechanical_coupling::AssemblyTransmissionKind;
use crate::tolerance::MAX_COORDINATE_MM;
use std::f64::consts::PI;

const MAX_LINKS: u32 = 1_000_000;
const MAX_TENSION_N: f64 = 1.0e9;
/// A loop this much shorter than the wheels need is taut, not too short: rounding.
const LENGTH_TOLERANCE_MM: f64 = 1.0e-6;

/// How long the loop is.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum FlexibleDriveLength {
    /// A roller chain of a whole number of links of one pitch, for example 08B: 12.7 mm.
    ChainLinks { pitch_mm: f64, links: u32 },
    /// A belt of this pitch length, as its catalogue names it.
    BeltLength { pitch_length_mm: f64 },
}

impl FlexibleDriveLength {
    #[must_use]
    pub fn length_mm(self) -> f64 {
        match self {
            Self::ChainLinks { pitch_mm, links } => pitch_mm * f64::from(links),
            Self::BeltLength { pitch_length_mm } => pitch_length_mm,
        }
    }

    fn is_valid(self) -> bool {
        match self {
            Self::ChainLinks { pitch_mm, links } => {
                positive_length(pitch_mm)
                    && (2..=MAX_LINKS).contains(&links)
                    && positive_length(self.length_mm())
            }
            Self::BeltLength { pitch_length_mm } => positive_length(pitch_length_mm),
        }
    }
}

/// The loop of a belt or chain coupling, the centre distance it was installed at and what
/// its catalogue allows.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FlexibleDrive {
    pub length: FlexibleDriveLength,
    /// The distance between the two shaft axes as the drive was fitted.
    pub installed_centre_distance_mm: f64,
    /// The largest sag of the slack span the catalogue allows, for a chain typically 2 %
    /// of the span.
    pub allowed_sag_mm: f64,
    /// The largest working tension the catalogue allows.
    pub allowed_tension_n: f64,
}

/// What a drive does at one centre distance.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FlexibleDriveVerdict {
    /// The loop is shorter than the wheels need: it cannot be fitted, or it is stretched
    /// beyond anything its catalogue allows.
    TooShort,
    /// The slack span sags no more than allowed.
    Fits,
    /// The slack span sags more than allowed: the chain can jump a tooth or the belt slip.
    TooSlack,
}

/// The geometry of a drive at one centre distance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlexibleDriveState {
    pub centre_distance_mm: f64,
    /// The loop length that wraps both wheels with both spans straight.
    pub required_length_mm: f64,
    pub available_length_mm: f64,
    /// Available minus required; negative when the loop is too short.
    pub excess_length_mm: f64,
    /// The straight distance between the tangent points of one span.
    pub span_mm: f64,
    /// The sag of the slack span when the tight span is straight; zero when too short.
    pub sag_mm: f64,
    pub verdict: FlexibleDriveVerdict,
}

/// One wheel of the drive: its pitch radius and the loop length one full turn wraps.
#[derive(Clone, Copy)]
struct Wheel {
    radius_mm: f64,
    perimeter_mm: f64,
}

impl FlexibleDrive {
    /// Whether the drive belongs to this transmission: a chain length to a chain, a belt
    /// length to a belt, every number finite and positive, and the two wheels apart at
    /// the installed centre distance.
    #[must_use]
    pub fn is_valid_for(&self, transmission: AssemblyTransmissionKind) -> bool {
        self.length.is_valid()
            && positive_length(self.installed_centre_distance_mm)
            && positive_length(self.allowed_sag_mm)
            && self.allowed_tension_n.is_finite()
            && self.allowed_tension_n > 0.0
            && self.allowed_tension_n <= MAX_TENSION_N
            && self.wheels(transmission).is_some_and(|(first, second, _)| {
                wheels_apart(first, second, self.installed_centre_distance_mm)
            })
    }

    /// The drive at the installed centre distance.
    #[must_use]
    pub fn installed_state(
        &self,
        transmission: AssemblyTransmissionKind,
    ) -> Option<FlexibleDriveState> {
        self.state_at(transmission, self.installed_centre_distance_mm)
    }

    /// The drive with its shafts this far apart, or `None` when the length does not fit
    /// the transmission or the wheels would overlap.
    ///
    /// The tight span is taken as straight and the whole excess length goes into the
    /// slack span, which hangs as a shallow parabola: its length over a chord `s` with sag
    /// `f` is `s + 8 f² / (3 s)`. A chain wraps each sprocket on its pitch polygon, `z · p`
    /// a turn, with straight spans tangent to the pitch circles of diameter
    /// `p / sin(180° / z)`; a belt wraps its pitch circle.
    #[must_use]
    pub fn state_at(
        &self,
        transmission: AssemblyTransmissionKind,
        centre_distance_mm: f64,
    ) -> Option<FlexibleDriveState> {
        let (first, second, crossed) = self.wheels(transmission)?;
        if !centre_distance_mm.is_finite() || !wheels_apart(first, second, centre_distance_mm) {
            return None;
        }
        let (span_mm, required_length_mm) = if crossed {
            let radii = first.radius_mm + second.radius_mm;
            let angle = (radii / centre_distance_mm).asin();
            let wrap = (PI + 2.0 * angle) / (2.0 * PI);
            let span = (centre_distance_mm * centre_distance_mm - radii * radii).sqrt();
            (
                span,
                2.0 * span + wrap * (first.perimeter_mm + second.perimeter_mm),
            )
        } else {
            let (large, small) = if first.radius_mm >= second.radius_mm {
                (first, second)
            } else {
                (second, first)
            };
            let difference = large.radius_mm - small.radius_mm;
            let angle = (difference / centre_distance_mm).asin();
            let span = (centre_distance_mm * centre_distance_mm - difference * difference).sqrt();
            (
                span,
                2.0 * span
                    + large.perimeter_mm * (PI + 2.0 * angle) / (2.0 * PI)
                    + small.perimeter_mm * (PI - 2.0 * angle) / (2.0 * PI),
            )
        };
        let available_length_mm = self.length.length_mm();
        let excess_length_mm = available_length_mm - required_length_mm;
        let sag_mm = if excess_length_mm > 0.0 {
            (3.0 * span_mm * excess_length_mm / 8.0).sqrt()
        } else {
            0.0
        };
        let verdict = if excess_length_mm < -LENGTH_TOLERANCE_MM {
            FlexibleDriveVerdict::TooShort
        } else if sag_mm > self.allowed_sag_mm {
            FlexibleDriveVerdict::TooSlack
        } else {
            FlexibleDriveVerdict::Fits
        };
        Some(FlexibleDriveState {
            centre_distance_mm,
            required_length_mm,
            available_length_mm,
            excess_length_mm,
            span_mm,
            sag_mm,
            verdict,
        })
    }

    fn wheels(&self, transmission: AssemblyTransmissionKind) -> Option<(Wheel, Wheel, bool)> {
        match (transmission, self.length) {
            (
                AssemblyTransmissionKind::Chain {
                    input_sprocket_teeth,
                    output_sprocket_teeth,
                },
                FlexibleDriveLength::ChainLinks { pitch_mm, .. },
            ) => Some((
                sprocket(pitch_mm, input_sprocket_teeth)?,
                sprocket(pitch_mm, output_sprocket_teeth)?,
                false,
            )),
            (
                AssemblyTransmissionKind::Belt {
                    input_pitch_diameter_mm,
                    output_pitch_diameter_mm,
                    crossed,
                },
                FlexibleDriveLength::BeltLength { .. },
            ) => Some((
                pulley(input_pitch_diameter_mm),
                pulley(output_pitch_diameter_mm),
                crossed,
            )),
            _ => None,
        }
    }
}

fn sprocket(pitch_mm: f64, teeth: u32) -> Option<Wheel> {
    if teeth < 3 {
        return None;
    }
    let teeth = f64::from(teeth);
    Some(Wheel {
        radius_mm: pitch_mm / (2.0 * (PI / teeth).sin()),
        perimeter_mm: teeth * pitch_mm,
    })
}

fn pulley(pitch_diameter_mm: f64) -> Wheel {
    Wheel {
        radius_mm: pitch_diameter_mm / 2.0,
        perimeter_mm: PI * pitch_diameter_mm,
    }
}

/// Whether the two pitch circles stay clear of each other.
fn wheels_apart(first: Wheel, second: Wheel, centre_distance_mm: f64) -> bool {
    centre_distance_mm > first.radius_mm + second.radius_mm
}

fn positive_length(value: f64) -> bool {
    value.is_finite() && value > 0.0 && value <= MAX_COORDINATE_MM
}
