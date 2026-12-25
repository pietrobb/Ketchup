//! One model for a tool gesture in progress: a Move, Rotate or Scale, a shape
//! being drawn, a Push/Pull, the face Mirror reflects across, a Revolve,
//! Offset, Shell/Fillet/Chamfer, Sweep or Loft preview, or the Helix. Each tool
//! answers the same questions through [`ToolGesture`], and [`GESTURES`] is
//! the one registry Esc, Ctrl+Z and a
//! typed value go through. Whether a gesture still stands, what ends it and
//! which tool a typed value is for are decided once, not once per tool.

use super::copy_selection::{Copied, CopyArray};
use super::underlay_grips::UnderlayGripDrag;
use crate::app::hole::hole_spec;
use crate::app::outline_offset::PlanarOffsetPreview;
use crate::gesture::DrawingCopyCorrection;
use crate::length_input::{DecimalSeparator, is_point, parse_angle_degrees, parse_point};
use crate::*;

/// A tool that can have a gesture in progress and takes typed values.
pub(crate) trait ToolGesture: Sync {
    /// This tool has a gesture in progress.
    fn is_open(&self, app: &KetchupApp) -> bool;
    /// The open gesture still stands on the document revision and the
    /// selection it started on.
    fn is_current(&self, app: &KetchupApp) -> bool;
    /// Ends the gesture without changing the document.
    fn cancel(&self, app: &mut KetchupApp);
    /// Ctrl+Z ends the open gesture instead of undoing a document step.
    fn holds_undo(&self, app: &KetchupApp) -> bool {
        self.is_current(app)
    }
    /// A value typed now is for this tool.
    fn takes_typed(&self, app: &KetchupApp) -> bool;
    /// Applies the typed value. `false` leaves the value in the box and names
    /// the reason in the digest.
    fn apply_typed(&self, app: &mut KetchupApp) -> bool;
}

/// Every tool with a gesture, in the order a typed value is offered to them.
pub(crate) static GESTURES: [&dyn ToolGesture; 14] = [
    &UnderlayGripTool,
    &DrawTool,
    &ScaleTool,
    &RotateTool,
    &PushPullTool,
    &MoveTool,
    &MirrorTool,
    &RevolveTool,
    &PlanarOffsetTool,
    &FinishTool,
    &SweepTool,
    &LoftTool,
    &HelixTool,
    &PointsTool,
];

struct DrawTool;
struct ScaleTool;
struct RotateTool;
struct PushPullTool;
struct MoveTool;
struct MirrorTool;
struct RevolveTool;
struct PlanarOffsetTool;
/// Shell, Fillet and Chamfer.
struct FinishTool;
struct SweepTool;
struct LoftTool;
struct HelixTool;
/// The points clicked for something not in the document yet: a measurement, a dimension,
/// a leader, a line to offset, mirror or fit by, a window to print.
struct PointsTool;
/// A grip of a picked object of a drawing, dragged by Select (Peťo 2026-12-08, bod 5).
struct UnderlayGripTool;

impl ToolGesture for DrawTool {
    fn is_open(&self, app: &KetchupApp) -> bool {
        app.gesture.sketch.start.is_some()
    }

    fn is_current(&self, app: &KetchupApp) -> bool {
        let snapshot = app.document.current();
        app.gesture
            .sketch
            .source
            .is_none_or(|source| source == (snapshot.document_id(), snapshot.revision_id()))
    }

    fn cancel(&self, app: &mut KetchupApp) {
        app.cancel_rectangle_sketch();
    }

    /// Each line of a chain is a step already, in the model as in a drawing: Undo takes
    /// back the last one and ends the chain.
    fn holds_undo(&self, app: &KetchupApp) -> bool {
        let drew_lines =
            app.active_tool == ActiveTool::Line && app.gesture.sketch.chain_points.len() > 1;
        self.is_current(app) && !drew_lines
    }

    fn takes_typed(&self, app: &KetchupApp) -> bool {
        app.draws_shape()
            && (app.gesture.sketch.start.is_some() || app.active_tool == ActiveTool::Polygon)
    }

    fn apply_typed(&self, app: &mut KetchupApp) -> bool {
        app.apply_typed_drawing()
    }
}

impl ToolGesture for ScaleTool {
    fn is_open(&self, app: &KetchupApp) -> bool {
        app.scale_session().is_some()
    }

    fn is_current(&self, app: &KetchupApp) -> bool {
        app.scale_session().is_some_and(|(drag, _)| {
            app.transform_source_is_current(
                drag.source_document_id,
                drag.source_revision,
                &drag.selection,
                &drag.objects,
            )
        })
    }

    fn cancel(&self, app: &mut KetchupApp) {
        app.cancel_transform_session();
    }

    fn takes_typed(&self, app: &KetchupApp) -> bool {
        app.active_tool == ActiveTool::Scale
    }

    fn apply_typed(&self, app: &mut KetchupApp) -> bool {
        app.apply_typed_scale()
    }
}

impl ToolGesture for RotateTool {
    fn is_open(&self, app: &KetchupApp) -> bool {
        app.rotate_session().is_some()
    }

    fn is_current(&self, app: &KetchupApp) -> bool {
        app.rotate_session().is_some_and(|(drag, _)| {
            app.transform_source_is_current(
                drag.source_document_id,
                drag.source_revision,
                &drag.selection,
                &drag.objects,
            )
        })
    }

    fn cancel(&self, app: &mut KetchupApp) {
        app.cancel_transform_session();
    }

    fn takes_typed(&self, app: &KetchupApp) -> bool {
        app.active_tool == ActiveTool::Rotate
    }

    fn apply_typed(&self, app: &mut KetchupApp) -> bool {
        app.apply_typed_rotate()
    }
}

impl ToolGesture for PushPullTool {
    fn is_open(&self, app: &KetchupApp) -> bool {
        app.gesture.drag.get::<PushPullDrag>().is_some()
            || app.gesture.drag.get::<PushPullAnchor>().is_some()
    }

    fn is_current(&self, app: &KetchupApp) -> bool {
        app.gesture
            .drag
            .get::<PushPullDrag>()
            .or_else(|| {
                app.gesture
                    .drag
                    .get::<PushPullAnchor>()
                    .map(|anchor| &anchor.0)
            })
            .is_some_and(|drag| app.push_pull_gesture_is_current(drag))
    }

    fn cancel(&self, app: &mut KetchupApp) {
        app.gesture.drag.close::<PushPullDrag>();
        app.gesture.drag.close::<PushPullAnchor>();
    }

    fn takes_typed(&self, app: &KetchupApp) -> bool {
        app.active_tool == ActiveTool::PushPull
    }

    fn apply_typed(&self, app: &mut KetchupApp) -> bool {
        app.apply_typed_push_pull()
    }
}

impl ToolGesture for MoveTool {
    fn is_open(&self, app: &KetchupApp) -> bool {
        app.move_session().is_some()
    }

    fn is_current(&self, app: &KetchupApp) -> bool {
        app.move_session()
            .is_some_and(|(drag, _)| app.move_preview_is_current(drag))
    }

    fn cancel(&self, app: &mut KetchupApp) {
        app.cancel_transform_session();
    }

    fn takes_typed(&self, app: &KetchupApp) -> bool {
        app.active_tool == ActiveTool::Move
    }

    fn apply_typed(&self, app: &mut KetchupApp) -> bool {
        app.apply_typed_move()
    }
}

/// The face the pointer last rested on, which a typed offset mirrors across.
impl ToolGesture for MirrorTool {
    fn is_open(&self, app: &KetchupApp) -> bool {
        app.gesture.mirror.is_some()
    }

    fn is_current(&self, app: &KetchupApp) -> bool {
        app.mirror_plane_is_current()
    }

    fn cancel(&self, app: &mut KetchupApp) {
        app.gesture.mirror = None;
    }

    /// A face under the pointer is no step of its own: Ctrl+Z undoes.
    fn holds_undo(&self, _app: &KetchupApp) -> bool {
        false
    }

    fn takes_typed(&self, app: &KetchupApp) -> bool {
        app.active_tool == ActiveTool::Mirror
    }

    fn apply_typed(&self, app: &mut KetchupApp) -> bool {
        app.commit_mirror()
    }
}

/// The profile picked, its axis being placed, and the exact preview of the
/// typed angle.
impl ToolGesture for RevolveTool {
    fn is_open(&self, app: &KetchupApp) -> bool {
        app.solid_tools.revolve.is_some() || app.tool_preview.get::<RevolvePreview>().is_some()
    }

    fn is_current(&self, app: &KetchupApp) -> bool {
        app.solid_tools.revolve.as_ref().is_some_and(|tool| {
            app.selected_revolve_profile()
                .is_some_and(|current| current.source == tool.source)
        })
    }

    fn cancel(&self, app: &mut KetchupApp) {
        app.solid_tools.revolve = None;
        app.tool_preview.close::<RevolvePreview>();
    }

    fn takes_typed(&self, app: &KetchupApp) -> bool {
        app.active_tool == ActiveTool::Revolve
    }

    fn apply_typed(&self, app: &mut KetchupApp) -> bool {
        let axis = app.solid_tools.revolve.as_ref();
        if axis.is_some_and(|tool| tool.axis_start_mm.is_none() || tool.axis_end_mm.is_none()) {
            // The axis is clicked first.
            app.digest = app.catalog.text(app.status_key);
            return false;
        }
        app.refresh_revolve_preview() && app.confirm_revolve_preview()
    }
}

/// The outline at the typed distance from the selected one.
impl ToolGesture for PlanarOffsetTool {
    fn is_open(&self, app: &KetchupApp) -> bool {
        app.tool_preview.get::<PlanarOffsetPreview>().is_some()
    }

    fn is_current(&self, app: &KetchupApp) -> bool {
        app.tool_preview
            .get::<PlanarOffsetPreview>()
            .is_some_and(|preview| app.planar_offset_source().as_ref() == Some(&preview.source))
    }

    fn cancel(&self, app: &mut KetchupApp) {
        app.tool_preview.close::<PlanarOffsetPreview>();
    }

    fn takes_typed(&self, app: &KetchupApp) -> bool {
        app.active_tool == ActiveTool::PlanarOffset
    }

    fn apply_typed(&self, app: &mut KetchupApp) -> bool {
        app.refresh_planar_offset_preview() && app.confirm_planar_offset_preview()
    }
}

/// The exact preview of a Shell, Fillet or Chamfer by the typed amount.
impl ToolGesture for FinishTool {
    fn is_open(&self, app: &KetchupApp) -> bool {
        app.tool_preview.get::<GeneralFinishPreview>().is_some()
    }

    fn is_current(&self, app: &KetchupApp) -> bool {
        app.tool_preview
            .get::<GeneralFinishPreview>()
            .is_some_and(|preview| {
                let source = &preview.plan.source;
                app.general_finish_source_plan(source.kind).as_ref() == Some(source)
            })
    }

    fn cancel(&self, app: &mut KetchupApp) {
        app.tool_preview.close::<GeneralFinishPreview>();
    }

    fn takes_typed(&self, app: &KetchupApp) -> bool {
        matches!(
            app.active_tool,
            ActiveTool::Shell | ActiveTool::Fillet | ActiveTool::Chamfer
        )
    }

    fn apply_typed(&self, app: &mut KetchupApp) -> bool {
        let applied = app.refresh_general_finish_preview() && app.confirm_general_finish_preview();
        app.await_program_if_planning();
        applied
    }
}

/// The exact preview of the profile swept along the picked path; it takes
/// no typed value.
impl ToolGesture for SweepTool {
    fn is_open(&self, app: &KetchupApp) -> bool {
        app.tool_preview.get::<SweepPreview>().is_some()
    }

    fn is_current(&self, app: &KetchupApp) -> bool {
        app.tool_preview
            .get::<SweepPreview>()
            .is_some_and(|preview| app.sweep_source_plan().as_ref() == Some(&preview.plan.source))
    }

    fn cancel(&self, app: &mut KetchupApp) {
        app.tool_preview.close::<SweepPreview>();
    }

    fn takes_typed(&self, _app: &KetchupApp) -> bool {
        false
    }

    fn apply_typed(&self, _app: &mut KetchupApp) -> bool {
        false
    }
}

/// The exact preview of the loft through the picked sections; it takes no
/// typed value.
impl ToolGesture for LoftTool {
    fn is_open(&self, app: &KetchupApp) -> bool {
        app.tool_preview.get::<LoftPreview>().is_some()
    }

    fn is_current(&self, app: &KetchupApp) -> bool {
        app.tool_preview
            .get::<LoftPreview>()
            .is_some_and(|preview| app.loft_source_plan().as_ref() == Some(&preview.plan.source))
    }

    fn cancel(&self, app: &mut KetchupApp) {
        app.tool_preview.close::<LoftPreview>();
    }

    fn takes_typed(&self, _app: &KetchupApp) -> bool {
        false
    }

    fn apply_typed(&self, _app: &mut KetchupApp) -> bool {
        false
    }
}

/// The Helix window and its preview: its values are typed in the window's
/// own fields, and it stands on no selection, so it is never stale.
impl ToolGesture for HelixTool {
    fn is_open(&self, app: &KetchupApp) -> bool {
        app.active_tool == ActiveTool::Helix
    }

    fn is_current(&self, _app: &KetchupApp) -> bool {
        true
    }

    fn cancel(&self, app: &mut KetchupApp) {
        app.clear_helix_preview();
        app.active_tool = ActiveTool::Select;
    }

    fn takes_typed(&self, _app: &KetchupApp) -> bool {
        false
    }

    fn apply_typed(&self, _app: &mut KetchupApp) -> bool {
        false
    }
}

impl ToolGesture for PointsTool {
    fn is_open(&self, app: &KetchupApp) -> bool {
        let clicked = &app.gesture;
        // A finished measurement is only a reading.
        app.measure_anchor().is_some()
            || !clicked.underlay_dimension.is_empty()
            || !clicked.underlay_angle_lines.is_empty()
            || !clicked.underlay_leader.is_empty()
            || clicked.underlay_quick_points.is_some()
            // Once a mark is drawn from it, Undo takes the mark back.
            || (clicked.underlay_elevation_datum)
                .is_some_and(|datum| app.undo_step_count() <= datum.undo_steps)
            || clicked.underlay_circle.is_some()
            || clicked.underlay_offset.is_some()
            || clicked.underlay_mirror_from.is_some()
            || clicked.underlay_fit.from.is_some()
            || clicked.print_window_from.is_some()
    }

    /// The lines picked to fit a drawing by may be gone after another edit.
    fn is_current(&self, app: &KetchupApp) -> bool {
        (app.gesture.underlay_fit).is_current(app.document_revision())
    }

    fn cancel(&self, app: &mut KetchupApp) {
        app.clear_clicked_points();
    }

    fn takes_typed(&self, _app: &KetchupApp) -> bool {
        false
    }

    fn apply_typed(&self, _app: &mut KetchupApp) -> bool {
        false
    }
}

impl ToolGesture for UnderlayGripTool {
    fn is_open(&self, app: &KetchupApp) -> bool {
        app.gesture.drag.get::<UnderlayGripDrag>().is_some()
    }

    /// The object it drags is still picked alone, with its grips shown.
    fn is_current(&self, app: &KetchupApp) -> bool {
        app.gesture
            .drag
            .get::<UnderlayGripDrag>()
            .is_some_and(|drag| {
                app.underlay_grips().is_some_and(|(underlay, object, _)| {
                    underlay == drag.underlay && object == drag.object
                })
            })
    }

    fn cancel(&self, app: &mut KetchupApp) {
        app.gesture.drag.remove::<UnderlayGripDrag>();
    }

    fn takes_typed(&self, app: &KetchupApp) -> bool {
        self.is_open(app)
    }

    fn apply_typed(&self, app: &mut KetchupApp) -> bool {
        app.apply_typed_underlay_grip()
    }
}

impl KetchupApp {
    /// Forgets every point clicked for something not in the document yet.
    pub(crate) fn clear_clicked_points(&mut self) {
        self.clear_measurement();
        self.gesture.underlay_fit.clear_points();
        self.gesture.underlay_offset = None;
        self.gesture.underlay_mirror_from = None;
        self.gesture.underlay_dimension.clear();
        self.gesture.underlay_angle_lines.clear();
        self.gesture.underlay_circle = None;
        self.gesture.underlay_leader.clear();
        self.gesture.underlay_elevation_datum = None;
        self.gesture.underlay_quick_points = None;
        self.gesture.print_window_from = None;
    }

    /// Confirms what the tool shows, as Enter does with nothing typed.
    pub(crate) fn confirm_shown_preview(&mut self) -> bool {
        if self.active_tool == ActiveTool::TrimUnderlayLine {
            self.confirm_trim();
            true
        } else if self.active_tool == ActiveTool::Spline {
            self.complete_spline()
        } else if self.has_preview() || self.has_drawn_shape_preview() {
            self.confirm_preview()
        } else if self.has_occurrence_operation_preview() {
            self.confirm_push_pull_preview()
        } else if self.tool_preview.get::<SweepPreview>().is_some() {
            self.confirm_sweep_preview()
        } else if self.tool_preview.get::<LoftPreview>().is_some() {
            self.confirm_loft_preview()
        } else {
            // The value these offer is what a typed one replaces (R1223og-PP-8).
            let offered = self.tool_preview.get::<GeneralFinishPreview>().is_some()
                || self.tool_preview.get::<PlanarOffsetPreview>().is_some()
                || self.tool_preview.get::<RevolvePreview>().is_some();
            offered && self.apply_value_input()
        }
    }

    /// A gesture is in progress in any tool, current or not.
    pub(crate) fn gesture_open(&self) -> bool {
        GESTURES.iter().any(|tool| tool.is_open(self))
    }

    /// Ctrl+Z ends a gesture in progress rather than undoing a document step.
    /// A gesture the document or selection moved away from holds nothing: it
    /// is no longer drawn, and Ctrl+Z undoes the last step.
    pub(crate) fn gesture_holds_undo(&self) -> bool {
        GESTURES
            .iter()
            .any(|tool| tool.is_open(self) && tool.holds_undo(self))
    }

    /// Ends every gesture whose document revision or selection moved on;
    /// `true` when one was ended.
    fn drop_stale_gestures(&mut self) -> bool {
        let mut dropped = false;
        for tool in GESTURES {
            if tool.is_open(self) && !tool.is_current(self) {
                tool.cancel(self);
                dropped = true;
            }
        }
        dropped
    }

    /// Applies the value box to the active tool. The same rule holds for
    /// every tool: a value typed for a gesture the document or selection moved
    /// away from is refused with the reason and the gesture ends, so the value
    /// never lands on another part or along a way nobody showed. Confirming
    /// it again applies it to what is selected now.
    pub(crate) fn apply_value_input(&mut self) -> bool {
        let before = std::mem::take(&mut self.digest);
        let refused_before = self.value_box.refusal.take().as_ref() == Some(&before);
        let applied = self.apply_value_box();
        self.confirming_typed_value();
        // What was said of the value before is no answer to this one.
        if self.digest.is_empty() {
            if !applied {
                self.digest = self.catalog.text("digest-nothing-to-apply");
            } else if refused_before {
                self.say_active_tool();
            } else {
                self.digest = before;
            }
        }
        self.value_box.refusal = (!applied).then(|| self.digest.clone());
        applied
    }

    /// Once a tool goes on, the status line no longer says why a value before was refused.
    pub(crate) fn forget_refused_value(&mut self) {
        if self.value_box.refusal.take().as_ref() == Some(&self.digest) {
            self.say_active_tool();
        }
    }

    pub(crate) fn say_active_tool(&mut self) {
        self.digest = self.catalog.format(
            "digest-tool-active",
            &BTreeMap::from([("tool", self.catalog.text(self.active_tool.label_key()))]),
        );
    }

    fn apply_value_box(&mut self) -> bool {
        if self.drop_stale_gestures() {
            self.digest = self.catalog.text("error-preview-stale");
            return false;
        }
        // The Text into drawing tool's field holds the text, commas and all.
        if self.active_tool == ActiveTool::UnderlayText {
            return self.confirm_underlay_text();
        }
        if self.active_tool == ActiveTool::UnderlayLeader {
            return self.confirm_underlay_leader();
        }
        // A comma is refused the same way in every field, before any tool
        // reads it, so nothing is guessed from `80,60`.
        if self.value_box_refuses_comma() {
            self.digest = self.catalog.text("value-comma-not-decimal");
            return false;
        }
        if self.value_box_separates_one_length() {
            self.digest = self.catalog.text("value-x-separates");
            return false;
        }
        if let Some(tool) = GESTURES.iter().find(|tool| tool.takes_typed(self)) {
            return tool.apply_typed(self);
        }
        self.apply_typed_without_gesture()
    }

    fn apply_typed_drawing(&mut self) -> bool {
        if self.gesture.sketch.start.is_none() {
            // Polygon armed: the value is the next polygon's corner count.
            return self.set_polygon_sides_from_value_box();
        }
        match self.active_tool {
            ActiveTool::Line => self.complete_exact_line(),
            ActiveTool::Circle => self.complete_exact_circle(),
            ActiveTool::Arc => self.complete_exact_arc(),
            ActiveTool::Polygon => self.complete_exact_polygon(),
            ActiveTool::Ellipse => self.complete_exact_ellipse(),
            ActiveTool::Spline => self.complete_exact_spline(),
            _ => self.complete_exact_rectangle(),
        }
    }

    fn apply_typed_scale(&mut self) -> bool {
        let Some(input) = ScaleInput::parse(&self.value_box.input, self.window.decimal) else {
            self.digest = self.catalog.text("digest-scale-invalid-factor");
            return false;
        };
        if let Some((drag, _)) = self.scale_session() {
            let mut drag = drag.clone();
            // A refused value leaves the gesture open for another try.
            match input.factors(drag.drives, drag.extent_mm) {
                Ok(factors) => drag.factors = factors,
                Err(key) => {
                    self.digest = self.catalog.text(key);
                    return false;
                }
            }
            self.take_scale_session(None);
            return self.commit_scale_drag(&drag);
        }
        // A refused correction leaves the last step open for another value.
        if self.current_scale_correction().is_some() {
            return self.correct_last_scale(input);
        }
        self.scale_selected_by(input)
    }

    fn apply_typed_rotate(&mut self) -> bool {
        if let Some(applied) = self.apply_typed_copy_array() {
            return applied;
        }
        let Some(angle_degrees) =
            crate::length_input::parse_angle_degrees(&self.value_box.input, self.window.decimal)
                .filter(|angle| angle.abs() <= 360.0)
        else {
            self.digest = self.catalog.text("digest-rotate-invalid-angle");
            return false;
        };
        // As in Move, the angle turns the way the pointer turned, or the
        // way the turn it corrects went.
        let turned = match self.rotate_session() {
            Some((drag, _)) => drag.angle_degrees,
            None => self
                .current_rotate_correction()
                .map_or(0.0, |(_, previous)| previous.angle_degrees),
        };
        let angle_degrees = if turned < 0.0 {
            -angle_degrees
        } else {
            angle_degrees
        };
        // With no gesture in flight the value box edits the turn that just
        // happened rather than adding a second one.
        if self.rotate_session().is_none() && self.correct_last_rotation(angle_degrees) {
            return true;
        }
        if !rotation_is_meaningful(angle_degrees) {
            self.digest = self.catalog.text("digest-rotate-invalid-angle");
            return false;
        }
        // A gesture in flight already knows its centre and axis; typing an
        // angle replaces the one read from the pointer.
        if let Some(mut drag) = self.take_rotate_session(None) {
            drag.angle_degrees = angle_degrees;
            return self.commit_rotate_drag(&drag);
        }
        self.rotate_selected(angle_degrees)
    }

    fn apply_typed_push_pull(&mut self) -> bool {
        // An unreadable value is refused before the gesture or the Push/Pull
        // it would correct is touched. Zero is refused too, except as a
        // correction, which returns the face where it was, as with Rotate.
        let corrected = (self.current_last_push_pull())
            .filter(|last| match &self.selection.primary {
                Some(primary) => *primary == last.selection,
                // Another part selected as a whole is the one to push or pull.
                None => (self.selected_instance_paths().iter())
                    .all(|path| *path == last.selection.instance_path),
            })
            .cloned();
        // A pocket used its outline up, so no face is there to return to.
        let returns_face = (corrected.as_ref())
            .is_some_and(|last| self.occurrence_in_active_context(&last.selection.instance_path));
        if parse_distance_mm(&self.value_box.input, self.window.decimal)
            .is_none_or(|distance| !returns_face && distance.abs() <= limits::MIN_LENGTH_MM)
        {
            self.digest = self.catalog.text("digest-push-pull-invalid-distance");
            return false;
        }
        // A value typed right after an exact-face Push/Pull corrects that
        // face, whether the selection was cleared or still holds the pushed
        // face (re-bound by Undo and Redo, so its recorded binding is used).
        if let Some(last) = corrected {
            self.selection.primary = Some(last.selection);
            self.selection.topological = last.topological;
        }
        let Some(selection) = self.selection.primary.clone() else {
            self.refuse_push_pull_without_face();
            return false;
        };
        // A value typed straight after a Push/Pull is planned as an absolute
        // replacement against its guarded parent. The committed tip remains
        // untouched throughout chooser and preview interaction.
        let correction = self
            .current_last_push_pull()
            .filter(|operation| operation.selection == selection);
        let planning = correction
            .and_then(|_| self.document.tip_replacement_parent().ok())
            .map_or(SmartPushPullPlanning::Append, |parent| {
                SmartPushPullPlanning::TipReplacement(parent)
            });
        PushPullTool.cancel(self);
        self.push_pull.distance_input = self.value_box.input.clone();
        // A shape on a part whose exact solid is still being evaluated parks
        // the value below for the frame that publishes the solid, as a drag
        // does: waiting here froze the window for the whole evaluation.
        let started = self.start_preview_for(planning);
        let changed = self.push_pull_changed_shape();
        // What a drawn shape is cut into, and what it is not, is said by its own edit.
        let drawn = self.has_drawn_shape_preview();
        if started && self.confirm_push_pull_preview() {
            if let Some(distance) =
                parse_distance_mm(&self.value_box.input, self.window.decimal).filter(|_| !drawn)
            {
                self.digest = self.exact_value_digest(distance);
            }
            if let Some(definition_id) = changed {
                self.note_changed_copies_of([&definition_id]);
            }
            return true;
        }
        if self.face_offset_failed() {
            // The status line already names why the exact offset failed.
            return false;
        }
        self.await_program_if_planning();
        // The failed preview already named why nothing was applied.
        false
    }

    /// A typed `x3` or `/3`, which makes the copies of the last copying Move or Rotate again;
    /// nothing for any other value.
    fn apply_typed_copy_array(&mut self) -> Option<bool> {
        let value = self.value_box.input.trim();
        if !is_copy_array(value) {
            return None;
        }
        let Some(array) = parse_copy_array(value, self.window.decimal) else {
            self.digest = self.catalog.format(
                "digest-copy-array-invalid",
                &BTreeMap::from([("limit", MAX_CAD_GENERATED_OCCURRENCES.to_string())]),
            );
            return Some(false);
        };
        if let Some(previous) = self.current_drawing_copy() {
            return Some(
                self.copy_drawing_objects_again(DrawingCopyCorrection { array, ..previous }),
            );
        }
        if self.active_tool == ActiveTool::Rotate {
            if let Some((_, mut turn)) = self.current_rotate_correction()
                && let Some(copied) = turn.copied.take()
            {
                return Some(self.apply_rotate_copy(Copied { array, ..copied }, turn));
            }
        } else if let Some((_, MoveCopyCorrection { copied, delta_mm })) =
            self.current_move_copy_correction()
        {
            let copied = Copied { array, ..copied };
            return Some(self.apply_move_copy(MoveCopyCorrection { copied, delta_mm }));
        }
        self.digest = self.catalog.text("digest-copy-array-unavailable");
        Some(false)
    }

    fn apply_typed_move(&mut self) -> bool {
        if let Some(applied) = self.apply_typed_copy_array() {
            return applied;
        }
        match self.typed_move() {
            Some(TypedMove::AlongAxis {
                delta_mm: Some(delta_mm),
                ..
            }) => self.apply_typed_move_vector(delta_mm, false),
            Some(TypedMove::AlongAxis { delta_mm: None, .. }) => {
                self.digest = self.catalog.text("digest-move-direction-missing");
                false
            }
            Some(TypedMove::Vector(delta_mm)) => self.apply_typed_move_vector(delta_mm, true),
            Some(TypedMove::To(delta_mm)) => self.apply_typed_move_to(delta_mm),
            Some(TypedMove::Distance { distance_mm, .. }) => {
                self.apply_typed_move_distance(distance_mm)
            }
            None => {
                let read = parse_point(&self.value_box.input, self.window.decimal).is_some();
                self.digest = self.catalog.text(if read {
                    "digest-nothing-to-apply"
                } else {
                    "digest-move-invalid"
                });
                false
            }
        }
    }

    /// Moves by `delta_mm` to a typed point, measured from where the part is now: with no
    /// gesture it is a move of its own, never a correction of the last one.
    fn apply_typed_move_to(&mut self, delta_mm: Vec3) -> bool {
        if length(delta_mm) < limits::MIN_LENGTH_MM {
            self.digest = self.catalog.text("digest-move-already-there");
            return false;
        }
        if self.move_session().is_none() {
            self.end_transform_correction();
        }
        self.apply_typed_move_vector(delta_mm, true)
    }

    /// What the text in the Move field does, read once for both the move and
    /// the preview above the field.
    pub(crate) fn typed_move(&self) -> Option<TypedMove> {
        let input = &self.value_box.input;
        if is_point(input) {
            let ([x, y], z) = parse_point(input, self.window.decimal)?;
            let from = match self.move_session() {
                Some((drag, _)) => drag.pointer_start_world,
                None => Vec3::from(self.selection_measures()?.world_min_mm),
            };
            let to = Vec3::new(x, y, z.unwrap_or(from.z));
            return Some(TypedMove::To(to - from));
        }
        let way = self.typed_move_way();
        // A pinned axis turns a plain number into travel along that axis,
        // which is how a part gets set down exactly 25 mm higher. It goes
        // the way the pointer points along the axis, the axis itself when
        // no drag shows one, and nowhere while a drag shows none yet.
        let axis_travel = self.gesture.transform.move_axis_lock.and_then(|axis| {
            let distance_mm = parse_distance_mm(input, self.window.decimal)?;
            let unit = axis_direction(axis);
            let toward = match way.map(|way| dot(way, unit)) {
                Some(along) if along.abs() >= ketchup_model::tolerance::ROUNDING => {
                    Some(along.signum())
                }
                Some(_) => Some(1.0),
                None if self.move_session().is_some() => None,
                None => Some(1.0),
            };
            (distance_mm.abs() >= 0.01).then(|| TypedMove::AlongAxis {
                axis,
                delta_mm: toward.map(|toward| unit * (toward * distance_mm)),
                distance_mm,
            })
        });
        axis_travel
            .or_else(|| parse_move_vector(input, self.window.decimal).map(TypedMove::Vector))
            .or_else(|| {
                let distance_mm = parse_distance_mm(input, self.window.decimal)?;
                Some(TypedMove::Distance {
                    delta_mm: way.map(|way| way * (distance_mm / length(way))),
                    distance_mm,
                })
            })
    }

    /// The way a typed Move distance goes: the way a drag in flight shows,
    /// or went along the axis pinned since, else the way the Move it corrects
    /// went. None while a drag shows no way yet, and with nothing to correct.
    fn typed_move_way(&self) -> Option<Vec3> {
        if let Some((drag, _)) = self.move_session() {
            if length(drag.delta_mm) >= 0.01 {
                return Some(drag.delta_mm);
            }
            return drag.pinned_way;
        }
        if let Some(previous) = self.current_drawing_copy() {
            return Some(previous.delta_mm);
        }
        let session = self
            .transform_tool
            .correction
            .as_ref()
            .filter(|session| self.correction_session_is_current(session))?;
        match &session.operation {
            CorrectionOperation::Move(previous) => Some(previous.direction),
            CorrectionOperation::MoveCopy(previous) => {
                (length(previous.delta_mm) > 0.0).then_some(previous.delta_mm)
            }
            CorrectionOperation::Rotate(_) | CorrectionOperation::Scale(_) => None,
        }
    }

    /// Moves by `delta_mm`; `exact_vector` when it was typed as a vector, which
    /// a later value may correct as a vector too.
    fn apply_typed_move_vector(&mut self, delta_mm: Vec3, exact_vector: bool) -> bool {
        let applied = format_vector_mm(delta_mm);
        // A gesture in flight already knows its target and its copy mode;
        // typing a value replaces the one the pointer is showing.
        if length(delta_mm) > 0.0
            && let Some(mut drag) = self.take_move_session(None)
        {
            drag.delta_mm = delta_mm;
            if self.commit_move_drag(&drag) {
                self.set_move_vector_correction_enabled(exact_vector);
                return self.move_applied(applied);
            }
            return false;
        }
        if self.current_move_copy_correction().is_some() {
            return self.correct_move_copy_delta(delta_mm) && self.move_applied(applied);
        }
        if let Some(previous) = self.current_drawing_copy() {
            let copied = DrawingCopyCorrection {
                delta_mm,
                ..previous
            };
            return self.copy_drawing_objects_again(copied) && self.move_applied(applied);
        }
        // A distance along the pinned axis corrects any Move; a vector only
        // one typed as a vector.
        let previous = self
            .current_move_correction()
            .filter(|(_, operation)| operation.accepts_vector_correction || !exact_vector);
        if self.transform_tool.correction.is_some() && previous.is_none() {
            self.end_transform_correction();
        }
        if let Some((selection, previous)) = previous {
            if self.correct_move_delta(selection, previous, delta_mm, true) {
                return self.move_applied(applied);
            }
            self.end_transform_correction();
            return false;
        }
        if self.move_selected(delta_mm) {
            self.set_move_vector_correction_enabled(exact_vector);
            return self.move_applied(applied);
        }
        self.digest = self.catalog.text("digest-nothing-to-apply");
        false
    }

    /// Moves `distance_mm` the way the gesture points, or corrects the last
    /// Move to that distance along its own way.
    fn apply_typed_move_distance(&mut self, distance_mm: f64) -> bool {
        let applied = format_signed_mm(distance_mm);
        // A gesture in flight travels the typed distance the way the pointer
        // shows; before the pointer shows a way there is none.
        if let Some((drag, _)) = self.move_session() {
            let shown_mm = length(drag.delta_mm);
            if shown_mm < 0.01 || distance_mm.abs() < 0.01 {
                self.digest = self.catalog.text("digest-move-direction-missing");
                return false;
            }
            let Some(mut drag) = self.take_move_session(None) else {
                return false;
            };
            drag.delta_mm = drag.delta_mm * (distance_mm / shown_mm);
            return self.commit_move_drag(&drag) && self.move_applied(applied);
        }
        if let Some((_, previous)) = self.current_move_copy_correction() {
            let previous_distance_mm = length(previous.delta_mm);
            if previous_distance_mm > 0.0 {
                let delta_mm = previous.delta_mm * (distance_mm / previous_distance_mm);
                return self.correct_move_copy_delta(delta_mm) && self.move_applied(applied);
            }
            self.end_transform_correction();
        }
        if let Some(previous) = self.current_drawing_copy() {
            let delta_mm = previous.delta_mm * (distance_mm / length(previous.delta_mm));
            let copied = DrawingCopyCorrection {
                delta_mm,
                ..previous
            };
            return self.copy_drawing_objects_again(copied) && self.move_applied(applied);
        }
        let previous = self.current_move_correction();
        if self.transform_tool.correction.is_some() && previous.is_none() {
            self.end_transform_correction();
        }
        if let Some((selection, previous)) = previous {
            let correction_mm = distance_mm - previous.applied_distance_mm;
            if correction_mm.abs() < 0.01
                || self.correct_move_delta(
                    selection,
                    previous.clone(),
                    previous.direction * distance_mm,
                    false,
                )
            {
                return self.move_applied(applied);
            }
            self.end_transform_correction();
            return false;
        }
        // Neither a drag nor a Move to correct shows a way to go.
        self.digest = self.catalog.text("digest-move-direction-missing");
        false
    }

    /// Says that the typed `value` was applied; of a drawing whose followed areas are found
    /// first, the status line keeps saying that until they are.
    pub(super) fn move_applied(&mut self, value: String) -> bool {
        if let Some(awaited) = &mut self.solid_tools.drawing_edit_awaits_regions {
            awaited.typed = Some(value);
            return true;
        }
        self.digest = self.catalog.format(
            "digest-exact-move-applied",
            &BTreeMap::from([("value", value)]),
        ) + &self.corrected_copy_note();
        true
    }

    /// A typed value for a tool without a gesture: Hole, Draft and the Dimension tools.
    fn apply_typed_without_gesture(&mut self) -> bool {
        match self.active_tool {
            ActiveTool::Hole => {
                // The size is typed first; the hole lands where the face is clicked.
                let read = hole_spec(&self.value_box.input, self.window.decimal);
                let says = read.map_or("digest-hole-invalid-size", |_| "status-hole-face");
                self.digest = self.catalog.text(says);
                false
            }
            ActiveTool::Draft => {
                // The angle is typed first; the draft is sent when the neutral face is clicked.
                let read = parse_angle_degrees(&self.value_box.input, self.window.decimal);
                let says = read.map_or("digest-draft-invalid-angle", |_| "status-draft-neutral");
                self.digest = self.catalog.text(says);
                false
            }
            ActiveTool::OffsetUnderlayLine if self.gesture.underlay_offset.is_some() => {
                // The distance is typed first; the side is clicked.
                let read = parse_distance_mm(&self.value_box.input, self.window.decimal)
                    .filter(|distance| *distance > 0.0);
                let says = read.map_or("digest-sketch-invalid-length", |_| self.status_key);
                self.digest = self.catalog.text(says);
                false
            }
            _ if self.places_dimension_line() => self.apply_typed_dimension_line(),
            _ => {
                self.digest = self.catalog.text("digest-nothing-to-apply");
                false
            }
        }
    }
}

const MULTIPLY_MARKS: [char; 4] = ['x', 'X', '*', '×'];

/// Whether text typed in Move or Rotate is a copy array count: `x5`, `5x`, `/4` or `4/`.
pub(crate) fn is_copy_array(input: &str) -> bool {
    let marks = ['x', 'X', '*', '×', '/'];
    let trimmed = input.trim();
    trimmed.starts_with(marks) || trimmed.ends_with(marks)
}

fn parse_copy_array(input: &str, decimal: DecimalSeparator) -> Option<CopyArray> {
    let trimmed = input.trim();
    // Before or after the count, as SketchUp takes both: `x5` and `5x`.
    let marked = |marks: &[char]| {
        trimmed
            .strip_prefix(marks)
            .or_else(|| trimmed.strip_suffix(marks))
    };
    let array: (fn(usize) -> CopyArray, _) = match marked(&MULTIPLY_MARKS) {
        Some(count) => (CopyArray::Multiply, count),
        None => (CopyArray::Divide, marked(&['/'])?),
    };
    let count = crate::length_input::read_whole::<usize>(array.1, decimal).ok()?;
    // The limit is checked against the number of new parts, which the
    // caller knows.
    (count >= 1).then(|| array.0(count))
}

/// A typed Move value: a distance along the pinned axis, a vector, a point to
/// go to, or a distance the way the gesture points.
/// `delta_mm` is where a distance goes, once a way to go is known.
pub(crate) enum TypedMove {
    AlongAxis {
        axis: Axis,
        delta_mm: Option<Vec3>,
        distance_mm: f64,
    },
    Vector(Vec3),
    /// How far the point typed is from the corner taken, or from the lowest
    /// corner of the selection while nothing is taken.
    To(Vec3),
    Distance {
        delta_mm: Option<Vec3>,
        distance_mm: f64,
    },
}

/// A typed Move vector: two or three lengths separated like any values of
/// the window (`12,5;0`, `30x40x0`, `2:5`). One value is a distance, never a
/// vector.
fn parse_move_vector(input: &str, decimal: DecimalSeparator) -> Option<Vec3> {
    let values = crate::length_input::parse_length_list(input, decimal, 2..=3)?;
    let vector = match values.as_slice() {
        [x, y] => Vec3::new(*x, *y, 0.0),
        [x, y, z] => Vec3::new(*x, *y, *z),
        _ => return None,
    };
    (vector.x.is_finite() && vector.y.is_finite() && vector.z.is_finite()).then_some(vector)
}
