//! Writes the mirror of parts and whole groups into the program that makes
//! them: a `mirrored()` line for every part, a `group()` line for every group,
//! inner groups first, and an `add_to_group()` line where the original lies in
//! a group, so that the copy lies in it too (R1223og-MV-16).
use crate::copies::{CopyRoots, CopySource};
use crate::program_part_change::{RewrittenProgram, appended, changed_parts, near};
use crate::program_part_edit::refused;
use crate::program_part_lines::{UsersLines, on_users_lines};
use crate::rule_program::evaluate;
use ketchup_geometry::linalg::dot;
use ketchup_model::document::{GroupId, RuleProgramSource, Snapshot};
use ketchup_program::model::{Part, ProgramGroup};
use ketchup_program::source_edit::{point_literal, quote, written_point};
use ketchup_program::{Evaluated, ProgramModel};
use ketchup_rejection::Rejection;
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

/// The world plane through `point` with direction `normal`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MirrorPlane {
    pub point: [f64; 3],
    pub normal: [f64; 3],
}

/// A program with the mirrored copies written into it.
pub struct MirroredProgram {
    pub program: RewrittenProgram,
    /// The copies of parts hidden in the document. A program does not say what
    /// is hidden, so the caller hides them.
    pub hidden: BTreeSet<String>,
}

/// `source` with a mirrored copy of `roots`, which lie in `snapshot`. `current`
/// is the evaluation of `source` when the caller holds it. `None` when some
/// part or group in `roots` is not the program's own, such as a part drawn in
/// one of its groups or a copy of a component: a program is never written with
/// half of a copy, so the caller plans the copy as an edit of the document.
///
/// # Errors
/// `roots` that cannot be copied, a plane without a direction, or a program
/// that does not make the copies once they are written.
pub fn mirror_in_program(
    source: &RuleProgramSource,
    current: Option<&Evaluated>,
    snapshot: &Snapshot,
    roots: CopyRoots,
    plane: MirrorPlane,
) -> Result<Option<MirroredProgram>, Rejection> {
    let copied = CopySource::new(snapshot, roots)?;
    let evaluated = match current {
        Some(current) => Cow::Borrowed(current),
        None => Cow::Owned(evaluate(source).map_err(|error| error.rejection())?),
    };
    let model = &evaluated.model;
    let Some(owned) = ProgramRoots::of(model, &copied) else {
        return Ok(None);
    };
    let Some(plane) = plane.unit() else {
        return Err(refused(
            "program_part_mirror",
            "a mirrored copy needs a plane with a direction",
        )
        .rejection());
    };
    let copy = ProgramCopy::of(model, snapshot, &owned);
    let rewritten = appended(source, &copy.lines(plane));
    let after = evaluate(&rewritten).map_err(|error| {
        let lines = UsersLines::of_edit(&source.source, &rewritten.source);
        on_users_lines(error, &rewritten, source, &lines).rejection()
    })?;
    if let Some(difference) = copy.difference(model, &after.model, plane) {
        return Err(refused(
            "program_part_change_mismatch",
            format!(
                "the program did not make the mirrored copy as asked: {difference}; write the copy in the program"
            ),
        )
        .rejection());
    }
    let hidden = (copied.members())
        .filter_map(|id| snapshot.occurrence(id))
        .filter(|part| !part.visible())
        .filter_map(|part| copy.names.get(part.name()).cloned())
        .collect();
    Ok(Some(MirroredProgram {
        program: RewrittenProgram {
            source: rewritten,
            evaluated: after,
        },
        hidden,
    }))
}

impl MirrorPlane {
    /// With a direction one long and both as a program writes them; `None`
    /// without a direction.
    fn unit(self) -> Option<Self> {
        let length = dot(self.normal, self.normal).sqrt();
        (length > 0.0 && length.is_finite()).then(|| Self {
            point: written_point(self.point),
            normal: self
                .normal
                .map(|value| (value / length * 1.0e9).round() / 1.0e9),
        })
    }

    /// The world bounds of the mirror image of `part`.
    fn bounds_across(self, part: &Part) -> ([f64; 3], [f64; 3]) {
        let (low, high) = part.local_bounds();
        let mut bounds = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for corner in 0..8 {
            let world = part.to_world(std::array::from_fn(|i| {
                if corner >> i & 1 == 0 {
                    low[i]
                } else {
                    high[i]
                }
            }));
            let across = dot(
                std::array::from_fn(|i| world[i] - self.point[i]),
                self.normal,
            );
            let image: [f64; 3] = std::array::from_fn(|i| world[i] - 2.0 * across * self.normal[i]);
            bounds.0 = std::array::from_fn(|i| bounds.0[i].min(image[i]));
            bounds.1 = std::array::from_fn(|i| bounds.1[i].max(image[i]));
        }
        bounds
    }
}

/// What is copied, by its names in the program.
pub(crate) struct ProgramRoots {
    /// Single parts and whole groups, each with the group it lies in.
    roots: Vec<(String, Option<String>)>,
    /// The parts and groups copied, those inside the groups too.
    pub(crate) members: BTreeSet<String>,
}

impl ProgramRoots {
    /// `None` when the document has a part or group in `copied` that the
    /// program does not make, or not in that group.
    pub(crate) fn of(model: &ProgramModel, copied: &CopySource) -> Option<Self> {
        let snapshot = copied.snapshot();
        let mut parents = BTreeMap::new();
        for group in &model.groups {
            for member in &group.members {
                parents.insert(member.as_str(), group.name.as_str());
            }
        }
        let group_name = |id: Option<GroupId>| {
            id.and_then(|id| snapshot.group(id))
                .map(|group| group.name())
        };
        let made = |name: &str, parent: Option<GroupId>, is_group: bool| {
            let found = if is_group {
                model.groups.iter().any(|group| group.name == name)
            } else {
                model.part(name).is_some()
            };
            found && parents.get(name).copied() == group_name(parent)
        };
        let mut in_document = BTreeSet::new();
        for id in copied.members() {
            let part = snapshot.occurrence(id)?;
            if !made(part.name(), part.parent(), false) {
                return None;
            }
            in_document.insert(part.name());
        }
        for id in copied.groups() {
            let group = snapshot.group(id)?;
            if !made(group.name(), group.parent(), true) {
                return None;
            }
            in_document.insert(group.name());
        }
        let roots = copied.roots();
        let parts = (roots.parts.iter()).filter_map(|id| Some(snapshot.occurrence(*id)?.name()));
        let groups = (roots.groups.iter()).filter_map(|id| Some(snapshot.group(*id)?.name()));
        let roots = parts
            .chain(groups)
            .map(|name| {
                let parent = parents.get(name).map(|parent| (*parent).to_owned());
                (name.to_owned(), parent)
            })
            .collect::<Vec<_>>();
        // An earlier edit of the same step may have added a member the document
        // does not have yet. One the document has elsewhere was moved by hand.
        let members = (roots.iter())
            .flat_map(|(name, _)| model.member_names(name))
            .collect::<BTreeSet<_>>();
        let elsewhere = |name: &str| {
            !in_document.contains(name)
                && (snapshot.occurrences().any(|part| part.name() == name)
                    || snapshot.groups().any(|group| group.name() == name))
        };
        (!members.iter().any(|name| elsewhere(name))).then_some(Self { roots, members })
    }
}

/// The copies to write, in the order of the program.
struct ProgramCopy {
    /// The name of the copy of each part and group.
    names: BTreeMap<String, String>,
    parts: Vec<String>,
    /// The new groups, each after the groups in it.
    groups: Vec<ProgramGroup>,
    /// The groups of the program that take a copy, with the copy.
    joined: Vec<(String, String)>,
}

impl ProgramCopy {
    fn of(model: &ProgramModel, snapshot: &Snapshot, owned: &ProgramRoots) -> Self {
        let mut taken = (model.parts.iter().chain(&model.tools))
            .map(|part| part.name.clone())
            .chain(model.groups.iter().map(|group| group.name.clone()))
            .chain((snapshot.occurrences()).map(|part| part.name().to_owned()))
            .chain((snapshot.groups()).map(|group| group.name().to_owned()))
            .collect::<BTreeSet<_>>();
        let mut names = BTreeMap::new();
        let mut name_copy = |name: &str| {
            let mut copy = format!("{name} mirrored");
            let mut number = 2_usize;
            while !taken.insert(copy.clone()) {
                copy = format!("{name} mirrored {number}");
                number += 1;
            }
            names.insert(name.to_owned(), copy);
        };
        let parts = (model.parts.iter())
            .map(|part| part.name.clone())
            .filter(|name| owned.members.contains(name))
            .collect::<Vec<_>>();
        parts.iter().for_each(|name| name_copy(name));
        // A program declares a group after its members, while add_to_group() puts one into
        // a group declared before: a group with fewer members comes first.
        let mut groups = (model.groups.iter())
            .filter(|group| owned.members.contains(&group.name))
            .collect::<Vec<_>>();
        groups.sort_by_key(|group| model.member_names(&group.name).len());
        groups.iter().for_each(|group| name_copy(&group.name));
        let groups = groups
            .into_iter()
            .map(|group| ProgramGroup {
                name: names[&group.name].clone(),
                members: (group.members.iter())
                    .map(|member| names[member].clone())
                    .collect(),
                ..group.clone()
            })
            .collect();
        let joined = (owned.roots.iter())
            .filter_map(|(name, parent)| Some((parent.clone()?, names[name].clone())))
            .collect();
        Self {
            names,
            parts,
            groups,
            joined,
        }
    }

    fn lines(&self, plane: MirrorPlane) -> String {
        let mut lines = String::new();
        for part in &self.parts {
            lines.push_str(&format!(
                "mirrored({}, {}, point={}, normal={})\n",
                quote(part),
                quote(&self.names[part]),
                point_literal(plane.point),
                point_literal(plane.normal)
            ));
        }
        for group in &self.groups {
            let members = (group.members.iter())
                .map(|member| quote(member))
                .collect::<Vec<_>>()
                .join(", ");
            let grounded = if group.grounded {
                ", grounded=True"
            } else {
                ""
            };
            let kind = if group.logical {
                ", kind=\"logical\""
            } else {
                ""
            };
            lines.push_str(&format!(
                "group({}, [{members}]{grounded}{kind})\n",
                quote(&group.name)
            ));
        }
        // A line for each copy, so that deleting one takes its line only.
        for (group, copy) in &self.joined {
            lines.push_str(&format!(
                "add_to_group({}, [{}])\n",
                quote(group),
                quote(copy)
            ));
        }
        lines
    }

    /// What `after` makes otherwise than `before` with the copies.
    fn difference(
        &self,
        before: &ProgramModel,
        after: &ProgramModel,
        plane: MirrorPlane,
    ) -> Option<String> {
        for part in &self.parts {
            let copy = &self.names[part];
            let (Some(original), Some(made)) = (before.part(part), after.part(copy)) else {
                return Some(format!("it makes no part {}", quote(copy)));
            };
            let expected = plane.bounds_across(original);
            let bounds = made.world_bounds();
            if !(near(bounds.0, expected.0) && near(bounds.1, expected.1)) {
                let [low, high, from, to] = [bounds.0, bounds.1, expected.0, expected.1]
                    .map(|point| point_literal(written_point(point)));
                return Some(format!(
                    "part {} lies from {low} to {high} instead of {from} to {to}",
                    quote(copy)
                ));
            }
        }
        let copies = (self.parts.iter())
            .map(|part| self.names[part].as_str())
            .collect::<BTreeSet<_>>();
        let mut rest = after.clone();
        rest.parts
            .retain(|part| !copies.contains(part.name.as_str()));
        let mut expected = before.clone();
        for (group, copy) in &self.joined {
            for group in expected.groups.iter_mut().filter(|own| own.name == *group) {
                group.members.push(copy.clone());
            }
        }
        expected.groups.extend(self.groups.iter().cloned());
        if rest == expected {
            return None;
        }
        Some(
            changed_parts(&expected, &rest, None)
                .unwrap_or_else(|| "what it declares besides parts changed".to_owned()),
        )
    }
}
