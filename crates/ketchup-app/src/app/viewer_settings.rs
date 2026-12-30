//! Viewer sharing preparation: author notes, shared components and scenes.
//! Kept as project companion data next to the CAD model; the CAD model, its
//! history and Undo are never changed by these notes or choices.
use crate::*;
use ketchup_manufacturing::viewer_export::view::FittedProjection;
use ketchup_model::document::{DefinitionId, OccurrenceId, SavedViewId};
use serde::{Deserialize, Serialize};

/// Where the settings live among the `.ketchup` companion data.
const VIEWER_NAMESPACE: &str = "org.ketchup.viewer";
const VIEWER_SETTINGS_PATH: &str = "sharing-v1.json";
/// The views left out, beside the settings Kečup 0.3.1 reads.
const SHARING_EXCLUDED_PATH: &str = "sharing-excluded-v1.json";

/// The views left out and the `scenes` written with them: when another
/// version has since written other `scenes`, its choice wins.
#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ExcludedScenes {
    excluded_scenes: BTreeSet<u64>,
    scenes: Option<BTreeSet<u64>>,
}
/// The package limit of one note; longer text would make the export fail.
pub(crate) const MAX_VIEWER_NOTE_BYTES: usize = 65_536;

/// Author choices for the Viewer export, saved with the project.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ViewerSettings {
    /// Note shown on every occurrence of a component definition.
    #[serde(default)]
    pub(crate) definition_notes: BTreeMap<u64, String>,
    /// Note of exactly one occurrence, root or nested.
    #[serde(default)]
    pub(crate) occurrence_notes: Vec<(InstancePath, String)>,
    /// Root components left out of the package entirely, geometry included.
    #[serde(default)]
    pub(crate) excluded_roots: BTreeSet<u64>,
    /// Saved views left out of the package; every other one is shared, a
    /// view saved later too. Written beside the settings, in
    /// [`SHARING_EXCLUDED_PATH`], as Kečup 0.3.1 refuses a field it does not
    /// know (review 2026-11-04 r19 UI-160); read here from files of 0.3.2.
    #[serde(default, skip_serializing)]
    pub(crate) excluded_scenes: BTreeSet<u64>,
    /// The shared saved views, as Kečup 0.3.1 and older read them: written
    /// so they share no view left out, `None` when none is. Read, they are
    /// turned into `excluded_scenes` against the document's views unless the
    /// views left out written with them still match (review 2026-11-04 P3
    /// GUI: kept alone, they left a view saved later out).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scenes: Option<BTreeSet<u64>>,
    /// The scene the Viewer opens first.
    #[serde(default)]
    pub(crate) start_scene: Option<u64>,
    /// Dimensions the author prepared for the Viewer.
    #[serde(default)]
    pub(crate) dimensions: Vec<ViewerDimension>,
    /// Shared saved views that show none of the author's dimensions.
    #[serde(default)]
    pub(crate) scenes_without_dimensions: BTreeSet<u64>,
    /// The projection the Viewer fits the model in; `None` is perspective.
    /// Left out when unset, so older Kečup versions still read the settings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) fitted_projection: Option<FittedProjection>,
}

/// A linear dimension between two measured world points; its value is the
/// distance of the picked source points, not of the display mesh.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ViewerDimension {
    pub(crate) id: u64,
    pub(crate) from_mm: [f64; 3],
    pub(crate) to_mm: [f64; 3],
}

impl ViewerDimension {
    pub(crate) fn value_mm(&self) -> f64 {
        ketchup_geometry::linalg::distance(self.from_mm, self.to_mm)
    }
}

impl ViewerSettings {
    /// The note of a definition, empty when none.
    pub(crate) fn definition_note(&self, id: DefinitionId) -> &str {
        self.definition_notes.get(&id.0).map_or("", String::as_str)
    }

    /// The note of one occurrence, empty when none.
    pub(crate) fn occurrence_note(&self, path: &InstancePath) -> &str {
        self.occurrence_notes
            .iter()
            .find(|(candidate, _)| candidate == path)
            .map_or("", |(_, note)| note.as_str())
    }

    /// Whether the saved view goes into the package.
    pub(crate) fn scene_shared(&self, id: SavedViewId) -> bool {
        !self.excluded_scenes.contains(&id.0)
    }
}

impl KetchupApp {
    /// Stored settings, the defaults when none are; unreadable stored settings
    /// are an error, never quietly the defaults.
    pub(crate) fn stored_viewer_settings(&self) -> Result<ViewerSettings, serde_json::Error> {
        let stored = |path: &str| {
            self.file
                .container_data
                .extensions()
                .find(|entry| entry.namespace() == VIEWER_NAMESPACE && entry.path() == path)
        };
        let mut settings: ViewerSettings = stored(VIEWER_SETTINGS_PATH).map_or_else(
            || Ok(ViewerSettings::default()),
            |entry| serde_json::from_slice(entry.bytes()),
        )?;
        let kept = stored(SHARING_EXCLUDED_PATH)
            .map(|entry| serde_json::from_slice::<ExcludedScenes>(entry.bytes()))
            .transpose()?;
        let shared = settings.scenes.take();
        match (kept, shared) {
            (Some(kept), shared) if kept.scenes == shared => {
                settings.excluded_scenes.extend(kept.excluded_scenes);
            }
            (_, Some(shared)) => settings.excluded_scenes.extend(
                self.document
                    .current()
                    .saved_views()
                    .map(|view| view.id().0)
                    .filter(|id| !shared.contains(id)),
            ),
            (_, None) => {}
        }
        Ok(settings)
    }

    /// Store the settings without empty notes; `false` when nothing changed.
    pub(crate) fn store_viewer_settings(&mut self, mut settings: ViewerSettings) -> bool {
        settings
            .definition_notes
            .retain(|_, note| !note.trim().is_empty());
        settings
            .occurrence_notes
            .retain(|(_, note)| !note.trim().is_empty());
        if settings
            .definition_notes
            .values()
            .chain(settings.occurrence_notes.iter().map(|(_, note)| note))
            .any(|note| note.len() > MAX_VIEWER_NOTE_BYTES || note.contains('\0'))
        {
            return false;
        }
        if self.stored_viewer_settings().ok().as_ref() == Some(&settings) {
            return true;
        }
        // As Kečup 0.3.1 reads them: the views shared now, none left out.
        let views = self
            .document
            .current()
            .saved_views()
            .map(|view| view.id().0)
            .collect::<Vec<_>>();
        let excluded = std::mem::take(&mut settings.excluded_scenes);
        settings.scenes = views.iter().any(|id| excluded.contains(id)).then(|| {
            views
                .iter()
                .copied()
                .filter(|id| !excluded.contains(id))
                .collect()
        });
        let kept = ExcludedScenes {
            excluded_scenes: excluded,
            scenes: settings.scenes.clone(),
        };
        let entry = |path, bytes| {
            ketchup_model::persistence::ExtensionEntry::new(VIEWER_NAMESPACE, path, false, bytes)
                .ok()
        };
        let (Some(settings), Some(kept)) = (
            serde_json::to_vec(&settings)
                .ok()
                .and_then(|bytes| entry(VIEWER_SETTINGS_PATH, bytes)),
            serde_json::to_vec(&kept)
                .ok()
                .and_then(|bytes| entry(SHARING_EXCLUDED_PATH, bytes)),
        ) else {
            return false;
        };
        self.file.container_data.set_extension(settings);
        self.file.container_data.set_extension(kept);
        self.viewer_prep.unsaved = true;
        (self.viewer_prep.recovery_behind).get_or_insert_with(std::time::Instant::now);
        true
    }

    /// Apply `edit` to the stored settings; refused while they are unreadable.
    fn edit_viewer_settings(&mut self, edit: impl FnOnce(&mut ViewerSettings)) -> bool {
        // Unreadable stored settings are kept untouched rather than replaced.
        let Ok(mut settings) = self.stored_viewer_settings() else {
            return false;
        };
        edit(&mut settings);
        self.store_viewer_settings(settings)
    }

    /// Set the note shown on every occurrence of a definition.
    pub fn set_viewer_definition_note(&mut self, id: DefinitionId, note: &str) -> bool {
        self.edit_viewer_settings(|settings| {
            settings.definition_notes.insert(id.0, note.to_owned());
        })
    }

    /// Set the note of exactly one occurrence.
    pub fn set_viewer_occurrence_note(&mut self, path: &InstancePath, note: &str) -> bool {
        self.edit_viewer_settings(|settings| {
            settings
                .occurrence_notes
                .retain(|(candidate, _)| candidate != path);
            settings
                .occurrence_notes
                .push((path.clone(), note.to_owned()));
            settings.occurrence_notes.sort_by(|a, b| a.0.cmp(&b.0));
        })
    }

    /// Include or leave out a root component, geometry included.
    pub fn set_viewer_component_shared(&mut self, root: OccurrenceId, shared: bool) -> bool {
        self.edit_viewer_settings(|settings| {
            if shared {
                settings.excluded_roots.remove(&root.0);
            } else {
                settings.excluded_roots.insert(root.0);
            }
        })
    }

    /// Include or leave out a saved view.
    pub fn set_viewer_scene_shared(&mut self, id: SavedViewId, shared: bool) -> bool {
        self.edit_viewer_settings(|settings| {
            if shared {
                settings.excluded_scenes.remove(&id.0);
            } else {
                settings.excluded_scenes.insert(id.0);
            }
        })
    }

    /// A view saved under the id of a deleted one starts with none of its
    /// choices: shared, with the author's dimensions. `false` when they
    /// could not be stored.
    pub(crate) fn forget_viewer_scene_choices(&mut self, id: SavedViewId) -> bool {
        // Unreadable settings are kept untouched; the export refuses them.
        let chosen = self.stored_viewer_settings().is_ok_and(|settings| {
            settings.excluded_scenes.contains(&id.0)
                || settings.scenes_without_dimensions.contains(&id.0)
                || settings.start_scene == Some(id.0)
        });
        if !chosen {
            return true;
        }
        self.edit_viewer_settings(|settings| {
            settings.excluded_scenes.remove(&id.0);
            settings.scenes_without_dimensions.remove(&id.0);
            if settings.start_scene == Some(id.0) {
                settings.start_scene = None;
            }
        })
    }

    /// Make a saved view the one the Viewer opens first.
    pub fn set_viewer_start_scene(&mut self, id: SavedViewId) -> bool {
        self.edit_viewer_settings(|settings| settings.start_scene = Some(id.0))
    }

    /// Fit the model in the Viewer in perspective (the default) or in parallel projection.
    pub fn set_viewer_fitted_perspective(&mut self, perspective: bool) -> bool {
        self.edit_viewer_settings(|settings| {
            settings.fitted_projection = (!perspective).then_some(FittedProjection::Orthographic);
        })
    }

    /// The package's choice under the saved views: how the Viewer fits the model.
    pub(crate) fn viewer_fitted_projection_control(&mut self, ui: &mut egui::Ui) {
        let Ok(settings) = self.stored_viewer_settings() else {
            return;
        };
        let mut perspective = settings.fitted_projection != Some(FittedProjection::Orthographic);
        if ui
            .checkbox(
                &mut perspective,
                self.catalog.text("viewer-fit-perspective"),
            )
            .changed()
        {
            self.set_viewer_fitted_perspective(perspective);
        }
    }

    /// Add the finished measurement as a Viewer dimension; `false` without one.
    pub fn add_viewer_measured_dimension(&mut self) -> bool {
        let Some((from, to)) = self.measured_points() else {
            return false;
        };
        let (from_mm, to_mm) = (from.to_array(), to.to_array());
        if from_mm == to_mm || from_mm.iter().chain(&to_mm).any(|v| !v.is_finite()) {
            return false;
        }
        self.edit_viewer_settings(|settings| {
            let id = settings.dimensions.iter().map(|d| d.id).max().unwrap_or(0) + 1;
            settings
                .dimensions
                .push(ViewerDimension { id, from_mm, to_mm });
        })
    }

    /// Remove one Viewer dimension.
    pub fn remove_viewer_dimension(&mut self, id: u64) -> bool {
        self.edit_viewer_settings(|settings| settings.dimensions.retain(|d| d.id != id))
    }

    /// Show or hide the author's dimensions in one saved view.
    pub fn set_viewer_scene_dimensions(&mut self, id: SavedViewId, shown: bool) -> bool {
        self.edit_viewer_settings(|settings| {
            if shown {
                settings.scenes_without_dimensions.remove(&id.0);
            } else {
                settings.scenes_without_dimensions.insert(id.0);
            }
        })
    }

    /// The prepared dimensions, listed with a measured one ready to add.
    pub(super) fn show_viewer_dimensions(&mut self, ui: &mut egui::Ui) {
        let Ok(settings) = self.stored_viewer_settings() else {
            return;
        };
        let measured = self.measured_points();
        if settings.dimensions.is_empty() && measured.is_none() {
            return;
        }
        egui::CollapsingHeader::new(self.catalog.text("viewer-dimensions-title"))
            .id_salt("viewer-dimensions")
            .default_open(true)
            .show(ui, |ui| {
                if let Some((from, to)) = measured {
                    let value = format_height(length(to - from));
                    let label = self
                        .catalog
                        .format("viewer-dimension-add", &BTreeMap::from([("value", value)]));
                    if ui.button(label).clicked() {
                        self.add_viewer_measured_dimension();
                    }
                } else {
                    ui.small(self.catalog.text("viewer-dimension-measure-hint"));
                }
                for dimension in &settings.dimensions {
                    let value = format_height(dimension.value_mm());
                    ui.horizontal(|ui| {
                        ui.label(&value);
                        let named = self.catalog.format(
                            "viewer-dimension-remove-named",
                            &BTreeMap::from([("value", value.clone())]),
                        );
                        let remove = ui.small_button(self.catalog.text("viewer-dimension-remove"));
                        remove.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &named)
                        });
                        if remove.clicked() {
                            self.remove_viewer_dimension(dimension.id);
                        }
                    });
                }
            });
        ui.separator();
    }

    /// Shared saved views in document order, the opening scene first; a start
    /// scene that is no longer shared falls back to the first shared scene.
    pub(crate) fn viewer_export_scenes(&self, settings: &ViewerSettings) -> Vec<SavedViewId> {
        let mut scenes = self
            .document
            .current()
            .saved_views()
            .map(|view| view.id())
            .filter(|&id| settings.scene_shared(id))
            .collect::<Vec<_>>();
        if let Some(start) = settings
            .start_scene
            .and_then(|start| scenes.iter().position(|id| id.0 == start))
        {
            let start = scenes.remove(start);
            scenes.insert(0, start);
        }
        scenes
    }

    /// Per-scene sharing controls inside one saved-view row.
    pub(crate) fn viewer_scene_controls(&mut self, ui: &mut egui::Ui, id: SavedViewId, name: &str) {
        let settings = self.stored_viewer_settings().unwrap_or_default();
        let arguments = BTreeMap::from([("name", name.to_owned())]);
        let mut shared = settings.scene_shared(id);
        let toggle = ui.checkbox(&mut shared, self.catalog.text("viewer-scene-share"));
        toggle.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::Checkbox,
                true,
                shared,
                self.catalog.format("viewer-scene-share-named", &arguments),
            )
        });
        if toggle.changed() && !self.set_viewer_scene_shared(id, shared) {
            self.digest = self.catalog.text("digest-viewer-settings-not-stored");
        }
        let start = self.viewer_export_scenes(&settings).first() == Some(&id);
        let opening = ui.add_enabled(
            shared,
            egui::RadioButton::new(start, self.catalog.text("viewer-scene-start")),
        );
        opening.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::RadioButton,
                shared,
                start,
                self.catalog.format("viewer-scene-start-named", &arguments),
            )
        });
        if opening.clicked() {
            self.set_viewer_start_scene(id);
        }
        if !settings.dimensions.is_empty() {
            let mut shown = !settings.scenes_without_dimensions.contains(&id.0);
            let toggle = ui.add_enabled(
                shared,
                egui::Checkbox::new(&mut shown, self.catalog.text("viewer-scene-dimensions")),
            );
            toggle.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::WidgetType::Checkbox,
                    shared,
                    shown,
                    self.catalog
                        .format("viewer-scene-dimensions-named", &arguments),
                )
            });
            if toggle.changed() {
                self.set_viewer_scene_dimensions(id, shown);
            }
        }
    }

    /// Author notes and sharing of the one selected component.
    pub(super) fn show_viewer_notes(&mut self, ui: &mut egui::Ui) {
        let paths = self.selected_instance_paths();
        let mut paths = paths.into_iter();
        let (Some(path), None) = (paths.next(), paths.next()) else {
            return;
        };
        let snapshot = self.document.current();
        let Ok(resolved) = snapshot.resolve_instance_path(&path) else {
            return;
        };
        let Some(definition) = snapshot.definition(resolved.definition_id) else {
            return;
        };
        let definition_name = definition.name().to_owned();
        let Ok(settings) = self.stored_viewer_settings() else {
            ui.label(self.catalog.text("viewer-notes-unreadable"));
            return;
        };
        egui::CollapsingHeader::new(self.catalog.text("viewer-notes-title"))
            .id_salt("viewer-notes")
            .default_open(false)
            .show(ui, |ui| {
                let arguments = BTreeMap::from([("name", definition_name)]);
                let label = self.catalog.format("viewer-note-definition", &arguments);
                ui.label(&label);
                let mut text = settings.definition_note(resolved.definition_id).to_owned();
                let field = ui.add(
                    egui::TextEdit::multiline(&mut text)
                        .desired_rows(2)
                        .char_limit(MAX_VIEWER_NOTE_BYTES / 4),
                );
                field.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, &label)
                });
                if field.changed() {
                    self.set_viewer_definition_note(resolved.definition_id, &text);
                }
                let label = self.catalog.text("viewer-note-occurrence");
                ui.label(&label);
                let mut text = settings.occurrence_note(&path).to_owned();
                let program = self.program_card(&path);
                let field = ui.add(
                    egui::TextEdit::multiline(&mut text)
                        .hint_text(program.note.as_deref().unwrap_or("").to_owned())
                        .desired_rows(2)
                        .char_limit(MAX_VIEWER_NOTE_BYTES / 4),
                );
                field.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, &label)
                });
                if field.changed() {
                    self.set_viewer_occurrence_note(&path, &text);
                }
                let root = path.root_occurrence();
                let mut shared = !settings.excluded_roots.contains(&root.0);
                if ui
                    .checkbox(&mut shared, self.catalog.text("viewer-component-share"))
                    .changed()
                {
                    self.set_viewer_component_shared(root, shared);
                }
            });
        ui.separator();
    }
}
