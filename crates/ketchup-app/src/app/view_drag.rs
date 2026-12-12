//! A right drag in the viewport: it moves the drawing in a plan, elevation or side view
//! and turns the model in any other view.

use crate::*;
use ketchup_model::tolerance::STRAIGHT_VIEW_ANGLE_RAD;

impl KetchupApp {
    /// Whether the view is a parallel plan, elevation or side view: it looks
    /// straight down or up, or level along an axis. There a right drag moves
    /// the drawing, as in a drafting program, instead of turning it.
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

    /// The help card text of the armed tool. The Select card says what a right
    /// drag does in this view: move the drawing or turn the model.
    #[must_use]
    pub fn tool_hint_key(&self) -> &'static str {
        if self.active_tool == ActiveTool::Select && self.looks_straight_along_an_axis() {
            "hint-select-flat"
        } else {
            self.active_tool.hint_key()
        }
    }

    pub(super) fn right_drag(&mut self, ui: &egui::Ui, pointer_delta: Vec2) {
        if self.looks_straight_along_an_axis() {
            self.camera.pan += pointer_delta;
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else {
            self.orbit(pointer_delta);
        }
    }
}
