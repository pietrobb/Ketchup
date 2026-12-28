//! Whether a printed snap-fit tongue can be snapped in and opened without
//! breaking (`snap_fit()`): the plastics it is judged for and the strain each
//! may take. A printed part is weaker across its layers (Z) than along them
//! (XY), so every plastic has both, each from its maker's data sheet. The
//! section of the tongue is taken from the solid of its part and bent by
//! [`section`]; what the program does not give, or the solid does not tell,
//! leaves the tongue not evaluated, never passed.

mod section;

use crate::model::{Part, ProgramModel};
use crate::validate::{Issue, Severity};
use ketchup_geometry::linalg::{dot, normalize, scale, sub};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const SNAP_FIT_FAILED: &str = "snap_fit_failed";
pub const SNAP_FIT_NOT_EVALUATED: &str = "snap_fit_not_evaluated";

pub const BASIS: [&str; 4] = [
    "an estimate until a printed piece confirms it: plane stress, small movements and a linear plastic, on the section through the root and the tip, taken to be the same over the whole width of the tongue; rounded and chamfered edges are left out, which overstates the strain at a rounded root",
    "strain: the largest at either surface of the tongue, a mean over 0.4 mm along it, between the root and one thickness short of the tip",
    "allowed for one use: half the elongation at break, at most tensile strength / modulus; for repeated use 60 % of that (Bayer MaterialScience, Snap-Fit Joints for Plastics)",
    "z: the layers are pulled apart (printed along the tongue); xy: the tongue lies in the layers. The values are of annealed and dried samples, so a piece as printed may take less",
];

/// Within this of along the tongue, or of across it, the print direction is
/// one the data sheets measure; between them no value is known.
// not a tolerance: the sine of 5°.
const DIRECTION_SINE: f64 = 0.087;

/// The most tongues bent at once; each takes tens of megabytes.
const AT_ONCE: usize = 8;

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

/// A tongue `snap_fit()` marks, in the frame of its part, so that it moves
/// with the part.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct SnapTongue {
    pub name: String,
    pub part: String,
    /// On the surface of the tongue where it leaves the body.
    pub root_mm: [f64; 3],
    /// The tip of the tooth.
    pub tip_mm: [f64; 3],
    /// Unit direction the tip gives way in.
    pub bend: [f64; 3],
    /// How far the tip gives way when it is snapped in.
    pub deflection_mm: f64,
    /// How far the tip gives way when it is opened.
    pub opening_deflection_mm: f64,
    /// Where the opening force acts.
    pub opening_at_mm: [f64; 3],
    pub repeated: bool,
    /// Unit direction the layers are stacked in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layers: Option<[f64; 3]>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SnapStatus {
    Pass,
    NotEvaluated,
    /// Bent further than the plastic may be.
    Fail,
    /// Bent past the elongation at break.
    Breaks,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LayerDirection {
    Xy,
    Z,
}

/// One bending of the tongue in one plastic.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct SnapBend {
    pub allowed_percent: f64,
    /// Allowed strain over the strain; under 1 fails.
    pub margin: f64,
    pub force_n: f64,
    pub status: SnapStatus,
}

/// The tongue printed of one plastic.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct SnapPlastic {
    pub plastic: String,
    pub joining: SnapBend,
    pub opening: SnapBend,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct SnapCheck {
    pub name: String,
    pub part: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
    pub repeated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<LayerDirection>,
    /// What was measured on the solid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<TongueSize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joining_strain_percent: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opening_strain_percent: Option<f64>,
    /// Every plastic with known values, whatever the part is made of.
    pub plastics: Vec<SnapPlastic>,
    /// Of the plastic the part is made of.
    pub status: SnapStatus,
    pub missing: Vec<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct TongueSize {
    pub length_mm: f64,
    /// Half way along the tongue.
    pub thickness_mm: f64,
    pub width_mm: f64,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct SnapFitReport {
    pub basis: Vec<String>,
    pub tongues: Vec<SnapCheck>,
}

impl SnapFitReport {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.tongues.is_empty()
    }

    /// Whether some tongue is neither passed nor failed.
    #[must_use]
    pub fn unverified(&self) -> bool {
        self.tongues
            .iter()
            .any(|check| check.status == SnapStatus::NotEvaluated)
    }

    /// An error for each tongue that fails, a warning for each not evaluated.
    #[must_use]
    pub fn issues(&self) -> Vec<Issue> {
        self.tongues.iter().filter_map(SnapCheck::issue).collect()
    }
}

/// The plastic of the rules a part's material names: "PC-FR (white)" is PC-FR.
fn plastic_of<'r>(rules: &'r SnapFitRules, material: &str) -> Option<&'r str> {
    let named = material.split(" (").next().unwrap_or(material).trim();
    rules
        .plastics
        .keys()
        .find(|plastic| plastic.eq_ignore_ascii_case(named))
        .map(String::as_str)
}

impl SnapCheck {
    fn own<'s>(&'s self, rules: &SnapFitRules) -> Option<&'s SnapPlastic> {
        let own = plastic_of(rules, self.material.as_deref()?)?;
        self.plastics.iter().find(|row| row.plastic == own)
    }

    /// The plastics the tongue can be both snapped in and opened in.
    #[must_use]
    pub fn passes_in(&self) -> Vec<&str> {
        self.plastics
            .iter()
            .filter(|row| {
                [&row.joining, &row.opening]
                    .iter()
                    .all(|bend| bend.status == SnapStatus::Pass)
            })
            .map(|row| row.plastic.as_str())
            .collect()
    }

    fn issue(&self) -> Option<Issue> {
        let subject = format!("snap_fit({:?})", self.name);
        let (severity, kind, message, hint) = match self.status {
            SnapStatus::Pass => return None,
            SnapStatus::NotEvaluated => (
                Severity::Warning,
                SNAP_FIT_NOT_EVALUATED,
                format!("{subject}: not evaluated: {}", self.missing.join("; ")),
                "Give what is missing; until then nothing says that the tongue holds.",
            ),
            SnapStatus::Fail | SnapStatus::Breaks => {
                let material = self.material.as_deref().unwrap_or_default();
                let bends = self
                    .plastics
                    .iter()
                    .find(|row| {
                        let named = material.split(" (").next().unwrap_or(material).trim();
                        row.plastic.eq_ignore_ascii_case(named)
                    })
                    .map(|row| [&row.joining, &row.opening]);
                let strains = [self.joining_strain_percent, self.opening_strain_percent];
                let what = bends
                    .into_iter()
                    .flatten()
                    .zip(["snapping in", "opening"])
                    .zip(strains)
                    .filter(|((bend, _), _)| bend.status != SnapStatus::Pass)
                    .map(|((bend, what), strain)| {
                        let verb = if bend.status == SnapStatus::Breaks {
                            "breaks it"
                        } else {
                            "strains it too far"
                        };
                        format!(
                            "{what} {verb} ({:.2} %, allowed {:.2} %)",
                            strain.unwrap_or_default(),
                            bend.allowed_percent
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                (
                    Severity::Error,
                    SNAP_FIT_FAILED,
                    format!("{subject} in {material}: {what}; an estimate, not a test"),
                    "Make the tongue longer or thinner, lower the tooth, press nearer the tip, \
                     lay the tongue in the layers, or take a plastic that passes in the table.",
                )
            }
        };
        Some(Issue {
            source_lines: Vec::new(),
            subject: Some(self.name.clone()),
            severity,
            kind,
            parts: vec![self.part.clone()],
            message,
            where_mm: None,
            hint: hint.to_owned(),
        })
    }
}

/// Unit direction along the tongue, square to its bending; `None` when the tip
/// is not beyond the root.
pub(crate) fn runs_along(tongue: &SnapTongue) -> Option<[f64; 3]> {
    let reach = sub(tongue.tip_mm, tongue.root_mm);
    normalize(sub(reach, scale(tongue.bend, dot(reach, tongue.bend))))
}

/// How the layers lie to the tongue, or why no value holds for them.
fn direction(tongue: &SnapTongue, along: [f64; 3]) -> Result<LayerDirection, String> {
    let Some(layers) = tongue.layers else {
        return Err("no layers=: the direction the part is printed in".to_owned());
    };
    let cosine = dot(layers, along).abs();
    if cosine <= DIRECTION_SINE {
        Ok(LayerDirection::Xy)
    } else if cosine >= (1.0 - DIRECTION_SINE * DIRECTION_SINE).sqrt() {
        Ok(LayerDirection::Z)
    } else {
        Err(
            "the layers lie aslant to the tongue; the data sheets give values only along and \
             across them"
                .to_owned(),
        )
    }
}

fn bend(
    rules: &SnapFitRules,
    plastic: &PrintedStrength,
    bent: section::Bent,
    width_mm: f64,
    repeated: bool,
) -> SnapBend {
    let allowed_percent = rules.allowed_strain_percent(plastic, repeated);
    SnapBend {
        allowed_percent,
        margin: allowed_percent / bent.strain_percent,
        force_n: bent.force_per_width_and_modulus * width_mm * plastic.elastic_modulus_n_mm2,
        status: if bent.strain_percent >= plastic.elongation_at_break_percent {
            SnapStatus::Breaks
        } else if bent.strain_percent > allowed_percent {
            SnapStatus::Fail
        } else {
            SnapStatus::Pass
        },
    }
}

fn check(tongue: &SnapTongue, part: Option<&Part>, rules: &SnapFitRules) -> SnapCheck {
    let mut check = SnapCheck {
        name: tongue.name.clone(),
        part: tongue.part.clone(),
        material: part.and_then(|part| part.material.clone()),
        repeated: tongue.repeated,
        direction: None,
        size: None,
        joining_strain_percent: None,
        opening_strain_percent: None,
        plastics: Vec::new(),
        status: SnapStatus::NotEvaluated,
        missing: Vec::new(),
    };
    let Some(part) = part else {
        check.missing.push(format!(
            "the program has no part {:?} any more",
            tongue.part
        ));
        return check;
    };
    match &check.material {
        None => check.missing.push("the part has no material".to_owned()),
        Some(material) if plastic_of(rules, material).is_none() => check.missing.push(format!(
            "no values for {material:?}; known are {}",
            rules
                .plastics
                .keys()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(", ")
        )),
        Some(_) => {}
    }
    match runs_along(tongue).map(|along| direction(tongue, along)) {
        Some(Ok(direction)) => check.direction = Some(direction),
        Some(Err(reason)) => check.missing.push(reason),
        None => check
            .missing
            .push("the tip lies straight over the root in the direction of bending".to_owned()),
    }
    // Without the direction of the layers no strain says anything.
    let Some(direction) = check.direction else {
        return check;
    };
    let bent = match section::bend_tongue(part, tongue, rules.poisson_ratio) {
        Ok(bent) => bent,
        Err(reason) => {
            check.missing.push(reason);
            return check;
        }
    };
    check.size = Some(bent.size);
    check.joining_strain_percent = Some(bent.joining.strain_percent);
    check.opening_strain_percent = Some(bent.opening.strain_percent);
    check.plastics = rules
        .plastics
        .iter()
        .map(|(name, plastic)| {
            let strength = match direction {
                LayerDirection::Xy => &plastic.xy,
                LayerDirection::Z => &plastic.z,
            };
            let bend = |bent| {
                bend(
                    rules,
                    strength,
                    bent,
                    check.size.map_or(0.0, |size| size.width_mm),
                    tongue.repeated,
                )
            };
            SnapPlastic {
                plastic: name.clone(),
                joining: bend(bent.joining),
                opening: bend(bent.opening),
            }
        })
        .collect();
    if let Some(own) = check.own(rules) {
        let statuses = [own.joining.status, own.opening.status];
        check.status = [SnapStatus::Breaks, SnapStatus::Fail]
            .into_iter()
            .find(|status| statuses.contains(status))
            .unwrap_or(SnapStatus::Pass);
    }
    check
}

/// The tongues, several at a time: bending one takes most of a second.
fn checks(model: &ProgramModel, rules: &SnapFitRules) -> Vec<SnapCheck> {
    let at_once = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(AT_ONCE);
    let mut checks = Vec::with_capacity(model.snap_fits.len());
    for tongues in model.snap_fits.chunks(at_once) {
        std::thread::scope(|scope| {
            let running = tongues
                .iter()
                .map(|tongue| scope.spawn(|| check(tongue, model.part(&tongue.part), rules)))
                .collect::<Vec<_>>();
            checks.extend(running.into_iter().map(|check| {
                check
                    .join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            }));
        });
    }
    checks
}

/// The check of every tongue the program marks.
#[must_use]
pub fn snap_fit_checks(model: &ProgramModel) -> SnapFitReport {
    if model.snap_fits.is_empty() {
        return SnapFitReport::default();
    }
    let tongues = match SnapFitRules::library() {
        Ok(rules) => checks(model, &rules),
        Err(error) => model
            .snap_fits
            .iter()
            .map(|tongue| SnapCheck {
                name: tongue.name.clone(),
                part: tongue.part.clone(),
                material: None,
                repeated: tongue.repeated,
                direction: None,
                size: None,
                joining_strain_percent: None,
                opening_strain_percent: None,
                plastics: Vec::new(),
                status: SnapStatus::NotEvaluated,
                missing: vec![format!("the library's plastics cannot be read: {error}")],
            })
            .collect(),
    };
    SnapFitReport {
        basis: BASIS.map(str::to_owned).to_vec(),
        tongues,
    }
}
