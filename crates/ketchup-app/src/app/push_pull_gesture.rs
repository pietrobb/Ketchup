//! The presses of the Push/Pull tool: one takes a face, the next one lets it go, and a
//! double click pushes or pulls the face as far as the last one went (R1223og-PP-G4).

use crate::*;

/// Whether a press at `pointer` is the second one of a double click, whose first was
/// `pressed`: it lands a pixel or two away, which is no distance meant.
pub(crate) fn lands_again(ui: &egui::Ui, pressed: Option<(f64, Pos2)>, pointer: Pos2) -> bool {
    let time = ui.input(|input| input.time);
    let (delay, reach) = ui.ctx().options(|options| {
        let clicks = &options.input_options;
        (clicks.max_double_click_delay, clicks.max_click_dist)
    });
    pressed.is_some_and(|(at, from)| time - at < delay && from.distance(pointer) < reach)
}

impl KetchupApp {
    /// A press of Push/Pull: it confirms the open gesture, or takes the face pointed at.
    pub(crate) fn press_push_pull(&mut self, ui: &egui::Ui, pointer: Pos2, rect: Rect) {
        let anchor = self.gesture.drag.remove::<PushPullAnchor>();
        if let Some(PushPullAnchor(anchor)) = anchor {
            if !lands_again(ui, self.push_pull.pressed, pointer)
                && self.update_push_pull_gesture(&anchor, pointer)
                && (self.has_preview()
                    || self.has_occurrence_operation_preview()
                    || self.has_drawn_shape_preview())
            {
                self.confirm_push_pull_preview();
            } else if self.push_pull_gesture_is_current(&anchor) {
                self.gesture.drag.open(PushPullAnchor(anchor));
            }
            return;
        }
        self.push_pull.pressed = Some((ui.input(|input| input.time), pointer));
        if let Some(target) = self.push_pull_pointer_target() {
            self.select_push_pull_target(target, pointer, rect);
        }
        if self.push_pull_face_selected()
            && let Some(selection) = self.selection.primary.clone()
            && let Some((screen_normal, pixels_per_mm)) =
                self.push_pull_screen_projection(&selection, pointer, rect)
            && let Some(extent_start_mm) = self.selected_face_extent_mm()
        {
            let snapshot = self.document.current();
            self.push_pull.distance_input = "0".to_owned();
            self.value_box.input = "0".to_owned();
            self.gesture.drag.open(PushPullDrag {
                source_document_id: snapshot.document_id(),
                source_revision: snapshot.revision_id(),
                source_digest: snapshot.canonical_digest(),
                selection,
                pointer_start: pointer,
                extent_start_mm,
                screen_normal,
                pixels_per_mm,
            });
        }
    }

    /// A double click pushes or pulls the face its first click took as far as the last
    /// Push/Pull went: a step of its own, never a correction. A click that ended a gesture
    /// and one after it are no double click, since the second one has only begun its own.
    pub(crate) fn repeat_push_pull(&mut self, response: &egui::Response) {
        if self.active_tool != ActiveTool::PushPull || !response.double_clicked() {
            return;
        }
        let Some(PushPullAnchor(anchor)) = self.gesture.drag.remove::<PushPullAnchor>() else {
            return;
        };
        self.clear_push_pull_preview();
        if !self.push_pull_gesture_is_current(&anchor) {
            return;
        }
        let Some(distance_mm) = self.push_pull.repeats_mm else {
            self.value_box.input.clear();
            self.digest = self.catalog.text("digest-push-pull-nothing-to-repeat");
            return;
        };
        self.push_pull.distance_input = distance_mm.to_string();
        self.value_box.input = self.push_pull.distance_input.clone();
        if self.start_preview() {
            self.confirm_push_pull_preview();
        } else if self.push_pull_step_waits() {
            self.await_push_pull_step();
        }
    }

    /// Whether the Push/Pull was refused only because the program or the exact solid of the
    /// part is still being evaluated.
    pub(crate) fn push_pull_step_waits(&self) -> bool {
        matches!(
            self.status_key,
            "status-program-planning" | "status-exact-pending"
        )
    }

    /// Keeps the distance for the frame that finds the part evaluated. It adds a step, as
    /// its preview did; it does not correct the last one.
    pub(crate) fn await_push_pull_step(&mut self) {
        self.push_pull.last = None;
        self.value_box.input = self.push_pull.distance_input.clone();
        self.await_program_if_planning();
    }

    /// Remembers the Push/Pull just committed: a typed value corrects it, a double click
    /// repeats it.
    pub(crate) fn remember_push_pull(
        &mut self,
        selection: SelectionId,
        face: Option<(PushPullSourcePlan, planar_push_pull::PlanarFace)>,
        distance_mm: f64,
    ) {
        if distance_mm.abs() > limits::MIN_LENGTH_MM {
            self.push_pull.repeats_mm = Some(distance_mm);
        }
        self.push_pull.last = Some(LastPushPull {
            selection,
            topological: self.selection.topological.clone(),
            face,
            revision: self.document_revision(),
            canonical_digest: self.canonical_digest(),
            uncut: None,
        });
    }

    /// What the pointer snaps to with Push/Pull: a place the face pulled now can go to.
    pub(crate) fn push_pull_hover_snap(&self) -> Option<SnapResult> {
        let anchor = self.gesture.drag.get::<PushPullAnchor>();
        let drag = (self.gesture.drag.get::<PushPullDrag>()).or(anchor.map(|anchor| &anchor.0));
        self.push_pull_target_snap()
            .filter(|_| drag.is_none_or(|drag| self.push_pull_snap_distance(drag).is_some()))
    }

    /// The Push/Pull the document still sits on, if a typed value may correct it.
    pub(crate) fn current_last_push_pull(&self) -> Option<&LastPushPull> {
        let current = self.document.current();
        self.push_pull.last.as_ref().filter(|operation| {
            operation.revision == current.revision_id()
                && operation.canonical_digest == current.canonical_digest()
        })
    }
}
