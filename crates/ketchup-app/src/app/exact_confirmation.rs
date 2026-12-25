//! A confirmed edit whose exact solid is still being calculated: the window goes on, and
//! the frame that finds the solid done confirms the edit again, this time with the answer
//! (R1223og-PP-17). The tool keeps its preview meanwhile. Esc and Undo stop the
//! calculation, another value or selection replaces it, a click in the model waits its
//! turn and a command given meanwhile runs after the edit.
use super::exact_candidate::{ExactCandidate, candidate_rejection};
use crate::program_transform::PlannedProgramEdit;
use crate::*;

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
    /// The command given meanwhile.
    then: Option<AppCommand>,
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
    ) -> Result<Option<ExactCandidate>, Rejection> {
        let source = ketchup_application::evaluation::exact_source(&snapshot);
        if let Some(answer) = self.exact.confirmed_answer.take() {
            return if answer.source == source {
                Ok(Some(answer))
            } else {
                Err(candidate_rejection(
                    "the preview changed while it was evaluated",
                ))
            };
        }
        let calculating = |app: &Self| {
            Rejection::new(CALCULATING, RejectionPhase::Evaluation)
                .reason(app.catalog.text("status-exact-calculating"))
        };
        if (self.exact.confirming.as_ref()).is_some_and(|edit| edit.candidate.source == source) {
            return Err(calculating(self));
        }
        self.exact.confirming = None;
        // A Push/Pull of a face has its preview evaluated while it is dragged.
        self.push_pull.face_offset_preview_due = None;
        let shown = (self.push_pull.face_offset_evaluation.take())
            .filter(|shown| shown.source == source && shown.failure.is_none());
        let candidate = match shown {
            Some(shown) => shown,
            None => match ExactCandidate::start(self, snapshot, definition_id)? {
                Some(started) => started,
                None => return Ok(None),
            },
        };
        if candidate.ready {
            return Ok(Some(candidate));
        }
        self.exact.confirming = Some(ConfirmingEdit {
            candidate,
            since: Instant::now(),
            confirmed: self.awaited_value(),
            typed: false,
            plan: None,
            then: None,
        });
        Err(calculating(self))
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
            return false;
        }
        if edit.confirmed != self.awaited_value() {
            self.digest = self.catalog.format(
                "digest-awaited-value-dropped",
                &BTreeMap::from([("value", edit.confirmed.input)]),
            );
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
        if let Some(command) = edit.then.filter(|_| confirmed) {
            self.dispatch_command(command);
        }
        // The next frame shows what the edit changed.
        context.request_repaint();
        confirmed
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
        }
        cancelled
    }

    /// Takes a command given while a confirmed edit is calculated: Esc and Undo stop the
    /// edit, any other waits for it, so that it finds the edit in the document. Looking
    /// around does not wait.
    pub(crate) fn confirmation_takes_command(&mut self, command: AppCommand) -> bool {
        use AppCommand as C;
        match command {
            _ if self.exact.confirming.is_none() => false,
            C::Undo | C::Deselect => self.cancel_confirmation(),
            C::View(_)
            | C::ViewIso
            | C::ViewTop
            | C::ViewBottom
            | C::ViewFront
            | C::ViewBack
            | C::ViewRight
            | C::ViewLeft
            | C::ViewShaded
            | C::ViewProjection
            | C::HomeView
            | C::PreviousView
            | C::ZoomFit
            | C::ZoomSelection
            | C::CenterSelection
            | C::ZoomIn
            | C::ZoomOut
            | C::Shortcuts
            | C::About => false,
            command => {
                if let Some(edit) = self.exact.confirming.as_mut() {
                    edit.then = Some(command);
                }
                true
            }
        }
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
