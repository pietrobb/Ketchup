//! Group connectivity is independent of grounding and declared joints.
use crate::exact::{ExactShapes, box_is_solid};
use crate::model::{Part, ProgramGroup, ProgramModel};
use crate::near_pairs::near_pairs;
use crate::validate::{Issue, Severity};
use ketchup_model::tolerance::CONTACT_FIT_MM;
use std::collections::BTreeMap;
use std::ops::ControlFlow;

/// Issue kind of a group whose parts do not all touch.
pub(crate) const DISCONNECTED_GROUP: &str = "disconnected_group";
/// Issue kind of a group of which only the exact solids tell whether they do.
pub(crate) const GROUP_CONTACT_UNVERIFIED: &str = "group_contact_unverified";

/// Unknown is not contact: a non-box pair needs the native solids to settle it.
fn touching(a: &Part, b: &Part, exact: &ExactShapes) -> Option<bool> {
    if let Some(pair) = exact.between(a, b) {
        return Some(pair.in_contact());
    }
    let separated = a.obb().separation(&b.obb()) > CONTACT_FIT_MM;
    if separated || (box_is_solid(a) && box_is_solid(b)) {
        Some(!separated)
    } else {
        None
    }
}

pub(crate) fn root(parents: &[usize], mut index: usize) -> usize {
    while parents[index] != index {
        index = parents[index];
    }
    index
}

pub(crate) fn join(parents: &mut [usize], a: usize, b: usize) {
    let (a, b) = (root(parents, a), root(parents, b));
    parents[b] = a;
}

fn islands<'a>(parts: &[&'a Part], parents: &[usize]) -> Vec<Vec<&'a str>> {
    let mut islands = BTreeMap::<usize, Vec<&str>>::new();
    for (index, part) in parts.iter().enumerate() {
        islands
            .entry(root(parents, index))
            .or_default()
            .push(&part.name);
    }
    islands.into_values().collect()
}

/// Every group with its parts by name, those of the groups in it too.
pub(crate) fn grouped(
    model: &ProgramModel,
) -> impl Iterator<Item = (&ProgramGroup, BTreeMap<&str, &Part>)> {
    let parts: BTreeMap<_, _> = model
        .parts
        .iter()
        .map(|part| (part.name.as_str(), part))
        .collect();
    let groups: BTreeMap<_, _> = model
        .groups
        .iter()
        .map(|group| (group.name.as_str(), group))
        .collect();
    model.groups.iter().map(move |group| {
        let mut leaves = BTreeMap::new();
        let mut pending = group.members.iter().map(String::as_str).collect::<Vec<_>>();
        while let Some(name) = pending.pop() {
            if let Some(&part) = parts.get(name) {
                leaves.insert(name, part);
            } else if let Some(child) = groups.get(name) {
                pending.extend(child.members.iter().map(String::as_str));
            }
        }
        (group, leaves)
    })
}

pub(crate) fn issues(model: &ProgramModel, exact: &ExactShapes, issues: &mut Vec<Issue>) {
    let mut pairs = BTreeMap::new();
    for (group, leaves) in grouped(model).filter(|(group, _)| !group.logical) {
        let members = leaves.values().copied().collect::<Vec<_>>();
        if members.len() < 2 {
            continue;
        }
        let mut known = (0..members.len()).collect::<Vec<_>>();
        let mut possible = known.clone();
        let bounds = members
            .iter()
            .map(|part| part.world_bounds())
            .collect::<Vec<_>>();
        near_pairs(
            &bounds,
            (0..members.len()).collect(),
            CONTACT_FIT_MM,
            |left, right| {
                let (a, b) = (members[left], members[right]);
                let contact = *pairs
                    .entry((a.name.as_str(), b.name.as_str()))
                    .or_insert_with(|| touching(a, b, exact));
                if contact == Some(true) {
                    join(&mut known, left, right);
                }
                if contact != Some(false) {
                    join(&mut possible, left, right);
                }
                ControlFlow::Continue(())
            },
        );
        let certain = islands(&members, &known);
        if certain.len() == 1 {
            continue;
        }
        let possible = islands(&members, &possible);
        let detached = possible.len() > 1;
        let components = if detached { &possible } else { &certain };
        let bounds = members.iter().map(|part| part.world_bounds()).fold(
            ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]),
            |(min, max), (lo, hi)| {
                (
                    std::array::from_fn(|i| min[i].min(lo[i])),
                    std::array::from_fn(|i| max[i].max(hi[i])),
                )
            },
        );
        issues.push(Issue {
            measured: None,
            source_lines: Vec::new(),
            subject: None,
            severity: Severity::Warning,
            kind: if detached { DISCONNECTED_GROUP } else { GROUP_CONTACT_UNVERIFIED },
            parts: leaves.into_keys().map(str::to_owned).collect(),
            message: format!(
                "group {} has {} {}: {}",
                group.name,
                components.len(),
                if detached { "disconnected sets of parts" } else { "sets without verified contact" },
                components.iter().map(|set| format!("[{}]", set.join(", "))).collect::<Vec<_>>().join("; "),
            ),
            where_mm: Some(bounds),
            hint: if detached {
                "Move the separated members into contact or put independent bodies in separate groups. Grounding and joint declarations do not establish physical contact."
            } else {
                "Apply the program to measure native solid contacts; bounding boxes alone cannot prove this group is connected."
            }.to_owned(),
        });
    }
}
