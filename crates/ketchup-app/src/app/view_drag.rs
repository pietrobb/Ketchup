//! A right drag pans the viewport in both parallel and perspective views; Orbit turns it.

use crate::*;
use ketchup_model::tolerance::STRAIGHT_VIEW_ANGLE_RAD;

/// The angle `pitch` turned by `turn`, kept between -PI, the view from below, and 0, the one
/// from above. A view an older Kečup saved past them only turns back towards the nearer one,
/// so that no orbit begins with a jump.
fn orbited_pitch(pitch: f32, turn: f32) -> f32 {
    use std::f32::consts::{FRAC_PI_2, PI, TAU};
    let (below, above) = if pitch > FRAC_PI_2 {
        (PI, TAU)
    } else {
        (-PI, 0.0)
    };
    let pitch = (pitch + turn).clamp(below.min(pitch), above.max(pitch));
    if pitch >= PI { pitch - TAU } else { pitch }
}

impl KetchupApp {
    pub(crate) fn camera_view_state(&self) -> CameraViewState {
        CameraViewState {
            projection_mode: self.camera.projection_mode,
            yaw: self.camera.yaw,
            pitch: self.camera.pitch,
            target_z: self.camera.target_z,
            zoom: self.camera.zoom,
            pan: self.camera.pan,
            view: self.view,
        }
    }

    pub(crate) fn set_camera_view_state(&mut self, state: CameraViewState) {
        self.camera.projection_mode = state.projection_mode;
        self.camera.yaw = state.yaw;
        self.camera.pitch = state.pitch;
        self.camera.target_z = state.target_z;
        self.camera.zoom = state.zoom;
        self.camera.pan = state.pan;
        self.view = state.view;
        self.refresh_camera_distance();
    }

    pub(crate) fn remember_camera_change(&mut self, before: CameraViewState) -> bool {
        if self.camera_view_state() == before {
            return false;
        }
        self.camera.previous_view = Some(before);
        true
    }

    pub fn previous_view(&mut self) {
        let Some(previous) = self.camera.previous_view.take() else {
            return;
        };
        let current = self.camera_view_state();
        self.set_camera_view_state(previous);
        self.camera.previous_view = Some(current);
        self.digest = self.catalog.text("digest-previous-view");
    }

    /// Whether the view is a parallel plan, elevation or side view: it looks
    /// straight down or up, or level along an axis.
    #[must_use]
    pub fn looks_straight_along_an_axis(&self) -> bool {
        use std::f64::consts::FRAC_PI_2;
        let quarters = |angle: f32| f64::from(angle) / FRAC_PI_2;
        let on_a_quarter = |angle: f32| {
            ((quarters(angle) - quarters(angle).round()) * FRAC_PI_2).abs()
                < STRAIGHT_VIEW_ANGLE_RAD
        };
        let level = quarters(self.camera.pitch).round().rem_euclid(2.0) > 0.5;
        self.camera.projection_mode == ProjectionMode::Parallel
            && on_a_quarter(self.camera.pitch)
            && (!level || on_a_quarter(self.camera.yaw))
    }

    /// The step a tool of a drawing waits for, else how the tool works; the Select card uses
    /// drawing terminology for flat views.
    #[must_use]
    pub fn tool_hint_key(&self) -> &'static str {
        if self.active_tool == ActiveTool::Select && self.looks_straight_along_an_axis() {
            "hint-select-flat"
        } else if self.active_tool.asks_for(self.status_key) {
            self.status_key
        } else {
            self.active_tool.hint_key()
        }
    }

    pub(crate) fn orbit(&mut self, pointer_delta: Vec2) {
        self.camera.yaw += pointer_delta.x * 0.006;
        self.camera.pitch = orbited_pitch(self.camera.pitch, pointer_delta.y * 0.006);
    }

    pub(super) fn right_drag(&mut self, ui: &egui::Ui, pointer_delta: Vec2) {
        self.camera.pan += pointer_delta;
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
}
