//! Mechanism check A4: the load a revolute or prismatic joint needs to move — the drag
//! of a brush in sand, the friction of a slide, a damper. On a revolute joint it is a
//! torque in N·m, on a prismatic joint a force in N. It always opposes the motion; at
//! rest it holds an applied load up to its constant part and the joint does not move.

use crate::assembly_joint::AssemblyJointKind;

/// Above any resisting load or coefficient a machine of Kečup's scale needs.
const MAX_RESISTANCE: f64 = 1.0e9;
/// Above any brush, roller or seal length a machine of Kečup's scale has.
const MAX_LENGTH_MM: f64 = 1.0e6;

/// Whether the joint turns or slides, which sets the units of its resistance.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JointMotion {
    /// N·m, a speed in degrees per second, a coefficient in N·m per rad/s.
    Turning,
    /// N, a speed in mm per second, a coefficient in N per m/s.
    Sliding,
}

impl JointMotion {
    /// Only revolute and prismatic joints carry a resistance.
    #[must_use]
    pub const fn of(kind: AssemblyJointKind) -> Option<Self> {
        match kind {
            AssemblyJointKind::Revolute { .. } => Some(Self::Turning),
            AssemblyJointKind::Prismatic { .. } => Some(Self::Sliding),
            AssemblyJointKind::Fixed | AssemblyJointKind::Helical { .. } => None,
        }
    }

    /// A joint speed (degrees or mm per second) in the coefficient's unit (rad/s or m/s).
    fn si_speed(self, speed: f64) -> f64 {
        match self {
            Self::Turning => speed.to_radians(),
            Self::Sliding => speed / 1000.0,
        }
    }
}

/// How the resisting load is given.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum JointResistance {
    /// The same load at any speed, which is also what it takes to start the joint.
    Constant { load: f64 },
    /// A load proportional to the speed, as in a damper: nothing at rest.
    PerUnitSpeed { load_per_unit_speed: f64 },
    /// A constant load from library data given per metre of the resisting part, such as
    /// brush drag in sand per metre of brush, times that part's length.
    Library {
        reference: String,
        source: String,
        load_per_metre: f64,
        length_mm: f64,
    },
}

/// A load applied to a joint at rest, against its resistance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum JointRestState {
    /// The resistance takes the whole load; the joint stays put.
    Holds,
    /// The load exceeds what the resistance holds; this much is left to move the joint.
    Moves { net_load: f64 },
}

impl JointResistance {
    #[must_use]
    pub fn is_valid_for(&self, kind: AssemblyJointKind) -> bool {
        let value = |value: f64| value.is_finite() && (0.0..=MAX_RESISTANCE).contains(&value);
        JointMotion::of(kind).is_some()
            && match self {
                Self::Constant { load } => value(*load),
                Self::PerUnitSpeed {
                    load_per_unit_speed,
                } => value(*load_per_unit_speed),
                Self::Library {
                    reference,
                    source,
                    load_per_metre,
                    length_mm,
                } => {
                    !reference.trim().is_empty()
                        && !source.trim().is_empty()
                        && value(*load_per_metre)
                        && length_mm.is_finite()
                        && *length_mm > 0.0
                        && *length_mm <= MAX_LENGTH_MM
                        && value(load_per_metre * length_mm / 1000.0)
                }
            }
    }

    /// The part of the load that does not depend on speed: what holds the joint at rest.
    fn constant_load(&self) -> f64 {
        match self {
            Self::Constant { load } => *load,
            Self::PerUnitSpeed { .. } => 0.0,
            Self::Library {
                load_per_metre,
                length_mm,
                ..
            } => load_per_metre * length_mm / 1000.0,
        }
    }

    /// The torque (N·m) or force (N) a drive must supply to keep the joint moving at
    /// `speed` (degrees or mm per second, either sign). `None` for a joint that cannot
    /// carry this resistance.
    #[must_use]
    pub fn load_to_move(&self, kind: AssemblyJointKind, speed: f64) -> Option<f64> {
        let motion = JointMotion::of(kind)?;
        if !self.is_valid_for(kind) || !speed.is_finite() {
            return None;
        }
        Some(match self {
            Self::PerUnitSpeed {
                load_per_unit_speed,
            } => load_per_unit_speed * motion.si_speed(speed).abs(),
            Self::Constant { .. } | Self::Library { .. } => self.constant_load(),
        })
    }

    /// The load the resistance puts on the joint at `speed`: opposite to the motion.
    #[must_use]
    pub fn resisting_load(&self, kind: AssemblyJointKind, speed: f64) -> Option<f64> {
        let load = self.load_to_move(kind, speed)?;
        Some(if speed > 0.0 {
            -load
        } else if speed < 0.0 {
            load
        } else {
            0.0
        })
    }

    /// Whether the joint at rest holds `applied_load` (N·m or N, either sign).
    #[must_use]
    pub fn at_rest(&self, kind: AssemblyJointKind, applied_load: f64) -> Option<JointRestState> {
        if JointMotion::of(kind).is_none() || !self.is_valid_for(kind) || !applied_load.is_finite()
        {
            return None;
        }
        let holding = self.constant_load();
        Some(if applied_load.abs() <= holding {
            JointRestState::Holds
        } else {
            JointRestState::Moves {
                net_load: applied_load - holding.copysign(applied_load),
            }
        })
    }
}
