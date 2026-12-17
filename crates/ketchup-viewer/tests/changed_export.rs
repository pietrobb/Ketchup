//! The changed export the Android robustness check hands the Viewer
//! (scripts/windows/check-android-viewer-robustness.ps1): the round-trip
//! model re-exported after the author changed a component note.

use std::fs::File;
use std::path::{Path, PathBuf};

use ketchup_viewer::app::ViewerApp;

fn round_trip(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../ketchup-app/tests/fixtures/viewer_round_trip")
        .join(name)
}

fn changed_model() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/changed-model.ketchup-view")
}

/// Comments made on the first export are refused on the changed one with a
/// message that says so, and the open model keeps none of them.
#[test]
fn comments_of_the_earlier_export_are_refused_on_the_changed_one() {
    let mut app = ViewerApp::new(None);
    app.open(File::open(changed_model()).unwrap()).unwrap();
    let refused = app
        .open_comments(File::open(round_trip("android.ketchup-comments")).unwrap())
        .unwrap_err();
    assert!(
        refused.to_string().contains("different export"),
        "{refused}"
    );
    assert_eq!(
        app.opened_counts().map(|[_, _, comments]| comments),
        Some(0)
    );

    // The same comments open on the export they were made on.
    let mut app = ViewerApp::new(None);
    app.open(File::open(round_trip("model.ketchup-view")).unwrap())
        .unwrap();
    app.open_comments(File::open(round_trip("android.ketchup-comments")).unwrap())
        .unwrap();
    assert_eq!(
        app.opened_counts().map(|[_, _, comments]| comments),
        Some(1)
    );
}
