//! What the user asks for while a confirmed edit is calculated: it is done after the edit,
//! in the order given, one thing per frame (R1223og-PP-17). A key or a click used to wait
//! behind the blocked window; now the window goes on and they wait here. One rule for all:
//! what edits the document or the tool waits, from a command, a list or a dialog alike
//! ([`KetchupApp::in_turn`]); Esc, Undo and what only looks around do not. When the edit is
//! not made, what was meant for its result (the next tool, a click, a typed value) is left
//! out and the status line says so; saving, exporting, opening and closing are done all the
//! same. Each goes where it was meant for when it was asked for, whatever lies over the model
//! by then: a value to its tool, a name to the dialog asked for before it, and a tool given
//! before a dialog opened waits until the dialog is closed.
use super::file_activity::runs_on_files;
use crate::*;
use egui::response::Flags;
use std::collections::VecDeque;

/// One thing asked for meanwhile.
pub(crate) enum Waiting {
    Command(AppCommand),
    /// An edit asked for in a dock, a list or a dialog, seen as its frame saw it.
    Edit {
        edit: AskedEdit,
        seen: Seen,
        opens_dialog: bool,
    },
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
    /// What was typed for the dialog that something asked for before it opens.
    TypedForDialog(Vec<egui::Event>),
}

type AskedEdit = Box<dyn FnOnce(&mut KetchupApp)>;

/// How the model was looked at: the camera, the display switches and the section plane.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Seen {
    camera: CameraViewState,
    section: Option<SectionPlane>,
}

/// What one frame saw of the pointer.
pub(crate) struct PointerFrame {
    pointer: egui::PointerState,
    modifiers: egui::Modifiers,
    time: f64,
    flags: Flags,
    interact: Option<Pos2>,
    seen: Seen,
}

impl PointerFrame {
    /// Neither the press nor the release: only the last one of a drag is needed.
    fn only_moves(&self) -> bool {
        let primary = egui::PointerButton::Primary;
        !self.pointer.button_pressed(primary) && !self.pointer.button_released(primary)
    }
}

struct Asked {
    input: Waiting,
    /// Asked for while a dialog was open, so that the dialog does not hold it up.
    over_dialog: bool,
    /// The document that was open then, as `file.generation` counts them.
    document: u64,
}

#[derive(Default)]
pub(crate) struct WaitingInput {
    queue: VecDeque<Asked>,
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
            Self::Edit { .. }
            | Self::Paste(_)
            | Self::Pointer(_)
            | Self::Typed(_)
            | Self::TypedForDialog(_) => false,
        }
    }

    /// Whether it makes sense in a document opened since it was asked for.
    fn fits_another_document(&self) -> bool {
        matches!(
            self,
            Self::Command(_) | Self::Paste(_) | Self::Open(_) | Self::Close
        )
    }

    /// Whether it opens a dialog that takes the keys typed after it.
    fn opens_dialog(&self) -> bool {
        use AppCommand as C;
        match self {
            Self::Edit { opens_dialog, .. } => *opens_dialog,
            Self::Command(command) => matches!(
                command,
                C::RenameOccurrence
                    | C::RenameDefinition
                    | C::ReplaceComponent
                    | C::AssignTag
                    | C::AlignOccurrences
                    | C::DistributeOccurrences
                    | C::LinearPattern
                    | C::RectangularPattern
                    | C::CircularPattern
            ),
            _ => false,
        }
    }

    /// Whether it goes on from the edit: without it, it would hit something else.
    fn goes_on_from_the_edit(&self) -> bool {
        match self {
            Self::Pointer(_) | Self::Typed(_) => true,
            Self::Command(command) => CommandRegistry::spec(*command).tool.is_some(),
            Self::Edit { .. }
            | Self::Paste(_)
            | Self::Open(_)
            | Self::Close
            | Self::TypedForDialog(_) => false,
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

fn value_field() -> egui::Id {
    egui::Id::new("value-box-input")
}

/// Whether a field other than the value box has the keyboard.
fn typing_elsewhere(context: &egui::Context) -> bool {
    context.wants_keyboard_input() && !context.memory(|memory| memory.has_focus(value_field()))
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
            self.ask_later(input);
        }
        waits
    }

    fn ask_later(&mut self, input: Waiting) {
        let asked = Asked {
            input,
            over_dialog: self.dialog_open(),
            document: self.file.generation,
        };
        self.exact.waiting.queue.push_back(asked);
    }

    /// Whether nothing was asked for that is still to be done.
    pub(crate) fn nothing_waits(&self) -> bool {
        self.exact.waiting.queue.is_empty()
    }

    /// Does `edit`, asked for in a dock, a list or a dialog, now or in its turn after the
    /// edit being calculated.
    pub(crate) fn in_turn<R>(&mut self, edit: impl FnOnce(&mut Self) -> R + 'static) {
        self.edit_in_turn(edit, false);
    }

    /// As [`Self::in_turn`] for an `edit` that begins with a dialog: the keys typed until
    /// then go to the dialog.
    pub(crate) fn dialog_in_turn<R>(&mut self, edit: impl FnOnce(&mut Self) -> R + 'static) {
        self.edit_in_turn(edit, true);
    }

    fn edit_in_turn<R>(&mut self, edit: impl FnOnce(&mut Self) -> R + 'static, opens_dialog: bool) {
        if self.input_waits() {
            let seen = self.seen();
            let edit = Box::new(move |app: &mut Self| {
                edit(app);
            });
            self.ask_later(Waiting::Edit {
                edit,
                seen,
                opens_dialog,
            });
        } else {
            edit(self);
        }
    }

    fn seen(&self) -> Seen {
        Seen {
            camera: self.camera_view_state(),
            section: self.section,
        }
    }

    fn look(&mut self, seen: Seen) {
        self.set_camera_view_state(seen.camera);
        self.section = seen.section;
    }

    /// Does `act` seen as the model was looked at when it was asked for. The view goes back
    /// to what it is now, unless `act` turned it.
    fn as_seen(&mut self, seen: Seen, act: impl FnOnce(&mut Self)) {
        let now = self.seen();
        self.look(seen);
        act(self);
        if self.seen() == seen {
            self.look(now);
        }
    }

    /// Keeps the X of the window for later; `true` when it has to wait.
    pub(crate) fn wait_with_close(&mut self) -> bool {
        let waits = (self.exact.waiting.queue.iter())
            .any(|asked| matches!(asked.input, Waiting::Close))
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
            | C::Section
            | C::Lineweights
            | C::MaterialTakeoff
            | C::CommandSearch
            | C::Shortcuts
            | C::About => false,
            command => self.wait_with(Waiting::Command(command)),
        }
    }

    /// The edit was not made and the status line says why: leaves out what was meant to go
    /// on from it, and what followed that and would now hit something else.
    pub(crate) fn drop_waiting_for_the_edit(&mut self) {
        self.drop_waiting(false);
    }

    /// Another object or tool was chosen in place of the edit: leaves out all that was meant
    /// for the one before it.
    pub(crate) fn drop_waiting_for_the_choice(&mut self) {
        self.drop_waiting(true);
    }

    fn drop_waiting(&mut self, all: bool) {
        let waiting = &mut self.exact.waiting;
        let mut dropped = false;
        waiting.queue.retain(|Asked { input, .. }| {
            let keep =
                input.concerns_the_document() || !(all || dropped || input.goes_on_from_the_edit());
            dropped |= !keep;
            keep
        });
        waiting.press_waits = false;
        if dropped {
            self.say_left_out();
        }
        let waiting = &mut self.exact.waiting;
        waiting.refusal = (!waiting.queue.is_empty()).then(|| self.digest.clone());
    }

    fn say_left_out(&mut self) {
        let left_out = self.catalog.text("digest-waiting-dropped");
        if self.digest.is_empty() {
            self.digest = left_out;
        } else if !self.digest.ends_with(&left_out) {
            self.digest = format!("{} · {left_out}", self.digest);
        }
    }

    /// Which of the things asked for is next. A dialog that opened since stands before what
    /// was asked for without it, except what was typed for it and what concerns the document.
    fn next_in_turn(&self) -> Option<usize> {
        let dialog = self.dialog_open();
        self.exact.waiting.queue.iter().position(|asked| {
            !dialog
                || asked.over_dialog
                || asked.input.concerns_the_document()
                || matches!(asked.input, Waiting::TypedForDialog(_))
        })
    }

    /// The next thing asked for, once its turn has come and it is one `takes` can do.
    fn next_waiting(
        &mut self,
        context: &egui::Context,
        takes: impl Fn(&Waiting) -> bool,
    ) -> Option<Asked> {
        let next = self.next_in_turn()?;
        if self.confirmed_edit_is_on_its_way() {
            return None;
        }
        context.request_repaint();
        let frame = context.cumulative_frame_nr();
        if self.exact.waiting.done_in == Some(frame)
            || !takes(&self.exact.waiting.queue.get(next)?.input)
            || !self.file_activity_idle()
            || self.close_guard.pending
        {
            return None;
        }
        self.exact.waiting.done_in = Some(frame);
        let asked = self.exact.waiting.queue.remove(next)?;
        // A click or an edit was meant for the document it was given in.
        if asked.document != self.file.generation && !asked.input.fits_another_document() {
            self.say_left_out();
            return None;
        }
        Some(asked)
    }

    /// Does the next command, edit, paste, opening or closing asked for while an
    /// edit was calculated.
    pub(crate) fn poll_waiting_input(&mut self, context: &egui::Context) {
        let next = self.next_waiting(context, |input| {
            !matches!(
                input,
                Waiting::Pointer(_) | Waiting::Typed(_) | Waiting::TypedForDialog(_)
            )
        });
        if let Some(asked) = next {
            self.exact.waiting.replaying = true;
            self.do_asked(context, asked);
            self.exact.waiting.replaying = false;
        }
        // What was done after a refused edit says so; the refusal is still news.
        if self.exact.waiting.queue.is_empty()
            && self.file_activity_idle()
            && let Some(refusal) = self.exact.waiting.refusal.take()
            && !self.digest.contains(&refusal)
        {
            self.digest = format!("{refusal} · {}", self.digest);
        }
    }

    fn do_asked(&mut self, context: &egui::Context, asked: Asked) {
        match asked.input {
            // It could be done when it was asked for.
            Waiting::Command(command) if !self.command_enabled(command) => {
                self.digest = format!(
                    "{}: {}",
                    self.command_label(command),
                    self.command_unavailable_reason(command)
                );
            }
            Waiting::Command(command) => self.dispatch_command(command),
            Waiting::Edit { edit, seen, .. } => {
                let before = self.digest.clone();
                self.as_seen(seen, edit);
                // The dialog was opened for the model before the edit.
                if asked.over_dialog && self.dialog_open() && self.digest == before {
                    self.say_left_out();
                }
            }
            Waiting::Paste(text) => self.receive_clipboard(&text),
            Waiting::Open(path) => self.open_found_document(&path),
            Waiting::Close => context.send_viewport_cmd(egui::ViewportCommand::Close),
            Waiting::Pointer(_) | Waiting::Typed(_) | Waiting::TypedForDialog(_) => {}
        }
    }

    /// The keys of this frame: those typed after something that waits are kept, and those
    /// kept before get their turn, as if nothing lay over the model.
    pub(crate) fn keys_in_order(&mut self, context: &egui::Context) {
        // The dialog opened this frame is drawn, and takes the keyboard, later in it.
        let opened =
            self.exact.waiting.done_in == Some(context.cumulative_frame_nr()) && self.dialog_open();
        if opened || self.next_typed_belongs_to_a_dialog() {
            self.hold_keys_for_dialog(context);
        } else if self.input_waits() && !self.nothing_waits() {
            self.hold_typed_value(context);
        }
        let next = self.next_waiting(context, |input| {
            matches!(input, Waiting::Typed(_) | Waiting::TypedForDialog(_))
        });
        match next.map(|asked| asked.input) {
            Some(Waiting::Typed(events)) => self.replay_typed_value(context, events),
            Some(Waiting::TypedForDialog(events)) if self.dialog_open() => {
                context.input_mut(|input| {
                    let now = std::mem::replace(&mut input.events, events);
                    input.events.extend(now);
                });
            }
            // The dialog did not open.
            Some(Waiting::TypedForDialog(_)) => self.say_left_out(),
            _ => {}
        }
        self.handle_shortcuts(context);
    }

    /// Does what the keys in `events` did, whatever has the keyboard now.
    fn replay_typed_value(&mut self, context: &egui::Context, events: Vec<egui::Event>) {
        let (now, modifiers) = context.input_mut(|input| {
            let now = std::mem::replace(&mut input.events, events);
            (now, std::mem::take(&mut input.modifiers))
        });
        self.exact.waiting.replaying = true;
        self.handle_shortcuts(context);
        self.exact.waiting.replaying = false;
        context.input_mut(|input| {
            input.events = now;
            input.modifiers = modifiers;
        });
        // A value without its Enter opens the value box, but not away from another field.
        self.value_box.focus &= !typing_elsewhere(context);
    }

    /// Whether this frame's keys belong to something other than the model and its value box.
    pub(crate) fn keys_belong_elsewhere(&self, context: &egui::Context) -> bool {
        !self.exact.waiting.replaying
            && (context.wants_keyboard_input() || self.dialog_takes_keys(context))
    }

    /// Whether a dialog was asked for, and its keys up to Enter have not come yet.
    fn next_typed_belongs_to_a_dialog(&self) -> bool {
        (self.exact.waiting.queue.iter().rev())
            .find_map(|asked| match &asked.input {
                Waiting::TypedForDialog(events) => Some(!events.iter().any(confirms)),
                input => input.opens_dialog().then_some(true),
            })
            .unwrap_or(false)
    }

    /// Keeps the keys a field takes, for the dialog that is still to open.
    fn hold_keys_for_dialog(&mut self, context: &egui::Context) {
        if typing_elsewhere(context) {
            return;
        }
        let held = context.input_mut(|input| {
            let (held, kept) =
                (std::mem::take(&mut input.events).into_iter()).partition(|event| match event {
                    egui::Event::Key { pressed, .. } => {
                        *pressed && !keymap::listens_while_typing(event)
                    }
                    egui::Event::Text(_)
                    | egui::Event::Paste(_)
                    | egui::Event::Copy
                    | egui::Event::Cut => true,
                    _ => false,
                });
            input.events = kept;
            held
        });
        let queue = &mut self.exact.waiting.queue;
        match queue.back_mut().map(|asked| &mut asked.input) {
            Some(Waiting::TypedForDialog(events)) => events.extend::<Vec<_>>(held),
            _ if held.is_empty() => {}
            _ => self.ask_later(Waiting::TypedForDialog(held)),
        }
    }

    fn hold_typed_value(&mut self, context: &egui::Context) {
        let in_value_box = context.memory(|memory| memory.has_focus(value_field()));
        if !in_value_box && self.keys_belong_elsewhere(context) {
            return;
        }
        let queue = &mut self.exact.waiting.queue;
        let chosen = queue.iter().rev().find_map(|asked| match asked.input {
            Waiting::Command(command) => CommandRegistry::spec(command).tool,
            _ => None,
        });
        let tool = chosen.unwrap_or(self.active_tool);
        let mut typing = (queue.back()).is_some_and(|asked| asked.input.is_value_being_typed());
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
        match queue.back_mut().map(|asked| &mut asked.input) {
            Some(Waiting::Typed(events)) if goes_on => events.extend(held),
            _ if held.is_empty() => {}
            _ => self.ask_later(Waiting::Typed(held)),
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
        if let Some(Waiting::Pointer(frame)) = next.map(|asked| asked.input) {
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
            || matches!(self.active_tool, ActiveTool::Orbit | ActiveTool::Pan)
        {
            return;
        }
        let frame = PointerFrame {
            time,
            modifiers,
            flags: response.flags,
            interact: response.interact_pointer_pos,
            seen: self.seen(),
            pointer,
        };
        let waiting = &mut self.exact.waiting;
        waiting.press_waits = !frame.pointer.button_released(primary);
        match waiting.queue.back_mut().map(|asked| &mut asked.input) {
            Some(Waiting::Pointer(last)) if last.only_moves() && frame.only_moves() => {
                **last = frame;
            }
            _ => self.ask_later(Waiting::Pointer(Box::new(frame))),
        }
    }

    /// Does what the primary button did in `frame`, seen as the model was looked at then.
    fn replay_pointer(
        &mut self,
        ui: &mut egui::Ui,
        response: &egui::Response,
        frame: PointerFrame,
    ) {
        let swap = |input: &mut egui::InputState, frame: PointerFrame| PointerFrame {
            pointer: std::mem::replace(&mut input.pointer, frame.pointer),
            modifiers: std::mem::replace(&mut input.modifiers, frame.modifiers),
            time: std::mem::replace(&mut input.time, frame.time),
            ..frame
        };
        let mut then = response.clone();
        then.flags = frame.flags;
        then.interact_pointer_pos = frame.interact;
        let seen = frame.seen;
        let now = ui.input_mut(|input| swap(input, frame));
        self.exact.waiting.replaying = true;
        self.as_seen(seen, |app| {
            app.viewport_pointer(ui, &then, false, false);
        });
        self.exact.waiting.replaying = false;
        ui.input_mut(|input| swap(input, now));
    }
}
