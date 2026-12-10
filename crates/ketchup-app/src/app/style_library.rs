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
use ketchup_model::underlay::hatch_pattern::{HatchPattern, parse_pat, standard_patterns};
use ketchup_model::underlay::linetypes::{
    BY_LAYER, CONTINUOUS, Linetype, parse_lin, standard_linetypes,
};
use std::collections::{BTreeMap, BTreeSet};

const FILE_NAME: &str = "styles.txt";
const LINETYPE: &str = "linetype";
const HATCH: &str = "hatch";

/// The linetypes of the library and where they are kept.
#[derive(Default)]
pub(crate) struct StyleLibrary {
    pub(crate) linetypes: Vec<(String, Linetype)>,
    /// Hatch patterns read from a `.PAT` file, offered on every Hatch card.
    pub(crate) hatch_patterns: Vec<HatchPattern>,
    /// What the Hatch tool draws in: as last applied on a Hatch card, else ANSI31.
    pub(crate) hatch_style: Option<crate::app::underlay_hatch_card::HatchStyle>,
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

/// A `hatch=` value: `NAME;description;line|line|...`, each line as a `.PAT` file writes
/// it. A `|` of the description, which would part its lines, is kept as `/`.
fn hatch_value(pattern: &HatchPattern) -> String {
    format!(
        "{};{};{}",
        pattern.name,
        pattern.description.replace('|', "/"),
        pattern.pat_lines().join("|")
    )
}

/// The hatch pattern a `hatch=` value keeps; `None`, logged, for one Kečup cannot draw.
fn read_hatch(value: &str) -> Option<HatchPattern> {
    let (head, lines) = value.rsplit_once(';').unwrap_or((value, ""));
    let (name, description) = head.split_once(';').unwrap_or((head, ""));
    let text = format!("*{name},{description}\n{}\n", lines.replace('|', "\n"));
    match parse_pat(&text) {
        Ok(mut patterns) => Some(patterns.remove(0)),
        Err(error) => {
            ketchup_rejection::log!(
                "hatch pattern {name} of the style library is left out: {error}"
            );
            None
        }
    }
}

/// Whether hatch pattern `name` is one every document offers without the library.
pub(super) fn is_built_in_hatch(name: &str) -> bool {
    standard_patterns().iter().any(|known| known.name == name)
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
        library.hatch_patterns.clear();
        for pattern in file.values(HATCH).iter().filter_map(|v| read_hatch(v)) {
            if !is_built_in_hatch(&pattern.name)
                && !(library.hatch_patterns.iter()).any(|known| known.name == pattern.name)
            {
                library.hatch_patterns.push(pattern);
            }
        }
        library.file = Some(file);
    }

    /// Keeps `patterns`, read from a `.PAT` file, in the library for every document; one
    /// of a name already kept replaces it, a built-in one is not kept.
    pub(crate) fn keep_hatch_patterns_in_library(&mut self, patterns: &[HatchPattern]) {
        let library = &mut self.window.styles;
        let mut changed = false;
        for pattern in patterns {
            if is_built_in_hatch(&pattern.name) {
                continue;
            }
            match (library.hatch_patterns.iter_mut()).find(|known| known.name == pattern.name) {
                Some(known) if known == pattern => continue,
                Some(known) => *known = pattern.clone(),
                None => library.hatch_patterns.push(pattern.clone()),
            }
            changed = true;
        }
        if changed {
            self.save_style_library();
        }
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
        let hatches = library.hatch_patterns.clone();
        let forgotten = library.forgotten.clone();
        let context = self.file.activity.context.clone();
        library.worker = Some(std::thread::spawn(move || {
            let saved = file.update(HATCH, |before| {
                let mut values = (before.into_iter())
                    .filter(|value| {
                        let name = name_of(value);
                        !hatches.iter().any(|known| known.name == name)
                    })
                    .collect::<Vec<_>>();
                values.extend(hatches.iter().map(hatch_value));
                values
            });
            let saved = saved.and_then(|()| {
                file.update(LINETYPE, |before| {
                    let mut values = (before.into_iter())
                        .filter(|value| {
                            let name = name_of(value);
                            !forgotten.contains(&name)
                                && !kept.iter().any(|(known, _)| *known == name)
                        })
                        .collect::<Vec<_>>();
                    values.extend(
                        kept.iter()
                            .map(|(name, linetype)| linetype_value(name, linetype)),
                    );
                    values
                })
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
    fn a_hatch_pattern_kept_in_the_library_is_offered_at_the_next_start() {
        let folder = tempfile::tempdir().unwrap();
        let file = SettingsFile::at(folder.path().join(FILE_NAME));
        let read = parse_pat(
            "*CSN_BETON, Beton | CSN\n45, 0,0, 0,4, 3,-1.5\n135, 1,0, 2,4, 0,-2.5\n\
             *ANSI31, again\n0, 0,0, 0,1\n",
        )
        .unwrap();
        let mut first = KetchupApp::new();
        first.keep_style_library_in(file.clone());
        first.keep_linetype_in_library("PLOT", &plot());
        first.keep_hatch_patterns_in_library(&read);
        first.poll_style_library_saving(true);
        assert_eq!(file.values(HATCH).len(), 1, "a built-in one is not kept");
        assert_eq!(file.values(LINETYPE).len(), 1, "linetypes are kept beside");

        let mut second = KetchupApp::new();
        second.keep_style_library_in(file);
        let kept = &second.window.styles.hatch_patterns;
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].name, "CSN_BETON");
        assert_eq!(kept[0].description, "Beton / CSN");
        assert_eq!(kept[0].lines.len(), 2);
        assert_eq!(kept[0].lines[0].dashes_mm, [3.0, -1.5]);
        for (kept, read) in kept[0].lines.iter().zip(&read[0].lines) {
            for axis in 0..2 {
                assert!((kept.offset_mm[axis] - read.offset_mm[axis]).abs() < 1e-9);
            }
        }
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
