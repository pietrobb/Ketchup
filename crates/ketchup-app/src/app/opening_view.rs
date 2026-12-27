//! The view a document opens in: the camera, projection and display switches
//! shown when it was last saved. Kept among the companion data beside the
//! model, so neither the model, its history nor Undo change with the camera.

use crate::*;
use ketchup_model::document::SavedCamera;
use serde::{Deserialize, Serialize};

const NAMESPACE: &str = "org.ketchup.window";
const PATH: &str = "opening-view-v1.json";

#[derive(Serialize, Deserialize)]
struct OpeningView {
    camera: SavedCamera,
    /// The display switches that are on, by name, as a saved view keeps them.
    style: BTreeSet<String>,
}

/// Whether the window can point its camera as `camera` says.
fn usable(camera: &SavedCamera) -> bool {
    [
        camera.yaw_rad,
        camera.pitch_rad,
        camera.target_z_mm,
        camera.zoom,
        camera.pan[0],
        camera.pan[1],
    ]
    .iter()
    .all(|value| value.abs() <= f64::from(f32::MAX))
        && camera.is_finite()
}

impl KetchupApp {
    /// Before a save: what is shown now becomes the view the file opens in.
    /// The file keeps what a detached program said about its parts too.
    pub(super) fn keep_opening_view(&mut self) {
        self.keep_part_cards();
        let view = OpeningView {
            camera: self.saved_camera(),
            style: self.view_style(),
        };
        let bytes = match serde_json::to_vec(&view) {
            Ok(bytes) => bytes,
            Err(error) => {
                ketchup_rejection::log!("the opening view is not kept: {error}");
                return;
            }
        };
        match ketchup_model::persistence::ExtensionEntry::new(NAMESPACE, PATH, false, bytes) {
            Ok(entry) => self.file.container_data.set_extension(entry),
            Err(error) => ketchup_rejection::log!("the opening view is not kept: {error}"),
        }
    }

    /// After an open: the view the file was last saved in, instead of the
    /// model framed. `false` when the file keeps none this window can show.
    pub(super) fn show_opening_view(&mut self) -> bool {
        let Some(view) = self
            .file
            .container_data
            .extensions()
            .find(|entry| entry.namespace() == NAMESPACE && entry.path() == PATH)
            .and_then(|entry| serde_json::from_slice::<OpeningView>(entry.bytes()).ok())
            .filter(|view| usable(&view.camera))
        else {
            return false;
        };
        self.set_saved_camera(&view.camera);
        self.show_view_style(&view.style);
        self.refresh_camera_distance();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Peťo Brieda 2026-12-08, point 2: a drawing saved from above in parallel
    /// projection opened in perspective, framed again, with the grid back on.
    #[test]
    fn a_saved_file_opens_in_the_view_it_was_saved_in() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("plan.ketchup");
        let mut app = KetchupApp::new();
        app.dispatch_command(AppCommand::ViewTop);
        app.camera.projection_mode = ProjectionMode::Parallel;
        app.camera.zoom = 7.5;
        app.camera.pan = Vec2::new(120.0, -40.0);
        app.view.set(ViewFlag::Grid, false);
        app.view.set(ViewFlag::Xray, true);
        let saved = (app.saved_camera(), app.view_style());
        assert!(app.save_document_to(&path), "{}", app.digest);
        drop(app);

        let mut opened = KetchupApp::startup_window(LocaleCatalog::english());
        assert_eq!(opened.projection_mode(), ProjectionMode::Perspective);
        assert_ne!(opened.saved_camera(), saved.0);
        assert!(opened.open_document_from(&path), "{}", opened.digest);
        assert_eq!((opened.saved_camera(), opened.view_style()), saved);
        assert!(
            !opened.camera.zoom_fit_pending,
            "the kept view is not framed over"
        );
    }

    /// A file that keeps no view, or one this window cannot show, is framed.
    #[test]
    fn a_file_without_a_usable_view_is_framed() {
        let mut app = KetchupApp::new();
        assert!(!app.show_opening_view());
        app.file.container_data.set_extension(
            ketchup_model::persistence::ExtensionEntry::new(
                NAMESPACE,
                PATH,
                false,
                br#"{"camera":{"parallel":true,"yaw_rad":0,"pitch_rad":0,"target_z_mm":0,"zoom":0,"pan":[0,0]},"style":[]}"#.to_vec(),
            )
            .unwrap(),
        );
        let before = app.saved_camera();
        assert!(!app.show_opening_view());
        assert_eq!(app.saved_camera(), before);
    }
}
