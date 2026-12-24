//! Ortho (Peťo 2026-12-08, bod 7): while it is on, a line drawn, a move and a grip
//! dragged go only straight along an axis of the drawing — the one the pointer is
//! nearest — so a wall is drawn square without pinning an axis for each line. F8 or the
//! ORTHO button in the status bar turns it on and off; the choice is kept for the next
//! start beside the color scheme. An axis pinned with an arrow key still wins.

use super::underlay_snapping::underlay_of;
use crate::*;

/// `delta` kept only along the axis it goes furthest, the others dropped.
pub(crate) fn square(delta: Vec3) -> Vec3 {
    let [x, y, z] = [delta.x.abs(), delta.y.abs(), delta.z.abs()];
    if x >= y && x >= z {
        Vec3::new(delta.x, 0.0, 0.0)
    } else if y >= z {
        Vec3::new(0.0, delta.y, 0.0)
    } else {
        Vec3::new(0.0, 0.0, delta.z)
    }
}

/// A screen offset kept only across or only up the screen, whichever is longer.
pub(crate) fn square_on_screen(delta: Vec2) -> Vec2 {
    if delta.x.abs() >= delta.y.abs() {
        Vec2::new(delta.x, 0.0)
    } else {
        Vec2::new(0.0, delta.y)
    }
}

impl KetchupApp {
    /// Whether Ortho is on.
    #[must_use]
    pub const fn ortho(&self) -> bool {
        self.window.ortho
    }

    /// Turns Ortho on or off, kept for the next start.
    pub fn set_ortho(&mut self, on: bool) {
        self.window.ortho = on;
        self.digest = self.catalog.text(if on {
            "digest-ortho-on"
        } else {
            "digest-ortho-off"
        });
        self.remember_display_settings();
    }

    /// The point a shape being drawn takes under the pointer: for a line with Ortho on and
    /// no axis pinned, straight along an axis from where it starts.
    pub(crate) fn sketch_point_at_screen(&self, pointer: Pos2, rect: Rect) -> Option<Vec3> {
        let point = self.sketch_point_at_screen_unsquared(pointer, rect)?;
        Some(match self.gesture.sketch.start {
            Some(start)
                if self.window.ortho
                    && self.active_tool == ActiveTool::Line
                    && self.gesture.sketch.axis_lock.is_none() =>
            {
                self.squared_from(start, point)
            }
            _ => point,
        })
    }

    /// `point` moved straight along an axis from `start`: one of the model's, or of the
    /// drawing plane when that is sloped, so the line stays on the face it is drawn on.
    fn squared_from(&self, start: Vec3, point: Vec3) -> Vec3 {
        let frame = self.drawing_frame(Some(start));
        let sloped = frame
            .normal
            .iter()
            .all(|value| value.abs() < 1.0 - ROUNDING);
        if sloped && drawing_plane::point_in_frame(point, frame) {
            let way = square(self.drawing_local_delta(start, point));
            return self.drawing_world_delta(start, way);
        }
        start + square(point - start)
    }

    /// Re-reads a move from the pointer: with Shift held (`shift`) or Ortho on and no axis
    /// pinned, straight along an axis, and so a snap taken off the axis too
    /// (R1223og-MV-5). A drawing goes along an axis of its own plane.
    pub(crate) fn advance_move(&self, drag: &mut MoveDrag, pointer: Pos2, rect: Rect, shift: bool) {
        let axial = shift || self.window.ortho;
        self.track_move(drag, pointer, rect, axial);
        if axial && drag.axis.is_none() {
            let mut way = drag.delta_mm;
            if let Some(underlay) = underlay_of(&drag.selection)
                && let Some(underlay) = self.document.current().underlay(underlay)
            {
                match underlay.view.plane.axes().2 {
                    0 => way.x = 0.0,
                    1 => way.y = 0.0,
                    _ => way.z = 0.0,
                }
            }
            drag.delta_mm = square(way);
        }
    }

    /// `point` of the document a grip at `from` is dragged to: with Ortho on, straight
    /// across or up the drawing from it.
    pub(crate) fn ortho_grip_point(&self, from: [f64; 2], point: [f64; 2]) -> [f64; 2] {
        if !self.window.ortho {
            return point;
        }
        let way = square(Vec3::new(point[0] - from[0], point[1] - from[1], 0.0));
        [from[0] + way.x, from[1] + way.y]
    }

    /// The ORTHO button of the status bar: lit while Ortho is on, a click turns it over.
    pub(crate) fn ortho_button(&mut self, ui: &mut egui::Ui) {
        let label = self.catalog.text("status-ortho");
        let tip = format!(
            "{} ({})",
            self.catalog.text("command-ortho"),
            crate::keymap::shortcut_text(&self.catalog, AppCommand::Ortho)
        );
        let button = ui.selectable_label(
            self.window.ortho,
            egui::RichText::new(label).monospace().size(10.5),
        );
        if button.on_hover_text(tip).clicked() {
            self.set_ortho(!self.window.ortho);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_way_is_kept_along_the_axis_it_goes_furthest() {
        assert_eq!(
            square(Vec3::new(30.0, -12.0, 1.0)),
            Vec3::new(30.0, 0.0, 0.0)
        );
        assert_eq!(
            square(Vec3::new(3.0, -12.0, 1.0)),
            Vec3::new(0.0, -12.0, 0.0)
        );
        assert_eq!(square(Vec3::new(3.0, 2.0, -9.0)), Vec3::new(0.0, 0.0, -9.0));
        assert_eq!(square_on_screen(Vec2::new(-4.0, 9.0)), Vec2::new(0.0, 9.0));
    }
}
