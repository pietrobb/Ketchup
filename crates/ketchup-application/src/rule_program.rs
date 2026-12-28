use crate::{DocumentSession, SessionError};
use ketchup_geometry::sketch::{PadOperation, PadSpec};
use ketchup_model::document::{
    CanonicalCommand, CommandBatch, DefinitionId, Dimension, DocumentStore, EdgeFinishKind,
    FeatureKind, FeatureParameterTarget, OccurrenceId, ParameterValueType, RuleProgramSource,
    Snapshot, Transform,
};
use ketchup_program::model::ProgramOperation;
use ketchup_program::{ProgramFeatureKind, ProgramModel, ProgramParameterValueType, Report};
use ketchup_rejection::{Rejection, RejectionPhase};

#[derive(Debug)]
pub enum RuleProgramApplyError {
    Program {
        code: String,
        message: String,
        /// Where in the user's program it failed, when known.
        location: Option<Box<ketchup_program::ErrorLocation>>,
    },
    Rejected(Box<Rejection>),
    IncrementalUnsupported,
    ReplacementConfirmationRequired,
    UnsavedChanges,
    Session(SessionError),
}

impl std::fmt::Display for RuleProgramApplyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Program { message, .. } => f.write_str(message),
            Self::Rejected(rejection) => rejection.fmt(f),
            Self::IncrementalUnsupported => f.write_str(
                "this change cannot yet update the existing program model; the document and undo history were not replaced",
            ),
            Self::ReplacementConfirmationRequired => f.write_str(
                "the existing document is not owned by this program; replacing it needs explicit confirmation",
            ),
            Self::UnsavedChanges => f.write_str(
                "replacing the document would lose unsaved changes",
            ),
            Self::Session(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for RuleProgramApplyError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Rejected(rejection) => Some(rejection.as_ref()),
            Self::Session(error) => Some(error),
            _ => None,
        }
    }
}

impl RuleProgramApplyError {
    /// The code of the failure: the program's own for a refusal of the
    /// program or of a change written into it.
    #[must_use]
    pub fn code(&self) -> &str {
        match self {
            Self::Program { code, .. } => code,
            Self::Rejected(rejection) => rejection.code(),
            Self::IncrementalUnsupported => "incremental_unsupported",
            Self::ReplacementConfirmationRequired => "not_program_document",
            Self::UnsavedChanges => "unsaved_changes",
            Self::Session(_) => "not_published",
        }
    }

    /// The shared rejection (AGENTS.md §2): the code stays, the line of the
    /// program to change is the target and the fix comes from the catalog
    /// ([`crate::rejections`]); a code it lacks is fixed as a rejected program.
    #[must_use]
    pub fn rejection(&self) -> Rejection {
        if let Self::Rejected(rejection) = self {
            return rejection.as_ref().clone();
        }
        let (phase, target, fix_hint) = crate::rejections::host_rejection(self.code())
            .or_else(|| crate::rejections::host_rejection("program_rejected"))
            .map_or(
                (
                    RejectionPhase::Evaluation,
                    "program",
                    "Fix the program and apply it again.",
                ),
                |entry| (entry.phase, entry.target, entry.fix_hint),
            );
        let target = match self {
            Self::Program {
                location: Some(location),
                ..
            } => format!("program line {}", location.at.line),
            _ => target.to_owned(),
        };
        Rejection::new(self.code().to_owned(), phase)
            .target(target)
            .reason(self.to_string())
            .fix_hint(fix_hint)
    }
}

impl From<ketchup_program::ProgramError> for RuleProgramApplyError {
    fn from(error: ketchup_program::ProgramError) -> Self {
        Self::Program {
            code: error.code.to_owned(),
            message: error.message,
            location: error.location,
        }
    }
}

impl From<SessionError> for RuleProgramApplyError {
    fn from(error: SessionError) -> Self {
        Self::Session(error)
    }
}

pub struct RuleProgramApplyResult {
    pub snapshot: Snapshot,
    pub model: ProgramModel,
    pub report: Report,
    pub replaced_document: bool,
}

/// What publishing a rule program changes in a document.
#[derive(Debug)]
pub enum RuleProgramChange {
    /// The document already holds exactly this source and the contact joints it declares.
    Unchanged,
    /// Only the source changes; geometry and identities stay as they are.
    SourceOnly,
    /// Canonical edits of the affected parts only, published with the source as one Undo step.
    Incremental(CommandBatch),
    /// The document is not owned by a program; its content would be replaced.
    Replacement,
}

pub struct RuleProgramPlan {
    pub evaluated: ketchup_program::Evaluated,
    pub change: RuleProgramChange,
}

impl RuleProgramPlan {
    /// Issues, relations and bill of materials of the planned program, from a
    /// program worker, by `deadline` (started before planning, so it covers the
    /// evaluation too). On a large model this costs far more than planning, so
    /// only callers that answer with it compute it. Checks that do not finish
    /// within the worker's limits give a report that says so (review
    /// 2026-10-16 N-12): validation reports and does not block the edit.
    /// `cancel` ends the worker's checks when the request is given up.
    #[must_use]
    pub fn report(
        &self,
        deadline: crate::program_isolation::CheckDeadline,
        cancel: &ketchup_program::CancelToken,
    ) -> Report {
        crate::program_isolation::report_program(&self.evaluated, deadline, cancel)
            .unwrap_or_else(|stopped| Report::unfinished(&self.evaluated, &stopped))
    }

    /// [`Self::report`] of an edit whose exact check follows, which re-derives
    /// the issues and relations: only its collisions are listed
    /// ([`ketchup_program::report_before_exact`]), and
    /// [`crate::program_isolation::complete_pending_checks`] lists the rest
    /// when the report is published without that check.
    #[must_use]
    pub fn report_before_exact(
        &self,
        deadline: crate::program_isolation::CheckDeadline,
        cancel: &ketchup_program::CancelToken,
    ) -> Report {
        crate::program_isolation::report_program_before_exact(&self.evaluated, deadline, cancel)
            .unwrap_or_else(|stopped| Report::unfinished(&self.evaluated, &stopped))
    }
}

/// Plans how `source` updates `document`. This is the one reconciliation path shared by the
/// headless session and the GUI window.
///
/// # Errors
/// Returns the program error, or `IncrementalUnsupported` when the existing program model
/// cannot be updated in place.
pub fn plan_rule_program(
    document: &DocumentStore,
    source: &RuleProgramSource,
) -> Result<RuleProgramPlan, RuleProgramApplyError> {
    // The caller waits for the plan on its own thread; no one else can end it.
    plan_rule_program_cancellable(document, source, &ketchup_program::CancelToken::default())
}

/// [`plan_rule_program`] that a request's `cancel` ends: its evaluations in
/// the program worker stop at their next statement check, so a request given
/// up does not hold the worker for the rest of its time (review 2026-11-02
/// MCP-101).
///
/// # Errors
/// As [`plan_rule_program`], or `cancelled`.
pub fn plan_rule_program_cancellable(
    document: &DocumentStore,
    source: &RuleProgramSource,
    cancel: &ketchup_program::CancelToken,
) -> Result<RuleProgramPlan, RuleProgramApplyError> {
    plan_rule_program_by(
        document,
        source,
        crate::program_isolation::CheckDeadline::start(),
        cancel,
    )
}

/// [`plan_rule_program_cancellable`] whose evaluations end by `deadline`, the
/// one the checks of the plan share.
///
/// # Errors
/// As [`plan_rule_program_cancellable`].
pub fn plan_rule_program_by(
    document: &DocumentStore,
    source: &RuleProgramSource,
    deadline: crate::program_isolation::CheckDeadline,
    cancel: &ketchup_program::CancelToken,
) -> Result<RuleProgramPlan, RuleProgramApplyError> {
    plan_rule_program_reading(
        document,
        source,
        &mut crate::program_imports::NoFiles,
        deadline,
        cancel,
    )
}

/// [`plan_rule_program_by`] whose parts read from STEP files are read by
/// `files`, the host that has the folder of the program's file.
///
/// # Errors
/// As [`plan_rule_program_by`], or a file could not be read.
pub fn plan_rule_program_reading(
    document: &DocumentStore,
    source: &RuleProgramSource,
    files: &mut dyn crate::program_imports::ImportFiles,
    deadline: crate::program_isolation::CheckDeadline,
    cancel: &ketchup_program::CancelToken,
) -> Result<RuleProgramPlan, RuleProgramApplyError> {
    let evaluated = evaluate_by(source, deadline, cancel)?;
    plan_evaluated(document, source, evaluated, None, files, deadline, cancel)
}

/// [`plan_rule_program`] of `source` the caller already evaluated as
/// `evaluated`, with `current` the evaluation of the document's program when
/// the caller holds it: a window edit of a large program then evaluates it once.
///
/// # Errors
/// As [`plan_rule_program`].
pub fn plan_rule_program_from(
    document: &DocumentStore,
    source: &RuleProgramSource,
    evaluated: ketchup_program::Evaluated,
    current: Option<&ketchup_program::Evaluated>,
) -> Result<RuleProgramPlan, RuleProgramApplyError> {
    plan_evaluated(
        document,
        source,
        evaluated,
        current,
        &mut crate::program_imports::NoFiles,
        crate::program_isolation::CheckDeadline::start(),
        // A window edit, waited for on the window's thread.
        &ketchup_program::CancelToken::default(),
    )
}

fn plan_evaluated(
    document: &DocumentStore,
    source: &RuleProgramSource,
    mut evaluated: ketchup_program::Evaluated,
    current_evaluated: Option<&ketchup_program::Evaluated>,
    files: &mut dyn crate::program_imports::ImportFiles,
    deadline: crate::program_isolation::CheckDeadline,
    cancel: &ketchup_program::CancelToken,
) -> Result<RuleProgramPlan, RuleProgramApplyError> {
    // Each step after the evaluation stops when the request is given up, as the
    // evaluation does (R1126ac P3).
    let step = || stop_planning_if(cancel.is_cancelled());
    read_evaluated(&mut evaluated, &document.current(), files)?;
    step()?;
    let change = match document.current_rule_program() {
        // The same program only reads its contact joints again (GRAV-1): one stored
        // before a joint knew whether it fastens is published anew, nothing else.
        Some(current) if current == source => {
            match crate::rule_support::refreshed_joints(document, evaluated.reference_model()) {
                Some(joints) => RuleProgramChange::Incremental(CommandBatch::new(vec![joints])),
                None => RuleProgramChange::Unchanged,
            }
        }
        Some(current) => {
            let mut old = match current_evaluated {
                Some(old) => std::borrow::Cow::Borrowed(old),
                None => std::borrow::Cow::Owned(evaluate_by(current, deadline, cancel)?),
            };
            // What the program placed is what the document holds.
            let model = old.reference_model();
            if model
                .parts
                .iter()
                .chain(model.components.iter().flat_map(|c| c.parts.iter()))
                .any(|part| part.imported().is_some_and(|import| import.read.is_none()))
            {
                read_evaluated(
                    old.to_mut(),
                    &document.current(),
                    &mut crate::program_imports::NoFiles,
                )?;
            }
            let previous = document.current();
            let reference = evaluated.reference_model();
            let mut baseline = document.fork_for_planning();
            let mut commands =
                crate::rule_motion::commands(&baseline.current(), old.reference_model(), false)?;
            commands.extend(crate::rule_sheets::remove_owned(
                &previous,
                old.reference_model(),
            )?);
            if !commands.is_empty() {
                baseline
                    .apply_batch(&CommandBatch::new(commands.clone()))
                    .map_err(SessionError::Canonical)?;
            }
            step()?;
            let prepared = crate::rule_continuity::prepare(
                &baseline,
                old.reference_model().clone(),
                reference,
            )?;
            let document = &prepared.document;
            let old = &prepared.model;
            step()?;
            let batch = if old.components.is_empty() && reference.components.is_empty() {
                let batch = incremental_batch(document, old, reference)?
                    .ok_or(RuleProgramApplyError::IncrementalUnsupported)?;
                step()?;
                crate::rule_groups::reconcile(&document.current(), old, reference, batch)?
            } else {
                crate::rule_components::incremental(document, old, reference)?
            };
            step()?;
            let batch = crate::rule_support::append(document, reference, Some(old), batch)?;
            step()?;
            let batch = crate::rule_motion::append_pose(document, reference, batch)?;
            step()?;
            let batch =
                crate::rule_sheets::append(document, &previous, reference, Some(old), batch)?;
            commands.extend(prepared.commands);
            commands.extend(batch.commands().iter().cloned());
            let batch = CommandBatch::new(commands);
            if batch.commands().is_empty() {
                RuleProgramChange::SourceOnly
            } else {
                RuleProgramChange::Incremental(batch)
            }
        }
        None => RuleProgramChange::Replacement,
    };
    Ok(RuleProgramPlan { evaluated, change })
}

/// [`crate::program_imports::read_imports`] of both models of `evaluated`.
fn read_evaluated(
    evaluated: &mut ketchup_program::Evaluated,
    snapshot: &Snapshot,
    files: &mut dyn crate::program_imports::ImportFiles,
) -> Result<(), RuleProgramApplyError> {
    crate::program_imports::read_imports(&mut evaluated.model, snapshot, files)?;
    if let Some(reference) = &mut evaluated.reference_model {
        crate::program_imports::read_imports(reference, snapshot, files)?;
    }
    Ok(())
}

impl DocumentSession {
    /// Evaluates and publishes a rule program through the canonical document session.
    /// Incremental updates preserve identities; replacing an unrelated document requires
    /// explicit permission and still publishes the source and geometry atomically.
    pub fn apply_rule_program(
        &mut self,
        source: RuleProgramSource,
        allow_replacement: bool,
    ) -> Result<RuleProgramApplyResult, RuleProgramApplyError> {
        self.apply_rule_program_by(
            source,
            allow_replacement,
            crate::program_isolation::CheckDeadline::start(),
        )
    }

    /// [`Self::apply_rule_program`] whose evaluation and report end by
    /// `deadline`, so a caller that checks the result further (the exact
    /// check) keeps the whole request under one deadline.
    ///
    /// # Errors
    /// As [`Self::apply_rule_program`].
    pub fn apply_rule_program_by(
        &mut self,
        source: RuleProgramSource,
        allow_replacement: bool,
        deadline: crate::program_isolation::CheckDeadline,
    ) -> Result<RuleProgramApplyResult, RuleProgramApplyError> {
        self.apply_rule_program_reading(
            source,
            allow_replacement,
            &mut crate::program_imports::NoFiles,
            deadline,
        )
    }

    /// [`Self::apply_rule_program_by`] whose STEP files `files` reads.
    ///
    /// # Errors
    /// As [`Self::apply_rule_program`], or a file could not be read.
    pub fn apply_rule_program_reading(
        &mut self,
        source: RuleProgramSource,
        allow_replacement: bool,
        files: &mut dyn crate::program_imports::ImportFiles,
        deadline: crate::program_isolation::CheckDeadline,
    ) -> Result<RuleProgramApplyResult, RuleProgramApplyError> {
        // A session call, waited for on its caller's thread.
        let cancel = ketchup_program::CancelToken::default();
        let plan =
            plan_rule_program_reading(self.document_store(), &source, files, deadline, &cancel)?;
        let report = plan.report(deadline, &cancel);
        let RuleProgramPlan { evaluated, change } = plan;
        let snapshot = match change {
            RuleProgramChange::Unchanged => self.snapshot(),
            RuleProgramChange::SourceOnly => self.replace_rule_program_source(source)?,
            RuleProgramChange::Incremental(batch) => {
                self.apply_rule_commands_with_source(batch, source)?
            }
            RuleProgramChange::Replacement => {
                if self.snapshot().definitions().next().is_some() && !allow_replacement {
                    return Err(if self.is_modified() {
                        RuleProgramApplyError::UnsavedChanges
                    } else {
                        RuleProgramApplyError::ReplacementConfirmationRequired
                    });
                }
                let snapshot = self.replace_with_rule_model(evaluated.reference_model(), source)?;
                return Ok(RuleProgramApplyResult {
                    snapshot,
                    model: evaluated.model,
                    report,
                    replaced_document: true,
                });
            }
        };
        Ok(RuleProgramApplyResult {
            snapshot,
            model: evaluated.model,
            report,
            replaced_document: false,
        })
    }
}

/// Commands that turn the document of `old` into the document of `new`, or `None` when the
/// document cannot be updated in place. Program joints are not stored in the document (their
/// holes belong to the parts), so they never block an update.
fn incremental_batch(
    document: &DocumentStore,
    old: &ProgramModel,
    new: &ProgramModel,
) -> Result<Option<CommandBatch>, RuleProgramApplyError> {
    let snapshot = document.current();
    // A manually added part is not described by the program; do not guess its fate.
    // A shape only drawn (a profile without a solid) is left as it is.
    let drawing_only = |definition_id| {
        snapshot
            .definition(definition_id)
            .is_some_and(|definition| {
                definition.feature_ids().iter().all(|id| {
                    snapshot.feature(*id).is_some_and(|feature| {
                        matches!(feature.kind(), FeatureKind::Profile { .. })
                    })
                })
            })
    };
    if snapshot
        .occurrences()
        .filter(|occurrence| {
            old.parts.iter().any(|p| p.name == occurrence.name())
                || !drawing_only(occurrence.definition_id())
        })
        .count()
        != old.parts.len()
    {
        return Ok(None);
    }
    incremental_parts(document, old, new)
}

pub(crate) fn incremental_parts(
    document: &DocumentStore,
    old: &ProgramModel,
    new: &ProgramModel,
) -> Result<Option<CommandBatch>, RuleProgramApplyError> {
    let snapshot = document.current();
    let mut removals = Vec::new();
    append_removed_parts(&snapshot, old, new, &mut removals)?;
    let added = added_parts(old, new);
    let new_parts = new.parts_by_name();
    if old.parts.iter().all(|before| {
        new_parts
            .get(before.name.as_str())
            .is_none_or(|after| program_feature_references_match(before, after))
    }) && let Some(mut commands) = feature_level_changes(&snapshot, old, new)
    {
        commands.extend(removals);
        let additions = crate::planner::plan_rule_part_batch(document, &added)
            .map_err(SessionError::Planning)?;
        commands.extend(additions.commands().iter().cloned());
        return Ok(Some(CommandBatch::new(commands)));
    }
    let Some(replacements) = part_replacements(&snapshot, old, new) else {
        return Ok(None);
    };
    replacement_batch(document, &snapshot, &replacements, &added, removals).map(Some)
}

/// Parameter edits of parts whose feature trees keep their shape.
fn feature_level_changes(
    snapshot: &Snapshot,
    old: &ProgramModel,
    new: &ProgramModel,
) -> Option<Vec<CanonicalCommand>> {
    let mut commands = Vec::new();
    let new_parts = new.parts_by_name();
    // By name, the first of a name as a scan finds it.
    let mut occurrences = std::collections::BTreeMap::new();
    for occurrence in snapshot.occurrences() {
        occurrences.entry(occurrence.name()).or_insert(occurrence);
    }
    for before in &old.parts {
        let Some(&after) = new_parts.get(before.name.as_str()) else {
            continue;
        };
        // A part the program makes as before needs no command; in a large
        // program that is nearly every part of an edit.
        if after == before {
            let occurrence = occurrences.get(before.name.as_str())?;
            if occurrence.transform() != Transform::from_matrix(before.transform_matrix()).ok()? {
                return None;
            }
            continue;
        }
        let mut comparable = after.clone();
        comparable.at_mm = before.at_mm;
        comparable.grounded = before.grounded;
        comparable.color = before.color;
        comparable.material = before.material.clone();
        comparable.attributes = before.attributes.clone();
        comparable.tags = before.tags.clone();
        comparable.rotation = before.rotation;
        comparable.size_mm = before.size_mm;
        comparable.body = before.body.clone();
        comparable.operations = before.operations.clone();
        comparable.features = before.features.clone();
        // Tools are placed in the part's frame, so moving a part with booleans rebuilds it.
        if &comparable != before
            || !after.booleans_shape_like(before)
            || (after.booleans().next().is_some()
                && before.transform_matrix() != after.transform_matrix())
        {
            return None;
        }
        let occurrence = occurrences.get(before.name.as_str())?;
        if occurrence.transform() != Transform::from_matrix(before.transform_matrix()).ok()? {
            return None;
        }
        commands.extend(program_feature_commands(
            snapshot,
            occurrence.definition_id(),
            before,
            after,
        )?);
        if before.transform_matrix() != after.transform_matrix() {
            let transform = Transform::from_matrix(after.transform_matrix()).ok()?;
            commands.push(CanonicalCommand::SetOccurrenceTransform {
                id: occurrence.id(),
                transform,
            });
        }
    }
    Some(commands)
}

/// Parts that must be rebuilt, each keeping its occurrence identity.
fn part_replacements(
    snapshot: &Snapshot,
    old: &ProgramModel,
    new: &ProgramModel,
) -> Option<Vec<(OccurrenceId, ketchup_program::model::Part)>> {
    let mut replacements = Vec::new();
    let new_parts = new.parts_by_name();
    for before in &old.parts {
        let Some(&after) = new_parts.get(before.name.as_str()) else {
            continue;
        };
        let mut comparable = after.clone();
        comparable.at_mm = before.at_mm;
        comparable.grounded = before.grounded;
        comparable.color = before.color;
        comparable.material = before.material.clone();
        comparable.attributes = before.attributes.clone();
        comparable.tags = before.tags.clone();
        comparable.rotation = before.rotation;
        comparable.size_mm = before.size_mm;
        comparable.operations = before.operations.clone();
        comparable.body = before.body.clone();
        comparable.features = before.features.clone();
        if comparable != *before {
            return None;
        }
        let occurrence = snapshot.occurrences().find(|o| o.name() == before.name)?;
        if occurrence.transform() != Transform::from_matrix(before.transform_matrix()).ok()? {
            return None;
        }
        if before != after {
            replacements.push((occurrence.id(), after.clone()));
        }
    }
    Some(replacements)
}

/// Rebuilds `replacements` under their existing occurrence IDs and adds `added` parts.
fn replacement_batch(
    document: &DocumentStore,
    snapshot: &Snapshot,
    replacements: &[(OccurrenceId, ketchup_program::model::Part)],
    added: &[ketchup_program::model::Part],
    other_commands: Vec<CanonicalCommand>,
) -> Result<CommandBatch, RuleProgramApplyError> {
    let parts = replacements
        .iter()
        .map(|(_, part)| part.clone())
        .chain(added.iter().cloned())
        .collect::<Vec<_>>();
    let additions =
        crate::planner::plan_rule_part_batch(document, &parts).map_err(SessionError::Planning)?;
    // By the part's name: the planner places some kinds of body after others.
    let definitions = additions
        .commands()
        .iter()
        .filter_map(|command| match command {
            CanonicalCommand::CreateDefinition { id, name } => Some((name.as_str(), *id)),
            _ => None,
        })
        .collect::<std::collections::BTreeMap<_, _>>();
    let temporary_occurrences = additions
        .commands()
        .iter()
        .filter_map(|command| match command {
            CanonicalCommand::CreateOccurrence {
                id,
                definition_id,
                transform,
                ..
            } => Some((*definition_id, (*id, *transform))),
            _ => None,
        })
        .collect::<std::collections::BTreeMap<_, _>>();
    let mut commands = additions.commands().to_vec();
    for (old_id, part) in replacements {
        let definition_id = *definitions
            .get(part.name.as_str())
            .ok_or(RuleProgramApplyError::IncrementalUnsupported)?;
        let (temporary_id, transform) = *temporary_occurrences
            .get(&definition_id)
            .ok_or(RuleProgramApplyError::IncrementalUnsupported)?;
        commands.push(CanonicalCommand::SetOccurrenceTransform {
            id: *old_id,
            transform,
        });
        let old = snapshot
            .occurrence(*old_id)
            .ok_or(RuleProgramApplyError::IncrementalUnsupported)?;
        if snapshot
            .occurrences()
            .filter(|item| item.definition_id() == old.definition_id())
            .count()
            != 1
        {
            return Err(RuleProgramApplyError::IncrementalUnsupported);
        }
        commands.push(CanonicalCommand::DeleteOccurrence { id: temporary_id });
        commands.push(CanonicalCommand::RepointOccurrence {
            id: *old_id,
            definition_id,
        });
        commands.push(CanonicalCommand::DeleteDefinition {
            id: old.definition_id(),
        });
    }
    commands.extend(other_commands);
    Ok(CommandBatch::new(commands))
}

/// The code of a plan stopped between its steps, as of an evaluation stopped
/// between its statements.
pub(crate) const PLANNING_CANCELLED: &str = "cancelled";

/// Ends a plan whose request was given up (`stopped`) before its next step.
pub(crate) fn stop_planning_if(stopped: bool) -> Result<(), RuleProgramApplyError> {
    if stopped {
        return Err(planning_cancelled());
    }
    Ok(())
}

pub(crate) fn planning_cancelled() -> RuleProgramApplyError {
    RuleProgramApplyError::Program {
        code: PLANNING_CANCELLED.to_owned(),
        message: "program planning cancelled: the request was given up".to_owned(),
        location: None,
    }
}

pub(crate) fn evaluate(
    source: &RuleProgramSource,
) -> Result<ketchup_program::Evaluated, RuleProgramApplyError> {
    evaluate_by(
        source,
        crate::program_isolation::CheckDeadline::start(),
        // Window edits of program parts, waited for on the window's thread.
        &ketchup_program::CancelToken::default(),
    )
}

#[cfg(test)]
thread_local! {
    /// How many times a program was evaluated on this thread, for tests of
    /// its cost.
    pub(crate) static EVALUATIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn evaluate_by(
    source: &RuleProgramSource,
    deadline: crate::program_isolation::CheckDeadline,
    cancel: &ketchup_program::CancelToken,
) -> Result<ketchup_program::Evaluated, RuleProgramApplyError> {
    #[cfg(test)]
    EVALUATIONS.set(EVALUATIONS.get() + 1);
    crate::program_isolation::evaluate_program_by(
        &source.file_name,
        &source.source,
        &source.overrides,
        deadline,
        cancel,
    )
    .map_err(RuleProgramApplyError::from)
}

fn append_removed_parts(
    snapshot: &Snapshot,
    before: &ProgramModel,
    after: &ProgramModel,
    commands: &mut Vec<CanonicalCommand>,
) -> Result<(), RuleProgramApplyError> {
    let after_parts = after.parts_by_name();
    for removed in before
        .parts
        .iter()
        .filter(|part| !after_parts.contains_key(part.name.as_str()))
    {
        let occurrence = snapshot
            .occurrences()
            .find(|item| item.name() == removed.name)
            .ok_or(RuleProgramApplyError::IncrementalUnsupported)?;
        commands.push(CanonicalCommand::DeleteOccurrence {
            id: occurrence.id(),
        });
        commands.push(CanonicalCommand::DeleteDefinition {
            id: occurrence.definition_id(),
        });
    }
    Ok(())
}

fn added_parts(before: &ProgramModel, after: &ProgramModel) -> Vec<ketchup_program::model::Part> {
    let before_parts = before.parts_by_name();
    after
        .parts
        .iter()
        .filter(|part| !before_parts.contains_key(part.name.as_str()))
        .cloned()
        .collect()
}

pub(crate) fn program_feature_references_match(
    before: &ketchup_program::model::Part,
    after: &ketchup_program::model::Part,
) -> bool {
    // Names plus line/arc and arc direction: points and centres can change
    // through parameters, the segment kind cannot.
    fn segment_names(
        segments: &[ketchup_program::model::ProgramProfileSegment],
    ) -> Vec<(&str, Option<bool>)> {
        segments
            .iter()
            .map(|segment| (segment.name.as_str(), segment.arc.map(|arc| arc.clockwise)))
            .collect()
    }
    let body_matches = match (&before.body, &after.body) {
        (
            ketchup_program::model::ProgramPartBody::Extrusion {
                segments: left,
                caps: left_caps,
                ..
            },
            ketchup_program::model::ProgramPartBody::Extrusion {
                segments: right,
                caps: right_caps,
                ..
            },
        ) => {
            // A cuboid is a panel in the document (`ketchup_program::cad`).
            left_caps == right_caps
                && before.body.cuboid_size().is_some() == after.body.cuboid_size().is_some()
                && segment_names(left) == segment_names(right)
        }
        (
            ketchup_program::model::ProgramPartBody::Revolve { segments: left, .. },
            ketchup_program::model::ProgramPartBody::Revolve {
                segments: right, ..
            },
        ) => segment_names(left) == segment_names(right),
        // Swept and lofted bodies have no editable parameters: equal or rebuilt.
        (
            ketchup_program::model::ProgramPartBody::Profile { .. }
            | ketchup_program::model::ProgramPartBody::Sweep { .. }
            | ketchup_program::model::ProgramPartBody::Loft { .. }
            | ketchup_program::model::ProgramPartBody::Imported(_),
            _,
        ) => before.body == after.body,
        _ => false,
    };
    // Same operations in the same order, naming the same faces; only numbers may differ.
    let same_operation = |left: &ProgramOperation, right: &ProgramOperation| match (left, right) {
        (ProgramOperation::Cut(left), ProgramOperation::Cut(right)) => {
            left.name == right.name
                && left.depth_mm.is_some() == right.depth_mm.is_some()
                && segment_names(&left.segments) == segment_names(&right.segments)
        }
        (ProgramOperation::Finish(left), ProgramOperation::Finish(right)) => {
            left.name == right.name && left.kind == right.kind && left.edges == right.edges
        }
        (ProgramOperation::FaceOffset(left), ProgramOperation::FaceOffset(right)) => {
            left.name == right.name && left.face == right.face
        }
        (ProgramOperation::Boolean(left), ProgramOperation::Boolean(right)) => {
            left.shapes_like(right)
        }
        (ProgramOperation::Mirror(left), ProgramOperation::Mirror(right)) => left == right,
        (ProgramOperation::Shell(left), ProgramOperation::Shell(right)) => left == right,
        (ProgramOperation::Hole(left), ProgramOperation::Hole(right)) => {
            left.id == right.id && left.face == right.face
        }
        (ProgramOperation::Pocket(left), ProgramOperation::Pocket(right)) => {
            left.id == right.id && left.face == right.face
        }
        _ => false,
    };
    // The holes and pockets a panel drills itself are its features, found by
    // id whatever order the program writes them in; they remove material
    // independently of one another.
    let (drilled_before, drilled_after) = (before.panel_machining(), after.panel_machining());
    let panel_machining = |part: &ketchup_program::model::Part, drilled: usize| {
        let mut run = part.operations[..drilled]
            .iter()
            .filter_map(|operation| match operation {
                ProgramOperation::Hole(hole) => Some(("hole", hole.id.clone(), hole.face.clone())),
                ProgramOperation::Pocket(pocket) => {
                    Some(("pocket", pocket.id.clone(), pocket.face.clone()))
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        run.sort_unstable();
        run
    };
    body_matches
        && panel_machining(before, drilled_before) == panel_machining(after, drilled_after)
        && before.operations.len() == after.operations.len()
        && before.operations[drilled_before..]
            .iter()
            .zip(&after.operations[drilled_after..])
            .all(|(left, right)| same_operation(left, right))
}

pub(crate) fn program_feature_commands(
    snapshot: &Snapshot,
    definition_id: DefinitionId,
    before: &ketchup_program::model::Part,
    after: &ketchup_program::model::Part,
) -> Option<Vec<CanonicalCommand>> {
    // Only what is said of the part, or of what was cut from it or joined to it, changed.
    if before.solid_shapes_like(after) {
        return Some(Vec::new());
    }
    // ThroughAll has no numeric depth parameter. Rebuild changed parts with
    // explicit through intent, including intent-only and stock thickness edits.
    if before
        .operations
        .iter()
        .chain(&after.operations)
        .any(|operation| matches!(operation, ProgramOperation::Hole(hole) if hole.through))
    {
        return None;
    }
    // A thread is recorded on the hole's cut, not in its parameters: a part
    // whose threads change is rebuilt with them.
    let threads = |part: &ketchup_program::model::Part| {
        let mut threads = part
            .holes()
            .map(|hole| {
                (
                    hole.id.clone(),
                    hole.thread.as_ref().map(|thread| thread.label()),
                )
            })
            .collect::<Vec<_>>();
        threads.sort_unstable();
        threads
    };
    if threads(before) != threads(after) {
        return None;
    }
    let definition = snapshot.definition(definition_id)?;
    let before_features = before
        .features
        .iter()
        .filter(|feature| feature.kind != ProgramFeatureKind::Transform)
        .collect::<Vec<_>>();
    let after_features = after
        .features
        .iter()
        .filter(|feature| feature.kind != ProgramFeatureKind::Transform)
        .collect::<Vec<_>>();
    if before_features.len() != after_features.len() {
        return None;
    }
    let mut commands = Vec::new();
    for old in before_features {
        let mut matching_new = after_features
            .iter()
            .filter(|new| new.name == old.name && new.kind == old.kind);
        let new = *matching_new.next()?;
        if matching_new.next().is_some() || old.parameters.len() != new.parameters.len() {
            return None;
        }
        let mut matching_ids = definition.feature_ids().iter().filter(|id| {
            snapshot
                .feature(**id)
                .is_some_and(|feature| feature.name() == old.name)
        });
        let feature_id = *matching_ids.next()?;
        if matching_ids.next().is_some()
            || !program_feature_kind_matches(old.kind, snapshot.feature(feature_id)?.kind())
        {
            return None;
        }
        for old_parameter in &old.parameters {
            let mut matching_parameters = new.parameters.iter().filter(|parameter| {
                parameter.path == old_parameter.path
                    && parameter.value_type == old_parameter.value_type
            });
            let new_parameter = matching_parameters.next()?;
            if matching_parameters.next().is_some() {
                return None;
            }
            let value_type = match old_parameter.value_type {
                ProgramParameterValueType::Length => ParameterValueType::Length,
                ProgramParameterValueType::Angle => ParameterValueType::Angle,
                ProgramParameterValueType::Scalar => ParameterValueType::Scalar,
            };
            let target =
                FeatureParameterTarget::new(feature_id, &old_parameter.path, value_type).ok()?;
            if snapshot.feature_parameter_value(&target)? != old_parameter.value {
                return None;
            }
            if old_parameter.value != new_parameter.value {
                commands.push(CanonicalCommand::SetFeatureParameter {
                    target,
                    dimension: Dimension::new(new_parameter.value.to_string(), new_parameter.value)
                        .ok()?,
                });
            }
        }
    }
    Some(commands)
}

fn program_feature_kind_matches(expected: ProgramFeatureKind, actual: &FeatureKind) -> bool {
    matches!(
        (expected, actual),
        (ProgramFeatureKind::Workplane, FeatureKind::Workplane(_))
            | (
                ProgramFeatureKind::Sketch,
                FeatureKind::Sketch(_) | FeatureKind::Profile { .. }
            )
            | (
                ProgramFeatureKind::Pad,
                FeatureKind::Pad(PadSpec {
                    operation: PadOperation::NewBody,
                    ..
                })
            )
            | (
                ProgramFeatureKind::Cut,
                FeatureKind::Pad(PadSpec {
                    operation: PadOperation::Cut { .. },
                    ..
                })
            )
            | (ProgramFeatureKind::Revolve, FeatureKind::Revolve { .. })
            | (ProgramFeatureKind::Sweep, FeatureKind::Sweep { .. })
            | (ProgramFeatureKind::Loft, FeatureKind::Loft { .. })
            | (
                ProgramFeatureKind::Fillet,
                FeatureKind::EdgeFinish {
                    kind: EdgeFinishKind::Fillet,
                    ..
                }
            )
            | (
                ProgramFeatureKind::Chamfer,
                FeatureKind::EdgeFinish {
                    kind: EdgeFinishKind::Chamfer,
                    ..
                }
            )
            | (
                ProgramFeatureKind::FaceOffset,
                FeatureKind::FaceOffset { .. }
            )
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SessionSettings;
    use std::collections::BTreeMap;

    /// The scratch document of a program check is built once and gives the
    /// model the published replacement gives; stopped, it stays empty.
    #[test]
    fn a_scratch_build_matches_the_replacement_and_stops_when_asked() {
        let program = RuleProgramSource {
            variants: Default::default(),
            file_name: "model.star".to_owned(),
            source: "box(\"a\", (100, 60, 40))\nbox(\"b\", (10, 10, 10), at=(300, 0, 0))\n"
                .to_owned(),
            overrides: Default::default(),
        };
        let evaluated = evaluate(&program).unwrap();
        let mut replaced = DocumentSession::new(SessionSettings::default());
        let replacement = replaced
            .replace_with_rule_model(evaluated.reference_model(), program.clone())
            .unwrap();
        let mut scratch = DocumentSession::new(SessionSettings::default());
        let built = scratch
            .build_rule_model_scratch(evaluated.reference_model(), program.clone(), &|| false)
            .unwrap()
            .unwrap();
        // The digest also covers the document's own id, which differs.
        assert_eq!(built.scene_query(), replacement.scene_query());
        assert!(built.definitions().eq(replacement.definitions()));
        assert!(built.features().eq(replacement.features()));
        assert_eq!(scratch.rule_program(), Some(&program));

        let mut stopped = DocumentSession::new(SessionSettings::default());
        let empty = stopped.snapshot().canonical_digest();
        let asked = std::cell::Cell::new(0);
        let second_part = || {
            asked.set(asked.get() + 1);
            asked.get() > 2
        };
        assert!(
            stopped
                .build_rule_model_scratch(evaluated.reference_model(), program, &second_part)
                .unwrap()
                .is_none()
        );
        assert_eq!(stopped.snapshot().canonical_digest(), empty);
    }

    /// R1126ac P3 (row 6): a plan whose request was given up stops before its
    /// next step instead of planning the whole model. A small program ends its
    /// evaluation before the evaluation looks at the flag, so the steps after it
    /// are what stop: a first plan (replacement) and a change of a program
    /// already in the document (incremental), and the model batch between its
    /// own steps.
    #[test]
    fn a_plan_given_up_stops_before_its_next_step() {
        let program = |source: &str| RuleProgramSource {
            variants: Default::default(),
            file_name: "model.star".to_owned(),
            source: source.to_owned(),
            overrides: Default::default(),
        };
        let first = program("box(\"a\", (100, 60, 40))\n");
        let changed = program("box(\"a\", (100, 60, 50))\n");
        let given_up = ketchup_program::CancelToken::default();
        given_up.cancel();
        let code = |result: Result<RuleProgramPlan, RuleProgramApplyError>| match result {
            Err(RuleProgramApplyError::Program { code, .. }) => code,
            Err(other) => panic!("not stopped: {other:?}"),
            Ok(_) => panic!("planned in full"),
        };
        let empty = DocumentStore::new();
        assert_eq!(
            code(plan_rule_program_cancellable(&empty, &first, &given_up)),
            PLANNING_CANCELLED
        );
        let mut session = DocumentSession::new(SessionSettings::default());
        session.apply_rule_program(first.clone(), false).unwrap();
        assert_eq!(
            code(plan_rule_program_cancellable(
                session.document_store(),
                &changed,
                &given_up
            )),
            PLANNING_CANCELLED
        );
        let evaluated = evaluate(&first).unwrap();
        let asked = std::cell::Cell::new(0);
        let second_step = || {
            asked.set(asked.get() + 1);
            asked.get() > 1
        };
        let stopped = crate::rule_groups::plan_rule_model_batch(
            &empty,
            evaluated.reference_model(),
            &second_step,
        );
        assert!(
            matches!(&stopped, Err(RuleProgramApplyError::Program { code, .. }) if code == PLANNING_CANCELLED),
            "{stopped:?}"
        );
        assert_eq!(asked.get(), 2);
    }

    /// R1126ac P3 (row 6): a request given up while the parts of a large
    /// model are being planned stops at the next part, not after the whole
    /// part batch: the plan ends as soon as `stop` first answers yes.
    #[test]
    fn a_plan_given_up_among_many_parts_stops_at_the_next_part() {
        let source = RuleProgramSource {
            variants: Default::default(),
            file_name: "model.star".to_owned(),
            source: "for i in range(300):\n    box(\"b%d\" % i, (10, 10, 10), at=(20 * i, 0, 0))\n"
                .to_owned(),
            overrides: Default::default(),
        };
        let evaluated = evaluate(&source).unwrap();
        let asked = std::cell::Cell::new(0);
        let tenth_ask = || {
            asked.set(asked.get() + 1);
            asked.get() >= 10
        };
        let stopped = crate::rule_groups::plan_rule_model_batch(
            &DocumentStore::new(),
            evaluated.reference_model(),
            &tenth_ask,
        );
        assert!(
            matches!(&stopped, Err(RuleProgramApplyError::Program { code, .. }) if code == PLANNING_CANCELLED),
            "a plan of 300 parts was not stopped among its parts: {:?}",
            stopped.map(|batch| batch.commands().len())
        );
        assert_eq!(asked.get(), 10, "planning went on after stop answered yes");
    }

    /// The scratch build goes around the proposal gate but not its size
    /// limit: the budget check it runs answers as the gate does.
    #[test]
    fn a_scratch_build_keeps_the_size_limit_of_the_proposal_gate() {
        use ketchup_model::document::{
            DocumentStore, ProposalBudget, ProposalContext, ProposalPrepareError,
        };
        let program = RuleProgramSource {
            variants: Default::default(),
            file_name: "model.star".to_owned(),
            source: "box(\"a\", (100, 60, 40))\nbox(\"b\", (10, 10, 10), at=(300, 0, 0))\n"
                .to_owned(),
            overrides: Default::default(),
        };
        let evaluated = evaluate(&program).unwrap();
        let document = DocumentStore::new();
        let batch = crate::rule_groups::plan_rule_model_batch(
            &document,
            evaluated.reference_model(),
            &|| false,
        )
        .unwrap();
        assert!(batch.commands().len() > 1);
        document
            .validate_batch_budget(&batch, ProposalBudget::RULE_PROGRAM)
            .unwrap();
        let small = ProposalBudget::T18_ATOMIC_MULTI_COMMAND_EDIT;
        let scratch = document.validate_batch_budget(&batch, small).unwrap_err();
        assert!(matches!(
            scratch,
            ProposalPrepareError::RequestedBudgetExceeded { .. }
        ));
        let gate = document
            .prepare_proposal_with_context(
                batch,
                ProposalContext {
                    requested_budget: small,
                    ..ProposalContext::rule_program()
                },
            )
            .unwrap_err();
        assert_eq!(scratch, gate);
    }

    /// Turning a part of a large program in the window cost four evaluations
    /// of the whole program (the edit and its plan each evaluated the program
    /// before and after it): 370 ms on the largest example program. From the
    /// evaluation the window keeps, only the turned program is evaluated, and
    /// the plan is the one evaluating both again makes.
    #[test]
    fn a_turn_written_into_the_program_is_planned_from_one_evaluation() {
        let program = RuleProgramSource {
            variants: Default::default(),
            file_name: "model.star".to_owned(),
            source: "box(\"a\", (100, 60, 40))\nbox(\"b\", (10, 10, 10), at=(300, 0, 0))\n"
                .to_owned(),
            overrides: Default::default(),
        };
        let mut session = DocumentSession::new(SessionSettings::default());
        session.apply_rule_program(program.clone(), false).unwrap();
        let current = evaluate(&program).unwrap();
        let turn = crate::transforms::world_axis_rotation_transform(
            ketchup_interaction::Vec3::new(50.0, 30.0, 0.0),
            ketchup_interaction::Vec3::new(0.0, 0.0, 1.0),
            90.0,
        )
        .unwrap();

        let before = EVALUATIONS.get();
        let turned = crate::rewrite_rule_program_parts_from(
            &program,
            Some(&current),
            &[("a".to_owned(), crate::PartChange::Transform(turn))],
        )
        .unwrap()
        .unwrap();
        assert!(
            turned.source.source.contains("rotate(\"a\""),
            "{}",
            turned.source.source
        );
        let plan = plan_rule_program_from(
            session.document_store(),
            &turned.source,
            turned.evaluated,
            Some(&current),
        )
        .unwrap();
        assert_eq!(
            EVALUATIONS.get() - before,
            1,
            "only the turned program is evaluated"
        );

        let again = plan_rule_program(session.document_store(), &turned.source).unwrap();
        let commands = |change: &RuleProgramChange| match change {
            RuleProgramChange::Incremental(batch) => batch.commands().to_vec(),
            other => panic!("not an edit in place: {other:?}"),
        };
        assert_eq!(commands(&plan.change), commands(&again.change));
        assert_eq!(commands(&plan.change).len(), 1, "{:?}", plan.change);
        assert_eq!(plan.evaluated.model, again.evaluated.model);
    }

    fn source(width: f64) -> RuleProgramSource {
        RuleProgramSource {
            variants: Default::default(),
            file_name: "program.star".to_owned(),
            source: "W = param(\"width\", 100)\nbox(\"part\", [W, 20, 10])".to_owned(),
            overrides: BTreeMap::from([("width".to_owned(), width)]),
        }
    }

    fn profile_source(source: &str, parameter: &str, value: f64) -> RuleProgramSource {
        RuleProgramSource {
            variants: Default::default(),
            file_name: "profile.star".to_owned(),
            source: source.to_owned(),
            overrides: BTreeMap::from([(parameter.to_owned(), value)]),
        }
    }

    fn exact_graph_of(
        session: &DocumentSession,
        occurrence_index: usize,
    ) -> ketchup_model::exact_brep_graph::ExactBRepGraph {
        let snapshot = session.snapshot();
        let occurrence = snapshot.occurrences().nth(occurrence_index).unwrap();
        let definition = snapshot.definition(occurrence.definition_id()).unwrap();
        let producer = *definition.feature_ids().last().unwrap();
        ketchup_model::exact_brep_graph::ExactBRepGraph::from_snapshot(
            &snapshot,
            occurrence.definition_id(),
            producer,
        )
        .unwrap()
    }

    fn exact_signature(
        session: &DocumentSession,
    ) -> ketchup_model::exact_brep_graph::ExactBRepGraph {
        exact_signature_of(session, 0)
    }

    /// The exact graph of one occurrence without document-assigned IDs.
    fn exact_signature_of(
        session: &DocumentSession,
        occurrence_index: usize,
    ) -> ketchup_model::exact_brep_graph::ExactBRepGraph {
        let mut graph = exact_graph_of(session, occurrence_index);
        graph.document_id = 0;
        graph.source_revision = 0;
        graph.source_digest.clear();
        graph.definition_id = 0;
        graph.producer_feature_id = 0;
        graph.graph_digest.clear();
        graph.canonical_input_digest.clear();
        for profile in &mut graph.profiles {
            profile.source_feature_id = 0;
        }
        for node in &mut graph.nodes {
            node.source_feature_id = 0;
            if let ketchup_model::exact_brep_graph::ExactBRepOperation::SpatialSweep {
                path, ..
            } = &mut node.operation
            {
                path.source_feature_id = 0;
            }
        }
        graph
    }

    #[test]
    fn adding_changing_and_removing_a_doweled_board_keeps_every_other_part() {
        const TABLE: &str = include_str!("../../../examples/programs/table.star");
        const APRON: &str = "\nAPRON = param(\"apron_height\", 80, min = 40, max = 150)\napron = board(\"table/apron-front\", (WIDTH - 2 * (INSET + LEG), 20, APRON), at = (INSET + LEG, INSET + 25, HEIGHT - APRON - 20))\ndowels(legs[0], apron, dowel = \"8x30\", margin = 15)\n";
        let program = |text: String, overrides: &[(&str, f64)]| RuleProgramSource {
            variants: Default::default(),
            file_name: "table.star".to_owned(),
            source: text,
            overrides: overrides
                .iter()
                .map(|(name, value)| ((*name).to_owned(), *value))
                .collect(),
        };
        let ids = |snapshot: &Snapshot| {
            snapshot
                .occurrences()
                .map(|occurrence| (occurrence.name().to_owned(), occurrence.id()))
                .collect::<BTreeMap<_, _>>()
        };
        let mut session = DocumentSession::new(SessionSettings::default());
        let table = session
            .apply_rule_program(program(TABLE.to_owned(), &[]), false)
            .unwrap();
        let original = ids(&table.snapshot);
        assert_eq!(original.len(), 5);

        let with_apron = program(format!("{TABLE}{APRON}"), &[]);
        let deadline = crate::program_isolation::CheckDeadline::start();
        let plan = plan_rule_program(session.document_store(), &with_apron).unwrap();
        assert!(matches!(plan.change, RuleProgramChange::Incremental(_)));
        let report = plan.report(deadline, &ketchup_program::CancelToken::default());
        assert!(report.ok, "{:?}", report.issues);
        let added = session.apply_rule_program(with_apron, false).unwrap();
        assert!(!added.replaced_document);
        let after_add = ids(&added.snapshot);
        assert_eq!(after_add.len(), 6);
        assert!(original.iter().all(|(name, id)| after_add[name] == *id));
        let apron_id = after_add["table/apron-front"];

        let taller = session
            .apply_rule_program(
                program(format!("{TABLE}{APRON}"), &[("apron_height", 120.0)]),
                false,
            )
            .unwrap();
        assert_eq!(ids(&taller.snapshot)["table/apron-front"], apron_id);
        assert_eq!(ids(&taller.snapshot).len(), 6);

        let removed = session
            .apply_rule_program(program(TABLE.to_owned(), &[]), false)
            .unwrap();
        assert_eq!(ids(&removed.snapshot), original);

        session.undo().unwrap();
        assert_eq!(ids(&session.snapshot())["table/apron-front"], apron_id);
        assert_eq!(
            session.rule_program().unwrap().overrides["apron_height"],
            120.0
        );
    }

    #[test]
    fn application_session_owns_rule_program_reconciliation() {
        let mut session = DocumentSession::new(SessionSettings::default());
        let first = session.apply_rule_program(source(100.0), false).unwrap();
        let occurrence_id = first.snapshot.occurrences().next().unwrap().id();
        let first_digest = first.snapshot.canonical_digest().to_owned();
        assert!(first.replaced_document);

        let second = session.apply_rule_program(source(140.0), false).unwrap();
        assert!(!second.replaced_document);
        assert_eq!(
            second.snapshot.occurrences().next().unwrap().id(),
            occurrence_id
        );
        assert_ne!(second.snapshot.canonical_digest(), first_digest);

        session.undo().unwrap();
        assert_eq!(session.rule_program().unwrap().overrides["width"], 100.0);
    }

    #[test]
    fn tilted_part_is_placed_at_its_frame_and_retilting_keeps_its_identity() {
        let program =
            "X = param(\"splay\", 100)\nmember(\"leg\", (0, 0, 0), (X, 0, 450), (40, 40))";
        let mut session = DocumentSession::new(SessionSettings::default());
        let first = session
            .apply_rule_program(profile_source(program, "splay", 100.0), false)
            .unwrap();
        let evaluated = evaluate(&profile_source(program, "splay", 100.0)).unwrap();
        let occurrence = first.snapshot.occurrences().next().unwrap();
        let occurrence_id = occurrence.id();
        assert_eq!(
            occurrence.transform().matrix(),
            &evaluated.model.parts[0].transform_matrix()
        );

        let retilted = session
            .apply_rule_program(profile_source(program, "splay", 150.0), false)
            .unwrap();
        let evaluated = evaluate(&profile_source(program, "splay", 150.0)).unwrap();
        let occurrence = retilted.snapshot.occurrences().next().unwrap();
        assert!(!retilted.replaced_document);
        assert_eq!(occurrence.id(), occurrence_id);
        assert_eq!(
            occurrence.transform().matrix(),
            &evaluated.model.parts[0].transform_matrix()
        );
    }

    #[test]
    fn boolean_tools_become_consumed_hidden_bodies_and_follow_parameter_changes() {
        const STOOL: &str = include_str!("../../../examples/programs/round_stool.star");
        let mut session = DocumentSession::new(SessionSettings::default());
        let first = session
            .apply_rule_program(profile_source(STOOL, "splay", 260.0), false)
            .unwrap();
        let ids = |snapshot: &Snapshot| {
            snapshot
                .occurrences()
                .map(|occurrence| (occurrence.name().to_owned(), occurrence.id()))
                .collect::<BTreeMap<_, _>>()
        };
        let original = ids(&first.snapshot);
        assert_eq!(original.len(), 7, "tools are not published as parts");
        let seat_definition = |snapshot: &Snapshot| {
            let seat = snapshot
                .occurrences()
                .find(|occurrence| occurrence.name() == "seat")
                .unwrap();
            snapshot.definition(seat.definition_id()).unwrap().clone()
        };
        let seat = seat_definition(&first.snapshot);
        // Three legs, each carrying two trims and two rail notches of its own.
        assert_eq!(seat.bodies().count(), 1 + 3 * 5);
        assert_eq!(
            seat.bodies()
                .filter(|body| body.consumed_by().is_none())
                .count(),
            1
        );
        for occurrence in first.snapshot.occurrences() {
            let definition = first
                .snapshot
                .definition(occurrence.definition_id())
                .unwrap();
            let producer = *definition.feature_ids().last().unwrap();
            ketchup_model::exact_brep_graph::ExactBRepGraph::from_snapshot(
                &first.snapshot,
                occurrence.definition_id(),
                producer,
            )
            .unwrap_or_else(|error| panic!("{}: {error:?}", occurrence.name()));
        }

        let wider = session
            .apply_rule_program(profile_source(STOOL, "splay", 300.0), false)
            .unwrap();
        assert!(!wider.replaced_document);
        assert_eq!(ids(&wider.snapshot), original);
        assert_eq!(seat_definition(&wider.snapshot).bodies().count(), 16);
    }

    #[test]
    fn turned_notched_and_doweled_parts_build_exact_bodies() {
        const PROGRAM: &str = "A = param(\"angle\", 37)\n\
            leg = box(\"leg\", (40, 40, 400))\n\
            rail = box(\"rail\", (300, 20, 30), at = (20, 10, 200))\n\
            subtract(leg, box(\"notch\", (20, 20, 30), at = (20, 10, 200), tool = True))\n\
            side = box(\"side\", (18, 400, 600), at = (0, 100, 0))\n\
            shelf = box(\"shelf\", (500, 400, 18), at = (18, 100, 300))\n\
            for p in (leg, rail, side, shelf):\n\
            \x20   rotate(p, axis = (1, 2, 3), angle = A, pivot = (0, 0, 0))\n\
            dowels(side, shelf)\n";
        let mut session = DocumentSession::new(SessionSettings::default());
        let first = session
            .apply_rule_program(profile_source(PROGRAM, "angle", 37.0), false)
            .unwrap();
        assert!(first.report.ok, "{:#?}", first.report.issues);
        let build_all = |snapshot: &Snapshot| {
            for occurrence in snapshot.occurrences() {
                let definition = snapshot.definition(occurrence.definition_id()).unwrap();
                let producer = *definition.feature_ids().last().unwrap();
                ketchup_model::exact_brep_graph::ExactBRepGraph::from_snapshot(
                    snapshot,
                    occurrence.definition_id(),
                    producer,
                )
                .unwrap_or_else(|error| panic!("{}: {error:?}", occurrence.name()));
            }
        };
        build_all(&first.snapshot);
        let turned = session
            .apply_rule_program(profile_source(PROGRAM, "angle", 12.0), false)
            .unwrap();
        assert!(!turned.replaced_document);
        build_all(&turned.snapshot);
    }

    #[test]
    fn extruded_profile_update_preserves_identity_and_matches_fresh_build() {
        let program = "W = param(\"width\", 40)\npart = extrude(\"angle\", profile=[[\"bottom\", [0, 0], [W, 0]], [\"outer\", [W, 0], [W, 10]], [\"ledge\", [W, 10], [10, 10]], [\"inner\", [10, 10], [10, 40]], [\"top\", [10, 40], [0, 40]], [\"back\", [0, 40], [0, 0]]], distance=100)\nfillet(part, edges=[[\"bottom\", \"outer\"]], radius=2, name=\"outer round\")";
        let mut incremental = DocumentSession::new(SessionSettings::default());
        let first = incremental
            .apply_rule_program(profile_source(program, "width", 40.0), false)
            .unwrap();
        let occurrence_id = first.snapshot.occurrences().next().unwrap().id();
        let updated = incremental
            .apply_rule_program(profile_source(program, "width", 55.0), false)
            .unwrap();

        let mut fresh = DocumentSession::new(SessionSettings::default());
        fresh
            .apply_rule_program(profile_source(program, "width", 55.0), false)
            .unwrap();
        assert_eq!(
            updated.snapshot.occurrences().next().unwrap().id(),
            occurrence_id
        );
        assert_eq!(exact_signature(&incremental), exact_signature(&fresh));
    }

    #[test]
    fn swept_and_lofted_parts_rebuild_in_place_like_a_fresh_build() {
        let program = "B = param(\"bend\", 100)\n\
            sweep(\"rail\", profile=[(-15, 0), (15, 0), (15, 20), (-15, 20)], path=[(0, 0, 0), (600, 0, 0), (600, 400, 0)], bend=B)\n\
            loft(\"leg\", sections=[([(0, 0), (40, 0), (40, 40), (0, 40)], 0), ([(B / 10, B / 10), (40 - B / 10, B / 10), (40 - B / 10, 40 - B / 10), (B / 10, 40 - B / 10)], 700)], at=(0, 600, 0))";
        let mut incremental = DocumentSession::new(SessionSettings::default());
        let first = incremental
            .apply_rule_program(profile_source(program, "bend", 100.0), false)
            .unwrap();
        let ids: Vec<_> = first.snapshot.occurrences().map(|o| o.id()).collect();
        let updated = incremental
            .apply_rule_program(profile_source(program, "bend", 150.0), false)
            .unwrap();
        let mut fresh = DocumentSession::new(SessionSettings::default());
        fresh
            .apply_rule_program(profile_source(program, "bend", 150.0), false)
            .unwrap();
        assert_eq!(
            updated
                .snapshot
                .occurrences()
                .map(|o| o.id())
                .collect::<Vec<_>>(),
            ids
        );
        for index in 0..2 {
            assert_eq!(
                exact_signature_of(&incremental, index),
                exact_signature_of(&fresh, index)
            );
        }
        assert_ne!(
            exact_signature_of(&incremental, 1),
            exact_signature_of(&first_session(program), 1),
            "the loft follows the parameter"
        );
    }

    fn first_session(program: &str) -> DocumentSession {
        let mut session = DocumentSession::new(SessionSettings::default());
        session
            .apply_rule_program(profile_source(program, "bend", 100.0), false)
            .unwrap();
        session
    }

    #[test]
    fn named_cut_and_split_face_push_pull_graph_survives_parameter_changes() {
        let program = "L = param(\"length\", 500)\nG = param(\"groove\", 150)\nP = param(\"pull\", 10)\npart = extrude(\"board\", profile=[[\"front\", [0, 0], [L, 0]], [\"right\", [L, 0], [L, 300]], [\"back\", [L, 300], [0, 300]], [\"left\", [0, 300], [0, 0]]], distance=18)\ncut(part, profile=[[\"entry\", [G, -1], [G + 8, -1]], [\"wall_right\", [G + 8, -1], [G + 8, 301]], [\"exit\", [G + 8, 301], [G, 301]], [\"wall_left\", [G, 301], [G, -1]]], depth=6, name=\"groove\")\npush_pull(part, face=\"end#2\", distance=P, name=\"raise right half\")";
        let source = |length, groove, pull| RuleProgramSource {
            variants: Default::default(),
            file_name: "split.star".to_owned(),
            source: program.to_owned(),
            overrides: BTreeMap::from([
                ("length".to_owned(), length),
                ("groove".to_owned(), groove),
                ("pull".to_owned(), pull),
            ]),
        };
        let mut incremental = DocumentSession::new(SessionSettings::default());
        let first = incremental
            .apply_rule_program(source(500.0, 150.0, 10.0), false)
            .unwrap();
        let occurrence_id = first.snapshot.occurrences().next().unwrap().id();
        for (length, groove, pull) in [(500.0, 320.0, 10.0), (700.0, 40.0, -4.0)] {
            let updated = incremental
                .apply_rule_program(source(length, groove, pull), false)
                .unwrap();
            assert_eq!(
                updated.snapshot.occurrences().next().unwrap().id(),
                occurrence_id
            );
            let mut fresh = DocumentSession::new(SessionSettings::default());
            fresh
                .apply_rule_program(source(length, groove, pull), false)
                .unwrap();
            assert_eq!(exact_signature(&incremental), exact_signature(&fresh));
        }
    }

    #[test]
    fn revolved_profile_update_preserves_identity_and_matches_fresh_build() {
        let program = "A = param(\"angle\", 90)\npart = revolve(\"ring\", profile=[[\"spodok\", [40, 0], [60, 0]], [\"vonkajsi\", [60, 0], [60, 30]], [\"vrch\", [60, 30], [40, 30]], [\"vnutorny\", [40, 30], [40, 0]]], axis=[[0, 0], [0, 1]], angle=A)\nchamfer(part, edges=[[\"vrch\", \"vonkajsi\"]], distance=2, name=\"outer bevel\")";
        let mut incremental = DocumentSession::new(SessionSettings::default());
        let first = incremental
            .apply_rule_program(profile_source(program, "angle", 90.0), false)
            .unwrap();
        let occurrence_id = first.snapshot.occurrences().next().unwrap().id();
        let updated = incremental
            .apply_rule_program(profile_source(program, "angle", 270.0), false)
            .unwrap();

        let mut fresh = DocumentSession::new(SessionSettings::default());
        fresh
            .apply_rule_program(profile_source(program, "angle", 270.0), false)
            .unwrap();
        assert_eq!(
            updated.snapshot.occurrences().next().unwrap().id(),
            occurrence_id
        );
        assert_eq!(exact_signature(&incremental), exact_signature(&fresh));
    }
}
