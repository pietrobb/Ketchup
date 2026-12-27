//! The parts a CAD edit program names by id must be ones the window lets the
//! AI select. The window's own edit may also name parts of a group, which the
//! user picked in it (review R1223og-MV-14).
use super::*;
use crate::EditContext;
use ketchup_model::document::GroupId;

impl LiveBridge {
    /// `program` as it is planned: refused when it names what it may not, and with the
    /// groups and parts the user selected named where it copies or deletes the selection.
    pub(super) fn scoped_program(
        app: &KetchupApp,
        program: AssistantCadEditProgram,
        requester: busy::Requester,
    ) -> Result<AssistantCadEditProgram, &'static str> {
        for operation in &program.operations {
            // As Delete of the window: nobody loses what neither they nor the client see.
            if let AssistantCadEditOperation::Delete {
                selector: AssistantCadEntitySelector::CurrentSelection {},
                ..
            } = operation
                && app.hidden_selected_count() > 0
            {
                return Err("selection_hidden");
            }
            let selector = match operation {
                AssistantCadEditOperation::Delete { selector, .. }
                | AssistantCadEditOperation::Transform { selector, .. }
                | AssistantCadEditOperation::SetColor { selector, .. }
                | AssistantCadEditOperation::SetGrounded { selector, .. }
                | AssistantCadEditOperation::SetProductionCode { selector, .. }
                | AssistantCadEditOperation::SetOccurrenceClassification { selector, .. }
                | AssistantCadEditOperation::Copy { selector, .. }
                | AssistantCadEditOperation::LinearPattern { selector, .. }
                | AssistantCadEditOperation::CircularPattern { selector, .. }
                | AssistantCadEditOperation::Mirror { selector, .. } => Some(selector),
                AssistantCadEditOperation::CreateSketch { .. }
                | AssistantCadEditOperation::CreatePart { .. }
                | AssistantCadEditOperation::CreatePinJoint { .. }
                | AssistantCadEditOperation::DeletePhysicalPinJoint { .. }
                | AssistantCadEditOperation::MovePhysicalPinPair { .. }
                | AssistantCadEditOperation::CreateTag { .. }
                | AssistantCadEditOperation::SetOccurrenceTag { .. }
                | AssistantCadEditOperation::SetTagVisibility { .. }
                | AssistantCadEditOperation::CreateSpatialPath { .. }
                | AssistantCadEditOperation::CreateConstructionPoint { .. }
                | AssistantCadEditOperation::CreateConstructionAxis { .. }
                | AssistantCadEditOperation::CreateConstructionPlane { .. }
                | AssistantCadEditOperation::CreateHelix { .. }
                | AssistantCadEditOperation::FilletEdges { .. }
                | AssistantCadEditOperation::ChamferEdges { .. }
                | AssistantCadEditOperation::DraftFaces { .. }
                | AssistantCadEditOperation::DrillHoles { .. }
                | AssistantCadEditOperation::AppendFeature { .. }
                | AssistantCadEditOperation::BindProgramOutput { .. }
                | AssistantCadEditOperation::SetDimension { .. }
                | AssistantCadEditOperation::SetFeatureParameter { .. }
                | AssistantCadEditOperation::MakeOccurrenceUnique { .. }
                | AssistantCadEditOperation::Structure { .. }
                | AssistantCadEditOperation::CreateAssemblyJoint { .. }
                | AssistantCadEditOperation::CreateAssemblySpring { .. }
                | AssistantCadEditOperation::SetAssemblyJointPosition { .. }
                | AssistantCadEditOperation::CreateDrawing { .. }
                | AssistantCadEditOperation::UpsertCamPlan { .. }
                | AssistantCadEditOperation::UpsertClassificationDimension { .. }
                | AssistantCadEditOperation::CreateEvaluatorInput { .. }
                | AssistantCadEditOperation::UpsertSpace { .. }
                | AssistantCadEditOperation::DeleteSpace { .. }
                | AssistantCadEditOperation::UpsertClearanceVolume { .. }
                | AssistantCadEditOperation::DeleteClearanceVolume { .. }
                | AssistantCadEditOperation::UpsertJoint { .. }
                | AssistantCadEditOperation::DeleteJoint { .. }
                | AssistantCadEditOperation::UpsertDimension { .. }
                | AssistantCadEditOperation::DeleteDimension { .. }
                | AssistantCadEditOperation::SetEvaluatorInput { .. } => None,
            };
            let (occurrence_ids, group_ids) = match selector {
                Some(AssistantCadEntitySelector::Occurrences { occurrence_ids }) => {
                    (occurrence_ids, &[][..])
                }
                Some(AssistantCadEntitySelector::Roots {
                    occurrence_ids,
                    group_ids,
                }) => (occurrence_ids, &group_ids[..]),
                Some(AssistantCadEntitySelector::CurrentSelection {}) | None => continue,
            };
            match requester {
                busy::Requester::Client { .. } => Self::root_ids(app, occurrence_ids)?,
                busy::Requester::Window => Self::visible_root_ids(app, occurrence_ids)?,
            }
            for id in group_ids.iter().copied().map(GroupId) {
                if app.document.current().group(id).is_none() {
                    return Err("entity_not_found");
                }
                if !Self::group_in_context(app, id) {
                    return Err("unsupported_selection_scope");
                }
            }
        }
        Ok(app.with_selection_named(program))
    }

    /// Whether a group lies directly in the open context, or there in groups that
    /// only keep parts together to be found. What is hidden in it is copied too.
    fn group_in_context(app: &KetchupApp, id: GroupId) -> bool {
        let open = match app.selection.edit_context.last() {
            None => None,
            Some(EditContext::Group(open)) => Some(*open),
            Some(EditContext::Definition { .. }) => return false,
        };
        let snapshot = app.document.current();
        let mut parent = snapshot.group(id).and_then(|group| group.parent());
        while parent != open {
            match parent.and_then(|id| snapshot.group(id)) {
                Some(group) if group.logical() => parent = group.parent(),
                _ => return false,
            }
        }
        true
    }
}

#[cfg(test)]
#[path = "program_scope_tests.rs"]
mod tests;
