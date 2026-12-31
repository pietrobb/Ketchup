//! What the conditions a program states hold its parts to. An issue missing from
//! a report whose program no longer states its condition, or asks for less, is
//! not put right: nothing looked (review run 1928: an edit that only deleted a
//! failing `expect_motion()` read as one that cleared the way).

mod alternatives;
mod bracing;
mod cut;
mod held;
mod load;
mod overlaps;
mod settled;

use crate::Report;
use crate::changes::unmeasured;
use crate::clearance::{FREE_SPACE_OCCUPIED, FreeSpace};
use crate::connectivity::{DISCONNECTED_GROUP, grouped, join, root};
use crate::cutting::CUTTING_UNPLACED;
use crate::declared_checks::{DeclaredChecks, NotMade, SheetLayer, no_longer_laid, not_made};
use crate::eval::{is_whole_override, number_text};
use crate::expect::{EXPECTATION_UNMEASURABLE, Expectation, Measure};
use crate::loads::{
    ANCHORAGE_SMALL, AREA_LOAD_EDGE_ON, DECLARED_BRACING_IGNORED, FASTENER_OFF_CONTACT,
    JOINT_KIND_DOUBTFUL, JOINT_KIND_UNKNOWN, LOAD_TAG_UNUSED, LOAD_UNASSIGNED, LOADS_UNVERIFIED,
    OWN_WEIGHT_UNCOUNTED,
};
use crate::model::ProgramModel;
use crate::motion::{
    CoveredMotion, JOINT_OUT_OF_RANGE, MOTION_BLOCKED, MOTION_CONDITION_INVALID, covers,
};
use crate::near_gap::{NEAR_GAP, StatedGaps, near_gap_mm};
use crate::relations::{OverlapStatus, Relation, RelationJoint, RelationKind};
use crate::snap_fit::SNAP_FIT_FAILED;
use crate::thermal::{THERMAL_FAILED, THERMAL_NOT_VERIFIED};
use crate::validate::{
    ALTERNATIVES_COUNTED, COLLISION, FLOATING_PART, Issue, JOINT_WITHOUT_CONTACT,
    MEMBER_NOT_CARRIED, PARAM_OUT_OF_RANGE, PROGRAM_CONDITION_FAILED, PURCHASED_ASSEMBLY_CONTACT,
};
use ketchup_model::tolerance::CONTACT_FIT_MM;
use settled::{Allowed, Settled};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// A declared motion and the conditions on it.
#[derive(Clone, Debug, PartialEq)]
struct Motion {
    name: String,
    moving: BTreeSet<String>,
    unit: &'static str,
    travel: [f64; 2],
    position: f64,
    held: Vec<Held>,
    /// What conditions ask that leave its limits, so nothing checks them.
    beyond: Vec<Held>,
}

#[derive(Clone, Debug, PartialEq)]
struct Held {
    subject: String,
    span: [f64; 2],
    clearance_mm: f64,
    ignored: BTreeSet<String>,
    unchecked: BTreeSet<String>,
}

impl Held {
    fn of(covered: &CoveredMotion<'_>) -> Self {
        Self {
            subject: covered.subject(),
            span: [covered.from.min(covered.to), covered.from.max(covered.to)],
            clearance_mm: covered.condition.clearance_mm,
            ignored: covered.ignored.clone(),
            unchecked: covered.unchecked.clone(),
        }
    }

    /// The clearance kept between `parts`; one that may touch keeps none.
    fn clearance_mm(&self, parts: &[&str]) -> f64 {
        if parts.iter().any(|&part| self.ignored.contains(part)) {
            0.0
        } else {
            self.clearance_mm
        }
    }
}

/// The parts of a `group()`, those of the groups in it too.
#[derive(Clone, Debug, PartialEq)]
struct Grouped {
    name: String,
    logical: bool,
    parts: BTreeSet<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Stated {
    motions: Vec<Motion>,
    /// The name of every motion condition, and whether the program has its motion.
    motion_conditions: Vec<(String, bool)>,
    expectations: Vec<Expectation>,
    spaces: Vec<FreeSpace>,
    /// The tags of every part, when a free space counts only some parts.
    tags: BTreeMap<String, BTreeSet<String>>,
    /// The parts a `load_path()` holds to be carried.
    members: BTreeSet<String>,
    groups: Vec<Grouped>,
    checks: Vec<DeclaredChecks>,
    sheet_layers: Vec<SheetLayer>,
    gaps: StatedGaps,
    holds: held::Held,
    overlaps: overlaps::Overlaps,
    cuts: cut::Cuts,
    loads: load::Declared,
    bracing: bracing::Bracing,
    alternatives: alternatives::Alternatives,
}

/// Whether a report without an issue looked for it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Looked {
    Yes,
    /// The conditions of these subjects ask for the same.
    Under(Vec<String>),
    /// It is looked for among all of any of these parts.
    Among(Vec<BTreeSet<String>>),
    No(Why),
    /// What it found is there, but what the program states settles
    /// it: it is meant where that is met only (review run 1989).
    Settled(Settled),
}

/// Why a report did not look for an issue.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Why {
    NoMotionCondition(String),
    Unchecked(String),
    LessClearance {
        parts: String,
        asked_mm: f64,
        needed_mm: f64,
    },
    TravelLeftOut {
        motion: String,
        travel: [f64; 2],
        unit: &'static str,
    },
    /// What is required now.
    AsksLess(String),
    /// What the report says of the condition it could not measure.
    Unmeasurable(String),
    NotStated {
        what: &'static str,
        name: String,
    },
    Ignored {
        part: String,
        space: String,
    },
    NotCounted {
        space: String,
        tags: BTreeSet<String>,
    },
    NoMember(String),
    /// The group of these parts that is no assembly, if there is one.
    NoAssembly(Option<String>),
    WiderGap {
        joint: String,
        allowed_mm: f64,
        asked_mm: f64,
    },
    OneUse,
    NotMade(NotMade),
    NotLaid(String),
    /// The part whose file is not read.
    Unread(String),
    NothingStands,
    OverlapAllowed {
        parts: String,
        by: Allowed,
    },
    NotCut(cut::NotCut),
    NotLoaded(load::NotLoaded),
    NotBraced(bracing::NotBraced),
    /// The part a sheet may be laid out with either way round.
    Turns(String),
    /// The tags of the representations that are all made.
    NoAlternatives(String),
}

impl fmt::Display for Why {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoMotionCondition(motion) => {
                write!(f, "no expect_motion() covers motion {motion}")
            }
            Self::Unchecked(part) => write!(f, "{part} is in unchecked= of expect_motion()"),
            Self::LessClearance {
                parts,
                asked_mm,
                needed_mm,
            } => write!(
                f,
                "expect_motion() asks for {} mm between {parts}, not {} mm",
                number_text(*asked_mm),
                number_text(*needed_mm)
            ),
            Self::TravelLeftOut {
                motion,
                travel: [from, to],
                unit,
            } => write!(
                f,
                "expect_motion() does not cover motion {motion} from {} to {} {unit}",
                number_text(*from),
                number_text(*to)
            ),
            Self::AsksLess(required) => write!(f, "what is required is {required}"),
            Self::Unmeasurable(told) => f.write_str(told),
            Self::NotStated { what, name } => write!(f, "{what} {name:?} is not stated"),
            Self::Ignored { part, space } => {
                write!(f, "{part} is in ignore= of the free space {space:?}")
            }
            Self::NotCounted { space, tags } => {
                let tags: Vec<&str> = tags.iter().map(String::as_str).collect();
                write!(
                    f,
                    "the free space {space:?} counts only parts tagged {}",
                    tags.join(", ")
                )
            }
            Self::NoMember(part) => write!(f, "{part} is in no load_path()"),
            Self::NoAssembly(Some(group)) => write!(
                f,
                "group {group:?} is kind=\"logical\", so nothing looks whether its parts touch"
            ),
            Self::NoAssembly(None) => {
                write!(f, "no group() of kind=\"assembly\" holds all these parts")
            }
            Self::WiderGap {
                joint,
                allowed_mm,
                asked_mm,
            } => write!(
                f,
                "the joint {joint:?} allows a gap of {} mm, not {} mm",
                number_text(*allowed_mm),
                number_text(*asked_mm)
            ),
            Self::OneUse => write!(f, "snap_fit() asks for one use, not for repeated=True"),
            Self::NotMade(check) => check.fmt(f),
            Self::NotLaid(layer) => write!(
                f,
                "layer {layer} gives no \"sheet\", so buildup() lays no sheets there"
            ),
            Self::Unread(part) => write!(
                f,
                "the file of {part} is not read, so nothing looks for parts that float"
            ),
            Self::NothingStands => write!(
                f,
                "no part is grounded or stands on z = 0, so nothing looks for parts that float"
            ),
            Self::OverlapAllowed { parts, by } => {
                write!(f, "whether {parts} still overlap; {by}")
            }
            Self::NotLoaded(why) => why.fmt(f),
            Self::NotBraced(why) => why.fmt(f),
            Self::NotCut(why) => write!(f, "{why}, so no cutting plan lays it out"),
            Self::Turns(part) => write!(
                f,
                "whether {part} fits without being turned on the sheet; nothing holds it one way round"
            ),
            Self::NoAlternatives(tags) => write!(
                f,
                "no alternatives() names {tags}, so nothing looks whether they are counted more than once"
            ),
        }
    }
}

impl Stated {
    pub(crate) fn of(model: &ProgramModel) -> Self {
        let (covered, beyond): (Vec<_>, Vec<_>) = (model.motion_conditions.iter())
            .flat_map(|condition| model.motions_of(condition))
            .partition(CoveredMotion::within_limits);
        let held = |covered: &[CoveredMotion<'_>], motion: &str| -> Vec<Held> {
            (covered.iter())
                .filter(|covered| covered.motion.name == motion)
                .map(Held::of)
                .collect()
        };
        let motions = (model.motions.iter())
            .map(|motion| Motion {
                name: motion.name.clone(),
                moving: model.member_names(&motion.endpoints[1]),
                unit: motion.unit(),
                travel: [motion.limits.min(), motion.limits.max()],
                position: motion.position,
                held: held(&covered, &motion.name),
                beyond: held(&beyond, &motion.name),
            })
            .collect();
        let tagged = (model.free_spaces.iter()).any(|space| !space.only_tags.is_empty());
        Self {
            motions,
            motion_conditions: (model.motion_conditions.iter())
                .map(|condition| {
                    let named = model.motions_of(condition).next().is_some();
                    (condition.name.clone(), named)
                })
                .collect(),
            expectations: model.expectations.clone(),
            spaces: model.free_spaces.clone(),
            tags: (model.parts.iter())
                .filter(|_| tagged)
                .map(|part| (part.name.clone(), part.tags.clone()))
                .collect(),
            members: (model.parts.iter())
                .filter(|part| model.load_paths.iter().any(|path| path.member(part)))
                .map(|part| part.name.clone())
                .collect(),
            groups: grouped(model)
                .map(|(group, parts)| Grouped {
                    name: group.name.clone(),
                    logical: group.logical,
                    parts: parts.into_keys().map(str::to_owned).collect(),
                })
                .collect(),
            checks: model.checked.checks.clone(),
            sheet_layers: model.checked.sheet_layers.clone(),
            gaps: StatedGaps::of(model),
            holds: held::Held::of(model),
            overlaps: overlaps::Overlaps::of(model),
            cuts: cut::Cuts::of(model),
            loads: load::Declared::of(model),
            bracing: bracing::Bracing::of(model),
            alternatives: alternatives::Alternatives::of(model),
        }
    }

    /// The same with the parts called as `now` calls them.
    pub(crate) fn called(&self, now: impl Fn(&str) -> String) -> Self {
        let names = |names: &mut BTreeSet<String>| {
            *names = names.iter().map(|name| now(name)).collect();
        };
        let mut stated = self.clone();
        stated.gaps = self.gaps.called(&now);
        stated.holds = self.holds.called(&now);
        stated.overlaps = self.overlaps.called(&now);
        stated.cuts = self.cuts.called(&now);
        stated.loads = self.loads.called(&now);
        stated.bracing = self.bracing.called(&now);
        stated.alternatives = self.alternatives.called(&now);
        names(&mut stated.members);
        for motion in &mut stated.motions {
            names(&mut motion.moving);
            for held in motion.held.iter_mut().chain(&mut motion.beyond) {
                names(&mut held.ignored);
                names(&mut held.unchecked);
            }
        }
        for (_, measure) in (stated.expectations.iter_mut()).flat_map(|stated| &mut stated.terms) {
            measure.call_parts(&now);
        }
        for space in &mut stated.spaces {
            names(&mut space.ignore);
        }
        for group in &mut stated.groups {
            names(&mut group.parts);
        }
        for checks in &mut stated.checks {
            checks.call_parts(&now);
        }
        for layer in &mut stated.sheet_layers {
            layer.call_parts(&now);
        }
        stated.tags = (stated.tags.into_iter())
            .map(|(name, tags)| (now(&name), tags))
            .collect();
        stated
    }

    /// Why the report no longer looks for what `there` found of a layer's sheets,
    /// though the parts told may be gone with them.
    pub(crate) fn not_laid(&self, there: &Self, told: &Issue) -> Option<Why> {
        no_longer_laid(&self.sheet_layers, &there.sheet_layers, told)
            .filter(|_| told.kind == PROGRAM_CONDITION_FAILED)
            .map(|layer| Why::NotLaid(layer.to_owned()))
    }

    fn motion(&self, there: &Self, told: &Issue, parts: &[&str], later: bool) -> Looked {
        let found = there.motions.iter().find_map(|motion| {
            let subject = |held: &&Held| Some(&held.subject) == told.subject.as_ref();
            let mut asked = motion.held.iter().chain(&motion.beyond);
            Some((motion, asked.find(subject)?))
        });
        let Some((was, asked)) = found else {
            return Looked::Yes;
        };
        // Named otherwise, it is the one that moves the part closest to it.
        let moves = |motion: &&Motion| {
            (parts.iter()).any(|&part| was.moving.contains(part) && motion.moving.contains(part))
        };
        let same = (self.motions.iter())
            .find(|motion| motion.name == was.name)
            .or_else(|| (self.motions.iter().filter(moves)).min_by_key(|m| m.moving.len()));
        // What no longer moves, or not so far, runs into nothing there.
        let Some(here) = same else {
            return Looked::Yes;
        };
        let need = if here.unit == was.unit {
            [
                asked.span[0].max(here.travel[0]),
                asked.span[1].min(here.travel[1]),
            ]
        } else {
            here.travel
        };
        let beyond = told.kind == MOTION_CONDITION_INVALID;
        if need[0] > need[1] && !beyond {
            return Looked::Yes;
        }
        if here.held.is_empty() {
            return Looked::No(Why::NoMotionCondition(here.name.clone()));
        }
        // None of what it asked for was travel of the motion.
        if need[0] > need[1] {
            return Looked::Yes;
        }
        let reach = |held: &[&Held]| covers(held.iter().map(|held| held.span), need);
        let out = |held: &Held| {
            (parts.iter())
                .find(|&&part| held.unchecked.contains(part) && !asked.unchecked.contains(part))
        };
        let looking: Vec<&Held> = (here.held.iter())
            .filter(|held| out(held).is_none())
            .collect();
        if looking.is_empty() {
            let left_out = here.held.iter().find_map(out);
            return left_out.map_or(Looked::Yes, |&part| {
                Looked::No(Why::Unchecked(part.to_owned()))
            });
        }
        // An edit that asks for more brings what then fails.
        let least = if later {
            asked.clearance_mm(parts)
        } else {
            0.0
        };
        let enough: Vec<&Held> = (looking.iter().copied())
            .filter(|held| held.clearance_mm(parts) >= least)
            .collect();
        let own: Vec<&Held> = (enough.iter().copied())
            .filter(|held| held.subject == asked.subject)
            .collect();
        if reach(&own) {
            Looked::Yes
        } else if reach(&enough) {
            Looked::Under(enough.iter().map(|held| held.subject.clone()).collect())
        } else if reach(&looking) {
            let kept = (looking.iter())
                .map(|held| held.clearance_mm(parts))
                .fold(0.0, f64::max);
            Looked::No(Why::LessClearance {
                parts: parts.join(" and "),
                asked_mm: kept,
                needed_mm: least,
            })
        } else {
            Looked::No(Why::TravelLeftOut {
                motion: here.name.clone(),
                travel: need,
                unit: here.unit,
            })
        }
    }

    /// Whether one `diaphragm()` names both sheets.
    pub(crate) fn one_diaphragm(&self, a: &str, b: &str) -> bool {
        self.bracing.one_diaphragm(a, b)
    }

    /// Whether the condition `told` names no motion names one now, perhaps under
    /// another name.
    fn names_its_motion(&self, there: &Self, told: &Issue) -> bool {
        let named = |stated: &Self| {
            (stated.motion_conditions.iter())
                .filter(|(_, named)| *named)
                .count()
        };
        let own = |stated: &Self| {
            (stated.motion_conditions.iter())
                .any(|(name, named)| *named && Some(name) == told.subject.as_ref())
        };
        (own(self) && !own(there))
            || (self.motion_conditions.len() >= there.motion_conditions.len()
                && named(self) > named(there))
    }

    /// `issues`: those of this report.
    fn expectation(&self, there: &Self, told: &Issue, issues: &[Issue], later: bool) -> Looked {
        let Some(asked) =
            (there.expectations.iter()).find(|stated| Some(&stated.name) == told.subject.as_ref())
        else {
            return Looked::Yes;
        };
        let alike: Vec<&Expectation> = (self.expectations.iter())
            .filter(|stated| stated.terms == asked.terms)
            .collect();
        // An edit that asks for more brings what then fails.
        let enough: Vec<&Expectation> = (alike.iter().copied())
            .filter(|stated| !later || stated.asks_no_less_than(asked))
            .collect();
        let unmeasurable = issues.iter().find(|issue| {
            issue.kind == EXPECTATION_UNMEASURABLE
                && (enough.iter()).any(|stated| {
                    Some(&stated.name) == issue.subject.as_ref() && stated.parts == issue.parts
                })
        });
        if let Some(issue) = unmeasurable {
            return Looked::No(Why::Unmeasurable(issue.message.clone()));
        }
        if enough.iter().any(|stated| stated.name == asked.name) {
            Looked::Yes
        } else if !enough.is_empty() {
            Looked::Under(enough.iter().map(|stated| stated.name.clone()).collect())
        } else if let Some(stated) = alike.first() {
            Looked::No(Why::AsksLess(stated.requirement()))
        } else {
            Looked::No(Why::NotStated {
                what: "the condition",
                name: asked.name.clone(),
            })
        }
    }

    /// Whether the condition `told` could not be measured is still stated of
    /// `parts`, perhaps of another face and so under another name.
    fn states_as_many(&self, there: &Self, told: &Issue, parts: &[&str]) -> bool {
        let named = |stated: &Expectation| Some(&stated.name) == told.subject.as_ref();
        let of = |stated: &Self, parts: &[&str]| {
            (stated.expectations.iter())
                .filter(|stated| {
                    stated.parts.len() == parts.len()
                        && parts
                            .iter()
                            .all(|&part| stated.parts.iter().any(|p| p == part))
                })
                .count()
        };
        let was: Vec<&str> = told.parts.iter().map(String::as_str).collect();
        self.expectations.iter().any(named) || of(self, parts) >= of(there, &was)
    }

    /// Whether the position of the motion is one `there` allows too.
    fn position(&self, there: &Self, told: &Issue) -> Looked {
        let named = |stated: &Self| {
            let mut motions = stated.motions.iter();
            motions
                .find(|motion| Some(&motion.name) == told.subject.as_ref())
                .cloned()
        };
        let Some((here, was)) = named(self).zip(named(there)) else {
            return Looked::Yes;
        };
        let ([low, high], [from, to]) = (was.travel, here.travel);
        if (low..=high).contains(&here.position) || here.unit != was.unit {
            return Looked::Yes;
        }
        Looked::Settled(Settled::Position {
            joint: here.name,
            position: here.position,
            unit: here.unit,
            range: [from, to],
        })
    }

    fn group(&self, parts: &[&str]) -> Looked {
        let holding: Vec<&Grouped> = (self.groups.iter())
            .filter(|group| parts.iter().all(|&part| group.parts.contains(part)))
            .collect();
        let assemblies: Vec<&Grouped> = (holding.iter().copied())
            .filter(|group| !group.logical)
            .collect();
        if let Some(own) = (assemblies.iter()).find(|group| group.parts.len() == parts.len()) {
            Looked::Among(vec![own.parts.clone()])
        } else if !assemblies.is_empty() {
            Looked::Among(assemblies.iter().map(|group| group.parts.clone()).collect())
        } else {
            let logical = holding.iter().min_by_key(|group| group.parts.len());
            Looked::No(Why::NoAssembly(logical.map(|group| group.name.clone())))
        }
    }

    fn space(&self, told: &Issue, parts: &[&str]) -> Looked {
        let Some(name) = &told.subject else {
            return Looked::Yes;
        };
        let Some(space) = self.spaces.iter().find(|space| space.name == *name) else {
            return Looked::No(Why::NotStated {
                what: "the free space",
                name: name.clone(),
            });
        };
        if let Some(part) = parts.iter().find(|&&part| space.ignore.contains(part)) {
            return Looked::No(Why::Ignored {
                part: (*part).to_owned(),
                space: name.clone(),
            });
        }
        let counted = space.only_tags.is_empty()
            || (parts.iter()).any(|&part| {
                (self.tags.get(part)).is_some_and(|tags| !tags.is_disjoint(&space.only_tags))
            });
        if counted {
            return Looked::Yes;
        }
        Looked::No(Why::NotCounted {
            space: name.clone(),
            tags: space.only_tags.clone(),
        })
    }
}

/// Whether the near gap of `parts` is still there, and not told in the report
/// with these `issues` only as a condition or joint settles it.
fn near_gap(here: &Stated, issues: &[Issue], parts: &[&str], pair: Option<&Relation>) -> Looked {
    let &[a, b] = parts else {
        return Looked::Yes;
    };
    let statements = here.gaps.by(a, b);
    let Some((first, gap_mm)) = statements.first().zip(pair.and_then(near_gap_mm)) else {
        return Looked::Yes;
    };
    let mut by: Vec<String> = (statements.iter())
        .filter(|statement| statement.failed(issues))
        .map(|failed| format!("{} {} and is not met", failed.what, failed.requires))
        .collect();
    if by.is_empty() {
        by = if gap_mm.is_some() {
            vec![format!("{} states the gap", first.what)]
        } else {
            (statements.iter())
                .map(|open| format!("{} {}", open.what, open.requires))
                .collect()
        };
    }
    Looked::Settled(Settled::Gap {
        parts: [a, b].map(str::to_owned),
        gap_mm,
        by,
    })
}

/// Whether the value of the parameter `here` is one its range `there` takes too.
fn param(here: &Report, there: &Report, told: &Issue) -> Looked {
    let named = |report: &'_ Report| {
        let mut params = report.params.iter();
        params
            .find(|param| Some(&param.name) == told.subject.as_ref())
            .cloned()
    };
    let Some((here, was)) = named(here).zip(named(there)) else {
        return Looked::Yes;
    };
    let inside =
        was.min.is_none_or(|min| here.value >= min) && was.max.is_none_or(|max| here.value <= max);
    if inside && is_whole_override(&was, here.value) {
        return Looked::Yes;
    }
    Looked::Settled(Settled::Param {
        value: here.measured(here.value),
        name: here.name,
        min: here.min,
        max: here.max,
    })
}

/// Whether the solids of the pair are known to be no further apart than `gap_mm`.
/// Those that meet at an edge are not joined by a face.
fn within(relation: &Relation, gap_mm: f64) -> bool {
    !unmeasured(relation)
        && match relation.kind {
            RelationKind::Contact => true,
            RelationKind::Overlap => relation.status != Some(OverlapStatus::BoxesOnly),
            RelationKind::Gap => {
                (relation.gap_mm).is_some_and(|gap| gap <= gap_mm + CONTACT_FIT_MM)
            }
            RelationKind::Touch => false,
        }
}

/// Whether `parts` are known to be in one piece, by how they sit in a report.
pub(crate) fn all_touch(parts: &[&str], relations: &[Relation]) -> bool {
    let mut sets: Vec<usize> = (0..parts.len()).collect();
    let index = |name: &String| parts.iter().position(|part| part == name);
    for relation in relations {
        let meet = relation.kind == RelationKind::Touch && !relation.approx;
        if (meet || within(relation, 0.0))
            && let [Some(a), Some(b)] = [0, 1].map(|end| index(&relation.parts[end]))
        {
            join(&mut sets, a, b);
        }
    }
    (0..sets.len()).all(|part| root(&sets, part) == root(&sets, 0))
}

/// Whether the pair, whose joint of `there` failed, is held to as small a gap `here`.
fn joint(here: Option<&Relation>, there: Option<&Relation>, told: &Issue, later: bool) -> Looked {
    let allowed_mm = |joint: &RelationJoint| joint.max_gap_mm.unwrap_or(0.0);
    let narrower = |a: &&RelationJoint, b: &&RelationJoint| allowed_mm(a).total_cmp(&allowed_mm(b));
    // Of joints called alike, the narrowest is the first to fail.
    let asked = (there.iter())
        .flat_map(|relation| &relation.joints)
        .filter(|joint| Some(&joint.name) == told.subject.as_ref())
        .min_by(narrower);
    let Some(asked) = asked else {
        return Looked::Yes;
    };
    let stated = here.map_or(&[][..], |relation| &relation.joints);
    // An edit that asks for more brings what then fails.
    let enough: Vec<&RelationJoint> = (stated.iter())
        .filter(|joint| !later || allowed_mm(joint) <= allowed_mm(asked))
        .collect();
    if enough.iter().any(|joint| joint.name == asked.name) {
        Looked::Yes
    } else if !enough.is_empty() {
        Looked::Under(enough.iter().map(|joint| joint.name.clone()).collect())
    } else if let Some(joint) = stated.iter().min_by(narrower) {
        if here.is_some_and(|relation| within(relation, allowed_mm(asked))) {
            Looked::Yes
        } else {
            Looked::No(Why::WiderGap {
                joint: joint.name.clone(),
                allowed_mm: allowed_mm(joint),
                asked_mm: allowed_mm(asked),
            })
        }
    } else {
        Looked::No(Why::NotStated {
            what: "the joint",
            name: asked.name.clone(),
        })
    }
}

/// Whether the report `side` (0 before, 1 after), which has no issue like `told`
/// of the other one, looked for it between `parts`, by the names they have now
/// as those in `stated` and `relations`, how the parts sit in each report.
/// `pair`: how `parts` do, if they are two.
pub(crate) fn looked(
    side: usize,
    told: &Issue,
    parts: &[&str],
    reports: [&Report; 2],
    stated: &[Stated; 2],
    relations: &[BTreeMap<[String; 2], Relation>; 2],
    pair: [Option<&Relation>; 2],
) -> Looked {
    let (here, there, later) = (&stated[side], &stated[1 - side], side == 1);
    let not_stated = |what: &'static str| {
        (told.subject.as_ref()).map_or(Looked::Yes, |name| {
            Looked::No(Why::NotStated {
                what,
                name: name.clone(),
            })
        })
    };
    let loads = || {
        here.loads.looked(
            &there.loads,
            told,
            parts,
            [reports[side], reports[1 - side]],
            [&here.members, &there.members],
            later,
        )
    };
    match told.kind {
        MOTION_BLOCKED => here.motion(there, told, parts, later),
        // One the edit states came with it. One that names no motion is of no part.
        MOTION_CONDITION_INVALID if later && !told.parts.is_empty() => {
            here.motion(there, told, parts, later)
        }
        MOTION_CONDITION_INVALID if later && !here.names_its_motion(there, told) => {
            not_stated("the motion condition")
        }
        "expectation_failed" => here.expectation(there, told, &reports[side].issues, later),
        // One the edit states came with it.
        EXPECTATION_UNMEASURABLE if later && !here.states_as_many(there, told, parts) => {
            not_stated("the condition")
        }
        FREE_SPACE_OCCUPIED => here.space(told, parts),
        DISCONNECTED_GROUP => here.group(parts),
        MEMBER_NOT_CARRIED => (parts.iter())
            .find(|&&part| !here.members.contains(part))
            .map_or(Looked::Yes, |&part| {
                Looked::No(Why::NoMember(part.to_owned()))
            }),
        FLOATING_PART => (parts.first()).map_or(Looked::Yes, |part| {
            (here.holds).looked(&there.holds, part, &relations[side])
        }),
        COLLISION | PURCHASED_ASSEMBLY_CONTACT => here.overlaps.looked(&there.overlaps, pair[side]),
        LOAD_UNASSIGNED | OWN_WEIGHT_UNCOUNTED | AREA_LOAD_EDGE_ON | ANCHORAGE_SMALL
        | JOINT_KIND_DOUBTFUL | JOINT_KIND_UNKNOWN => loads(),
        // One the edit declares came with it.
        DECLARED_BRACING_IGNORED | FASTENER_OFF_CONTACT => match loads() {
            Looked::Yes if later => here.bracing.looked(
                &there.bracing,
                told,
                parts,
                [reports[side], reports[1 - side]],
                [&here.members, &there.members],
            ),
            looked => looked,
        },
        // One the edit declares came with it.
        LOADS_UNVERIFIED | LOAD_TAG_UNUSED if later => {
            (here.loads).declares(&there.loads, told, [reports[side], reports[1 - side]])
        }
        ALTERNATIVES_COUNTED => here.alternatives.looked(&there.alternatives, parts),
        CUTTING_UNPLACED => (parts.first()).map_or(Looked::Yes, |part| {
            here.cuts.looked(&there.cuts, part, later)
        }),
        PARAM_OUT_OF_RANGE => param(reports[side], reports[1 - side], told),
        JOINT_OUT_OF_RANGE => here.position(there, told),
        NEAR_GAP => near_gap(here, &reports[side].issues, parts, pair[side]),
        JOINT_WITHOUT_CONTACT => joint(pair[side], pair[1 - side], told, later),
        SNAP_FIT_FAILED => {
            let repeated = |side: usize| {
                let mut tongues = reports[side].snap_fit.tongues.iter();
                let tongue = tongues.find(|check| Some(&check.name) == told.subject.as_ref());
                tongue.map(|check| check.repeated)
            };
            match (repeated(side), repeated(1 - side)) {
                (None, _) => not_stated("the check snap_fit()"),
                (Some(false), Some(true)) if later => Looked::No(Why::OneUse),
                _ => Looked::Yes,
            }
        }
        // One a new call brings came with the edit.
        PROGRAM_CONDITION_FAILED if later => not_made(&here.checks, &there.checks, told, parts)
            .map_or(Looked::Yes, |check| Looked::No(Why::NotMade(check))),
        // A build-up names no part, so one that is new came with the edit.
        THERMAL_FAILED | THERMAL_NOT_VERIFIED if later => {
            let mut buildups = reports[side].thermal.buildups.iter();
            if buildups.any(|check| Some(&check.name) == told.subject.as_ref()) {
                Looked::Yes
            } else {
                not_stated("the check thermal_check()")
            }
        }
        _ => Looked::Yes,
    }
}

impl Measure {
    fn call_parts(&mut self, now: impl Fn(&str) -> String) {
        use crate::expect::Direction;
        let names = match self {
            Self::Reach { part, direction } => match direction {
                Direction::Face { part: of, .. } => [Some(part), Some(of)],
                Direction::World(_) => [Some(part), None],
            },
            Self::Distance { a, b } | Self::ContactArea { a, b, .. } => [Some(a), Some(b)],
        };
        for name in names.into_iter().flatten() {
            *name = now(name);
        }
    }
}
