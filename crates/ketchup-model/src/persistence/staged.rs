//! A file written whole beside where it goes and moved there, keeping the
//! permissions of the file it replaces and the symbolic links to it (review
//! 2026-11-22 R1122ac-PS-1101: a document with 0664 became 0600, the
//! temporary file's, its `.recovery` too, and a save through a link made the
//! link a plain file and left the file it pointed to as it was).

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
/// conflict. The file has the permissions of `like`, else those a new file gets.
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

/// Gives the written temporary `file` the group and permissions of `like`. A
/// group it cannot take (the user is not in it) leaves the file in the user's
/// own group, which must not read what only the document's group could.
#[cfg(unix)]
fn give_permissions(file: &fs::File, like: Option<&fs::Metadata>) -> io::Result<()> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt, fchown};
    let Some(like) = like else {
        return Ok(());
    };
    let mut mode = like.permissions().mode();
    if file.metadata()?.gid() != like.gid() && fchown(file, None, Some(like.gid())).is_err() {
        mode &= !0o070;
    }
    file.set_permissions(fs::Permissions::from_mode(mode))
}

/// A temporary file in `parent`; its attributes here are those of any new file.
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
}
