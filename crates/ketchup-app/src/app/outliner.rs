//! The right dock's outliner and layers: what is in the model, what is visible.

use crate::*;

/// How much further right each level of nested groups starts, in points.
const OUTLINER_INDENT: f32 = 14.0;

impl KetchupApp {
    pub(crate) fn show_outliner(&mut self, ui: &mut egui::Ui) {
        if self.window.panes.outliner_visible {
            let groups = self.outliner_groups();
            let entries = self.outliner_query();
            section_header(ui, self.palette(), &self.catalog.text("dock-outliner"));
            ui.separator();
            // Bounded so the sections below it stay reachable in the dock.
            egui::ScrollArea::vertical()
                .id_salt("outliner-scroll")
                .max_height(280.0)
                .show(ui, |ui| {
                    if self.show_local_component_outliner(ui) {
                        return;
                    }
                    for group in groups {
                        let label = self.catalog.format(
                            "outliner-group",
                            &BTreeMap::from([
                                ("name", group.name),
                                ("count", group.member_count.to_string()),
                            ]),
                        );
                        let object = PickedObject::Group(group.id);
                        let selected = self.object_is_selected(&object);
                        let row = ui.horizontal(|ui| {
                            ui.add_space(f32::from(group.depth) * OUTLINER_INDENT);
                            ui.selectable_label(selected, label)
                        });
                        if row.inner.double_clicked() {
                            self.enter_group_context(group.id);
                        } else if row.inner.clicked() {
                            let additive = ui.input(|input| input.modifiers.shift);
                            self.select_object(object, additive);
                        }
                    }
                    if !entries.is_empty() {
                        ui.separator();
                    }
                    for mut definition in entries {
                        if definition.occurrences.len() == 1 {
                            let occurrence = definition.occurrences.remove(0);
                            let default_name = format!("{} #1", definition.name);
                            let name = if occurrence.name == default_name {
                                definition.name
                            } else {
                                occurrence.name.clone()
                            };
                            let mut arguments = BTreeMap::from([
                                ("name", name),
                                ("dimensions", definition.specification),
                                (
                                    "visibility",
                                    if occurrence.visible { "◉" } else { "○" }.to_owned(),
                                ),
                            ]);
                            let key = if let Some(group_id) = occurrence.parent {
                                arguments.insert(
                                    "group",
                                    self.object_name(&PickedObject::Group(group_id)),
                                );
                                "outliner-object-grouped"
                            } else {
                                "outliner-object"
                            };
                            let response = ui.selectable_label(
                                self.selection.contains(&occurrence.instance_path),
                                self.catalog.format(key, &arguments),
                            );
                            if response.double_clicked() {
                                self.enter_occurrence_context(occurrence.instance_path.clone());
                            } else if response.clicked() {
                                let additive = ui.input(|input| input.modifiers.shift);
                                self.select_from_outliner(occurrence.instance_path, additive);
                            }
                        } else {
                            let count = definition.occurrences.len();
                            let heading = self.catalog.format(
                                "outliner-component",
                                &BTreeMap::from([
                                    ("name", definition.name),
                                    ("count", count.to_string()),
                                    ("dimensions", definition.specification),
                                ]),
                            );
                            let definition_id = definition.id;
                            let response = egui::CollapsingHeader::new(heading)
                                .id_salt(definition_id.0)
                                .show(ui, |ui| {
                                    for occurrence in definition.occurrences {
                                        let mut arguments = BTreeMap::from([
                                            ("name", occurrence.name),
                                            (
                                                "visibility",
                                                if occurrence.visible { "◉" } else { "○" }
                                                    .to_owned(),
                                            ),
                                        ]);
                                        let key = if let Some(group_id) = occurrence.parent {
                                            arguments.insert(
                                                "group",
                                                self.object_name(&PickedObject::Group(group_id)),
                                            );
                                            "outliner-instance-grouped"
                                        } else {
                                            "outliner-instance"
                                        };
                                        let row = ui.selectable_label(
                                            self.selection.contains(&occurrence.instance_path),
                                            self.catalog.format(key, &arguments),
                                        );
                                        if row.double_clicked() {
                                            self.enter_occurrence_context(
                                                occurrence.instance_path.clone(),
                                            );
                                        } else if row.clicked() {
                                            let additive = ui.input(|input| input.modifiers.shift);
                                            self.select_from_outliner(
                                                occurrence.instance_path,
                                                additive,
                                            );
                                        }
                                    }
                                });
                            if response.header_response.clicked() {
                                let additive = ui.input(|input| input.modifiers.shift);
                                self.select_definition(definition_id, additive);
                            }
                        }
                        ui.add_space(2.0);
                    }
                });
            self.show_spaces_section(ui);
            self.show_dimensions_section(ui);
            self.show_joints_section(ui);
        }
        self.show_pocket_properties(ui);
        self.show_classification_dimensions(ui);
    }

    /// The layers, with what each holds and its visibility.
    pub(crate) fn show_layers_section(&mut self, ui: &mut egui::Ui) {
        if self.window.panes.tags_visible {
            section_header(ui, self.palette(), &self.catalog.text("dock-tags"));
            ui.horizontal_wrapped(|ui| {
                let create_enabled = self.can_begin_tag_creation(None);
                if ui
                    .add_enabled(
                        create_enabled,
                        egui::Button::new(self.catalog.text("tags-create")),
                    )
                    .clicked()
                {
                    self.begin_tag_creation(None);
                }
                let selected_occurrence_ids = self.selected_occurrence_ids();
                let enabled = self.can_begin_tag_creation(Some(&selected_occurrence_ids));
                let create_from_selection = icon_button(
                    ui,
                    enabled,
                    "+",
                    &self.catalog.text("tags-create-from-selection"),
                );
                if create_from_selection.clicked() {
                    self.begin_tag_creation(Some(selected_occurrence_ids));
                }
                let show_enabled = self.can_set_all_tag_visibility(true);
                let show_all =
                    icon_button(ui, show_enabled, "👁", &self.catalog.text("tags-show-all"));
                if show_all.clicked() {
                    self.set_all_tag_visibility(true);
                }
                let hide_enabled = self.can_set_all_tag_visibility(false);
                let hide_all =
                    icon_button(ui, hide_enabled, "○", &self.catalog.text("tags-hide-all"));
                if hide_all.clicked() {
                    self.set_all_tag_visibility(false);
                }
                let invert_enabled = self.can_invert_tag_visibility();
                let invert = icon_button(
                    ui,
                    invert_enabled,
                    "🔃",
                    &self.catalog.text("tags-invert-visibility"),
                );
                if invert.clicked() {
                    self.invert_tag_visibility();
                }
                let isolate_selection_enabled = self.can_isolate_selected_tags();
                let isolate_selection = icon_button(
                    ui,
                    isolate_selection_enabled,
                    "🎯",
                    &self.catalog.text("tags-isolate-selection"),
                );
                if isolate_selection.clicked() {
                    self.isolate_selected_tags();
                }
                let hide_selection_enabled = self.can_hide_selected_tags();
                let hide_selection = icon_button(
                    ui,
                    hide_selection_enabled,
                    "⊟",
                    &self.catalog.text("tags-hide-selection"),
                );
                if hide_selection.clicked() {
                    self.hide_selected_tags();
                }
                let show_selection_enabled = self.can_show_selected_tags();
                let show_selection = icon_button(
                    ui,
                    show_selection_enabled,
                    "⊞",
                    &self.catalog.text("tags-show-selection"),
                );
                if show_selection.clicked() {
                    self.show_selected_tags();
                }
                let invert_selection_enabled = self.can_invert_selected_tags();
                let invert_selection = icon_button(
                    ui,
                    invert_selection_enabled,
                    "◑",
                    &self.catalog.text("tags-invert-selection"),
                );
                if invert_selection.clicked() {
                    self.invert_selected_tags();
                }
                let select_matching_enabled = self.can_select_matching_tags();
                let select_matching = icon_button(
                    ui,
                    select_matching_enabled,
                    "🔍",
                    &self.catalog.text("tags-select-matching"),
                );
                if select_matching.clicked() {
                    self.select_matching_tags();
                }
                let select_all_tagged_enabled = self.can_select_all_tagged_occurrences();
                let select_all_tagged = icon_button(
                    ui,
                    select_all_tagged_enabled,
                    "☑",
                    &self.catalog.text("tags-select-all-tagged"),
                );
                if select_all_tagged.clicked() {
                    self.select_all_tagged_occurrences();
                }
                let select_untagged_enabled = self.can_select_untagged_occurrences();
                let select_untagged = icon_button(
                    ui,
                    select_untagged_enabled,
                    "☐",
                    &self.catalog.text("tags-select-untagged"),
                );
                if select_untagged.clicked() {
                    self.select_untagged_occurrences();
                }
                if ui
                    .add_enabled(
                        self.command_enabled(AppCommand::MakeUnique),
                        egui::Button::new(self.catalog.text("model-make-unique")),
                    )
                    .clicked()
                {
                    self.dispatch_command(AppCommand::MakeUnique);
                }
            });
            // One scene query a frame for the counts and the layer rows.
            let snapshot = self.document.current();
            let scene = snapshot.scene_query();
            let hidden = scene.iter().filter(|item| !item.visible).count();
            ui.label(self.catalog.format(
                "tags-visibility",
                &BTreeMap::from([
                    ("hidden", hidden.to_string()),
                    ("total", scene.len().to_string()),
                ]),
            ));
            let active_scene = self.active_scene_from(&snapshot, Some(&scene));
            let mut hovered_row = None;
            for row in self.tag_rows() {
                let mut visible = row.visible;
                let actions_label = self.catalog.format(
                    "tags-actions",
                    &BTreeMap::from([("name", row.name.clone())]),
                );
                let line = ui.horizontal(|ui| {
                    if row.drawing_layer {
                        ui.add_space(ui.spacing().indent);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let menu = ui.menu_button("⋯", |ui| {
                            self.tag_row_actions(ui, row.id, &row.name, &active_scene);
                        });
                        name_widget(&menu.response, true, &actions_label);
                        menu.response.on_hover_text(&actions_label);
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                            let checkbox = ui.checkbox(&mut visible, &row.label);
                            if checkbox.changed() {
                                self.set_tag_visibility(row.id, visible);
                            }
                            checkbox.on_hover_text(&row.name).context_menu(|ui| {
                                self.tag_row_actions(ui, row.id, &row.name, &active_scene);
                            });
                        });
                    });
                });
                if line.response.contains_pointer() {
                    hovered_row = Some(row.id);
                }
            }
            // The objects of the layer under the pointer are drawn highlighted (bod 13).
            self.hover.layer_row = hovered_row;
            ui.horizontal(|ui| {
                self.command_button(ui, AppCommand::Hide);
                self.command_button(ui, AppCommand::Unhide);
            });
            ui.separator();
        }
    }

    /// What can be done with one layer, in its row's menu: each item is
    /// named for the screen reader by what it does, without its glyph.
    fn tag_row_actions(
        &mut self,
        ui: &mut egui::Ui,
        id: TagId,
        name: &str,
        active_scene: &[SceneOccurrence],
    ) {
        let label = |key: &str| {
            self.catalog
                .format(key, &BTreeMap::from([("name", name.to_owned())]))
        };
        type Action = fn(&mut KetchupApp, TagId);
        let items: [(&str, String, bool, Action); 7] = [
            (
                "◎",
                label("tags-isolate"),
                self.can_isolate_tag(id),
                |app, id| {
                    app.isolate_tag(id);
                },
            ),
            (
                "▣",
                label("tags-select"),
                self.can_select_tag_occurrences(id, active_scene),
                |app, id| {
                    app.select_tag_occurrences(id);
                },
            ),
            (
                "+",
                label("tags-assign-selection"),
                self.can_assign_selection_to_tag(id),
                |app, id| {
                    app.assign_selection_to_tag(id);
                },
            ),
            (
                "−",
                label("tags-remove-selection"),
                self.can_remove_selection_from_tag(id),
                |app, id| {
                    app.remove_selection_from_tag(id);
                },
            ),
            (
                "✏",
                label("tags-rename"),
                self.tag_rename_source_plan(id).is_some(),
                Self::begin_tag_rename,
            ),
            (
                "×",
                label("tags-clear"),
                self.can_clear_tag(id),
                Self::begin_tag_clear,
            ),
            (
                "🗑",
                label("tags-delete"),
                self.can_delete_tag(id),
                Self::begin_tag_deletion,
            ),
        ];
        for (glyph, label, enabled, act) in items {
            let item = ui.add_enabled(enabled, egui::Button::new(format!("{glyph}  {label}")));
            name_widget(&item, enabled, &label);
            if item.clicked() {
                act(self, id);
                ui.close();
            }
        }
    }
}
