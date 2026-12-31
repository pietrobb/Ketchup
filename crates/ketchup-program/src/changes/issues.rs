//! Which issues an edit brought, cleared or left. A check that is open in one
//! report and settled in the other (the exact solids were measured only once)
//! says nothing of the edit: what it found may have been there before.

use super::messages::Messages;
use super::refused::told_again;
use super::{Change, ChangeKind, Renames, by_parts, comparable, edited, kind_of, now, unmeasured};
use crate::clearance::{FREE_SPACE_OCCUPIED, FREE_SPACE_UNVERIFIED};
use crate::connectivity::{DISCONNECTED_GROUP, GROUP_CONTACT_UNVERIFIED};
use crate::expect::EXPECTATION_UNVERIFIED;
use crate::loads::LOAD_TAG_UNUSED;
use crate::measured::Measured as Number;
use crate::motion::{MOTION_BLOCKED, MOTION_UNVERIFIED};
use crate::near_gap::{NEAR_GAP, NEAR_GAP_UNVERIFIED};
use crate::relations::{Relation, RelationKind};
use crate::snap_fit::{SNAP_FIT_FAILED, SNAP_FIT_NOT_EVALUATED};
use crate::stated::{Looked, Stated, all_touch, looked};
use crate::thermal::{THERMAL_FAILED, THERMAL_NOT_VERIFIED};
use crate::validate::{
    COLLISION, COLLISION_UNVERIFIED, FLOATING_PART, HOLE_UNVERIFIED, HOLE_WALL_TOO_THIN, Issue,
    JOINT_UNVERIFIED, JOINT_WITHOUT_CONTACT, MEMBER_NOT_CARRIED, PURCHASED_ASSEMBLY_CONTACT,
    Severity,
};
use crate::workshop::{
    CUTTER_TOO_WIDE, DRILL_MISSING, INNER_CORNER_TOO_TIGHT, TOOL_TOO_SHORT, Unchecked,
};
use crate::{LOOP_OVERWRITES_VARIABLE, Report};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

const NO_CUTTER: &str = "no cutter gets in or reaches the floor, which is told first";
const NO_TOOL: &str = "no tool of the workshop fits, which is told first";

/// The kinds that say a check which can find an issue of `kind` is open.
fn open_kinds(kind: &str) -> &'static [&'static str] {
    match kind {
        // Boxes that meet may hold solids that overlap, or ones just apart.
        COLLISION | PURCHASED_ASSEMBLY_CONTACT | NEAR_GAP => {
            &[COLLISION_UNVERIFIED, NEAR_GAP_UNVERIFIED]
        }
        JOINT_WITHOUT_CONTACT => &[JOINT_UNVERIFIED],
        "expectation_failed" => &[EXPECTATION_UNVERIFIED],
        MOTION_BLOCKED => &[MOTION_UNVERIFIED],
        FREE_SPACE_OCCUPIED => &[FREE_SPACE_UNVERIFIED],
        DISCONNECTED_GROUP => &[GROUP_CONTACT_UNVERIFIED],
        SNAP_FIT_FAILED => &[SNAP_FIT_NOT_EVALUATED],
        THERMAL_FAILED => &[THERMAL_NOT_VERIFIED],
        _ if OF_ONE_HOLE.contains(&kind) => &[HOLE_UNVERIFIED],
        _ => &[],
    }
}

/// Whether the issue says that its check is open. A member that only may not be
/// carried is a warning.
fn is_open(issue: &Issue) -> bool {
    [
        COLLISION_UNVERIFIED,
        NEAR_GAP_UNVERIFIED,
        JOINT_UNVERIFIED,
        EXPECTATION_UNVERIFIED,
        MOTION_UNVERIFIED,
        FREE_SPACE_UNVERIFIED,
        GROUP_CONTACT_UNVERIFIED,
        HOLE_UNVERIFIED,
        SNAP_FIT_NOT_EVALUATED,
    ]
    .contains(&issue.kind)
        || (issue.kind == MEMBER_NOT_CARRIED && issue.severity == Severity::Warning)
}

/// The kinds that are about two parts under the name of what is stated of them.
const OF_A_PAIR: [&str; 3] = [MOTION_BLOCKED, JOINT_WITHOUT_CONTACT, JOINT_UNVERIFIED];

/// The kinds that are about one hole, whose open check names all of a part.
const OF_ONE_HOLE: [&str; 3] = [
    "hole_breaks_through",
    "through_hole_too_shallow",
    HOLE_WALL_TOO_THIN,
];

/// Whether an issue of one kind may be what the other was, its check open or not.
fn of_one_check(a: &str, b: &str) -> bool {
    a == b || open_kinds(a).contains(&b) || open_kinds(b).contains(&a)
}

/// Whether a subject tells issues of `kind` apart. Like holes are one issue,
/// which stays that issue when one of them goes, and so are the joints of a pair,
/// which are all as far apart. A load may be called otherwise.
fn told_apart(kind: &str) -> bool {
    const JOINED: [&str; 7] = [
        LOAD_TAG_UNUSED,
        JOINT_WITHOUT_CONTACT,
        JOINT_UNVERIFIED,
        DRILL_MISSING,
        TOOL_TOO_SHORT,
        CUTTER_TOO_WIDE,
        INNER_CORNER_TOO_TIGHT,
    ];
    !JOINED.contains(&kind)
}

/// What an issue is about: its parts by the names they have now, and its
/// subject where that tells it apart.
#[derive(Clone, Eq, Ord, PartialEq, PartialOrd)]
struct About<'a> {
    parts: Vec<&'a str>,
    subject: Option<&'a str>,
    /// Which of several free spaces of one name.
    space: Option<usize>,
}

/// Issues of one kind about the same that are not the same in both reports.
struct Row<'a> {
    about: About<'a>,
    /// Before and after; at least one is there.
    sides: [Option<&'a Issue>; 2],
}

impl Row<'_> {
    /// The report without the issue: 0 before, 1 after.
    fn missing(&self) -> Option<usize> {
        self.sides.iter().position(Option::is_none)
    }

    fn is_open(&self) -> bool {
        self.sides.iter().flatten().any(|issue| is_open(issue))
    }
}

/// Whether the row is of a build-up whose criteria it tells of are open in one
/// of the reports. One with an open criterion may be decided in the others: U
/// put right is put right, though the humidity is not given.
fn thermal_left_open(row: &Row<'_>, reports: [&Report; 2]) -> bool {
    let (Some(side), Some(issue)) = (row.missing(), row.sides.iter().flatten().next()) else {
        return false;
    };
    let check = |side: usize| {
        (reports[side].thermal.buildups.iter())
            .find(|check| Some(&check.name) == issue.subject.as_ref())
    };
    [THERMAL_FAILED, THERMAL_NOT_VERIFIED].contains(&issue.kind)
        && (check(1 - side).zip(check(side)))
            .is_some_and(|(told, other)| !told.told_is_met_in(other))
}

/// Issues of one kind about the same are one row whose message changed; those
/// alike in both reports, but for the names of parts, are none.
fn differing<'a>(
    before: &'a Report,
    renames: &'a Renames,
    after: &'a Report,
    stated: &[Stated; 2],
    messages: &Messages<'_>,
) -> Vec<Row<'a>> {
    type Listed<'a> = BTreeMap<(&'a str, About<'a>), [Vec<&'a Issue>; 2]>;
    let subjects: BTreeSet<(&str, &str)> = (after.issues.iter())
        .filter_map(|issue| Some((issue.kind, issue.subject.as_deref()?)))
        .collect();
    // A motion or a condition may be called after its part.
    let called_now = |kind: &'a str, was: &'a str| {
        if renames.is_empty() || subjects.contains(&(kind, was)) {
            return was;
        }
        let mut others = (subjects.iter())
            .filter(|(other, _)| of_one_check(kind, other))
            .map(|(_, is)| *is);
        if others.clone().any(|is| is == was) {
            was
        } else {
            (others.find(|is| messages.same_but_names(was, is))).unwrap_or(was)
        }
    };
    let mut listed = Listed::new();
    let mut taken = BTreeSet::new();
    for (side, report) in [before, after].into_iter().enumerate() {
        for issue in &report.issues {
            let mut parts: Vec<&str> = (issue.parts.iter())
                .map(|part| if side == 0 { now(renames, part) } else { part })
                .collect();
            parts.sort_unstable();
            let subject = (issue.subject.as_deref())
                .filter(|_| told_apart(issue.kind))
                .map(|subject| match side {
                    0 => called_now(issue.kind, subject),
                    _ => subject,
                });
            let mut space = None;
            if [FREE_SPACE_OCCUPIED, FREE_SPACE_UNVERIFIED].contains(&issue.kind)
                && let (Some(name), Some(&part)) = (subject, parts.first())
            {
                let near = &stated[1].free_spaces(&stated[0], name, part)[side];
                // Two spaces of one tool body have the part in the same place.
                space = (near.iter())
                    .filter(|(_, where_mm)| Some(where_mm) == issue.where_mm.as_ref())
                    .map(|(number, _)| *number)
                    .find(|number| taken.insert((side, name, part, *number)));
            }
            let about = About {
                parts,
                subject,
                space,
            };
            listed.entry((issue.kind, about)).or_default()[side].push(issue);
        }
    }
    let mut rows = Vec::new();
    for ((_, about), [mut was, mut is]) in listed {
        is.retain(|issue| {
            // The message of an overwritten variable names lines, which an edit above moves.
            let same = was.iter().position(|old| {
                (issue.kind == LOOP_OVERWRITES_VARIABLE || messages.same(old, issue))
                    && old.severity == issue.severity
            });
            same.map(|index| was.remove(index)).is_none()
        });
        // Those of the same operations are one row, the rest as they come.
        let mut paired = Vec::new();
        is.retain(|issue| {
            let like =
                (was.iter()).position(|old| old.subject.is_some() && old.subject == issue.subject);
            like.map(|index| paired.push([was.remove(index), *issue]))
                .is_none()
        });
        rows.extend(paired.into_iter().map(|sides| Row {
            about: about.clone(),
            sides: sides.map(Some),
        }));
        rows.extend((0..was.len().max(is.len())).map(|index| Row {
            about: about.clone(),
            sides: [was.get(index).copied(), is.get(index).copied()],
        }));
    }
    rows
}

/// Fills in the rows of what a diaphragm holds nothing of, where the report
/// without the issue tells it of another sheet; told alike there, it is none.
fn told_of_other_sheets<'a>(
    rows: &mut Vec<Row<'a>>,
    reports: [&'a Report; 2],
    renames: [&'a Renames; 2],
    stated: &[Stated; 2],
    messages: &Messages<'_>,
) {
    let mut seen: Vec<[&Issue; 2]> = Vec::new();
    rows.retain_mut(|row| {
        let Some((side, told)) = row
            .missing()
            .zip(row.sides.iter().flatten().next().copied())
        else {
            return true;
        };
        let pair = |other: &'a Issue| {
            if side == 0 {
                [other, told]
            } else {
                [told, other]
            }
        };
        let same = |other: &'a Issue| {
            let [was, is] = pair(other);
            messages.same(was, is)
        };
        let one_diaphragm = |a: &str, b: &str| stated.iter().any(|of| of.one_diaphragm(a, b));
        let renames = [renames[1 - side], renames[side]];
        let Some(other) = told_again(told, reports[side], renames, one_diaphragm, same) else {
            return true;
        };
        let sides = pair(other);
        row.sides = sides.map(Some);
        let again = (seen.iter())
            .any(|seen| (seen.iter().zip(sides)).all(|(seen, issue)| std::ptr::eq(*seen, issue)));
        seen.push(sides);
        !same(other) && !again
    });
}

/// Whether both are about one check. A motion is blocked by a pair of parts,
/// while its open check names those the motion joins; that of the holes is one
/// for all of a part.
fn same_check(kind: &str, a: &About<'_>, b: &About<'_>) -> bool {
    (a.subject == b.subject || OF_ONE_HOLE.contains(&kind))
        && a.space == b.space
        && (kind == MOTION_BLOCKED || a.parts == b.parts)
}

/// `cut`: the kinds each report lists only in part. One missing from such a
/// list may be there all the same, so it neither came nor went for certain.
pub(super) fn issue_changes(
    before: &Report,
    renames: &Renames,
    after: &Report,
    cut: &[BTreeSet<&'static str>; 2],
) -> Vec<Change> {
    let measured = Measured {
        relations: [by_parts(before, renames), by_parts(after, &Renames::new())],
    };
    let edited = edited(before, renames, after);
    let kept = Renames::new();
    let messages = Messages::of([before, after], [renames, &kept]);
    let unchecked = [unchecked(before, renames), unchecked(after, &kept)];
    let stated = [
        (before.stated).called(|name| now(renames, name).to_owned()),
        after.stated.clone(),
    ];
    let present: [BTreeSet<&str>; 2] = [
        (before.part_prints.keys())
            .map(|name| now(renames, name))
            .collect(),
        after.part_prints.keys().map(String::as_str).collect(),
    ];
    let mut rows = differing(before, renames, after, &stated, &messages);
    told_of_other_sheets(
        &mut rows,
        [before, after],
        [renames, &kept],
        &stated,
        &messages,
    );
    let (open, settled): (Vec<_>, Vec<_>) = (rows.into_iter())
        .filter(|row| {
            let kind = row.sides.iter().flatten().map(|issue| issue.kind).next();
            row.missing()
                .zip(kind)
                .is_none_or(|(side, kind)| !cut[side].contains(kind))
        })
        .partition(|row| {
            let open = |issue: &&Issue| issue.kind == THERMAL_NOT_VERIFIED;
            row.is_open()
                || (row.sides.iter().flatten().any(open) && thermal_left_open(row, [before, after]))
        });
    let came_or_went = |row: &Row<'_>| {
        (row.about.parts.iter()).any(|part| present[0].contains(part) != present[1].contains(part))
    };
    // What the edit left of a group may be as far apart as it was (review run 1979).
    let left_apart = |row: &Row<'_>| -> Vec<&str> {
        let of_group = (row.sides[0].filter(|_| row.missing() == Some(1)))
            .is_some_and(|was| [DISCONNECTED_GROUP, GROUP_CONTACT_UNVERIFIED].contains(&was.kind));
        let mut left: Vec<&str> = (present[1].iter().copied())
            .filter(|part| of_group && row.about.parts.contains(part))
            .collect();
        if all_touch(&left, &after.relations) {
            left.clear();
        }
        left
    };
    let mut told = BTreeSet::new();
    let mut changes = Vec::new();
    for row in settled {
        let Some(issue) = row.sides[1].or(row.sides[0]) else {
            continue;
        };
        let mut sides = row.sides;
        // A motion one report found blocked, while the other knew no such part.
        let with_part = issue.kind == MOTION_BLOCKED && came_or_went(&row);
        let not_comparable = if let Some(side) = row.missing().filter(|_| !with_part) {
            let decided = issue.kind == THERMAL_FAILED && !thermal_left_open(&row, [before, after]);
            let kinds = if decided { &[] } else { open_kinds(issue.kind) };
            for (index, other) in open.iter().enumerate() {
                let left_open = other.sides[side].filter(|other| kinds.contains(&other.kind));
                if left_open.is_some() && same_check(issue.kind, &row.about, &other.about) {
                    sides[side] = sides[side].or(left_open);
                    told.insert(index);
                }
            }
            // Open alike in both reports, the check is in no row, and what blocks
            // the motion in one may block it in the other.
            if issue.kind == MOTION_BLOCKED {
                let same = |other: &Issue| {
                    let [was, is] = if side == 0 {
                        [other, issue]
                    } else {
                        [issue, other]
                    };
                    (was.subject.as_ref().zip(is.subject.as_ref()))
                        .is_some_and(|(was, is)| messages.same_but_names(was, is))
                };
                let left_open = ([before, after][side].issues.iter())
                    .find(|other| kinds.contains(&other.kind) && same(other));
                sides[side] = sides[side].or(left_open);
            }
            sides[side].is_some()
                || (kinds.iter().any(|kind| cut[side].contains(kind))
                    && measured.left_open(&row.about.parts, side))
                || (issue.kind == FLOATING_PART && measured.held_on_boxes(&row.about.parts, side))
        } else {
            match issue.kind {
                // The least volume the boxes prove, then that of the solids.
                COLLISION => !issue.parts.iter().any(&edited),
                NEAR_GAP | JOINT_WITHOUT_CONTACT | "expectation_failed" => {
                    measured.otherwise(&row.about.parts)
                }
                _ => false,
            }
        };
        let mut said = sides.map(|side| side.map(|issue| issue.message.clone()));
        let mut numbers = sides.map(|side| side.and_then(|issue| issue.measured.clone()));
        // The workshop's checks leave no issue when they are not made, or one of
        // the operations checked alone.
        let mut unmade = false;
        for side in [0, 1] {
            let why =
                (row.sides[1 - side].zip(row.about.parts.first())).and_then(|(told, part)| {
                    let [here, there] = [side, 1 - side].map(|side| unchecked[side].get(part));
                    (here?.why(told.kind, told.subject.as_deref(), there?)).or_else(|| {
                        let names = if side == 0 { renames } else { &kept };
                        behind_a_tool([before, after][side], names, part, told)
                    })
                });
            if let Some(why) = why {
                unmade = true;
                not_checked(&mut said[side], why);
            }
        }
        // One now accepted, or under an eased limit, is not put right either.
        if row.missing() == Some(1)
            && !unmade
            && !came_or_went(&row)
            && let Some(&part) = row.about.parts.first()
        {
            let accepted =
                (after.bom.limits_accepted.iter()).find(|accepted| accepted.is_of(issue, part));
            let [was, is] = [0, 1].map(|side| unchecked[side].get(part));
            if let Some(accepted) = accepted {
                unmade = true;
                said[1] = Some(accepted.told());
                numbers[1] = Some(accepted.measured());
            } else if let Some(why) = is.zip(was).and_then(|(is, was)| is.eased(issue.kind, was)) {
                unmade = true;
                not_checked(&mut said[1], why);
            }
        }
        // Nor does what is looked for only in a layer laid from sheets.
        if row.missing() == Some(1)
            && let Some(why) = stated[1].not_laid(&stated[0], issue)
        {
            unmade = true;
            not_checked(&mut said[1], why);
        }
        // Nor does a condition the program no longer states, or no more so.
        let parts = if came_or_went(&row) {
            Some(left_apart(&row)).filter(|left| !left.is_empty())
        } else {
            Some(row.about.parts.clone())
        };
        if let Some((side, parts)) = row.missing().zip(parts) {
            let reports = [before, after];
            let pair = measured.pair(&row.about.parts);
            let names_now = if side == 0 { renames } else { &kept };
            // What it found there of the same, asked by another condition.
            let found = |of_it: &dyn Fn(&Issue, &[&str]) -> bool| {
                (reports[side].issues.iter()).find(|other| {
                    let kind =
                        other.kind == issue.kind || open_kinds(issue.kind).contains(&other.kind);
                    let mut parts: Vec<&str> = (other.parts.iter())
                        .map(|part| now(names_now, part))
                        .collect();
                    parts.sort_unstable();
                    kind && of_it(other, &parts)
                })
            };
            let found = match looked(
                side,
                issue,
                &parts,
                reports,
                &stated,
                &measured.relations,
                pair,
            ) {
                Looked::Yes => None,
                Looked::No(why) => {
                    unmade = true;
                    not_checked(&mut said[side], why);
                    None
                }
                Looked::Settled(there) => {
                    unmade = true;
                    said[side] = Some(there.to_string());
                    numbers[side] = there.measured();
                    None
                }
                Looked::Under(names) => found(&|other, parts| {
                    other.subject.as_ref().is_some_and(|s| names.contains(s))
                        && (!OF_A_PAIR.contains(&other.kind) || parts == row.about.parts)
                }),
                Looked::Among(groups) => found(&|_, parts| {
                    (groups.iter())
                        .any(|group| group.iter().map(String::as_str).eq(parts.iter().copied()))
                }),
            };
            if let Some(found) = found {
                unmade = true;
                if said[side].is_none() {
                    said[side] = Some(found.message.clone());
                    numbers[side].clone_from(&found.measured);
                }
            }
        }
        let change = if not_comparable || unmade {
            ChangeKind::NotComparable
        } else {
            kind_of(row.sides[0].is_some(), row.sides[1].is_some())
        };
        changes.push(told_as(change, issue, &row.about, said, numbers));
    }
    for (index, row) in open.iter().enumerate() {
        let Some(issue) = row.sides[1].or(row.sides[0]) else {
            continue;
        };
        if told.contains(&index) {
            continue;
        }
        // The check of a part only one report has came or went with it.
        let with_part = came_or_went(row) && left_apart(row).is_empty();
        let change = if with_part && row.missing().is_some() {
            kind_of(row.sides[0].is_some(), row.sides[1].is_some())
        } else {
            ChangeKind::NotComparable
        };
        let said = (row.sides).map(|side| side.map(|issue| issue.message.clone()));
        let numbers = (row.sides).map(|side| side.and_then(|issue| issue.measured.clone()));
        changes.push(told_as(change, issue, &row.about, said, numbers));
    }
    // What is wrong now before what was put right, errors first; what the edit
    // may have nothing to do with last.
    changes.sort_by_key(|change| {
        (
            change.change == ChangeKind::NotComparable,
            change.after.is_none(),
            change.severity,
        )
    });
    changes
}

fn not_checked(said: &mut Option<String>, why: impl std::fmt::Display) {
    let told = said.take().map_or_else(String::new, |told| told + "; ");
    *said = Some(format!("{told}not checked: {why}"));
}

/// Why `report` did not judge what `told` is about, where it tells of no tool
/// for one of the same operations: inner corners and how deep a tool has to
/// reach are judged only once one fits (review runs 1914, 1918).
fn behind_a_tool(
    report: &Report,
    renames: &Renames,
    part: &str,
    told: &Issue,
) -> Option<&'static str> {
    let (first, why) = match told.kind {
        INNER_CORNER_TOO_TIGHT => ([CUTTER_TOO_WIDE, TOOL_TOO_SHORT], NO_CUTTER),
        TOOL_TOO_SHORT => ([CUTTER_TOO_WIDE, DRILL_MISSING], NO_TOOL),
        _ => return None,
    };
    let names = |issue: &Issue| -> BTreeSet<String> {
        (issue.subject.iter())
            .flat_map(|names| names.split(", ").map(ToOwned::to_owned))
            .collect()
    };
    (report.issues.iter())
        .filter(|issue| first.contains(&issue.kind))
        .filter(|issue| issue.parts.iter().any(|name| now(renames, name) == part))
        .any(|issue| !names(issue).is_disjoint(&names(told)))
        .then_some(why)
}

/// The checks of `workshop()` not made, by the names the parts have now.
fn unchecked<'a>(report: &'a Report, renames: &'a Renames) -> BTreeMap<&'a str, &'a Unchecked> {
    (report.unchecked.iter())
        .map(|(name, unchecked)| (now(renames, name), unchecked))
        .collect()
}

fn told_as(
    change: ChangeKind,
    issue: &Issue,
    about: &About<'_>,
    [was, is]: [Option<String>; 2],
    [measured_before, measured_after]: [Option<Number>; 2],
) -> Change {
    Change {
        change,
        about: issue.kind.to_owned(),
        severity: Some(issue.severity),
        joint: None,
        parts: about.parts.iter().map(|&part| part.to_owned()).collect(),
        before: was.map(|message| json!(message)),
        after: is.map(|message| json!(message)),
        measured_before,
        measured_after,
    }
}

/// How the parts sit before and after, to tell what only one report measured.
struct Measured {
    relations: [BTreeMap<[String; 2], Relation>; 2],
}

impl Measured {
    /// Whether a pair of `parts` has its numbers from the boxes in one report
    /// and from the solids in the other.
    fn otherwise(&self, parts: &[&str]) -> bool {
        self.relations[0].iter().any(|(pair, was)| {
            pair.iter().all(|part| parts.contains(&part.as_str()))
                && (self.relations[1].get(pair)).is_some_and(|is| !comparable(was, is))
        })
    }

    /// How the two `parts` sit in each report.
    fn pair(&self, parts: &[&str]) -> [Option<&Relation>; 2] {
        let &[a, b] = parts else {
            return [None, None];
        };
        let pair = [a, b].map(ToOwned::to_owned);
        [0, 1].map(|side| self.relations[side].get(&pair))
    }

    /// Whether a pair of `parts` was not measured in the report `side`, whose
    /// list of open checks may have left it out.
    fn left_open(&self, parts: &[&str], side: usize) -> bool {
        self.relations[side].iter().any(|(pair, relation)| {
            pair.iter().all(|part| parts.contains(&part.as_str())) && unmeasured(relation)
        })
    }

    /// Whether what `parts` are held by in the report `side` meets there only by
    /// the boxes, while the other report measured the solids.
    fn held_on_boxes(&self, parts: &[&str], side: usize) -> bool {
        let mut reached: BTreeSet<&str> = parts.iter().copied().collect();
        let mut held = Vec::new();
        let mut left: Vec<_> = (self.relations[side].iter())
            .filter(|(_, relation)| {
                relation.kind != RelationKind::Gap || !relation.joints.is_empty()
            })
            .collect();
        loop {
            let (near, far): (Vec<_>, Vec<_>) = (left.into_iter())
                .partition(|(pair, _)| pair.iter().any(|part| reached.contains(part.as_str())));
            if near.is_empty() {
                break;
            }
            for (pair, relation) in near {
                reached.extend(pair.iter().map(String::as_str));
                held.push((pair, relation));
            }
            left = far;
        }
        held.into_iter().any(|(pair, relation)| {
            unmeasured(relation)
                && (self.relations[1 - side].get(pair)).is_some_and(|other| !unmeasured(other))
        })
    }
}
