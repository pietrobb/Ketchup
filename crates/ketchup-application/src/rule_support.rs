//! Publish support and physical contact declarations with the program's geometry.
use crate::{RuleProgramApplyError, SessionError, rule_program_part_name};
use ketchup_model::document::{
    CanonicalCommand, CommandBatch, ContactJoint, DocumentStore, InstancePath,
};
use ketchup_program::ProgramModel;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn append(
    document: &DocumentStore,
    model: &ProgramModel,
    old: Option<&ProgramModel>,
    batch: CommandBatch,
) -> Result<CommandBatch, RuleProgramApplyError> {
    let names = model.grounded_parts();
    let mut commands = batch.commands().to_vec();
    let snapshot = document.current();
    if snapshot.floor_z_mm() != model.floor_z_mm {
        commands.push(CanonicalCommand::SetFloorHeight {
            z_mm: model.floor_z_mm,
        });
    }
    if !names.is_empty()
        || !snapshot.grounded_instances().is_empty()
        || !model.joints.is_empty()
        || !snapshot.contact_joints().is_empty()
        || crate::rule_appearance::needed(&snapshot, model)
        || crate::rule_metadata::needed(model)
        || old.is_some_and(crate::rule_metadata::needed)
        || crate::rule_tags::needed(&snapshot, model)
        || old.is_some_and(|old| crate::rule_tags::needed(&snapshot, old))
        || crate::rule_threads::needed(&snapshot, model)
    {
        let mut staged = document.fork_for_planning();
        if !batch.commands().is_empty() {
            staged
                .apply_batch(&batch)
                .map_err(SessionError::Canonical)?;
        }
        let snapshot = staged.current();
        let by_name = snapshot
            .scene_query()
            .into_iter()
            .filter_map(|leaf| {
                rule_program_part_name(&snapshot, &leaf.instance_path)
                    .map(|name| (name, leaf.instance_path))
            })
            .collect::<BTreeMap<_, _>>();
        crate::rule_appearance::append(&snapshot, model, &by_name, &mut commands)?;
        crate::rule_metadata::append(
            &document.current(),
            &snapshot,
            old,
            model,
            &by_name,
            &mut commands,
        )?;
        crate::rule_tags::append(&snapshot, old, model, &by_name, &mut commands)?;
        crate::rule_threads::append(
            &snapshot,
            Some(model),
            snapshot.modeled_threads(),
            &mut commands,
        );
        let paths = names
            .iter()
            .map(|name| {
                by_name
                    .get(name)
                    .cloned()
                    .ok_or(RuleProgramApplyError::IncrementalUnsupported)
            })
            .collect::<Result<BTreeSet<_>, _>>()?;
        if &paths != snapshot.grounded_instances() {
            commands.push(CanonicalCommand::SetGroundedInstances { paths });
        }
        let joints =
            derived_joints(model, &by_name).ok_or(RuleProgramApplyError::IncrementalUnsupported)?;
        if joints != snapshot.contact_joints() {
            commands.push(CanonicalCommand::SetContactJoints { joints });
        }
    }
    Ok(CommandBatch::new(commands))
}

/// The contact joints `model` declares, read again for a document that already holds
/// its unchanged program, when they differ from the stored ones: a file saved before
/// a joint knew whether it fastens stored every joint as one that does not. `None` when
/// they are equal, or when a part of a joint is no longer in the document, which the
/// unchanged program left as it was.
pub(crate) fn refreshed_joints(
    document: &DocumentStore,
    model: &ProgramModel,
) -> Option<CanonicalCommand> {
    let snapshot = document.current();
    if model.joints.is_empty() && snapshot.contact_joints().is_empty() {
        return None;
    }
    let by_name = snapshot
        .scene_query()
        .into_iter()
        .filter_map(|leaf| {
            rule_program_part_name(&snapshot, &leaf.instance_path)
                .map(|name| (name, leaf.instance_path))
        })
        .collect::<BTreeMap<_, _>>();
    let joints = derived_joints(model, &by_name)?;
    (joints != snapshot.contact_joints()).then_some(CanonicalCommand::SetContactJoints { joints })
}

/// The joints of `model` between the parts `by_name` places, `None` when one is missing.
fn derived_joints(
    model: &ProgramModel,
    by_name: &BTreeMap<String, InstancePath>,
) -> Option<Vec<ContactJoint>> {
    model
        .joints
        .iter()
        .map(|joint| {
            let [a, b] = [&joint.parts[0], &joint.parts[1]].map(|name| by_name.get(name).cloned());
            Some(ContactJoint {
                name: joint.name.clone(),
                parts: [a?, b?],
                max_gap_mm: joint.max_gap_mm,
                fastens: joint.fastening() == ketchup_program::model::JointFastening::Fastens,
            })
        })
        .collect()
}
