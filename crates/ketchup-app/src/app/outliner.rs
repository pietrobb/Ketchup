//! The right dock's outliner and layers: what is in the model, what is visible.

use crate::*;

#[cfg(test)]
#[path = "outliner_tests.rs"]
mod tests;

/// How much further right each level of nested groups starts, in points.
const OUTLINER_INDENT: f32 = 14.0;

/// Draws a row of a long list only where the list shows it: a row out of view takes the space
/// it had when it was last drawn at this width. A screen reader reads the rows out of view
/// too, so with one all are drawn.
pub(crate) fn list_row(
    ui: &mut egui::Ui,
    row: impl std::hash::Hash,
    draw: impl FnOnce(&mut egui::Ui),
) {
    let id = ui.id().with(row);
    let width = ui.available_width();
    let drawn = ui.data(|data| data.get_temp::<(f32, Vec2)>(id));
    if let Some((_, size)) = drawn.filter(|(at, _)| *at == width)
        && !ui.is_rect_visible(Rect::from_min_size(ui.cursor().min, size))
        && (ui.ctx()).viewport(|viewport| viewport.this_pass.accesskit_state.is_none())
    {
        ui.allocate_space(size);
        return;
    }
    let size = ui.scope(draw).response.rect.size();
    ui.data_mut(|data| data.insert_temp(id, (width, size)));
}

impl OutlinerOccurrence {
    pub(crate) fn of(item: &SceneOccurrence) -> Self {
        #[cfg(test)]
        let matrix = item.transform.matrix();
        Self {
            instance_path: item.instance_path.clone(),
            name: item.occurrence_name.clone(),
            #[cfg(test)]
            position: format!("{},{}", format_height(matrix[3]), format_height(matrix[7])),
            visible: item.visible,
            parent: item.parent,
        }
    }
}

/// A component of the list with the parts made from it.
#[derive(Clone)]
pub(crate) struct OutlinerDefinition {
    pub(crate) id: DefinitionId,
    pub(crate) name: String,
    pub(crate) specification: String,
    /// How many parts it has, also when a search lists only some of them.
    pub(crate) count: usize,
    pub(crate) occurrences: Vec<OutlinerOccurrence>,
}

impl OutlinerDefinition {
    pub(crate) fn of<'a>(
        definition: &ketchup_model::document::Definition,
        specification: String,
        parts: impl Iterator<Item = &'a SceneOccurrence>,
    ) -> Self {
        let occurrences = parts.map(OutlinerOccurrence::of).collect::<Vec<_>>();
        Self {
            id: definition.id(),
            name: definition.name().to_owned(),
            specification,
            count: occurrences.len(),
            occurrences,
        }
    }
}

impl KetchupApp {
    pub(crate) fn show_outliner(&mut self, ui: &mut egui::Ui) {
        if self.window.panes.outliner_visible {
            let mut groups = self.outliner_groups();
            let mut entries = self.outliner_query();
            let searched = !entries.is_empty() || !groups.is_empty();
            self.show_outliner_header(ui, searched);
            ui.separator();
            let search = self.part_search();
            if let Some(search) = &search {
                groups.retain(|group| search.finds_text(&group.name));
                groups.iter_mut().for_each(|group| group.depth = 0);
                search.keep_found(&mut entries);
            }
            // What was found is unfolded and listed from the top; the whole list comes back
            // folded and scrolled as it was left.
            let list = self.dock.part_search.trim().to_owned();
            // Bounded so the sections below it stay reachable in the dock.
            let scroll = egui::ScrollArea::vertical()
                .id_salt("outliner-scroll")
                .max_height(280.0);
            ui.push_id(list, |ui| {
                scroll.show(ui, |ui| {
                    if self.show_local_component_outliner(ui, search.as_ref()) {
                        return;
                    }
                    if search.is_some() {
                        self.show_part_search_notice(ui, groups.is_empty() && entries.is_empty());
                    }
                    for group in groups {
                        list_row(ui, ("group", group.id), |ui| self.show_group_row(ui, group));
                    }
                    if !entries.is_empty() {
                        ui.separator();
                    }
                    for definition in entries {
                        list_row(ui, ("component", definition.id), |ui| {
                            self.show_definition_rows(ui, definition, search.is_some());
                        });
                        ui.add_space(2.0);
                    }
                });
            });
            self.show_spaces_section(ui);
            self.show_dimensions_section(ui);
            self.show_joints_section(ui);
        }
        self.show_pocket_properties(ui);
        self.show_classification_dimensions(ui);
    }

    fn show_group_row(&mut self, ui: &mut egui::Ui, group: OutlinerGroup) {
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

    /// The row of a part that is the only one of its kind, else a heading over the copies,
    /// which are `found` by a search or folded until opened.
    fn show_definition_rows(
        &mut self,
        ui: &mut egui::Ui,
        mut definition: OutlinerDefinition,
        found: bool,
    ) {
        if definition.count == 1 {
            let occurrence = definition.occurrences.remove(0);
            let default_name = format!("{} #1", definition.name);
            let name = if occurrence.name == default_name {
                definition.name
            } else {
                occurrence.name.clone()
            };
            self.show_part_row(ui, &occurrence, name, Some(definition.specification));
            return;
        }
        let heading = self.catalog.format(
            "outliner-component",
            &BTreeMap::from([
                ("name", definition.name),
                ("count", definition.count.to_string()),
                ("dimensions", definition.specification),
            ]),
        );
        let definition_id = definition.id;
        let response = egui::CollapsingHeader::new(heading)
            .id_salt(definition_id.0)
            .default_open(found)
            .show(ui, |ui| {
                for occurrence in definition.occurrences {
                    list_row(ui, &occurrence.instance_path, |ui| {
                        self.show_part_row(ui, &occurrence, occurrence.name.clone(), None);
                    });
                }
            });
        if response.header_response.clicked() {
            let additive = ui.input(|input| input.modifiers.shift);
            self.select_definition(definition_id, additive);
        }
    }

    /// The row of one part or component: its eye, then `name`, its size when it is the only
    /// one of its kind, and its group. A click selects it, a double click opens it.
    pub(crate) fn show_part_row(
        &mut self,
        ui: &mut egui::Ui,
        part: &OutlinerOccurrence,
        name: String,
        dimensions: Option<String>,
    ) {
        let key = match (&dimensions, part.parent) {
            (Some(_), Some(_)) => "outliner-object-grouped",
            (Some(_), None) => "outliner-object",
            (None, Some(_)) => "outliner-instance-grouped",
            (None, None) => "outliner-instance",
        };
        let named = BTreeMap::from([("name", name)]);
        let mut arguments = named.clone();
        arguments.extend(dimensions.map(|dimensions| ("dimensions", dimensions)));
        let group = part.parent.map(PickedObject::Group);
        arguments.extend(group.map(|group| ("group", self.object_name(&group))));
        let path = &part.instance_path;
        let row = ui.horizontal(|ui| {
            // A part inside a component is hidden with the whole component.
            if path.is_root() {
                let (glyph, action) = if part.visible {
                    ("👁", "outliner-hide-part")
                } else {
                    ("○", "outliner-show-part")
                };
                if icon_button(ui, true, glyph, &self.catalog.format(action, &named)).clicked() {
                    let (id, visible) = (path.root_occurrence(), !part.visible);
                    self.in_turn(move |app| app.set_part_visibility(id, visible));
                }
            }
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
            ui.selectable_label(
                self.selection.contains(path),
                self.catalog.format(key, &arguments),
            )
        });
        if row.inner.double_clicked() {
            self.enter_occurrence_context(path.clone());
        } else if row.inner.clicked() {
            let additive = ui.input(|input| input.modifiers.shift);
            self.select_from_outliner(path.clone(), additive);
        }
    }

    /// The eye of a row: shows or hides one part as one step, whatever is selected. A layer
    /// that is off hides the part still, and the status names it.
    fn set_part_visibility(&mut self, id: OccurrenceId, visible: bool) {
        let snapshot = self.document.current();
        let Some(part) = snapshot.occurrence(id) else {
            return;
        };
        let command = CanonicalCommand::SetOccurrenceVisibility { id, visible };
        if part.visible() != visible && !self.commit_batch(&CommandBatch::new(vec![command])) {
            return;
        }
        let layers_off = (part.tags().iter())
            .filter_map(|tag| snapshot.tag(*tag))
            .filter(|tag| !tag.visible())
            .map(|tag| tag.name().to_owned())
            .collect::<Vec<_>>();
        self.digest = if visible && !layers_off.is_empty() {
            self.catalog.format(
                "digest-part-hidden-by-layer",
                &BTreeMap::from([
                    ("name", part.name().to_owned()),
                    ("layer", layers_off.join(", ")),
                ]),
            )
        } else {
            self.catalog.format(
                if visible {
                    "digest-unhidden"
                } else {
                    "digest-hidden"
                },
                &BTreeMap::from([("count", "1".to_owned())]),
            )
        };
    }

    /// Selects the part or component of an Outliner row, exactly that one: the way to one
    /// part of a closed group and to a hidden part. For a part inside a closed component it
    /// takes the component, as a click on the part in the view does.
    pub(crate) fn select_from_outliner(&mut self, mut instance_path: InstancePath, additive: bool) {
        let snapshot = self.document.current();
        if !self.is_direct_member(&snapshot, &instance_path) {
            instance_path = InstancePath::root(instance_path.root_occurrence());
            if !self.is_direct_member(&snapshot, &instance_path) {
                return;
            }
        }
        let mut scene = snapshot.scene_query().into_iter();
        let row = scene.find(|item| item.instance_path == instance_path);
        self.select_object(PickedObject::Occurrence(instance_path), additive);
        if let Some(item) = row {
            self.digest = self.catalog.format(
                "digest-selected-outliner",
                &BTreeMap::from([("name", item.occurrence_name)]),
            );
        }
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
                    self.dialog_in_turn(|app| app.begin_tag_creation(None));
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
                    self.dialog_in_turn(move |app| {
                        app.begin_tag_creation(Some(selected_occurrence_ids));
                    });
                }
                let show_enabled = self.can_set_all_tag_visibility(true);
                let show_all =
                    icon_button(ui, show_enabled, "👁", &self.catalog.text("tags-show-all"));
                if show_all.clicked() {
                    self.in_turn(|app| app.set_all_tag_visibility(true));
                }
                let hide_enabled = self.can_set_all_tag_visibility(false);
                let hide_all =
                    icon_button(ui, hide_enabled, "○", &self.catalog.text("tags-hide-all"));
                if hide_all.clicked() {
                    self.in_turn(|app| app.set_all_tag_visibility(false));
                }
                let invert_enabled = self.can_invert_tag_visibility();
                let invert = icon_button(
                    ui,
                    invert_enabled,
                    "🔃",
                    &self.catalog.text("tags-invert-visibility"),
                );
                if invert.clicked() {
                    self.in_turn(Self::invert_tag_visibility);
                }
                let isolate_selection_enabled = self.can_isolate_selected_tags();
                let isolate_selection = icon_button(
                    ui,
                    isolate_selection_enabled,
                    "🎯",
                    &self.catalog.text("tags-isolate-selection"),
                );
                if isolate_selection.clicked() {
                    self.choice_in_turn(Self::isolate_selected_tags);
                }
                let hide_selection_enabled = self.can_hide_selected_tags();
                let hide_selection = icon_button(
                    ui,
                    hide_selection_enabled,
                    "⊟",
                    &self.catalog.text("tags-hide-selection"),
                );
                if hide_selection.clicked() {
                    self.choice_in_turn(Self::hide_selected_tags);
                }
                let show_selection_enabled = self.can_show_selected_tags();
                let show_selection = icon_button(
                    ui,
                    show_selection_enabled,
                    "⊞",
                    &self.catalog.text("tags-show-selection"),
                );
                if show_selection.clicked() {
                    self.choice_in_turn(Self::show_selected_tags);
                }
                let invert_selection_enabled = self.can_invert_selected_tags();
                let invert_selection = icon_button(
                    ui,
                    invert_selection_enabled,
                    "◑",
                    &self.catalog.text("tags-invert-selection"),
                );
                if invert_selection.clicked() {
                    self.choice_in_turn(Self::invert_selected_tags);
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
                                self.in_turn(move |app| app.set_tag_visibility(row.id, visible));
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
                    app.in_turn(move |app| app.isolate_tag(id));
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
                    app.choice_in_turn(move |app| app.assign_selection_to_tag(id));
                },
            ),
            (
                "−",
                label("tags-remove-selection"),
                self.can_remove_selection_from_tag(id),
                |app, id| {
                    app.choice_in_turn(move |app| app.remove_selection_from_tag(id));
                },
            ),
            (
                "✏",
                label("tags-rename"),
                self.tag_rename_source_plan(id).is_some(),
                |app, id| {
                    app.dialog_in_turn(move |app| app.begin_tag_rename(id));
                },
            ),
            (
                "×",
                label("tags-clear"),
                self.can_clear_tag(id),
                |app, id| {
                    app.dialog_in_turn(move |app| app.begin_tag_clear(id));
                },
            ),
            (
                "🗑",
                label("tags-delete"),
                self.can_delete_tag(id),
                |app, id| {
                    app.dialog_in_turn(move |app| app.begin_tag_deletion(id));
                },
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
