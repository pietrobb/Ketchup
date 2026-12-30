//! What a diaphragm holds nothing of is told once, of the first of its sheets
//! that hold nothing of it for one reason. An edit that makes another sheet the
//! first neither puts it right nor brings it (review run 2007).

use super::{Renames, now};
use crate::Report;
use crate::loads::{DECLARED_BRACING_IGNORED, IgnoredBracing};
use crate::validate::Issue;

/// The issue of `report` that tells what `told`, of the other report, does: of
/// the same member, and of its sheet or, where that one neither is refused nor
/// holds the member, of another of `one_diaphragm`, one with the `same` words
/// first. `renames`: those of the report of `told`, then those of `report`.
pub(super) fn told_again<'a>(
    told: &'a Issue,
    report: &'a Report,
    renames: [&'a Renames; 2],
    one_diaphragm: impl Fn(&str, &str) -> bool,
    same: impl Fn(&'a Issue) -> bool,
) -> Option<&'a Issue> {
    let of_member = |message: &str| {
        message.starts_with("diaphragm()") && message.contains("; it holds nothing of ")
    };
    let [sheet, held] = told.parts.as_slice() else {
        return None;
    };
    if told.kind != DECLARED_BRACING_IGNORED || !of_member(&told.message) {
        return None;
    }
    let [sheet, held] = [sheet, held].map(|name| now(renames[0], name));
    let called = |name: &'a String| now(renames[1], name);
    let sheets = |ignored: &'a IgnoredBracing| {
        (ignored
            .parts
            .first()
            .into_iter()
            .chain(&ignored.other_sheets))
        .map(called)
    };
    let alike: Vec<(&'a IgnoredBracing, &'a Issue)> = (report.loads.ignored_bracing.iter())
        .filter(|ignored| of_member(&ignored.reason))
        .filter(|ignored| matches!(&ignored.parts[..], [_, of] if called(of) == held))
        .filter_map(|ignored| {
            let issue = (report.issues.iter()).find(|issue| {
                issue.kind == told.kind
                    && issue.parts == ignored.parts
                    && issue.message.strip_suffix('.') == Some(&ignored.reason)
            })?;
            Some((ignored, issue))
        })
        .collect();
    let own = (alike.iter()).find(|(ignored, _)| sheets(ignored).any(|name| name == sheet));
    if let Some((_, issue)) = own {
        return Some(issue);
    }
    let holds = (report.loads.members.iter())
        .filter(|load| called(&load.part) == held)
        .flat_map(|load| &load.braced_by)
        .any(|brace| called(&brace.part) == sheet);
    let mut beside: Vec<&'a Issue> = (alike.iter())
        .filter(|(ignored, _)| !holds && sheets(ignored).any(|name| one_diaphragm(sheet, name)))
        .map(|(_, issue)| *issue)
        .collect();
    beside.sort_by_key(|issue| !same(issue));
    beside.first().copied()
}
