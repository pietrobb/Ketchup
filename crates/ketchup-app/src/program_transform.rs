//! A move, turn, delete, colour, rename, mirror or parameter value of parts a
//! program owns is written into the program and published like any program
//! edit, so the program keeps owning the document and Undo takes the edit
//! back in one step.
use super::*;
use crate::refusal::Refuse;
use crate::transform_operation::TransformTarget;
use ketchup_application::copies::CopyRoots;
use ketchup_application::program_delete::delete_in_program;
use ketchup_application::program_group_copy::{MirrorPlane, mirror_in_program};
use ketchup_application::{PartChange, RewrittenProgram};
use ketchup_assistant::sidecar::AssistantCadRotation;
use ketchup_model::document::RuleProgramSource;
use ketchup_program::Evaluated;
use std::sync::Arc;

/// The document's program with typed edits written into it.
pub(crate) struct WrittenProgram {
    pub(crate) source: RuleProgramSource,
    /// New parts to hide: the copies of hidden ones. A program does not say
    /// what is hidden.
    pub(crate) hidden: BTreeSet<String>,
}

/// An edit of the program and what it does to the document. Evaluating a large program
/// takes as long as the rest of the edit, so one that waits for its exact solid is
/// planned once.
pub(crate) struct PlannedProgramEdit {
    /// The part changes it was written for; none for another edit.
    pub(crate) changes: Vec<(String, PartChange)>,
    pub(crate) source: RuleProgramSource,
    pub(crate) plan: ketchup_application::RuleProgramPlan,
}

impl KetchupApp {
    /// A refusal of the program, whose words are English and of its own lines, as the window
    /// says it: what to do instead, and those words as the cause.
    pub(crate) fn program_refusal(&self, cause: Rejection) -> Rejection {
        let words = BTreeMap::from([("cause", cause.reason_text().to_owned())]);
        self.catalog
            .refusal_with("program-edit-refused", &words)
            .caused_by(cause)
    }

    /// Deletes `roots` with everything in them in the program that makes them. `None` when no
    /// whole group is among them, for the parts then go one by one, or the program cannot
    /// lose them alone: the document lets the program go.
    pub(crate) fn delete_groups_in_program(
        &mut self,
        roots: CopyRoots,
    ) -> Option<Result<(), Rejection>> {
        let program = self.document.current_rule_program()?.clone();
        let current = self.program_evaluations.kept(&program);
        let snapshot = self.document.current();
        let rewritten = without_groups(&program, current.as_deref(), &snapshot, roots)?;
        Some(self.publish_rewritten(rewritten, current))
    }

    /// Commits a batch of the editor that deletes, recolours or renames
    /// parts: into the program when the parts are a program's, else as it
    /// is. A refusal is shown in the digest.
    pub(crate) fn commit_part_batch(&mut self, batch: CommandBatch) -> bool {
        self.commit_program_part_batch(batch.commands())
            .unwrap_or_else(|| self.commit_batch(&batch))
    }

    /// Writes `commands` into the program and publishes it; a refusal is
    /// shown in the digest. `None` when no program owns the document, or a
    /// command does something else than delete, recolour or rename a part the
    /// program makes or set a value of its feature.
    pub(crate) fn commit_program_part_batch(
        &mut self,
        commands: &[CanonicalCommand],
    ) -> Option<bool> {
        let result = self.publish_commands(commands)?;
        Some(self.refused(result).is_some())
    }

    /// As [`Self::commit_program_part_batch`], with the refusal for the caller to show.
    pub(crate) fn publish_commands(
        &mut self,
        commands: &[CanonicalCommand],
    ) -> Option<Result<(), Rejection>> {
        let program = self.document.current_rule_program()?.clone();
        let changes = part_changes(&self.document.current(), commands)?;
        self.publish_part_changes(&program, &changes)
    }

    /// Writes `changes` into `program` and publishes it. `None` when a change
    /// names something that is not a part the program makes.
    pub(crate) fn publish_part_changes(
        &mut self,
        program: &RuleProgramSource,
        changes: &[(String, PartChange)],
    ) -> Option<Result<(), Rejection>> {
        // A finish waits for its exact solid and is then confirmed again.
        let calculated = (self.exact.confirmed_plan.take())
            .filter(|planned| !changes.is_empty() && planned.changes == changes);
        let planned = match calculated {
            Some(planned) => Ok(planned),
            None => {
                let current = self.program_evaluations.kept(program);
                rewrite_parts(program, current.as_deref(), changes)
                    .map_err(|refusal| self.program_refusal(refusal))
                    .transpose()?
                    .and_then(|rewritten| self.plan_rewritten(rewritten, current))
                    .map(|planned| PlannedProgramEdit {
                        changes: changes.to_vec(),
                        ..planned
                    })
            }
        };
        let finished = changes
            .iter()
            .find(|(_, change)| {
                matches!(change, PartChange::Finish { .. } | PartChange::Shell { .. })
            })
            .map(|(part, _)| part.as_str());
        // A part finished by the edit is built by the exact worker first, so a
        // radius or walls that do not fit change nothing.
        let checked = planned.and_then(|planned| match finished {
            Some(part) => self.check_program_part(planned, part),
            None => Ok(planned),
        });
        Some(checked.and_then(|planned| self.publish_planned(planned, Vec::new())))
    }

    /// Plans `rewritten` over the document's program, whose evaluation the caller
    /// passes as `current` when it holds it: the edit evaluates neither program again.
    fn plan_rewritten(
        &self,
        rewritten: RewrittenProgram,
        current: Option<Arc<Evaluated>>,
    ) -> Result<PlannedProgramEdit, Rejection> {
        let RewrittenProgram { source, evaluated } = rewritten;
        let plan = ketchup_application::plan_rule_program_from(
            &self.document,
            &source,
            evaluated,
            current.as_deref(),
        )
        .map_err(|error| self.program_refusal(error.rejection()))?;
        Ok(PlannedProgramEdit {
            changes: Vec::new(),
            source,
            plan,
        })
    }

    /// Publishes `rewritten`; see [`Self::plan_rewritten`].
    pub(crate) fn publish_rewritten(
        &mut self,
        rewritten: RewrittenProgram,
        current: Option<Arc<Evaluated>>,
    ) -> Result<(), Rejection> {
        let planned = self.plan_rewritten(rewritten, current)?;
        self.publish_planned(planned, Vec::new())
    }

    /// Publishes a planned program edit, which uses up the drawn shapes `consumed`.
    pub(crate) fn publish_planned(
        &mut self,
        planned: PlannedProgramEdit,
        consumed: Vec<CanonicalCommand>,
    ) -> Result<(), Rejection> {
        self.publish_program_plan(planned.source, false, consumed, planned.plan)
            .map(|_| ())
            .map_err(|error| self.program_refusal(error.rejection()))
    }

    /// `None` when no program owns the document or the edit moves something
    /// that is not a part the program makes: the caller commits the edit as
    /// it is. With `replace_last` the edit takes the place of the last one
    /// (a typed value correcting a move just made) instead of adding to it.
    pub(crate) fn program_transform(
        &mut self,
        target: &TransformTarget,
        world_edit: Transform,
        replace_last: bool,
    ) -> Option<Result<(), Rejection>> {
        self.document.current_rule_program()?;
        let snapshot = self.document.current();
        let parts = program_part_names(&snapshot, target);
        if replace_last && !self.mutate_history_with_work_recovery(DocumentStore::undo) {
            return Some(Err(Rejection::new(
                "program.transform_correction",
                RejectionPhase::Planning,
            )
            .reason("the edit to correct is no longer the last one")));
        }
        let mut current = None;
        let rewritten = self
            .document
            .current_rule_program()
            .ok_or_else(|| {
                Rejection::new("program.transform_correction", RejectionPhase::Planning)
                    .reason("the program did not own the document before the edit to correct")
            })
            .and_then(|program| {
                current = self.program_evaluations.kept(program);
                rewrite_parts(
                    program,
                    current.as_deref(),
                    &transformed(&parts, world_edit),
                )
            });
        let result = match rewritten {
            Ok(Some(rewritten)) => self.publish_rewritten(rewritten, current),
            // Not parts the program makes: the edit is committed as it is.
            Ok(None) if !replace_last => return None,
            Ok(None) => Err(Rejection::new(
                "program.transform_correction",
                RejectionPhase::Planning,
            )
            .reason("the edit to correct was not written into the program")),
            Err(rejection) => Err(self.program_refusal(rejection)),
        };
        if result.is_err() && replace_last {
            self.mutate_history_with_work_recovery(DocumentStore::redo);
        }
        Some(result)
    }

    /// Writes the move of each object set into the program as one edit. `None` as
    /// [`Self::program_transform`] says it.
    pub(crate) fn program_moves(
        &mut self,
        moves: &[(ObjectSet, Transform)],
    ) -> Option<Result<(), Rejection>> {
        let program = self.document.current_rule_program()?.clone();
        let snapshot = self.document.current();
        let mut changes = Vec::new();
        for (objects, world_edit) in moves {
            let parts = program_part_names(&snapshot, &TransformTarget::Objects(objects.clone()));
            changes.extend(transformed(&parts, *world_edit));
        }
        self.publish_part_changes(&program, &changes)
    }

    /// The document's program with every typed operation of `program`
    /// written into it, as the window writes a move, turn, delete, colour or
    /// mirror. `None` when no program owns the document, `program` does
    /// anything else, or it changes something that is not a part the program
    /// makes.
    pub(crate) fn program_edit_source(
        &self,
        program: &AssistantCadEditProgram,
    ) -> Option<Result<WrittenProgram, Rejection>> {
        let mut source = self.document.current_rule_program()?.clone();
        if program.operations.is_empty() {
            return None;
        }
        let mut current = self.program_evaluations.kept(&source);
        let snapshot = self.document.current();
        let mut hidden = BTreeSet::new();
        for operation in &program.operations {
            let rewritten = match operation {
                AssistantCadEditOperation::Transform {
                    translation_mm,
                    rotation,
                    ..
                } => {
                    let batch = match self.plan_one(operation) {
                        Ok(batch) => batch,
                        Err(rejection) => return Some(Err(rejection)),
                    };
                    let moved = batch
                        .commands()
                        .iter()
                        .filter_map(|command| match command {
                            CanonicalCommand::SetOccurrenceTransform { id, .. } => {
                                Some(InstancePath::root(*id))
                            }
                            _ => None,
                        })
                        .collect();
                    let moved = ObjectSet {
                        groups: BTreeSet::new(),
                        occurrences: moved,
                    };
                    let parts = program_part_names(&snapshot, &TransformTarget::Objects(moved));
                    world_motion(*translation_mm, rotation.as_ref())
                        .map_err(|error| failed("program.transform", error))
                        .and_then(|world_edit| {
                            rewrite_parts(
                                &source,
                                current.as_deref(),
                                &transformed(&parts, world_edit),
                            )
                        })
                }
                AssistantCadEditOperation::Delete {
                    selector: selector @ AssistantCadEntitySelector::Roots { group_ids, .. },
                    ..
                } if !group_ids.is_empty() => {
                    if let Err(rejection) = self.plan_one(operation) {
                        return Some(Err(rejection));
                    }
                    let roots = named_roots(selector)?;
                    Ok(without_groups(
                        &source,
                        current.as_deref(),
                        &snapshot,
                        roots,
                    ))
                }
                AssistantCadEditOperation::Delete { .. }
                | AssistantCadEditOperation::SetColor { .. }
                | AssistantCadEditOperation::SetFeatureParameter { .. } => {
                    let batch = match self.plan_one(operation) {
                        Ok(batch) => batch,
                        Err(rejection) => return Some(Err(rejection)),
                    };
                    let changes = part_changes(&snapshot, batch.commands())?;
                    rewrite_parts(&source, current.as_deref(), &changes)
                }
                AssistantCadEditOperation::Mirror {
                    selector,
                    plane_origin_mm,
                    plane_normal,
                } => {
                    let plane = MirrorPlane {
                        point: *plane_origin_mm,
                        normal: *plane_normal,
                    };
                    mirror_in_program(
                        &source,
                        current.as_deref(),
                        &snapshot,
                        named_roots(selector)?,
                        plane,
                    )
                    .map(|mirrored| {
                        mirrored.map(|mirrored| {
                            hidden.extend(mirrored.hidden);
                            mirrored.program
                        })
                    })
                }
                _ => return None,
            };
            match rewritten {
                Ok(Some(rewritten)) => {
                    source = rewritten.source;
                    current = Some(Arc::new(rewritten.evaluated));
                }
                // Not parts the program makes: the edit is planned as it is.
                Ok(None) => return None,
                Err(rejection) => return Some(Err(rejection)),
            }
        }
        Some(Ok(WrittenProgram { source, hidden }))
    }

    /// The canonical edit of one typed operation: the planner resolves its
    /// selector exactly as for a detached edit.
    fn plan_one(&self, operation: &AssistantCadEditOperation) -> Result<CommandBatch, Rejection> {
        self.plan_assistant_cad_edit_program(&AssistantCadEditProgram {
            operations: vec![operation.clone()],
        })
        .map_err(|diagnostic| Rejection::from(*diagnostic))
    }

    /// The canonical edit that brings the document to what `written` makes, for a
    /// caller that commits it and binds the source in the same step.
    pub(crate) fn program_source_proposal(
        &self,
        written: &WrittenProgram,
    ) -> Result<Proposal, Rejection> {
        let plan = ketchup_application::plan_rule_program(&self.document, &written.source)
            .map_err(|error| error.rejection())?;
        let ketchup_application::RuleProgramChange::Incremental(batch) = plan.change else {
            return Err(Rejection::new("program.apply", RejectionPhase::Planning)
                .reason("the program edit does not change the model in place"));
        };
        let mut commands = batch.commands().to_vec();
        for command in &mut commands {
            if let CanonicalCommand::CreateOccurrence { name, visible, .. } = command {
                *visible &= !written.hidden.contains(name.as_str());
            }
        }
        let batch = CommandBatch::new(commands);
        self.document
            .prepare_proposal_with_context(batch, ProposalContext::rule_program())
            .map_err(|error| failed("program.apply", error))
    }
}

/// The parts and groups `selector` names by ID.
pub(crate) fn named_roots(selector: &AssistantCadEntitySelector) -> Option<CopyRoots> {
    let (parts, groups) = match selector {
        AssistantCadEntitySelector::Occurrences { occurrence_ids } => (occurrence_ids, &[][..]),
        AssistantCadEntitySelector::Roots {
            occurrence_ids,
            group_ids,
        } => (occurrence_ids, &group_ids[..]),
        AssistantCadEntitySelector::CurrentSelection {} => return None,
    };
    Some(CopyRoots {
        parts: parts.iter().copied().map(OccurrenceId).collect(),
        groups: groups.iter().copied().map(GroupId).collect(),
    })
}

/// `source` without `roots` and everything in them. `None` when no whole group is among them
/// or the program cannot lose them alone, which the log explains.
fn without_groups(
    source: &RuleProgramSource,
    current: Option<&Evaluated>,
    snapshot: &Snapshot,
    roots: CopyRoots,
) -> Option<RewrittenProgram> {
    if roots.groups.is_empty() {
        return None;
    }
    delete_in_program(source, current, snapshot, roots)
        .inspect_err(|refusal| {
            ketchup_rejection::log!("The program does not lose the deleted groups: {refusal}");
        })
        .ok()
}

/// The part changes `commands` make, when each deletes, recolours or renames
/// a part of the document, or sets a value of its feature, by its program name
/// at that point of the batch: after an earlier rename, its new name.
fn part_changes(
    snapshot: &Snapshot,
    commands: &[CanonicalCommand],
) -> Option<Vec<(String, PartChange)>> {
    let mut renamed = BTreeMap::<String, String>::new();
    commands
        .iter()
        .map(|command| {
            let (id, change) = match command {
                CanonicalCommand::DeleteOccurrence { id } => (*id, PartChange::Delete),
                CanonicalCommand::SetOccurrenceColor { id, color } => {
                    (*id, PartChange::Color(*color))
                }
                CanonicalCommand::RenameEntity { id, name } => {
                    (*id, PartChange::Rename(name.clone()))
                }
                CanonicalCommand::SetFeatureParameter { target, dimension } => {
                    // The one part whose definition holds the feature.
                    let mut owners = snapshot.occurrences().filter(|occurrence| {
                        snapshot
                            .definition(occurrence.definition_id())
                            .is_some_and(|made| made.feature_ids().contains(&target.feature_id))
                    });
                    let (Some(owner), None) = (owners.next(), owners.next()) else {
                        return None;
                    };
                    let change = PartChange::Parameter {
                        feature: snapshot.feature(target.feature_id)?.name().to_owned(),
                        path: target.path.as_str().to_owned(),
                        value: dimension.millimetres(),
                    };
                    (owner.id(), change)
                }
                _ => return None,
            };
            let document_name =
                ketchup_application::rule_program_part_name(snapshot, &InstancePath::root(id))?;
            let name = renamed
                .get(&document_name)
                .cloned()
                .unwrap_or_else(|| document_name.clone());
            if let PartChange::Rename(new) = &change {
                renamed.insert(document_name, new.clone());
            }
            Some((name, change))
        })
        .collect()
}

fn rewrite_parts(
    source: &RuleProgramSource,
    current: Option<&Evaluated>,
    changes: &[(String, PartChange)],
) -> Result<Option<RewrittenProgram>, Rejection> {
    ketchup_application::rewrite_rule_program_parts_from(source, current, changes)
        .map_err(|error| error.rejection())
}

fn transformed(parts: &[String], world_edit: Transform) -> Vec<(String, PartChange)> {
    let change = PartChange::Transform(world_edit);
    parts
        .iter()
        .map(|name| (name.clone(), change.clone()))
        .collect()
}

/// The world motion of a typed transform: the shift first, then the turn.
fn world_motion(
    translation_mm: [f64; 3],
    rotation: Option<&AssistantCadRotation>,
) -> Result<Transform, CanonicalError> {
    let [x, y, z] = translation_mm;
    let shift = Transform::from_translation(x, y, z)?;
    let Some(rotation) = rotation else {
        return Ok(shift);
    };
    let [px, py, pz] = rotation.pivot_mm;
    let [ax, ay, az] = rotation.axis;
    let turn = ketchup_application::transforms::world_axis_rotation_transform(
        Vec3::new(px, py, pz),
        Vec3::new(ax, ay, az),
        rotation.angle_degrees,
    )?;
    Ok(turn.compose(shift))
}

/// The program names of the parts a transform moves, in scene order.
fn program_part_names(snapshot: &Snapshot, target: &TransformTarget) -> Vec<String> {
    let mut names = Vec::new();
    for item in snapshot.scene_query() {
        let moved = match target {
            TransformTarget::Objects(objects) => objects.holds(snapshot, &item.instance_path),
            TransformTarget::Underlay(_) => false,
        };
        if moved
            && let Some(name) =
                ketchup_application::rule_program_part_name(snapshot, &item.instance_path)
            && !names.contains(&name)
        {
            names.push(name);
        }
    }
    names
}

#[cfg(test)]
#[path = "program_transform_tests.rs"]
mod tests;
