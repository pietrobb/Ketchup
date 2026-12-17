//! Operation loads of a travelling machine (mechanism checks B3): what slope,
//! curve, towing and bumps add to the self-weight of every part.
//!
//! The model is drawn standing on level ground. On a slope the machine tilts
//! with the ground, so its weight is split in the machine's own axes: forward
//! (the travel direction), left and up. Each part keeps its mass and centre of
//! mass from the self-weight (B1); gravity is the one the self-weight used, so
//! standard gravity has a single definition. A missing or impossible input is
//! never read as zero: every such input is listed and nothing is computed.

use crate::gravity_loads::{GravityLoads, PartWeight};
use ketchup_geometry::linalg::{cross, dot, length};
use ketchup_model::document::InstancePath;
use ketchup_model::tolerance::ALONG_AXIS_NEGLIGIBLE;
use std::fmt;

/// Which way the machine turns in a curve.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    Left,
    Right,
}

/// Travel in a curve. The radius is the path radius of the machine, used for
/// every part.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Curve {
    pub radius_m: Option<f64>,
    pub turn: Turn,
}

/// A pull applied at the hitch, along the travel direction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Towing {
    pub hitch_mm: [f64; 3],
    pub pull_n: Option<f64>,
}

/// How the machine is operated.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OperationRequest {
    /// The travel direction in model coordinates; only its level part counts.
    pub forward: [f64; 3],
    /// Slope along the travel direction, %; positive when driving uphill.
    pub slope_along_percent: f64,
    /// Side slope, %; positive when the left side is higher.
    pub slope_across_percent: f64,
    /// Travel speed, km/h. Straight travel at a steady speed adds no load.
    pub speed_km_h: Option<f64>,
    pub curve: Option<Curve>,
    pub towing: Option<Towing>,
    /// Multiplies the load pressing the machine onto the ground (a bump). None
    /// means no bump, factor 1.
    pub dynamic_factor: Option<f64>,
}

/// The machine's own axes in model coordinates, unit vectors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MachineAxes {
    pub forward: [f64; 3],
    pub left: [f64; 3],
    pub up: [f64; 3],
}

/// The operation loads of one part, at its centre of mass, in the machine's
/// axes, N.
#[derive(Clone, Debug, PartialEq)]
pub struct PartOperationLoad {
    pub instance_path: InstancePath,
    pub name: String,
    pub mass_kg: f64,
    pub point_mm: [f64; 3],
    /// Weight along the slope; negative pulls backward (downhill when climbing).
    pub slope_along_n: f64,
    /// Weight across the slope; negative pulls to the right.
    pub slope_across_n: f64,
    /// Weight pressing onto the ground, times the dynamic factor; negative.
    pub normal_n: f64,
    /// Centrifugal force in the curve; negative pushes to the right.
    pub centrifugal_n: f64,
}

impl PartOperationLoad {
    /// The sum of this part's loads in model coordinates, N.
    #[must_use]
    pub fn force_n(&self, axes: &MachineAxes) -> [f64; 3] {
        let lateral = self.slope_across_n + self.centrifugal_n;
        std::array::from_fn(|axis| {
            axes.forward[axis] * self.slope_along_n
                + axes.left[axis] * lateral
                + axes.up[axis] * self.normal_n
        })
    }
}

/// The pull at the hitch in model coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HitchLoad {
    pub point_mm: [f64; 3],
    pub force_n: [f64; 3],
}

/// Every part's operation loads and the pull at the hitch.
#[derive(Clone, Debug, PartialEq)]
pub struct OperationLoads {
    pub gravity_m_s2: f64,
    pub axes: MachineAxes,
    pub slope_along_deg: f64,
    pub slope_across_deg: f64,
    pub speed_km_h: Option<f64>,
    pub dynamic_factor: f64,
    pub parts: Vec<PartOperationLoad>,
    pub hitch: Option<HitchLoad>,
    /// What the loads assume, in words for the report.
    pub assumptions: Vec<String>,
}

impl OperationLoads {
    /// The resultant of all part loads and the hitch pull, model coordinates, N.
    #[must_use]
    pub fn force_n(&self) -> [f64; 3] {
        let mut total = self.hitch.map_or([0.0; 3], |hitch| hitch.force_n);
        for part in &self.parts {
            for (sum, component) in total.iter_mut().zip(part.force_n(&self.axes)) {
                *sum += component;
            }
        }
        total
    }
}

/// One input the operation loads cannot be computed from.
#[derive(Clone, Debug, PartialEq)]
pub enum OperationInputProblem {
    NoGravity,
    TravelDirectionNotLevel,
    SlopeNotANumber { across: bool },
    SpeedInvalid(f64),
    CurveWithoutSpeed,
    CurveWithoutRadius,
    CurveRadiusInvalid(f64),
    TowingWithoutPull,
    PullInvalid(f64),
    HitchNotANumber,
    DynamicFactorBelowOne(f64),
}

impl fmt::Display for OperationInputProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoGravity => write!(f, "the gravity of the self-weight is zero"),
            Self::TravelDirectionNotLevel => write!(
                f,
                "the travel direction has no level part (it is zero or points straight up or down)"
            ),
            Self::SlopeNotANumber { across } => {
                let which = if *across { "side slope" } else { "slope along" };
                write!(f, "the {which} is not a number")
            }
            Self::SpeedInvalid(speed) => {
                write!(f, "the travel speed {speed} km/h is not zero or more")
            }
            Self::CurveWithoutSpeed => write!(f, "a curve needs the travel speed"),
            Self::CurveWithoutRadius => write!(f, "a curve needs its radius"),
            Self::CurveRadiusInvalid(radius) => {
                write!(f, "the curve radius {radius} m is not more than zero")
            }
            Self::TowingWithoutPull => write!(f, "towing needs the pull at the hitch"),
            Self::PullInvalid(pull) => write!(f, "the pull at the hitch {pull} N is not a number"),
            Self::HitchNotANumber => write!(f, "the hitch point is not a number"),
            Self::DynamicFactorBelowOne(factor) => {
                write!(f, "the dynamic factor {factor} is not 1 or more")
            }
        }
    }
}

/// Why there are no operation loads: every input that is missing or impossible.
#[derive(Clone, Debug, PartialEq)]
pub struct OperationLoadsError {
    pub problems: Vec<OperationInputProblem>,
}

impl fmt::Display for OperationLoadsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "operation loads not computed: ")?;
        for (index, problem) in self.problems.iter().enumerate() {
            let separator = if index == 0 { "" } else { "; " };
            write!(f, "{separator}{problem}")?;
        }
        Ok(())
    }
}

impl std::error::Error for OperationLoadsError {}

/// The operation loads of every weighed part, or every input that is missing.
pub fn operation_loads(
    weights: &GravityLoads,
    request: &OperationRequest,
) -> Result<OperationLoads, OperationLoadsError> {
    let mut problems = Vec::new();
    let gravity_m_s2 = length(weights.gravity_m_s2);
    let axes = machine_axes(
        weights.gravity_m_s2,
        gravity_m_s2,
        request.forward,
        &mut problems,
    );
    for (value, across) in [
        (request.slope_along_percent, false),
        (request.slope_across_percent, true),
    ] {
        if !value.is_finite() {
            problems.push(OperationInputProblem::SlopeNotANumber { across });
        }
    }
    let speed_km_h = request.speed_km_h;
    if let Some(speed) = speed_km_h.filter(|speed| !(speed.is_finite() && *speed >= 0.0)) {
        problems.push(OperationInputProblem::SpeedInvalid(speed));
    }
    let curve = request
        .curve
        .and_then(|curve| curve_input(curve, speed_km_h, &mut problems));
    let hitch = request
        .towing
        .and_then(|towing| towing_input(towing, &mut problems));
    let dynamic_factor = request.dynamic_factor.unwrap_or(1.0);
    if !(dynamic_factor.is_finite() && dynamic_factor >= 1.0) {
        problems.push(OperationInputProblem::DynamicFactorBelowOne(dynamic_factor));
    }
    let Some(axes) = axes.filter(|_| problems.is_empty()) else {
        return Err(OperationLoadsError { problems });
    };

    let along = (request.slope_along_percent / 100.0).atan();
    let across = (request.slope_across_percent / 100.0).atan();
    // Gravity in the tilted machine's axes: pitch by the slope along, then roll
    // by the side slope. The three parts add up to the whole weight.
    let along_share = -along.sin();
    let across_share = -along.cos() * across.sin();
    let normal_share = -along.cos() * across.cos() * dynamic_factor;
    let centrifugal_m_s2 = curve.map_or(0.0, |(radius_m, speed_m_s, turn)| {
        let outward = match turn {
            Turn::Left => -1.0,
            Turn::Right => 1.0,
        };
        outward * speed_m_s * speed_m_s / radius_m
    });
    let parts = weights
        .parts
        .iter()
        .map(|part| {
            part_load(
                part,
                gravity_m_s2,
                [along_share, across_share, normal_share],
                centrifugal_m_s2,
            )
        })
        .collect();
    let hitch = hitch.map(|(point_mm, pull_n)| HitchLoad {
        point_mm,
        force_n: axes.forward.map(|component| component * pull_n),
    });
    Ok(OperationLoads {
        gravity_m_s2,
        axes,
        slope_along_deg: along.to_degrees(),
        slope_across_deg: across.to_degrees(),
        speed_km_h,
        dynamic_factor,
        parts,
        hitch,
        assumptions: assumptions(curve.is_some(), hitch.is_some(), dynamic_factor),
    })
}

fn part_load(
    part: &PartWeight,
    gravity_m_s2: f64,
    [along, across, normal]: [f64; 3],
    centrifugal_m_s2: f64,
) -> PartOperationLoad {
    let weight_n = part.mass_kg * gravity_m_s2;
    PartOperationLoad {
        instance_path: part.instance_path.clone(),
        name: part.name.clone(),
        mass_kg: part.mass_kg,
        point_mm: part.point_mm,
        slope_along_n: weight_n * along,
        slope_across_n: weight_n * across,
        normal_n: weight_n * normal,
        centrifugal_n: part.mass_kg * centrifugal_m_s2,
    }
}

fn machine_axes(
    gravity: [f64; 3],
    gravity_m_s2: f64,
    forward: [f64; 3],
    problems: &mut Vec<OperationInputProblem>,
) -> Option<MachineAxes> {
    if !(gravity_m_s2.is_finite() && gravity_m_s2 > 0.0) {
        problems.push(OperationInputProblem::NoGravity);
        return None;
    }
    let up = gravity.map(|component| -component / gravity_m_s2);
    let along_up = dot(forward, up);
    let level: [f64; 3] = std::array::from_fn(|axis| forward[axis] - along_up * up[axis]);
    let level_length = length(level);
    // A direction whose level share is negligible points straight up or down.
    if !(level_length.is_finite() && level_length > ALONG_AXIS_NEGLIGIBLE * length(forward)) {
        problems.push(OperationInputProblem::TravelDirectionNotLevel);
        return None;
    }
    let forward = level.map(|component| component / level_length);
    Some(MachineAxes {
        forward,
        left: cross(up, forward),
        up,
    })
}

/// The curve radius (m), speed (m/s) and turn, or the missing inputs.
fn curve_input(
    curve: Curve,
    speed_km_h: Option<f64>,
    problems: &mut Vec<OperationInputProblem>,
) -> Option<(f64, f64, Turn)> {
    if speed_km_h.is_none() {
        problems.push(OperationInputProblem::CurveWithoutSpeed);
    }
    match curve.radius_m {
        None => problems.push(OperationInputProblem::CurveWithoutRadius),
        Some(radius) if !(radius.is_finite() && radius > 0.0) => {
            problems.push(OperationInputProblem::CurveRadiusInvalid(radius));
        }
        Some(_) => {}
    }
    Some((curve.radius_m?, speed_km_h? / 3.6, curve.turn))
}

fn towing_input(
    towing: Towing,
    problems: &mut Vec<OperationInputProblem>,
) -> Option<([f64; 3], f64)> {
    if !towing.hitch_mm.iter().all(|value| value.is_finite()) {
        problems.push(OperationInputProblem::HitchNotANumber);
    }
    match towing.pull_n {
        None => problems.push(OperationInputProblem::TowingWithoutPull),
        Some(pull) if !pull.is_finite() => problems.push(OperationInputProblem::PullInvalid(pull)),
        Some(_) => {}
    }
    Some((towing.hitch_mm, towing.pull_n?))
}

fn assumptions(curve: bool, towing: bool, dynamic_factor: f64) -> Vec<String> {
    let mut assumptions = vec![
        "the machine tilts with the ground; loads are in its own forward, left and up axes"
            .to_owned(),
        "steady travel: no braking or acceleration load".to_owned(),
    ];
    if curve {
        assumptions.push(
            "the centrifugal force m·v²/r uses the machine's curve radius for every part"
                .to_owned(),
        );
    }
    if towing {
        assumptions.push("the pull at the hitch acts along the travel direction".to_owned());
    }
    if dynamic_factor > 1.0 {
        assumptions.push(format!(
            "the dynamic factor {dynamic_factor} multiplies only the load pressing onto the ground"
        ));
    }
    assumptions
}
