//! Writing into the release repository without following a folder that was
//! swapped for a link after it was checked (review 2026-11-26 R1126ac P3 PDM).

use std::path::Path;

#[cfg(test)]
type PlacingHook = Box<dyn FnMut(&Path)>;

#[cfg(test)]
thread_local! {
    static BEFORE_PLACING: std::cell::RefCell<Option<PlacingHook>> =
        const { std::cell::RefCell::new(None) };
}

/// Runs between checking a repository folder and putting a file into it, so a
/// test can swap the folder there.
pub(crate) fn before_placing(_directory: &Path) {
    #[cfg(test)]
    BEFORE_PLACING.with(|hook| {
        if let Some(hook) = hook.borrow_mut().as_mut() {
            hook(_directory);
        }
    });
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use ketchup_model::document::DocumentStore;

    use super::BEFORE_PLACING;
    use crate::local::{LocalPdmError, ReleaseAudit, create_release, open_release};

    #[cfg(unix)]
    fn link_directory(target: &Path, link: &Path) -> bool {
        std::os::unix::fs::symlink(target, link).is_ok()
    }

    #[cfg(windows)]
    fn link_directory(target: &Path, link: &Path) -> bool {
        std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .is_ok_and(|output| output.status.success())
    }

    /// Swaps the folder a release is about to be written into for a link to
    /// `outside`, then checks nothing reached `outside`.
    fn swap_while_placing(swap: impl Fn(&Path, &Path) -> bool + 'static) {
        let directory = tempfile::tempdir().unwrap();
        let repository = directory.path().join("pdm");
        let outside = directory.path().join("outside");
        fs::create_dir_all(&outside).unwrap();
        let document = DocumentStore::new();
        let snapshot = document.current();

        let hook_repository = repository.clone();
        let hook_outside = outside.clone();
        let mut swapped = false;
        BEFORE_PLACING.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move |target: &Path| {
                if swapped || !swap(&hook_repository, target) {
                    return;
                }
                let moved = target.with_extension("moved");
                if fs::rename(target, &moved).is_ok() {
                    assert!(link_directory(&hook_outside, target));
                    swapped = true;
                }
            }));
        });
        let result = create_release(
            &repository,
            &snapshot,
            snapshot.revision_id(),
            &snapshot.canonical_digest(),
            &[],
            ReleaseAudit::new("local-user", 1_789_321_000_000, "Race"),
        );
        BEFORE_PLACING.with(|hook| hook.borrow_mut().take());

        assert!(
            fs::read_dir(&outside).unwrap().next().is_none(),
            "a release file was written through the swapped folder: {result:?}"
        );
        match result {
            Ok(manifest) => {
                open_release(&repository, &manifest.release_id).unwrap();
            }
            Err(error) => assert!(
                matches!(error, LocalPdmError::InvalidRepositoryPath),
                "{error:?}"
            ),
        }
    }

    #[test]
    fn a_releases_folder_swapped_for_a_link_while_saving_gets_nothing_written_outside() {
        swap_while_placing(|repository, target| target == repository.join("releases"));
    }

    #[test]
    fn an_object_folder_swapped_for_a_link_while_saving_gets_nothing_written_outside() {
        swap_while_placing(|repository, target| {
            target.parent() == Some(&repository.join("objects"))
        });
    }
}
