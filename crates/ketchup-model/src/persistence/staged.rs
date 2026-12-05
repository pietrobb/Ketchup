//! A file written whole beside where it goes and moved there, keeping the
//! permissions of the file it replaces and the symbolic links to it (review
//! 2026-11-22 R1122ac-PS-1101: a document with 0664 became 0600, the
//! temporary file's, its `.recovery` too, and a save through a link made the
//! link a plain file and left the file it pointed to as it was).
//!
//! On Windows the copy gets what any new file in the folder gets: the
//! folder's inherited ACL and no attributes. An ACL set on the document
//! itself is not carried over, as this crate makes no system calls; a
//! read-only document is not replaced at all, the move over it is refused
//! (review 2026-11-26 R1126ac P3: this comment said both were kept).

use super::{FileIdentity, FilePersistenceError};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// The file a chain of symbolic links at `path` ends in, though it does not
/// exist yet: a save through a link writes where it points and keeps the link.
pub(super) fn link_target(path: &Path) -> PathBuf {
    let mut file = path.to_owned();
    // A loop of links stops where the system would.
    let mut hops = 0;
    while hops < 40
        && let Ok(target) = fs::read_link(&file)
    {
        file = file.parent().unwrap_or(Path::new(".")).join(target);
        hops += 1;
    }
    file
}

/// Writes `bytes` to a temporary file beside `path` and moves it there, over an
/// existing file only when `replace`; without it an existing `path` is a
/// conflict. On Unix the file has the permissions of `like`, else those a new
/// file gets; on Windows those a new file gets (see the module comment).
pub(super) fn write_staged(
    path: &Path,
    bytes: &[u8],
    replace: bool,
    before_persist: impl FnOnce() -> Result<(), FilePersistenceError>,
    sync_parent: impl FnOnce(&Path) -> io::Result<()>,
    like: Option<&fs::Metadata>,
) -> Result<(), FilePersistenceError> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut temporary = staged_file(parent, like)?;
    temporary.write_all(bytes)?;
    #[cfg(unix)]
    give_permissions(temporary.as_file(), like)?;
    temporary.as_file_mut().sync_all()?;
    before_persist()?;
    let persisted = if replace {
        temporary.persist(path)
    } else {
        temporary.persist_noclobber(path)
    };
    persisted.map_err(|error| match error.error.kind() {
        io::ErrorKind::AlreadyExists if !replace => FilePersistenceError::ExternalConflict,
        _ => FilePersistenceError::Io(error.error),
    })?;
    sync_parent(parent).map_err(|error| FilePersistenceError::Published {
        path: path.to_owned(),
        identity: FileIdentity::from_bytes(bytes),
        error,
    })?;
    Ok(())
}

/// A temporary file in `parent`. One that replaces `like` is created for its
/// owner alone and gets the permissions of `like` only once written
/// ([`give_permissions`]): created with them, or under the umask and narrowed
/// after, another user could open a private document's copy while it was
/// written and read it all (review 2026-11-26 R1126ac-PS-1200). Without
/// `like` it is created as any new file is, under the umask.
#[cfg(unix)]
fn staged_file(parent: &Path, like: Option<&fs::Metadata>) -> io::Result<tempfile::NamedTempFile> {
    use std::os::unix::fs::PermissionsExt;
    let mode = like.map_or(0o666, |like| like.permissions().mode() & 0o600);
    tempfile::Builder::new()
        .permissions(fs::Permissions::from_mode(mode))
        .tempfile_in(parent)
}

/// Gives the written temporary `file` the group and the read, write and
/// execute permissions of `like`. A
/// group it cannot take (the user is not in it) leaves the file in the user's
/// own group, which must not read what only the document's group could.
#[cfg(unix)]
fn give_permissions(file: &fs::File, like: Option<&fs::Metadata>) -> io::Result<()> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt, fchown};
    let Some(like) = like else {
        return Ok(());
    };
    // Setuid, setgid and sticky are not a document's to pass on: as root a
    // save over a 4775 file made a new 4775 one (review 2026-11-26 R1126ac P3).
    let mut mode = like.permissions().mode() & 0o777;
    if file.metadata()?.gid() != like.gid() && fchown(file, None, Some(like.gid())).is_err() {
        mode &= !0o070;
    }
    file.set_permissions(fs::Permissions::from_mode(mode))
}

/// A temporary file in `parent`; its ACL and attributes here are those of any
/// new file, whatever `like` has.
#[cfg(not(unix))]
fn staged_file(parent: &Path, _like: Option<&fs::Metadata>) -> io::Result<tempfile::NamedTempFile> {
    tempfile::NamedTempFile::new_in(parent)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn mode(file: &fs::File) -> u32 {
        file.metadata().unwrap().permissions().mode() & 0o777
    }

    /// R1126ac-PS-1200: until its bytes are written, the copy of a document
    /// is its owner's alone, private (0600) or shared (0664); only then does
    /// it get the document's permissions.
    #[test]
    fn a_temporary_copy_is_the_owners_alone_until_written() {
        let directory = tempfile::tempdir().unwrap();
        let document = directory.path().join("document.ketchup");
        fs::write(&document, b"before").unwrap();
        for shared in [0o600, 0o640, 0o664, 0o644] {
            fs::set_permissions(&document, fs::Permissions::from_mode(shared)).unwrap();
            let like = fs::metadata(&document).unwrap();
            let temporary = staged_file(directory.path(), Some(&like)).unwrap();
            assert_eq!(mode(temporary.as_file()) & 0o077, 0, "{shared:o}");
            give_permissions(temporary.as_file(), Some(&like)).unwrap();
            assert_eq!(mode(temporary.as_file()), shared, "{shared:o}");
        }
    }

    /// R1126ac P3: a save over a 4775 file made a new 4775 one; setuid,
    /// setgid and sticky are dropped (4775 -> 0775).
    #[test]
    fn a_copy_gets_no_setuid_setgid_or_sticky_bit() {
        let directory = tempfile::tempdir().unwrap();
        let document = directory.path().join("document.ketchup");
        fs::write(&document, b"before").unwrap();
        // Its owner may always set setuid; setgid and sticky only where the
        // system lets a user (a group not theirs, sticky on macOS).
        for special in [0o4775, 0o2775, 0o6755, 0o1775] {
            let set = fs::set_permissions(&document, fs::Permissions::from_mode(special));
            let like = fs::metadata(&document).unwrap();
            if special != 0o4775 && (set.is_err() || like.permissions().mode() & 0o7777 != special)
            {
                continue;
            }
            assert_eq!(like.permissions().mode() & 0o7777, special, "{special:o}");
            let temporary = staged_file(directory.path(), Some(&like)).unwrap();
            give_permissions(temporary.as_file(), Some(&like)).unwrap();
            let copied = temporary.as_file().metadata().unwrap().permissions().mode();
            assert_eq!(copied & 0o7777, special & 0o777, "{special:o}");
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    fn read_only(path: &Path) -> bool {
        fs::metadata(path).unwrap().permissions().readonly()
    }

    fn make_read_only(path: &Path, read_only: bool) {
        let mut permissions = fs::metadata(path).unwrap().permissions();
        permissions.set_readonly(read_only);
        fs::set_permissions(path, permissions).unwrap();
    }

    fn write(path: &Path, bytes: &[u8], like: &Path) -> Result<(), FilePersistenceError> {
        let like = fs::metadata(like).unwrap();
        write_staged(path, bytes, true, || Ok(()), |_| Ok(()), Some(&like))
    }

    /// R1126ac P3: the module comment said a save kept the replaced file's
    /// read-only attribute and ACL. A read-only document is not replaced: the
    /// save is refused and the document stays as it was, read-only.
    #[test]
    fn a_read_only_document_is_not_replaced() {
        let directory = tempfile::tempdir().unwrap();
        let document = directory.path().join("document.ketchup");
        fs::write(&document, b"before").unwrap();
        make_read_only(&document, true);
        let refused = write(&document, b"after", &document);
        let kept = fs::read(&document).unwrap();
        let still_read_only = read_only(&document);
        make_read_only(&document, false);
        assert!(
            matches!(refused, Err(FilePersistenceError::Io(_))),
            "{refused:?}"
        );
        assert_eq!(kept, b"before");
        assert!(still_read_only);
    }

    /// A copy written beside a read-only document (its `.recovery`) has the
    /// attributes of any new file: read-only, it would refuse the next save.
    #[test]
    fn a_copy_of_a_read_only_document_is_not_read_only() {
        let directory = tempfile::tempdir().unwrap();
        let document = directory.path().join("document.ketchup");
        let recovery = directory.path().join("document.ketchup.recovery");
        fs::write(&document, b"before").unwrap();
        make_read_only(&document, true);
        let written = write(&recovery, b"before", &document);
        make_read_only(&document, false);
        written.unwrap();
        assert_eq!(fs::read(&recovery).unwrap(), b"before");
        assert!(!read_only(&recovery));
        write(&recovery, b"again", &document).unwrap();
        assert_eq!(fs::read(&recovery).unwrap(), b"again");
    }
}
