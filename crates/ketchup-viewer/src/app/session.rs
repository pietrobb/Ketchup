//! What a phone keeps of the Viewer so that it opens as it was after the
//! system ended the process in the background: the opened package, its
//! comments, and whether they were saved. The package is written once when it
//! is opened, on a thread of its own so a large one does not hold up the
//! screen (VW-10); a comment edit writes only the small comments file. The
//! comment being written is kept in a file of its own as it changes.

use super::{Prepared, ViewerApp};
use crate::model::Model;
use crate::review::{Draft, Review};
use ketchup_rejection::{Reason, dropped};
use ketchup_rejection::{Rejection, RejectionPhase};
use ketchup_view_format::PackageExport as _;
use ketchup_view_format::{
    Arrow, Comment, CommentView, Comments, InstancePath, MAX_COMMENTS_BYTES,
};
use serde::{Deserialize, Serialize};
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;

/// The opened package, as exported.
const PACKAGE: &str = "session.ketchup-view";
/// Every comment on it.
const COMMENTS: &str = "session.ketchup-comments";
/// Present while the comments in the session are not saved to a file.
const UNSAVED: &str = "session.unsaved";
/// The comment being written, while closing it would lose something.
const DRAFT: &str = "session.draft";

/// The opened package and its comments as they are now; another package, any
/// edit or a save gives another mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionMark {
    package: [u8; 32],
    revision: u64,
    unsaved: bool,
}

impl ViewerApp {
    /// `None` while nothing is open.
    pub fn session_mark(&self) -> Option<SessionMark> {
        let model = self.model.as_ref()?;
        let review = self.review.as_ref()?;
        Some(SessionMark {
            package: model.export().payload_digest().ok()?,
            revision: review.revision(),
            unsaved: review.unsaved(),
        })
    }

    /// Open the session kept in `dir`, if there is one; comments that were
    /// unsaved stay unsaved, so leaving them still warns.
    pub fn restore_session(&mut self, dir: &Path) -> Result<Option<SessionMark>, Rejection> {
        match KeptSession::read(dir)? {
            Some(kept) => self.show_session(kept),
            None => Ok(None),
        }
    }

    /// The session kept in `dir` did not open: with unsaved comments it is
    /// held, the Viewer says so, and only a package opened after the warning
    /// lets the [`SessionKeeper`] replace it.
    pub(super) fn hold_unopened_session(&mut self, dir: &Path) {
        if dir.join(UNSAVED).exists() {
            self.unopened_session = Some(false);
            self.error = Some(super::unopened_session_error());
        }
    }

    pub(super) fn show_session(
        &mut self,
        kept: KeptSession,
    ) -> Result<Option<SessionMark>, Rejection> {
        self.show_prepared(kept.package)?;
        if let Some(review) = kept.comments {
            self.review = Some(review);
        }
        if let Some(review) = &mut self.review {
            if kept.unsaved {
                review.still_unsaved();
            }
            match kept.draft {
                Ok(draft) => review.draft = draft.map(|draft| draft.into_draft(review)),
                // The model and comments open; the banner says what is missing.
                Err(error) => self.error = Some(error),
            }
        }
        Ok(self.session_mark())
    }
}

/// The session kept in a directory, read and checked; it needs no window,
/// so a large package can be read on another thread.
pub(super) struct KeptSession {
    package: Prepared,
    /// The comments kept beside the package, when they open on it.
    comments: Option<Review>,
    /// They, or the comments in the package, are not saved to a file.
    unsaved: bool,
    /// The comment that was being written on this package.
    draft: Result<Option<KeptDraft>, Rejection>,
}

impl KeptSession {
    pub(super) fn read(dir: &Path) -> Result<Option<Self>, Rejection> {
        let path = dir.join(PACKAGE);
        if !path.exists() {
            return Ok(None);
        }
        let file = std::fs::File::open(&path).map_err(|error| session_error(&path, error))?;
        let package = Prepared::read(std::io::BufReader::new(file))?;
        // A session kept before the comments had a file of their own carries
        // them in the package. Comments that do not open on it (kept beside
        // another package, or cut short) count as none: the package still
        // opens, and the unsaved marker, which is theirs, stays with them
        // (review 2026-10-17 VW-12).
        let path = dir.join(COMMENTS);
        let kept = path.exists().then(|| read_kept(&path, &package.model));
        let unsaved = kept.as_ref().is_none_or(Option::is_some) && dir.join(UNSAVED).exists();
        let draft = KeptDraft::read(&dir.join(DRAFT), &package.model);
        Ok(Some(Self {
            package,
            comments: kept.flatten(),
            unsaved,
            draft,
        }))
    }
}

/// A package being written to the session.
struct Writing {
    mark: SessionMark,
    handle: JoinHandle<Result<(), Rejection>>,
}

/// Keeps the opened package and its comments in a directory, the app's
/// private storage, as they change.
pub struct SessionKeeper {
    dir: PathBuf,
    /// The package kept in `dir`; comments are kept only beside it.
    package: Option<[u8; 32]>,
    /// The comments kept beside it, as their revision and whether unsaved.
    comments: Option<(u64, bool)>,
    writing: Option<Writing>,
    /// What keeping failed for: not tried again every frame, but at the next
    /// change (review 2026-10-15 N-11).
    failed: Option<SessionMark>,
    /// The comment being written as last kept (`Some(None)`: none kept);
    /// `None` until known.
    draft: Option<Option<KeptDraft>>,
}

impl SessionKeeper {
    /// Keeps the session in `dir`, which holds what `restored` names.
    pub fn new(dir: PathBuf, restored: Option<SessionMark>) -> Self {
        Self {
            dir,
            package: restored.map(|mark| mark.package),
            comments: restored.map(|mark| (mark.revision, mark.unsaved)),
            writing: None,
            failed: None,
            draft: None,
        }
    }

    /// Whether a package is being written; the caller keeps calling
    /// [`Self::keep`] until it is on disk, which tells whether it got there.
    pub fn writing(&self) -> bool {
        self.writing.is_some()
    }

    /// Keeps what changed in `app` since the last call. Another package first
    /// drops the kept comments, so a process ended halfway never pairs them
    /// with it, and is then written on a thread of its own. Its comments are
    /// written at once beside it and with every edit while it is written, not
    /// after it, so a process ended meanwhile loses none of them: they name
    /// their package and open only on it (review 2026-10-17 D-7). The unsaved
    /// marker is written before the comments and removed after them, so
    /// unsaved comments never show as saved. A failed comments write keeps the
    /// package, so the next edit writes only the comments again. Nothing is
    /// kept while the last session's unsaved comments did not open.
    ///
    /// A package whose write a process end cut short is still named by the
    /// comments kept beside it; opened again, it gets them back instead of
    /// dropping them, unless something was already changed on it (review
    /// 2026-10-17 VW-12).
    pub fn keep(&mut self, app: &mut ViewerApp) -> Result<(), Rejection> {
        // Unsaved comments of a session that did not open stay as they are
        // until the customer decides (review 2026-10-21 VW-18).
        if app.unopened_session.is_some() {
            return Ok(());
        }
        if let Some(writing) = self.writing.take_if(|writing| writing.handle.is_finished()) {
            self.finish(writing)?;
        }
        let reunited = self.writing.is_none() && self.reunite(app);
        let (Some(mark), Some(model), Some(review)) = (app.session_mark(), &app.model, &app.review)
        else {
            return Ok(());
        };
        if self.failed == Some(mark) {
            return Ok(());
        }
        self.failed = None;
        let kept = self.write(mark, model, review, reunited);
        if kept.is_err() {
            self.failed = Some(mark);
        }
        kept?;
        self.keep_draft(&mark.package, review)
    }

    /// Joins the package writer: kept as written, or failed until it changes.
    fn finish(&mut self, writing: Writing) -> Result<(), Rejection> {
        let path = self.dir.join(PACKAGE);
        let written = writing.handle.join().unwrap_or_else(|_| {
            Err(session_error(
                &path,
                std::io::Error::other("the package writer ended"),
            ))
        });
        if let Err(error) = written {
            self.failed = Some(writing.mark);
            return Err(error);
        }
        self.package = Some(writing.mark.package);
        Ok(())
    }

    /// Waits for the package being written, as [`Self::keep`] would find it
    /// once on disk; tests join it instead of sleeping.
    #[cfg(test)]
    pub(crate) fn wait_written(&mut self) -> Result<(), Rejection> {
        match self.writing.take() {
            Some(writing) => self.finish(writing),
            None => Ok(()),
        }
    }

    /// Keeps the comment being written while it has something to lose, after
    /// the comments, and removes it once saved or closed. A failed write is
    /// tried again at the next change, not every frame.
    fn keep_draft(&mut self, package: &[u8; 32], review: &Review) -> Result<(), Rejection> {
        let draft = review.draft.as_ref().filter(|_| review.draft_changed());
        let unchanged = match (&self.draft, draft) {
            (Some(None), None) => true,
            (Some(Some(kept)), Some(draft)) => kept.is(package, draft),
            _ => false,
        };
        if unchanged {
            return Ok(());
        }
        let path = self.dir.join(DRAFT);
        let Some(draft) = draft else {
            self.draft = Some(None);
            return remove_if_present(&path)
                .and_then(|()| sync_directory(&self.dir).map_err(|e| session_error(&self.dir, e)));
        };
        let kept = KeptDraft::of(package, draft);
        let written = write_durably(&path, |writer| {
            serde_json::to_writer(writer, &kept)
                .map_err(|error| session_error(&path, std::io::Error::from(error)))
        });
        self.draft = Some(Some(kept));
        written
    }

    /// Opens the kept comments on `app`'s package when they name it and it
    /// is not the kept one; `true` when they did.
    fn reunite(&self, app: &mut ViewerApp) -> bool {
        let (Some(model), Some(review)) = (&app.model, &app.review) else {
            return false;
        };
        // Once per package: a write that failed is not retried every frame.
        let opened = model.export().payload_digest().ok();
        if review.unsaved()
            || review.draft.is_some()
            || opened.is_none_or(|digest| {
                self.package == Some(digest)
                    || self.failed.is_some_and(|failed| failed.package == digest)
            })
        {
            return false;
        }
        let Some(mut kept) = read_kept(&self.dir.join(COMMENTS), model) else {
            return false;
        };
        if self.dir.join(UNSAVED).exists() {
            kept.still_unsaved();
        }
        app.review = Some(kept);
        true
    }

    /// `reunited`: the kept comments are already this package's.
    fn write(
        &mut self,
        mark: SessionMark,
        model: &Model,
        review: &Review,
        reunited: bool,
    ) -> Result<(), Rejection> {
        let dir = &self.dir;
        let marker = dir.join(UNSAVED);
        let comments_path = dir.join(COMMENTS);
        let written = self.writing.as_ref().map(|writing| writing.mark.package);
        if self.package != Some(mark.package) && written != Some(mark.package) {
            if written.is_some() {
                // Another package is still being written; this one follows.
                return Ok(());
            }
            std::fs::create_dir_all(dir).map_err(|error| session_error(dir, error))?;
            self.package = None;
            self.comments = None;
            self.draft = None;
            if !reunited {
                for stale in [&comments_path, &marker] {
                    remove_if_present(stale)?;
                }
            }
            let path = dir.join(PACKAGE);
            let package = model.shared_export();
            self.writing = Some(Writing {
                mark,
                handle: std::thread::spawn(move || {
                    write_durably(&path, |writer| {
                        package.write(writer)?;
                        #[cfg(test)]
                        super::tests::hold_package_writer();
                        Ok(())
                    })
                }),
            });
        }
        if self.comments == Some((mark.revision, mark.unsaved)) {
            return Ok(());
        }
        self.comments = None;
        if mark.unsaved {
            // On disk, name included, before the comments it marks.
            std::fs::File::create(&marker)
                .and_then(|file| file.sync_all())
                .and_then(|()| sync_directory(dir))
                .map_err(|error| session_error(&marker, error))?;
        }
        write_durably(&comments_path, |writer| {
            review.save(writer, model).map(drop)
        })?;
        if !mark.unsaved {
            remove_if_present(&marker)?;
            sync_directory(dir).map_err(|error| session_error(dir, error))?;
        }
        self.comments = Some((mark.revision, mark.unsaved));
        Ok(())
    }
}

/// Write `path` through a synced temporary file renamed over it, so a
/// process ended halfway keeps the previous file whole.
fn write_durably(
    path: &Path,
    write: impl FnOnce(&mut dyn std::io::Write) -> Result<(), Rejection>,
) -> Result<(), Rejection> {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".part");
    let temporary = path.with_file_name(name);
    let written = std::fs::File::create(&temporary)
        .map_err(|error| session_error(&temporary, error))
        .and_then(|mut file| {
            let mut writer = std::io::BufWriter::new(&mut file);
            write(&mut writer)?;
            writer
                .flush()
                .map_err(|error| session_error(&temporary, error))?;
            drop(writer);
            file.sync_all()
                .map_err(|error| session_error(&temporary, error))
        })
        .and_then(|()| {
            std::fs::rename(&temporary, path)
                .and_then(|()| sync_directory(path.parent().unwrap_or(Path::new("."))))
                .map_err(|error| session_error(path, error))
        });
    if written.is_err() {
        // The write's error is the one reported; the next save writes the
        // temporary file over.
        dropped(std::fs::remove_file(&temporary), Reason::RetriedLater);
    }
    written
}

/// A rename, creation or removal in `dir` survives a power loss only once the
/// directory itself is synced; elsewhere there is no such call.
pub(crate) fn sync_directory(dir: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    std::fs::File::open(dir)?.sync_all()?;
    #[cfg(not(unix))]
    let _: &Path = dir;
    Ok(())
}

/// The comment being written, as kept beside its package's checksum.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct KeptDraft {
    /// `package_sha256` as read once, to compare frame after frame.
    #[serde(skip)]
    package: [u8; 32],
    package_sha256: String,
    editing: Option<u64>,
    author: String,
    text: String,
    view: CommentView,
    selected: Option<InstancePath>,
    arrows: Vec<Arrow>,
}

impl KeptDraft {
    fn of(package: &[u8; 32], draft: &Draft) -> Self {
        Self {
            package: *package,
            package_sha256: hex(package),
            editing: draft.editing,
            author: draft.author.clone(),
            text: draft.text.clone(),
            view: draft.view.clone(),
            selected: draft.selected.clone(),
            arrows: draft.arrows.clone(),
        }
    }

    fn is(&self, package: &[u8; 32], draft: &Draft) -> bool {
        self.package == *package
            && self.editing == draft.editing
            && self.text == draft.text
            && self.author == draft.author
            && self.arrows == draft.arrows
            && self.selected == draft.selected
            && self.view == draft.view
    }

    /// The draft kept at `path` when it was written on `model`'s package; one
    /// on another package is none. A damaged one, or one that would not make
    /// a valid comment on the package, is refused.
    fn read(path: &Path, model: &Model) -> Result<Option<Self>, Rejection> {
        let file = match std::fs::File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(draft_error(path).caused_by(error)),
        };
        let mut bytes = Vec::new();
        file.take(u64::try_from(MAX_COMMENTS_BYTES + 1).unwrap_or(u64::MAX))
            .read_to_end(&mut bytes)
            .map_err(|error| draft_error(path).caused_by(error))?;
        if bytes.len() > MAX_COMMENTS_BYTES {
            return Err(draft_error(path).caused_by(std::io::Error::other("larger than 4 MiB")));
        }
        let mut kept: Self =
            serde_json::from_slice(&bytes).map_err(|error| draft_error(path).caused_by(error))?;
        let export = model.export();
        kept.package = export.payload_digest()?;
        if kept.package_sha256 != hex(&kept.package) {
            return Ok(None);
        }
        // Checked as the comment it would become; it may have no text yet.
        let mut probe = Comments::new(export)?;
        probe.comments.push(Comment {
            id: 1,
            author: Some(kept.author.clone()).filter(|author| !author.is_empty()),
            text: if kept.text.trim().is_empty() {
                "-".to_owned()
            } else {
                kept.text.clone()
            },
            view: kept.view.clone(),
            selected: kept.selected.clone(),
            arrows: kept.arrows.clone(),
        });
        probe
            .write(std::io::sink(), export)
            .map_err(|error| draft_error(path).caused_by(error))?;
        Ok(Some(kept))
    }

    /// Back in `review`; an edit of a comment no longer there is a new one.
    fn into_draft(self, review: &Review) -> Draft {
        let editing = self
            .editing
            .filter(|id| review.comments.comments.iter().any(|c| c.id == *id));
        Draft {
            editing,
            author: self.author,
            text: self.text,
            view: self.view,
            selected: self.selected,
            arrows: self.arrows,
            placing: None,
        }
    }
}

fn draft_error(path: &Path) -> Rejection {
    Rejection::new("viewer.session.draft", RejectionPhase::Io)
        .target(path.display().to_string())
        .reason("The comment being written at the last start could not be restored.")
        .fix_hint("Write it again; the model and its saved comments are open.")
}

fn hex(digest: &[u8; 32]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The comments kept at `path`, if they open on `model`'s package.
fn read_kept(path: &Path, model: &Model) -> Option<Review> {
    let file = std::fs::File::open(path).ok()?;
    Review::open(std::io::BufReader::new(file), model).ok()
}

fn remove_if_present(path: &Path) -> Result<(), Rejection> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(session_error(path, error))
        }
        _ => Ok(()),
    }
}

fn session_error(path: &Path, error: std::io::Error) -> Rejection {
    Rejection::new("viewer.session", RejectionPhase::Io)
        .target(path.display().to_string())
        .reason("The Viewer could not keep the opened model for the next start.")
        .fix_hint("Free some storage on the device; the open model and comments stay on screen.")
        .caused_by(error)
}
