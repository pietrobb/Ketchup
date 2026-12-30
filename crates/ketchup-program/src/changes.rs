//! What an edit changed between two reports of one program: which issues came
//! and went, which parts now touch, join, overlap or stand apart otherwise,
//! and what carries what, each with its numbers before and after. A caller
//! sees the effect of moving one part without comparing two whole reports.

use crate::frame::Obb;
use crate::joint_kind::fastening;
use crate::loads::Loads;
use crate::measured::Measured;
use crate::model::JointFastening;
use crate::near_gap::{NEAR_GAP, NEAR_GAP_UNVERIFIED};
use crate::relations::{OverlapStatus, RELATIONS_TRUNCATED, Relation, RelationJoint, RelationKind};
use crate::validate::{
    CHECKS_UNVERIFIED, COLLISION_UNVERIFIED, IMPORT_UNREAD, PURCHASED_ASSEMBLY_CONTACT, Severity,
};
use crate::{ProgramModel, Report};
use ketchup_model::tolerance::CONTACT_FIT_MM;
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};

mod issues;
mod joint_names;
mod messages;
mod refused;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    Added,
    Removed,
    Changed,
    /// A report has the pair only from the boxes of its parts: one of the two,
    /// so that their difference says nothing of the edit, or both alike while
    /// the edit changed a part, whose solid may sit otherwise now. So too a
    /// part in a recess whose numbers are the same though the edit changed one
    /// of the two, where its play is not all measured. So too what
    /// carries what, where a report does not know whether a support carries:
    /// it neither came nor went, and the loads of the others are those
    /// without it. So too an issue whose check one of the reports left open
    /// (`motion_unverified`, `collision_unverified`) or did not make (those of
    /// `workshop()`, or of a condition the program does not state there or that
    /// asks for less), or whose limit the edit eased or accepted: what the other
    /// found may have been there all along. So too a small gap one of the two
    /// programs states as meant.
    NotComparable,
}

/// One entry that differs. `before` and `after` hold what differs (and the
/// kind of a relation), `None` for a report without the entry.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Change {
    pub change: ChangeKind,
    /// An issue's kind; `relation`; `carries` (the first part rests on the
    /// second); `joint` or `member` for their checks.
    pub about: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub severity: Option<Severity>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub joint: Option<String>,
    pub parts: Vec<String>,
    pub before: Option<Value>,
    pub after: Option<Value>,
    /// The number of an issue's check on each side, where one was measured
    /// there: `before` and `after` of an issue are its sentences.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub measured_before: Option<Measured>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub measured_after: Option<Measured>,
}

/// How many entries of each kind a list of changes holds.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
pub struct Counts {
    pub added: usize,
    pub removed: usize,
    pub changed: usize,
    pub not_comparable: usize,
}

impl Counts {
    #[must_use]
    pub fn of(changes: &[Change]) -> Self {
        let mut counts = Self::default();
        for change in changes {
            *match change.change {
                ChangeKind::Added => &mut counts.added,
                ChangeKind::Removed => &mut counts.removed,
                ChangeKind::Changed => &mut counts.changed,
                ChangeKind::NotComparable => &mut counts.not_comparable,
            } += 1;
        }
        counts
    }
}

/// Every difference of two reports, the most telling first in each list.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ReportChanges {
    pub issues: Vec<Change>,
    /// The kinds of issues one of the reports lists only up to a limit, in name
    /// order: `issues` leaves out what the cut list cannot prove, so none of
    /// these kinds there does not mean none came or went.
    pub incomplete: Vec<&'static str>,
    pub relations: Vec<Change>,
    /// What rests on what, and the checks of joints and members.
    pub statics: Vec<Change>,
}

/// The names parts of an earlier report have now, by the name they had.
pub type Renames = BTreeMap<String, String>;

/// `renames` followed by those `model` declares with `continue_part()`, which
/// rename the copies of a shared member with it.
#[must_use]
pub fn renamed_by(mut renames: Renames, model: &ProgramModel) -> Renames {
    let mut continued = model.continuations.clone();
    model.name_copies(&mut continued);
    for (now, was) in continued {
        for name in renames.values_mut().filter(|name| **name == was) {
            name.clone_from(&now);
        }
        renames.entry(was).or_insert(now);
    }
    renames
}

impl Report {
    /// Whether the report lists every issue and relation of its model, so what
    /// it does not list is not there: its checks ended, nothing was cut, and
    /// every bought part was read. Only the kinds of issues a check lists up to
    /// a limit may go on past it: [`ReportChanges::incomplete`] names them.
    #[must_use]
    pub fn lists_everything(&self) -> bool {
        !self.checks_pending()
            && self.truncated.is_none()
            && !self.issues.iter().any(|issue| {
                [CHECKS_UNVERIFIED, RELATIONS_TRUNCATED, IMPORT_UNREAD].contains(&issue.kind)
            })
    }

    /// The kinds of issues whose check stopped listing them at its limit, which
    /// an issue without parts says. The search for collisions ends there, so
    /// what else it finds is cut too.
    fn cut_kinds(&self) -> BTreeSet<&'static str> {
        const COLLISION: &str = "collision";
        (self.issues.iter())
            .filter(|issue| issue.parts.is_empty())
            .flat_map(|issue| match issue.kind {
                COLLISION => &[COLLISION, COLLISION_UNVERIFIED, PURCHASED_ASSEMBLY_CONTACT][..],
                COLLISION_UNVERIFIED => &[COLLISION_UNVERIFIED],
                NEAR_GAP => &[NEAR_GAP, NEAR_GAP_UNVERIFIED],
                _ => &[],
            })
            .copied()
            .collect()
    }
}

impl ReportChanges {
    /// The differences of `after` from `before`, whose parts are called as in
    /// `renames` now. Both reports have to list everything
    /// ([`Report::lists_everything`]): an entry one left out reads as gone.
    #[must_use]
    pub fn between(before: &Report, renames: &Renames, after: &Report) -> Self {
        let cut = [before.cut_kinds(), after.cut_kinds()];
        Self {
            issues: issues::issue_changes(before, renames, after, &cut),
            incomplete: cut[0].union(&cut[1]).copied().collect(),
            relations: relation_changes(before, renames, after),
            statics: static_changes(before, renames, after),
        }
    }
}

fn now<'a>(renames: &'a Renames, name: &'a str) -> &'a str {
    renames.get(name).map_or(name, String::as_str)
}

/// What `report` calls each of its parts, by the name it has now.
fn were<'a>(report: &'a Report, renames: &'a Renames) -> BTreeMap<&'a str, &'a str> {
    (report.part_prints.keys())
        .map(|name| (now(renames, name), name.as_str()))
        .collect()
}

fn kind_of(before: bool, after: bool) -> ChangeKind {
    match (before, after) {
        (false, _) => ChangeKind::Added,
        (_, false) => ChangeKind::Removed,
        _ => ChangeKind::Changed,
    }
}

/// Whether the relation was read off the boxes of parts that may differ from
/// their boxes.
fn on_boxes(relation: &Relation) -> bool {
    relation.approx
        || matches!(
            relation.status,
            Some(OverlapStatus::Unverified | OverlapStatus::BoxesOnly | OverlapStatus::Unchecked)
        )
}

/// Whether how the two parts sit was not measured on their solids, which may
/// sit otherwise than the relation says.
pub(crate) fn unmeasured(relation: &Relation) -> bool {
    match relation.kind {
        RelationKind::Overlap => matches!(
            relation.status,
            Some(OverlapStatus::Unverified | OverlapStatus::Unchecked)
        ),
        RelationKind::Gap => relation.approx || relation.gap_mm.is_none(),
        RelationKind::Contact | RelationKind::Touch => relation.approx,
    }
}

/// Whether an edit of one of the parts may have changed how loosely they fit
/// without a number of the relation telling: its play in the recess was not all
/// measured, only how deep the part reaches in and over what area it touches
/// (review run 1904). A socket cut by the part itself has no play of its own.
/// Solids that only touch or stand apart though their boxes `reach` into each
/// other sit in a recess as well, one an outline or a cut left: its floor may be
/// all they touch, and a gap is the least of those around (review run 1906).
fn play_untold(relation: &Relation, reach: bool) -> bool {
    let in_recess = match relation.status {
        None | Some(OverlapStatus::BoxesOnly) => reach,
        Some(OverlapStatus::Pocket | OverlapStatus::Removed) => true,
        Some(OverlapStatus::Subtracted) => relation.area_mm2.is_none(),
        Some(OverlapStatus::Joint) => relation.area_mm2.is_some() || relation.approx,
        _ => false,
    };
    in_recess && (relation.play.is_empty() || relation.play_unmeasured)
}

/// Whether the numbers of the two relations come from the same measurement.
fn comparable(a: &Relation, b: &Relation) -> bool {
    let gaps = [a, b].map(|relation| (relation.kind == RelationKind::Gap, relation.gap_mm));
    let one_gap_unknown = matches!(gaps, [(true, a), (true, b)] if a.is_some() != b.is_some());
    // Boxes that overlap in one, solids that do in the other.
    let [a_open, b_open] =
        [a, b].map(|relation| relation.kind == RelationKind::Overlap && unmeasured(relation));
    // The area alone differs, and one of the two reports does not know it.
    let one_area_unknown = a.kind == RelationKind::Overlap
        && a.area_mm2.is_some() != b.area_mm2.is_some()
        && (a.kind, a.status, a.depth_mm) == (b.kind, b.status, b.depth_mm);
    on_boxes(a) == on_boxes(b)
        && !one_gap_unknown
        && !one_area_unknown
        && !only_open_play_differs(a, b)
        && a_open == b_open
}

/// Whether the two differ in the play alone, and only where one of them did not
/// measure it.
fn only_open_play_differs(a: &Relation, b: &Relation) -> bool {
    let without = |relation: &Relation| Relation {
        play: Vec::new(),
        play_unmeasured: false,
        joints: Vec::new(),
        ..relation.clone()
    };
    let measured_otherwise = || {
        (a.play.iter()).any(|one| {
            (b.play.iter().filter(|other| other.axis == one.axis)).any(|other| {
                (one.sides_mm.iter().zip(&other.sides_mm))
                    .any(|(one, other)| one.zip(*other).is_some_and(|(one, other)| one != other))
            })
        })
    };
    (a.play_unmeasured || b.play_unmeasured)
        && (&a.play, a.play_unmeasured) != (&b.play, b.play_unmeasured)
        && without(a) == without(b)
        && !measured_otherwise()
}

/// The relation with its parts in name order, called as they are now.
fn ordered(relation: &Relation, renames: &Renames) -> Relation {
    let mut relation = relation.clone();
    relation.parts = relation.parts.map(|part| now(renames, &part).to_owned());
    relation.cut_in = relation.cut_in.map(|part| now(renames, &part).to_owned());
    if relation.parts[0] > relation.parts[1] {
        relation.parts.reverse();
        relation.direction = relation.direction.map(|value| 0.0 - value);
        if let Some(faces) = &mut relation.faces {
            faces.reverse();
        }
    }
    relation
}

/// The relations of `report` by their parts, called as they are now.
fn by_parts(report: &Report, renames: &Renames) -> BTreeMap<[String; 2], Relation> {
    (report.relations.iter())
        .map(|relation| ordered(relation, renames))
        .map(|relation| (relation.parts.clone(), relation))
        .collect()
}

/// Whether the edit changed the part called so now.
fn edited<'a>(
    before: &'a Report,
    renames: &'a Renames,
    after: &'a Report,
) -> impl Fn(&String) -> bool + 'a {
    let prints: BTreeMap<&str, u64> = (before.part_prints.iter())
        .map(|(name, print)| (now(renames, name), *print))
        .collect();
    move |name| prints.get(name.as_str()) != after.part_prints.get(name)
}

/// Whether the boxes of the two parts, called so now, reach into each other in
/// one of the reports.
fn boxes_reach<'a>(
    before: &'a Report,
    renames: &'a Renames,
    after: &'a Report,
) -> impl Fn(&[String; 2]) -> bool + 'a {
    let old: BTreeMap<&str, &Obb> = (before.part_boxes.iter())
        .map(|(name, obb)| (now(renames, name), obb))
        .collect();
    let new: BTreeMap<&str, &Obb> = (after.part_boxes.iter())
        .map(|(name, obb)| (name.as_str(), obb))
        .collect();
    move |[a, b]| {
        [&old, &new].into_iter().any(|boxes| {
            (boxes.get(a.as_str()).zip(boxes.get(b.as_str())))
                .is_some_and(|(a, b)| a.separation(b) < -CONTACT_FIT_MM)
        })
    }
}

fn relation_changes(before: &Report, renames: &Renames, after: &Report) -> Vec<Change> {
    let (mut old, new) = (by_parts(before, renames), by_parts(after, &Renames::new()));
    joint_names::follow_in_relations(&mut old, (before, renames), &new);
    let edited = edited(before, renames, after);
    let reach = boxes_reach(before, renames, after);
    let pairs: BTreeSet<_> = old.keys().chain(new.keys()).collect();
    let mut changes = Vec::new();
    for parts in pairs {
        let (was, is) = (old.get(parts), new.get(parts));
        let same = was == is;
        // The joints are declared, so they say nothing of how the parts sit.
        let sits = |relation: &Relation| Relation {
            joints: Vec::new(),
            ..relation.clone()
        };
        let sits_same = was.map(sits) == is.map(sits);
        let open = |is: &Relation| unmeasured(is) || play_untold(is, reach(parts));
        let untold = sits_same && parts.iter().any(&edited) && is.is_some_and(open);
        if same && !untold {
            continue;
        }
        let comparable = !untold && was.zip(is).is_none_or(|(was, is)| comparable(was, is));
        let (before, after) = (was.map(relation_state), is.map(relation_state));
        let (before, after) = if untold {
            (before.map(Value::Object), after.map(Value::Object))
        } else {
            differing(before, after)
        };
        changes.push((
            relation_rank(was, is, comparable),
            Change {
                measured_before: None,
                measured_after: None,
                change: if comparable {
                    kind_of(was.is_some(), is.is_some())
                } else {
                    ChangeKind::NotComparable
                },
                about: "relation".to_owned(),
                severity: None,
                joint: None,
                parts: parts.to_vec(),
                before,
                after,
            },
        ));
    }
    in_order(changes)
}

fn in_order(mut changes: Vec<(u8, Change)>) -> Vec<Change> {
    changes.sort_by_key(|(rank, _)| *rank);
    changes.into_iter().map(|(_, change)| change).collect()
}

/// Whether the edit took a joint of the pair away, or made one fasten nothing.
fn lost_joint(was: &Relation, is: Option<&Relation>) -> bool {
    let is = is.map_or(&[][..], |is| &is.joints);
    let holding = |joints: &[RelationJoint]| {
        (joints.iter())
            .filter(|joint| fastening(&joint.kind) != JointFastening::Unfastened)
            .count()
    };
    is.len() < was.joints.len() || holding(is) < holding(&was.joints)
}

/// Parts that run into each other first, then what lost its hold, then other
/// kinds of meeting, new neighbours and mere numbers. A joint is declared, so
/// that it went is known also where the numbers are not comparable.
fn relation_rank(was: Option<&Relation>, is: Option<&Relation>, comparable: bool) -> u8 {
    let kind = |relation: Option<&Relation>| relation.map(|relation| relation.kind);
    let clashes = is.is_some_and(|relation| {
        matches!(
            relation.status,
            Some(OverlapStatus::Collision | OverlapStatus::Unverified)
        )
    });
    let lost_hold = was.is_some_and(|was| {
        was.kind == RelationKind::Contact && kind(is) != Some(RelationKind::Contact)
    });
    if was.is_some_and(|was| lost_joint(was, is)) {
        u8::from(!(comparable && clashes))
    } else if !comparable {
        5
    } else if clashes {
        0
    } else if lost_hold {
        1
    } else if was.is_none() {
        3
    } else if kind(was) != kind(is) {
        2
    } else {
        4
    }
}

fn relation_state(relation: &Relation) -> Map<String, Value> {
    let mut state = object(json!(relation));
    state.remove("parts");
    state
}

fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

/// Both states without what they share, the kind of a relation aside and that
/// it was read off the boxes or is an estimate: a number without `approx` is
/// one of the solids, and one without `estimated` is known. A load that is an
/// estimate on either side stays on both, though the numbers are equal.
fn differing(
    mut before: Option<Map<String, Value>>,
    mut after: Option<Map<String, Value>>,
) -> (Option<Value>, Option<Value>) {
    if let (Some(before), Some(after)) = (&mut before, &mut after) {
        let estimated = before.contains_key("estimated") || after.contains_key("estimated");
        let shared: Vec<String> = before
            .iter()
            .filter(|(key, value)| {
                !["kind", "approx", "estimated"].contains(&key.as_str())
                    && !(estimated && *key == "loads_n")
                    && after.get(*key) == Some(*value)
            })
            .map(|(key, _)| key.clone())
            .collect();
        for key in shared {
            before.remove(&key);
            after.remove(&key);
        }
    }
    (before.map(Value::Object), after.map(Value::Object))
}

fn tenths(value: f64) -> f64 {
    (value * 10.0).round() / 10.0 + 0.0
}

const NOT_VERIFIED: &str = "not_verified";

fn not_verified(state: &Map<String, Value>) -> bool {
    state.get("status") == Some(&json!(NOT_VERIFIED))
}

/// Whether two reports tell what the edit did to a bearing: whether it came or
/// went where the one that has it counted it, else what it takes.
fn bearing_known(was: Option<&Map<String, Value>>, is: Option<&Map<String, Value>>) -> bool {
    match (was, is) {
        (Some(was), Some(is)) => !not_verified(was) && !not_verified(is),
        (Some(one), None) | (None, Some(one)) => one.contains_key("loads_n"),
        (None, None) => true,
    }
}

/// What identifies an entry of the statics: what it is about, the joint's
/// name, and its parts.
type StaticKey = (&'static str, Option<String>, Vec<String>);

/// Every bearing of a member on a support, summed over its places, and the
/// verdict of every joint and member check. A bearing that is not verified, or
/// whose loads are not all known, has that `status` and why (`missing`); one
/// that takes an assumed share of a load says why in `estimated`.
fn static_states(report: &Report, renames: &Renames) -> StaticStates {
    let name = |part: &str| now(renames, part).to_owned();
    let mut borne: BTreeMap<[String; 2], (Loads, f64, bool)> = BTreeMap::new();
    for member in &report.loads.members {
        for reaction in &member.reactions {
            let (loads, contact, lifted) = borne
                .entry([name(&member.part), name(&reaction.part)])
                .or_insert_with(|| (Loads::new(), 0.0, true));
            for (kind, newtons) in &reaction.loads_n {
                *loads.entry(kind.clone()).or_default() += newtons;
            }
            *contact += reaction.contact_mm2;
            *lifted &= reaction.lifted_off;
        }
    }
    let mut states: StaticStates = borne
        .into_iter()
        .map(|(parts, (loads, contact, lifted))| {
            let loads: Loads = (loads.into_iter())
                .map(|(kind, newtons)| (kind, tenths(newtons)))
                .collect();
            let mut state = object(json!({"loads_n": loads, "contact_mm2": tenths(contact)}));
            if lifted {
                state.insert("lifted_off".to_owned(), json!(true));
            }
            (("carries", None, parts.to_vec()), state)
        })
        .collect();
    for member in &report.loads.members {
        let missing: Vec<&str> = (member.missing.iter())
            .filter(|reason| report.loads.open_loads.contains(*reason))
            .map(String::as_str)
            .collect();
        if missing.is_empty() {
            continue;
        }
        let may = (report.loads.doubtful_supports.iter())
            .filter(|doubt| doubt.part == member.part)
            .filter_map(|doubt| doubt.on.as_ref());
        for on in may.chain(member.reactions.iter().map(|reaction| &reaction.part)) {
            let parts = vec![name(&member.part), name(on)];
            let state = states.entry(("carries", None, parts)).or_default();
            state.insert("status".to_owned(), json!(NOT_VERIFIED));
            state.insert("missing".to_owned(), json!(missing));
        }
    }
    let mut estimates: BTreeMap<[String; 2], BTreeSet<&String>> = BTreeMap::new();
    for estimate in &report.loads.estimated_reactions {
        estimates
            .entry([name(&estimate.part), name(&estimate.on)])
            .or_default()
            .extend(&estimate.reasons);
    }
    for (parts, reasons) in estimates {
        states
            .entry(("carries", None, parts.to_vec()))
            .or_default()
            .insert("estimated".to_owned(), json!(reasons));
    }
    for joint in &report.joints {
        let parts = joint.parts.iter().map(|part| name(part)).collect();
        states.insert(
            ("joint", Some(joint.joint.clone()), parts),
            object(json!({"status": joint.status, "utilization": joint.utilization})),
        );
    }
    for member in &report.design.members {
        states.insert(
            ("member", None, vec![name(&member.part)]),
            object(
                json!({"status": member.status, "utilization": member.utilization,
                "governing": member.governing}),
            ),
        );
    }
    states
}

type StaticStates = BTreeMap<StaticKey, Map<String, Value>>;

/// Where the loads of `report` go down, from which part to which, a member or
/// not, by the names the parts have now.
fn ways_down(report: &Report, renames: &Renames, states: &StaticStates) -> BTreeSet<[String; 2]> {
    let name = |part: &str| now(renames, part).to_owned();
    (report.loads.passed_on.iter())
        .flat_map(|passed| (passed.on.iter()).map(|on| [name(&passed.part), name(on)]))
        .chain(
            (states.keys())
                .filter(|key| key.0 == "carries")
                .map(|key| [key.2[0].clone(), key.2[1].clone()]),
        )
        .collect()
}

/// Marks as not verified what `report` does not tell of the supports `other`
/// has: each it does not look at, though both parts are there and nothing says
/// they are apart, and the loads and checks which differ for that. Both reports
/// come with the names their parts have now.
fn mark_unread(
    states: &mut StaticStates,
    (report, renames): (&Report, &Renames),
    other: &StaticStates,
    (other_report, other_renames): (&Report, &Renames),
) {
    let names = were(report, renames);
    let other_names = were(other_report, other_renames);
    let apart: BTreeMap<[&str; 2], bool> = (report.relations.iter())
        .map(|relation| {
            let mut pair = [relation.parts[0].as_str(), relation.parts[1].as_str()];
            pair.sort_unstable();
            let apart = relation.kind == RelationKind::Gap
                && relation.joints.is_empty()
                && !unmeasured(relation);
            (pair, apart)
        })
        .collect();
    let ways = ways_down(report, renames, states);
    let other_ways = ways_down(other_report, other_renames, other);
    let mut open: Vec<(String, String)> = Vec::new();
    for way in &other_ways {
        let key = ("carries", None, way.to_vec());
        // Without a row there, the part is no member: only its load goes down.
        let member = other.contains_key(&key);
        if states.contains_key(&key) || (!member && ways.contains(way)) {
            continue;
        }
        let [part, on] = [0, 1].map(|index| {
            let name = way[index].as_str();
            names.get(name).copied().unwrap_or(name)
        });
        let mut pair = [part, on];
        pair.sort_unstable();
        if pair
            .iter()
            .any(|&name| !report.part_prints.contains_key(name))
            || apart.get(&pair).copied().unwrap_or(true)
        {
            continue;
        }
        let now = way[1].as_str();
        let declared = (other_report.unread_supports)
            .declared_to_carry(other_names.get(now).copied().unwrap_or(now));
        let unread = &report.unread_supports;
        let reason = if member {
            unread.why(part, on, declared)
        } else {
            unread.why_not_passed(part, on, declared)
        };
        if let Some(reason) = reason {
            if member {
                let state = object(json!({"status": NOT_VERIFIED, "missing": [reason]}));
                states.insert(key, state);
            }
            open.extend(way.iter().map(|name| (name.clone(), reason.clone())));
        }
    }
    // The other supports of the part take what that one does not, and so does
    // what stands under either.
    let mut below: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for [part, on] in ways.union(&other_ways) {
        below.entry(part).or_default().insert(on);
    }
    let mut seen = BTreeSet::new();
    while let Some((part, reason)) = open.pop() {
        if !seen.insert((part.clone(), reason.clone())) {
            continue;
        }
        let rows = states
            .range_mut(("carries", None, vec![part.clone()])..)
            .take_while(|(key, _)| key.0 == "carries" && key.2[0] == part);
        for (key, state) in rows {
            if !state.contains_key("loads_n") {
                continue;
            }
            // A load of no known size (review run 1769) shows in no number.
            if other.get(key).is_some_and(|other| {
                other.get("loads_n") == state.get("loads_n")
                    && (not_verified(state) || !not_verified(other))
            }) {
                continue;
            }
            state.insert("status".to_owned(), json!(NOT_VERIFIED));
            let missing = state.entry("missing").or_insert_with(|| json!([]));
            if let Value::Array(missing) = missing
                && !missing.contains(&json!(reason))
            {
                missing.push(json!(reason));
            }
        }
        for on in below.get(part.as_str()).into_iter().flatten() {
            open.push(((*on).to_owned(), reason.clone()));
        }
    }
    // A check made with those loads tells no more than they do.
    for (key, state) in states.iter_mut().filter(|(key, _)| key.0 != "carries") {
        let differs = (other.get(key)).is_some_and(|other| {
            other.get("utilization") != state.get("utilization") || not_verified(other)
        });
        if !differs || not_verified(state) {
            continue;
        }
        let missing: BTreeSet<&String> = (seen.iter())
            .filter(|(_, reason)| {
                (key.2.iter()).all(|part| seen.contains(&(part.clone(), reason.clone())))
            })
            .map(|(_, reason)| reason)
            .collect();
        if !missing.is_empty() {
            state.insert("missing".to_owned(), json!(missing));
        }
    }
}

fn static_changes(before: &Report, renames: &Renames, after: &Report) -> Vec<Change> {
    let mut old = static_states(before, renames);
    let mut new = static_states(after, &Renames::new());
    joint_names::follow_in_statics(&mut old, (before, renames), &new);
    let told = old.clone();
    let none = Renames::new();
    mark_unread(&mut old, (before, renames), &new, (after, &none));
    mark_unread(&mut new, (after, &none), &told, (before, renames));
    let edited = edited(before, renames, after);
    let keys: BTreeSet<_> = old.keys().chain(new.keys()).cloned().collect();
    let mut changes = Vec::new();
    for key in keys {
        let (was, is) = (old.remove(&key), new.remove(&key));
        let carries = key.0 == "carries";
        // The words of a reason alone (a part called otherwise) are no change.
        let said = |state: &Option<Map<String, Value>>| {
            let mut state = state.clone();
            if let Some(state) = &mut state {
                state.remove("missing");
                if let Some(why) = state.get_mut("estimated") {
                    *why = json!(true);
                }
            }
            state
        };
        let same = said(&was) == said(&is);
        // An assumed share may stay the same where the real one moved.
        let open = carries
            && (is.as_ref())
                .is_some_and(|state| not_verified(state) || state.contains_key("estimated"));
        if same && !(open && key.2.iter().any(&edited)) {
            continue;
        }
        // A check has `missing` only where its loads were not all looked at.
        let unread = [&was, &is]
            .into_iter()
            .flatten()
            .any(|state| !carries && state.contains_key("missing"));
        let change = if same || unread || (carries && !bearing_known(was.as_ref(), is.as_ref())) {
            ChangeKind::NotComparable
        } else {
            kind_of(was.is_some(), is.is_some())
        };
        let fails = is
            .as_ref()
            .is_some_and(|state| state.get("status") == Some(&json!("fail")));
        let status = |state: &Option<Map<String, Value>>| {
            state
                .as_ref()
                .and_then(|state| state.get("status").cloned())
        };
        let turned = status(&was) != status(&is);
        let rank = match change {
            _ if fails && turned => 0,
            _ if turned => 1,
            ChangeKind::Removed => 2,
            ChangeKind::Added => 3,
            _ => 4,
        };
        let (before, after) = if same {
            (was.map(Value::Object), is.map(Value::Object))
        } else {
            differing(was, is)
        };
        let (about, joint, parts) = key;
        changes.push((
            rank,
            Change {
                measured_before: None,
                measured_after: None,
                change,
                about: about.to_owned(),
                severity: None,
                joint,
                parts,
                before,
                after,
            },
        ));
    }
    in_order(changes)
}
