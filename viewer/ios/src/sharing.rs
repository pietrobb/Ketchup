//! Comments the customer sends with the share sheet go through a file in the
//! app's tmp folder: never in Documents, where the Viewer looks for files the
//! customer brought, so sharing never opens anything again.

use ketchup_rejection::Rejection;
use std::path::{Path, PathBuf};

/// Writes `bytes` as `name` into a share folder in `tmp`, emptied of the file
/// shared before, and answers its path; `None` when nothing is open to share.
pub(crate) fn shared_file(
    tmp: &Path,
    name: &str,
    bytes: &[u8],
) -> Result<Option<PathBuf>, Rejection> {
    if bytes.is_empty() {
        return Ok(None);
    }
    let folder = tmp.join("share");
    match std::fs::remove_dir_all(&folder) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            return Err(failed(&folder, error));
        }
        _ => {}
    }
    ketchup_user_files::create_private_folder(&folder).map_err(|error| failed(&folder, error))?;
    let path = folder.join(name);
    ketchup_user_files::new_side_file(&path)
        .and_then(|mut file| std::io::Write::write_all(&mut file, bytes))
        .map_err(|error| failed(&path, error))?;
    Ok(Some(path))
}

fn failed(path: &Path, error: std::io::Error) -> Rejection {
    Rejection::new("viewer.ios.share", ketchup_rejection::RejectionPhase::Io)
        .target(path.display().to_string())
        .caused_by(error)
}

/// Where the share popover of an iPad points, as UIKit's [x, y, width,
/// height] in points of the app's view: the `button` tapped, given in egui
/// points as [left, top, right, bottom], or the middle of the `view` [width,
/// height] when the button is not known.
pub(crate) fn popover_source(
    button: Option<[f32; 4]>,
    pixels_per_point: f32,
    native_pixels_per_point: f32,
    view: [f64; 2],
) -> [f64; 4] {
    let Some(button) = button else {
        let [width, height] = view;
        return [width / 2.0, height / 2.0, 0.0, 0.0];
    };
    let [left, top, right, bottom] = button
        .map(|points| f64::from(points) * f64::from(pixels_per_point))
        .map(|pixels| pixels / f64::from(native_pixels_per_point));
    [left, top, right - left, bottom - top]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn shared_comments_are_a_file_in_tmp_never_in_documents() {
        let container = tempfile::tempdir().unwrap();
        let documents = container.path().join("Documents");
        let tmp = container.path().join("tmp");
        std::fs::create_dir_all(&documents).unwrap();
        std::fs::create_dir_all(&tmp).unwrap();

        let shared = shared_file(&tmp, "kitchen.ketchup-comments", b"comments")
            .unwrap()
            .expect("a file to share");
        assert!(shared.starts_with(&tmp), "{} is in tmp", shared.display());
        assert_eq!(
            shared.file_name().unwrap(),
            "kitchen.ketchup-comments",
            "the receiver sees the name comments are saved under"
        );
        assert_eq!(std::fs::read(&shared).unwrap(), b"comments");
        assert!(names(&documents).is_empty(), "nothing put in Documents");
        assert_eq!(crate::saving::newest_comments(&documents), None);
    }

    #[test]
    fn sharing_again_leaves_only_the_new_file() {
        let container = tempfile::tempdir().unwrap();
        let tmp = container.path();
        let first = shared_file(tmp, "kitchen.ketchup-comments", b"first")
            .unwrap()
            .unwrap();
        let second = shared_file(tmp, "hall.ketchup-comments", b"second")
            .unwrap()
            .unwrap();
        assert!(!first.exists(), "the file shared before is gone");
        assert_eq!(names(second.parent().unwrap()), ["hall.ketchup-comments"]);
        // The same name again replaces the file.
        let third = shared_file(tmp, "hall.ketchup-comments", b"third")
            .unwrap()
            .unwrap();
        assert_eq!(std::fs::read(&third).unwrap(), b"third");
        assert_eq!(names(third.parent().unwrap()), ["hall.ketchup-comments"]);
    }

    #[test]
    fn with_nothing_open_nothing_is_shared() {
        let container = tempfile::tempdir().unwrap();
        assert_eq!(
            shared_file(container.path(), "model.ketchup-comments", b"").unwrap(),
            None
        );
        assert!(names(container.path()).is_empty(), "no share folder made");
    }

    #[test]
    fn the_ipad_popover_points_at_the_button_tapped() {
        // egui zoomed to 2 on a 3x screen: an egui point is 2/3 of a UIKit point.
        assert_eq!(
            popover_source(Some([30.0, 60.0, 180.0, 90.0]), 2.0, 3.0, [820.0, 1180.0]),
            [20.0, 40.0, 100.0, 20.0]
        );
        // Unzoomed, egui points are UIKit points.
        assert_eq!(
            popover_source(Some([10.0, 20.0, 50.0, 40.0]), 3.0, 3.0, [820.0, 1180.0]),
            [10.0, 20.0, 40.0, 20.0]
        );
    }

    #[test]
    fn without_the_button_the_popover_points_at_the_middle_of_the_view() {
        assert_eq!(
            popover_source(None, 3.0, 3.0, [820.0, 1180.0]),
            [410.0, 590.0, 0.0, 0.0]
        );
    }
}
