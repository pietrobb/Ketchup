//! Committing the solid tools that add one feature to a part: Fillet, Chamfer,
//! Shell, Revolve, Offset, Sweep and Loft. The exact worker builds the result first
//! (review R1223og-PP-1).
use crate::*;

impl KetchupApp {
    /// Commits `batch`, which gives `definition_id` a new exact result, as one
    /// Undo step once the exact worker has built that result. A refusal is
    /// shown and commits nothing.
    pub(crate) fn commit_solid_batch(
        &mut self,
        batch: &CommandBatch,
        definition_id: DefinitionId,
    ) -> bool {
        let committed = self
            .document
            .preview_batch(batch)
            .map_err(|error| failed("solid_batch.preview", error))
            .and_then(|snapshot| {
                let candidate = self.evaluate_candidate(snapshot.clone(), definition_id)?;
                self.commit_candidate(&snapshot, candidate.as_ref(), |document| {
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
        self.active_tool = ActiveTool::Select;
        self.value_box.input.clear();
        self.status_key = "status-ready";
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

#[cfg(test)]
#[path = "finish_commit_tests.rs"]
mod tests;
