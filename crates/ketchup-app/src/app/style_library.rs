//! The user's style library (Peťo 2026-12-08, bod 8 a 11): a linetype given from the
//! Linetype window, read from a `.LIN` file or made there, is kept in `styles.txt` beside
//! the user's other settings and offered in the Linetype menus of every document from then
//! on. Given from the library, it is defined in the drawing too, so the document and the
//! DWG/DXF written from it carry it to another computer.
//!
//! One `linetype=NAME;A,dash,gap,...;description` line each, the pattern as a `.LIN` file
//! writes it. A line this window cannot read is kept as it is, and one another window
//! added meanwhile is not lost.

use crate::KetchupApp;
use crate::recent_files::user_settings::SettingsFile;
use ketchup_model::underlay::linetypes::{
    BY_LAYER, CONTINUOUS, Linetype, parse_lin, standard_linetypes,
};
use std::collections::{BTreeMap, BTreeSet};

const FILE_NAME: &str = "styles.txt";
const LINETYPE: &str = "linetype";

/// The linetypes of the library and where they are kept.
#[derive(Default)]
pub(crate) struct StyleLibrary {
    pub(crate) linetypes: Vec<(String, Linetype)>,
    /// `None` keeps them for this window only.
    pub(crate) file: Option<SettingsFile>,
    /// Those removed in this window, so a save does not keep them from the file.
    forgotten: BTreeSet<String>,
    worker: Option<std::thread::JoinHandle<std::io::Result<()>>>,
    /// The library changed while the worker kept it, so it is kept again after.
    again: bool,
}

/// The user's style library file, when the platform names a folder for it.
pub(crate) fn of_user() -> Option<SettingsFile> {
    SettingsFile::of_user_named(FILE_NAME)
}

/// The name a `linetype=` value keeps, upper case.
fn name_of(value: &str) -> String {
    value
        .split_once(';')
        .map_or(value, |(name, _)| name)
        .trim()
        .to_ascii_uppercase()
}

fn linetype_value(name: &str, linetype: &Linetype) -> String {
    let pattern = (linetype.pattern.iter())
        .map(f64::to_string)
        .collect::<Vec<_>>()
        .join(",");
    format!("{name};A,{pattern};{}", linetype.description)
}

/// The linetype a `linetype=` value keeps; `None`, logged, for one a drawing cannot hold.
fn read_linetype(value: &str) -> Option<(String, Linetype)> {
    let (name, rest) = value.split_once(';').unwrap_or((value, ""));
    let (pattern, description) = rest.split_once(';').unwrap_or((rest, ""));
    match parse_lin(&format!("*{name},{description}\n{pattern}")) {
        Ok(file) => file.linetypes.into_iter().next(),
        Err(error) => {
            ketchup_rejection::log!("linetype {name} of the style library is left out: {error}");
            None
        }
    }
}

/// Whether linetype `name` is one every document offers without the library.
fn is_built_in(name: &str) -> bool {
    name == BY_LAYER
        || name == CONTINUOUS
        || standard_linetypes()
            .iter()
            .any(|(standard, _)| *standard == name)
}

impl KetchupApp {
    /// Takes the linetypes kept in `file` and keeps the library there from now on.
    pub(crate) fn keep_style_library_in(&mut self, file: SettingsFile) {
        let library = &mut self.window.styles;
        library.linetypes.clear();
        for (name, linetype) in file
            .values(LINETYPE)
            .iter()
            .filter_map(|v| read_linetype(v))
        {
            if !is_built_in(&name) && !library.linetypes.iter().any(|(known, _)| *known == name) {
                library.linetypes.push((name, linetype));
            }
        }
        library.file = Some(file);
    }

    /// Keeps linetype `name` defined by `linetype` in the library, for every document; a
    /// built-in one is not kept.
    pub(crate) fn keep_linetype_in_library(&mut self, name: &str, linetype: &Linetype) {
        if is_built_in(name) {
            return;
        }
        let library = &mut self.window.styles;
        match library
            .linetypes
            .iter_mut()
            .find(|(known, _)| known == name)
        {
            Some((_, known)) if known == linetype => return,
            Some((_, known)) => *known = linetype.clone(),
            None => library.linetypes.push((name.to_owned(), linetype.clone())),
        }
        library.forgotten.remove(name);
        self.save_style_library();
    }

    /// Removes linetype `name` from the library; documents that use it keep it.
    pub(crate) fn forget_library_linetype(&mut self, name: &str) {
        let library = &mut self.window.styles;
        library.linetypes.retain(|(known, _)| known != name);
        library.forgotten.insert(name.to_owned());
        self.save_style_library();
    }

    /// Keeps the library in its file on a worker, as the file's lock may be waited for.
    fn save_style_library(&mut self) {
        let library = &mut self.window.styles;
        if library.worker.is_some() {
            library.again = true;
            return;
        }
        let Some(file) = library.file.clone() else {
            return;
        };
        let kept = library.linetypes.clone();
        let forgotten = library.forgotten.clone();
        let context = self.file.activity.context.clone();
        library.worker = Some(std::thread::spawn(move || {
            let saved = file.update(LINETYPE, |before| {
                let mut values = (before.into_iter())
                    .filter(|value| {
                        let name = name_of(value);
                        !forgotten.contains(&name) && !kept.iter().any(|(known, _)| *known == name)
                    })
                    .collect::<Vec<_>>();
                values.extend(
                    kept.iter()
                        .map(|(name, linetype)| linetype_value(name, linetype)),
                );
                values
            });
            if let Some(context) = context {
                context.request_repaint();
            }
            saved
        }));
    }

    /// Once the worker keeping the library is done, or waiting for it when `wait`, tells
    /// the digest when it was not kept, and keeps it again if it changed meanwhile.
    pub(super) fn poll_style_library_saving(&mut self, wait: bool) {
        loop {
            let library = &mut self.window.styles;
            let finished =
                (library.worker.as_ref()).is_some_and(|worker| wait || worker.is_finished());
            if !finished {
                return;
            }
            let Some(worker) = library.worker.take() else {
                return;
            };
            let saved = worker
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
            let again = std::mem::take(&mut library.again);
            if let Err(error) = saved {
                self.digest = self.catalog.format(
                    "digest-style-library-not-kept",
                    &BTreeMap::from([("error", error.to_string())]),
                );
            }
            if !again {
                return;
            }
            self.save_style_library();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plot() -> Linetype {
        Linetype {
            description: "Plot; own".to_owned(),
            pattern: vec![10.0, -5.0, 0.0, -5.0],
        }
    }

    #[test]
    fn a_linetype_kept_in_the_library_is_offered_at_the_next_start() {
        let folder = tempfile::tempdir().unwrap();
        let file = SettingsFile::at(folder.path().join(FILE_NAME));
        std::fs::write(
            folder.path().join(FILE_NAME),
            "linetype=FENCE;A,x;Not a number\nfuture=1\n",
        )
        .unwrap();
        let mut first = KetchupApp::new();
        first.keep_style_library_in(file.clone());
        assert!(
            first.window.styles.linetypes.is_empty(),
            "unread is left out"
        );
        first.keep_linetype_in_library("PLOT", &plot());
        first.keep_linetype_in_library("DASHED", &plot());
        first.poll_style_library_saving(true);
        assert_eq!(
            file.values(LINETYPE),
            ["FENCE;A,x;Not a number", "PLOT;A,10,-5,0,-5;Plot; own"],
            "an unread line is kept; a built-in linetype is not"
        );
        assert_eq!(file.values("future"), ["1"]);

        let mut second = KetchupApp::new();
        second.keep_style_library_in(file.clone());
        assert_eq!(
            second.window.styles.linetypes,
            vec![("PLOT".to_owned(), plot())]
        );

        // Another window adds one meanwhile; this one's removal keeps it.
        let mut other = KetchupApp::new();
        other.keep_style_library_in(file.clone());
        other.keep_linetype_in_library("HEDGE", &plot());
        other.poll_style_library_saving(true);
        second.forget_library_linetype("PLOT");
        second.poll_style_library_saving(true);
        assert_eq!(
            file.values(LINETYPE),
            ["FENCE;A,x;Not a number", "HEDGE;A,10,-5,0,-5;Plot; own"]
        );
    }

    #[test]
    fn a_library_not_kept_is_told() {
        let folder = tempfile::tempdir().unwrap();
        // A folder where the file should be cannot be read or written.
        std::fs::create_dir(folder.path().join(FILE_NAME)).unwrap();
        let mut app = KetchupApp::new();
        app.window.styles.file = Some(SettingsFile::at(folder.path().join(FILE_NAME)));
        app.keep_linetype_in_library("PLOT", &plot());
        app.poll_style_library_saving(true);
        assert!(app.digest.contains("style library"), "{}", app.digest);
        assert_eq!(app.window.styles.linetypes.len(), 1, "kept for this window");
    }
}
