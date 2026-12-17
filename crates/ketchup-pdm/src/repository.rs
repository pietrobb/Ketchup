//! Writing into the release repository without following a folder that was
//! swapped for a link after it was checked (review 2026-11-26 R1126ac P3 PDM).
//!
//! Every folder from the repository down is opened once without following
//! links and kept open while the file is written. On Windows the open folders
//! cannot be renamed or deleted, so their paths stay theirs; on Unix the file
//! is created and linked through the open folders, never through a path.

use std::ffi::OsStr;
use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};

use crate::local::{LocalPdmError, STOP_CHUNK_BYTES, Stop, check};

/// A repository folder held open from the repository down.
pub(crate) struct RepositoryFolder {
    path: PathBuf,
    #[cfg(windows)]
    _held: Vec<fs::File>,
    #[cfg(unix)]
    repository: PathBuf,
    #[cfg(unix)]
    fd: rustix::fd::OwnedFd,
}

pub(crate) enum Placed {
    Written,
    AlreadyExists,
}

impl RepositoryFolder {
    pub(crate) fn open(
        repository: &Path,
        folder: &Path,
        create: bool,
    ) -> Result<Self, LocalPdmError> {
        let mut relative = folder.components();
        for expected in repository.components() {
            if relative.next() != Some(expected) {
                return Err(LocalPdmError::InvalidRepositoryPath);
            }
        }
        let mut names = Vec::new();
        for component in relative {
            let Component::Normal(name) = component else {
                return Err(LocalPdmError::InvalidRepositoryPath);
            };
            names.push(name);
        }
        if create {
            fs::create_dir_all(repository)?;
        }
        Self::open_names(repository, &names, create)
    }

    /// Writes `bytes` under a fresh name in this folder. They get `name` in
    /// `target` only through [`Staged::place`]; dropped before that, or
    /// stopped while writing, the file is removed.
    pub(crate) fn stage(
        self,
        bytes: &[u8],
        target: RepositoryFolder,
        name: &OsStr,
        stop: Stop<'_>,
    ) -> Result<Staged, LocalPdmError> {
        self.stage_on_platform(bytes, target, name, stop)
    }
}

fn write_until(file: &mut fs::File, bytes: &[u8], stop: Stop<'_>) -> Result<(), LocalPdmError> {
    for chunk in bytes.chunks(STOP_CHUNK_BYTES) {
        check(stop)?;
        file.write_all(chunk)?;
    }
    file.sync_all()?;
    Ok(())
}

/// Bytes written under a fresh name, waiting for the name they are for.
#[cfg(windows)]
pub(crate) struct Staged {
    temporary: tempfile::NamedTempFile,
    target: RepositoryFolder,
    name: std::ffi::OsString,
    _staging: RepositoryFolder,
}

#[cfg(windows)]
impl Staged {
    /// Gives the bytes their name unless a file there already has it.
    pub(crate) fn place(self) -> Result<Placed, LocalPdmError> {
        before_placing(&self.target.path);
        match self
            .temporary
            .persist_noclobber(self.target.path.join(&self.name))
        {
            Ok(_) => Ok(Placed::Written),
            Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
                Ok(Placed::AlreadyExists)
            }
            Err(error) => Err(LocalPdmError::Io(error.error)),
        }
    }
}

#[cfg(windows)]
impl RepositoryFolder {
    fn open_names(
        repository: &Path,
        names: &[&OsStr],
        create: bool,
    ) -> Result<Self, LocalPdmError> {
        let mut path = repository.to_path_buf();
        let mut held = vec![hold_folder(&path)?];
        for name in names {
            path.push(name);
            if create {
                match fs::create_dir(&path) {
                    Ok(()) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(error) => return Err(LocalPdmError::Io(error)),
                }
            }
            held.push(hold_folder(&path)?);
        }
        Ok(Self { path, _held: held })
    }

    fn stage_on_platform(
        self,
        bytes: &[u8],
        target: RepositoryFolder,
        name: &OsStr,
        stop: Stop<'_>,
    ) -> Result<Staged, LocalPdmError> {
        let mut temporary = tempfile::NamedTempFile::new_in(&self.path)?;
        write_until(temporary.as_file_mut(), bytes, stop)?;
        Ok(Staged {
            temporary,
            target,
            name: name.to_owned(),
            _staging: self,
        })
    }
}

/// Opens a folder itself, not what a link there points to, and keeps others
/// from renaming or deleting it while the handle is open.
#[cfg(windows)]
fn hold_folder(path: &Path) -> Result<fs::File, LocalPdmError> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    const FILE_SHARE_READ: u32 = 0x1;
    const FILE_SHARE_WRITE: u32 = 0x2;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;
    let folder = fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let metadata = folder.metadata()?;
    if !metadata.is_dir() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(LocalPdmError::InvalidRepositoryPath);
    }
    Ok(folder)
}

#[cfg(unix)]
impl RepositoryFolder {
    fn open_names(
        repository: &Path,
        names: &[&OsStr],
        create: bool,
    ) -> Result<Self, LocalPdmError> {
        use rustix::fs::{Mode, OFlags};
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let mut path = repository.to_path_buf();
        let mut fd = rustix::fs::open(repository, flags, Mode::empty()).map_err(folder_error)?;
        for name in names {
            path.push(name);
            if create {
                match rustix::fs::mkdirat(&fd, *name, Mode::RWXU | Mode::RWXG | Mode::RWXO) {
                    Ok(()) | Err(rustix::io::Errno::EXIST) => {}
                    Err(error) => return Err(LocalPdmError::Io(error.into())),
                }
            }
            fd = rustix::fs::openat(&fd, *name, flags, Mode::empty()).map_err(folder_error)?;
        }
        Ok(Self {
            path,
            repository: repository.to_path_buf(),
            fd,
        })
    }

    fn stage_on_platform(
        self,
        bytes: &[u8],
        target: RepositoryFolder,
        name: &OsStr,
        stop: Stop<'_>,
    ) -> Result<Staged, LocalPdmError> {
        let (temporary, fd) = self.create_temporary()?;
        // From here an error drops `staged`, which removes the file.
        let staged = Staged {
            staging: self,
            target,
            name: name.to_owned(),
            temporary,
            removed: false,
        };
        write_until(&mut fs::File::from(fd), bytes, stop)?;
        Ok(staged)
    }

    /// A fresh file in this folder: its name and an open handle to write it.
    fn create_temporary(&self) -> Result<(std::ffi::OsString, rustix::fd::OwnedFd), LocalPdmError> {
        use rustix::fs::{Mode, OFlags};
        let flags =
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());
        for attempt in 0..64_u32 {
            let name = std::ffi::OsString::from(format!(
                ".ketchup-{}-{stamp}-{attempt}.tmp",
                std::process::id()
            ));
            match rustix::fs::openat(&self.fd, &name, flags, Mode::RUSR | Mode::WUSR) {
                Ok(fd) => return Ok((name, fd)),
                Err(rustix::io::Errno::EXIST) => {}
                Err(error) => return Err(LocalPdmError::Io(error.into())),
            }
        }
        Err(LocalPdmError::Io(std::io::Error::from(
            std::io::ErrorKind::AlreadyExists,
        )))
    }

    /// A folder swapped out while it was held got the file; the repository did
    /// not, so the write is refused.
    fn check_still_in_place(&self) -> Result<(), LocalPdmError> {
        let again = Self::open(&self.repository, &self.path, false)?;
        let held = rustix::fs::fstat(&self.fd).map_err(std::io::Error::from)?;
        let named = rustix::fs::fstat(&again.fd).map_err(std::io::Error::from)?;
        if held.st_dev != named.st_dev || held.st_ino != named.st_ino {
            return Err(LocalPdmError::InvalidRepositoryPath);
        }
        Ok(())
    }
}

#[cfg(unix)]
fn folder_error(error: rustix::io::Errno) -> LocalPdmError {
    if error == rustix::io::Errno::LOOP || error == rustix::io::Errno::NOTDIR {
        LocalPdmError::InvalidRepositoryPath
    } else {
        LocalPdmError::Io(error.into())
    }
}

/// Bytes written under a fresh name in a held folder, waiting for the name
/// they are for; removed again if the release stops first.
#[cfg(unix)]
pub(crate) struct Staged {
    staging: RepositoryFolder,
    target: RepositoryFolder,
    name: std::ffi::OsString,
    temporary: std::ffi::OsString,
    removed: bool,
}

#[cfg(unix)]
impl Staged {
    /// Gives the bytes their name unless a file there already has it.
    pub(crate) fn place(mut self) -> Result<Placed, LocalPdmError> {
        before_placing(&self.target.path);
        let linked = rustix::fs::linkat(
            &self.staging.fd,
            &self.temporary,
            &self.target.fd,
            &self.name,
            rustix::fs::AtFlags::empty(),
        );
        self.removed = true;
        rustix::fs::unlinkat(
            &self.staging.fd,
            &self.temporary,
            rustix::fs::AtFlags::empty(),
        )
        .map_err(|error| LocalPdmError::Io(error.into()))?;
        match linked {
            Ok(()) => {
                self.target.check_still_in_place()?;
                Ok(Placed::Written)
            }
            Err(rustix::io::Errno::EXIST) => Ok(Placed::AlreadyExists),
            Err(error) => Err(LocalPdmError::Io(error.into())),
        }
    }
}

#[cfg(unix)]
impl Drop for Staged {
    fn drop(&mut self) {
        if !self.removed {
            // The release has already failed or was cancelled, and that is
            // what is returned.
            ketchup_rejection::dropped(
                rustix::fs::unlinkat(
                    &self.staging.fd,
                    &self.temporary,
                    rustix::fs::AtFlags::empty(),
                ),
                ketchup_rejection::Reason::ReportedElsewhere,
            );
        }
    }
}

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
