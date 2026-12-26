//! Saved views: a named camera, display switches, hidden tags and section plane kept in
//! the document.
//! Saving or activating a view never touches geometry or the document's program.

use crate::*;
use ketchup_model::document::{SavedCamera, SavedView, SavedViewId};
use std::f32::consts::{PI, TAU};

mod viewer;

/// What the saved-view controls remember between frames.
#[derive(Default)]
pub(crate) struct SavedViewsUi {
    /// The name typed for saving or renaming a saved view.
    pub(crate) name: String,
    /// The scene shown last, highlighted in the scene tabs above the viewport.
    pub(crate) active: Option<SavedViewId>,
    /// The scene tab being renamed in place, and its edited name.
    pub(crate) renaming: Option<(SavedViewId, String)>,
    /// A tab clicked once at this input time: it is shown when no second
    /// click (rename) follows within the double-click delay.
    pub(crate) pending_activation: Option<(SavedViewId, f64)>,
}

/// The stable name of a display switch, e.g. "xray" or "wireframe".
fn flag_name(flag: ViewFlag) -> &'static str {
    CommandRegistry::spec(AppCommand::View(flag))
        .label_key
        .trim_start_matches("view-")
}

/// The name of the switch of the guides, which a view keeps when it is off: a view saved
/// before there were guides shows them.
const GUIDES_HIDDEN: &str = "guides-hidden";

/// What shows and hides the layers as `view` was saved.
fn layer_switches(snapshot: &Snapshot, view: &SavedView) -> Vec<CanonicalCommand> {
    snapshot
        .tags()
        .filter_map(|tag| {
            let visible = !view.hidden_tags.contains(&tag.id());
            (tag.visible() != visible).then_some(CanonicalCommand::SetTagVisibility {
                id: tag.id(),
                visible,
            })
        })
        .collect()
}

impl KetchupApp {
    /// Saved views in creation order, as (id, name).
    pub fn saved_views(&self) -> Vec<(SavedViewId, String)> {
        self.document
            .current()
            .saved_views()
            .map(|view| (view.id(), view.name().to_owned()))
            .collect()
    }

    pub fn saved_view_id(&self, name: &str) -> Option<SavedViewId> {
        self.document
            .current()
            .saved_views()
            .find(|view| view.name() == name)
            .map(SavedView::id)
    }

    /// The camera as a saved view keeps it. A saved view nobody has moved since it was shown
    /// is kept as it was saved: fitted to this window and saved again, its frame would grow
    /// with every window of another shape.
    pub(crate) fn saved_camera(&self) -> SavedCamera {
        let camera = self.window_camera();
        match self.camera.saved_view_shown {
            Some([saved, shown])
                if shown
                    == (SavedCamera {
                        viewport: shown.viewport,
                        ..camera
                    }) =>
            {
                saved
            }
            _ => camera,
        }
    }

    /// The camera as it is, with the size of the window it draws into.
    fn window_camera(&self) -> SavedCamera {
        let camera = &self.camera;
        SavedCamera {
            parallel: camera.projection_mode == ProjectionMode::Parallel,
            yaw_rad: f64::from(camera.yaw),
            pitch_rad: f64::from(camera.pitch),
            target_z_mm: camera.target_z,
            zoom: f64::from(camera.zoom),
            pan: [f64::from(camera.pan.x), f64::from(camera.pan.y)],
            viewport: (camera.viewport_rect)
                .map(|rect| [rect.width(), rect.height()].map(f64::from)),
        }
    }

    /// The display switches that are on, by name, as a saved view keeps them; of the guides
    /// that they are hidden.
    pub(crate) fn view_style(&self) -> BTreeSet<String> {
        ViewFlag::ALL
            .into_iter()
            .filter(|flag| *flag != ViewFlag::Guides && self.view.contains(*flag))
            .map(flag_name)
            .chain((!self.view.contains(ViewFlag::Guides)).then_some(GUIDES_HIDDEN))
            .map(str::to_owned)
            .collect()
    }

    /// Turn on exactly the display switches named in `style`.
    pub(crate) fn show_view_style(&mut self, style: &BTreeSet<String>) {
        // Views saved before the grid and the axes had switches of their own name
        // them together as "grid-axes".
        let both = style.contains("grid-axes");
        for flag in ViewFlag::ALL {
            let shown = match flag {
                ViewFlag::Guides => !style.contains(GUIDES_HIDDEN),
                ViewFlag::Grid | ViewFlag::Axes if both => true,
                _ => style.contains(flag_name(flag)),
            };
            self.view.set(flag, shown);
        }
    }

    /// The current camera, display switches and hidden tags as a view named `name`.
    fn capture_view(&self, id: SavedViewId, name: &str) -> SavedView {
        SavedView {
            id,
            name: name.to_owned(),
            camera: self.saved_camera(),
            style: self.view_style(),
            hidden_tags: self
                .document
                .current()
                .tags()
                .filter(|tag| !tag.visible())
                .map(|tag| tag.id())
                .collect(),
            section: self.section,
        }
    }

    fn commit_saved_view(&mut self, view: SavedView, digest_key: &str) -> bool {
        let name = view.name().to_owned();
        if !self.commit_batch(&CommandBatch::new(vec![CanonicalCommand::UpsertSavedView(
            view,
        )])) {
            return false;
        }
        self.digest = self
            .catalog
            .format(digest_key, &BTreeMap::from([("name", name)]));
        true
    }

    /// Save what is shown now under `name`; a view of the same name is replaced.
    pub fn save_view(&mut self, name: &str) -> Option<SavedViewId> {
        let name = name.trim();
        if name.is_empty() {
            return None;
        }
        let (id, new) = match self.saved_view_id(name) {
            Some(id) => (id, false),
            None => (
                self.document
                    .current()
                    .saved_views()
                    .map(|view| view.id().0)
                    .max()
                    .unwrap_or(0)
                    .checked_add(1)
                    .map(SavedViewId)?,
                true,
            ),
        };
        let view = self.capture_view(id, name);
        let saved = self.commit_saved_view(view, "digest-saved-view-saved");
        if saved {
            self.saved_views_ui.active = Some(id);
            if new && !self.forget_viewer_scene_choices(id) {
                let notice = self.catalog.text("digest-viewer-settings-not-stored");
                self.digest = format!("{} {notice}", self.digest);
            }
        }
        saved.then_some(id)
    }

    /// Replace a view's camera, display switches and hidden tags with what is shown now.
    pub fn update_saved_view(&mut self, id: SavedViewId) -> bool {
        let Some(name) = self
            .document
            .current()
            .saved_view(id)
            .map(|view| view.name().to_owned())
        else {
            return false;
        };
        let view = self.capture_view(id, &name);
        self.commit_saved_view(view, "digest-saved-view-saved")
    }

    pub(crate) fn can_rename_saved_view(&self, id: SavedViewId, name: &str) -> bool {
        let name = name.trim();
        !name.is_empty()
            && self
                .document
                .current()
                .saved_view(id)
                .is_some_and(|view| view.name() != name)
            && self.saved_view_id(name).is_none()
    }

    pub fn rename_saved_view(&mut self, id: SavedViewId, name: &str) -> bool {
        if !self.can_rename_saved_view(id, name) {
            return false;
        }
        let Some(mut view) = self.document.current().saved_view(id).cloned() else {
            return false;
        };
        view.name = name.trim().to_owned();
        self.commit_saved_view(view, "digest-saved-view-renamed")
    }

    pub fn delete_saved_view(&mut self, id: SavedViewId) -> bool {
        let Some(name) = self
            .document
            .current()
            .saved_view(id)
            .map(|view| view.name().to_owned())
        else {
            return false;
        };
        if !self.commit_batch(&CommandBatch::new(vec![
            CanonicalCommand::DeleteSavedView { id },
        ])) {
            return false;
        }
        if self.saved_views_ui.active == Some(id) {
            self.saved_views_ui.active = None;
        }
        self.digest = self.catalog.format(
            "digest-saved-view-deleted",
            &BTreeMap::from([("name", name)]),
        );
        true
    }

    /// Show the model as the view was saved: tag visibility (one Undo step when it
    /// changes), camera and display switches. Geometry and the program stay untouched.
    pub fn activate_saved_view(&mut self, id: SavedViewId) -> bool {
        let snapshot = self.document.current();
        let Some(view) = snapshot.saved_view(id).cloned() else {
            return false;
        };
        drop(snapshot);
        if !self.switch_layers_as_saved(&view) {
            return false;
        }
        self.look_as_saved(&view);
        self.say_scene_shown(&view);
        true
    }

    fn switch_layers_as_saved(&mut self, view: &SavedView) -> bool {
        let commands = layer_switches(&self.document.current(), view);
        commands.is_empty() || self.commit_batch(&CommandBatch::new(commands))
    }

    /// Turns the camera, the display switches and the section as in `view`.
    fn look_as_saved(&mut self, view: &SavedView) {
        let before = self.camera_view_state();
        self.set_saved_camera(&view.camera);
        self.show_view_style(&view.style);
        self.section = view.section;
        self.refresh_camera_distance();
        self.remember_camera_change(before);
    }

    fn say_scene_shown(&mut self, view: &SavedView) {
        self.saved_views_ui.active = Some(view.id());
        self.digest = self.catalog.format(
            "digest-saved-view-activated",
            &BTreeMap::from([("name", view.name().to_owned())]),
        );
    }

    /// Shows a view its tab or row was clicked for. While an edit is calculated it is looked
    /// at at once, so that what is looked at next is not turned back, and only the layers wait.
    fn show_scene(&mut self, id: SavedViewId) {
        if !self.input_waits() {
            self.activate_saved_view(id);
            return;
        }
        let snapshot = self.document.current();
        let Some(view) = snapshot.saved_view(id).cloned() else {
            return;
        };
        let only_looks = self.nothing_waits() && layer_switches(&snapshot, &view).is_empty();
        self.look_as_saved(&view);
        self.say_scene_shown(&view);
        if !only_looks {
            self.in_turn(move |app| {
                let view = app.document.current().saved_view(id).cloned();
                if let Some(view) = view.filter(|view| app.switch_layers_as_saved(view)) {
                    app.say_scene_shown(&view);
                }
            });
        }
    }

    /// Empties the name field once `name` is used, unless another was typed since.
    fn forget_typed_view_name(&mut self, name: &str) {
        if self.saved_views_ui.name == name {
            self.saved_views_ui.name.clear();
        }
    }

    /// Point the camera as `camera` describes; display state is unchanged. In a window of
    /// another size the whole saved frame is shown, once the window is laid out.
    pub(crate) fn set_saved_camera(&mut self, saved: &SavedCamera) {
        let window = self.camera.viewport_rect;
        self.camera.saved_view_pending = window.is_none().then_some(*saved);
        let camera = &window.map_or(*saved, |rect| {
            saved.in_viewport([rect.width(), rect.height()].map(f64::from))
        });
        self.camera.projection_mode = if camera.parallel {
            ProjectionMode::Parallel
        } else {
            ProjectionMode::Perspective
        };
        self.camera.yaw = camera.yaw_rad as f32;
        // Orbit keeps the angle between -PI, the view from below, and 0, the one from above;
        // older scenes can hold the same view a turn further.
        let pitch = camera.pitch_rad as f32;
        self.camera.pitch = if (-PI..PI).contains(&pitch) {
            pitch
        } else {
            (pitch + PI).rem_euclid(TAU) - PI
        };
        self.camera.target_z = camera.target_z_mm;
        self.camera.zoom = camera.zoom as f32;
        self.camera.pan = Vec2::new(camera.pan[0] as f32, camera.pan[1] as f32);
        // A view of an older file does not know its window; it learns this one when saved.
        self.camera.saved_view_shown =
            (saved.viewport.is_some()).then(|| [*saved, self.window_camera()]);
    }

    /// The scene tab stays highlighted only while the layers show what the
    /// scene saved: after Undo or a layer switch no tab claims the display.
    pub(crate) fn forget_scene_no_longer_shown(&mut self) {
        let Some(id) = self.saved_views_ui.active else {
            return;
        };
        let snapshot = self.document.current();
        let shown = snapshot.saved_view(id).is_some_and(|view| {
            snapshot
                .tags()
                .all(|tag| tag.visible() != view.hidden_tags.contains(&tag.id()))
        });
        if !shown {
            self.saved_views_ui.active = None;
        }
    }

    /// "Scene N" with the first N not taken by another view.
    fn next_scene_name(&self) -> String {
        (self.saved_views().len() + 1..)
            .map(|number| {
                self.catalog.format(
                    "scenes-default-name",
                    &BTreeMap::from([("number", number.to_string())]),
                )
            })
            .find(|name| self.saved_view_id(name).is_none())
            .expect("an unused scene number")
    }

    /// The scene tabs above the viewport: one click shows a saved view, "+" saves
    /// what is shown now as a new scene, a right click updates, renames or deletes.
    pub(crate) fn show_scene_tabs(&mut self, ui: &mut egui::Ui) {
        // A fixed whole-point height: text heights round differently at each
        // display scale, and the viewport below must keep the same shape.
        const HEIGHT: f32 = 24.0;
        let now = ui.input(|input| input.time);
        let double_click_delay = ui
            .ctx()
            .options(|options| options.input_options.max_double_click_delay);
        if let Some((id, clicked_at)) = self.saved_views_ui.pending_activation
            && now - clicked_at >= double_click_delay
        {
            self.saved_views_ui.pending_activation = None;
            self.show_scene(id);
        }
        let layout = egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true);
        ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), HEIGHT), layout, |ui| {
            ui.set_min_height(HEIGHT);
            ui.label(egui::RichText::new(self.catalog.text("scenes")).weak());
            for (id, name) in self.saved_views() {
                let arguments = BTreeMap::from([("name", name.clone())]);
                if self.scene_rename_field(ui, id, &name) {
                    continue;
                }
                let tab =
                    ui.selectable_label(self.saved_views_ui.active == Some(id), name.as_str());
                name_widget(&tab, true, &self.catalog.format("scenes-tab", &arguments));
                // A double click renames without first showing the scene
                // (camera and an Undo step), so a click waits for the delay.
                if tab.double_clicked() {
                    self.saved_views_ui.pending_activation = None;
                    self.saved_views_ui.renaming = Some((id, name.clone()));
                } else if tab.clicked() {
                    self.saved_views_ui.pending_activation = Some((id, now));
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_secs_f64(
                            double_click_delay,
                        ));
                }
                tab.context_menu(|ui| {
                    if ui
                        .button(self.catalog.format("saved-views-update", &arguments))
                        .clicked()
                    {
                        self.in_turn(move |app| app.update_saved_view(id));
                        ui.close();
                    }
                    if ui.button(self.catalog.text("scenes-rename")).clicked() {
                        self.saved_views_ui.renaming = Some((id, name.clone()));
                        ui.close();
                    }
                    if ui
                        .button(self.catalog.format("saved-views-delete", &arguments))
                        .clicked()
                    {
                        self.in_turn(move |app| app.delete_saved_view(id));
                        ui.close();
                    }
                });
            }
            let add = icon_button(ui, true, "+", &self.catalog.text("scenes-add"));
            if add.clicked() {
                self.in_turn(|app| app.save_view(&app.next_scene_name()));
            }
        });
    }

    /// The in-place name field of a scene tab being renamed, prefilled with its
    /// current name. Enter or clicking away keeps the new name, Escape keeps the
    /// old one. Returns whether `id` is being renamed (and so drew no tab).
    fn scene_rename_field(&mut self, ui: &mut egui::Ui, id: SavedViewId, name: &str) -> bool {
        let Some((_, typed)) = self
            .saved_views_ui
            .renaming
            .as_mut()
            .filter(|(renaming, _)| *renaming == id)
        else {
            return false;
        };
        let field = ui.add(
            egui::TextEdit::singleline(typed)
                .hint_text(name)
                .desired_width(140.0),
        );
        field.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::TextEdit,
                true,
                self.catalog.text("scenes-rename"),
            )
        });
        if !field.has_focus() && !field.lost_focus() {
            field.request_focus();
        }
        // Escape never reaches here: `handle_shortcuts` cancels the rename.
        if field.lost_focus() {
            let typed = typed.trim().to_owned();
            self.saved_views_ui.renaming = None;
            if self.can_rename_saved_view(id, &typed) {
                self.in_turn(move |app| app.rename_saved_view(id, &typed));
            } else if typed != name && self.saved_view_id(&typed).is_some() {
                self.digest = self.catalog.format(
                    "digest-saved-view-name-taken",
                    &BTreeMap::from([("name", typed)]),
                );
            }
        }
        true
    }

    /// The saved-views section under the tag list.
    pub(crate) fn saved_views_ui(&mut self, ui: &mut egui::Ui) {
        ui.separator();
        section_header(ui, self.palette(), &self.catalog.text("saved-views"));
        let name_label = self.catalog.text("saved-views-name");
        let save_label = self.catalog.text("saved-views-save");
        ui.horizontal(|ui| {
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.saved_views_ui.name)
                    .hint_text(name_label.as_str())
                    .desired_width(120.0),
            );
            field.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, &name_label)
            });
            let enabled = !self.saved_views_ui.name.trim().is_empty();
            if ui
                .add_enabled(enabled, egui::Button::new(save_label))
                .clicked()
            {
                let name = self.saved_views_ui.name.clone();
                self.in_turn(move |app| {
                    if app.save_view(&name).is_some() {
                        app.forget_typed_view_name(&name);
                    }
                });
            }
        });
        for (id, name) in self.saved_views() {
            ui.horizontal(|ui| {
                let arguments = BTreeMap::from([("name", name.clone())]);
                let activate = ui.button(name.as_str());
                name_widget(
                    &activate,
                    true,
                    &self.catalog.format("saved-views-activate", &arguments),
                );
                if activate.clicked() {
                    self.show_scene(id);
                }
                let update = icon_button(
                    ui,
                    true,
                    "↻",
                    &self.catalog.format("saved-views-update", &arguments),
                );
                if update.clicked() {
                    self.in_turn(move |app| app.update_saved_view(id));
                }
                let typed = self.saved_views_ui.name.clone();
                let rename_enabled = self.can_rename_saved_view(id, &typed);
                let rename = icon_button(
                    ui,
                    rename_enabled,
                    "✏",
                    &self.catalog.format("saved-views-rename", &arguments),
                );
                if rename.clicked() {
                    self.in_turn(move |app| {
                        if app.rename_saved_view(id, &typed) {
                            app.forget_typed_view_name(&typed);
                        }
                    });
                }
                let delete = icon_button(
                    ui,
                    true,
                    "🗑",
                    &self.catalog.format("saved-views-delete", &arguments),
                );
                if delete.clicked() {
                    self.in_turn(move |app| app.delete_saved_view(id));
                }
                self.viewer_scene_controls(ui, id, &name);
            });
        }
        self.viewer_fitted_projection_control(ui);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A view saved while one switch showed the grid and the axes together shows both.
    #[test]
    fn a_view_saved_with_grid_and_axes_together_shows_both() {
        let mut app = KetchupApp::new();
        let id = app.save_view("Plan").expect("a named view is saved");
        let mut view = app
            .document
            .current()
            .saved_view(id)
            .cloned()
            .expect("the saved view is in the document");
        view.style = BTreeSet::from(["edges".to_owned(), "grid-axes".to_owned()]);
        assert!(app.commit_saved_view(view, "digest-saved-view-saved"));
        app.view.set(ViewFlag::Grid, false);
        app.view.set(ViewFlag::Axes, false);
        assert!(app.activate_saved_view(id));
        for flag in [ViewFlag::Grid, ViewFlag::Axes, ViewFlag::Edges] {
            assert!(app.view.contains(flag), "{flag:?}");
        }
    }

    fn window(app: &mut KetchupApp, width: f32, height: f32) -> Rect {
        let rect = Rect::from_min_size(Pos2::new(60.0, 40.0), Vec2::new(width, height));
        app.camera.viewport_rect = Some(rect);
        app.refresh_camera_distance();
        rect
    }

    /// The points at the centre and the corners of the window, as deep as the camera's target.
    fn frame(app: &KetchupApp, rect: Rect) -> [Vec3; 5] {
        let corners = [
            rect.center(),
            rect.left_top(),
            rect.right_top(),
            rect.left_bottom(),
            rect.right_bottom(),
        ];
        corners.map(|at| {
            let ray = app.view_ray(at, rect).expect("the window shows the model");
            let along = dot(ray.direction, app.camera_basis().2);
            ray.origin + ray.direction * (app.camera_distance() / along)
        })
    }

    /// Review 2026-12-23 og, SE-5: a scene moved off the model in a window of another size.
    #[test]
    fn a_scene_shows_what_was_saved_in_a_window_of_another_size() {
        for projection in [ProjectionMode::Parallel, ProjectionMode::Perspective] {
            let mut app = KetchupApp::new();
            app.camera.projection_mode = projection;
            app.camera.pan = Vec2::new(310.0, -180.0);
            app.camera.zoom = 1.9;
            let rect = window(&mut app, 1200.0, 700.0);
            let saved = app.saved_camera();
            let shown = frame(&app, rect);
            let id = app.save_view("Corner").expect("the scene is saved");
            for (width, height) in [(1900.0, 1000.0), (640.0, 700.0), (500.0, 900.0)] {
                let rect = window(&mut app, width, height);
                assert!(app.activate_saved_view(id));
                app.refresh_camera_distance();
                let projector = app.screen_projector(rect);
                let at = shown.map(|point| projector.project(point));
                assert!(
                    at[0].distance(rect.center()) < 0.5,
                    "{width} x {height}: {at:?}"
                );
                for corner in at {
                    assert!(
                        rect.expand(0.5).contains(corner),
                        "{width} x {height}: {at:?}"
                    );
                }
            }
            window(&mut app, 1200.0, 700.0);
            assert!(app.activate_saved_view(id));
            assert_eq!(
                app.saved_camera(),
                saved,
                "the same window shows it to the point"
            );
        }
    }

    /// A file opens before the window is laid out; the view it opens in still fits it.
    #[test]
    fn a_file_opens_in_the_frame_it_was_saved_in_before_the_first_layout() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join("plan.ketchup");
        let mut app = KetchupApp::new();
        app.camera.pan = Vec2::new(-260.0, 90.0);
        let rect = window(&mut app, 1300.0, 640.0);
        let shown = frame(&app, rect);
        assert!(app.save_document_to(&path), "{}", app.digest);

        let mut opened = KetchupApp::new();
        assert!(opened.open_document_from(&path), "{}", opened.digest);
        let rect = window(&mut opened, 700.0, 980.0);
        let projector = opened.screen_projector(rect);
        let at = shown.map(|point| projector.project(point));
        assert!(at[0].distance(rect.center()) < 0.5, "{at:?}");
        assert!(at.iter().all(|at| rect.expand(0.5).contains(*at)), "{at:?}");
        // Only once: the camera is the user's from then on.
        opened.orbit(Vec2::new(30.0, 0.0));
        let turned = opened.saved_camera();
        opened.refresh_camera_distance();
        assert_eq!(opened.saved_camera(), turned);
    }

    /// Review 2026-12-23: the frame grew each time a file or a scene went from a window of
    /// one shape to one of another and was saved there, although nobody moved the camera.
    #[test]
    fn a_view_nobody_moved_is_saved_again_as_it_was() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join("plan.ketchup");
        let mut app = KetchupApp::new();
        app.camera.pan = Vec2::new(-260.0, 90.0);
        window(&mut app, 2400.0, 1000.0);
        let first = app.saved_camera();
        let id = app.save_view("Corner").expect("the scene is saved");
        assert!(app.save_document_to(&path), "{}", app.digest);
        for (width, height) in [(1500.0, 940.0), (2400.0, 1000.0), (700.0, 980.0)] {
            // The opening view, before and after the first layout, and the scene.
            let mut opened = KetchupApp::new();
            assert!(opened.open_document_from(&path), "{}", opened.digest);
            window(&mut opened, width, height);
            assert!(opened.save_document_to(&path), "{}", opened.digest);
            assert_eq!(opened.saved_camera(), first, "{width} x {height}");
            assert!(opened.activate_saved_view(id));
            assert!(opened.update_saved_view(id));
            let snapshot = opened.document.current();
            assert_eq!(snapshot.saved_view(id).expect("the scene").camera, first);
            assert!(opened.save_document_to(&path), "{}", opened.digest);
        }
        let mut opened = KetchupApp::new();
        assert!(opened.open_document_from(&path), "{}", opened.digest);
        window(&mut opened, 2400.0, 1000.0);
        assert_eq!(opened.saved_camera(), first);

        // Moved, it is a view of this window.
        window(&mut opened, 1500.0, 940.0);
        opened.camera.pan.x += 5.0;
        assert_eq!(opened.saved_camera().viewport, Some([1500.0, 940.0]));
        // A view of an older file learns the window it is saved in.
        let old = SavedCamera {
            viewport: None,
            ..first
        };
        opened.set_saved_camera(&old);
        assert_eq!(opened.saved_camera().viewport, Some([1500.0, 940.0]));
    }

    /// A scene keeps that the guides were hidden, and one saved before there were guides, or
    /// with them, shows them.
    #[test]
    fn a_scene_hides_the_guides_only_when_they_were_hidden_in_it() {
        let mut app = KetchupApp::new();
        let shown = app.save_view("Shown").expect("the scene is saved");
        app.view.set(ViewFlag::Guides, false);
        let hidden = app.save_view("Hidden").expect("the scene is saved");
        let snapshot = app.document.current();
        let style = |id| snapshot.saved_view(id).expect("the scene").style.clone();
        assert!(style(shown).iter().all(|name| !name.contains("guides")));
        assert!(style(hidden).contains(GUIDES_HIDDEN));
        for (id, visible) in [(shown, true), (hidden, false), (shown, true)] {
            assert!(app.activate_saved_view(id));
            assert_eq!(app.view.contains(ViewFlag::Guides), visible);
        }
    }

    /// The Viewer shows the frame of the scene, not its pan in points of the export window.
    #[test]
    fn the_viewer_export_frames_a_scene_as_it_was_saved() {
        let mut app = KetchupApp::new();
        app.camera.pan = Vec2::new(310.0, -180.0);
        let rect = window(&mut app, 1200.0, 700.0);
        let centre = frame(&app, rect)[0];
        let id = app.save_view("Corner").expect("the scene is saved");
        let export = Rect::from_min_size(Pos2::ZERO, Vec2::new(1600.0, 1000.0));
        let contexts = app
            .viewer_saved_view_contexts(&[id], export)
            .expect("the scene is evaluated");
        let snapshot = app.document.current();
        let saved = snapshot.saved_view(id).expect("the scene");
        let camera = contexts[&id].camera(&saved.camera).expect("a scene camera");
        // In a parallel view the middle of the screen is the target of the camera.
        let away = Vec3::from(camera.target_mm) - centre;
        let (right, up, _) = app.camera_basis();
        assert!(dot(away, right).abs() < 1.0e-3, "{away:?}");
        assert!(dot(away, up).abs() < 1.0e-3, "{away:?}");
        assert!(
            (contexts[&id].points_per_mm / app.view_scale(rect) - 1600.0 / 1200.0).abs() < 1.0e-6
        );
    }
}
