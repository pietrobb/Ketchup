//! The typed delete of parts and whole groups, with what holds them.
use super::*;
use crate::copies::CopyRoots;
use ketchup_model::document::{GroupId, Occurrence};

/// Stages `operation` when it deletes parts or whole groups; `false` for any other.
pub(super) fn plan_delete(
    operation: &AssistantCadEditOperation,
    current_selection: &BTreeSet<OccurrenceId>,
    staged: &mut StagedPlanningContext,
    document_target: &str,
) -> AssistantPlanningResult<bool> {
    let AssistantCadEditOperation::Delete {
        selector,
        dependency_policy,
    } = operation
    else {
        return Ok(false);
    };
    let name = operation_name(operation);
    let roots = staged.resolve_roots(current_selection, selector, name)?;
    plan_delete_roots(roots, *dependency_policy, staged, name, document_target)?;
    Ok(true)
}

/// The delete of `roots` with everything in them and with the joints, springs and mates that
/// hold a part of them, as [`AssistantCadDeletePolicy::RemoveReferences`] has it. The window
/// deletes what the user selected, however many parts that are.
///
/// # Errors
/// What has to be deleted by hand first, such as a motion study of one of the joints.
pub fn plan_delete_selected(
    snapshot: &Snapshot,
    roots: CopyRoots,
) -> Result<CommandBatch, Box<AssistantRejectionDiagnostic>> {
    let mut staged = StagedPlanningContext::new(snapshot);
    let document_target = format!("document:{}", snapshot.document_id().0);
    let policy = AssistantCadDeletePolicy::RemoveReferences;
    plan_delete_roots(roots, policy, &mut staged, "delete", &document_target)?;
    Ok(staged.into_final_batch())
}

/// Stages the delete of `roots` with everything in the groups, hidden parts too, and by
/// `policy` of what holds one of the parts.
fn plan_delete_roots(
    roots: CopyRoots,
    policy: AssistantCadDeletePolicy,
    staged: &mut StagedPlanningContext,
    operation: &str,
    document_target: &str,
) -> AssistantPlanningResult<()> {
    let snapshot = staged.staged_snapshot();
    let depth_in = |parent: Option<GroupId>| {
        let lineage = parent.map_or_else(Vec::new, |id| snapshot.group_lineage(id));
        let inside = lineage.iter().any(|id| roots.groups.contains(id));
        inside.then_some(lineage.len())
    };
    let mut groups: Vec<_> = (snapshot.groups())
        .filter_map(|group| Some((depth_in(Some(group.id()))?, group.id())))
        .collect();
    let members = snapshot
        .occurrences()
        .filter(|part| depth_in(part.parent()).is_some())
        .map(Occurrence::id);
    let targets: BTreeSet<_> = members.chain(roots.parts.iter().copied()).collect();
    let targets = targets.into_iter().collect();
    plan_delete_occurrences(targets, policy, staged, operation, document_target)?;
    // A group is deleted once nothing is in it, so the inner ones go first.
    groups.sort_by_key(|(depth, id)| (std::cmp::Reverse(*depth), *id));
    for (_, id) in groups {
        staged.push(CanonicalCommand::DeleteGroup { id });
    }
    Ok(())
}

/// Deletes the `targets`; `policy` says whether what refers to them goes too or refuses it.
fn plan_delete_occurrences(
    targets: Vec<OccurrenceId>,
    policy: AssistantCadDeletePolicy,
    staged: &mut StagedPlanningContext,
    operation: &str,
    document_target: &str,
) -> AssistantPlanningResult<()> {
    let target_set = targets.iter().copied().collect::<BTreeSet<_>>();
    let referenced_collections = staged
        .staged_snapshot()
        .collections()
        .filter(|collection| {
            collection
                .occurrence_ids()
                .any(|id| target_set.contains(&id))
        })
        .map(|collection| {
            (
                collection.id(),
                collection
                    .occurrence_ids()
                    .filter(|id| !target_set.contains(id))
                    .collect::<Vec<_>>(),
            )
        })
        .collect::<Vec<_>>();
    let incident_mates = staged
        .staged_snapshot()
        .assembly_mates()
        .filter(|mate| {
            target_set.contains(&mate.endpoint_a().occurrence_id())
                || target_set.contains(&mate.endpoint_b().occurrence_id())
        })
        .map(|mate| mate.id())
        .collect::<Vec<_>>();
    // A part drilled for a pin joint takes the joint along, and with
    // it the holes in the part it was joined to; a logical pin joint (pin
    // positions only) and an assembly joint just go (review 2026-10-29 MD-62).
    let (incident_pin_joints, incident_logical_pin_joints): (Vec<_>, Vec<_>) = staged
        .staged_snapshot()
        .pin_joints()
        .filter(|joint| {
            [&joint.first, &joint.second]
                .into_iter()
                .any(|face| target_set.contains(&face.instance_path.root_occurrence()))
        })
        .map(|joint| (joint.id, joint.physical_hole_pairs.is_some()))
        .partition(|(_, physical)| *physical);
    let incident_assembly_joints = staged
        .staged_snapshot()
        .assembly_joints()
        .filter(|joint| {
            target_set.contains(&joint.parent_occurrence_id())
                || target_set.contains(&joint.child_occurrence_id())
        })
        .map(|joint| joint.id())
        .collect::<Vec<_>>();
    let incident_springs = assembly_relations::incident_springs(staged, &target_set);
    if policy == AssistantCadDeletePolicy::RejectIfReferenced {
        let holder = referenced_collections
            .first()
            .map(|(id, _)| format!("collection:{}", id.0))
            .or_else(|| {
                incident_mates
                    .first()
                    .map(|id| format!("assembly_mate:{}", id.0))
            })
            .or_else(|| {
                incident_pin_joints
                    .iter()
                    .chain(&incident_logical_pin_joints)
                    .map(|(id, _)| *id)
                    .min()
                    .map(|id| format!("pin_joint:{}", id.0))
            })
            .or_else(|| {
                incident_assembly_joints
                    .first()
                    .map(|id| format!("assembly_joint:{}", id.0))
            })
            .or_else(|| {
                incident_springs
                    .first()
                    .map(|id| format!("assembly_spring:{}", id.0))
            });
        if let Some(holder) = holder {
            return Err(assistant_planning_rejection(
                "planning.cad_delete_referenced",
                operation,
                &holder,
                "The occurrence is held by this collection, assembly mate, pin joint, assembly joint or spring.",
                "Use remove_references to delete the part with what holds it, in one undo step.",
            ));
        }
    }
    if policy == AssistantCadDeletePolicy::RemoveReferences {
        for (joint_id, _) in incident_pin_joints {
            delete_owned_physical_pin_joint(joint_id, staged, operation, document_target)?;
        }
        for (id, _) in incident_logical_pin_joints {
            staged.push(CanonicalCommand::DeletePinJoint { id });
        }
        assembly_relations::delete_assembly_joints(&incident_assembly_joints, staged, operation)?;
        for id in incident_springs {
            staged.push(CanonicalCommand::DeleteAssemblySpring { id });
        }
        for (collection_id, members) in referenced_collections {
            staged.push(CanonicalCommand::SetCollectionOccurrences {
                id: collection_id,
                occurrence_ids: members,
            });
        }
        for mate_id in incident_mates {
            staged.push(CanonicalCommand::DeleteAssemblyMate { id: mate_id });
        }
    }
    for id in targets {
        staged.push(CanonicalCommand::DeleteOccurrence { id });
    }
    Ok(())
}
