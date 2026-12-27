//! The exact solid an open tool previews, calculated in the background while the user picks,
//! drags or types (R1223og-PP-G1). It is one for all tools: a tool says that its preview
//! changed with [`KetchupApp::preview_changed`], and once the value rests, the solid of
//! [`KetchupApp::previewed_edit`] is calculated. One evaluation runs at a time, and the last
//! solid finished stays shown until a newer one is there. Enter commits the solid shown, or
//! goes on waiting for the one being calculated, see `exact_confirmation`.
use super::exact_candidate::ExactCandidate;
use super::sweep_tool::SweepPreview;
use crate::drawn_shape::DrawnShapePreview;
use crate::*;
use std::mem::Discriminant;
use std::rc::Rc;

/// How long a value rests before its solid is asked for. A drag plans no edit twice and starts
/// no evaluation at each of its steps.
const REST: Duration = Duration::from_millis(150);

/// How often the window looks whether the solid being calculated is done.
const POLL_INTERVAL: Duration = Duration::from_millis(16);

/// What the preview was made for; anything else ends it.
#[derive(PartialEq)]
struct Basis {
    document_id: DocumentId,
    revision: u64,
    preview: Option<Discriminant<ToolPreview>>,
    primary: Option<SelectionId>,
    picks: Vec<(SelectionId, SnapshotBoundTopologicalSelection)>,
}

impl Basis {
    /// Whether `other` is the same tool at work on the same document, whatever is picked.
    fn same_tool(&self, other: &Self) -> bool {
        (self.document_id, self.revision, self.preview)
            == (other.document_id, other.revision, other.preview)
    }
}

#[derive(Default)]
pub(crate) struct LiveExactPreview {
    basis: Option<Basis>,
    /// When the value has rested long enough.
    due: Option<Instant>,
    /// The edit the tool previews; `None` while its value rests.
    asked: Option<ExactSource>,
    /// The same, while the worker is busy with another one.
    wanted: Option<(Snapshot, DefinitionId)>,
    /// It is never cancelled because the value changed: each cancel ends a worker process.
    running: Option<ExactCandidate>,
    /// The last solid finished.
    shown: Option<Rc<ExactCandidate>>,
    /// The last edit that cannot be built and why, in the user's language.
    refused: Option<(ExactSource, Rejection)>,
    /// What the status line was last told about the open preview.
    said: String,
}

/// How far the solid of the open preview is.
#[derive(Debug)]
pub(crate) enum LivePreviewState<'a> {
    Idle,
    Calculating,
    Ready,
    Refused(&'a Rejection),
}

impl LiveExactPreview {
    pub(crate) fn state(&self) -> LivePreviewState<'_> {
        if let Some(asked) = &self.asked {
            if let Some((_, refusal)) =
                (self.refused.as_ref()).filter(|(source, _)| source == asked)
            {
                return LivePreviewState::Refused(refusal);
            }
            if (self.shown.as_ref()).is_some_and(|shown| shown.source == *asked) {
                return LivePreviewState::Ready;
            }
        }
        if self.running.is_some() || self.wanted.is_some() || self.due.is_some() {
            LivePreviewState::Calculating
        } else {
            LivePreviewState::Idle
        }
    }

    pub(crate) fn asks_for(&self, source: &ExactSource) -> bool {
        self.asked.as_ref() == Some(source)
    }

    /// The last solid beside a refused value would lie.
    fn refuse(&mut self, source: ExactSource, refusal: Rejection) {
        self.refused = Some((source, refusal));
        self.shown = None;
    }

    /// The solid `source` stands for, if it is finished.
    pub(crate) fn finished(&self, source: &ExactSource) -> Option<Rc<ExactCandidate>> {
        self.shown.clone().filter(|shown| shown.source == *source)
    }

    /// Notes that the solid `source` stands for is confirmed: its answer is the one of the
    /// preview too, which asks for nothing more.
    pub(crate) fn confirmed(&mut self, source: &ExactSource) {
        self.due = None;
        self.wanted = None;
        if self.basis.is_some() {
            self.asked = Some(source.clone());
        }
    }

    /// Notes that the document went on to `revision` without changing the part previewed.
    pub(crate) fn follow(&mut self, revision: u64) {
        if let Some(basis) = &mut self.basis {
            basis.revision = revision;
        }
    }

    /// The evaluation of the solid `source` stands for, if it runs, for the edit just
    /// confirmed. Any other one is given up, so that the edit does not wait for it.
    pub(crate) fn hand_over(&mut self, source: &ExactSource) -> Option<ExactCandidate> {
        self.running.take().filter(|run| run.source == *source)
    }

    /// Ends the preview and what is calculated for it.
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }
}

impl KetchupApp {
    /// Notes that the open tool shows another edit now. Its solid is calculated once the
    /// value has rested a moment.
    pub(crate) fn preview_changed(&mut self) {
        let basis = self.live_preview_basis();
        let live = &mut self.exact.live;
        if !(live.basis.as_ref()).is_some_and(|before| before.same_tool(&basis)) {
            live.clear();
        }
        live.basis = Some(basis);
        live.asked = None;
        live.wanted = None;
        live.due = Some(Instant::now() + REST);
    }

    /// The document as the open tool previews it and the shape the edit changes; `None` for a
    /// tool that shows no exact solid before it is confirmed.
    fn previewed_edit(&self) -> Result<Option<(Snapshot, DefinitionId)>, Rejection> {
        if self.previews_face_offset() {
            return Ok(self.face_offset_edit());
        }
        if let Some(preview) = self.tool_preview.get::<DrawnShapePreview>() {
            return self.previewed_drawn_shape(preview);
        }
        let finish = (self.tool_preview.get::<GeneralFinishPreview>())
            .map(|preview| (&preview.batch, preview.plan.source.definition_id));
        let sweep = (self.tool_preview.get::<SweepPreview>())
            .map(|preview| (&preview.batch, preview.definition_id));
        let Some((batch, definition_id)) = finish.or(sweep) else {
            return Ok(None);
        };
        // Without a worker the edit is applied unchecked.
        if self.exact.worker_path.is_none() {
            return Ok(None);
        }
        let snapshot = (self.document.preview_batch(batch))
            .map_err(|error| failed("live_preview.edit", error))?;
        Ok(Some((snapshot, definition_id)))
    }

    fn live_preview_basis(&self) -> Basis {
        let document = self.document.current();
        Basis {
            document_id: document.document_id(),
            revision: document.revision_id(),
            preview: self.tool_preview.as_ref().map(std::mem::discriminant),
            primary: self.selection.primary.clone(),
            picks: self.selection.topological.clone(),
        }
    }

    /// Goes on calculating `candidate`, whose confirmation was taken back, when it is what the
    /// open preview shows; the solid is announced once it is there.
    pub(crate) fn go_on_as_live_preview(&mut self, candidate: ExactCandidate) {
        if self.live_preview_stands() && self.exact.live.asks_for(&candidate.source) {
            self.exact.live.running = Some(candidate);
        } else {
            self.preview_changed();
        }
        self.exact.live.said.clone_from(&self.digest);
    }

    fn live_preview_stands(&self) -> bool {
        self.exact.live.basis.as_ref() == Some(&self.live_preview_basis())
    }

    /// Whether the solid of a preview is being calculated.
    #[must_use]
    pub fn live_preview_runs(&self) -> bool {
        self.exact.live.running.is_some()
    }

    /// Whether the solid of the value typed or dragged last is there; until then the one
    /// before stays shown.
    #[must_use]
    pub fn live_preview_is_ready(&self) -> bool {
        self.live_preview_stands() && matches!(self.exact.live.state(), LivePreviewState::Ready)
    }

    /// The volume of the solid drawn in place of the committed one.
    #[must_use]
    pub fn live_preview_volume_mm3(&self) -> Option<f64> {
        self.live_preview_solid()?.volume_mm3()
    }

    /// Takes over a finished solid and starts the one asked for once the worker is free.
    pub(crate) fn poll_live_preview(&mut self, context: &egui::Context) {
        if self.exact.live.basis.is_none() {
            return;
        }
        if !self.live_preview_stands() {
            self.exact.live.clear();
            return;
        }
        let live = &mut self.exact.live;
        if (live.running.as_mut()).is_some_and(|running| running.finish(None))
            && let Some(finished) = live.running.take()
        {
            self.settle_live_preview(&Rc::new(finished));
        }
        if (self.exact.live.due).is_some_and(|due| Instant::now() >= due) {
            self.exact.live.due = None;
            self.ask_for_previewed_edit();
        }
        let live = &mut self.exact.live;
        if live.running.is_none()
            && let Some((snapshot, definition_id)) = live.wanted.take()
        {
            let source = ketchup_application::evaluation::exact_source(&snapshot);
            match ExactCandidate::start(self, snapshot, definition_id) {
                Ok(started) => self.exact.live.running = started,
                Err(error) => {
                    let refusal = self.catalog.refusal("error-exact-no-result");
                    self.exact.live.refuse(source, refusal.caused_by(error));
                    self.report_live_state();
                }
            }
        }
        let live = &self.exact.live;
        let wait = if live.running.is_some() {
            Some(POLL_INTERVAL)
        } else {
            (live.due).map(|due| due.saturating_duration_since(Instant::now()))
        };
        if let Some(wait) = wait {
            // egui takes a frame off the delay; the interval alone would be now.
            let frame = Duration::from_secs_f32(context.input(|input| input.predicted_dt));
            context.request_repaint_after(frame + wait);
        }
    }

    /// Asks for the solid of the open preview; one that is calculated, shown or refused
    /// already starts nothing.
    fn ask_for_previewed_edit(&mut self) {
        let (snapshot, definition_id) = match self.previewed_edit() {
            Ok(Some(edit)) => edit,
            Ok(None) => return self.exact.live.clear(),
            Err(error) => {
                ketchup_rejection::log!("no exact preview: {}", error.causes().join(": "));
                return self.exact.live.clear();
            }
        };
        let source = ketchup_application::evaluation::exact_source(&snapshot);
        let confirmed = self.confirms(&source);
        let live = &mut self.exact.live;
        live.asked = Some(source.clone());
        let known = confirmed
            || (live.running.as_ref()).is_some_and(|running| running.source == source)
            || !matches!(
                live.state(),
                LivePreviewState::Calculating | LivePreviewState::Idle
            );
        if !known {
            live.wanted = Some((snapshot, definition_id));
        }
        if matches!(live.state(), LivePreviewState::Refused(_)) {
            live.shown = None;
        }
        self.report_live_state();
    }

    /// Keeps a finished evaluation: its solid is shown, or its refusal, if it still is what
    /// is asked for. The solid of a value the user has left meanwhile is shown until the
    /// newer one is there.
    pub(crate) fn settle_live_preview(&mut self, finished: &Rc<ExactCandidate>) {
        let asked = self.exact.live.asks_for(&finished.source);
        match self.candidate_refusal(finished) {
            None => {
                let live = &mut self.exact.live;
                if asked || matches!(live.state(), LivePreviewState::Calculating) {
                    live.shown = Some(Rc::clone(finished));
                }
            }
            Some(refusal) if asked => {
                self.exact.live.refuse(finished.source.clone(), refusal);
            }
            Some(_) => {}
        }
        if asked {
            self.report_live_state();
        }
    }

    /// Says that the solid is calculated, what is shown now or why it cannot be built. A
    /// Push/Pull goes on naming its distance. Only a refusal replaces what something else said
    /// meanwhile, such as why a click took nothing.
    fn report_live_state(&mut self) {
        let moves_a_face = self.previews_face_offset();
        let names_distance = moves_a_face || self.has_drawn_shape_preview();
        let said_last = self.digest == self.exact.live.said;
        match self.exact.live.state() {
            LivePreviewState::Refused(refusal) => {
                let refusal = refusal.clone();
                if moves_a_face {
                    self.report_face_offset_failure(&refusal);
                } else {
                    self.report_exact_refusal(&refusal);
                }
            }
            LivePreviewState::Calculating if !names_distance && said_last => {
                self.digest = self.catalog.text("status-exact-calculating");
            }
            LivePreviewState::Ready if !names_distance && said_last => {
                return self.report_previewed_solid();
            }
            LivePreviewState::Calculating | LivePreviewState::Ready | LivePreviewState::Idle => {
                return;
            }
        }
        self.exact.live.said.clone_from(&self.digest);
    }

    /// Names the size of the fillet, chamfer or shell or the length of the sweep previewed, or
    /// says that nobody can show or check it.
    pub(crate) fn report_previewed_solid(&mut self) {
        let checked = self.exact.worker_path.is_some();
        self.digest = if let Some(preview) = self.tool_preview.get::<GeneralFinishPreview>() {
            let key = if checked {
                "digest-general-finish-live"
            } else {
                "digest-general-finish-unchecked"
            };
            let amount = format_height(f64::from_bits(preview.plan.amount_mm_bits));
            (self.catalog).format(key, &BTreeMap::from([("amount", amount)]))
        } else if let Some(preview) = self.tool_preview.get::<SweepPreview>() {
            let key = if checked {
                "digest-sweep-live"
            } else {
                "digest-sweep-unchecked"
            };
            self.sweep_digest(key, preview.length_mm)
        } else {
            return;
        };
        self.exact.live.said.clone_from(&self.digest);
    }

    /// The solid drawn in place of the committed one. A Push/Pull of a face draws the face
    /// swept to where the pointer is instead of a solid of another distance.
    pub(crate) fn live_preview_solid(&self) -> Option<&Rc<ExactCandidate>> {
        let live = &self.exact.live;
        let shown = live.shown.as_ref()?;
        (self.live_preview_stands()
            && (!self.previews_face_offset()
                || matches!(live.state(), LivePreviewState::Ready) && self.has_preview()))
        .then_some(shown)
    }

    /// Shows the value as it is typed. One that does not read yet keeps the last preview.
    pub(crate) fn preview_typed_value(&mut self) {
        match self.active_tool {
            ActiveTool::PlanarOffset => {
                self.refresh_planar_offset_preview();
            }
            ActiveTool::Revolve => {
                self.refresh_revolve_preview();
            }
            ActiveTool::Shell | ActiveTool::Fillet | ActiveTool::Chamfer
                if parse_distance_mm(&self.value_box.input, self.window.decimal)
                    .is_some_and(|amount_mm| amount_mm > 0.0) =>
            {
                self.refresh_general_finish_preview();
            }
            _ => {}
        }
    }
}

/// What the frames after a request do, for the tests that run no frames.
#[cfg(test)]
impl LiveExactPreview {
    pub(crate) fn running_source(&self) -> Option<&ExactSource> {
        self.running.as_ref().map(|running| &running.source)
    }
}

#[cfg(test)]
impl KetchupApp {
    /// Takes over what is calculated, waiting for it at most this long.
    fn finish_live_preview(&mut self, wait: Duration) {
        let running = self.exact.live.running.take();
        let mut running = running.expect("a solid is calculated");
        running.finish(Some(wait));
        self.settle_live_preview(&Rc::new(running));
    }

    /// What a worker that does not answer in time leaves behind.
    pub(crate) fn time_out_live_preview(&mut self) {
        self.finish_live_preview(Duration::ZERO);
    }

    pub(crate) fn live_preview_is_idle(&self) -> bool {
        let live = &self.exact.live;
        matches!(live.state(), LivePreviewState::Idle) && live.shown.is_none()
    }

    pub(crate) fn live_preview_package(
        &self,
        definition_id: DefinitionId,
    ) -> Option<Arc<ExactBodyPackage>> {
        self.live_preview_solid()?.package(definition_id)
    }

    /// Ends the rest of the value asked for, so that the next look at it starts it.
    pub(crate) fn start_live_preview_now(&mut self) {
        if let Some(due) = self.exact.live.due.as_mut() {
            *due = Instant::now();
        }
        self.poll_live_preview(&egui::Context::default());
    }

    pub(crate) fn wait_for_live_preview(&mut self) {
        self.start_live_preview_now();
        while self.live_preview_runs() {
            self.finish_live_preview(Duration::from_secs(60));
            self.start_live_preview_now();
        }
    }
}

#[cfg(test)]
#[path = "live_exact_preview_tests.rs"]
mod tests;
