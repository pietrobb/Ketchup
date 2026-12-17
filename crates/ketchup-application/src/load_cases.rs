//! Load cases of a machine (mechanism checks B4): named combinations of the
//! self-weight (B1), the contents it carries (B2) and how it travels (B3), such
//! as "empty", "full", "full in a curve" or "full on a slope with a pull".
//!
//! Every case is computed in one run and states its inputs next to the loads of
//! every part, the contents counted as parts at their own centres. A missing or
//! impossible input in any case is never read as zero: every such input of every
//! case is listed and no case is returned.

use crate::contents::{Contents, ContentsReason, ContentsRequest, contents};
use crate::gravity_loads::GravityLoads;
use crate::operation_loads::{
    OperationInputProblem, OperationLoads, OperationRequest, Turn, operation_loads,
};
use ketchup_model::document::{InstancePath, Snapshot};
use ketchup_model::exact_product::ExactResultRegistry;
use ketchup_model::mechanism_catalogue::MechanismCatalogue;
use std::collections::BTreeSet;
use std::fmt;

/// What no load case includes yet, said in every case.
pub const NOT_INCLUDED: &str = "braking and acceleration are not included: travel is steady";

/// One named load case: what the machine carries and how it travels.
#[derive(Clone, Debug)]
pub struct LoadCase<'a> {
    pub name: &'a str,
    /// The containers filled in this case; none is the empty machine.
    pub fills: Vec<ContentsRequest<'a>>,
    pub operation: OperationRequest,
}

/// The inputs and the loads of one load case.
#[derive(Clone, Debug, PartialEq)]
pub struct LoadCaseLoads {
    pub name: String,
    /// Every input of the case in words, braking and acceleration included.
    pub inputs: Vec<String>,
    pub contents: Vec<Contents>,
    /// The loads of every part and of the contents, which come after the parts.
    pub loads: OperationLoads,
}

impl LoadCaseLoads {
    /// The machine with its contents, kg.
    #[must_use]
    pub fn mass_kg(&self) -> f64 {
        self.loads.parts.iter().map(|part| part.mass_kg).sum()
    }

    /// The resultant of all loads of the case, model coordinates, N.
    #[must_use]
    pub fn force_n(&self) -> [f64; 3] {
        self.loads.force_n()
    }
}

/// One input a load case cannot be computed from.
#[derive(Clone, Debug, PartialEq)]
pub enum LoadCaseProblem {
    NoName,
    DuplicateName,
    FilledTwice { container: String },
    ContainerNotWeighed { container: String },
    Contents(ContentsReason),
    Operation(OperationInputProblem),
}

impl fmt::Display for LoadCaseProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoName => write!(f, "the case has no name"),
            Self::DuplicateName => write!(f, "another case has the same name"),
            Self::FilledTwice { container } => {
                write!(f, "{container} is filled twice in the case")
            }
            Self::ContainerNotWeighed { container } => write!(
                f,
                "{container} is not one of the weighed parts, so its own weight would be missing"
            ),
            Self::Contents(reason) => write!(f, "{reason}"),
            Self::Operation(problem) => write!(f, "{problem}"),
        }
    }
}

/// A problem together with the case it was found in.
#[derive(Clone, Debug, PartialEq)]
pub struct CaseProblem {
    pub case: String,
    pub problem: LoadCaseProblem,
}

/// Why there are no load cases: every missing or impossible input of every case.
#[derive(Clone, Debug, PartialEq)]
pub struct LoadCasesError {
    /// Empty only when no case was given.
    pub problems: Vec<CaseProblem>,
}

impl fmt::Display for LoadCasesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.problems.is_empty() {
            return write!(f, "load cases not computed: no case is given");
        }
        write!(f, "load cases not computed: ")?;
        for (index, CaseProblem { case, problem }) in self.problems.iter().enumerate() {
            let separator = if index == 0 { "" } else { "; " };
            write!(f, "{separator}{case:?}: {problem}")?;
        }
        Ok(())
    }
}

impl std::error::Error for LoadCasesError {}

/// The loads of every case, or every input of every case that is missing.
///
/// # Errors
/// A [`LoadCasesError`] listing, case by case, an empty or repeated name, a
/// container filled twice or not among the weighed parts, every reason its
/// contents cannot be computed and every missing operation input.
pub fn load_cases(
    snapshot: &Snapshot,
    exact: Option<&ExactResultRegistry>,
    catalogue: &MechanismCatalogue,
    weights: &GravityLoads,
    cases: &[LoadCase<'_>],
) -> Result<Vec<LoadCaseLoads>, LoadCasesError> {
    let mut problems = Vec::new();
    let mut names = BTreeSet::new();
    let mut computed = Vec::new();
    for case in cases {
        let mut report = |problem| {
            problems.push(CaseProblem {
                case: case.name.to_owned(),
                problem,
            });
        };
        if case.name.trim().is_empty() {
            report(LoadCaseProblem::NoName);
        } else if !names.insert(case.name) {
            report(LoadCaseProblem::DuplicateName);
        }
        let mut filled = BTreeSet::new();
        let mut case_contents = Vec::new();
        for fill in &case.fills {
            let container = container_name(weights, fill.container);
            if !filled.insert(fill.container) {
                report(LoadCaseProblem::FilledTwice { container });
                continue;
            }
            if !is_weighed(weights, fill.container) {
                report(LoadCaseProblem::ContainerNotWeighed { container });
            }
            match contents(snapshot, exact, catalogue, fill) {
                Ok(contents) => case_contents.push(contents),
                Err(error) => error
                    .reasons
                    .into_iter()
                    .for_each(|reason| report(LoadCaseProblem::Contents(reason))),
            }
        }
        let mut loaded = weights.clone();
        loaded
            .parts
            .extend(case_contents.iter().map(Contents::weight));
        match operation_loads(&loaded, &case.operation) {
            Ok(loads) => computed.push(LoadCaseLoads {
                name: case.name.to_owned(),
                inputs: inputs(weights, &case_contents, &case.operation),
                contents: case_contents,
                loads,
            }),
            Err(error) => error
                .problems
                .into_iter()
                .for_each(|problem| report(LoadCaseProblem::Operation(problem))),
        }
    }
    if cases.is_empty() || !problems.is_empty() {
        return Err(LoadCasesError { problems });
    }
    Ok(computed)
}

fn is_weighed(weights: &GravityLoads, path: &InstancePath) -> bool {
    weights.parts.iter().any(|part| &part.instance_path == path)
}

fn container_name(weights: &GravityLoads, path: &InstancePath) -> String {
    weights
        .parts
        .iter()
        .find(|part| &part.instance_path == path)
        .map_or_else(
            || format!("the part at occurrence {}", path.root_occurrence().0),
            |part| format!("{:?}", part.name),
        )
}

/// The case's inputs in words, in the order the loads are built from them.
fn inputs(
    weights: &GravityLoads,
    contents: &[Contents],
    operation: &OperationRequest,
) -> Vec<String> {
    let mut inputs = vec![format!(
        "self-weight of {} parts, {:.3} kg",
        weights.parts.len(),
        weights.mass_kg()
    )];
    if contents.is_empty() {
        inputs.push("empty: no contents".to_owned());
    }
    for filled in contents {
        inputs.push(format!(
            "contents of {:?}: {}, {:.0} mm deep, {:.3} kg",
            filled.container, filled.material, filled.fill_height_mm, filled.mass_kg
        ));
    }
    inputs.push(format!(
        "slope {} % along, {} % across",
        operation.slope_along_percent, operation.slope_across_percent
    ));
    match operation.speed_km_h {
        Some(speed) => inputs.push(format!("speed {speed} km/h")),
        None => inputs.push("no speed: standing or slow travel".to_owned()),
    }
    if let Some(curve) = operation.curve {
        let turn = match curve.turn {
            Turn::Left => "left",
            Turn::Right => "right",
        };
        let radius = curve
            .radius_m
            .map_or(String::new(), |r| format!(" of {r} m"));
        inputs.push(format!("{turn} curve{radius}"));
    }
    if let Some(towing) = operation.towing {
        let [x, y, z] = towing.hitch_mm;
        let pull = towing
            .pull_n
            .map_or(String::new(), |pull| format!("{pull} N "));
        inputs.push(format!("pull {pull}at the hitch ({x}, {y}, {z}) mm"));
    }
    match operation.dynamic_factor {
        Some(factor) => inputs.push(format!("dynamic factor {factor}, entered by hand")),
        None => inputs.push("no bump: dynamic factor 1".to_owned()),
    }
    inputs.push(NOT_INCLUDED.to_owned());
    inputs
}
