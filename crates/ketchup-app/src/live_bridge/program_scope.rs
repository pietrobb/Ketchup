//! The parts a CAD edit program names by id must be ones the window lets the
//! AI select. The window's own edit may also name parts of a group, which the
//! user picked in it (review R1223og-MV-14).
use super::*;
use crate::EditContext;
use ketchup_model::document::GroupId;

impl LiveBridge {
    pub(super) fn program_scope(
        app: &KetchupApp,
        program: &AssistantCadEditProgram,
        requester: busy::Requester,
    ) -> Result<(), &'static str> {
        for operation in &program.operations {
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
            Self::group_ids(app, group_ids)?;
        }
        Ok(())
    }

    /// The groups must lie directly in the open context, or in groups that only
    /// keep parts together to be found. What is hidden in them is copied too.
    fn group_ids(app: &KetchupApp, ids: &[u64]) -> Result<(), &'static str> {
        let snapshot = app.document.current();
        for id in ids {
            let open = match app.selection.edit_context.last() {
                None => None,
                Some(EditContext::Group(open)) => Some(*open),
                Some(EditContext::Definition { .. }) => return Err("unsupported_selection_scope"),
            };
            let mut parent = (snapshot.group(GroupId(*id)))
                .ok_or("entity_not_found")?
                .parent();
            while parent != open {
                parent = parent
                    .and_then(|id| snapshot.group(id))
                    .filter(|group| group.logical())
                    .ok_or("unsupported_selection_scope")?
                    .parent();
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "program_scope_tests.rs"]
mod tests;
