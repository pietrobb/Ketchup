//! Comments the customer saves on the iPhone go to the app's Documents
//! folder, which the Files app shows under "Kečup Viewer": from there they
//! are sent on by mail or chat. A comments file brought with "Open in" or
//! through Files is opened from the same folder.

use crate::documents::Document;
use ketchup_rejection::{Rejection, RejectionPhase};
use std::path::Path;

/// Writes `name` into `documents` with `write` and answers the file as
/// written, which the caller takes as seen: a commented copy the Viewer saved
/// itself is never opened as a package the customer just brought.
pub fn save_into<T>(
    documents: &Path,
    name: &str,
    write: impl FnOnce(&mut std::fs::File) -> Result<T, Rejection>,
) -> Result<(Document, T), Rejection> {
    let path = documents.join(name);
    // Hidden, so neither the Files app nor the look for a brought package
    // takes it while it is written; renamed over an earlier file once whole.
    let part = documents.join(format!(".{name}.part"));
    // What an app ended in the middle of a save left.
    match std::fs::remove_file(&part) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            return Err(failed(&part, error));
        }
        _ => {}
    }
    let written = ketchup_user_files::new_side_file(&part)
        .map_err(|error| failed(&part, error))
        .and_then(|mut file| {
            let value = write(&mut file)?;
            file.sync_all().map_err(|error| failed(&part, error))?;
            Ok(value)
        })
        .and_then(|value| {
            std::fs::rename(&part, &path).map_err(|error| failed(&path, error))?;
            Ok(value)
        });
    let value = match written {
        Ok(value) => value,
        Err(error) => {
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
    };
    let modified = std::fs::metadata(&path)
        .and_then(|metadata| metadata.modified())
        .map_err(|error| failed(&path, error))?;
    Ok((Document { path, modified }, value))
}

/// The newest comments file in `documents` or its Inbox.
pub fn newest_comments(documents: &Path) -> Option<Document> {
    crate::documents::newest(documents, "ketchup-comments")
}

/// The newest comments file in `documents` or its Inbox that is not `seen`:
/// one brought with "Open in" or put in through Files since the last look.
/// The Viewer registers for the type, so it opens what iOS hands it.
pub fn comments_arrival(documents: &Path, seen: Option<&Document>) -> Option<Document> {
    newest_comments(documents).filter(|newest| Some(newest) != seen)
}

fn failed(path: &Path, error: std::io::Error) -> Rejection {
    Rejection::new("viewer.ios.write", RejectionPhase::Io)
        .target(path.display().to_string())
        .caused_by(error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::documents::arrival;
    use std::io::Write;
    use std::time::{Duration, SystemTime};

    fn put(path: &Path, seconds: u64) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let file = std::fs::File::create(path).unwrap();
        file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds))
            .unwrap();
    }

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_saved_commented_copy_is_in_documents_and_not_opened_as_brought() {
        let folder = tempfile::tempdir().unwrap();
        let documents = folder.path();
        put(&documents.join("kitchen.ketchup-view"), 1_000);
        assert!(arrival(documents, None).is_some(), "the package brought");

        let (saved, value) = save_into(documents, "kitchen-comments.ketchup-view", |file| {
            file.write_all(b"copy").unwrap();
            Ok(7)
        })
        .unwrap();
        assert_eq!(value, 7);
        assert_eq!(saved.path, documents.join("kitchen-comments.ketchup-view"));
        assert_eq!(std::fs::read(&saved.path).unwrap(), b"copy");
        assert_eq!(
            names(documents),
            ["kitchen-comments.ketchup-view", "kitchen.ketchup-view"],
            "no part file left"
        );
        // The Viewer takes what it saved as seen.
        assert_eq!(
            arrival(documents, Some(&saved)),
            None,
            "the copy it saved itself is not a package just brought"
        );
    }

    #[test]
    fn a_failed_save_keeps_the_earlier_file_whole() {
        let folder = tempfile::tempdir().unwrap();
        let documents = folder.path();
        std::fs::write(documents.join("kitchen.ketchup-comments"), b"earlier").unwrap();
        let result = save_into(documents, "kitchen.ketchup-comments", |file| {
            file.write_all(b"half").unwrap();
            Err::<(), _>(Rejection::new("test.full", RejectionPhase::Io))
        });
        assert_eq!(result.unwrap_err().code(), "test.full");
        assert_eq!(
            std::fs::read(documents.join("kitchen.ketchup-comments")).unwrap(),
            b"earlier"
        );
        assert_eq!(
            names(documents),
            ["kitchen.ketchup-comments"],
            "no part file left"
        );

        // A part file an ended app left does not block the next save.
        std::fs::write(documents.join(".kitchen.ketchup-comments.part"), b"x").unwrap();
        save_into(documents, "kitchen.ketchup-comments", |file| {
            file.write_all(b"new").unwrap();
            Ok(())
        })
        .unwrap();
        assert_eq!(
            std::fs::read(documents.join("kitchen.ketchup-comments")).unwrap(),
            b"new"
        );
        assert_eq!(names(documents), ["kitchen.ketchup-comments"]);
    }

    #[test]
    fn the_newest_comments_file_in_documents_or_its_inbox_opens() {
        let folder = tempfile::tempdir().unwrap();
        let documents = folder.path();
        assert_eq!(newest_comments(documents), None, "no comments file yet");
        put(&documents.join("mine.ketchup-comments"), 1_000);
        put(
            &documents.join("Inbox").join("from mail.ketchup-comments"),
            2_000,
        );
        // Not comments files, and a copy the Files app has not finished.
        put(&documents.join("kitchen.ketchup-view"), 9_000);
        put(&documents.join(".partial.ketchup-comments"), 9_000);
        assert_eq!(
            newest_comments(documents).map(|found| found.path),
            Some(documents.join("Inbox").join("from mail.ketchup-comments"))
        );
    }

    #[test]
    fn a_comments_file_brought_opens_once_and_one_saved_here_does_not() {
        let folder = tempfile::tempdir().unwrap();
        let documents = folder.path();
        assert_eq!(comments_arrival(documents, None), None, "nothing brought");

        // "Open in Kečup Viewer" from Mail copies the file into the Inbox.
        put(
            &documents
                .join("Inbox")
                .join("od zakaznika.ketchup-comments"),
            1_000,
        );
        let brought = comments_arrival(documents, None).expect("comments from Open in");
        assert_eq!(
            brought.path,
            documents
                .join("Inbox")
                .join("od zakaznika.ketchup-comments")
        );
        assert_eq!(
            comments_arrival(documents, Some(&brought)),
            None,
            "opened already"
        );

        // What the customer saves is taken as seen, so it is not reopened.
        let (saved, ()) = save_into(documents, "kitchen.ketchup-comments", |file| {
            file.write_all(b"mine").unwrap();
            Ok(())
        })
        .unwrap();
        assert_eq!(comments_arrival(documents, Some(&saved)), None);

        // The same comments brought again count as new.
        put(
            &documents
                .join("Inbox")
                .join("od zakaznika.ketchup-comments"),
            saved
                .modified
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_secs()
                + 10,
        );
        assert_eq!(
            comments_arrival(documents, Some(&saved)).map(|found| found.path),
            Some(
                documents
                    .join("Inbox")
                    .join("od zakaznika.ketchup-comments")
            )
        );
    }
}
