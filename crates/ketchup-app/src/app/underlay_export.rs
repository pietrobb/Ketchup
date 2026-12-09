//! A drawing imported as an underlay written back as DXF with what was changed of it in
//! Kečup. The program worker reads the file it was imported from again (a DWG converted
//! to DXF) and writes it with the objects taken out left out, the moved ones where they
//! lie and the added ones after the drawing's own; layers, styles, blocks, dimensions,
//! hatches and every object not changed stay as the file had them.
//!
//! The worker writes into a folder of its own; the drawing then takes the place of the
//! file named by a rename, only if that file is still what the user agreed to replace,
//! and never of the file the drawing is read from (review 2026-10-29 SEC-60). A worker
//! stopped half way leaves every file named as it was. The window's export runs on a
//! thread its file activity indication cancels, and the worker has
//! [`UNDERLAY_EXPORT_TIME`] for it; the thread also puts the drawing in place, unless it
//! was cancelled first ([`PublishGate`]).

use crate::app::blank_drawing::{blank_dxf_path, write_blank_dxf};
use crate::delivery::Deliver;
use crate::export_bundle::{ExportTransactionError, write_export_artifact_if_unchanged};
use crate::*;
use ketchup_application::program_isolation::{
    UnderlayWorkerError, UnderlayWriteInput, UnderlayWritten, write_underlay,
};
use ketchup_model::underlay::UnderlayId;
use ketchup_program::CancelToken;
use std::sync::atomic::AtomicU8;

/// The time the worker has to write a drawing back. Levoča, a 38.9 MB DWG, is read and
/// converted in 4.1 s in a release build; writing it back reads it again and converts the
/// result once more, so this leaves room for a drawing many times its size.
pub(crate) const UNDERLAY_EXPORT_TIME: Duration = Duration::from_secs(300);

/// Whether `read` and `written` name one existing file, however each is spelled.
fn same_file(read: &Path, written: &Path) -> bool {
    matches!((read.canonicalize(), written.canonicalize()), (Ok(read), Ok(written)) if read == written)
}

/// Why a drawing was not written back.
#[derive(Debug)]
pub(crate) enum UnderlayExportError {
    /// The document has no such underlay.
    NotFound(UnderlayId),
    /// The drawing was not imported in this window and no source file was given.
    NoSource(UnderlayId),
    /// The document holds no blob of its lines.
    NoLines(UnderlayId),
    /// The worker's files could not be written or read.
    Io(std::io::Error),
    Worker(UnderlayWorkerError),
    /// The file to write is the file the drawing is read from.
    SameAsSource(PathBuf),
    /// The drawing written did not take the place of the file named.
    Publish(ExportTransactionError),
    /// The export was cancelled before the drawing took the place of the file.
    Cancelled,
}

impl std::fmt::Display for UnderlayExportError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound(id) => write!(formatter, "the document has no underlay {}", id.0),
            Self::NoSource(id) => write!(
                formatter,
                "underlay {} was not imported in this window; name the DXF or DWG file it \
                 was imported from",
                id.0
            ),
            Self::NoLines(id) => write!(
                formatter,
                "the document holds no lines of underlay {}; import it again",
                id.0
            ),
            Self::Io(error) => write!(formatter, "the drawing was not written: {error}"),
            Self::Worker(error) => error.fmt(formatter),
            Self::SameAsSource(path) => write!(
                formatter,
                "{} is the file the drawing is read from; export it to another file",
                path.display()
            ),
            Self::Publish(error) => error.fmt(formatter),
            Self::Cancelled => formatter.write_str("the export was cancelled"),
        }
    }
}

impl UnderlayExportError {
    /// The objects whose edits were refused, their entities changed in the file since it
    /// was imported.
    pub(crate) fn refused_edits(&self) -> Vec<u32> {
        use ketchup_application::program_isolation::{UnderlayReadError, UnderlayRefusal};
        match self {
            Self::Worker(UnderlayWorkerError::Read(UnderlayReadError::Refused(
                UnderlayRefusal::NotWritten(refusal),
            ))) => refusal.refused_edits(),
            _ => Vec::new(),
        }
    }
}

impl std::error::Error for UnderlayExportError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Worker(error) => Some(error),
            Self::Publish(error) => Some(error),
            _ => None,
        }
    }
}

pub(crate) type UnderlayExportResult = Result<UnderlayWritten, UnderlayExportError>;

/// A drawing to write back, taken from the document so it is written off the window's
/// thread.
pub(crate) struct UnderlayExportJob {
    source: PathBuf,
    lines: Vec<u8>,
    /// How many layers the underlay names.
    layers: usize,
    edits: ketchup_model::underlay::edits::UnderlayEdits,
    /// What its lines were moved by when read.
    offset_mm: [f64; 2],
    /// The code page the user chose to read it in.
    code_page: Option<ketchup_model::import::DxfCodePage>,
    output: PathBuf,
    replacing: Option<String>,
}

/// A drawing the worker wrote, not yet in place of the file named.
struct WrittenDrawing {
    output: PathBuf,
    replacing: Option<String>,
    bytes: Vec<u8>,
    /// The records of a DWG source its read left out, by type.
    skipped: Vec<(String, usize)>,
    /// The entities not edited written as the file has them now.
    changed_in_file: usize,
    /// The entities the file gained since it was imported.
    added_in_file: usize,
    /// The objects not edited whose entity the file no longer has.
    removed_in_file: usize,
}

/// Whether a drawing written on a thread may still take the place of the file named:
/// a cancel stops it only before it starts to (review 2026-11-01 CD-107), so the thread
/// puts it in place without the window's frame and a cancel never claims what is done.
#[derive(Clone, Default)]
pub(crate) struct PublishGate(Arc<AtomicU8>);

impl PublishGate {
    const CANCELLED: u8 = 1;
    const PUBLISHING: u8 = 2;

    /// Whether the drawing may take the place of the file: not cancelled before.
    pub(crate) fn begin_publish(&self) -> bool {
        self.0
            .compare_exchange(0, Self::PUBLISHING, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    /// Whether the cancel came in time: no file is replaced; `false` once the drawing is
    /// taking the place of the file, whose result is then reported as it comes.
    pub(crate) fn cancel(&self) -> bool {
        self.0
            .compare_exchange(0, Self::CANCELLED, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
            || self.0.load(Ordering::Acquire) == Self::CANCELLED
    }
}

impl WrittenDrawing {
    /// Puts the drawing in place of the file named; gives its length and what it lacks.
    fn publish(self) -> UnderlayExportResult {
        write_export_artifact_if_unchanged(&self.output, &self.bytes, self.replacing.as_deref())
            .map_err(UnderlayExportError::Publish)?;
        Ok(UnderlayWritten {
            bytes: u64::try_from(self.bytes.len()).unwrap_or(u64::MAX),
            skipped: self.skipped,
            changed_in_file: self.changed_in_file,
            added_in_file: self.added_in_file,
            removed_in_file: self.removed_in_file,
        })
    }
}

impl UnderlayExportJob {
    /// Writes the drawing in the worker, then puts it in place of `output`; gives the
    /// bytes written.
    fn run(self, cancel: &CancelToken) -> UnderlayExportResult {
        self.write(cancel)?.publish()
    }

    /// [`Self::run`] on a thread: the drawing takes the place of the file there, unless
    /// `gate` was cancelled first.
    fn run_unless_cancelled(
        self,
        cancel: &CancelToken,
        gate: &PublishGate,
    ) -> UnderlayExportResult {
        let written = self.write(cancel)?;
        if !gate.begin_publish() {
            return Err(UnderlayExportError::Cancelled);
        }
        written.publish()
    }

    /// Writes the drawing in the worker, into a folder of its own.
    fn write(self, cancel: &CancelToken) -> Result<WrittenDrawing, UnderlayExportError> {
        let directory = tempfile::tempdir().map_err(UnderlayExportError::Io)?;
        let lines = directory.path().join("underlay-lines.bin");
        std::fs::write(&lines, &self.lines).map_err(UnderlayExportError::Io)?;
        // The worker writes DWG to a `.dwg` output, DXF otherwise.
        let to_dwg = crate::app::dwg_import::is_dwg_path(&self.output);
        let written = directory
            .path()
            .join(if to_dwg { "drawing.dwg" } else { "drawing.dxf" });
        let worker = write_underlay(
            UnderlayWriteInput {
                dwg: crate::app::dwg_import::is_dwg_path(&self.source),
                source: self.source,
                // A drawing that declares no unit is matched against its lines in each.
                unit_if_unitless: Some(ImportLengthUnit::Millimetre),
                // Read again it moves as it moved then, also not at all (review 2026-11-04
                // r19 CD-160: points the file gained since moved it by their median).
                geo_origin_mm: Some(self.offset_mm),
                code_page: self.code_page,
                lines,
                layers: self.layers,
                edits: self.edits,
                output: written.clone(),
            },
            UNDERLAY_EXPORT_TIME,
            cancel,
        )
        .map_err(UnderlayExportError::Worker)?;
        Ok(WrittenDrawing {
            bytes: std::fs::read(&written).map_err(UnderlayExportError::Io)?,
            output: self.output,
            replacing: self.replacing,
            skipped: worker.skipped,
            changed_in_file: worker.changed_in_file,
            added_in_file: worker.added_in_file,
            removed_in_file: worker.removed_in_file,
        })
    }
}

/// The window's drawing export, running on a thread.
pub(crate) struct UnderlayExportTask {
    id: UnderlayId,
    /// The window's document it was started for ([`crate::app_state::FileState::generation`]).
    generation: u64,
    output: PathBuf,
    /// The source file the user named, kept for the next export once this one is written.
    named_source: Option<PathBuf>,
    pub(crate) dwg: bool,
    cancel: CancelToken,
    /// Closed by a cancel before the drawing takes the place of the file named, so a
    /// cancelled export replaces nothing.
    gate: PublishGate,
    /// The drawing in place of the file named, or why not.
    receiver: mpsc::Receiver<UnderlayExportResult>,
}

/// A client's drawing export running on a thread (review 2026-10-31 MCP-80): the
/// drawing the worker wrote takes the place of the file named there and the outcome comes
/// back on `receiver`; `cancel` stops the worker and `gate` the replacing.
pub(crate) struct ClientUnderlayExport {
    pub(crate) cancel: CancelToken,
    pub(crate) gate: PublishGate,
    pub(crate) receiver: mpsc::Receiver<UnderlayExportResult>,
}

impl ClientUnderlayExport {
    /// Stops the export; `false` once the drawing is taking the place of the file, whose
    /// outcome then still comes on `receiver`.
    pub(crate) fn cancel(cancel: &CancelToken, gate: &PublishGate) -> bool {
        cancel.cancel();
        gate.cancel()
    }
}

impl KetchupApp {
    /// Starts writing underlay `id` with its changes to `output` on a thread, as
    /// Tools > Export drawing writes it, so the window keeps drawing. A file at
    /// `output` is replaced only while its SHA-256 is `replacing`, the one the
    /// user agreed to replace (`None`: no file may be there).
    pub(crate) fn start_client_underlay_export(
        &self,
        id: UnderlayId,
        source: Option<&Path>,
        output: &Path,
        replacing: Option<&str>,
        context: &egui::Context,
    ) -> Result<ClientUnderlayExport, UnderlayExportError> {
        let job = self.underlay_export_job(id, source, output, replacing)?;
        let (cancel, gate, receiver) = start_underlay_export_thread(job, context.clone())?;
        Ok(ClientUnderlayExport {
            cancel,
            gate,
            receiver,
        })
    }

    /// The file underlay `id` is read again from: `source`, or else the one it was
    /// imported from in this window, or else, for a drawing of its own made in Kečup, an
    /// empty one.
    fn underlay_export_source(&self, id: UnderlayId, source: Option<&Path>) -> Option<PathBuf> {
        source
            .map(Path::to_owned)
            .or_else(|| self.file.activity.underlay.sources.get(&id).cloned())
            .or_else(|| self.blank_drawing_source(id))
    }

    /// Whether `output` is the file underlay `id` is read again from, which no
    /// export replaces: the user is not asked to replace it.
    pub(crate) fn underlay_export_reads(
        &self,
        id: UnderlayId,
        source: Option<&Path>,
        output: &Path,
    ) -> bool {
        self.underlay_export_source(id, source)
            .is_some_and(|read| same_file(&read, output))
    }

    /// What writing underlay `id` with its changes to `output` takes, read again from
    /// `source` or else from the file it was imported from in this window. A file at
    /// `output` is to be replaced only while its SHA-256 is `replacing` (`None`: no file
    /// may be there), and never when it is the source.
    fn underlay_export_job(
        &self,
        id: UnderlayId,
        source: Option<&Path>,
        output: &Path,
        replacing: Option<&str>,
    ) -> Result<UnderlayExportJob, UnderlayExportError> {
        let snapshot = self.document.current();
        let underlay = snapshot
            .underlay(id)
            .ok_or(UnderlayExportError::NotFound(id))?;
        let source = self
            .underlay_export_source(id, source)
            .ok_or(UnderlayExportError::NoSource(id))?;
        if same_file(&source, output) {
            return Err(UnderlayExportError::SameAsSource(output.to_owned()));
        }
        if source == blank_dxf_path() {
            write_blank_dxf().map_err(UnderlayExportError::Io)?;
        }
        let blobs = self.file.container_data.blobs();
        let lines = blobs
            .get(&underlay.lines_blob())
            .ok_or(UnderlayExportError::NoLines(id))?
            .as_slice()
            .to_vec();
        Ok(UnderlayExportJob {
            source,
            lines,
            layers: underlay.layers.len(),
            edits: underlay.edits.clone(),
            offset_mm: underlay.offset_mm(),
            code_page: underlay.code_page,
            output: output.to_owned(),
            replacing: replacing.map(str::to_owned),
        })
    }

    /// Writes underlay `id` with its changes to `output` as DXF (DWG for a `.dwg`), read
    /// again from `source`
    /// or else from the file it was imported from in this window; gives the bytes written.
    /// A file at `output` is replaced only while its SHA-256 is `replacing` (`None`: no
    /// file may be there), and never when it is the source; `cancel` stops the worker.
    #[cfg(test)]
    pub(crate) fn export_underlay_dxf_to(
        &mut self,
        id: UnderlayId,
        source: Option<&Path>,
        output: &Path,
        replacing: Option<&str>,
        cancel: &CancelToken,
    ) -> UnderlayExportResult {
        self.underlay_export_job(id, source, output, replacing)?
            .run(cancel)
    }

    /// Writes underlay `id` with its changes to a new file `output` as the window's
    /// thread does, unless `gate` was cancelled first.
    #[cfg(test)]
    pub(crate) fn export_underlay_unless_cancelled(
        &self,
        id: UnderlayId,
        output: &Path,
        gate: &PublishGate,
    ) -> UnderlayExportResult {
        self.underlay_export_job(id, None, output, None)?
            .run_unless_cancelled(&CancelToken::default(), gate)
    }

    /// Tools > Export drawing to DXF or DWG: the selected drawing, with its changes, to a
    /// file of `extension` the user names; the file it was imported from is asked for when
    /// this window did not import it or it is no longer there. It is written on a thread
    /// while a frame shows it, or here in a harness without one.
    pub(crate) fn export_selected_underlay(&mut self, extension: &str) {
        let Some(id) = self.selected_underlay() else {
            return;
        };
        let known = self.underlay_export_source(id, None);
        let named_source = if known.is_some_and(|path| path.is_file() || path == blank_dxf_path()) {
            None
        } else {
            match self.choose_dxf_import_path() {
                Some(path) => Some(path),
                None => return,
            }
        };
        let Some(output) = self.choose_export_path(extension) else {
            return;
        };
        // The file the user agreed to replace in the dialog, as it is now.
        let job = crate::export_bundle::export_target_sha256(&output)
            .map_err(UnderlayExportError::Publish)
            .and_then(|replacing| {
                self.underlay_export_job(id, named_source.as_deref(), &output, replacing.as_deref())
            });
        let job = match job {
            Ok(job) => job,
            Err(error) => return self.finish_underlay_export(Some(id), &output, None, Err(error)),
        };
        let Some(context) = self.file.activity.context.clone() else {
            let result = job.run(&CancelToken::default());
            return self.finish_underlay_export(Some(id), &output, named_source, result);
        };
        let (cancel, gate, receiver) = match start_underlay_export_thread(job, context) {
            Ok(started) => started,
            Err(error) => return self.finish_underlay_export(Some(id), &output, None, Err(error)),
        };
        self.file.activity.underlay.exporting = Some(UnderlayExportTask {
            id,
            generation: self.file.generation,
            dwg: crate::app::dwg_import::is_dwg_path(&output),
            output,
            named_source,
            cancel,
            gate,
            receiver,
        });
    }

    pub(crate) fn poll_underlay_export(&mut self, context: &egui::Context) {
        let Some(task) = self.file.activity.underlay.exporting.as_ref() else {
            return;
        };
        let result = match task.receiver.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(UnderlayExportError::Io(std::io::Error::other(
                "the thread that writes the drawing stopped",
            ))),
        };
        let task = self
            .file
            .activity
            .underlay
            .exporting
            .take()
            .expect("polled task");
        // Written for a document that has gone, only its outcome is said: its
        // underlay id is of that one (review 2026-11-06 P3).
        let id = (task.generation == self.file.generation).then_some(task.id);
        self.finish_underlay_export(id, &task.output, task.named_source, result);
        context.request_repaint();
    }

    /// Stops writing a drawing back: the worker is killed and no file is replaced. Once
    /// the drawing is taking the place of the file it is not stopped: its outcome is
    /// reported as it comes.
    pub(crate) fn cancel_underlay_export(&mut self) {
        let Some(task) = self.file.activity.underlay.exporting.as_ref() else {
            return;
        };
        if ClientUnderlayExport::cancel(&task.cancel, &task.gate) {
            self.file.activity.underlay.exporting = None;
            self.digest = self.catalog.text("digest-cancelled");
        }
    }

    /// An edit refused as its object's entity changed in the file since can be discarded
    /// alone, and the command that does it is said (review 2026-11-04 r19 CD-163).
    fn offer_refused_edit_discard(
        &mut self,
        id: Option<UnderlayId>,
        error: Option<&UnderlayExportError>,
    ) {
        self.file.activity.underlay.refused_edit = match (error, id) {
            (Some(error), Some(id)) => {
                let objects = error.refused_edits();
                (!objects.is_empty()).then_some((id, objects))
            }
            _ => None,
        };
        if self.file.activity.underlay.refused_edit.is_some() {
            self.digest.push(' ');
            self.digest.push_str(
                &self.catalog.format(
                    "digest-underlay-export-discard-hint",
                    &BTreeMap::from([(
                        "command",
                        self.catalog
                            .text("tool-discard-refused-underlay-edit")
                            .to_owned(),
                    )]),
                ),
            );
        }
    }

    /// How a drawing an AI client asked to write back went, said in the window as the
    /// window's own export: a refused edit gets its Discard there too (review 2026-11-09
    /// CD-300: the hint told the AI to have the user press a Discard the window had not).
    pub(crate) fn finish_client_underlay_export(
        &mut self,
        id: UnderlayId,
        error: Option<&UnderlayExportError>,
    ) {
        if let Some(error) = error
            && !error.refused_edits().is_empty()
        {
            self.digest = self.catalog.format(
                "digest-underlay-export-failed",
                &BTreeMap::from([("reason", error.to_string())]),
            );
        }
        self.offer_refused_edit_discard(Some(id), error);
    }

    /// Says how writing the drawing went; `id` is the underlay's when it is of the
    /// document still open, None when the one it was written for has gone.
    fn finish_underlay_export(
        &mut self,
        id: Option<UnderlayId>,
        output: &Path,
        named_source: Option<PathBuf>,
        result: UnderlayExportResult,
    ) {
        self.digest = match &result {
            Ok(written) if written.skipped.is_empty() => self.catalog.format(
                "digest-underlay-exported",
                &BTreeMap::from([("path", output.display().to_string())]),
            ),
            // What the DWG reader could not read is said, not left out silently.
            Ok(written) => self.catalog.format(
                "digest-underlay-exported-incomplete",
                &BTreeMap::from([
                    ("path", output.display().to_string()),
                    (
                        "count",
                        written
                            .skipped
                            .iter()
                            .map(|(_, count)| count)
                            .sum::<usize>()
                            .to_string(),
                    ),
                ]),
            ),
            Err(error) => self.catalog.format(
                "digest-underlay-export-failed",
                &BTreeMap::from([("reason", error.to_string())]),
            ),
        };
        self.offer_refused_edit_discard(id, result.as_ref().err());
        // Entities changed in, or added to, the file since it was imported are written as
        // it has them, and said (review 2026-11-04 CD-140).
        if let Ok(written) = &result {
            for (key, count) in [
                (
                    "digest-underlay-exported-changed-in-file",
                    written.changed_in_file,
                ),
                (
                    "digest-underlay-exported-added-in-file",
                    written.added_in_file,
                ),
                (
                    "digest-underlay-exported-removed-in-file",
                    written.removed_in_file,
                ),
            ] {
                if count > 0 {
                    self.digest.push(' ');
                    self.digest.push_str(
                        &self
                            .catalog
                            .format(key, &BTreeMap::from([("count", count.to_string())])),
                    );
                }
            }
        }
        // A DWG is written in one version whatever the source's was (review 2026-10-31 P3).
        if result.is_ok() && crate::app::dwg_import::is_dwg_path(output) {
            self.digest.push(' ');
            self.digest.push_str(&self.catalog.format(
                "digest-underlay-exported-dwg-version",
                &BTreeMap::from([("version", ketchup_dwg::WRITTEN_VERSION.to_owned())]),
            ));
        }
        // The file named is the drawing's source: the next export does not ask again.
        if let (Ok(_), Some(source), Some(id)) = (result, named_source, id) {
            self.file.activity.underlay.sources.insert(id, source);
        }
    }
}

/// Starts writing `job` on a thread that also puts it in place of the file named; the
/// worker's cancel, the gate a cancel closes and where the outcome comes.
fn start_underlay_export_thread(
    job: UnderlayExportJob,
    repaint: egui::Context,
) -> Result<
    (
        CancelToken,
        PublishGate,
        mpsc::Receiver<UnderlayExportResult>,
    ),
    UnderlayExportError,
> {
    let (sender, receiver) = mpsc::sync_channel(1);
    let cancel = CancelToken::default();
    let thread_cancel = cancel.clone();
    let gate = PublishGate::default();
    let thread_gate = gate.clone();
    std::thread::Builder::new()
        .name("ketchup-drawing-export".into())
        .spawn(move || {
            sender.deliver(job.run_unless_cancelled(&thread_cancel, &thread_gate));
            repaint.request_repaint();
        })
        .map_err(UnderlayExportError::Io)?;
    Ok((cancel, gate, receiver))
}
