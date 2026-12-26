//! A confirmed edit whose exact solid is still being calculated: the window goes on, and
//! the frame that finds the solid done confirms the edit again, this time with the answer
//! (R1223og-PP-17). The tool keeps its preview meanwhile. Esc, and Undo once nothing waits,
//! stop the calculation and another value or selection replaces it; what else is asked for meanwhile
//! is done after it, see `waiting_input`.
use super::exact_candidate::ExactCandidate;
use crate::program_transform::PlannedProgramEdit;
use crate::*;
use std::rc::Rc;

/// The code of the refusal that only says an edit is still being calculated.
const CALCULATING: &str = "exact_candidate.calculating";

/// How often the window looks whether the exact solid is done.
const POLL_INTERVAL: Duration = Duration::from_millis(16);

/// An edit confirmed and waiting for its exact solid.
pub(crate) struct ConfirmingEdit {
    candidate: ExactCandidate,
    since: Instant,
    /// What the edit was confirmed for; anything else means the user moved on.
    confirmed: AwaitedValue,
    /// Whether the value of the value box was confirmed, rather than the preview.
    typed: bool,
    /// The planned edit of the program, when a program owns the document.
    plan: Option<PlannedProgramEdit>,
}

impl KetchupApp {
    /// The evaluation of the solid `definition_id` has in `snapshot`, finished or failed;
    /// `None` when the definition holds no feature. Until it is there this is the refusal
    /// that says so, the caller keeps its preview, and [`Self::poll_confirmation`] confirms
    /// again.
    pub(crate) fn calculated_candidate(
        &mut self,
        snapshot: Snapshot,
        definition_id: DefinitionId,
    ) -> Result<Option<Rc<ExactCandidate>>, Rejection> {
        let source = ketchup_application::evaluation::exact_source(&snapshot);
        self.exact.live.confirmed(&source);
        if let Some(answer) = self.exact.confirmed_answer.take() {
            if answer.source != source {
                return Err(self.catalog.refusal("error-preview-stale"));
            }
            let answer = Rc::new(answer);
            if self.exact.live.asks_for(&source) {
                self.settle_live_preview(&answer);
            }
            return Ok(Some(answer));
        }
        let calculating = |app: &Self| {
            Rejection::new(CALCULATING, RejectionPhase::Evaluation)
                .reason(app.catalog.text("status-exact-calculating"))
        };
        if self.confirms(&source) {
            return Err(calculating(self));
        }
        self.exact.confirming = None;
        if let Some(shown) = self.exact.live.finished(&source) {
            return Ok(Some(shown));
        }
        let candidate = match self.exact.live.hand_over(&source) {
            Some(running) => running,
            None => match ExactCandidate::start(self, snapshot, definition_id)? {
                Some(started) => started,
                None => return Ok(None),
            },
        };
        self.exact.confirming = Some(ConfirmingEdit {
            candidate,
            since: Instant::now(),
            confirmed: self.awaited_value(),
            typed: false,
            plan: None,
        });
        Err(calculating(self))
    }

    /// Whether the edit `source` stands for is confirmed and its solid is being calculated.
    pub(crate) fn confirms(&self, source: &ExactSource) -> bool {
        (self.exact.confirming.as_ref()).is_some_and(|edit| edit.candidate.source == *source)
    }

    /// Notes that what waits for its exact solid is the value of the value box.
    pub(crate) fn confirming_typed_value(&mut self) {
        if let Some(edit) = self.exact.confirming.as_mut() {
            edit.typed = true;
        }
    }

    /// Keeps `planned` for the frame that confirms the edit again, if one waits.
    pub(crate) fn confirming_plan(&mut self, planned: PlannedProgramEdit) {
        if let Some(edit) = self.exact.confirming.as_mut() {
            edit.plan = Some(planned);
        }
    }

    /// Confirms the waiting edit again once its exact solid is done or was given up, and
    /// says whether the edit was made then.
    pub(crate) fn poll_confirmation(&mut self, context: &egui::Context) -> bool {
        let Some(mut edit) = self.exact.confirming.take() else {
            return false;
        };
        // Leaving the tool or ending its gesture ends the edit as well.
        if self.tool_preview.is_none() {
            self.drop_waiting_for_the_choice();
            return false;
        }
        if self.gave_up(&edit) {
            self.digest = self.dropped_edit(&edit.confirmed);
            self.drop_waiting_for_the_choice();
            return false;
        }
        if !edit.candidate.finish(None) {
            let left = (self.exact.confirmation_wait).saturating_sub(edit.since.elapsed());
            if !left.is_zero() {
                self.exact.confirming = Some(edit);
                context.request_repaint_after(POLL_INTERVAL.min(left));
                return false;
            }
            edit.candidate.finish(Some(Duration::ZERO));
        }
        self.exact.confirmed_answer = Some(edit.candidate);
        self.exact.confirmed_plan = edit.plan;
        let confirmed = if edit.typed {
            self.apply_value_input()
        } else {
            self.confirm_shown_preview()
        };
        // Unused when the preview was refused before its solid was asked for.
        self.exact.confirmed_answer = None;
        self.exact.confirmed_plan = None;
        if !confirmed && self.exact.confirming.is_none() {
            self.drop_waiting_for_the_edit();
        }
        // The next frame shows what the edit changed.
        context.request_repaint();
        confirmed
    }

    /// Whether something else was chosen or typed since `edit` was confirmed.
    fn gave_up(&self, edit: &ConfirmingEdit) -> bool {
        edit.confirmed != self.awaited_value()
    }

    /// Whether the edit being calculated is given up at the next look at it.
    pub(crate) fn confirmed_edit_is_given_up(&self) -> bool {
        (self.exact.confirming.as_ref())
            .is_some_and(|edit| self.tool_preview.is_none() || self.gave_up(edit))
    }

    /// Says that the edit confirmed for `given` was given up, by its value or, when it has
    /// none, by its tool.
    fn dropped_edit(&self, given: &AwaitedValue) -> String {
        if !given.input.trim().is_empty() {
            return self.catalog.format(
                "digest-awaited-value-dropped",
                &BTreeMap::from([("value", given.input.clone())]),
            );
        }
        let tool = (CommandRegistry::COMMANDS.iter()).find(|spec| spec.tool == Some(given.tool));
        let name = tool.map_or_else(String::new, |spec| self.catalog.text(spec.label_key));
        self.catalog.format(
            "digest-awaited-edit-dropped",
            &BTreeMap::from([("tool", name)]),
        )
    }

    /// Whether a confirmed edit still waits for its exact solid.
    #[must_use]
    pub fn confirmation_running(&self) -> bool {
        self.exact.confirming.is_some()
    }

    /// Stops calculating a confirmed edit; its preview and value stay open.
    pub(crate) fn cancel_confirmation(&mut self) -> bool {
        let cancelled = self.exact.confirming.take().is_some();
        if cancelled {
            self.status_key = "status-preview";
            self.digest = self.catalog.text("digest-exact-calculation-cancelled");
            self.drop_waiting_for_the_edit();
            // The evaluation stopped was the preview's too: it is shown once calculated anew.
            self.preview_changed();
        }
        cancelled
    }

    /// Shows that an edit is being calculated; false when `refusal` is a real one.
    pub(crate) fn report_calculating(&mut self, refusal: &Rejection) -> bool {
        let calculating = refusal.code() == CALCULATING;
        if calculating {
            self.status_key = "status-exact-calculating";
            self.digest = refusal.reason_text().to_owned();
        }
        calculating
    }
}

/// What the frames after a confirmation do, for the tests that run no frames.
#[cfg(test)]
impl KetchupApp {
    pub(crate) fn confirm_preview_and_wait(&mut self) -> bool {
        self.confirm_preview() || self.wait_for_confirmation()
    }

    pub(crate) fn apply_value_and_wait(&mut self) -> bool {
        self.apply_value_input() || self.wait_for_confirmation()
    }

    pub(crate) fn wait_for_confirmation(&mut self) -> bool {
        let context = egui::Context::default();
        let wait = self.exact.confirmation_wait;
        let mut made = false;
        while let Some(edit) = self.exact.confirming.as_mut() {
            edit.candidate.finish(Some(wait));
            // It is answered: the poll has nothing left to wait for.
            self.exact.confirmation_wait = Duration::ZERO;
            made = self.poll_confirmation(&context);
            self.exact.confirmation_wait = wait;
        }
        made
    }
}
