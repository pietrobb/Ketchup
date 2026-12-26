//! The warnings `open` answers with.

use std::path::Path;

use ketchup_model::persistence::{FilePersistenceError, LoadNotice};
use serde_json::{Value, json};

/// The warning `open` answers for one thing the open did other than read the
/// file as it is.
pub(super) fn of(
    notice: &LoadNotice,
    set_aside: Option<std::result::Result<&Path, &FilePersistenceError>>,
) -> Value {
    match (notice, set_aside) {
        (LoadNotice::OpenedBackup { path }, _) => json!({
            "kind": "opened_backup",
            "message": format!(
                "this file could not be opened; its backup {} opened in its place and must be \
                 saved under a new path",
                path.display()
            ),
            "path": path.display().to_string(),
        }),
        (LoadNotice::OpenedWorkRecovery { path }, _) => json!({
            "kind": "opened_work_recovery",
            "message": format!(
                "the unsaved work of the checkpoint {} opened; save it under a new path to keep it",
                path.display()
            ),
            "path": path.display().to_string(),
        }),
        (LoadNotice::HistoryDiscarded { reason }, _) => json!({
            "kind": "history_discarded",
            "message": format!(
                "the Undo history of this file could not be restored ({reason}); \
                 the document opened with its current revision only"
            ),
        }),
        (LoadNotice::UndoStepsNotRestored { steps }, _) => json!({
            "kind": "undo_steps_not_restored",
            "message": format!(
                "an earlier Kečup saved {steps} Undo steps in this file; Undo is kept only \
                 while a document is open, so the document opened complete without them"
            ),
            "steps": steps,
        }),
        (LoadNotice::WorkRecoveryStepDamaged { reason }, _) => json!({
            "kind": "work_recovery_step_damaged",
            "message": format!(
                "the last edits of the unsaved-work checkpoint could not be read ({reason}); \
                 the work up to the edit before them opened"
            ),
        }),
        (LoadNotice::UnderlayReset { name, reason }, _) => json!({
            "kind": "underlay_reset",
            "message": format!(
                "the underlay {name:?} held what this version no longer takes: {reason}; \
                 saving keeps it so"
            ),
            "underlay": name,
        }),
        (LoadNotice::UnderlayNumbersOfModel { name, count }, _) => json!({
            "kind": "underlay_numbers_of_model",
            "message": format!(
                "{count} dimensions and elevation marks drawn into the underlay {name:?} show the \
                 size of the model now; an earlier Kečup showed the size of the drawing's lines, \
                 which is placed with a scale. Saving keeps it so"
            ),
            "underlay": name,
            "count": count,
        }),
        (LoadNotice::WorkRecoveryUnusable { reason }, Some(Ok(moved))) => json!({
            "kind": "work_recovery_set_aside",
            "message": format!(
                "the unsaved-work checkpoint beside this file could not be used \
                 ({reason}); it was moved to {}",
                moved.display()
            ),
            "path": moved.display().to_string(),
        }),
        // Edits are refused while it stays there.
        (LoadNotice::WorkRecoveryUnusable { reason }, moved) => json!({
            "kind": "work_recovery_not_set_aside",
            "message": format!(
                "the unsaved-work checkpoint beside this file could not be used \
                 ({reason}) and could not be moved aside ({}); the document \
                 cannot be edited until that checkpoint is moved or removed",
                moved.and_then(std::result::Result::err).map_or_else(
                    || "nothing tried to".to_owned(),
                    ToString::to_string
                )
            ),
        }),
    }
}
