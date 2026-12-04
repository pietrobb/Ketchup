//! What a document path must be to be read or replaced: a regular file
//! (R1202ac §4), and the identity of one read within a size bound.
use std::fs;
use std::io::{self, Read};
use std::path::Path;

use super::{FileIdentity, FilePersistenceError};

/// Refuses a document path, or the file a link at it points to, that is no
/// regular file: a FIFO, which a read waits on for ever, a socket, which a
/// save replaced by a file, a device or a directory (R1202ac §4).
pub(super) fn require(path: &Path) -> Result<(), FilePersistenceError> {
    if fs::metadata(path).is_ok_and(|metadata| !metadata.is_file()) {
        return Err(FilePersistenceError::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "{} is not a regular file (a pipe, socket, device or folder); save to a file",
                path.display()
            ),
        )));
    }
    Ok(())
}

/// The identity of the regular file at `path` of at most `maximum_bytes`, or
/// `None` when it is missing, larger or no regular file.
pub(super) fn bounded_identity(
    path: &Path,
    maximum_bytes: u64,
) -> io::Result<Option<FileIdentity>> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if !metadata.file_type().is_file() || metadata.len() > maximum_bytes {
        return Ok(None);
    }
    let file = fs::File::open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.len() > maximum_bytes {
        return Ok(None);
    }
    let mut bytes = Vec::with_capacity(usize::try_from(metadata.len()).unwrap_or(0));
    file.take(maximum_bytes.saturating_add(1))
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > maximum_bytes {
        return Ok(None);
    }
    Ok(Some(FileIdentity::from_bytes(&bytes)))
}
