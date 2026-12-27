//! Whether a printed snap-fit tongue can be snapped in and opened without
//! breaking: the plastics it is judged for and the strain each may take. A
//! printed part is weaker across its layers (Z) than along them (XY), so every
//! plastic has both, each from its maker's data sheet.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The `snap_fit` section of the library's validation rules.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SnapFitRules {
    /// Taken for every plastic: the data sheets give none, and the strain at
    /// the root of a tongue hardly depends on it.
    pub poisson_ratio: f64,
    /// The share of the elongation at break one joining may use.
    pub single_use_share_of_break: f64,
    /// The share of what one joining may use that is left for repeated use.
    pub repeated_use_share: f64,
    /// Where the two shares come from.
    pub source: String,
    pub plastics: BTreeMap<String, PrintedPlastic>,
}

/// A plastic as printed, along its layers and across them.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PrintedPlastic {
    pub xy: PrintedStrength,
    pub z: PrintedStrength,
    /// The data sheet the values come from.
    pub source: String,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PrintedStrength {
    pub elastic_modulus_n_mm2: f64,
    pub tensile_strength_n_mm2: f64,
    pub elongation_at_break_percent: f64,
}

impl SnapFitRules {
    /// The section shipped with the program library.
    ///
    /// # Errors
    /// The library's rules hold no such section.
    pub fn library() -> Result<Self, serde_json::Error> {
        #[derive(Deserialize)]
        struct Rules {
            snap_fit: SnapFitRules,
        }
        serde_json::from_str::<Rules>(crate::library_validation_rules()).map(|rules| rules.snap_fit)
    }

    /// The largest strain, in percent, a tongue of `plastic` may take when it
    /// is bent once, or `repeated`ly.
    #[must_use]
    pub fn allowed_strain_percent(&self, plastic: &PrintedStrength, repeated: bool) -> f64 {
        let linear = 100.0 * plastic.tensile_strength_n_mm2 / plastic.elastic_modulus_n_mm2;
        let once =
            (self.single_use_share_of_break * plastic.elongation_at_break_percent).min(linear);
        if repeated {
            self.repeated_use_share * once
        } else {
            once
        }
    }
}
