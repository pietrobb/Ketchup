//! The installed Viewer started from a command line.

use std::path::Path;
use std::process::Command;

/// A file named relative to the folder the Viewer is started in opens like
/// its full path; a comments file finds its package next to it.
#[test]
fn verify_open_reads_a_path_relative_to_the_current_folder() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../ketchup-app/tests/fixtures/viewer_round_trip");
    let output = Command::new(env!("CARGO_BIN_EXE_ketchup-viewer"))
        .args(["--verify-open", "web.ketchup-comments"])
        .current_dir(&folder)
        .output()
        .unwrap();
    let printed = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{printed}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(printed.contains("1 comments"), "{printed}");
}
