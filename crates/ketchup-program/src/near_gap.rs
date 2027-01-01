//! Parts that almost touch: a gap wider than the contact fit but under
//! [`NEAR_GAP_MM`] is usually a slip of a sum, and neither a collision nor a
//! missing contact names it. A gap the program states is meant: `expect_gap()`
//! or another condition that [`states_gap`] checks it, and a joint of the pair
//! whose `max_gap` is itself no wider than [`NEAR_GAP_MM`] checks it against that.
//! A wider limit (a door across its reveal) or two gaps only compared with each
//! other say nothing of a hair of one (capability reviews 1777 and 1779). What is
//! stated of two members of a component holds in every instance of it, the same
//! rigid geometry (capability review 1810). A part
//! standing snugly between two opposite walls of the other (a pin in its bore, a
//! tongue in its groove) is a fit, not a gap, and is left alone, whichever
//! operation made the walls. Other parts whose
//! boxes overlap while a solid is smaller than its box (one in the corner of an
//! angle or of a large cut-out) are asked like any others, on the exact solids.

use crate::changes::unmeasured;
use crate::exact::{ExactShapes, box_is_solid};
use crate::expect::{Comparison, Expectation, Measure};
use crate::frame::{self, Obb};
use crate::imported::same_assembly_placement;
use crate::measured::Measured;
use crate::model::{Part, ProgramModel};
use crate::near_pairs::near_pairs;
use crate::relations::{Relation, RelationKind};
use crate::validate::{Issue, JOINT_WITHOUT_CONTACT, Severity};
use ketchup_geometry::linalg::dot;
use ketchup_model::tolerance::{CONTACT_FIT_MM, NEAR_GAP_MM};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::ControlFlow;

/// Issue kind of two parts that almost touch.
pub const NEAR_GAP: &str = "near_gap";
/// Issue kind of two parts that may almost touch while only the exact solids
/// can say how far apart they are.
pub const NEAR_GAP_UNVERIFIED: &str = "near_gap_unverified";

/// Most pairs one report lists: parts a loop sets 0.5 mm apart are one slip.
const MAX_NEAR_GAPS: usize = 100;

/// Two parts that may almost touch, and how far apart their boxes are
/// (negative: they overlap).
struct Near<'a> {
    a: &'a Part,
    b: &'a Part,
    boxes_mm: f64,
}

impl Near<'_> {
    /// Whether the boxes leave no gap, so only the exact solids can have one.
    fn boxes_meet(&self) -> bool {
        self.boxes_mm <= CONTACT_FIT_MM
    }

    fn boxes_are_solids(&self) -> bool {
        box_is_solid(self.a) && box_is_solid(self.b)
    }
}

/// The pair whose near gap `expectation` settles: it pins the gap, or no near
/// gap meets it, so one is an error of its own. A condition that a hair of a gap
/// merely happens to meet settles nothing. With what it requires of the gap.
fn states_gap(expectation: &Expectation) -> Option<([&str; 2], String)> {
    let [(coefficient, Measure::Distance { a, b })] = expectation.terms.as_slice() else {
        return None;
    };
    if *coefficient <= 0.0 {
        return None;
    }
    let value = expectation.value / coefficient;
    let tolerance = expectation.tolerance / coefficient;
    let pins = tolerance <= NEAR_GAP_MM / 2.0;
    let settled = match expectation.comparison {
        Comparison::Equal => pins || value - tolerance >= NEAR_GAP_MM,
        Comparison::AtMost => pins && value <= NEAR_GAP_MM,
        Comparison::AtLeast => value - tolerance >= NEAR_GAP_MM,
        Comparison::Above => value + tolerance >= NEAR_GAP_MM,
    };
    settled.then(|| {
        let of_the_gap = Expectation {
            value,
            tolerance,
            ..expectation.clone()
        };
        let requires = format!("requires {}", of_the_gap.requirement());
        ([a.as_str(), b.as_str()], requires)
    })
}

/// A condition or joint that settles the near gap of its pair: the gap is meant
/// where it is met, and an error of its own where it is not.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct GapStatement {
    /// Such as `the condition "play"`.
    pub(crate) what: String,
    /// What it asks of the gap, after `what`.
    pub(crate) requires: String,
    /// The issue it has in its report when it is not met.
    failure: &'static str,
    subject: String,
    parts: Vec<String>,
}

impl GapStatement {
    /// Whether the report with these `issues`, the one it is stated in, found it
    /// not met. The gap of a relation is rounded, so it is not judged again here.
    pub(crate) fn failed(&self, issues: &[Issue]) -> bool {
        issues.iter().any(|issue| {
            issue.kind == self.failure
                && issue.subject.as_ref() == Some(&self.subject)
                && issue.parts == self.parts
        })
    }
}

/// The parts instances added, by name: the index of the instance and the name of
/// the component's member each is a copy of.
fn instance_members(model: &ProgramModel) -> BTreeMap<String, (usize, String)> {
    let mut members = BTreeMap::new();
    for (index, instance) in model.instances.iter().enumerate() {
        let component = (model.components.iter()).find(|item| item.name == instance.component);
        for part in component.into_iter().flat_map(|item| &item.parts) {
            let name = format!("{}/{}", instance.name, part.name);
            members.insert(name, (index, part.name.clone()));
        }
    }
    members
}

/// The pairs whose near gap a condition or joint of the program settles.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct StatedGaps {
    /// What settles it, by the two parts in name order.
    by: BTreeMap<[String; 2], Vec<GapStatement>>,
    members: BTreeMap<String, (usize, String)>,
}

impl StatedGaps {
    pub(crate) fn of(model: &ProgramModel) -> Self {
        let conditions = (model.expectations.iter()).filter_map(|stated| {
            let (pair, requires) = states_gap(stated)?;
            let statement = GapStatement {
                what: format!("the condition {:?}", stated.name),
                requires,
                failure: "expectation_failed",
                subject: stated.name.clone(),
                parts: stated.parts.clone(),
            };
            Some((pair, statement))
        });
        let joints = (model.joints.iter())
            .filter(|joint| joint.max_gap_mm <= NEAR_GAP_MM)
            .map(|joint| {
                let pair = [joint.parts[0].as_str(), joint.parts[1].as_str()];
                let allowed = crate::eval::number_text(joint.max_gap_mm);
                let statement = GapStatement {
                    what: format!("the joint {:?}", joint.name),
                    requires: format!("allows a gap of {allowed} mm"),
                    failure: JOINT_WITHOUT_CONTACT,
                    subject: joint.name.clone(),
                    parts: joint.parts.to_vec(),
                };
                (pair, statement)
            });
        let mut by: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for (mut pair, statement) in conditions.chain(joints) {
            pair.sort_unstable();
            by.entry(pair.map(ToOwned::to_owned))
                .or_default()
                .push(statement);
        }
        let members = if by.is_empty() {
            BTreeMap::new()
        } else {
            instance_members(model)
        };
        Self { by, members }
    }

    /// The same with the parts called as `now` calls them.
    pub(crate) fn called(&self, now: impl Fn(&str) -> String) -> Self {
        let pair = |[a, b]: &[String; 2]| {
            let mut pair = [now(a), now(b)];
            pair.sort_unstable();
            pair
        };
        Self {
            by: (self.by.iter())
                .map(|(parts, statements)| (pair(parts), statements.clone()))
                .collect(),
            members: (self.members.iter())
                .map(|(name, (index, member))| (now(name), (*index, now(member))))
                .collect(),
        }
    }

    /// What settles the gap of the two parts, stated of them or of the members of
    /// a component they are copies of.
    pub(crate) fn by(&self, a: &str, b: &str) -> Vec<&GapStatement> {
        let mut found = Vec::new();
        let mut pair = Some([a, b]);
        // An instance may be of a component that itself holds instances.
        while let Some([a, b]) = pair {
            let mut parts = [a, b].map(ToOwned::to_owned);
            parts.sort_unstable();
            found.extend(self.by.get(&parts).into_iter().flatten());
            pair = (self.members.get(a).zip(self.members.get(b)))
                .filter(|((in_a, _), (in_b, _))| in_a == in_b)
                .map(|((_, a), (_, b))| [a.as_str(), b.as_str()]);
        }
        found
    }

    /// The pairs of `parts`, by index, whose gap is stated and not found unmet in
    /// the report with these `issues`; as [`Self::by`] finds them, without asking
    /// every pair.
    pub(crate) fn met_among(&self, parts: &[&str], issues: &[Issue]) -> Vec<(usize, usize)> {
        if self.by.is_empty() {
            return Vec::new();
        }
        // Each part under its own name and those of the members it is a copy of,
        // with the instances passed on the way.
        let mut called: BTreeMap<&str, BTreeMap<Vec<usize>, usize>> = BTreeMap::new();
        for (index, part) in parts.iter().enumerate() {
            let (mut name, mut path) = (*part, Vec::new());
            loop {
                let copies = called.entry(name).or_default();
                copies.insert(path.clone(), index);
                let Some((instance, member)) = self.members.get(name) else {
                    break;
                };
                path.push(*instance);
                name = member;
            }
        }
        let mut pairs = Vec::new();
        for ([a, b], statements) in &self.by {
            if statements.iter().all(|statement| statement.failed(issues)) {
                continue;
            }
            let Some((of_a, of_b)) = called.get(a.as_str()).zip(called.get(b.as_str())) else {
                continue;
            };
            pairs.extend(
                of_a.iter()
                    .filter_map(|(path, &a)| Some((a, *of_b.get(path)?))),
            );
        }
        pairs
    }
}

/// How far apart the two parts of `relation` are while that is, or may be, a
/// near gap: the inner `None` where the solids were not measured.
pub(crate) fn near_gap_mm(relation: &Relation) -> Option<Option<f64>> {
    match (relation.kind, relation.gap_mm) {
        // The gap of boxes is the least one of the solids.
        (RelationKind::Gap, Some(gap)) if gap >= NEAR_GAP_MM - CONTACT_FIT_MM => None,
        _ if unmeasured(relation) => Some(None),
        (RelationKind::Gap, Some(gap)) => (gap > CONTACT_FIT_MM).then_some(Some(gap)),
        _ => None,
    }
}

/// The pairs that may almost touch without the program saying so, in model
/// order; those whose boxes meet, short of a whole contact fit apart, only when
/// `meeting`.
fn unstated(model: &ProgramModel, meeting: bool) -> Vec<Near<'_>> {
    let parts = &model.parts;
    let bounds: Vec<_> = parts.iter().map(Part::world_bounds).collect();
    // Once per part, not per pair: parts on one spot are millions of pairs.
    let boxes: Vec<_> = parts.iter().map(Part::obb).collect();
    let boxed: Vec<bool> = parts.iter().map(box_is_solid).collect();
    let solids = (0..parts.len())
        .filter(|index| parts[*index].is_solid() && parts[*index].unread_import().is_none())
        .collect();
    let mut found = Vec::new();
    near_pairs(&bounds, solids, NEAR_GAP_MM, |left, right| {
        let (a, b) = (left.min(right), left.max(right));
        let (box_a, box_b) = (&boxes[a], &boxes[b]);
        if boxed[a] && boxed[b] && box_a.contains(box_b.centre, 0.0) {
            // They overlap, and no gap is inside whole boxes.
            return ControlFlow::Continue(());
        }
        let boxes_mm = box_a.separation(box_b);
        let near = if boxes_mm <= CONTACT_FIT_MM {
            // The collision check may find boxes a whole contact fit apart not
            // to meet, and then gives no distance: they are asked for here.
            (meeting || boxes_mm > CONTACT_FIT_MM / 2.0) && !(boxed[a] && boxed[b])
        } else {
            boxes_mm < NEAR_GAP_MM && box_a.distance(box_b) < NEAR_GAP_MM
        };
        if near {
            found.push((a, b, boxes_mm));
        }
        ControlFlow::Continue(())
    });
    if found.is_empty() {
        return Vec::new();
    }
    found.sort_unstable_by_key(|(a, b, _)| (*a, *b));
    let stated = StatedGaps::of(model);
    found
        .into_iter()
        .map(|(a, b, boxes_mm)| Near {
            a: &parts[a],
            b: &parts[b],
            boxes_mm,
        })
        .filter(|Near { a, b, .. }| {
            stated.by(&a.name, &b.name).is_empty()
                && !model.are_alternatives(a, b)
                && !same_assembly_placement(a, b)
        })
        .collect()
}

/// The pairs whose boxes almost touch but misstate their solids, by name: the
/// exact check measures how far apart they are. It measures those whose boxes
/// meet anyway, for the collisions.
#[must_use]
pub fn pairs_to_measure(model: &ProgramModel) -> BTreeSet<(String, String)> {
    unstated(model, false)
        .into_iter()
        .filter(|near| !near.boxes_are_solids())
        .take(MAX_NEAR_GAPS + 1)
        .map(|Near { a, b, .. }| {
            let (first, second) = (a.name.clone(), b.name.clone());
            if first <= second {
                (first, second)
            } else {
                (second, first)
            }
        })
        .collect()
}

/// Whether one of `a` and `b` lies in the other as in its place: each of its
/// pieces (a bolt's shank and its head) that reaches into the other's box is
/// [`snug`] there. The clearance around it is its fit; a piece almost touching
/// the other from outside, as a head over its seat, is not.
fn fitted(a: &Part, b: &Part) -> bool {
    [(a, b), (b, a)].into_iter().any(|(host, guest)| {
        let host_box = host.obb();
        let (host_solid, guest_solid) = (host.solid_test(), guest.solid_test());
        let in_host = |at: [f64; 3]| host_solid(host.to_local(at));
        let in_guest = |at: [f64; 3]| guest_solid(guest.to_local(at));
        let mut placed = false;
        for (min, max) in guest.piece_bounds() {
            let piece = Obb::new(guest.at_mm, &guest.rotation, min, max);
            let apart = piece.separation(&host_box);
            if apart > CONTACT_FIT_MM && apart < NEAR_GAP_MM {
                return false;
            }
            if apart >= -CONTACT_FIT_MM {
                continue;
            }
            if !snug(&in_host, &host_box, &in_guest, &piece) {
                return false;
            }
            placed = true;
        }
        placed
    })
}

/// Whether `piece`, the box of a piece of the solid `guest`, stands between two
/// opposite walls of the solid `host` in `host_box`, with less play between
/// them than a near gap on either side. It asks the solids, not the operation
/// that made the void: a groove is the same milled, subtracted or drawn in the
/// profile, and a corner has one wall only. The walls are looked for from the
/// middle of the piece and near the ends of what it shares with the box, where
/// a tube has them. Where a solid is not followed (`None`), it is no wall: a
/// hollow one may be anywhere around the piece (capability review 1820). Only
/// where a hole or cut-out in it ends has it a wall, and as a guest it reaches
/// the sides of its own box, except where the host is: the two are apart, so a
/// bar right through a hollow guest is no wall to it (capability review 1822).
fn snug(
    host: &impl Fn([f64; 3]) -> Option<bool>,
    host_box: &Obb,
    guest: &impl Fn([f64; 3]) -> Option<bool>,
    piece: &Obb,
) -> bool {
    // not a tolerance: how finely the play is walked.
    const STEP_MM: f64 = 0.05;
    // A tube has its wall at the end of the shared region.
    // not a tolerance: how far in from that end it is looked for.
    const END_MM: f64 = 0.5;
    let shared = frame::intersection_vertices(&[*host_box, *piece], CONTACT_FIT_MM);
    let spans: [[f64; 2]; 3] = std::array::from_fn(|i| {
        let along = shared.iter().map(|at| dot(*at, piece.axes[i]));
        along.fold([f64::INFINITY, f64::NEG_INFINITY], |[low, high], at| {
            [low.min(at), high.max(at)]
        })
    });
    let stations = spans.map(|[low, high]| {
        let (size, end) = (high - low, END_MM.min((high - low) / 4.0));
        [
            low + size / 2.0,
            low + end,
            high - end,
            low + size / 4.0,
            high - size / 4.0,
        ]
    });
    // A step more on either side: the walk stops up to one past each wall.
    let most = 2.0 * (NEAR_GAP_MM + STEP_MM);
    let walk = || {
        (0..)
            .map(|n| f64::from(n) * STEP_MM)
            .take_while(move |mm| *mm <= most)
    };
    (0..3).any(|across| {
        let (j, k) = ((across + 1) % 3, (across + 2) % 3);
        let [low, high] = spans[across];
        stations[j].iter().any(|&v| {
            stations[k].iter().any(|&w| {
                let at = |u: f64| {
                    std::array::from_fn(|i| {
                        u * piece.axes[across][i] + v * piece.axes[j][i] + w * piece.axes[k][i]
                    })
                };
                // From the guest's own surface, which a round one has at its
                // box only in the middle, out to the wall.
                let play = |side: f64, out: f64| {
                    let end = dot(piece.centre, piece.axes[across]) + out * piece.half[across];
                    let own_side = (side - end).abs() <= CONTACT_FIT_MM;
                    let surface = walk().map(|depth| side - out * depth).find(|u| {
                        guest(at(*u)).unwrap_or_else(|| own_side && host(at(*u)) != Some(true))
                    })?;
                    let (play, wall) = walk()
                        .map(|play| (play, host(at(surface + out * play))))
                        .find(|(_, wall)| *wall != Some(false))?;
                    (wall == Some(true) || play > 0.0).then_some(play)
                };
                play(low, -1.0)
                    .zip(play(high, 1.0))
                    .is_some_and(|(below, above)| below + above <= most)
            })
        })
    })
}

pub(crate) fn issues(model: &ProgramModel, exact: &ExactShapes, issues: &mut Vec<Issue>) {
    // Pairs whose boxes meet are asked once the exact check answered them:
    // until then its own state and `collision_unverified` say it is open.
    let mut listed = 0;
    for near in unstated(model, *exact != ExactShapes::default()) {
        let measured = exact.between(near.a, near.b);
        if near.boxes_meet() && measured.is_none() {
            continue;
        }
        let gap = if near.boxes_are_solids() {
            Some(near.a.obb().distance(&near.b.obb()))
        } else {
            measured.and_then(|pair| pair.gap_mm())
        };
        // The exact distance of a 1 mm gap may come a hair short of it.
        if gap.is_some_and(|gap| gap <= CONTACT_FIT_MM || gap >= NEAR_GAP_MM - CONTACT_FIT_MM)
            || near.boxes_meet() && fitted(near.a, near.b)
        {
            continue;
        }
        if listed == MAX_NEAR_GAPS {
            issues.push(Issue {
                measured: None,
                source_lines: Vec::new(),
                subject: None,
                severity: Severity::Warning,
                kind: NEAR_GAP,
                parts: Vec::new(),
                message: format!(
                    "more than {MAX_NEAR_GAPS} pairs of parts almost touch; the first {MAX_NEAR_GAPS} are listed"
                ),
                where_mm: None,
                hint: "Correct the spacing the parts share, or state it with expect_gap() in their loop."
                    .to_owned(),
            });
            break;
        }
        listed += 1;
        issues.push(issue(&near, gap));
    }
}

/// `gap`: the distance of the solids, `None` when only the exact ones know it.
fn issue(near: &Near, gap: Option<f64>) -> Issue {
    let (a, b) = (near.a, near.b);
    let text = |value: f64| crate::eval::number_text((value * 1000.0).round() / 1000.0 + 0.0);
    let (low, high) = (a.world_bounds(), b.world_bounds());
    let sides: [[f64; 2]; 3] = std::array::from_fn(|axis| {
        let from = low.0[axis].max(high.0[axis]);
        let to = low.1[axis].min(high.1[axis]);
        [from.min(to), from.max(to)]
    });
    let (kind, message) = match gap {
        Some(gap) => (
            NEAR_GAP,
            format!(
                "{} and {} almost touch: {} mm apart, under {} mm",
                a.name,
                b.name,
                text(gap),
                text(NEAR_GAP_MM)
            ),
        ),
        None => (
            NEAR_GAP_UNVERIFIED,
            format!(
                "the boxes of {} and {} {}; how far apart the solids are was not measured",
                a.name,
                b.name,
                if near.boxes_meet() {
                    "meet".to_owned()
                } else {
                    format!("are {} mm apart", text(near.boxes_mm))
                }
            ),
        ),
    };
    let meant = |gap: f64| {
        format!(
            "if it is meant, state it with expect_gap({:?}, {:?}, {}), which then checks it.",
            a.name,
            b.name,
            text(gap)
        )
    };
    let hint = match gap {
        // The boxes' own axis would mislead: the gap is inside them.
        Some(gap) if near.boxes_meet() => format!(
            "If they should touch, move or resize one of them by the gap; {}",
            meant(gap)
        ),
        None if near.boxes_meet() => {
            "Validate again: the exact solids measure the gap; or state it with expect_gap()."
                .to_owned()
        }
        _ => {
            let [x, y, z] = a.obb().separating_axis(&b.obb()).0.map(text);
            format!(
                "If they should touch, close the gap along ({x}, {y}, {z}) from {} to {}; {}",
                a.name,
                b.name,
                meant(gap.unwrap_or(near.boxes_mm))
            )
        }
    };
    Issue {
        measured: gap.map(|gap| Measured::of(gap, "mm").required(Comparison::AtLeast, NEAR_GAP_MM)),
        source_lines: Vec::new(),
        subject: None,
        severity: Severity::Warning,
        kind,
        parts: vec![a.name.clone(), b.name.clone()],
        message,
        where_mm: Some((sides.map(|side| side[0]), sides.map(|side| side[1]))),
        hint,
    }
}
