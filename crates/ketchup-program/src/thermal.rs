//! Thermal check of a build-up (`thermal_check()`, review 2026-11-08 §5.3) to
//! STN 73 0540-2 or ČSN 73 0540-2, by the site's country: the thermal
//! transmittance U (EN ISO 6946, framed layers by the upper and lower bounds),
//! the temperature factor of the inner surface against mould (EN ISO 13788) and
//! condensation inside the build-up in the design winter state (Glaser). A value
//! the program does not give leaves its criterion not verified, never guessed.

use crate::expect::Comparison;
use crate::measured::Measured;
use crate::validate::{Issue, Severity};
use serde::{Deserialize, Serialize};

pub const THERMAL_FAILED: &str = "thermal_requirement_failed";
pub const THERMAL_NOT_VERIFIED: &str = "thermal_not_verified";
pub(crate) const U_BOUNDS_EXCEEDED: &str = "the bounds of U differ by ";
pub(crate) const CZ_U_MISSING_TEMPERATURE: &str =
    "no theta_i: ČSN 73 0540-2 U_N,20 requires an indoor temperature of 18-22 °C";
pub(crate) const CZ_U_OUTSIDE_RANGE: &str =
    "ČSN 73 0540-2 U_N,20 holds for θ_im 18-22 °C, theta_i is ";
const U_UNIT: &str = "W/(m²K)";
const R_UNIT: &str = "m²K/W";
const GROUND_NOT_MODELLED: &str = "the inner surface and condensation of a floor on the ground are not computed (the ground's temperature is not modelled)";
pub(crate) const WINTER_GRADIENT: &str =
    "the winter inner surface and condensation checks require theta_i > theta_e";

/// What the build-up separates, which sets its surface resistances and requirement.
pub const ELEMENTS: [&str; 6] = [
    "wall",
    "steep_roof",
    "roof",
    "floor_over_exterior",
    "ceiling_under_unheated",
    "floor_on_ground",
];

pub const BASIS: [&str; 5] = [
    "U = 1 / R_T, R_T = (R'_T + R''_T) / 2 (EN ISO 6946 6.7): R'_T over the sections through the framed layers' members and bays, R''_T with each framed layer's area-weighted conductivity; R_si/R_se 0.13/0.04 a wall, 0.10/0.04 a roof, 0.17/0.04 a floor over the outside, 0.10/0.10 a ceiling under an unheated space, 0.17/0 a floor on the ground; a ventilated layer and those outside it are left out, R_se = R_si",
    "requirement: STN 73 0540-2+Z1+Z2:2019 table 1 U_N, the normalized value (a wall and a roof over 45° 0.22, a roof up to 45° and a floor over the outside 0.15, a ceiling under an unheated space 0.20 W/(m²K); a floor on the ground R >= 2.50 m²K/W, table A.1); ČSN 73 0540-2:2011 table 3 U_N,20 for θ_im 18-22 °C (a wall, a roof over 45° and a ceiling under an unheated space 0.30, a roof up to 45° and a floor over the outside 0.24, a floor on the ground 0.45 W/(m²K))",
    "inner surface: f_Rsi = 1 - 0.25 / R_T of the section through the members with R_si 0.25 (EN ISO 13788), at least f_Rsi,cr at which the indoor air reaches 80 % on the surface (mould); the safety margins of the national standards on φ_i or f_Rsi are not added",
    // not a tolerance: the report quotes vapour permeability and equivalent air layer thickness.
    "winter Glaser through the bays (s_d = μ d), p_sat of EN ISO 13788: condensation refers to the design state, not the whole year. Separate monthly Glaser checks layer interfaces only, not layer interiors. Annual balance requires one condensing interface, homogeneous unventilated layers, initially dry after the longest non-condensing interval, non-leap year, δ_air = 2e-10 kg/(m·s·Pa), surface s_d = 1e-5 m per side (Physibel A10 fig. 3, A11 fig. 4). Signed change and remaining stock in mg/m², not a compliance check",
    "not checked: thermal bridges, the average U of the envelope, the heat need of the building, the summer stability of the room and a floor's touch temperature",
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    /// The share of the layer's area its members take (stud / spacing).
    pub fraction: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub infill_lambda: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub infill_mu: Option<f64>,
}

/// One layer as the program gives it, inside first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub name: String,
    pub thickness_mm: f64,
    /// Design thermal conductivity, W/(m·K) (of the members of a framed layer).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lambda: Option<f64>,
    /// Thermal resistance given instead of lambda (an unventilated air layer), m²K/W.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r: Option<f64>,
    /// Water vapour resistance factor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mu: Option<f64>,
    /// Equivalent air layer thickness given instead of mu (a membrane), m.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sd_m: Option<f64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ventilated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<Frame>,
}

/// Monthly indoor/outdoor temperatures (°C) and relative humidities (%).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClimateMonth {
    pub month: u8,
    pub theta_i: f64,
    pub theta_e: f64,
    pub phi_i: f64,
    pub phi_e: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Buildup {
    pub name: String,
    pub element: String,
    pub layers: Vec<Layer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theta_e: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theta_i: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phi_i: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phi_e: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monthly_climate: Option<[ClimateMonth; 12]>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MoistureMonth {
    pub month: u8,
    pub change_mg_m2: f64,
    pub stored_mg_m2: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BalanceSkip {
    MissingClimate,
    NoCondensingInterface,
    MultipleInterfaces,
    NoDryInterval,
    Unsupported,
}

/// One initially dry cycle, not a national compliance verdict.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum AnnualBalance {
    NotVerified {
        reason: BalanceSkip,
    },
    Calculated {
        /// Number of layers between the indoor air and the interface.
        after_layer: usize,
        months: Box<[MoistureMonth; 12]>,
    },
}

impl Default for AnnualBalance {
    fn default() -> Self {
        Self::NotVerified {
            reason: BalanceSkip::MissingClimate,
        }
    }
}

impl AnnualBalance {
    fn warning(&self) -> Option<&'static str> {
        use BalanceSkip::*;
        match self {
            Self::NotVerified { reason } => match reason {
                MissingClimate | NoCondensingInterface => None,
                MultipleInterfaces => Some("more than one possible condensation interface"),
                NoDryInterval => Some("no non-condensing month to start the cycle"),
                Unsupported => Some(
                    "monthly balance requires a complete homogeneous unventilated build-up above ground",
                ),
            },
            Self::Calculated { months, .. } if months[11].stored_mg_m2 > 0.0 => {
                Some("condensate remains after the 12-month cycle")
            }
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Quantity {
    U,
    R,
}

/// The requirement as numbers, beside its text.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThermalLimit {
    pub quantity: Quantity,
    pub comparison: Comparison,
    pub value: f64,
    pub unit: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThermalCheck {
    pub name: String,
    pub element: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub u_w_m2k: Option<f64>,
    /// The layers' thermal resistance, without the surfaces, m²K/W.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r_m2k_w: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requirement: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<ThermalLimit>,
    /// "pass", "fail" or "not_verified" of U (or R) against the requirement.
    pub transmittance: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub f_rsi: Option<f64>,
    /// Inner surface temperature for the mould check (R_si = 0.25 m²K/W).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theta_si_c: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub f_rsi_cr: Option<f64>,
    pub surface: String,
    pub condensation: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub monthly_climate_supplied: bool,
    #[serde(default)]
    pub annual_balance: AnnualBalance,
    /// Coupled flows from a dry start, in cycle order; never a compliance verdict.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub indicative_cycle: Option<Box<[MonthFlow; 12]>>,
    /// Layers with condensation at the supplied temperatures and humidities, even outside winter.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub condenses_in: Vec<String>,
    /// U/R, surface and winter condensation, subject to annual warnings. A "pass"
    /// does not imply a verified annual balance; see `annual_balance` separately.
    pub status: String,
    pub missing: Vec<String>,
}

impl ThermalCheck {
    /// Whether U (or R), the inner surface, the design state without condensation
    /// and the annual balance are met; `None` for one left open.
    fn met(&self) -> [Option<bool>; 4] {
        let met = |status: &str| match status {
            "pass" => Some(true),
            "fail" => Some(false),
            _ => None,
        };
        [
            met(&self.transmittance),
            met(&self.surface),
            // Where vapour condenses is found, though it is no verdict.
            met(&self.condensation).or((!self.condenses_in.is_empty()).then_some(false)),
            match &self.annual_balance {
                AnnualBalance::Calculated { .. } => Some(self.annual_balance.warning().is_none()),
                AnnualBalance::NotVerified { reason } => {
                    (*reason == BalanceSkip::NoCondensingInterface).then_some(true)
                }
            },
        ]
    }

    /// Whether all that the issue of this build-up tells was found here and is
    /// met in `other`: only then did an edit between the two bring or clear it.
    pub(crate) fn told_is_met_in(&self, other: &Self) -> bool {
        let failed = self.status == "fail";
        let annual = self.annual_balance.warning().is_some();
        (self.met().into_iter().zip(other.met()).enumerate())
            .filter(|(index, (met, _))| {
                if failed {
                    *index < 2 && *met == Some(false)
                } else {
                    *met != Some(true) && (*index < 3 || annual)
                }
            })
            .all(|(_, sides)| sides == (Some(false), Some(true)))
    }

    pub(crate) fn surface_factors(&self) -> (Option<f64>, Option<f64>) {
        match (self.f_rsi, self.f_rsi_cr) {
            (Some(f), Some(cr)) => (Some(thousandths(f)), Some(thousandths(cr))),
            unverified => unverified,
        }
    }

    pub(crate) fn heat_transfer_measurement(&self) -> (&'static str, Option<f64>, &'static str) {
        match self.limit.as_ref().map(|limit| limit.quantity) {
            Some(Quantity::R) => ("R", self.r_m2k_w.map(thousandths), R_UNIT),
            _ => ("U", self.u_w_m2k.map(thousandths), U_UNIT),
        }
    }

    /// The number of the one criterion that fails; none where both do, as
    /// neither stands for the other.
    fn judged(&self) -> Option<Measured> {
        match (self.transmittance == "fail", self.surface == "fail") {
            (true, false) => {
                let limit = self.limit.as_ref()?;
                let (_, value, unit) = self.heat_transfer_measurement();
                Some(Measured::of(value?, unit).required(limit.comparison, limit.value))
            }
            (false, true) => {
                let (factor, critical) = self.surface_factors();
                Some(Measured::of(factor?, "1").required(Comparison::AtLeast, critical?))
            }
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ThermalReport {
    pub basis: Vec<String>,
    pub buildups: Vec<ThermalCheck>,
}

impl ThermalReport {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.buildups.is_empty()
    }

    /// An error for each failed build-up, a warning for each not verified one.
    #[must_use]
    pub fn issues(&self) -> Vec<Issue> {
        self.buildups
            .iter()
            .filter(|check| check.status != "pass")
            .map(|check| {
                let failed = check.status == "fail";
                let annual_warning = check.annual_balance.warning();
                let (symbol, value, unit) = check.heat_transfer_measurement();
                let what = [
                    (symbol, &check.transmittance),
                    ("inner surface", &check.surface),
                    ("condensation", &check.condensation),
                ]
                .iter()
                .filter(|(_, status)| status.as_str() == check.status)
                .map(|(what, _)| *what)
                .chain(annual_warning.filter(|_| !failed).map(|_| "annual moisture"))
                .collect::<Vec<_>>()
                .join(", ");
                Issue {
                    measured: check.judged(),
                    source_lines: Vec::new(),
                    subject: Some(check.name.clone()),
                    severity: if failed {
                        Severity::Error
                    } else {
                        Severity::Warning
                    },
                    kind: if failed {
                        THERMAL_FAILED
                    } else {
                        THERMAL_NOT_VERIFIED
                    },
                    parts: Vec::new(),
                    message: if failed {
                        let (factor, critical) = check.surface_factors();
                        format!(
                            "thermal_check({:?}): {what} fails ({symbol} {} {unit}, {}; f_Rsi {} {} {}; condenses in {:?})",
                            check.name,
                            shown(value),
                            check.requirement.as_deref().unwrap_or("no requirement"),
                            shown(factor),
                            // "<" only where the surface fails (review 2026-11-10 og PG-407).
                            match check.surface.as_str() {
                                "pass" => ">=",
                                "fail" => "<",
                                _ => "vs",
                            },
                            shown(critical),
                            check.condenses_in
                        )
                    } else {
                        format!(
                            "thermal_check({:?}): {what} not verified: {}",
                            check.name,
                            check.missing.join("; ")
                        )
                    },
                    where_mm: None,
                    hint: if failed {
                        "Add insulation, use a material with a lower lambda, or move the vapour \
                         control layer to the warm side."
                            .to_owned()
                    } else if annual_warning.is_some() {
                        "Review the moisture balance and vapour control before accepting the build-up.".to_owned()
                    } else if !check.condenses_in.is_empty() {
                        // Review 2026-11-21 ac P3; what is missing besides, a site among
                        // it, is named too (R1122ac, review §4 P3).
                        let mut hint = "Put a vapour control layer on the warm side or open the \
                                        cold side to vapour (lower s_d outside), or show by the \
                                        annual moisture balance of EN ISO 13788 that the \
                                        condensate dries out."
                            .to_owned();
                        if !check.missing.is_empty() {
                            hint.push_str(&format!(
                                " Give also what is missing: {}.",
                                check.missing.join("; ")
                            ));
                        }
                        hint
                    } else if check.element == "floor_on_ground" {
                        let mut hint = "Assess the inner surface and condensation separately using a model that accounts for ground temperature.".to_owned();
                        for reason in &check.missing {
                            if reason != GROUND_NOT_MODELLED {
                                hint.push_str(&format!(" Also: {reason}."));
                            }
                        }
                        hint
                    } else {
                        "Give what is missing (lambda and mu of each layer, theta_i, theta_e, \
                         phi_i, phi_e, site(country))."
                            .to_owned()
                    },
                }
            })
            .collect()
    }
}

fn shown(value: Option<f64>) -> String {
    value.map_or_else(|| "?".to_owned(), |v| format!("{v:.3}"))
}

/// Surface resistances R_si, R_se of an element (EN ISO 6946 table 7).
fn surfaces(element: &str) -> (f64, f64) {
    match element {
        "wall" => (0.13, 0.04),
        "steep_roof" | "roof" => (0.10, 0.04),
        "floor_over_exterior" => (0.17, 0.04),
        "ceiling_under_unheated" => (0.10, 0.10),
        _ => (0.17, 0.0),
    }
}

enum Requirement {
    U(f64),
    R(f64),
}

fn requirement(country: &str, element: &str) -> (Requirement, &'static str) {
    if country == "SK" {
        const SK: &str = "STN 73 0540-2+Z1+Z2:2019 table 1, U_N";
        match element {
            "wall" | "steep_roof" => (Requirement::U(0.22), SK),
            "roof" | "floor_over_exterior" => (Requirement::U(0.15), SK),
            "ceiling_under_unheated" => (Requirement::U(0.20), SK),
            _ => (
                Requirement::R(2.50),
                "STN 73 0540-2+Z1+Z2:2019 table A.1, R_N",
            ),
        }
    } else {
        const CZ: &str = "ČSN 73 0540-2:2011 table 3, U_N,20";
        match element {
            "wall" | "steep_roof" | "ceiling_under_unheated" => (Requirement::U(0.30), CZ),
            "roof" | "floor_over_exterior" => (Requirement::U(0.24), CZ),
            _ => (Requirement::U(0.45), CZ),
        }
    }
}

/// Saturation pressure of water vapour, Pa (EN ISO 13788 (E.7), (E.8)).
fn p_sat(theta: f64) -> f64 {
    if theta >= 0.0 {
        610.5 * (17.269 * theta / (237.3 + theta)).exp()
    } else {
        610.5 * (21.875 * theta / (265.5 + theta)).exp()
    }
}

/// The temperature at which `p` Pa saturates the air.
fn dew_point(p: f64) -> f64 {
    let l = (p / 610.5).ln();
    if p >= 610.5 {
        237.3 * l / (17.269 - l)
    } else {
        265.5 * l / (21.875 - l)
    }
}

/// The thermal and vapour resistance of one material of a layer: (R, s_d).
type Material = (Option<f64>, Option<f64>);

fn members(layer: &Layer) -> Material {
    let d = layer.thickness_mm / 1000.0;
    (
        layer.r.or(layer.lambda.map(|lambda| d / lambda)),
        layer.sd_m.or(layer.mu.map(|mu| mu * d)),
    )
}

fn bays(layer: &Layer) -> Material {
    let d = layer.thickness_mm / 1000.0;
    let frame = layer.frame.as_ref();
    (
        frame.and_then(|f| f.infill_lambda).map(|lambda| d / lambda),
        frame.and_then(|f| f.infill_mu).map(|mu| mu * d),
    )
}

/// The layers counted: those inside the first ventilated one.
fn counted(buildup: &Buildup) -> (&[Layer], bool) {
    match buildup.layers.iter().position(|l| l.ventilated) {
        Some(at) => (&buildup.layers[..at], true),
        None => (&buildup.layers, false),
    }
}

struct Transmittance {
    /// Sum of the layers' R, m²K/W (R_T - R_si - R_se).
    r: f64,
    u: f64,
    /// R of the section through every framed layer's members.
    r_members: f64,
    /// R of the section through every bay, and its layers' (R, s_d) in order.
    bay_path: Vec<(String, f64, Option<f64>)>,
    /// Relative error of the bounds (EN ISO 6946 6.7.2.5).
    error: f64,
}

fn transmittance(
    layers: &[Layer],
    rsi: f64,
    rse: f64,
    missing: &mut Vec<String>,
) -> Option<Transmittance> {
    let mut sections = vec![(1.0, 0.0)];
    let mut lower = 0.0;
    let mut r_members = 0.0;
    let mut bay_path = Vec::new();
    let mut complete = true;
    for layer in layers {
        let (r_m, sd_m) = members(layer);
        let Some(r_m) = r_m else {
            missing.push(format!("layer {:?} has no lambda (or r)", layer.name));
            complete = false;
            continue;
        };
        r_members += r_m;
        match &layer.frame {
            None => {
                lower += r_m;
                sections.iter_mut().for_each(|s| s.1 += r_m);
                bay_path.push((layer.name.clone(), r_m, sd_m));
            }
            Some(frame) => {
                let (r_b, sd_b) = bays(layer);
                let Some(r_b) = r_b else {
                    missing.push(format!(
                        "framed layer {:?} has no infill_lambda",
                        layer.name
                    ));
                    complete = false;
                    continue;
                };
                let f = frame.fraction;
                lower += 1.0 / (f / r_m + (1.0 - f) / r_b);
                sections = sections
                    .iter()
                    .flat_map(|&(share, r)| [(share * f, r + r_m), (share * (1.0 - f), r + r_b)])
                    .collect();
                bay_path.push((layer.name.clone(), r_b, sd_b));
            }
        }
    }
    if !complete {
        return None;
    }
    let upper = 1.0
        / sections
            .iter()
            .map(|(share, r)| share / (rsi + r + rse))
            .sum::<f64>();
    let lower = rsi + lower + rse;
    let total = f64::midpoint(upper, lower);
    Some(Transmittance {
        r: total - rsi - rse,
        u: 1.0 / total,
        r_members,
        bay_path,
        error: (upper - lower) / (2.0 * total),
    })
}

/// The layers where the vapour pressure through the bays exceeds saturation,
/// or None when a layer has no mu (or s_d).
fn condensation(
    path: &[(String, f64, Option<f64>)],
    (theta_i, theta_e): (f64, f64),
    (p_i, p_e): (f64, f64),
    (rsi, rse): (f64, f64),
    missing: &mut Vec<String>,
) -> Option<Vec<String>> {
    let Some(path) = path
        .iter()
        .map(|(name, r, sd)| sd.map(|sd| (name, *r, sd)))
        .collect::<Option<Vec<_>>>()
    else {
        missing.extend(
            path.iter()
                .filter(|(_, _, sd)| sd.is_none())
                .map(|(name, _, _)| format!("layer {name:?} has no mu (or sd)")),
        );
        return None;
    };
    let r_total = rsi + path.iter().map(|(_, r, _)| r).sum::<f64>() + rse;
    let sd_total = path.iter().map(|(_, _, sd)| sd).sum::<f64>();
    let mut r_at = rsi;
    let mut sd_at = 0.0;
    let mut wet = Vec::new();
    for (name, r, sd) in path {
        let theta = |t: f64| theta_i - (theta_i - theta_e) * (r_at + t * r) / r_total;
        let pressure = |t: f64| {
            if sd_total > 0.0 {
                p_i - (p_i - p_e) * (sd_at + t * sd) / sd_total
            } else {
                p_i
            }
        };
        // Pressure is linear and saturation convex on each side of 0 °C.
        // Search each concave excess for a peak, which a fixed grid can miss.
        let wet_between = |mut lo: f64, mut hi: f64| {
            let excess = |t| pressure(t) - p_sat(theta(t));
            if excess(lo) > 0.0 || excess(hi) > 0.0 {
                return true;
            }
            if pressure(lo).max(pressure(hi)) <= p_sat(theta(lo).min(theta(hi))) {
                return false;
            }
            for _ in 0..48 {
                let third = (hi - lo) / 3.0;
                let left = excess(lo + third);
                let right = excess(hi - third);
                if left > 0.0 || right > 0.0 {
                    return true;
                }
                if left < right {
                    lo += third;
                } else {
                    hi -= third;
                }
            }
            excess(f64::midpoint(lo, hi)) > 0.0
        };
        let (start, end) = (theta(0.0), theta(1.0));
        let condenses = if start * end < 0.0 {
            let zero = start / (start - end);
            wet_between(0.0, zero) || wet_between(zero, 1.0)
        } else {
            wet_between(0.0, 1.0)
        };
        if condenses {
            wet.push(name.clone());
        }
        r_at += r;
        sd_at += sd;
    }
    Some(wet)
}

const DAYS: [u8; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
// not a tolerance: water vapour permeability of air in kg/(m·s·Pa).
const DELTA_AIR: f64 = 2e-10;

struct DiffusionPath {
    sd_total: f64,
    // Cumulative (s_d, R) from indoor air to each material interface.
    interfaces: Vec<(f64, f64)>,
}

fn diffusion_path(buildup: &Buildup) -> Option<DiffusionPath> {
    if buildup.element == "floor_on_ground" || buildup.layers.len() < 2 {
        return None;
    }
    // not a tolerance: equivalent air layer thickness per film (m), Physibel GLASTA A10 fig. 3.
    const FILM_SD: f64 = 1e-5;
    let (mut r, _) = surfaces(&buildup.element);
    let mut sd = FILM_SD;
    let mut interfaces = Vec::new();
    for layer in &buildup.layers {
        if layer.ventilated || layer.frame.is_some() {
            return None;
        }
        let (layer_r, layer_sd) = members(layer);
        r += layer_r?;
        let next = sd + layer_sd?;
        if !next.is_finite() || next <= sd || !r.is_finite() {
            return None;
        }
        sd = next;
        interfaces.push((sd, r));
    }
    interfaces.pop(); // The exterior surface is not a material interface.
    Some(DiffusionPath {
        sd_total: sd + FILM_SD,
        interfaces,
    })
}

fn air_pressures(c: &ClimateMonth) -> (f64, f64) {
    (
        p_sat(c.theta_i) * c.phi_i / 100.0,
        p_sat(c.theta_e) * c.phi_e / 100.0,
    )
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InterfaceDeposit {
    /// Number of layers from indoors to this interface.
    pub after_layer: usize,
    pub g_m2: f64,
}

/// Signed transfers at the indoor and outdoor boundaries, positive outwards.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MonthFlow {
    pub month: u8,
    pub inflow_g_m2: f64,
    pub outflow_g_m2: f64,
    /// Positive end stocks, passed unchanged to the following month.
    pub deposits: Vec<InterfaceDeposit>,
    /// (After layer, elapsed days since the start of this month).
    pub dried_at_days: Vec<(usize, f64)>,
}

/// Coupled Glaser flows for one initially dry month.
#[must_use]
pub fn dry_month(buildup: &Buildup, climate: &ClimateMonth) -> Option<MonthFlow> {
    moisture_month(buildup, climate, &[])
}

/// Advance the interface stocks of the same build-up under constant monthly conditions.
#[must_use]
pub fn moisture_month(
    buildup: &Buildup,
    climate: &ClimateMonth,
    initial: &[InterfaceDeposit],
) -> Option<MonthFlow> {
    let days = DAYS.get(usize::from(climate.month.checked_sub(1)?))?;
    let path = diffusion_path(buildup)?;
    let (u, _) = u_and_r(buildup)?;
    let (pi, pe) = air_pressures(climate);
    let limits = path.interfaces.iter().map(|&(sd, r)| {
        let t = climate.theta_i + (climate.theta_e - climate.theta_i) * r * u;
        (sd, p_sat(t))
    });
    let points: Vec<_> = std::iter::once((0.0, pi))
        .chain(limits)
        .chain([(path.sd_total, pe)])
        .collect();
    if points.iter().any(|(_, p)| !p.is_finite()) {
        return None;
    }
    let mut stock = vec![0.0; path.interfaces.len()];
    for d in initial {
        let slot = stock.get_mut(d.after_layer.checked_sub(1)?)?;
        if *slot != 0.0 || !d.g_m2.is_finite() || d.g_m2 < 0.0 {
            return None;
        }
        *slot = d.g_m2;
    }
    let mut inflow_g_m2 = 0.0;
    let mut outflow_g_m2 = 0.0;
    let mut dried_at_days = Vec::new();
    let mut left = f64::from(*days);
    let mut rates = vec![0.0; stock.len()];
    while left > 0.0 {
        let (input, output) = daily_flows(&points, &stock, &mut rates)?;
        // Stop at the first depletion, including ties. Rebuild the entire
        // pressure profile for the remaining time, even if all planes dried.
        let mut step = left;
        for (&water, &rate) in stock.iter().zip(&rates) {
            if rate < 0.0 {
                step = step.min(water / -rate);
            }
        }
        left -= step;
        inflow_g_m2 += step * input;
        outflow_g_m2 += step * output;
        for (i, (water, &rate)) in stock.iter_mut().zip(&rates).enumerate() {
            if rate < 0.0 && *water / -rate <= step {
                *water = 0.0;
                dried_at_days.push((i + 1, f64::from(*days) - left));
            } else {
                *water += step * rate;
                if !water.is_finite() || *water < 0.0 {
                    return None;
                }
            }
        }
    }
    if !inflow_g_m2.is_finite() || !outflow_g_m2.is_finite() {
        return None;
    }
    let deposits = stock
        .into_iter()
        .enumerate()
        .filter(|&(_, g_m2)| g_m2 > 0.0)
        .map(|(i, g_m2)| InterfaceDeposit {
            after_layer: i + 1,
            g_m2,
        })
        .collect();
    Some(MonthFlow {
        month: climate.month,
        inflow_g_m2,
        outflow_g_m2,
        deposits,
        dried_at_days,
    })
}

// Lower convex envelope of (s_d, pressure) between saturated wet planes.
// A dry plane joins the profile only if the outward flow drops there.
fn daily_flows(points: &[(f64, f64)], stock: &[f64], rates: &mut [f64]) -> Option<(f64, f64)> {
    let flow = |a: usize, b: usize| {
        let (s, p) = points[a];
        let (end, q) = points[b];
        DELTA_AIR * 86400.0 * 1000.0 * (p - q) / (end - s)
    };
    let mut profile = vec![0];
    for next in 1..points.len() {
        while let &[.., a, b] = profile.as_slice() {
            if stock[b - 1] > 0.0 || flow(a, b) > flow(b, next) {
                break;
            }
            profile.pop();
        }
        profile.push(next);
    }
    rates.fill(0.0);
    let input = flow(0, profile[1]);
    let mut incoming = input;
    for segment in profile[1..].windows(2) {
        let outgoing = flow(segment[0], segment[1]);
        let rate = incoming - outgoing;
        if !rate.is_finite() {
            return None;
        }
        rates[segment[0] - 1] = rate;
        incoming = outgoing;
    }
    Some((input, incoming))
}

// First condensing month after the longest dry interval, including across December.
fn cycle_start(wet: [bool; 12]) -> Option<usize> {
    (0..12)
        .filter(|&m| wet[m] && !wet[(m + 11) % 12])
        .max_by_key(|&m| (1..12).take_while(|d| !wet[(m + 12 - d) % 12]).count())
}

fn indicative_cycle(buildup: &Buildup) -> Option<Box<[MonthFlow; 12]>> {
    let climate = buildup.monthly_climate.as_ref()?;
    let mut wet = [false; 12];
    for (flag, c) in wet.iter_mut().zip(climate) {
        *flag = !dry_month(buildup, c)?.deposits.is_empty();
    }
    let start = cycle_start(wet)?;
    let mut months: Vec<MonthFlow> = Vec::with_capacity(12);
    for c in climate.iter().cycle().skip(start).take(12) {
        let initial = months.last().map_or(&[][..], |m| m.deposits.as_slice());
        months.push(moisture_month(buildup, c, initial)?);
    }
    months.try_into().ok()
}

/// Keep the single-interface assessment separate from the indicative coupled flows.
fn annual_balance(buildup: &Buildup, thermal: Option<&Transmittance>) -> AnnualBalance {
    let Some(climate) = &buildup.monthly_climate else {
        return AnnualBalance::default();
    };
    let unsupported = AnnualBalance::NotVerified {
        reason: BalanceSkip::Unsupported,
    };
    let Some(t) = thermal else { return unsupported };
    let Some(path) = diffusion_path(buildup) else {
        return unsupported;
    };
    let sd_total = path.sd_total;
    let air = climate.each_ref().map(air_pressures);
    let mut planes = Vec::new();
    let mut candidate = None;
    for (index, (sd, r)) in path.interfaces.into_iter().enumerate() {
        let saturation = climate
            .each_ref()
            .map(|c| p_sat(c.theta_i + (c.theta_e - c.theta_i) * r * t.u));
        // Net flow into a saturated plane is positive exactly when the dry
        // pressure line exceeds saturation. Keep the negative drying potential too.
        let flux: [f64; 12] = std::array::from_fn(|m| {
            let (pi, pe) = air[m];
            let pc = saturation[m];
            DELTA_AIR * ((pi - pc) / sd - (pc - pe) / (sd_total - sd))
        });
        if flux.iter().any(|v| !v.is_finite()) || sd >= sd_total {
            return unsupported;
        }
        if flux.iter().any(|&v| v > 0.0) {
            if candidate.is_some() {
                return AnnualBalance::NotVerified {
                    reason: BalanceSkip::MultipleInterfaces,
                };
            }
            candidate = Some((index, flux));
        }
        planes.push((sd, saturation));
    }
    let Some((index, flux)) = candidate else {
        return AnnualBalance::NotVerified {
            reason: BalanceSkip::NoCondensingInterface,
        };
    };
    let Some(start) = cycle_start(flux.map(|v| v > 0.0)) else {
        return AnnualBalance::NotVerified {
            reason: BalanceSkip::NoDryInterval,
        };
    };
    let (at, pc) = planes[index];
    let mut stored = 0.0_f64;
    let mut months = Vec::with_capacity(12);
    for step in 0..12 {
        let m = (start + step) % 12;
        if stored > 0.0 && flux[m] < 0.0 {
            // Evaporation raises pressure above the dry line on both sides.
            let (pi, pe) = air[m];
            for (s, limit) in &planes {
                let p = if *s < at {
                    pi + (pc[m] - pi) * s / at
                } else if *s > at {
                    pe + (pc[m] - pe) * (sd_total - s) / (sd_total - at)
                } else {
                    continue;
                };
                if p > limit[m] {
                    return AnnualBalance::NotVerified {
                        reason: BalanceSkip::MultipleInterfaces,
                    };
                }
            }
        }
        let potential = flux[m] * f64::from(DAYS[m]) * 86400.0 * 1e6;
        if !potential.is_finite() {
            return unsupported;
        }
        let change = potential.max(-stored);
        stored += change;
        months.push(MoistureMonth {
            month: climate[m].month,
            change_mg_m2: change,
            stored_mg_m2: stored,
        });
    }
    let Some(months) = months.as_array::<12>().cloned() else {
        return unsupported;
    };
    AnnualBalance::Calculated {
        after_layer: index + 1,
        months: Box::new(months),
    }
}

fn thousandths(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

fn verdict(statuses: &[&str]) -> String {
    if statuses.contains(&"fail") {
        "fail"
    } else if statuses.iter().all(|s| *s == "pass") {
        "pass"
    } else {
        "not_verified"
    }
    .to_owned()
}

fn check(buildup: &Buildup, country: Option<&str>) -> ThermalCheck {
    let mut missing = Vec::new();
    let (layers, ventilated) = counted(buildup);
    let (rsi, mut rse) = surfaces(&buildup.element);
    if ventilated {
        rse = rsi;
    }
    let result = transmittance(layers, rsi, rse, &mut missing);
    if let Some(t) = result.as_ref().filter(|t| t.error > 0.2) {
        let percent = format!("{:.2}", 100.0 * t.error);
        let excess = if percent == "20.00" {
            "over 20 %".to_owned()
        } else {
            format!("{percent} %, over 20 %")
        };
        missing.push(format!(
            "{U_BOUNDS_EXCEEDED}{excess} (EN ISO 6946 6.7.2.5): compute it numerically (EN ISO 10211)"
        ));
    }
    let bounded = result.as_ref().filter(|t| t.error <= 0.2);
    let (mut requirement_text, mut limit) = (None, None);
    let mut transmittance_status = "not_verified";
    match (country, buildup.theta_i) {
        (None, _) => missing.push("no site(country): the requirement depends on it".to_owned()),
        (Some("CZ"), None) => missing.push(CZ_U_MISSING_TEMPERATURE.to_owned()),
        (Some("CZ"), Some(theta_i)) if !(18.0..=22.0).contains(&theta_i) => {
            missing.push(format!("{CZ_U_OUTSIDE_RANGE}{theta_i}"));
        }
        (Some(country), _) => {
            let (required, standard) = requirement(country, &buildup.element);
            requirement_text = Some(match required {
                Requirement::U(u) => format!("U <= {u:.2} {U_UNIT}, {standard}"),
                Requirement::R(r) => format!("R >= {r:.2} {R_UNIT}, {standard}"),
            });
            let (quantity, comparison, value, unit) = match required {
                Requirement::U(u) => (Quantity::U, Comparison::AtMost, u, U_UNIT),
                Requirement::R(r) => (Quantity::R, Comparison::AtLeast, r, R_UNIT),
            };
            limit = Some(ThermalLimit {
                quantity,
                comparison,
                value,
                unit: unit.to_owned(),
            });
            if let Some(t) = bounded {
                // Compared as the standards state them, to three decimals.
                transmittance_status = match required {
                    Requirement::U(u) if thousandths(t.u) > u => "fail",
                    Requirement::R(r) if thousandths(t.r) < r => "fail",
                    _ => "pass",
                };
            }
        }
    }
    let ground = buildup.element == "floor_on_ground";
    let theta_e = buildup.theta_e.filter(|_| !ground);
    if ground {
        missing.push(GROUND_NOT_MODELLED.to_owned());
    } else if theta_e.is_none() {
        missing.push(
            "no theta_e: the design outdoor temperature of the place (STN 73 0540-3 / ČSN 73 0540-3)"
                .to_owned(),
        );
    }
    if !ground {
        if buildup.theta_i.is_none() && country != Some("CZ") {
            missing.push("no theta_i: indoor temperature (°C)".to_owned());
        }
        for (value, input) in [
            (buildup.phi_i, "phi_i: indoor relative humidity (%)"),
            (buildup.phi_e, "phi_e: outdoor relative humidity (%)"),
        ] {
            if value.is_none() {
                missing.push(format!("no {input}"));
            }
        }
    }
    let (mut f_rsi, mut f_rsi_cr, mut surface) = (None, None, "not_verified");
    let mut theta_si_c = None;
    let (mut condensation_status, mut condenses_in) = ("not_verified", Vec::new());
    if let (Some(t), Some(theta_i), Some(theta_e)) = (bounded, buildup.theta_i, theta_e) {
        let f = 1.0 - 0.25 / (0.25 + t.r_members + rse);
        f_rsi = Some(f);
        theta_si_c = Some(theta_e + f * (theta_i - theta_e));
        let p_i = buildup.phi_i.map(|phi| phi / 100.0 * p_sat(theta_i));
        if theta_i <= theta_e {
            missing.push(WINTER_GRADIENT.to_owned());
        } else if let Some(p_i) = p_i {
            let cr = (dew_point(p_i / 0.8) - theta_e) / (theta_i - theta_e);
            surface = if thousandths(f) >= thousandths(cr) {
                "pass"
            } else {
                "fail"
            };
            f_rsi_cr = Some(cr);
        }
        if let (Some(p_i), Some(phi_e)) = (p_i, buildup.phi_e)
            && let Some(wet) = condensation(
                &t.bay_path,
                (theta_i, theta_e),
                (p_i, phi_e / 100.0 * p_sat(theta_e)),
                (rsi, rse),
                &mut missing,
            )
        {
            if !wet.is_empty() {
                let conditions = if theta_i > theta_e {
                    "in the design winter state"
                } else {
                    "under the supplied conditions"
                };
                missing.push(format!(
                    "vapour condenses in {wet:?} {conditions}; compliance is not verified"
                ));
            } else if theta_i > theta_e {
                condensation_status = "pass";
            }
            condenses_in = wet;
        }
    }
    let annual_balance = annual_balance(buildup, bounded);
    let mut status = verdict(&[transmittance_status, surface, condensation_status]);
    if let Some(reason) = annual_balance.warning() {
        missing.push(reason.to_owned());
        if status == "pass" {
            status = "not_verified".to_owned();
        }
    }
    ThermalCheck {
        name: buildup.name.clone(),
        element: buildup.element.clone(),
        u_w_m2k: result.as_ref().map(|t| t.u),
        r_m2k_w: result.as_ref().map(|t| t.r),
        requirement: requirement_text,
        limit,
        transmittance: transmittance_status.to_owned(),
        f_rsi,
        theta_si_c,
        f_rsi_cr,
        surface: surface.to_owned(),
        condensation: condensation_status.to_owned(),
        monthly_climate_supplied: buildup.monthly_climate.is_some(),
        indicative_cycle: match annual_balance {
            AnnualBalance::NotVerified {
                reason: BalanceSkip::MultipleInterfaces,
            } => indicative_cycle(buildup),
            _ => None,
        },
        annual_balance,
        condenses_in,
        status,
        missing,
    }
}

/// The thermal check of every build-up the program declares.
#[must_use]
pub fn thermal_checks(model: &crate::ProgramModel) -> ThermalReport {
    if model.thermal.is_empty() {
        return ThermalReport::default();
    }
    let country = model.site.as_ref().map(|site| site.country.as_str());
    ThermalReport {
        basis: BASIS.map(str::to_owned).to_vec(),
        buildups: model.thermal.iter().map(|b| check(b, country)).collect(),
    }
}

/// EN ISO 6946 Table 8: thickness mm, thermal resistance m²K/W of an
/// unventilated air layer with heat flowing up, sideways and down.
const AIR_LAYER_R: [(f64, [f64; 3]); 9] = [
    (0.0, [0.0, 0.0, 0.0]),
    (5.0, [0.11, 0.11, 0.11]),
    (7.0, [0.13, 0.13, 0.13]),
    (10.0, [0.15, 0.15, 0.15]),
    (15.0, [0.16, 0.17, 0.17]),
    (25.0, [0.16, 0.18, 0.19]),
    (50.0, [0.16, 0.18, 0.21]),
    (100.0, [0.16, 0.18, 0.22]),
    (300.0, [0.16, 0.18, 0.23]),
];

/// The column of Table 8 for the way heat flows through `element`, as
/// [`surfaces`] takes R_si of table 7: up through a roof or a ceiling, sideways
/// through a wall, down through a floor (R1122ac, review §4 P3: every element
/// was given the column of heat flowing down, the largest).
fn heat_flow(element: &str) -> usize {
    match element {
        "steep_roof" | "roof" | "ceiling_under_unheated" => 0,
        "wall" => 1,
        _ => 2,
    }
}

/// The largest thermal resistance of an unventilated air layer of this
/// thickness in `element`, interpolated linearly as Table 8 allows; that of
/// 300 mm beyond it.
fn max_air_layer_r(thickness_mm: f64, element: &str) -> f64 {
    let column = heat_flow(element);
    let [.., (_, thickest)] = AIR_LAYER_R;
    AIR_LAYER_R
        .windows(2)
        .find(|pair| thickness_mm <= pair[1].0)
        .map_or(thickest[column], |pair| {
            let ((t0, r0), (t1, r1)) = (pair[0], pair[1]);
            r0[column] + (r1[column] - r0[column]) * (thickness_mm - t0) / (t1 - t0)
        })
}

/// One layer of `thermal_check(name)` from its dict: `read(key)` is the
/// number under key, if given.
pub(crate) fn layer(
    name: &str,
    element: &str,
    label: String,
    ventilated: bool,
    read: impl Fn(&str) -> anyhow::Result<Option<f64>>,
) -> anyhow::Result<Layer> {
    let positive = |key: &str| -> anyhow::Result<Option<f64>> {
        read(key)?
            .map(|value| {
                if value <= 0.0 {
                    anyhow::bail!(
                        "thermal_check({name:?}): layer {label:?} {key} must be positive, got {value}"
                    );
                }
                Ok(value)
            })
            .transpose()
    };
    let thickness_mm = positive("thickness")?.ok_or_else(|| {
        anyhow::anyhow!("thermal_check({name:?}): layer {label:?} needs a thickness")
    })?;
    for (key, other) in [("lambda", "r"), ("mu", "sd")] {
        if read(key)?.is_some() && read(other)?.is_some() {
            anyhow::bail!(
                "thermal_check({name:?}): layer {label:?} takes {key} or {other}, not both"
            );
        }
    }
    // r stands for an unventilated air layer; EN ISO 6946 Table 8 bounds it by
    // the layer's thickness (review 2026-11-20 ac P3, 2026-11-21 ac P3).
    let max_r = max_air_layer_r(thickness_mm, element);
    if let Some(r) = positive("r")?.filter(|r| *r > max_r + ketchup_tolerance::ROUNDING) {
        anyhow::bail!(
            "thermal_check({name:?}): layer {label:?} r {r} is more than an unventilated air \
             layer of {thickness_mm} mm gives, at most {max_r:.3} m²K/W (EN ISO 6946 Table 8); \
             give a material by its lambda"
        );
    }
    for key in ["mu", "infill_mu"] {
        if positive(key)?.is_some_and(|mu| mu < 1.0) {
            anyhow::bail!("thermal_check({name:?}): layer {label:?} {key} is at least 1 (air)");
        }
    }
    // A framed layer of buildup(): "spacing" between its members, each "stud" wide.
    let frame = match positive("spacing")? {
        None => None,
        Some(spacing) => {
            let width = positive("stud")?.unwrap_or(60.0);
            if width >= spacing {
                anyhow::bail!(
                    "thermal_check({name:?}): layer {label:?} spacing must exceed its studs"
                );
            }
            Some(Frame {
                fraction: width / spacing,
                infill_lambda: positive("infill_lambda")?,
                infill_mu: positive("infill_mu")?,
            })
        }
    };
    Ok(Layer {
        lambda: positive("lambda")?,
        r: positive("r")?,
        mu: positive("mu")?,
        sd_m: positive("sd")?,
        ventilated,
        frame,
        thickness_mm,
        name: label,
    })
}

/// U and R of a build-up as `thermal_check()` returns them, when every layer has lambda.
#[must_use]
pub fn u_and_r(buildup: &Buildup) -> Option<(f64, f64)> {
    let (layers, ventilated) = counted(buildup);
    let (rsi, rse) = surfaces(&buildup.element);
    transmittance(
        layers,
        rsi,
        if ventilated { rsi } else { rse },
        &mut Vec::new(),
    )
    .map(|t| (t.u, t.r))
}
