//! Definition-local groups are addressed by owner and instance path, never root group IDs.
use super::part_search::PartSearch;
use crate::*;

impl KetchupApp {
    pub(super) fn show_local_component_outliner(
        &mut self,
        ui: &mut egui::Ui,
        search: Option<&PartSearch>,
    ) -> bool {
        let Some(EditContext::Definition {
            definition_id,
            instance_path,
        }) = self.selection.edit_context.last().cloned()
        else {
            return false;
        };
        let snapshot = self.document.current();
        let Some(definition) = snapshot.definition(definition_id) else {
            return false;
        };
        if definition.local_group_ids().is_empty() && definition.local_occurrence_ids().is_empty() {
            return false;
        }
        let scene = self.active_scene_query();
        let found = search.map(|search| {
            // A group found by its name comes with what is in it.
            let groups = (snapshot.local_groups())
                .filter(|group| group.key().definition_id == definition_id)
                .filter(|group| search.finds_text(group.name()))
                .map(|group| group.key().local_id)
                .collect::<BTreeSet<_>>();
            let in_found_group = |path: &InstancePath| {
                (path.steps().iter().skip(instance_path.steps().len()))
                    .any(|step| matches!(step, InstancePathStep::Group(id) if groups.contains(id)))
            };
            (scene.iter())
                .filter(|item| {
                    let (path, name) = (&item.instance_path, item.occurrence_name.as_str());
                    in_found_group(path) || search.finds(item.definition_id, path, &[name])
                })
                .map(|item| item.instance_path.clone())
                .collect::<BTreeSet<_>>()
        });
        if let Some(found) = &found {
            self.show_part_search_notice(ui, found.is_empty());
        }
        self.show_local_group_level(ui, &snapshot, &instance_path, &scene, found.as_ref());
        true
    }

    fn show_local_group_level(
        &mut self,
        ui: &mut egui::Ui,
        snapshot: &Snapshot,
        prefix: &InstancePath,
        scene: &[SceneOccurrence],
        found: Option<&BTreeSet<InstancePath>>,
    ) {
        let Ok(resolved) = snapshot.resolve_instance_path(prefix) else {
            return;
        };
        let parent = match prefix.steps().last() {
            Some(InstancePathStep::Group(id)) => Some(*id),
            _ => None,
        };
        for group in snapshot.local_groups().filter(|group| {
            group.key().definition_id == resolved.definition_id && group.parent() == parent
        }) {
            let path = prefix.with_step(InstancePathStep::Group(group.key().local_id));
            if found.is_some_and(|found| !found.iter().any(|part| path.is_prefix_of(part))) {
                continue;
            }
            let members = (scene.iter())
                .filter(|item| path.is_prefix_of(&item.instance_path))
                .count();
            let label = self.catalog.format(
                "outliner-group",
                &BTreeMap::from([
                    ("name", group.name().to_owned()),
                    ("count", members.to_string()),
                ]),
            );
            let object = PickedObject::LocalGroup(path.clone());
            let selected = self.object_is_selected(&object);
            let (_, header, _) = egui::collapsing_header::CollapsingState::load_with_default_open(
                ui.ctx(),
                ui.make_persistent_id(("local-group", &path)),
                true,
            )
            .show_header(ui, |ui| ui.selectable_label(selected, label))
            .body(|ui| self.show_local_group_level(ui, snapshot, &path, scene, found));
            if header.inner.double_clicked() {
                self.enter_object(&object);
            } else if header.inner.clicked() {
                let additive = ui.input(|input| input.modifiers.shift);
                self.select_object(object, additive);
            }
        }
        for item in scene.iter().filter(|item| {
            prefix.is_prefix_of(&item.instance_path)
                && item.instance_path.steps().len() == prefix.steps().len() + 1
                && matches!(
                    item.instance_path.steps().last(),
                    Some(InstancePathStep::Occurrence(_))
                )
                && found.is_none_or(|found| found.contains(&item.instance_path))
        }) {
            let part = OutlinerOccurrence::of(item);
            crate::app::outliner::list_row(ui, &part.instance_path, |ui| {
                self.show_part_row(ui, &part, part.name.clone(), None);
            });
        }
    }

    pub(crate) fn program_local_groups(
        snapshot: &Snapshot,
        owner: DefinitionId,
    ) -> Vec<serde_json::Value> {
        snapshot
            .local_groups()
            .filter(|group| group.key().definition_id == owner)
            .map(|group| {
                serde_json::json!({
                    "name": group.name(), "local_group_id": group.key().local_id.0,
                    "parent_local_group_id": group.parent().map(|id| id.0),
                    "transform": group.transform(),
                })
            })
            .collect()
    }

    pub(crate) fn program_local_members(
        snapshot: &Snapshot,
        owner: DefinitionId,
    ) -> Vec<serde_json::Value> {
        snapshot
            .local_occurrences()
            .filter(|part| part.key().definition_id == owner)
            .map(|part| {
                serde_json::json!({
                    "name": part.name(), "local_occurrence_id": part.key().local_id.0,
                    "definition_id": part.definition_id().0,
                    "parent_local_group_id": part.parent().map(|id| id.0),
                    "transform": part.transform(), "visible": part.visible(),
                })
            })
            .collect()
    }
}
