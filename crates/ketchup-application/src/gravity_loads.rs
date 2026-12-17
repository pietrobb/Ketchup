//! Self-weight of an assembly (mechanism checks B1): every part's weight m·g as
//! one point force at its centre of mass, from the same masses as the mass
//! report. Nothing is stored; the loads are computed from the model each time.
//!
//! Gravity is the document's declared vector (`physics.gravity_*_m_s2`, as the
//! gravity-support validator reads it) or else standard gravity along −Z. A part
//! that cannot be weighed (no density, no solid yet, hidden, scaled) stops the
//! whole check: a sum of the rest would look like the whole.

use crate::mass_properties::{Weighed, weigh_parts};
use crate::validation::assistant_gravity_input;
use crate::validation_rules::ValidationRules;
use ketchup_model::document::{InstancePath, Snapshot};
use ketchup_model::exact_product::ExactResultRegistry;
use ketchup_program::ProgramModel;
use std::collections::BTreeSet;
use std::fmt;

/// Standard gravity (CGPM 1901), m/s².
pub const STANDARD_GRAVITY_M_S2: f64 = 9.80665;
/// Standard gravity along −Z, assumed when the document declares no gravity, m/s².
pub const STANDARD_GRAVITY_DOWN: [f64; 3] = [0.0, 0.0, -STANDARD_GRAVITY_M_S2];

/// What a check says it assumed when the document declares no gravity.
pub(crate) fn standard_gravity_assumption() -> String {
    format!(
        "no gravity vector is declared, so standard gravity {STANDARD_GRAVITY_M_S2} m/s² along -Z was assumed"
    )
}

/// The weight of one part, applied at its centre of mass.
#[derive(Clone, Debug, PartialEq)]
pub struct PartWeight {
    pub instance_path: InstancePath,
    pub name: String,
    pub mass_kg: f64,
    pub point_mm: [f64; 3],
    pub force_n: [f64; 3],
}

/// The self-weight of every part of the checked assembly.
#[derive(Clone, Debug, PartialEq)]
pub struct GravityLoads {
    pub gravity_m_s2: [f64; 3],
    pub parts: Vec<PartWeight>,
}

impl GravityLoads {
    #[must_use]
    pub fn mass_kg(&self) -> f64 {
        self.parts.iter().map(|part| part.mass_kg).sum()
    }

    /// The resultant of all weights, N.
    #[must_use]
    pub fn force_n(&self) -> [f64; 3] {
        std::array::from_fn(|axis| self.parts.iter().map(|part| part.force_n[axis]).sum())
    }

    /// Where the resultant acts: the centre of gravity of the assembly, mm.
    #[must_use]
    pub fn centre_mm(&self) -> [f64; 3] {
        let mass_kg = self.mass_kg();
        std::array::from_fn(|axis| {
            self.parts
                .iter()
                .map(|part| part.mass_kg * part.point_mm[axis])
                .sum::<f64>()
                / mass_kg
        })
    }
}

/// A part the check could not weigh, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnweighedPart {
    pub instance_path: InstancePath,
    pub name: String,
    pub reason: String,
}

/// Why there are no gravity loads: the parts that could not be weighed, or
/// none at all when there was no part to weigh.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GravityLoadsError {
    pub unweighed: Vec<UnweighedPart>,
}

impl fmt::Display for GravityLoadsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.unweighed.is_empty() {
            return write!(
                f,
                "self-weight not computed: there is no visible part to weigh"
            );
        }
        write!(
            f,
            "self-weight not computed, these parts cannot be weighed: "
        )?;
        for (index, part) in self.unweighed.iter().enumerate() {
            let separator = if index == 0 { "" } else { "; " };
            write!(
                f,
                "{separator}{:?} (occurrence {}): {}",
                part.name,
                part.instance_path.root_occurrence().0,
                part.reason
            )?;
        }
        Ok(())
    }
}

impl std::error::Error for GravityLoadsError {}

/// The weight of every visible part (or of those under `scope`), or the parts
/// that cannot be weighed. Arguments as for [`crate::mass_properties::mass_report`].
pub fn gravity_loads(
    snapshot: &Snapshot,
    exact: Option<&ExactResultRegistry>,
    program: Option<&ProgramModel>,
    rules: &ValidationRules,
    scope: Option<&BTreeSet<InstancePath>>,
) -> Result<GravityLoads, GravityLoadsError> {
    let gravity_m_s2 = assistant_gravity_input(snapshot)
        .map_or(STANDARD_GRAVITY_DOWN, |gravity| gravity.vector_m_s2);
    let mut parts = Vec::new();
    let mut unweighed = Vec::new();
    for Weighed {
        path, name, mass, ..
    } in weigh_parts(snapshot, exact, program, rules, scope)
    {
        match mass {
            Ok(mass) => parts.push(PartWeight {
                instance_path: path,
                name,
                mass_kg: mass.kg,
                point_mm: mass.centroid_mm,
                force_n: gravity_m_s2.map(|component| mass.kg * component),
            }),
            Err((_, reason)) => unweighed.push(UnweighedPart {
                instance_path: path,
                name,
                reason,
            }),
        }
    }
    if parts.is_empty() || !unweighed.is_empty() {
        return Err(GravityLoadsError { unweighed });
    }
    Ok(GravityLoads {
        gravity_m_s2,
        parts,
    })
}
