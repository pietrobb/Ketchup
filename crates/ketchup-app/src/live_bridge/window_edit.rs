//! A pattern the window confirms is the typed CAD operation an MCP client
//! would send: `apply_and_verify` on a bridge without a socket, so the window
//! gets the same planner, copy names, limits, exact check and one Undo step.
//! Confirming only queues it; the next frame starts it and later frames poll.
//! Edits confirmed while an earlier one runs wait their turn, and Esc cancels
//! the running one and drops those waiting.
use super::plugin_menu::rejection_reason;
use super::window_request::{Polled, WindowRequest};
use super::*;
use crate::app::hole::HoleSpec;
use crate::program_transform::named_roots;
use crate::{EditContext, GroupId, InstancePath, ObjectSet, PickedObject};
use ketchup_application::copies::CopySource;
use ketchup_interaction::{Ray, Vec3};
use ketchup_model::document::DefinitionId;

/// How an edit confirmed while an earlier one ran is picked again on the
/// document that one left, whose faces belong to the earlier edit.
pub(crate) enum Repick {
    Hole {
        ray: Ray,
        /// The point its mark showed.
        at: Option<Vec3>,
        spec: HoleSpec,
    },
}

/// The edit a confirmed preview hands to the bridge.
struct QueuedEdit {
    /// The document the edit was confirmed on.
    expected: Stamp,
    program: AssistantCadEditProgram,
    repick: Option<Repick>,
    /// The digest the window shows once the edit is published.
    committed_digest_key: &'static str,
    copy: Option<QueuedCopy>,
}

/// An edit that copies what is selected; the copies end up selected instead.
struct QueuedCopy {
    selected: ObjectSet,
    edit_context: Vec<EditContext>,
    /// What the copies do not have, for the digest.
    note: String,
    /// The parts one copy is made of, in the order they are copied.
    parts: Vec<OccurrenceId>,
}

/// What the status line says once a running edit is published.
pub(crate) struct Committed {
    digest_key: &'static str,
    /// The shape the edit changes: every copy made from it changes with it.
    definition_id: Option<DefinitionId>,
}

/// The one shape `program` changes, when it is an edit of a shape and not of places.
fn edited_shape(program: &AssistantCadEditProgram) -> Option<DefinitionId> {
    match program.operations[..] {
        [
            AssistantCadEditOperation::DrillHoles { definition_id, .. }
            | AssistantCadEditOperation::DraftFaces { definition_id, .. },
        ] => Some(DefinitionId(definition_id)),
        _ => None,
    }
}

#[derive(Default)]
pub(crate) struct WindowEdits {
    /// Confirmed and not started yet, oldest first: four quick holes are four.
    queued: VecDeque<QueuedEdit>,
    run: Option<WindowRequest<Committed>>,
    /// What the running edit copies, and the document it started from.
    copying: Option<(QueuedCopy, Snapshot)>,
    /// The document the running edit started from.
    running_from: u64,
    /// Mutation epochs the window's own edits moved the document through with
    /// nothing else in between, oldest first. An edit confirmed at one of them
    /// applies to the document the last one left; any other change since it
    /// was confirmed makes it stale.
    chain: Vec<u64>,
}

impl WindowEdits {
    pub(crate) fn is_running(&self) -> bool {
        !self.queued.is_empty() || self.run.is_some()
    }

    /// Cancels the running edit and drops the waiting ones; false when there
    /// was none.
    pub(crate) fn cancel(&mut self) -> bool {
        let waiting = !self.queued.is_empty();
        self.queued.clear();
        if let Some(run) = &self.run {
            run.cancel();
        }
        waiting || self.run.is_some()
    }
}

#[cfg(test)]
impl KetchupApp {
    /// Frames until the window edits are answered; fails after a minute with
    /// the status line, instead of guessing how long the bridge needs.
    pub(crate) fn finish_window_edit(&mut self) {
        let context = egui::Context::default();
        let deadline = Instant::now() + Duration::from_secs(60);
        while self.live.edits.is_running() {
            assert!(
                Instant::now() < deadline,
                "the window edit was not delivered: {}",
                self.digest
            );
            self.poll_window_edit(&context);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
}

impl KetchupApp {
    /// Queues `operation` as one CAD edit of the document as it is now. While
    /// an earlier window edit runs it waits for it and then applies to the
    /// document that edit left, picked again by `repick` when it names faces.
    pub(crate) fn queue_window_edit(
        &mut self,
        operation: AssistantCadEditOperation,
        committed_digest_key: &'static str,
        repick: Option<Repick>,
    ) {
        let copy = operation.copied().map(|selector| {
            let source = self.selected_copy_source().ok();
            let copied = named_roots(selector)
                .and_then(|roots| CopySource::new(&self.document.current(), roots).ok());
            QueuedCopy {
                parts: copied.map_or_else(Vec::new, |copied| copied.members().collect()),
                selected: self.selected_objects(),
                edit_context: self.selection.edit_context.clone(),
                note: source.map_or_else(String::new, |source| self.joints_left_note(&source)),
            }
        });
        self.live.edits.queued.push_back(QueuedEdit {
            expected: self.live_bridge_stamp(),
            program: AssistantCadEditProgram {
                operations: vec![operation],
            },
            repick,
            committed_digest_key,
            copy,
        });
        self.status_key = "status-exact-pending";
    }

    /// Starts the next queued window edit and drives a running one; taken out
    /// of the app meanwhile, so it is not a busy reason for its own publication.
    pub(crate) fn poll_window_edit(&mut self, context: &egui::Context) {
        if self.live.edits.run.is_none()
            && let Some(edit) = self.live.edits.queued.pop_front()
        {
            let QueuedEdit {
                expected,
                mut program,
                repick,
                committed_digest_key,
                copy,
            } = edit;
            let current = self.live_bridge_stamp();
            let before = self.document.current();
            let edits = &mut self.live.edits;
            let follows = edits.chain.last() == Some(&current.mutation_epoch)
                && edits.chain.contains(&expected.mutation_epoch);
            edits.running_from = current.mutation_epoch;
            edits.copying = copy.map(|copy| (copy, before));
            if follows
                && current.mutation_epoch != expected.mutation_epoch
                && let Some(Repick::Hole { ray, at, spec }) = repick
            {
                let Some(operation) = self.hole_on_ray(ray, at, &spec) else {
                    self.digest = self.catalog.text("digest-hole-face-required");
                    self.finish_window_edit_turn();
                    return;
                };
                program.operations = vec![operation];
            }
            let committed = Committed {
                digest_key: committed_digest_key,
                definition_id: edited_shape(&program),
            };
            let request = ApplyAndVerifyRequest {
                expected: Some(if follows { current } else { expected }),
                selection: None,
                program,
                validators: Vec::new(),
                timeout_ms: DEFAULT_APPLY_VERIFY_TIMEOUT_MS,
                save: None,
                strict: false,
            };
            let run = WindowRequest::start(self, context, committed, |runner, app, queued| {
                runner.start_queued_apply_and_verify(
                    app,
                    context,
                    queued.id,
                    queued.reply,
                    queued.cancelled,
                    request,
                    false,
                );
            });
            self.live.edits.run = Some(run);
        }
        let Some(run) = self.live.edits.run.take() else {
            return;
        };
        self.digest = match run.poll(self, context) {
            Polled::Running(run) => {
                self.live.edits.run = Some(run);
                return;
            }
            Polled::Answered(committed, Ok(_)) => {
                let edits = &mut self.live.edits;
                if edits.chain.last() != Some(&edits.running_from) {
                    edits.chain = vec![edits.running_from];
                }
                edits.chain.push(self.document.mutation_epoch());
                let copying = self.live.edits.copying.take();
                let note = copying.map_or_else(String::new, |(copy, before)| {
                    self.keep_originals_of_queued(&copy.parts, &before);
                    self.select_copies(copy, &before)
                });
                self.digest = self.catalog.text(committed.digest_key) + &note;
                if let Some(definition_id) = committed.definition_id {
                    self.note_changed_copies_of([&definition_id]);
                }
                std::mem::take(&mut self.digest)
            }
            Polled::Answered(_, Err(refusal)) if refusal["code"] == "request_cancelled" => {
                self.catalog.text("digest-cancelled")
            }
            Polled::Answered(_, Err(refusal)) => self.window_edit_refused(&refusal),
            Polled::Disconnected(_) => self.window_edit_refused(&rejection_result(
                "apply_and_verify_worker_disconnected",
                None,
            )),
        };
        self.finish_window_edit_turn();
    }

    fn window_edit_refused(&self, refusal: &serde_json::Value) -> String {
        self.catalog.format(
            "digest-exact-refused",
            &BTreeMap::from([("reason", rejection_reason(refusal))]),
        )
    }

    /// Keeps which of `parts` each part added to `before` is a copy of: they are copied in their
    /// order, once for each place.
    fn keep_originals_of_queued(&mut self, parts: &[OccurrenceId], before: &Snapshot) {
        let after = self.document.current();
        let made = (after.occurrences().map(|part| part.id()))
            .filter(|id| before.occurrence(*id).is_none())
            .collect::<BTreeSet<_>>();
        if !parts.is_empty() && made.len().is_multiple_of(parts.len()) {
            let originals = made.into_iter().zip(parts.iter().copied().cycle());
            self.keep_originals_of_copies(before, &originals.collect());
        }
    }

    /// Selects what an edit added to `before`, unless something else was selected since it was
    /// queued. Returns what the digest adds.
    fn select_copies(&mut self, copy: QueuedCopy, before: &Snapshot) -> String {
        if copy.edit_context == self.selection.edit_context
            && copy.selected == self.selected_objects()
        {
            let after = self.document.current();
            // What lies in a new group is selected with it.
            let old_group = |id: Option<GroupId>| id.is_none_or(|id| before.group(id).is_some());
            let groups = after
                .groups()
                .filter(|group| before.group(group.id()).is_none() && old_group(group.parent()))
                .map(|group| PickedObject::Group(group.id()));
            let parts = after
                .occurrences()
                .filter(|part| before.occurrence(part.id()).is_none() && old_group(part.parent()))
                .map(|part| PickedObject::Occurrence(InstancePath::root(part.id())));
            let made: Vec<_> = groups.chain(parts).collect();
            if !made.is_empty() {
                self.select_objects(made, false);
            }
        }
        copy.note
    }

    /// After an edit answered: with none waiting, the window is ready again.
    fn finish_window_edit_turn(&mut self) {
        if self.live.edits.queued.is_empty() {
            self.live.edits.chain.clear();
            self.status_key = "status-ready";
        }
    }
}
