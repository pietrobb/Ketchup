//! Publishes a whole Starlark program into the open window as one Undo step,
//! through the same reconciliation path as the headless session.
use super::*;
use crate::live_bridge::program_pick;
use crate::program_evaluation::Lookup;
use ketchup_application::{PartChange, RuleProgramApplyError, RuleProgramChange, SessionError};
use ketchup_model::document::RuleProgramSource;
use ketchup_program::model::ProgramEdgeFinishKind;
use ketchup_rejection::{Reason, dropped};

/// How a program edit changed the window's document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProgramEdit {
    Unchanged,
    SourceOnly,
    Incremental,
    Created,
}

impl ProgramEdit {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Unchanged => "unchanged",
            Self::SourceOnly => "source_only",
            Self::Incremental => "incremental",
            Self::Created => "created",
        }
    }
}

#[derive(Debug)]
pub(crate) enum WorkRecoveryMutationError<E> {
    Mutation(E),
    Recovery(ketchup_model::persistence::FilePersistenceError),
    Program(Box<RuleProgramApplyError>),
}

impl<E: std::fmt::Display> std::fmt::Display for WorkRecoveryMutationError<E> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Mutation(error) => error.fmt(formatter),
            Self::Recovery(error) => error.fmt(formatter),
            Self::Program(error) => error.fmt(formatter),
        }
    }
}

impl<E: std::error::Error> std::error::Error for WorkRecoveryMutationError<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Mutation(error) => error.source(),
            Self::Recovery(error) => error.source(),
            Self::Program(error) => Some(error.as_ref()),
        }
    }
}

fn session_error(error: WorkRecoveryMutationError<SessionError>) -> RuleProgramApplyError {
    RuleProgramApplyError::Session(match error {
        WorkRecoveryMutationError::Mutation(error) => error,
        WorkRecoveryMutationError::Recovery(error) => SessionError::Persistence(error),
        WorkRecoveryMutationError::Program(error) => return *error,
    })
}

impl KetchupApp {
    /// Evaluates `source` and publishes only what changed, keeping every
    /// unchanged part's identity. The program report is not computed here:
    /// on a large model it takes far longer than the edit. A document no program owns is replaced only
    /// when it is empty, or when `replace` is set and nothing is unsaved.
    #[cfg(test)]
    pub(crate) fn apply_program_source(
        &mut self,
        source: RuleProgramSource,
        replace: bool,
    ) -> Result<(ProgramEdit, ketchup_program::Evaluated), RuleProgramApplyError> {
        self.apply_program_source_with(source, replace, Vec::new())
    }

    /// `apply_program_source` of a program that owns the document, with
    /// `also` (edits outside the program, e.g. removing a used-up drawn shape)
    /// in the same Undo step.
    pub(crate) fn apply_program_source_with(
        &mut self,
        source: RuleProgramSource,
        replace: bool,
        also: Vec<CanonicalCommand>,
    ) -> Result<(ProgramEdit, ketchup_program::Evaluated), RuleProgramApplyError> {
        let plan = ketchup_application::plan_rule_program(&self.document, &source)?;
        self.publish_program_plan(source, replace, also, plan)
    }

    pub(crate) fn publish_program_plan(
        &mut self,
        source: RuleProgramSource,
        replace: bool,
        also: Vec<CanonicalCommand>,
        plan: ketchup_application::RuleProgramPlan,
    ) -> Result<(ProgramEdit, ketchup_program::Evaluated), RuleProgramApplyError> {
        self.publish_program_plan_with_commit(source, replace, also, plan)
            .map(|(edit, evaluated, _)| (edit, evaluated))
    }

    fn publish_program_plan_with_commit(
        &mut self,
        source: RuleProgramSource,
        replace: bool,
        also: Vec<CanonicalCommand>,
        plan: ketchup_application::RuleProgramPlan,
    ) -> Result<
        (
            ProgramEdit,
            ketchup_program::Evaluated,
            Option<ketchup_model::document::VerifiedProposalCommit>,
        ),
        RuleProgramApplyError,
    > {
        let change = match plan.change {
            RuleProgramChange::Unchanged | RuleProgramChange::SourceOnly if !also.is_empty() => {
                RuleProgramChange::Incremental(CommandBatch::new(Vec::new()))
            }
            RuleProgramChange::Incremental(_) | RuleProgramChange::Replacement
                if !also.is_empty() && self.document.current_rule_program().is_none() =>
            {
                return Err(RuleProgramApplyError::IncrementalUnsupported);
            }
            change => change,
        };
        let (edit, batch) = match change {
            RuleProgramChange::Unchanged => {
                self.program_evaluations.seed(&source, &plan.evaluated);
                return Ok((ProgramEdit::Unchanged, plan.evaluated, None));
            }
            RuleProgramChange::SourceOnly => {
                return self
                    .publish_program_source_only(source, plan.evaluated)
                    .map(|(edit, evaluated)| (edit, evaluated, None));
            }
            RuleProgramChange::Incremental(batch) => {
                let mut commands = batch.commands().to_vec();
                commands.extend(also);
                (ProgramEdit::Incremental, CommandBatch::new(commands))
            }
            RuleProgramChange::Replacement => {
                if self.document.current().definitions().next().is_some() {
                    if !replace {
                        return Err(RuleProgramApplyError::ReplacementConfirmationRequired);
                    }
                    if self.is_dirty() {
                        return Err(RuleProgramApplyError::UnsavedChanges);
                    }
                    return self
                        .publish_program_replacement(source, plan.evaluated)
                        .map(|(edit, evaluated)| (edit, evaluated, None));
                }
                // Publishing is one transaction on the window's thread; the
                // request's flag ended the plan before it.
                let batch = ketchup_application::plan_rule_model_batch(
                    &self.document,
                    plan.evaluated.reference_model(),
                    &|| false,
                )?;
                if batch.commands().is_empty() {
                    // A program that builds nothing yet (e.g. only data an underlay wrote)
                    // owns the empty document, its underlays kept.
                    return self
                        .publish_program_source_only(source, plan.evaluated)
                        .map(|(edit, evaluated)| (edit, evaluated, None));
                }
                (ProgramEdit::Created, batch)
            }
        };
        self.program_evaluations.seed(&source, &plan.evaluated);
        let proposal = self
            .document
            .prepare_proposal_with_context(batch, ProposalContext::rule_program())
            .map_err(|error| RuleProgramApplyError::Session(SessionError::Prepare(error)))?;
        let committed = self.commit_program_proposal(&proposal, source)?;
        self.finish_program_edit();
        if edit == ProgramEdit::Created {
            // Framed quietly, as on opening a document: a fit that lands a few
            // frames later must not replace the answer to what the user did since.
            self.camera.zoom_fit_pending = true;
            self.camera.zoom_fit_pending_quiet = true;
        }
        Ok((edit, plan.evaluated, Some(committed)))
    }

    pub(crate) fn commit_program_proposal(
        &mut self,
        proposal: &Proposal,
        source: RuleProgramSource,
    ) -> Result<ketchup_model::document::VerifiedProposalCommit, RuleProgramApplyError> {
        self.complete_mutation_with_work_recovery(|document| {
            document
                .commit_verified_rule_program_proposal(proposal, source)
                .map_err(SessionError::Commit)
        })
        .map_err(session_error)
    }

    pub(crate) fn publish_underlay_program_update(
        &mut self,
        batch: &CommandBatch,
        source: RuleProgramSource,
        plan: ketchup_application::RuleProgramPlan,
    ) -> Result<ketchup_model::document::VerifiedProposalCommit, RuleProgramApplyError> {
        let (_, _, committed) =
            self.publish_program_plan_with_commit(source, false, batch.commands().to_vec(), plan)?;
        Ok(committed.expect("an underlay edit always publishes a nonempty batch"))
    }

    /// Publishes `source` without changing the model, as one Undo step.
    fn publish_program_source_only(
        &mut self,
        source: RuleProgramSource,
        evaluated: ketchup_program::Evaluated,
    ) -> Result<(ProgramEdit, ketchup_program::Evaluated), RuleProgramApplyError> {
        self.program_evaluations.seed(&source, &evaluated);
        self.complete_mutation_with_work_recovery(|document| {
            document
                .replace_rule_program_source(source)
                .map_err(SessionError::Canonical)
        })
        .map_err(session_error)?;
        self.finish_program_edit();
        Ok((ProgramEdit::SourceOnly, evaluated))
    }

    /// Publishes the model of `evaluated`, built in a document of its own that keeps the
    /// window's underlays, in place of the window's model as one Undo step on the same
    /// document, so Undo brings back the model it replaced and the window keeps its file
    /// (review 2026-10-24 UI-22).
    fn publish_program_replacement(
        &mut self,
        source: RuleProgramSource,
        evaluated: ketchup_program::Evaluated,
    ) -> Result<(ProgramEdit, ketchup_program::Evaluated), RuleProgramApplyError> {
        let mut replacement = DocumentStore::new();
        let underlays = underlay_commands(&self.document.current());
        if !underlays.is_empty() {
            replacement
                .apply_batch(&CommandBatch::new(underlays))
                .map_err(|error| RuleProgramApplyError::Session(SessionError::Canonical(error)))?;
        }
        let batch = ketchup_application::plan_rule_model_batch(
            &replacement,
            evaluated.reference_model(),
            &|| false,
        )?;
        let proposal = replacement
            .prepare_proposal_with_context(batch, ProposalContext::rule_program())
            .map_err(|error| RuleProgramApplyError::Session(SessionError::Prepare(error)))?;
        replacement
            .commit_verified_proposal(&proposal)
            .map_err(|error| RuleProgramApplyError::Session(SessionError::Commit(error)))?;
        replacement
            .bind_rule_program(source.clone())
            .map_err(|error| RuleProgramApplyError::Session(SessionError::Canonical(error)))?;
        self.program_evaluations.seed(&source, &evaluated);
        self.complete_mutation_with_work_recovery(|document| {
            document
                .publish_replacement(&replacement)
                .map(drop)
                .map_err(SessionError::Canonical)
        })
        .map_err(session_error)?;
        self.finish_program_edit();
        self.camera.zoom_fit_pending = true;
        self.camera.zoom_fit_pending_quiet = true;
        Ok((ProgramEdit::Created, evaluated))
    }

    /// Publishes the document's program with only its variants changed, as one
    /// Undo step; the model and its evaluation stay as they are.
    pub(crate) fn publish_program_variants(
        &mut self,
        program: RuleProgramSource,
    ) -> Result<(), RuleProgramApplyError> {
        self.complete_mutation_with_work_recovery(|document| {
            document
                .replace_rule_program_source(program)
                .map_err(SessionError::Canonical)
        })
        .map_err(session_error)?;
        self.finish_program_edit();
        Ok(())
    }

    /// A fillet or chamfer of edges, or a shell open at faces, picked on a program-owned
    /// part is written into the program as `fillet(part, edges=[[a, b], ...], radius=r)`,
    /// `chamfer(..., distance=d)` or `shell(part, thickness=t, open=[a, ...])` and
    /// published like any program edit, so the program keeps owning the part. `None` when
    /// no program owns the part.
    pub(crate) fn program_general_finish(
        &mut self,
        source: &GeneralFinishSourcePlan,
        amount_mm: f64,
    ) -> Option<Result<(), Rejection>> {
        let program = self.document.current_rule_program()?.clone();
        let primary = source.source_primary.as_ref()?;
        let snapshot = self.document.current();
        let occurrence = snapshot.occurrence(primary.instance_path.root_occurrence())?;
        if !primary.instance_path.is_root() {
            return None;
        }
        // A program that no longer evaluates says why, instead of every picked
        // edge looking unnamed or the part looking unowned.
        let evaluated = match self.program_evaluations.try_get(&program) {
            Lookup::Pending => {
                return Some(Err(Rejection::new(
                    "program.planning",
                    RejectionPhase::Validation,
                )
                .target(occurrence.name().to_owned())
                .reason(self.catalog.text("status-program-planning"))));
            }
            Lookup::Ready(Ok(evaluated)) => evaluated,
            Lookup::Ready(Err(error)) => {
                let refusal = Rejection::new("program.evaluation", RejectionPhase::Validation)
                    .target(occurrence.name().to_owned())
                    .reason(format!(
                        "the program does not evaluate, so what is picked cannot be named: {error}"
                    ));
                return Some(Err(self.program_refusal(refusal)));
            }
        };
        if !evaluated.part_sources.contains_key(occurrence.name()) {
            return None;
        }
        let path = &primary.instance_path;
        let picked = (source.topological_selections.iter()).map(|pick| {
            (pick
                .resolve_current(&snapshot, &self.exact.topology_results)
                .ok())
            .map(|resolved| resolved.reference)
        });
        let edges = |kind| {
            (picked.clone())
                .map(|edge| program_pick::edge_names(self, &snapshot, path, &edge?))
                .collect::<Option<Vec<_>>>()
                .map(|edges| PartChange::Finish {
                    kind,
                    edges,
                    amount: amount_mm,
                })
        };
        let change = match source.kind {
            GeneralFinishKind::Fillet => edges(ProgramEdgeFinishKind::Fillet),
            GeneralFinishKind::Chamfer => edges(ProgramEdgeFinishKind::Chamfer),
            GeneralFinishKind::Shell => (picked.clone())
                .map(|face| program_pick::face_name(self, &snapshot, path, &face?))
                .collect::<Option<Vec<_>>>()
                .map(|open| PartChange::Shell {
                    open,
                    thickness: amount_mm,
                }),
        };
        let Some(change) = change else {
            let (code, pick, call) = match source.kind {
                GeneralFinishKind::Fillet => ("program.edge_unnamed", "edge", "fillet()"),
                GeneralFinishKind::Chamfer => ("program.edge_unnamed", "edge", "chamfer()"),
                GeneralFinishKind::Shell => ("program.face_unnamed", "face", "shell()"),
            };
            let name = occurrence.name();
            let refusal = Rejection::new(code, RejectionPhase::Validation)
                .target(name.to_owned())
                .reason(format!(
                    "a picked {pick} of {name:?} has no program name, so {call} cannot take it"
                ));
            return Some(Err(self.program_refusal(refusal)));
        };
        self.publish_part_changes(&program, &[(occurrence.name().to_owned(), change)])
    }

    /// True while the document's program is being evaluated in the background,
    /// so a tool that needs it says it is planning instead of waiting.
    pub(crate) fn program_is_planning(&self) -> bool {
        self.document.current_rule_program().is_some_and(|program| {
            matches!(self.program_evaluations.try_get(program), Lookup::Pending)
        })
    }

    /// Waits for the document's program evaluation. Only for answers owed in
    /// the same call: a live-bridge request or the built-in assistant.
    pub(crate) fn wait_for_program_evaluation(&self) {
        if let Some(program) = self.document.current_rule_program() {
            // The failed evaluation is kept and reported by whoever asks next.
            dropped(
                self.program_evaluations.get_blocking(program),
                Reason::ReportedElsewhere,
            );
        }
    }

    fn finish_program_edit(&mut self) {
        self.invalidate_pending_import_reviews();
        self.clear_ephemeral_edit_state();
        self.reconcile_selection();
        self.status_key = "status-ready";
    }

    /// What `program read` shows of the variants: each with its values, and
    /// the one the parameters have now, when the program evaluates.
    pub(crate) fn program_variants_view(&self, program: &RuleProgramSource) -> serde_json::Value {
        let active = self
            .program_evaluations
            .get_blocking(program)
            .ok()
            .and_then(|evaluated| {
                ketchup_application::program_variants::active_variant(
                    program,
                    &evaluated.model.params,
                )
                .map(str::to_owned)
            });
        serde_json::json!({"saved": program.variants, "active": active})
    }

    /// The program that owns the document with each part's occurrence and
    /// defining lines, or `None` when no program owns it.
    pub(crate) fn program_source_view(&self) -> Option<serde_json::Value> {
        let program = self.document.current_rule_program()?;
        let snapshot = self.document.current();
        // The bridge's `program read` answers in the same call.
        let (parts, error) = match self.program_evaluations.get_blocking(program) {
            Ok(evaluated) => (evaluated.part_sources.clone(), None),
            Err(error) => (Default::default(), Some(error)),
        };
        let scene = snapshot.scene_query();
        let named = scene
            .iter()
            .filter_map(|part| {
                let name =
                    ketchup_application::rule_program_part_name(&snapshot, &part.instance_path)?;
                Some((name, part))
            })
            .collect::<std::collections::BTreeMap<_, _>>();
        let parts = parts
            .iter()
            .map(|(name, lines)| {
                serde_json::json!({
                    "name": name,
                    "occurrence_id": named.get(name).filter(|part| part.instance_path.is_root()).map(|part| part.occurrence_id.0),
                    "instance_path": named.get(name).map(|part| &part.instance_path),
                    "definition_id": named.get(name).map(|part| part.definition_id.0),
                    "lines": lines
                        .iter()
                        .map(|lines| [lines.first, lines.last])
                        .collect::<Vec<_>>(),
                })
            })
            .collect::<Vec<_>>();
        Some(serde_json::json!({
            "file_name": program.file_name,
            "source": program.source,
            "overrides": program.overrides,
            "variants": self.program_variants_view(program),
            "parts": parts,
            "groups": snapshot.groups().map(|group| serde_json::json!({
                "name": group.name(), "group_id": group.id().0,
                "parent_group_id": group.parent().map(|id| id.0),
                "occurrence_ids": snapshot.occurrences().filter(|part| part.parent() == Some(group.id())).map(|part| part.id().0).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
            "components": snapshot.definitions().filter(|definition| !definition.local_occurrence_ids().is_empty() || !definition.local_group_ids().is_empty()).map(|definition| serde_json::json!({
                "name": definition.name(), "definition_id": definition.id().0, "groups": Self::program_local_groups(&snapshot, definition.id()), "members": Self::program_local_members(&snapshot, definition.id()),
                "instances": scene.iter().filter(|part| part.definition_id == definition.id()).map(|part| serde_json::json!({
                    "name": ketchup_application::rule_program_part_name(&snapshot, &part.instance_path), "occurrence_id": part.instance_path.is_root().then_some(part.occurrence_id.0), "instance_path": part.instance_path, "transform": part.transform,
                })).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
            "evaluation_error": error,
        }))
    }
}

/// The commands that copy `snapshot`'s underlays, with the tags that show them, into a
/// model a program builds in its place: an underlay is the drawing the model is built
/// on, not part of the model, so the replacement keeps it.
fn underlay_commands(snapshot: &Snapshot) -> Vec<CanonicalCommand> {
    let tags = snapshot
        .underlays()
        .flat_map(ketchup_model::underlay::Underlay::tags)
        .collect::<std::collections::BTreeSet<_>>();
    tags.into_iter()
        .filter_map(|id| snapshot.tag(id))
        .map(|tag| CanonicalCommand::CreateTag {
            id: tag.id(),
            name: tag.name().to_owned(),
            visible: tag.visible(),
        })
        .chain(
            snapshot
                .underlays()
                .map(|underlay| CanonicalCommand::upsert_underlay(underlay.clone())),
        )
        .collect()
}
