//! The name comments are saved and shared under: the file name of the
//! package that is open. A package being read names them only once it has
//! opened, so a refused file never does, and the name is kept for the next
//! start, when the kept session shows that package again.

use ketchup_rejection::dropped::log;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

pub struct ModelName {
    /// Where the name is kept for the next start.
    file: PathBuf,
    opened: Option<String>,
    reading: Option<String>,
}

impl ModelName {
    /// The name the last start kept in `file`, if any.
    pub fn remembered(file: PathBuf) -> Self {
        let opened = match std::fs::read_to_string(&file) {
            Ok(name) => Some(name).filter(|name| !name.is_empty()),
            Err(error) => {
                if error.kind() != ErrorKind::NotFound {
                    log(format_args!("Reading {} failed: {error}", file.display()));
                }
                None
            }
        };
        Self {
            file,
            opened,
            reading: None,
        }
    }

    /// `package` is being read; it names the comments once [`Self::finished`]
    /// says it opened.
    pub fn reading(&mut self, package: &Path) {
        self.reading = package
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_owned);
    }

    /// The package being read opened, or was refused and the one open before
    /// stays open.
    pub fn finished(&mut self, opened: bool) {
        let Some(name) = self.reading.take() else {
            return;
        };
        if !opened {
            return;
        }
        if let Err(error) = std::fs::write(&self.file, &name) {
            log(format_args!(
                "Writing {} failed: {error}",
                self.file.display()
            ));
        }
        self.opened = Some(name);
    }

    pub fn get(&self) -> Option<&str> {
        self.opened.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_package_does_not_name_the_comments_now_or_after_a_new_start() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("model-name.txt");
        let mut name = ModelName::remembered(file.clone());
        assert_eq!(name.get(), None, "nothing opened yet");

        name.reading(&folder.path().join("kitchen.ketchup-view"));
        assert_eq!(name.get(), None, "still being read");
        name.finished(true);
        assert_eq!(name.get(), Some("kitchen.ketchup-view"));

        name.reading(&folder.path().join("Inbox").join("photo.ketchup-view"));
        name.finished(false);
        assert_eq!(
            name.get(),
            Some("kitchen.ketchup-view"),
            "the model still open"
        );
        assert_eq!(
            ModelName::remembered(file).get(),
            Some("kitchen.ketchup-view"),
            "the kept session shows the kitchen after a new start"
        );
    }
}
