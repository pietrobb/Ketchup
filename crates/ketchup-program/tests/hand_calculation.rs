//! Programs compared with a calculation by hand, of their declared loads only.

use ketchup_program::{Evaluated, ProgramError, Report};
use std::collections::BTreeMap;

/// As [`ketchup_program::run`], for a `source` that says so of the own weight
/// its `self_weight()` does not count.
pub(super) fn run(
    name: &str,
    source: &str,
    overrides: &BTreeMap<String, f64>,
) -> Result<(Evaluated, Report), ProgramError> {
    let source = if source.contains("load_path(") {
        format!("{source}\nweight_left_out(reason = \"calculated by hand without it\")\n")
    } else {
        source.to_owned()
    };
    ketchup_program::run(name, &source, overrides)
}
