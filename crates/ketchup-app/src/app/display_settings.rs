//! How the window looks, kept between starts in `display.txt` beside the
//! user's other settings: the color scheme. A value this window cannot read
//! is left at its default, and a key it does not know kept.

use crate::KetchupApp;
use crate::recent_files::user_settings::SettingsFile;
use crate::theme::ThemeKind;
use std::collections::BTreeMap;

const FILE_NAME: &str = "display.txt";
const THEME: &str = "theme";

/// The user's file of display choices, when the platform names a folder for it.
pub(crate) fn of_user() -> Option<SettingsFile> {
    SettingsFile::of_user_named(FILE_NAME)
}

/// The stable name of a color scheme, e.g. "paper".
fn theme_name(theme: ThemeKind) -> &'static str {
    theme.label_key().trim_start_matches("theme-")
}

impl KetchupApp {
    /// Each key of the display choices and its value as kept.
    fn display_keyed(&self) -> [(&'static str, String); 1] {
        [(THEME, theme_name(self.window.theme).to_owned())]
    }

    /// Takes the display choices kept in `file` and keeps them there from now on.
    pub(crate) fn keep_display_settings_in(&mut self, file: SettingsFile) {
        if let Some(theme) = file.values(THEME).pop().and_then(|kept| {
            ThemeKind::ALL
                .into_iter()
                .find(|theme| theme_name(*theme) == kept.trim())
        }) {
            self.window.theme = theme;
        }
        self.window.display_saving.kept = self.display_keyed().to_vec();
        self.window.display_settings = Some(file);
    }

    /// Keep the display choices for the next start, on a worker.
    pub(super) fn remember_display_settings(&mut self) {
        let keyed = self.display_keyed();
        self.window.display_saving.keep(
            self.window.display_settings.as_ref(),
            &keyed,
            self.file.activity.context.clone(),
        );
    }

    /// Once the worker keeping the display choices is done, tells the digest
    /// when they could not be kept, and keeps them again if they changed.
    pub(super) fn poll_display_saving(&mut self) {
        if let Some(done) = self.window.display_saving.done(false) {
            self.display_kept(done);
        }
    }

    fn display_kept(&mut self, (saved, again): (std::io::Result<()>, bool)) {
        if let Err(error) = saved {
            self.digest = self.catalog.format(
                "digest-display-not-remembered",
                &BTreeMap::from([("error", error.to_string())]),
            );
        }
        if again {
            self.remember_display_settings();
        }
    }

    /// Waits for the worker keeping the display choices, and for the one
    /// keeping them again after it.
    #[cfg(test)]
    pub(crate) fn display_saved(&mut self) {
        while let Some(done) = self.window.display_saving.done(true) {
            self.display_kept(done);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Peťo Brieda 2026-12-08, point 2: the color scheme went back to
    /// Graphite at each start.
    #[test]
    fn the_color_scheme_is_kept_for_the_next_start() {
        let folder = tempfile::tempdir().unwrap();
        let file = SettingsFile::at(folder.path().join(FILE_NAME));
        let mut first = KetchupApp::new();
        first.keep_display_settings_in(file.clone());
        assert_eq!(first.theme(), ThemeKind::Graphite);
        first.set_theme(ThemeKind::Blueprint);
        first.display_saved();
        assert_eq!(file.values(THEME), ["blueprint"]);

        let mut second = KetchupApp::new();
        second.keep_display_settings_in(file.clone());
        assert_eq!(second.theme(), ThemeKind::Blueprint);

        std::fs::write(folder.path().join(FILE_NAME), "theme=neon\nfuture=1\n").unwrap();
        let mut third = KetchupApp::new();
        third.keep_display_settings_in(file.clone());
        assert_eq!(third.theme(), ThemeKind::Graphite, "unread is the default");
        third.set_theme(ThemeKind::Paper);
        third.display_saved();
        assert_eq!(file.values(THEME), ["paper"]);
        assert_eq!(
            file.values("future"),
            ["1"],
            "a key it does not know is kept"
        );
    }

    #[test]
    fn a_color_scheme_not_kept_is_told() {
        let mut app = KetchupApp::new();
        app.window.display_saving.worker = Some(std::thread::spawn(|| {
            Err(std::io::Error::other("the disk is full"))
        }));
        app.display_saved();
        assert!(app.digest.contains("the disk is full"), "{}", app.digest);
    }
}
