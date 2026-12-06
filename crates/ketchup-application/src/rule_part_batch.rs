//! Planning the solid parts of a rule program as one command batch, with an
//! optional stop asked before each part (R1126ac P3 row 6).

use std::collections::BTreeMap;

use crate::diagnostics::{assistant_canonical_rejection, assistant_planning_rejection};
use crate::planner::plan_part_batch_until;
use crate::rule_operations::OperationPlanner;
use ketchup_assistant::sidecar::AssistantRejectionDiagnostic;
use ketchup_model::document::{
    CanonicalCommand, CommandBatch, DefinitionId, DocumentStore, FeatureId, Transform,
};
use ketchup_program::model::{Part as ProgramPart, ProgramPartBody};

pub fn plan_rule_part_batch(
    document: &DocumentStore,
    parts: &[ProgramPart],
) -> Result<CommandBatch, Box<AssistantRejectionDiagnostic>> {
    let planned = plan_rule_part_batch_until(document, parts, &|| false)?;
    Ok(planned.unwrap_or_else(|| CommandBatch::new(Vec::new())))
}

/// As [`plan_rule_part_batch`], ending with `None` once `stop` answers yes
/// before a part.
pub(crate) fn plan_rule_part_batch_until(
    document: &DocumentStore,
    parts: &[ProgramPart],
    stop: &dyn Fn() -> bool,
) -> Result<Option<CommandBatch>, Box<AssistantRejectionDiagnostic>> {
    // A file's body goes with the profiles: neither is a CAD operation.
    let (profiles, solids): (Vec<_>, Vec<_>) = parts
        .iter()
        .partition(|p| !p.is_solid() || p.imported().is_some());
    let solids = solids.into_iter().cloned().collect::<Vec<_>>();
    let parts = &solids;
    let operations = parts
        .iter()
        .filter_map(ketchup_program::cad::part)
        .collect::<Vec<_>>();
    let Some(base) = plan_part_batch_until(document, &operations, stop)? else {
        return Ok(None);
    };
    let snapshot = document.current();
    let document_target = format!("document:{}", snapshot.document_id().0);
    let definitions = base
        .commands()
        .iter()
        .filter_map(|command| match command {
            CanonicalCommand::CreateDefinition { id, .. } => Some(*id),
            _ => None,
        })
        .collect::<Vec<_>>();
    let mut body_features = BTreeMap::<DefinitionId, FeatureId>::new();
    let mut next_feature = snapshot
        .features()
        .map(|feature| feature.id().0)
        .max()
        .unwrap_or(0);
    for command in base.commands() {
        if let CanonicalCommand::CreateFeature {
            id, definition_id, ..
        } = command
        {
            body_features.insert(*definition_id, *id);
            next_feature = next_feature.max(id.0);
        }
    }
    let mut commands = base.commands().to_vec();
    for command in &mut commands {
        if let CanonicalCommand::CreateOccurrence {
            definition_id,
            transform,
            ..
        } = command
            && let Some(position) = definitions.iter().position(|id| id == definition_id)
        {
            *transform =
                Transform::from_matrix(parts[position].transform_matrix()).map_err(|error| {
                    assistant_canonical_rejection(error, "rule_part", &parts[position].name)
                })?;
        }
    }
    for (part, definition_id) in parts.iter().zip(definitions) {
        if stop() {
            return Ok(None);
        }
        let target = *body_features.get(&definition_id).ok_or_else(|| {
            assistant_planning_rejection(
                "planning.rule_part_body_missing",
                "rule_part",
                &document_target,
                "The planned rule part has no body feature.",
                "Return one supported solid body for the part.",
            )
        })?;
        if matches!(
            part.body,
            ProgramPartBody::Sweep { .. } | ProgramPartBody::Loft { .. }
        ) {
            crate::rule_operations::replace_base_body(
                &mut commands,
                part,
                definition_id,
                target,
                &mut next_feature,
            )?;
        }
        OperationPlanner::new(&mut commands, definition_id, &mut next_feature, &part.name)
            .apply(part, target)?;
    }
    crate::rule_operations::append_profiles(document, &profiles, &mut commands)?;
    Ok(Some(CommandBatch::new(commands)))
}
