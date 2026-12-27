//! The Leader tool on a drawing (K4, "odkaz s popisom"): a click on the point the leader
//! points at, a click on each bend, the last where its text begins, and the text typed (a
//! `|` starts a new line) drawn with Enter, on the layer drawn into, one Undo step. Its tip
//! is marked as the Dimension style window chooses for leaders, an arrow, a dot or a
//! slanted tick, as large as a dimension's, its text as high as a dimension's.

use crate::app::underlay_draw::UnderlayDrawTarget;
use crate::app::underlay_edit::{FindRegions, UnderlayEditError};
use crate::*;
use ketchup_model::underlay::UnderlayId;
use ketchup_model::underlay::leader::{Leader, MAX_LEADER_POINTS, plan_underlay_leader};

/// The text of a leader as typed into the value box: each `|` starts a new line, and the
/// blank lines go.
pub(crate) fn leader_text(typed: &str) -> String {
    (typed.split('|').map(str::trim))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The first line of a leader's `text`, which names it in the status line.
pub(crate) fn first_line(text: &str) -> String {
    text.lines().next().map_or_else(String::new, str::to_owned)
}

impl ActiveTool {
    /// Whether the value box takes any text typed in it: in the Text into drawing and the
    /// Leader tools.
    pub(crate) const fn takes_text(self) -> bool {
        matches!(self, Self::UnderlayText | Self::UnderlayLeader)
    }
}

impl KetchupApp {
    /// One click of the Leader tool at `pointer`: the point the leader points at, then
    /// each bend after it.
    pub(crate) fn click_underlay_leader(&mut self, pointer: Pos2, rect: Rect) {
        let Some(point) = self.viewport_point_at_screen(pointer, rect, 0.0) else {
            return;
        };
        let Some(target) = self.underlay_draw_target() else {
            return;
        };
        let snapshot = self.document.current();
        let Some(underlay) = snapshot.underlay(target.underlay) else {
            return;
        };
        let at = underlay.to_local([point.x, point.y]);
        let points = &mut self.gesture.underlay_leader;
        // A second click on the same spot, as of a double click, adds no bend.
        if points.last() == Some(&at) {
            return;
        }
        if points.len() >= MAX_LEADER_POINTS {
            self.digest = self.catalog.text("digest-underlay-leader-full");
            return;
        }
        points.push(at);
        self.status_key = "status-underlay-leader-next";
    }

    /// Enter in the Leader tool: the leader through the points clicked, with the text
    /// typed, goes into the drawing.
    pub(crate) fn confirm_underlay_leader(&mut self) -> bool {
        let text = leader_text(&self.value_box.input);
        if text.is_empty() {
            self.digest = self.catalog.text("digest-underlay-leader-text-required");
            return false;
        }
        let Some((target, leader)) = self
            .underlay_leader_through(None, text)
            .filter(|(_, leader)| leader.is_valid())
        else {
            self.digest = self.catalog.text("digest-underlay-leader-points-required");
            return false;
        };
        self.gesture.underlay_leader.clear();
        self.value_box.input.clear();
        self.status_key = "status-underlay-leader-tip";
        self.draw_underlay_leader(target.underlay, target.layer, leader)
    }

    /// The leader through the points clicked and `cursor`, in the millimetres of the lines
    /// of the drawing drawn into, with `text`, in the style of the Dimension style window.
    fn underlay_leader_through(
        &self,
        cursor: Option<[f64; 2]>,
        text: String,
    ) -> Option<(UnderlayDrawTarget, Leader)> {
        let target = self.underlay_draw_target()?;
        let snapshot = self.document.current();
        let underlay = snapshot.underlay(target.underlay)?;
        let style = self.window.dimension.style(underlay.scale());
        let mut points = self.gesture.underlay_leader.clone();
        points.extend(cursor);
        let mut leader = Leader::new(points, text, style.mark_size_mm, style.text_height_mm);
        leader.mark = self.window.dimension.leader_mark;
        Some((target, leader))
    }

    fn draw_underlay_leader(
        &mut self,
        underlay: UnderlayId,
        layer: String,
        leader: Leader,
    ) -> bool {
        let first_line = first_line(&leader.text);
        let drawn = {
            let (layer, leader) = (layer.clone(), leader.clone());
            self.edit_underlay_drawing(underlay, FindRegions::OffUiThread, move |snapshot, _| {
                plan_underlay_leader(snapshot, underlay, &layer, leader)
            })
        };
        match drawn {
            Err(UnderlayEditError::FindingRegions(batch)) => {
                self.await_followed_regions(batch, move |app| {
                    app.draw_underlay_leader(underlay, layer, leader);
                });
                true
            }
            Ok(changes) => {
                let note = self.hidden_layer_note(underlay, &layer);
                self.digest = self.catalog.format(
                    "digest-underlay-leader-drawn",
                    &BTreeMap::from([("text", first_line), ("layer", layer)]),
                ) + &note
                    + &self.followed_note(&changes);
                true
            }
            Err(error) => {
                self.digest = self.catalog.format(
                    "digest-underlay-edit-failed",
                    &BTreeMap::from([("reason", error.to_string())]),
                );
                false
            }
        }
    }

    /// Once the tip is clicked, the leader on to the pointer, with the text typed so far,
    /// in green.
    pub(crate) fn paint_underlay_leader_preview(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        pointer: Pos2,
    ) {
        if self.gesture.underlay_leader.is_empty() {
            return;
        }
        let Some(cursor) = self.viewport_point_at_screen(pointer, rect, 0.0) else {
            return;
        };
        let Some(target) = self.underlay_draw_target() else {
            return;
        };
        let snapshot = self.document.current();
        let Some(underlay) = snapshot.underlay(target.underlay) else {
            return;
        };
        let at = underlay.to_local([cursor.x, cursor.y]);
        let text = leader_text(&self.value_box.input);
        if let Some((target, leader)) = self.underlay_leader_through(Some(at), text) {
            let painter = painter.with_clip_rect(rect);
            self.paint_dimension_drawing(&painter, rect, target.underlay, &leader.drawing());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::leader_text;

    #[test]
    fn a_bar_typed_starts_a_new_line_of_the_leaders_text() {
        assert_eq!(leader_text("Omietka | MVC 15 mm"), "Omietka\nMVC 15 mm");
        assert_eq!(leader_text(" | Betón C25/30 || "), "Betón C25/30");
        assert_eq!(leader_text("  "), "");
    }
}
