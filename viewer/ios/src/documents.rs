//! Which package the customer brought to the iPhone Viewer. The app's
//! Documents folder is shown in the Files app (UIFileSharingEnabled), and
//! "Open in Kečup Viewer" from Mail or another app copies the file into
//! Documents/Inbox. The newest package in either is the one just brought;
//! the Viewer opens it once and remembers it, so the next start reopens the
//! kept session instead of the same file again.

use ketchup_rejection::dropped::log;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const PACKAGE_EXTENSION: &str = "ketchup-view";

/// A package in Documents as the Viewer last opened it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    pub path: PathBuf,
    pub modified: SystemTime,
}

/// The newest package in `documents` or its Inbox that is not `seen`: a file
/// copied in again counts as new, since its modification time changed.
/// A folder or file that cannot be read is logged and looked at again later.
pub fn arrival(documents: &Path, seen: Option<&Document>) -> Option<Document> {
    newest(documents, PACKAGE_EXTENSION).filter(|newest| Some(newest) != seen)
}

/// The newest file named `*.extension` in `documents` or its Inbox.
pub fn newest(documents: &Path, extension: &str) -> Option<Document> {
    let mut newest: Option<Document> = None;
    for folder in [documents.to_path_buf(), documents.join("Inbox")] {
        let entries = match std::fs::read_dir(&folder) {
            Ok(entries) => entries,
            // There is no Inbox before the first "Open in".
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => {
                log(format_args!("Reading {} failed: {error}", folder.display()));
                continue;
            }
        };
        for found in entries.map(|entry| named(entry, extension)) {
            match found {
                Ok(Some(document)) if newest.as_ref().is_none_or(|n| newer(&document, n)) => {
                    newest = Some(document);
                }
                Ok(_) => {}
                Err(error) => log(format_args!("Reading {} failed: {error}", folder.display())),
            }
        }
    }
    newest
}

/// Later modified, or as late and first by name, so the choice is stable.
fn newer(a: &Document, b: &Document) -> bool {
    (a.modified, &b.path) > (b.modified, &a.path)
}

/// `entry` as a file named `*.extension`, not hidden (a copy the Files app
/// has not finished, or one the Viewer is still writing, is hidden).
fn named(
    entry: std::io::Result<std::fs::DirEntry>,
    extension: &str,
) -> std::io::Result<Option<Document>> {
    let entry = entry?;
    let path = entry.path();
    if path.extension() != Some(std::ffi::OsStr::new(extension))
        || entry.file_name().to_string_lossy().starts_with('.')
    {
        return Ok(None);
    }
    let metadata = entry.metadata()?;
    if !metadata.is_file() {
        return Ok(None);
    }
    Ok(Some(Document {
        path,
        modified: metadata.modified()?,
    }))
}

/// The package the Viewer last opened, as [`remember`] wrote it; none when
/// the file is missing or not what it writes, and then the newest package
/// counts as just brought.
pub fn remembered(file: &Path) -> Option<Document> {
    match std::fs::read_to_string(file) {
        Ok(text) => {
            let document = parse(&text);
            if document.is_none() {
                log(format_args!("{} is damaged", file.display()));
            }
            document
        }
        Err(error) => {
            if error.kind() != ErrorKind::NotFound {
                log(format_args!("Reading {} failed: {error}", file.display()));
            }
            None
        }
    }
}

fn parse(text: &str) -> Option<Document> {
    let (time, path) = text.split_once('\n')?;
    let (seconds, nanoseconds) = time.split_once('.')?;
    let since = match (seconds.parse(), nanoseconds.parse()) {
        (Ok(seconds), Ok(nanoseconds)) if nanoseconds < 1_000_000_000 => {
            Duration::new(seconds, nanoseconds)
        }
        _ => return None,
    };
    Some(Document {
        path: PathBuf::from(path),
        modified: SystemTime::UNIX_EPOCH.checked_add(since)?,
    })
}

/// Writes `document` to `file` for [`remembered`].
pub fn remember(file: &Path, document: &Document) -> std::io::Result<()> {
    let since = document
        .modified
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_err(|error| std::io::Error::new(ErrorKind::InvalidInput, error))?;
    let text = format!(
        "{}.{:09}\n{}",
        since.as_secs(),
        since.subsec_nanos(),
        document.path.display()
    );
    std::fs::write(file, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(path: &Path, seconds: u64) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let file = std::fs::File::create(path).unwrap();
        file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds))
            .unwrap();
    }

    #[test]
    fn the_newest_package_in_documents_or_its_inbox_arrives_once() {
        let folder = tempfile::tempdir().unwrap();
        let documents = folder.path();
        assert_eq!(arrival(documents, None), None, "an empty Documents folder");

        put(&documents.join("kitchen.ketchup-view"), 1_000);
        // Not packages, a hidden partial copy and a folder named like one.
        put(&documents.join("notes.txt"), 9_000);
        put(&documents.join(".copy.ketchup-view"), 9_000);
        std::fs::create_dir(documents.join("old.ketchup-view")).unwrap();
        let first = arrival(documents, None).expect("the package put in through Files");
        assert_eq!(first.path, documents.join("kitchen.ketchup-view"));
        assert_eq!(arrival(documents, Some(&first)), None, "opened already");

        put(
            &documents.join("Inbox").join("wardrobe.ketchup-view"),
            2_000,
        );
        let second = arrival(documents, Some(&first)).expect("a package from Open in");
        assert_eq!(
            second.path,
            documents.join("Inbox").join("wardrobe.ketchup-view")
        );

        // The first package copied in again over the old file.
        put(&documents.join("kitchen.ketchup-view"), 3_000);
        let again = arrival(documents, Some(&second)).expect("a copy over the old file");
        assert_eq!(again.path, first.path);
        assert_ne!(again, first);
    }

    #[test]
    fn the_opened_package_is_remembered_across_starts() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("opened-document.txt");
        assert_eq!(remembered(&file), None, "nothing opened yet");
        let document = Document {
            path: folder.path().join("Inbox").join("kuchyňa 2.ketchup-view"),
            modified: SystemTime::UNIX_EPOCH + Duration::new(1_765_000_000, 123_456_789),
        };
        remember(&file, &document).unwrap();
        assert_eq!(remembered(&file), Some(document));
        std::fs::write(&file, "not a time\n/x.ketchup-view").unwrap();
        assert_eq!(remembered(&file), None, "a damaged file");
    }
}
