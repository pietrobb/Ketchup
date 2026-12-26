//! What the user asks for while a confirmed edit is calculated: it is done after the edit,
//! in the order given, one thing per frame (R1223og-PP-17). A key or a click used to wait
//! behind the blocked window; now the window goes on and they wait here. Esc, Undo and
//! looking around do not wait. When the edit is not made, what was meant for its result (the
//! next tool, a click, a typed value) is left out and the status line says so; saving,
//! exporting, opening and closing are done all the same. Keys pressed while the document is
//! being saved wait here too.
use super::file_activity::runs_on_files;
use crate::*;
use egui::response::Flags;
use std::collections::VecDeque;

/// One thing asked for meanwhile.
pub(crate) enum Waiting {
    Command(AppCommand),
    /// Ctrl+V with what the clipboard held.
    Paste(String),
    /// A document to open in place of this one.
    Open(PathBuf),
    /// The window's X.
    Close,
    /// The primary button in the viewport, as that frame saw it.
    Pointer(Box<PointerFrame>),
    /// A value typed from its first character on, or Enter alone.
    Typed(Vec<egui::Event>),
}

/// What one frame saw of the pointer.
pub(crate) struct PointerFrame {
    pointer: egui::PointerState,
    modifiers: egui::Modifiers,
    time: f64,
    flags: Flags,
    interact: Option<Pos2>,
    camera: CameraViewState,
}

impl PointerFrame {
    /// Neither the press nor the release: only the last one of a drag is needed.
    fn only_moves(&self) -> bool {
        let primary = egui::PointerButton::Primary;
        !self.pointer.button_pressed(primary) && !self.pointer.button_released(primary)
    }
}

#[derive(Default)]
pub(crate) struct WaitingInput {
    queue: VecDeque<Waiting>,
    /// One of them is being done, so that nothing it calls waits again.
    replaying: bool,
    /// The frame one of them was done in last.
    done_in: Option<u64>,
    /// A press in the viewport waits and its release has not come yet.
    press_waits: bool,
    /// Why the edit was not made, until everything after it is done.
    refusal: Option<String>,
}

impl Waiting {
    /// Whether it concerns the document as a whole, whatever became of the edit.
    fn concerns_the_document(&self) -> bool {
        match self {
            Self::Open(_) | Self::Close => true,
            Self::Command(command) => *command == AppCommand::New || runs_on_files(*command),
            Self::Paste(_) | Self::Pointer(_) | Self::Typed(_) => false,
        }
    }

    /// Whether it goes on from the edit: without it, it would hit something else.
    fn goes_on_from_the_edit(&self) -> bool {
        match self {
            Self::Pointer(_) | Self::Typed(_) => true,
            Self::Command(command) => CommandRegistry::spec(*command).tool.is_some(),
            Self::Paste(_) | Self::Open(_) | Self::Close => false,
        }
    }

    /// A value whose Enter has not come yet: the keys after it belong to it.
    fn is_value_being_typed(&self) -> bool {
        matches!(self, Self::Typed(events) if !events.iter().any(confirms))
    }
}

fn confirms(event: &egui::Event) -> bool {
    matches!(
        event,
        egui::Event::Key {
            key: keymap::CONFIRM,
            pressed: true,
            ..
        }
    )
}

/// Whether a text beginning with `first` begins a value for `tool`: no plain key binds a
/// digit, a decimal separator, a sign or an opening bracket. In the Hole tool "M" starts a
/// thread size ("M8 12"), and the text tools take any text.
pub(crate) fn begins_value(tool: ActiveTool, first: char) -> bool {
    first.is_ascii_digit()
        || matches!(first, '.' | ',' | '-' | '+' | '(' | '[')
        || (tool == ActiveTool::Hole && matches!(first, 'M' | 'm'))
        || (tool.takes_text() && !first.is_whitespace())
}

impl KetchupApp {
    /// Whether what is asked for now has to wait for a confirmed edit, or for what was
    /// asked for before it.
    fn input_waits(&self) -> bool {
        let waiting = &self.exact.waiting;
        !waiting.replaying && (self.confirmation_running() || !waiting.queue.is_empty())
    }

    /// Whether an edit the user confirmed is not in the document yet, whatever it waits
    /// for: its exact solid, the evaluation it was typed before, the check of a hole or a
    /// pattern, or the areas of a drawing.
    fn confirmed_edit_is_on_its_way(&self) -> bool {
        let tools = &self.solid_tools;
        self.confirmation_running()
            || self.value_awaits_evaluation()
            || self.live.edits.is_running()
            || self.feature_history_exact_running()
            || tools.drawing_edit_awaits_regions.is_some()
            || tools.area_click_awaits_regions.is_some()
            || !tools.hatch_clicks_await_regions.is_empty()
    }

    /// Keeps `input` for later when it has to wait. What saves, replaces or closes the
    /// document waits for every confirmed edit, not only for one that is calculated.
    pub(crate) fn wait_with(&mut self, input: Waiting) -> bool {
        let waits = self.input_waits()
            || (!self.exact.waiting.replaying
                && input.concerns_the_document()
                && self.confirmed_edit_is_on_its_way());
        if waits {
            self.exact.waiting.queue.push_back(input);
        }
        waits
    }

    /// Keeps the X of the window for later; `true` when it has to wait.
    pub(crate) fn wait_with_close(&mut self) -> bool {
        let waits = (self.exact.waiting.queue.iter()).any(|input| matches!(input, Waiting::Close))
            || self.wait_with(Waiting::Close);
        if waits {
            self.digest = self.catalog.text("digest-close-waits");
        }
        waits
    }

    /// Takes a command given while a confirmed edit is calculated: Esc and Undo stop the
    /// edit, any other waits for it, so that it finds the edit in the document. Looking
    /// around does not wait.
    pub(crate) fn command_waits_for_edit(&mut self, command: AppCommand) -> bool {
        use AppCommand as C;
        match command {
            _ if !self.input_waits() => {
                let input = Waiting::Command(command);
                input.concerns_the_document() && self.wait_with(input)
            }
            C::Undo | C::Deselect if self.confirmation_running() => self.cancel_confirmation(),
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
            command => self.wait_with(Waiting::Command(command)),
        }
    }

    /// The edit was not made and the status line says why: leaves out what was meant to go
    /// on from it, and what followed that and would now hit something else.
    pub(crate) fn drop_waiting_for_the_edit(&mut self) {
        let waiting = &mut self.exact.waiting;
        let mut dropped = false;
        waiting.queue.retain(|input| {
            let keep = input.concerns_the_document() || !(dropped || input.goes_on_from_the_edit());
            dropped |= !keep;
            keep
        });
        waiting.press_waits = false;
        if dropped {
            self.digest = format!(
                "{} · {}",
                self.digest,
                self.catalog.text("digest-waiting-dropped")
            );
        }
        let waiting = &mut self.exact.waiting;
        waiting.refusal = (!waiting.queue.is_empty()).then(|| self.digest.clone());
    }

    /// The next thing asked for, once its turn has come and it is one `takes` can do.
    fn next_waiting(
        &mut self,
        context: &egui::Context,
        takes: impl Fn(&Waiting) -> bool,
    ) -> Option<Waiting> {
        let front = self.exact.waiting.queue.front()?;
        if self.confirmed_edit_is_on_its_way() {
            return None;
        }
        context.request_repaint();
        let frame = context.cumulative_frame_nr();
        if self.exact.waiting.done_in == Some(frame)
            || !takes(front)
            || !self.file_activity_idle()
            || self.close_guard.pending
        {
            return None;
        }
        self.exact.waiting.done_in = Some(frame);
        self.exact.waiting.queue.pop_front()
    }

    /// Does the next command, paste, opening or closing asked for while an edit was
    /// calculated.
    pub(crate) fn poll_waiting_input(&mut self, context: &egui::Context) {
        let next = self.next_waiting(context, |input| {
            !matches!(input, Waiting::Pointer(_) | Waiting::Typed(_))
        });
        self.exact.waiting.replaying = true;
        match next {
            Some(Waiting::Command(command)) => self.dispatch_command(command),
            Some(Waiting::Paste(text)) => self.receive_clipboard(&text),
            Some(Waiting::Open(path)) => self.open_found_document(&path),
            Some(Waiting::Close) => context.send_viewport_cmd(egui::ViewportCommand::Close),
            Some(Waiting::Pointer(_) | Waiting::Typed(_)) | None => {}
        }
        self.exact.waiting.replaying = false;
        // What was done after a refused edit says so; the refusal is still news.
        if self.exact.waiting.queue.is_empty()
            && self.file_activity_idle()
            && let Some(refusal) = self.exact.waiting.refusal.take()
            && !self.digest.contains(&refusal)
        {
            self.digest = format!("{refusal} · {}", self.digest);
        }
    }

    /// Keeps the value typed after something that waits, and gives the keys their turn.
    pub(crate) fn typed_in_order(&mut self, context: &egui::Context) {
        if self.save_is_on_its_way() {
            self.keep_keys_for_after_the_save(context);
        } else if self.input_waits() && !self.exact.waiting.queue.is_empty() {
            self.hold_typed_value(context);
        }
        if let Some(Waiting::Typed(events)) =
            self.next_waiting(context, |input| matches!(input, Waiting::Typed(_)))
        {
            context.input_mut(|input| input.events.extend(events));
        }
    }

    /// Keeps the keys pressed while the document is being saved, as Ctrl+Z or a tool right
    /// after Ctrl+S: the notice lies over the window meanwhile and they were lost. Esc is the
    /// notice's, and the keys that work while typing wait or not on their own.
    fn keep_keys_for_after_the_save(&mut self, context: &egui::Context) {
        if self.exact.waiting.replaying
            || context.input(|input| input.key_pressed(egui::Key::Escape))
            || context.input_mut(|input| keymap::pressed(input, true).is_some())
        {
            return;
        }
        self.hold_typed_value(context);
        let pasted = context.input(|input| {
            input.events.iter().find_map(|event| match event {
                egui::Event::Paste(text) if text.len() <= super::clipboard::MAX_BYTES => {
                    Some(text.clone())
                }
                _ => None,
            })
        });
        let command = context.input_mut(|input| keymap::pressed(input, false));
        let input = match (command, pasted) {
            (Some(AppCommand::Paste), Some(text)) => Waiting::Paste(text),
            (Some(AppCommand::Paste), None) => Waiting::Paste(String::new()),
            (Some(command), _) => Waiting::Command(command),
            (None, _) => return,
        };
        self.exact.waiting.queue.push_back(input);
    }

    fn hold_typed_value(&mut self, context: &egui::Context) {
        let field = egui::Id::new("value-box-input");
        if context.wants_keyboard_input() && !context.memory(|memory| memory.has_focus(field)) {
            return;
        }
        let queue = &mut self.exact.waiting.queue;
        let chosen = queue.iter().rev().find_map(|input| match input {
            Waiting::Command(command) => CommandRegistry::spec(*command).tool,
            _ => None,
        });
        let tool = chosen.unwrap_or(self.active_tool);
        let mut typing = queue.back().is_some_and(Waiting::is_value_being_typed);
        let goes_on = typing;
        let mut held = Vec::new();
        context.input_mut(|input| {
            let mut kept: Vec<egui::Event> = Vec::new();
            for event in std::mem::take(&mut input.events) {
                let value = match &event {
                    egui::Event::Key { modifiers, .. } if modifiers.command => false,
                    egui::Event::Key { key, .. } if *key == egui::Key::Escape => false,
                    egui::Event::Text(text) if !typing => {
                        typing = text
                            .chars()
                            .next()
                            .is_some_and(|first| begins_value(tool, first));
                        // Its key came just before it and would choose a tool.
                        if typing
                            && let Some(egui::Event::Key { key, pressed, .. }) = kept.last()
                            && *pressed
                            && key.name().chars().count() == 1
                        {
                            held.extend(kept.pop());
                        }
                        typing
                    }
                    egui::Event::Key { .. } if confirms(&event) => {
                        typing = false;
                        true
                    }
                    egui::Event::Key { .. } | egui::Event::Text(_) | egui::Event::Paste(_) => {
                        typing
                    }
                    _ => false,
                };
                if value { &mut held } else { &mut kept }.push(event);
            }
            input.events = kept;
        });
        match queue.back_mut() {
            Some(Waiting::Typed(events)) if goes_on => events.extend(held),
            _ if held.is_empty() => {}
            _ => queue.push_back(Waiting::Typed(held)),
        }
    }

    /// The pointer over the viewport, in its turn: what the primary button does now waits
    /// when it has to, and what waited is done as if it came now. Whether the pointer drags
    /// the camera.
    pub(crate) fn viewport_pointer_in_order(
        &mut self,
        ui: &mut egui::Ui,
        response: &egui::Response,
        preserve_hover: bool,
    ) -> bool {
        let held = self.input_waits();
        if held {
            self.hold_pointer(response);
        }
        let next = self.next_waiting(ui.ctx(), |input| matches!(input, Waiting::Pointer(_)));
        if let Some(Waiting::Pointer(frame)) = next {
            self.replay_pointer(ui, response, *frame);
            return false;
        }
        self.viewport_pointer(ui, response, preserve_hover, held)
    }

    fn hold_pointer(&mut self, response: &egui::Response) {
        let primary = egui::PointerButton::Primary;
        let (pointer, modifiers, time) =
            (response.ctx).input(|input| (input.pointer.clone(), input.modifiers, input.time));
        let waiting = &self.exact.waiting;
        let pressed = pointer.button_pressed(primary) && response.hovered();
        if !(pressed || waiting.press_waits)
            // A copied drawing on the pointer is put down at once.
            || self.clipboard.pending.is_some()
            || matches!(self.active_tool, ActiveTool::Orbit | ActiveTool::Pan)
        {
            return;
        }
        let frame = PointerFrame {
            time,
            modifiers,
            flags: response.flags,
            interact: response.interact_pointer_pos,
            camera: self.camera_view_state(),
            pointer,
        };
        let waiting = &mut self.exact.waiting;
        waiting.press_waits = !frame.pointer.button_released(primary);
        match waiting.queue.back_mut() {
            Some(Waiting::Pointer(last)) if last.only_moves() && frame.only_moves() => {
                **last = frame;
            }
            _ => waiting.queue.push_back(Waiting::Pointer(Box::new(frame))),
        }
    }

    /// Does what the primary button did in `frame`, seen as the camera stood then.
    fn replay_pointer(
        &mut self,
        ui: &mut egui::Ui,
        response: &egui::Response,
        frame: PointerFrame,
    ) {
        let camera = self.camera_view_state();
        self.set_camera_view_state(frame.camera);
        let swap = |input: &mut egui::InputState, frame: PointerFrame| PointerFrame {
            pointer: std::mem::replace(&mut input.pointer, frame.pointer),
            modifiers: std::mem::replace(&mut input.modifiers, frame.modifiers),
            time: std::mem::replace(&mut input.time, frame.time),
            ..frame
        };
        let mut then = response.clone();
        then.flags = frame.flags;
        then.interact_pointer_pos = frame.interact;
        let seen = frame.camera;
        let now = ui.input_mut(|input| swap(input, frame));
        self.exact.waiting.replaying = true;
        self.viewport_pointer(ui, &then, false, false);
        self.exact.waiting.replaying = false;
        ui.input_mut(|input| swap(input, now));
        // A click that turned the view keeps it turned.
        if self.camera_view_state() == seen {
            self.set_camera_view_state(camera);
        }
    }
}
