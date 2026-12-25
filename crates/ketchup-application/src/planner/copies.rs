//! The typed edits that make copies: each only says where its copies lie in the
//! world, [`crate::copies`] makes them, whole groups and single parts alike.
use super::{StagedPlanningContext, deleted_earlier, selector_rejection};
use crate::copies::{CopyRoots, CopySource, plan_copies_keeping_ids};
use crate::diagnostics::{
    AssistantPlanningResult, AssistantRejection, assistant_canonical_rejection,
    assistant_planning_rejection, assistant_rejection,
};
use crate::transforms::{world_axis_rotation_transform, world_plane_mirror_transform};
use ketchup_assistant::sidecar::{
    AssistantCadEditOperation, AssistantCadEntitySelector, AssistantRejectionPhase,
    MAX_CAD_GENERATED_OCCURRENCES,
};
use ketchup_interaction::Vec3;
use ketchup_model::document::{CanonicalCommand, CanonicalError, GroupId, OccurrenceId, Transform};
use ketchup_rejection::Rejection;
use std::collections::BTreeSet;

/// Stages the copies `operation` makes of what `selector` names and returns the
/// last part made. `made` counts the parts all operations of the program copied.
pub(super) fn plan_copy_operation(
    operation: &AssistantCadEditOperation,
    selector: &AssistantCadEntitySelector,
    current_selection: &BTreeSet<OccurrenceId>,
    staged: &mut StagedPlanningContext,
    made: &mut usize,
    operation_name: &'static str,
) -> AssistantPlanningResult<Option<OccurrenceId>> {
    let roots = staged.resolve_roots(current_selection, selector, operation_name)?;
    let refused = |rejection: Rejection| copy_rejection(&rejection, operation_name);
    let source = CopySource::new(staged.staged_snapshot(), roots).map_err(refused)?;
    let maps = copy_maps(operation, operation_name)?;
    let (parts, copies) = (source.part_count(), maps.len());
    let before = *made;
    *made = parts.saturating_mul(copies).saturating_add(before);
    if *made > MAX_CAD_GENERATED_OCCURRENCES {
        let earlier = if before == 0 {
            String::new()
        } else {
            format!(", with the {before} parts copied earlier in this program {made}")
        };
        return Err(assistant_planning_rejection(
            "planning.cad_copies_exceed_limit",
            operation_name,
            "selector",
            format!(
                "{copies} copies of {parts} parts, those inside the named groups counted, would make {} parts{earlier}; one program makes at most {MAX_CAD_GENERATED_OCCURRENCES}.",
                parts.saturating_mul(copies),
            ),
            "Make fewer copies or select fewer parts, and split the rest into further edits.",
        ));
    }
    let plan = plan_copies_keeping_ids(
        staged.base_snapshot(),
        staged.staged_snapshot(),
        &source,
        &maps,
        None,
    )
    .map_err(refused)?;
    let last = plan
        .commands
        .iter()
        .filter_map(|command| match command {
            CanonicalCommand::CreateOccurrence { id, .. } => Some(*id),
            _ => None,
        })
        .max();
    staged.extend(plan.commands);
    Ok(last)
}

impl StagedPlanningContext {
    /// The parts and groups an operation that copies or deletes works on. They are named by
    /// their IDs in the model the program started from.
    pub(super) fn resolve_roots(
        &self,
        current_selection: &BTreeSet<OccurrenceId>,
        selector: &AssistantCadEntitySelector,
        operation: &'static str,
    ) -> AssistantPlanningResult<CopyRoots> {
        let AssistantCadEntitySelector::Roots {
            occurrence_ids,
            group_ids,
        } = selector
        else {
            let parts = self.resolve_targets(current_selection, selector, operation)?;
            return Ok(CopyRoots {
                parts: parts.into_iter().collect(),
                groups: BTreeSet::new(),
            });
        };
        selector
            .validate_resolved_target_count(occurrence_ids.len() + group_ids.len())
            .map_err(|error| selector_rejection(&error, operation))?;
        let parts = (occurrence_ids.iter().copied())
            .map(OccurrenceId)
            .collect::<Vec<_>>();
        self.check_targets(&parts, operation)?;
        let groups = group_ids
            .iter()
            .copied()
            .map(GroupId)
            .collect::<BTreeSet<_>>();
        for id in &groups {
            let target = format!("group:{}", id.0);
            if self.base_snapshot().group(*id).is_none() {
                return Err(assistant_canonical_rejection(
                    CanonicalError::GroupNotFound(*id),
                    operation,
                    &target,
                ));
            }
            if self.staged_snapshot().group(*id).is_none() {
                return Err(deleted_earlier(operation, &target));
            }
        }
        Ok(CopyRoots {
            parts: parts.into_iter().collect(),
            groups,
        })
    }
}

/// Where each copy of `operation` lies: the motion of the world that takes the
/// original there.
fn copy_maps(
    operation: &AssistantCadEditOperation,
    operation_name: &'static str,
) -> AssistantPlanningResult<Vec<Transform>> {
    let unrepresented = |error: CanonicalError| {
        let (code, reason, hint) = match operation {
            AssistantCadEditOperation::Mirror { .. } => (
                "planning.cad_mirror_invalid",
                "The requested mirror plane could not be represented.",
                "Use a finite plane origin and non-zero finite normal.",
            ),
            AssistantCadEditOperation::Copy { .. } => (
                "planning.cad_copy_invalid",
                "The requested copy transform could not be represented.",
                "Use a finite bounded distance.",
            ),
            _ => (
                "planning.cad_pattern_invalid",
                "The requested pattern transform could not be represented.",
                "Use a valid shared axis, finite step, and instance count.",
            ),
        };
        assistant_planning_rejection(code, operation_name, "selector", reason, hint)
            .caused_by(&error)
    };
    let shifted = |by: Vec3| Transform::from_translation(by.x, by.y, by.z);
    let vector = |[x, y, z]: [f64; 3]| Vec3::new(x, y, z);
    match operation {
        AssistantCadEditOperation::Copy { translation_mm, .. } => {
            shifted(vector(*translation_mm)).map(|map| vec![map])
        }
        AssistantCadEditOperation::LinearPattern {
            instances,
            step_mm,
            secondary,
            ..
        } => {
            let step = vector(*step_mm);
            let (rows, row_step) = secondary
                .as_ref()
                .map_or((1, Vec3::ZERO), |row| (row.instances, vector(row.step_mm)));
            // Row by row; the original is the first place of the first row.
            (0..rows)
                .flat_map(|row| (0..*instances).map(move |instance| (row, instance)))
                .skip(1)
                .map(|(row, instance)| {
                    shifted(step * f64::from(instance) + row_step * f64::from(row))
                })
                .collect()
        }
        AssistantCadEditOperation::CircularPattern {
            instances,
            axis,
            angle_step_degrees,
            ..
        } => {
            let (origin, direction) = axis.origin_and_direction().map_err(|error| {
                assistant_planning_rejection(
                    "planning.cad_pattern_invalid",
                    operation_name,
                    "axis",
                    error.to_string(),
                    "Give the axis as origin_mm and direction, or name an existing axis.",
                )
            })?;
            (1..*instances)
                .map(|instance| {
                    world_axis_rotation_transform(
                        vector(origin),
                        vector(direction),
                        angle_step_degrees * f64::from(instance),
                    )
                })
                .collect()
        }
        AssistantCadEditOperation::Mirror {
            plane_origin_mm,
            plane_normal,
            ..
        } => world_plane_mirror_transform(vector(*plane_origin_mm), vector(*plane_normal))
            .map(|map| vec![map]),
        _ => Ok(Vec::new()),
    }
    .map_err(unrepresented)
}

/// A refusal of the copy planner as the wire diagnostic of `operation`.
fn copy_rejection(rejection: &Rejection, operation: &'static str) -> AssistantRejection {
    let diagnostic = assistant_rejection(
        AssistantRejectionPhase::ProposalPlanning,
        rejection.code(),
        operation,
        rejection.target_name(),
        rejection.reason_text(),
        rejection.fix_hint_text(),
        true,
    );
    match std::error::Error::source(rejection) {
        Some(cause) => diagnostic.caused_by(cause),
        None => diagnostic,
    }
}
