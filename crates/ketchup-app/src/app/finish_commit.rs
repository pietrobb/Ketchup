//! Committing the solid tools that add one feature to a part: Fillet, Chamfer,
//! Shell, Revolve, Offset and Sweep. The exact worker builds the result first
//! (review R1223og-PP-1).
use super::exact_candidate::ExactCandidate;
use crate::bounds::body_volume_mm3;
use crate::*;
use ketchup_model::tolerance::ROUNDING;

impl KetchupApp {
    /// Commits `batch`, which gives `definition_id` a new exact result, as one
    /// Undo step once the exact worker has built that result. A refusal is
    /// shown and commits nothing.
    pub(crate) fn commit_solid_batch(
        &mut self,
        batch: &CommandBatch,
        definition_id: DefinitionId,
    ) -> bool {
        self.commit_checked_solid_batch(batch, definition_id, |_| Ok(()))
    }

    /// [`Self::commit_solid_batch`], refused as well when `check` refuses the result.
    fn commit_checked_solid_batch(
        &mut self,
        batch: &CommandBatch,
        definition_id: DefinitionId,
        check: impl FnOnce(&ExactCandidate) -> Result<(), Rejection>,
    ) -> bool {
        let committed = self
            .document
            .preview_batch(batch)
            .map_err(|error| failed("solid_batch.preview", error))
            .and_then(|snapshot| {
                let candidate = self.evaluate_candidate(snapshot.clone(), definition_id)?;
                candidate.as_deref().map_or(Ok(()), check)?;
                self.commit_candidate(&snapshot, candidate.as_deref(), |document| {
                    document
                        .apply_batch(batch)
                        .map(drop)
                        .map_err(|error| failed("solid_batch.commit", error))
                })
            });
        if let Err(refusal) = &committed {
            self.report_exact_refusal(refusal);
        }
        committed.is_ok()
    }

    /// Commits the previewed Subtract, Trim, Union, Intersect or Split; `None` when the
    /// preview is another one. A cut that takes nothing away is refused, and then both
    /// bodies and the preview stay.
    pub(crate) fn confirm_solid_tool(&mut self) -> Option<bool> {
        let preview = self.tool_preview.get::<OccurrenceOperationPreview>()?;
        let source = preview.solid_tool_plan.as_ref()?.source.clone();
        let preview = preview.clone();
        let snapshot = self.document.current();
        let uncut_mm3 = (self.exact.results)
            .get_render(&snapshot, source.target_selection.definition_id)
            .filter(|_| source.operation == BooleanOperation::Cut)
            .map(|package| body_volume_mm3(package));
        let nothing = (self.catalog).refusal("digest-solid-tool-removes-nothing");
        let result = source.result_definition_id;
        let joined = (preview.solid_tool_plan.as_ref()).and_then(|plan| match &plan.command {
            CanonicalCommand::ApplySolidTool(plan) => {
                Some(self.joined_bodies_after(&snapshot, plan))
            }
            _ => None,
        });
        let committed = self.commit_checked_solid_batch(&preview.batch, result, |candidate| {
            let removes = uncut_mm3.is_none_or(|uncut_mm3| {
                (candidate.volume_mm3()).is_none_or(|left| uncut_mm3 - left > ROUNDING * uncut_mm3)
            });
            if removes { Ok(()) } else { Err(nothing) }
        });
        if committed {
            if let Some(joined) = joined {
                self.keep_joined_bodies(&joined);
            }
            self.clear_ephemeral_edit_state();
            self.reconcile_selection();
            if let Some(selection) = preview.selection_after {
                self.selection.select_exact(selection, false);
            }
            self.solid_tools.target = None;
            self.status_key = "status-ready";
            self.digest = self.catalog.text(preview.committed_digest_key);
        }
        Some(committed)
    }

    pub(crate) fn confirm_general_finish_preview(&mut self) -> bool {
        if !self.general_finish_preview_is_current() {
            self.tool_preview.close::<GeneralFinishPreview>();
            self.status_key = "error-preview-stale";
            return false;
        }
        // Naming the picked edges needs the program evaluated; the preview
        // stays and the commit runs again once it is ready.
        if self.program_is_planning() {
            self.status_key = "status-program-planning";
            self.digest = self.catalog.text("status-program-planning");
            return false;
        }
        // The preview stays open behind a refusal, so another value can be typed.
        let Some(preview) = self.tool_preview.get::<GeneralFinishPreview>().cloned() else {
            return false;
        };
        let amount_mm = f64::from_bits(preview.plan.amount_mm_bits);
        match self.program_general_finish(&preview.plan.source, amount_mm) {
            Some(Err(error)) => {
                self.report_exact_refusal(&error);
                return false;
            }
            Some(Ok(())) => {}
            None => {
                if !self.commit_solid_batch(&preview.batch, preview.plan.source.definition_id) {
                    return false;
                }
            }
        }
        self.clear_ephemeral_edit_state();
        self.finish_again();
        self.digest = self.catalog.format(
            "digest-general-finish-committed",
            &BTreeMap::from([(
                "amount",
                format_height(f64::from_bits(preview.plan.amount_mm_bits)),
            )]),
        );
        self.note_changed_copies_of([&preview.plan.source.definition_id]);
        true
    }
}
