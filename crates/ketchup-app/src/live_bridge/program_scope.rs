//! The parts a CAD edit program names by id must be ones the window lets the
//! AI select. The window's own edit may also name parts of a group, which the
//! user picked in it (review R1223og-MV-14).
use super::*;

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
            if let Some(AssistantCadEntitySelector::Occurrences { occurrence_ids }) = selector {
                match requester {
                    busy::Requester::Client { .. } => Self::root_ids(app, occurrence_ids)?,
                    busy::Requester::Window => Self::visible_root_ids(app, occurrence_ids)?,
                }
            }
        }
        Ok(())
    }
}
