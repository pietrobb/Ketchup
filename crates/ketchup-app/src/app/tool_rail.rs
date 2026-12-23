//! The tool rail on the left edge of the window.

use crate::*;

impl KetchupApp {
    pub(crate) fn show_tool_rail(&mut self, ui: &mut egui::Ui) {
        // Grouped the way the design groups them: pick, draw, modify, measure,
        // navigate. A group boundary draws a hairline.
        const TOOLS: [(AppCommand, u8); 19] = [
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
            (AppCommand::TrimUnderlayLine, 2),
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
        const SPACING: f32 = 2.0;
        // Below Delete and between the last tool and Delete.
        const FOOT: f32 = 12.0 + 8.0;
        let palette = self.palette();
        // A maximized window on a 1920×1080 laptop at 125–150 % (Peťo's kind of screen)
        // is shorter than the rail at full size: the group gaps and then the buttons
        // shrink so every tool, the brush under the hand last, and Delete stay on
        // screen; in a window shorter still the tools scroll and Delete stays put.
        let buttons = TOOLS.iter().fold(1.0, |count, _| count + 1.0);
        let breaks = (TOOLS.windows(2))
            .filter(|pair| pair[0].1 != pair[1].1)
            .fold(0.0, |count, _| count + 1.0);
        let fixed = |gap: f32| buttons * SPACING + breaks * (2.0 * gap + 1.0 + SPACING) + FOOT;
        let height = ui.available_height();
        let gap = if height >= buttons * TOOL_BUTTON_SIZE + fixed(5.0) {
            5.0
        } else {
            2.0
        };
        let size = ((height - fixed(gap)) / buttons).clamp(TOOL_ICON_SIZE + 2.0, TOOL_BUTTON_SIZE);
        ui.vertical_centered(|ui| {
            ui.spacing_mut().item_spacing.y = SPACING;
            egui::ScrollArea::vertical()
                .auto_shrink([false, true])
                .max_height((height - size - FOOT).max(size))
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        let mut group = TOOLS[0].1;
                        for (id, tool_group) in TOOLS {
                            if tool_group != group {
                                group = tool_group;
                                ui.add_space(gap);
                                let (rule, _) =
                                    ui.allocate_exact_size(Vec2::new(20.0, 1.0), Sense::hover());
                                ui.painter().rect_filled(rule, 0.0, palette.line);
                                ui.add_space(gap);
                            }
                            self.show_rail_tool(ui, id, size);
                        }
                    });
                });
            ui.add_space((ui.available_height() - size - 12.0).max(0.0));
            let enabled = self.command_enabled(AppCommand::Delete);
            let response = ui.add_enabled(
                enabled,
                egui::Button::new("")
                    .frame(false)
                    .min_size(Vec2::splat(size)),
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

    /// One tool button of the rail, `size` points square.
    fn show_rail_tool(&mut self, ui: &mut egui::Ui, id: AppCommand, size: f32) {
        let spec = CommandRegistry::spec(id);
        let active = spec.tool == Some(self.active_tool)
            || (id == AppCommand::MatchProperties
                && (self.selection.underlay_brush().is_some() || self.gesture.brush_awaits_source));
        let enabled = self.command_enabled(id);
        let label = self.catalog.text(spec.label_key);
        let response = ui.add_enabled(
            enabled,
            egui::Button::new("")
                .frame(false)
                .min_size(Vec2::splat(size)),
        );
        self.paint_rail_button(ui, &response, id, enabled, active);
        name_widget(&response, enabled, &label);
        let arguments = BTreeMap::from([
            ("tool", label.clone()),
            ("shortcut", keymap::shortcut_text(&self.catalog, spec.id)),
        ]);
        // A selected outline that Offset does not take says why.
        let unavailable = Some(id)
            .filter(|id| *id == AppCommand::PlanarOffset)
            .and_then(|id| self.profile_unavailable_key(id))
            .map_or_else(
                || self.catalog.format("tool-tooltip-unavailable", &arguments),
                |key| self.catalog.text(key),
            );
        if response
            .on_hover_text(self.catalog.format("tool-tooltip", &arguments))
            .on_disabled_hover_text(unavailable)
            .clicked()
        {
            self.dispatch_command(id);
        }
    }
}
