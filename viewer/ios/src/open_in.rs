//! A file brought with "Open in Kečup Viewer", from the Files app's share
//! sheet, Mail or another app. iOS copies it into the app's
//! tmp/<bundle id>-Inbox, hands its URL to the app delegate, and removes the
//! copy unless the app keeps it. The Viewer copies it into Documents/Inbox,
//! where the look for a package just brought finds it (documents.rs).
//!
//! A start by "Open in" also names the customer's own file, in On My iPhone,
//! in the launch options. Only iOS's copy in the app's tmp is ever removed;
//! anything else is only read.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Copies `brought` into `documents`/Inbox as the newest file there, so it is
/// opened as just brought; a file of the same name there is not replaced, the
/// copy gets a number. A file already in `documents` stays where it is.
/// iOS's copy in the app's tmp is removed once copied; the customer's file
/// anywhere else stays.
pub fn keep(brought: &Path, documents: &Path) -> std::io::Result<PathBuf> {
    if brought.starts_with(documents) {
        return Ok(brought.to_path_buf());
    }
    let name = brought.file_name().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("{} names no file", brought.display()),
        )
    })?;
    let inbox = documents.join("Inbox");
    std::fs::create_dir_all(&inbox)?;
    let kept = free_name(&inbox, Path::new(name));
    // Hidden while it is copied, so the look for a package does not take a
    // half-written file.
    let part = inbox.join(format!(".{}.part", name.to_string_lossy()));
    let copied = std::fs::copy(brought, &part)
        // Copies may keep the time the file was last changed where it came
        // from, older than the packages already in Documents.
        .and_then(|_| std::fs::File::options().write(true).open(&part))
        .and_then(|file| file.set_modified(std::time::SystemTime::now()))
        .and_then(|()| std::fs::rename(&part, &kept));
    if let Err(error) = copied {
        if let Err(left) = std::fs::remove_file(&part)
            && left.kind() != std::io::ErrorKind::NotFound
        {
            ketchup_rejection::dropped::log(format_args!(
                "Removing {} failed: {left}",
                part.display()
            ));
        }
        return Err(error);
    }
    discard(brought, documents);
    Ok(kept)
}

/// Removes `brought` when it is iOS's copy in the app's own tmp, which is the
/// app's to clear; a file anywhere else, such as the customer's file in On My
/// iPhone, is never touched.
pub fn discard(brought: &Path, documents: &Path) {
    if !in_own_tmp(brought, documents) {
        return;
    }
    if let Err(error) = std::fs::remove_file(brought)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        ketchup_rejection::dropped::log(format_args!(
            "Removing {} failed: {error}",
            brought.display()
        ));
    }
}

/// Whether `path` lies in tmp next to `documents`. Both are resolved first, as
/// iOS names the same folder through /var and /private/var; what cannot be
/// resolved is taken as outside.
fn in_own_tmp(path: &Path, documents: &Path) -> bool {
    let Some(tmp) = documents.parent().map(|container| container.join("tmp")) else {
        return false;
    };
    match (path.canonicalize(), tmp.canonicalize()) {
        (Ok(path), Ok(tmp)) => path.starts_with(tmp),
        _ => false,
    }
}

/// The file "Open in" brought last. A start by "Open in" hands the same
/// package over twice, under different paths: the customer's file in the
/// launch options, then iOS's copy in tmp to `application:openURL:options:`.
pub struct Last {
    name: OsString,
    len: u64,
    at: Instant,
}

/// How soon after the first the second hand-over of one start arrives.
const SAME_START: Duration = Duration::from_secs(30);

impl Last {
    /// `brought` as kept `at`, if it can be read.
    pub fn of(brought: &Path, at: Instant) -> Option<Self> {
        let len = match std::fs::metadata(brought) {
            Ok(found) => found.len(),
            Err(error) => {
                ketchup_rejection::dropped::log(format_args!(
                    "Reading the size of {} failed: {error}",
                    brought.display()
                ));
                return None;
            }
        };
        Some(Self {
            name: brought.file_name()?.to_os_string(),
            len,
            at,
        })
    }

    /// Whether `brought` is this file handed over again by the same start:
    /// same name and size, shortly after.
    pub fn repeats(&self, brought: &Path, now: Instant) -> bool {
        now.saturating_duration_since(self.at) < SAME_START
            && brought.file_name() == Some(self.name.as_os_str())
            && std::fs::metadata(brought).is_ok_and(|found| found.len() == self.len)
    }
}

/// `name` in `folder`, or "stem 2.ext", "stem 3.ext"… when it is taken.
fn free_name(folder: &Path, name: &Path) -> PathBuf {
    let first = folder.join(name);
    if !first.exists() {
        return first;
    }
    let Some(stem) = name.file_stem() else {
        return first;
    };
    (2..)
        .map(|number: u32| {
            let mut numbered = stem.to_os_string();
            numbered.push(format!(" {number}"));
            if let Some(extension) = name.extension() {
                numbered.push(".");
                numbered.push(extension);
            }
            folder.join(numbered)
        })
        .find(|path| !path.exists())
        .unwrap_or(first)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::documents::{Document, arrival};
    use std::time::{Duration, SystemTime};

    fn put(path: &Path, seconds: u64) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let file = std::fs::File::create(path).unwrap();
        file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds))
            .unwrap();
    }

    #[test]
    fn a_file_brought_with_open_in_is_moved_to_the_inbox_and_arrives() {
        let container = tempfile::tempdir().unwrap();
        let documents = container.path().join("Documents");
        // The sample opened at first start, newer than the file shared from
        // Files, which kept the time it was put in On My iPhone.
        put(&documents.join("kitchen.ketchup-view"), 2_000);
        let opened = arrival(&documents, None).unwrap();
        let brought = container
            .path()
            .join("tmp")
            .join("sk.ketchup.viewer-Inbox")
            .join("kitchen.ketchup-view");
        put(&brought, 1_000);
        let mut file = std::fs::File::options().write(true).open(&brought).unwrap();
        std::io::Write::write_all(&mut file, b"shared").unwrap();
        file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1_000))
            .unwrap();
        drop(file);

        let kept = keep(&brought, &documents).unwrap();
        assert_eq!(kept, documents.join("Inbox").join("kitchen.ketchup-view"));
        assert_eq!(std::fs::read(&kept).unwrap(), b"shared");
        assert!(!brought.exists(), "iOS's copy is removed");
        let arrived: Option<Document> = arrival(&documents, Some(&opened));
        assert_eq!(arrived.map(|found| found.path), Some(kept));
        let names: Vec<_> = std::fs::read_dir(documents.join("Inbox"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, ["kitchen.ketchup-view"], "no part file left");
    }

    #[test]
    fn a_second_file_of_the_same_name_does_not_replace_the_first() {
        let container = tempfile::tempdir().unwrap();
        let documents = container.path().join("Documents");
        put(&documents.join("Inbox").join("kitchen.ketchup-view"), 1_000);
        let brought = container.path().join("tmp").join("kitchen.ketchup-view");
        put(&brought, 1_000);
        assert_eq!(
            keep(&brought, &documents).unwrap(),
            documents.join("Inbox").join("kitchen 2.ketchup-view")
        );
        assert!(!brought.exists(), "iOS's copy in tmp is removed");
    }

    #[test]
    fn a_file_already_in_documents_stays() {
        let container = tempfile::tempdir().unwrap();
        let documents = container.path().join("Documents");
        let inside = documents.join("Inbox").join("kitchen.ketchup-view");
        put(&inside, 1_000);
        assert_eq!(keep(&inside, &documents).unwrap(), inside);
        assert!(inside.exists());
    }

    #[test]
    fn the_customers_file_outside_the_app_is_copied_and_stays() {
        let container = tempfile::tempdir().unwrap();
        let documents = container.path().join("Documents");
        let files_app = tempfile::tempdir().unwrap();
        let original = files_app
            .path()
            .join("File Provider Storage")
            .join("kitchen.ketchup-view");
        put(&original, 1_000);
        std::fs::write(&original, b"customer's").unwrap();

        let kept = keep(&original, &documents).unwrap();
        assert_eq!(std::fs::read(&kept).unwrap(), b"customer's");
        assert_eq!(
            std::fs::read(&original).unwrap(),
            b"customer's",
            "the file in On My iPhone stays"
        );
        discard(&original, &documents);
        assert!(original.exists(), "discard leaves a file outside tmp");
    }

    #[test]
    fn a_file_elsewhere_in_the_container_is_not_removed() {
        let container = tempfile::tempdir().unwrap();
        let documents = container.path().join("Documents");
        let library = container
            .path()
            .join("Library")
            .join("kitchen.ketchup-view");
        put(&library, 1_000);
        keep(&library, &documents).unwrap();
        assert!(library.exists());
    }

    #[test]
    fn the_second_hand_over_of_one_start_repeats_the_first() {
        let container = tempfile::tempdir().unwrap();
        let original = container.path().join("files").join("kitchen.ketchup-view");
        let copy = container
            .path()
            .join("tmp")
            .join("sk.ketchup.viewer-Inbox")
            .join("kitchen.ketchup-view");
        let other = container.path().join("tmp").join("kitchen 2.ketchup-view");
        for path in [&original, &copy, &other] {
            put(path, 1_000);
            std::fs::write(path, b"kitchen").unwrap();
        }
        let now = Instant::now();
        let last = Last::of(&original, now).unwrap();
        assert!(last.repeats(&copy, now + Duration::from_secs(1)));
        assert!(!last.repeats(&copy, now + SAME_START), "a later share");
        assert!(!last.repeats(&other, now), "another name");
        std::fs::write(&copy, b"another kitchen").unwrap();
        assert!(!last.repeats(&copy, now), "another size");
    }

    #[test]
    fn a_missing_file_is_an_error_and_leaves_nothing() {
        let container = tempfile::tempdir().unwrap();
        let documents = container.path().join("Documents");
        let gone = container.path().join("tmp").join("kitchen.ketchup-view");
        assert!(keep(&gone, &documents).is_err());
        assert_eq!(
            std::fs::read_dir(documents.join("Inbox")).unwrap().count(),
            0
        );
    }
}
