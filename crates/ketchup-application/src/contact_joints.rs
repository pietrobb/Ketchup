//! Contact checks for physical declarations; kinematic joints do not imply contact.
use crate::collision::ExactPairFacts;
use ketchup_model::document::{ContactJoint, InstancePath, Snapshot};
use ketchup_model::tolerance::{CONTACT_FIT_MM, MAX_JOINT_GAP_MM};
use ketchup_program::ExactPair;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn candidates<'a>(
    snapshot: &Snapshot,
    paths: impl Iterator<Item = &'a InstancePath>,
) -> BTreeSet<(usize, usize)> {
    let mut indices = BTreeMap::<&InstancePath, Vec<usize>>::new();
    for (index, path) in paths.enumerate() {
        indices.entry(path).or_default().push(index);
    }
    let mut pairs = BTreeSet::new();
    for joint in snapshot.contact_joints() {
        if let (Some(left), Some(right)) =
            (indices.get(&joint.parts[0]), indices.get(&joint.parts[1]))
        {
            for &a in left {
                for &b in right {
                    if a != b {
                        pairs.insert((a.min(b), a.max(b)));
                    }
                }
            }
        }
    }
    pairs
}

fn pair_key(joint: &ContactJoint) -> (InstancePath, InstancePath) {
    let [a, b] = &joint.parts;
    (a.min(b).clone(), a.max(b).clone())
}

/// Whether the exact pass measured the joint's parts within its allowed gap,
/// with the allowance the program's joint check adds (review PRG-5), or
/// overlapping. `None` when the pair was not measured. No gap wider than
/// [`MAX_JOINT_GAP_MM`] joins, whatever a document declares (R1202ac §4).
fn joined(joint: &ContactJoint, fact: Option<&ExactPair>) -> Option<bool> {
    let fact = fact?;
    let distance = fact.distance_mm?;
    let reach = joint.max_gap_mm.min(MAX_JOINT_GAP_MM) + CONTACT_FIT_MM;
    Some(distance <= reach || fact.penetrating())
}

/// The declared fastening joints whose parts the exact pass measured as joined.
/// A joint that only rests, of a kind the catalogue does not know, that was not
/// measured, or whose parts are apart, is left out.
pub(crate) fn verified(snapshot: &Snapshot, facts: &ExactPairFacts) -> Vec<[InstancePath; 2]> {
    snapshot
        .contact_joints()
        .iter()
        .filter(|joint| joint.fastens && joined(joint, facts.get(&pair_key(joint))) == Some(true))
        .map(|joint| joint.parts.clone())
        .collect()
}

pub(crate) fn append_report(
    snapshot: &Snapshot,
    facts: &ExactPairFacts,
    coverage: &Value,
    report: &mut Value,
) {
    let complete =
        coverage["complete"] == true && coverage["method"] == "worker_brep_common_volume";
    let mut checked = 0;
    for joint in snapshot.contact_joints() {
        let fact = facts.get(&pair_key(joint));
        let distance = fact.and_then(|fact| fact.distance_mm);
        if !complete || distance.is_none() {
            report["complete"] = json!(false);
            report["not_evaluated"].as_array_mut().expect("report array").push(json!({
                "joint":joint.name, "instance_paths":joint.parts, "reason":"joint_contact_unverified"}));
            continue;
        }
        checked += 1;
        let distance = distance.expect("checked distance");
        if joined(joint, fact) == Some(true) {
            continue;
        }
        let names = joint
            .parts
            .each_ref()
            .map(|path| crate::rule_program_part_name(snapshot, path));
        let origins = joint.parts.each_ref().map(|path| {
            snapshot
                .resolve_instance_path(path)
                .ok()
                .map(|part| part.world_transform.transform_point([0.0; 3]))
        });
        report["issues"].as_array_mut().expect("report array").push(json!({
            "validator":"group_connectivity", "kind":"joint_without_contact", "code":"joint.without_contact", "severity":"warning",
            "joint":joint.name, "names":names, "instance_paths":joint.parts,
            "occurrence_ids":joint.parts.each_ref().map(|path| path.root_occurrence().0),
            "origin_mm":origins, "distance_mm":distance, "max_gap_mm":joint.max_gap_mm,
            "rule":"A declared physical joint must connect its parts within the allowed gap.",
            "message":format!("Joint {:?}: parts are {:.3} mm apart; allowed gap {:.3} mm.", joint.name, distance, joint.max_gap_mm),
            "fix_hint":"Move the parts into contact, correct the joint's allowed gap, or remove the physical joint declaration."}));
    }
    report["checked_joint_count"] = json!(checked);
    report["issue_count"] = json!(report["issues"].as_array().expect("report array").len());
    report["state"] = json!(if report["issue_count"] != 0 {
        "failed"
    } else if report["complete"] == true {
        "passed"
    } else {
        "not_evaluated"
    });
}
