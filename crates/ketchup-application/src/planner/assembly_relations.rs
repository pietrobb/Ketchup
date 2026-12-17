//! What deleting a part does to the assembly relations that hang on it:
//! assembly joints go with the motion couplings between them, and springs go.

use super::*;
use ketchup_model::assembly_spring::AssemblySpringId;

/// Deletes the assembly joints `ids` of a part being deleted with the motion couplings
/// that drive one by another; a joint a motion study drives is refused by name, the study
/// being the user's work to keep or delete.
pub(super) fn delete_assembly_joints(
    ids: &[AssemblyJointId],
    staged: &mut StagedPlanningContext,
    operation: &str,
) -> AssistantPlanningResult<()> {
    let snapshot = staged.staged_snapshot();
    if let Some(study) = snapshot.assembly_motion_studies().find(|study| {
        study
            .drivers()
            .iter()
            .any(|driver| ids.contains(&driver.joint_id()))
    }) {
        return Err(assistant_planning_rejection(
            "planning.cad_delete_joint_in_motion_study",
            operation,
            &format!("assembly_motion_study:{}", study.id().0),
            "A motion study drives an assembly joint that holds the part.",
            "Delete the motion study or its driver first, then delete the part.",
        ));
    }
    let couplings = snapshot
        .assembly_motion_couplings()
        .filter(|coupling| {
            ids.contains(&coupling.input_joint_id()) || ids.contains(&coupling.output_joint_id())
        })
        .map(|coupling| coupling.id())
        .collect::<Vec<_>>();
    for id in couplings {
        staged.push(CanonicalCommand::DeleteAssemblyMotionCoupling { id });
    }
    for id in ids {
        staged.push(CanonicalCommand::DeleteAssemblyJoint { id: *id });
    }
    Ok(())
}

/// The springs with an end on one of the parts `targets`.
pub(super) fn incident_springs(
    staged: &StagedPlanningContext,
    targets: &BTreeSet<OccurrenceId>,
) -> Vec<AssemblySpringId> {
    staged
        .staged_snapshot()
        .assembly_springs()
        .filter(|spring| {
            [spring.end_a(), spring.end_b()]
                .into_iter()
                .any(|end| targets.contains(&end.instance_path().root_occurrence()))
        })
        .map(|spring| spring.id())
        .collect()
}
