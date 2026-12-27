//! Typed CAD edit programs and validation context shared by the MCP bridge
//! and the window's own tools.

use super::object_pick::group_parts;
use crate::*;

impl KetchupApp {
    pub(crate) fn instance_path_label(path: &InstancePath) -> String {
        let mut label = path.root_occurrence().0.to_string();
        for step in path.steps() {
            match step {
                ketchup_model::document::InstancePathStep::Group(id) => {
                    label.push_str(&format!(" / G{}", id.0));
                }
                ketchup_model::document::InstancePathStep::Occurrence(id) => {
                    label.push_str(&format!(" / O{}", id.0));
                }
            }
        }
        label
    }

    pub(crate) fn validation_context(
        &self,
        snapshot: &Snapshot,
        exact_results: &ExactResultRegistry,
        selection: &AssistantValidationSelection,
    ) -> serde_json::Value {
        ketchup_application::validation::assistant_validation_context_with_worker(
            snapshot,
            exact_results,
            &ketchup_application::validation::AssistantValidationSelection {
                mode: selection.mode,
                requested: selection.requested.clone(),
                unknown: selection.unknown.clone(),
            },
            &self.file.container_data,
            self.validator_worker_path(),
            Duration::from_secs(30),
        )
    }

    /// `program` with what is selected named by ID where it copies or deletes the current
    /// selection: every selected group as one, so that the copy is a group with the hidden
    /// parts too and no empty group is left, as the window does it, and a part the way a
    /// program of the document can take the edit.
    pub(crate) fn with_selection_named(
        &self,
        mut program: AssistantCadEditProgram,
    ) -> AssistantCadEditProgram {
        let objects = self.selected_objects();
        if objects.is_empty() || !self.component_is_closed() {
            return program;
        }
        let named = (program.operations.iter_mut())
            .filter_map(AssistantCadEditOperation::grouped_selector_mut)
            .filter(|selector| matches!(selector, AssistantCadEntitySelector::CurrentSelection {}));
        let parts = (objects.occurrences.iter()).map(|path| path.root_occurrence().0);
        let parts = parts.collect::<BTreeSet<_>>();
        for selector in named {
            *selector = AssistantCadEntitySelector::Roots {
                occurrence_ids: parts.iter().copied().collect(),
                group_ids: objects.groups.iter().map(|id| id.0).collect(),
            };
        }
        program
    }

    pub fn plan_assistant_cad_edit_program(
        &self,
        program: &AssistantCadEditProgram,
    ) -> Result<CommandBatch, Box<AssistantRejectionDiagnostic>> {
        // A selected group is all its parts, the hidden ones too: moved without them it
        // would fall apart.
        let snapshot = self.document.current();
        let mut selected = self.selected_occurrence_ids();
        selected.extend(group_parts(&snapshot, &self.selection.groups).map(Occurrence::id));
        ketchup_application::plan_assistant_cad_edit_program(
            &self.document,
            &selected,
            &self.exact.topology_results,
            program,
        )
    }

    pub(crate) fn derive_assistant_cad_edit_proposal(
        &self,
        program: &AssistantCadEditProgram,
    ) -> AssistantPlanningResult<Proposal> {
        let target = format!("document:{}", self.document.current().document_id().0);
        let batch = self.plan_assistant_cad_edit_program(program)?;
        self.document
            .prepare_proposal_with_context(batch, ProposalContext::local_assistant_model())
            .map_err(|error| {
                assistant_proposal_prepare_rejection(error, "cad_edit_program", &target)
            })
    }

    pub fn prepare_general_finish(
        &mut self,
        locator: TopologicalPickLocator,
        kind: GeneralFinishKind,
        amount_mm: f64,
    ) -> bool {
        if !amount_mm.is_finite() || amount_mm <= 0.0 || !self.select_topological_locator(locator) {
            return false;
        }
        self.clear_ephemeral_edit_state();
        self.active_tool = match kind {
            GeneralFinishKind::Shell => ActiveTool::Shell,
            GeneralFinishKind::Fillet => ActiveTool::Fillet,
            GeneralFinishKind::Chamfer => ActiveTool::Chamfer,
        };
        self.value_box.input = amount_mm.to_string();
        self.refresh_general_finish_preview()
    }

    pub fn confirm_general_finish(&mut self) -> bool {
        // A scripted step answers in the same call.
        self.wait_for_program_evaluation();
        self.confirm_general_finish_preview()
    }

    /// Plans and commits one typed CAD program as one undo step, the way the
    /// MCP `edit propose` + `commit` pair does; lets headless tests build models.
    #[cfg(feature = "testing")]
    pub fn headless_apply_cad_program(
        &mut self,
        program: &AssistantCadEditProgram,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let proposal = self
            .derive_assistant_cad_edit_proposal(program)
            .map_err(|diagnostic| ketchup_rejection::Rejection::from(*diagnostic))?;
        self.commit_verified_proposal_with_work_recovery(&proposal)?;
        Ok(())
    }

    /// Applies `batch` as one undo step, as a drawing tool does: a program keeps the document.
    /// Headless tests put outlines and solids into an open document with it.
    #[cfg(feature = "testing")]
    pub fn headless_apply_batch(&mut self, batch: &CommandBatch) -> bool {
        let applied = self.apply_drawing_batch(batch, true);
        self.reconcile_selection();
        applied
    }

    /// Runs the named validators (every validator when `validators` is empty)
    /// read-only, with the evidence MCP `validate` and the validator section in the dock read.
    #[cfg(feature = "testing")]
    pub fn headless_validation_context(
        &mut self,
        validators: &[&'static str],
    ) -> serde_json::Value {
        let snapshot = self.document.current();
        self.rebind_exact_results(&snapshot);
        let selection = AssistantValidationSelection {
            mode: if validators.is_empty() { "all" } else { "only" },
            requested: if validators.is_empty() {
                ASSISTANT_VALIDATOR_IDS.into_iter().collect()
            } else {
                validators.iter().copied().collect()
            },
            unknown: Vec::new(),
        };
        self.validation_context(&snapshot, &self.exact.results, &selection)
    }
}
