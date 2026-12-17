//! Mechanism check A5: the rolling bearing a revolute joint turns in. From the forces on
//! the joint it gives the static safety s0 = C0 / P0 and, at a given speed, the basic
//! rating life L10 = (C / P)^p (p = 3 for ball, 10/3 for roller bearings) in millions of
//! revolutions and hours, and reports a joint tilted beyond what the bearing allows.
//! Values are typed in by hand until the bearing catalogue (A6).

use crate::assembly_joint::AssemblyJointKind;

/// Above any load rating a bearing of Kečup's scale has.
const MAX_RATING_N: f64 = 1.0e9;
/// Above any axial load factor a catalogue gives.
const MAX_AXIAL_FACTOR: f64 = 100.0;

/// The rolling elements, which set the life exponent p.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum BearingKind {
    /// p = 3.
    Ball,
    /// p = 10/3.
    Roller,
}

impl BearingKind {
    #[must_use]
    pub fn life_exponent(self) -> f64 {
        match self {
            Self::Ball => 3.0,
            Self::Roller => 10.0 / 3.0,
        }
    }
}

/// A bearing as its maker's sheet gives it.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct JointBearing {
    /// Such as "UCP 205" or "6205-2RS".
    pub designation: String,
    pub kind: BearingKind,
    /// C, N.
    pub dynamic_load_rating_n: f64,
    /// C0, N.
    pub static_load_rating_n: f64,
    /// How far the shaft may tilt in the bearing: about 2° for a UCP/UCF insert, 0.1° for
    /// a deep groove ball bearing.
    pub permissible_tilt_deg: f64,
    /// Y in P = Fr + Y·Fa. With X taken as 1 this is never below the catalogue's P.
    pub axial_factor: f64,
    /// Y0 in P0 = Fr + Y0·Fa.
    pub static_axial_factor: f64,
}

/// What the joint does to its bearing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BearingDuty {
    /// Force square to the joint axis, N (either sign).
    pub radial_n: f64,
    /// Force along the joint axis, N (either sign).
    pub axial_n: f64,
    /// Revolutions per minute (either sign); `None` for a joint that only swings or stands.
    pub speed_rpm: Option<f64>,
    /// How far the shaft is tilted in the bearing, degrees (either sign).
    pub tilt_deg: f64,
}

/// L10 at the duty's speed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BearingLife {
    pub million_revolutions: f64,
    pub hours: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum BearingFinding {
    /// The bearing is tilted beyond its permissible tilt.
    TiltedBeyondPermissible { tilt_deg: f64, permissible_deg: f64 },
}

impl std::fmt::Display for BearingFinding {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TiltedBeyondPermissible {
                tilt_deg,
                permissible_deg,
            } => write!(
                formatter,
                "the bearing is tilted {tilt_deg}° beyond its permissible {permissible_deg}°"
            ),
        }
    }
}

/// The answer for one duty. An unloaded bearing has infinite safety and life.
#[derive(Clone, Debug, PartialEq)]
pub struct BearingCheck {
    pub static_safety: f64,
    pub life: Option<BearingLife>,
    pub findings: Vec<BearingFinding>,
}

impl JointBearing {
    /// Only a revolute joint turns in a bearing.
    #[must_use]
    pub fn is_valid_for(&self, kind: AssemblyJointKind) -> bool {
        let rating = |value: f64| value.is_finite() && value > 0.0 && value <= MAX_RATING_N;
        let factor = |value: f64| value.is_finite() && (0.0..=MAX_AXIAL_FACTOR).contains(&value);
        matches!(kind, AssemblyJointKind::Revolute { .. })
            && !self.designation.trim().is_empty()
            && rating(self.dynamic_load_rating_n)
            && rating(self.static_load_rating_n)
            && self.permissible_tilt_deg.is_finite()
            && (0.0..=90.0).contains(&self.permissible_tilt_deg)
            && factor(self.axial_factor)
            && factor(self.static_axial_factor)
    }

    /// `None` for a joint that cannot carry this bearing or a duty that is not a number.
    #[must_use]
    pub fn check(&self, kind: AssemblyJointKind, duty: &BearingDuty) -> Option<BearingCheck> {
        let finite = duty.radial_n.is_finite()
            && duty.axial_n.is_finite()
            && duty.tilt_deg.is_finite()
            && duty.speed_rpm.is_none_or(f64::is_finite);
        if !self.is_valid_for(kind) || !finite {
            return None;
        }
        let (radial, axial) = (duty.radial_n.abs(), duty.axial_n.abs());
        let static_load = radial + self.static_axial_factor * axial;
        let dynamic_load = radial + self.axial_factor * axial;
        let million_revolutions =
            (self.dynamic_load_rating_n / dynamic_load).powf(self.kind.life_exponent());
        let life = duty.speed_rpm.map(|rpm| BearingLife {
            million_revolutions,
            hours: million_revolutions * 1.0e6 / (60.0 * rpm.abs()),
        });
        let tilt = duty.tilt_deg.abs();
        let findings = if tilt > self.permissible_tilt_deg {
            vec![BearingFinding::TiltedBeyondPermissible {
                tilt_deg: tilt,
                permissible_deg: self.permissible_tilt_deg,
            }]
        } else {
            Vec::new()
        };
        Some(BearingCheck {
            static_safety: self.static_load_rating_n / static_load,
            life,
            findings,
        })
    }
}
