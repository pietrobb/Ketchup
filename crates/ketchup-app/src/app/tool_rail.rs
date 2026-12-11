//! The tool rail on the left edge of the window.

use crate::*;

impl KetchupApp {
    pub(crate) fn show_tool_rail(&mut self, ui: &mut egui::Ui) {
        // Grouped the way the design groups them: pick, draw, modify, measure,
        // navigate. A group boundary draws a hairline.
        const TOOLS: [(AppCommand, u8); 18] = [
            (AppCommand::Select, 0),
            (AppCommand::Line, 1),
            (AppCommand::Rectangle, 1),
            (AppCommand::Circle, 1),
            (AppCommand::Arc, 1),
            (AppCommand::Polygon, 1),
            (AppCommand::Ellipse, 1),
            (AppCommand::Spline, 1),
            (AppCommand::PlanarOffset, 1),
            // Peťo 2026-12-11, bod 11: hatching one click away.
            (AppCommand::HatchIntoUnderlay, 1),
            (AppCommand::PushPull, 2),
            (AppCommand::Move, 2),
            (AppCommand::Rotate, 2),
            (AppCommand::Mirror, 2),
            (AppCommand::Measure, 3),
            (AppCommand::Orbit, 4),
            (AppCommand::Pan, 4),
            // Peťo #16414 k44413, bod 16: the brush right under the hand (Pan).
            (AppCommand::MatchProperties, 4),
        ];
        let palette = self.palette();
        ui.vertical_centered(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let mut group = TOOLS[0].1;
            for (id, tool_group) in TOOLS {
                if tool_group != group {
                    group = tool_group;
                    ui.add_space(5.0);
                    let (rule, _) = ui.allocate_exact_size(Vec2::new(20.0, 1.0), Sense::hover());
                    ui.painter().rect_filled(rule, 0.0, palette.line);
                    ui.add_space(5.0);
                }
                let spec = CommandRegistry::spec(id);
                let active = spec.tool == Some(self.active_tool)
                    || (id == AppCommand::MatchProperties
                        && (self.selection.underlay_brush().is_some()
                            || self.gesture.brush_awaits_source));
                let enabled = self.command_enabled(id);
                let label = self.catalog.text(spec.label_key);
                let response = ui.add_enabled(
                    enabled,
                    egui::Button::new("")
                        .frame(false)
                        .min_size(Vec2::new(TOOL_BUTTON_SIZE, TOOL_BUTTON_SIZE)),
                );
                self.paint_rail_button(ui, &response, id, enabled, active);
                name_widget(&response, enabled, &label);
                let arguments = BTreeMap::from([
                    ("tool", label.clone()),
                    ("shortcut", keymap::shortcut_text(&self.catalog, spec.id)),
                ]);
                if response
                    .on_hover_text(self.catalog.format("tool-tooltip", &arguments))
                    .on_disabled_hover_text(
                        self.catalog.format("tool-tooltip-unavailable", &arguments),
                    )
                    .clicked()
                {
                    self.dispatch_command(id);
                }
            }
            ui.add_space((ui.available_height() - TOOL_BUTTON_SIZE - 12.0).max(0.0));
            let enabled = self.command_enabled(AppCommand::Delete);
            let response = ui.add_enabled(
                enabled,
                egui::Button::new("")
                    .frame(false)
                    .min_size(Vec2::new(TOOL_BUTTON_SIZE, TOOL_BUTTON_SIZE)),
            );
            self.paint_rail_button(ui, &response, AppCommand::Delete, enabled, false);
            name_widget(&response, enabled, &self.command_label(AppCommand::Delete));
            if response
                .on_hover_text(self.catalog.text("tooltip-delete"))
                .on_disabled_hover_text(self.catalog.text("tooltip-delete-unavailable"))
                .clicked()
            {
                self.dispatch_command(AppCommand::Delete);
            }
        });
    }
}
