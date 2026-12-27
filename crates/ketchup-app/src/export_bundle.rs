//! Crash-safe publication of export artifacts: one artifact or an artifact with its companion
//! report is published only over the bytes the human authorized, through a recovery journal
//! that a later export rolls forward or back. Every refusal is an `ExportTransactionError`
//! naming the path and keeping its I/O cause; every export command reports an `ExportError`.

use super::*;
use import_source::BoxedCause;
use live_bridge::consent::replace_consent::AWAITING_USER;

const EXPORT_BUNDLE_JOURNAL_SCHEMA_V1: &str = "ketchup.export-bundle-journal.v1";
const MAX_EXPORT_BUNDLE_JOURNAL_BYTES: u64 = 16 * 1024;

/// Why publishing or recovering export files was refused.
#[derive(Debug)]
pub(crate) enum ExportTransactionError {
    /// The file no longer holds the bytes the human authorized or the transaction wrote.
    TargetChanged { path: PathBuf },
    /// The target changed while it was being replaced; the authorized original was kept.
    OriginalPreserved { path: PathBuf, preserved: PathBuf },
    /// A target is a directory or another non-regular file.
    NotRegularFile { path: PathBuf },
    /// The artifact and its companion report are one file or live in different directories.
    PairNotSiblings,
    /// A transaction path has no file name, or one that is not valid UTF-8.
    UnnamedPath { path: PathBuf },
    /// The recovery journal cannot be trusted, so recovery touched nothing.
    InvalidJournal(JournalDefect),
    /// Recovery needs the backup of `path`, and it is missing or no longer holds the original.
    BackupMissing { path: PathBuf },
    /// A file system step on `path` failed.
    Io {
        path: PathBuf,
        cause: std::io::Error,
    },
    /// A step failed and undoing it failed as well; both errors are kept.
    Unrecovered {
        failure: Box<ExportTransactionError>,
        recovery: Box<ExportTransactionError>,
    },
}

#[derive(Debug)]
pub(crate) enum JournalDefect {
    /// Not a regular file, or larger than the journal bound.
    Unbounded,
    Malformed(serde_json::Error),
    /// Written for another schema or another artifact pair.
    WrongPair,
    InvalidGeneratedPath,
    InvalidSha256,
}

impl ExportTransactionError {
    pub(crate) fn io(path: &Path) -> impl FnOnce(std::io::Error) -> Self + '_ {
        move |cause| Self::Io {
            path: path.to_path_buf(),
            cause,
        }
    }

    pub(crate) fn changed(path: &Path) -> Self {
        Self::TargetChanged {
            path: path.to_path_buf(),
        }
    }

    pub(crate) fn unrecovered(failure: Self, recovery: Self) -> Self {
        Self::Unrecovered {
            failure: Box::new(failure),
            recovery: Box::new(recovery),
        }
    }

    /// The file another program changed, when that is why publishing was refused.
    fn changed_path(&self) -> Option<&Path> {
        match self {
            Self::TargetChanged { path } | Self::OriginalPreserved { path, .. } => Some(path),
            Self::Unrecovered { failure, .. } => failure.changed_path(),
            _ => None,
        }
    }

    /// A no-clobber publish fails with `AlreadyExists` exactly when another writer created
    /// the target after it was checked.
    fn publish(path: &Path, cause: std::io::Error) -> Self {
        if cause.kind() == std::io::ErrorKind::AlreadyExists {
            Self::changed(path)
        } else {
            Self::io(path)(cause)
        }
    }
}

impl std::fmt::Display for JournalDefect {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unbounded => formatter.write_str("is not a bounded regular file"),
            Self::Malformed(error) => write!(formatter, "is malformed: {error}"),
            Self::WrongPair => formatter.write_str("does not match this artifact pair"),
            Self::InvalidGeneratedPath => formatter.write_str("contains an invalid generated path"),
            Self::InvalidSha256 => formatter.write_str("contains an invalid SHA-256"),
        }
    }
}

impl std::fmt::Display for ExportTransactionError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TargetChanged { path } => write!(
                formatter,
                "export target {} changed concurrently after authorization",
                path.display()
            ),
            Self::OriginalPreserved { path, preserved } => write!(
                formatter,
                "export target {} changed concurrently; authorized original preserved at {}",
                path.display(),
                preserved.display()
            ),
            Self::NotRegularFile { path } => {
                write!(formatter, "{} is not a regular file", path.display())
            }
            Self::PairNotSiblings => formatter.write_str(
                "export artifact and loss report must be distinct files in one directory",
            ),
            Self::UnnamedPath { path } => write!(
                formatter,
                "export path {} has no valid UTF-8 file name",
                path.display()
            ),
            Self::InvalidJournal(defect) => write!(formatter, "export recovery journal {defect}"),
            Self::BackupMissing { path } => write!(
                formatter,
                "export recovery backup is missing or invalid for {}",
                path.display()
            ),
            Self::Io { path, cause } => write!(formatter, "{}: {cause}", path.display()),
            Self::Unrecovered { failure, recovery } => {
                write!(formatter, "{failure}; export recovery failed: {recovery}")
            }
        }
    }
}

impl std::error::Error for ExportTransactionError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { cause, .. } => Some(cause),
            Self::InvalidJournal(JournalDefect::Malformed(error)) => Some(error),
            Self::Unrecovered { recovery, .. } => Some(recovery.as_ref()),
            _ => None,
        }
    }
}

/// The file whose change by another program is why `error` refused to publish, if it
/// is: the change is that program's, not a write of the export (R1122ac, review §4
/// P3: the Connect tab listed it as the AI's).
pub(crate) fn changed_by_another<'a>(
    error: &'a (dyn std::error::Error + 'static),
) -> Option<&'a Path> {
    let mut next = Some(error);
    while let Some(error) = next {
        let transaction = match error.downcast_ref::<ExportError>() {
            Some(ExportError::Transaction(transaction)) => Some(transaction),
            _ => error.downcast_ref::<ExportTransactionError>(),
        };
        if let Some(transaction) = transaction {
            return transaction.changed_path();
        }
        // An I/O error made of another error does not give it as its source.
        next = match error
            .downcast_ref::<std::io::Error>()
            .and_then(std::io::Error::get_ref)
        {
            Some(inner) => Some(inner as &(dyn std::error::Error + 'static)),
            None => error.source(),
        };
    }
    None
}

/// Why one export command was refused.
#[derive(Debug)]
pub(crate) enum ExportError {
    /// The chosen destination does not meet what this export writes, e.g. its extension.
    Destination { requirement: &'static str },
    /// The current document holds nothing of this kind to export.
    NothingToExport { subject: &'static str },
    /// More than one candidate of this kind exists where the export takes exactly one.
    Ambiguous { subject: &'static str },
    /// The visible content holds bodies this format cannot carry.
    UnsupportedContent { reason: &'static str },
    /// One visible occurrence cannot be exported; `reason` says what it lacks.
    OccurrenceNotExportable {
        occurrence: InstancePath,
        reason: &'static str,
    },
    /// The exported content changed while the human was asked for consent.
    ChangedDuringConsent,
    /// The produced artifact failed its read-back check.
    ArtifactUnverified { check: &'static str },
    /// Publishing the files was refused.
    Transaction(ExportTransactionError),
    /// A projection, exporter, worker or consent step refused; its error is the cause.
    Failed(BoxedCause),
}

impl ExportError {
    pub(crate) fn failed(cause: impl Into<BoxedCause>) -> Self {
        Self::Failed(cause.into())
    }
}

impl From<ExportTransactionError> for ExportError {
    fn from(error: ExportTransactionError) -> Self {
        Self::Transaction(error)
    }
}

/// A refused consent, worker or projection step is kept as the cause.
impl From<Rejection> for ExportError {
    fn from(error: Rejection) -> Self {
        Self::Failed(error.into())
    }
}

impl std::fmt::Display for ExportError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Destination { requirement } => {
                write!(formatter, "this export requires {requirement}")
            }
            Self::NothingToExport { subject } => {
                write!(formatter, "the document contains no exportable {subject}")
            }
            Self::Ambiguous { subject } => {
                write!(formatter, "the export requires exactly one {subject}")
            }
            Self::UnsupportedContent { reason } => formatter.write_str(reason),
            Self::OccurrenceNotExportable { occurrence, reason } => {
                write!(formatter, "visible occurrence {occurrence:?} {reason}")
            }
            Self::ChangedDuringConsent => {
                formatter.write_str("the export changed while consent was pending")
            }
            Self::ArtifactUnverified { check } => {
                write!(formatter, "the exported artifact failed its check: {check}")
            }
            Self::Transaction(error) => error.fmt(formatter),
            Self::Failed(cause) => cause.fmt(formatter),
        }
    }
}

impl std::error::Error for ExportError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Transaction(error) => error.source(),
            Self::Failed(cause) => cause.source(),
            _ => None,
        }
    }
}

/// The consent one export bundle needs: its release or lossy-conversion confirmation and,
/// for each existing file it replaces, an overwrite confirmation.
pub(crate) struct ExportConsent<'a> {
    pub(crate) class: HighRiskClass,
    pub(crate) operation: &'a str,
    pub(crate) title_key: &'a str,
    pub(crate) risk_key: &'a str,
    pub(crate) overwrite_title_key: &'a str,
    /// Overwrite operations for the primary artifact and its companion report.
    pub(crate) overwrite_operations: [&'a str; 2],
}

impl KetchupApp {
    pub(crate) fn authorize_export_bundle(
        &mut self,
        consent: ExportConsent<'_>,
        primary_path: &Path,
        report_path: &Path,
        precondition: &ExportBundlePrecondition,
        evidence: &[u8],
    ) -> Result<(), ExportError> {
        let client_lossy =
            self.live.client_export.is_some() && consent.class == HighRiskClass::LossyConversion;
        if client_lossy {
            // A client writes a new file without a prompt and reads the loss report
            // itself (owner decision R1). It replaces an existing file or report only
            // with overwrite: without a prompt the pair Kečup exported there and nobody
            // changed since, anything else once the user agrees in the window.
            let exists =
                precondition.primary_sha256.is_some() || precondition.report_sha256.is_some();
            if !exists {
                return Ok(());
            }
            if self.live.client_overwrite && precondition.written_by_ketchup(report_path) {
                if let Some(request) = &self.live.client_export {
                    for (path, hash) in [
                        (primary_path, &precondition.primary_sha256),
                        (report_path, &precondition.report_sha256),
                    ] {
                        self.live.write_log.authorized(
                            request,
                            path,
                            hash.clone(),
                            crate::live_bridge::write_log::Decision::Automatic,
                        );
                    }
                }
                return Ok(());
            }
            if !self.live.client_overwrite {
                return Err(ExportError::Destination {
                    requirement: "a new file name, or overwrite: true to ask the user in the window to replace the existing file or loss report",
                });
            }
        } else {
            let title = self.catalog.text(consent.title_key);
            let risk = self.catalog.text(consent.risk_key);
            self.authorize_path_side_effect(
                consent.class,
                consent.operation,
                &title,
                &risk,
                primary_path,
                evidence,
            )?;
        }
        let replaced = [
            (primary_path, &precondition.primary_sha256),
            (report_path, &precondition.report_sha256),
        ];
        // A client hears of every file the window asks about at once, not one per request.
        let mut awaiting = None;
        let asks = self.client_replace_asks_mark();
        for ((path, existing), operation) in replaced.into_iter().zip(consent.overwrite_operations)
        {
            if existing.is_some() {
                let title = self.catalog.text(consent.overwrite_title_key);
                let risk = self.catalog.text("dialog-export-overwrite-risk");
                match self.authorize_path_side_effect(
                    HighRiskClass::Overwrite,
                    operation,
                    &title,
                    &risk,
                    path,
                    evidence,
                ) {
                    Err(error) if error.code() == AWAITING_USER => {
                        awaiting.get_or_insert(error);
                    }
                    Err(declined) => {
                        self.withdraw_client_replace_asks(asks);
                        return Err(declined.into());
                    }
                    Ok(()) => {}
                }
            }
        }
        awaiting.map_or(Ok(()), |error| Err(error.into()))
    }

    /// Reports one finished export under its catalog key (`digest-exported-<key>` or
    /// `error-export-<key>`); a refusal names its typed reason. The result is passed on.
    pub(crate) fn report_export_outcome(
        &mut self,
        catalog_key: &str,
        path: &Path,
        result: Result<Written, ExportError>,
    ) -> Result<Written, ExportError> {
        self.show_export_outcome(catalog_key, path, result.as_ref());
        result
    }

    /// Shows one finished export as [`Self::report_export_outcome`] does, for a caller
    /// with nobody to pass the result on to (review 2026-11-04 TST-140).
    pub(crate) fn show_export_outcome(
        &mut self,
        catalog_key: &str,
        path: &Path,
        result: Result<&Written, &ExportError>,
    ) {
        match result {
            Ok(_) => {
                self.digest = self.catalog.format(
                    &format!("digest-exported-{catalog_key}"),
                    &BTreeMap::from([("path", path.display().to_string())]),
                );
            }
            Err(error) => {
                self.digest = self.catalog.format(
                    &format!("error-export-{catalog_key}"),
                    &BTreeMap::from([
                        ("path", path.display().to_string()),
                        ("reason", error.to_string()),
                    ]),
                );
            }
        }
    }
}

/// The files one export wrote: the chosen file and what was written beside it
/// (review 2026-10-17 MCP-1, §5.8). A client is told these paths instead of
/// guessing the names of the reports.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Written {
    pub(crate) primary: PathBuf,
    /// What the conversion lost (`x.step.loss.txt`).
    pub(crate) loss_report: Option<PathBuf>,
    /// What the target format cannot carry (`x.btlx.support.txt`).
    pub(crate) support_report: Option<PathBuf>,
    /// Further files of the release (`x.drawings.svg`, `x.bends.csv`).
    pub(crate) companions: Vec<PathBuf>,
    /// Visible parts the export left out, by name (a plan DXF/DWG leaves out
    /// a part whose profiles are not parallel to XY, Měchenice MECH-9).
    pub(crate) omitted_parts: Vec<String>,
    /// Dimensions a plan writes as `?`, because what they measured is gone.
    pub(crate) lost_dimensions: Vec<String>,
    /// What a machine file leaves unmade, as `<part>: <element>`: the pin
    /// holes in a bought part joined to a made one (review 2026-11-09 MF-305).
    pub(crate) lost: Vec<String>,
    /// What the exact simulation of a CAM program found.
    pub(crate) machining: Option<crate::app::Machining>,
}

impl Written {
    pub(crate) fn alone(primary: &Path) -> Self {
        Self {
            primary: primary.to_owned(),
            ..Self::default()
        }
    }

    pub(crate) fn with_loss_report(primary: &Path, report: &Path) -> Self {
        Self {
            loss_report: Some(report.to_owned()),
            ..Self::alone(primary)
        }
    }

    pub(crate) fn with_support_report(primary: &Path, report: &Path) -> Self {
        Self {
            support_report: Some(report.to_owned()),
            ..Self::alone(primary)
        }
    }

    pub(crate) fn with_companion(primary: &Path, companion: &Path) -> Self {
        Self {
            companions: vec![companion.to_owned()],
            ..Self::alone(primary)
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ExportBundleJournal {
    schema: String,
    primary_path_sha256: String,
    report_path_sha256: String,
    primary_temporary_name: String,
    report_temporary_name: String,
    primary_backup_name: Option<String>,
    report_backup_name: Option<String>,
    original_primary_sha256: Option<String>,
    original_report_sha256: Option<String>,
    published_primary_sha256: String,
    published_report_sha256: String,
    // Undo of an export which created just one of the files. Older readers
    // reject this extra field rather than completing a different transaction.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    remove: Option<CreatedFile>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
enum CreatedFile {
    Primary,
    Report,
}

pub(crate) struct ExportBundlePrecondition {
    client: Option<(
        live_bridge::write_log::WriteLog,
        std::sync::Arc<std::sync::atomic::AtomicBool>,
    )>,
    pub(crate) primary_sha256: Option<String>,
    pub(crate) report_sha256: Option<String>,
}

impl KetchupApp {
    pub(crate) fn export_precondition(
        &self,
        primary: &Path,
        report: &Path,
    ) -> Result<ExportBundlePrecondition, ExportTransactionError> {
        let mut before = ExportBundlePrecondition::capture(primary, report)?;
        if self.live.client_overwrite
            && let Some(request) = &self.live.client_export
        {
            before.client = Some((self.live.write_log.clone(), request.clone()));
        }
        Ok(before)
    }
}

impl ExportBundlePrecondition {
    pub(crate) fn capture(
        primary_path: &Path,
        report_path: &Path,
    ) -> Result<Self, ExportTransactionError> {
        recover_export_bundle(primary_path, report_path)?;
        Ok(Self {
            client: None,
            primary_sha256: export_target_sha256(primary_path)?,
            report_sha256: export_target_sha256(report_path)?,
        })
    }

    /// Whether the existing file and loss report are an export Kečup wrote and
    /// nobody changed since: the report, as hashed, names the file's SHA-256.
    pub(crate) fn written_by_ketchup(&self, report_path: &Path) -> bool {
        use std::io::Read as _;
        let (Some(primary), Some(report)) = (&self.primary_sha256, &self.report_sha256) else {
            return false;
        };
        let mut bytes = Vec::new();
        let read = std::fs::File::open(report_path)
            .and_then(|file| file.take(MAX_LOSS_REPORT_BYTES).read_to_end(&mut bytes));
        read.is_ok()
            && ketchup_model::graph::sha256_hex(&bytes) == *report
            && std::str::from_utf8(&bytes).is_ok_and(|text| {
                text.lines()
                    .any(|line| line.strip_prefix(ARTIFACT_SHA256_LINE) == Some(primary))
            })
    }
}

/// The line of a loss report that names the file it was written with.
const ARTIFACT_SHA256_LINE: &str = "artifact_sha256=";
/// More than any loss report Kečup writes; a larger file is not one.
const MAX_LOSS_REPORT_BYTES: u64 = 1 << 20;

/// `report` with the line naming `artifact`, so that `overwrite` later knows
/// the pair as Kečup's own.
pub(crate) fn loss_report_naming(report: &str, artifact: &[u8]) -> String {
    format!(
        "{report}{ARTIFACT_SHA256_LINE}{}\n",
        ketchup_model::graph::sha256_hex(artifact)
    )
}

pub(crate) fn export_target_sha256(path: &Path) -> Result<Option<String>, ExportTransactionError> {
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(ExportTransactionError::io(path)(error)),
    };
    if !file
        .metadata()
        .map_err(ExportTransactionError::io(path))?
        .is_file()
    {
        return Err(ExportTransactionError::NotRegularFile {
            path: path.to_path_buf(),
        });
    }
    ketchup_model::graph::sha256_reader_hex(file)
        .map(Some)
        .map_err(ExportTransactionError::io(path))
}

fn export_path_identity_sha256(path: &Path) -> String {
    #[cfg(unix)]
    let bytes = {
        use std::os::unix::ffi::OsStrExt as _;
        path.as_os_str().as_bytes().to_vec()
    };
    #[cfg(windows)]
    let bytes = {
        use std::os::windows::ffi::OsStrExt as _;
        path.as_os_str()
            .encode_wide()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>()
    };
    #[cfg(not(any(unix, windows)))]
    let bytes = path.to_string_lossy().as_bytes().to_vec();
    ketchup_model::graph::sha256_hex(&bytes)
}

fn export_bundle_journal_path(primary_path: &Path) -> Result<PathBuf, ExportTransactionError> {
    let mut name = primary_path
        .file_name()
        .ok_or_else(|| ExportTransactionError::UnnamedPath {
            path: primary_path.to_path_buf(),
        })?
        .to_os_string();
    name.push(".ketchup-export-journal");
    Ok(primary_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(name))
}

fn export_generated_name(path: &Path) -> Result<String, ExportTransactionError> {
    path.file_name()
        .and_then(|name| name.to_str())
        .map(str::to_owned)
        .ok_or_else(|| ExportTransactionError::UnnamedPath {
            path: path.to_path_buf(),
        })
}

fn resolve_export_generated_path(
    parent: &Path,
    name: &str,
    prefix: &str,
) -> Result<PathBuf, ExportTransactionError> {
    let mut components = Path::new(name).components();
    if !name.starts_with(prefix)
        || !matches!(components.next(), Some(std::path::Component::Normal(_)))
        || components.next().is_some()
    {
        return Err(ExportTransactionError::InvalidJournal(
            JournalDefect::InvalidGeneratedPath,
        ));
    }
    Ok(parent.join(name))
}

fn valid_export_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn sync_export_parent(parent: &Path) -> Result<(), ExportTransactionError> {
    #[cfg(unix)]
    {
        std::fs::File::open(parent)
            .and_then(|directory| directory.sync_all())
            .map_err(ExportTransactionError::io(parent))
    }
    #[cfg(not(unix))]
    {
        let _: &Path = parent;
        Ok(())
    }
}

fn export_artifact_lock_path(path: &Path) -> PathBuf {
    let mut lock_path = path.as_os_str().to_os_string();
    lock_path.push(".ketchup-export-lock");
    PathBuf::from(lock_path)
}

/// The export lock of one file, held until dropped. Dropping removes the lock
/// file, then releases the lock (review 2026-10-31 P3: every export left the
/// lock file beside the file it wrote).
struct ExportLock {
    path: PathBuf,
    _file: std::fs::File,
}

impl Drop for ExportLock {
    fn drop(&mut self) {
        // Whoever waits on this file finds it removed and locks a new one.
        if let Err(error) = std::fs::remove_file(&self.path)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            ketchup_rejection::log!(
                "export lock {} was not removed: {error}",
                self.path.display()
            );
        }
    }
}

/// Locks the export of `path` against other exports, of this and other
/// processes. A lock taken on a file the export before removed while this one
/// waited locks nothing, so it is taken again on the file the name now holds.
fn lock_export(path: &Path) -> Result<ExportLock, ExportTransactionError> {
    let lock_path = export_artifact_lock_path(path);
    let io = |error| ExportTransactionError::io(&lock_path)(error);
    // On Windows a removed file that a waiting export still holds open keeps
    // its name, refusing access, until that export lets it go.
    let lingering_until = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        let file = match std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&lock_path)
        {
            Ok(file) => file,
            Err(error)
                if cfg!(windows)
                    && error.kind() == std::io::ErrorKind::PermissionDenied
                    && std::time::Instant::now() < lingering_until =>
            {
                std::thread::sleep(std::time::Duration::from_millis(5));
                continue;
            }
            Err(error) => return Err(io(error)),
        };
        file.lock().map_err(&io)?;
        let locked = same_file::Handle::from_file(file.try_clone().map_err(&io)?).map_err(&io)?;
        if same_file::Handle::from_path(&lock_path).is_ok_and(|named| named == locked) {
            return Ok(ExportLock {
                path: lock_path,
                _file: file,
            });
        }
    }
}

fn export_parent(path: &Path) -> &Path {
    path.parent().unwrap_or_else(|| Path::new("."))
}

pub(crate) fn write_export_artifact_if_unchanged(
    path: &Path,
    bytes: &[u8],
    expected_sha256: Option<&str>,
) -> Result<(), ExportTransactionError> {
    write_export_artifact_if_unchanged_after_compare(path, bytes, expected_sha256, || {})
}

fn write_export_artifact_if_unchanged_after_compare(
    path: &Path,
    bytes: &[u8],
    expected_sha256: Option<&str>,
    after_compare: impl FnOnce(),
) -> Result<(), ExportTransactionError> {
    if path.is_dir() {
        return Err(ExportTransactionError::NotRegularFile {
            path: path.to_path_buf(),
        });
    }
    let parent = export_parent(path);
    let _lock = lock_export(path)?;
    let mut temporary =
        tempfile::NamedTempFile::new_in(parent).map_err(ExportTransactionError::io(parent))?;
    temporary
        .write_all(bytes)
        .and_then(|()| temporary.as_file_mut().sync_all())
        .map_err(ExportTransactionError::io(temporary.path()))?;
    if export_target_sha256(path)?.as_deref() != expected_sha256 {
        return Err(ExportTransactionError::changed(path));
    }
    let backup = expected_sha256
        .map(|_| empty_export_temp_path(path, ".ketchup-export-backup-"))
        .transpose()?;
    move_export_target_to_backup(path, expected_sha256, backup.as_deref())?;
    after_compare();
    match temporary.persist_noclobber(path) {
        Ok(_) => {
            if let Some(backup) = backup {
                let backup_path = backup.to_path_buf();
                backup
                    .close()
                    .map_err(ExportTransactionError::io(&backup_path))?;
            }
            sync_export_parent(parent)
        }
        Err(error) => {
            let publish_error = ExportTransactionError::publish(path, error.error);
            match backup {
                Some(backup) if !path.exists() => {
                    if let Err(error) = std::fs::rename(&backup, path) {
                        return Err(ExportTransactionError::unrecovered(
                            publish_error,
                            ExportTransactionError::io(&backup)(error),
                        ));
                    }
                    sync_export_parent(parent)?;
                    Err(publish_error)
                }
                Some(backup) => {
                    let backup_path = backup.to_path_buf();
                    let preserved = backup.keep().map_err(|error| {
                        ExportTransactionError::unrecovered(
                            publish_error,
                            ExportTransactionError::io(&backup_path)(error.error),
                        )
                    })?;
                    Err(ExportTransactionError::OriginalPreserved {
                        path: path.to_path_buf(),
                        preserved,
                    })
                }
                None => Err(publish_error),
            }
        }
    }
}

fn empty_export_temp_path(
    path: &Path,
    prefix: &str,
) -> Result<tempfile::TempPath, ExportTransactionError> {
    let parent = export_parent(path);
    let temporary = tempfile::Builder::new()
        .prefix(prefix)
        .tempfile_in(parent)
        .map_err(ExportTransactionError::io(parent))?
        .into_temp_path();
    std::fs::remove_file(&temporary).map_err(ExportTransactionError::io(&temporary))?;
    Ok(temporary)
}

fn move_export_target_to_backup(
    path: &Path,
    expected_sha256: Option<&str>,
    backup_path: Option<&Path>,
) -> Result<(), ExportTransactionError> {
    move_export_target_to_backup_after_compare(path, expected_sha256, backup_path, || {})
}

fn move_export_target_to_backup_after_compare(
    path: &Path,
    expected_sha256: Option<&str>,
    backup_path: Option<&Path>,
    after_compare: impl FnOnce(),
) -> Result<(), ExportTransactionError> {
    if export_target_sha256(path)?.as_deref() != expected_sha256 {
        return Err(ExportTransactionError::changed(path));
    }
    after_compare();
    match (expected_sha256, backup_path) {
        (None, None) => Ok(()),
        (Some(expected_sha256), Some(backup_path)) => {
            std::fs::rename(path, backup_path).map_err(ExportTransactionError::io(path))?;
            let moved_sha256 = export_target_sha256(backup_path);
            if !matches!(&moved_sha256, Ok(Some(actual)) if actual == expected_sha256) {
                let failure = match moved_sha256 {
                    Ok(_) => ExportTransactionError::changed(path),
                    Err(error) => error,
                };
                std::fs::hard_link(backup_path, path).map_err(|error| {
                    ExportTransactionError::unrecovered(
                        ExportTransactionError::changed(path),
                        ExportTransactionError::io(path)(error),
                    )
                })?;
                std::fs::remove_file(backup_path)
                    .map_err(ExportTransactionError::io(backup_path))?;
                sync_export_parent(export_parent(path))?;
                return Err(failure);
            }
            sync_export_parent(export_parent(path))
        }
        _ => Err(ExportTransactionError::BackupMissing {
            path: path.to_path_buf(),
        }),
    }
}

fn remove_export_artifact(
    path: &Path,
    expected_sha256: &str,
) -> Result<(), ExportTransactionError> {
    match export_target_sha256(path)? {
        None => Ok(()),
        Some(actual) if actual == expected_sha256 => {
            std::fs::remove_file(path).map_err(ExportTransactionError::io(path))
        }
        Some(_) => Err(ExportTransactionError::changed(path)),
    }
}

fn validate_export_target_recovery(
    path: &Path,
    backup_path: Option<&Path>,
    original_sha256: Option<&str>,
    published_sha256: Option<&str>,
) -> Result<(), ExportTransactionError> {
    let current_sha256 = export_target_sha256(path)?;
    if current_sha256.as_deref() == original_sha256
        || (published_sha256.is_some() && current_sha256.as_deref() == published_sha256)
    {
        return Ok(());
    }
    if current_sha256.is_none() && original_sha256.is_some() {
        let backup_path = backup_path.ok_or_else(|| ExportTransactionError::BackupMissing {
            path: path.to_path_buf(),
        })?;
        if export_target_sha256(backup_path)?.as_deref() == original_sha256 {
            return Ok(());
        }
    }
    Err(ExportTransactionError::changed(path))
}

fn recover_export_target(
    path: &Path,
    backup_path: Option<&Path>,
    original_sha256: Option<&str>,
    published_sha256: Option<&str>,
) -> Result<(), ExportTransactionError> {
    let current_sha256 = export_target_sha256(path)?;
    match original_sha256 {
        None => match current_sha256.as_deref() {
            None => Ok(()),
            Some(current) if Some(current) == published_sha256 => {
                std::fs::remove_file(path).map_err(ExportTransactionError::io(path))
            }
            Some(_) => Err(ExportTransactionError::changed(path)),
        },
        Some(original_sha256) => {
            if current_sha256.as_deref() == Some(original_sha256) {
                return Ok(());
            }
            if current_sha256.is_some() && current_sha256.as_deref() != published_sha256 {
                return Err(ExportTransactionError::changed(path));
            }
            let missing = || ExportTransactionError::BackupMissing {
                path: path.to_path_buf(),
            };
            let backup_path = backup_path.ok_or_else(missing)?;
            if export_target_sha256(backup_path)?.as_deref() != Some(original_sha256) {
                return Err(missing());
            }
            if current_sha256.is_some() {
                std::fs::remove_file(path).map_err(ExportTransactionError::io(path))?;
            }
            std::fs::rename(backup_path, path).map_err(ExportTransactionError::io(backup_path))
        }
    }
}

fn read_export_bundle_journal(path: &Path) -> Result<Option<Vec<u8>>, ExportTransactionError> {
    let unbounded = || ExportTransactionError::InvalidJournal(JournalDefect::Unbounded);
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(ExportTransactionError::io(path)(error)),
    };
    if !file
        .metadata()
        .map_err(ExportTransactionError::io(path))?
        .is_file()
    {
        return Err(unbounded());
    }
    let mut bytes = Vec::new();
    file.take(MAX_EXPORT_BUNDLE_JOURNAL_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(ExportTransactionError::io(path))?;
    if bytes.len() as u64 > MAX_EXPORT_BUNDLE_JOURNAL_BYTES {
        return Err(unbounded());
    }
    Ok(Some(bytes))
}

pub(crate) fn recover_export_bundle(
    primary_path: &Path,
    report_path: &Path,
) -> Result<(), ExportTransactionError> {
    let journal_path = export_bundle_journal_path(primary_path)?;
    let Some(journal_bytes) = read_export_bundle_journal(&journal_path)? else {
        return Ok(());
    };
    let journal: ExportBundleJournal = serde_json::from_slice(&journal_bytes)
        .map_err(|error| ExportTransactionError::InvalidJournal(JournalDefect::Malformed(error)))?;
    if journal.schema != EXPORT_BUNDLE_JOURNAL_SCHEMA_V1
        || journal.primary_path_sha256 != export_path_identity_sha256(primary_path)
        || journal.report_path_sha256 != export_path_identity_sha256(report_path)
    {
        return Err(ExportTransactionError::InvalidJournal(
            JournalDefect::WrongPair,
        ));
    }
    let hashes = [
        journal.original_primary_sha256.as_deref(),
        journal.original_report_sha256.as_deref(),
        Some(journal.published_primary_sha256.as_str()),
        Some(journal.published_report_sha256.as_str()),
    ];
    if hashes
        .into_iter()
        .flatten()
        .any(|hash| !valid_export_sha256(hash))
    {
        return Err(ExportTransactionError::InvalidJournal(
            JournalDefect::InvalidSha256,
        ));
    }
    let parent = export_parent(primary_path);
    if parent != export_parent(report_path) {
        return Err(ExportTransactionError::PairNotSiblings);
    }
    let primary_temporary = resolve_export_generated_path(
        parent,
        &journal.primary_temporary_name,
        ".ketchup-export-primary-",
    )?;
    let report_temporary = resolve_export_generated_path(
        parent,
        &journal.report_temporary_name,
        ".ketchup-export-report-",
    )?;
    let primary_backup = journal
        .primary_backup_name
        .as_deref()
        .map(|name| resolve_export_generated_path(parent, name, ".ketchup-export-backup-"))
        .transpose()?;
    let report_backup = journal
        .report_backup_name
        .as_deref()
        .map(|name| resolve_export_generated_path(parent, name, ".ketchup-export-backup-"))
        .transpose()?;

    let published_primary = (journal.remove != Some(CreatedFile::Primary))
        .then_some(journal.published_primary_sha256.as_str());
    let published_report = (journal.remove != Some(CreatedFile::Report))
        .then_some(journal.published_report_sha256.as_str());
    let fully_published = export_target_sha256(primary_path)?.as_deref() == published_primary
        && export_target_sha256(report_path)?.as_deref() == published_report;
    if !fully_published {
        validate_export_target_recovery(
            primary_path,
            primary_backup.as_deref(),
            journal.original_primary_sha256.as_deref(),
            published_primary,
        )?;
        validate_export_target_recovery(
            report_path,
            report_backup.as_deref(),
            journal.original_report_sha256.as_deref(),
            published_report,
        )?;
        recover_export_target(
            primary_path,
            primary_backup.as_deref(),
            journal.original_primary_sha256.as_deref(),
            published_primary,
        )?;
        recover_export_target(
            report_path,
            report_backup.as_deref(),
            journal.original_report_sha256.as_deref(),
            published_report,
        )?;
    }
    for (path, expected_sha256) in [
        (
            primary_temporary.as_path(),
            &journal.published_primary_sha256,
        ),
        (report_temporary.as_path(), &journal.published_report_sha256),
    ] {
        remove_export_artifact(path, expected_sha256)?;
    }
    for (path, expected_sha256) in [
        (
            primary_backup.as_deref(),
            journal.original_primary_sha256.as_deref(),
        ),
        (
            report_backup.as_deref(),
            journal.original_report_sha256.as_deref(),
        ),
    ] {
        if let (Some(path), Some(expected_sha256)) = (path, expected_sha256) {
            remove_export_artifact(path, expected_sha256)?;
        }
    }
    sync_export_parent(parent)?;
    std::fs::remove_file(&journal_path).map_err(ExportTransactionError::io(&journal_path))?;
    sync_export_parent(parent)
}

fn persist_export_journal(
    primary_path: &Path,
    journal: &ExportBundleJournal,
) -> Result<(), ExportTransactionError> {
    let journal_path = export_bundle_journal_path(primary_path)?;
    let parent = export_parent(primary_path);
    let bytes = serde_json::to_vec(journal)
        .map_err(|error| ExportTransactionError::InvalidJournal(JournalDefect::Malformed(error)))?;
    if bytes.len() as u64 > MAX_EXPORT_BUNDLE_JOURNAL_BYTES {
        return Err(ExportTransactionError::InvalidJournal(
            JournalDefect::Unbounded,
        ));
    }
    let mut temporary = tempfile::Builder::new()
        .prefix(".ketchup-export-journal-")
        .tempfile_in(parent)
        .map_err(ExportTransactionError::io(parent))?;
    temporary
        .write_all(&bytes)
        .and_then(|()| temporary.as_file().sync_all())
        .map_err(ExportTransactionError::io(temporary.path()))?;
    temporary
        .into_temp_path()
        .persist_noclobber(&journal_path)
        .map_err(|error| ExportTransactionError::publish(&journal_path, error.error))?;
    sync_export_parent(parent)
}

fn persist_export_temporary(
    temporary: tempfile::TempPath,
    path: &Path,
) -> Result<(), ExportTransactionError> {
    temporary
        .persist_noclobber(path)
        .map(|_| ())
        .map_err(|error| ExportTransactionError::publish(path, error.error))
}

fn sealed_temporary(
    parent: &Path,
    prefix: &str,
    bytes: &[u8],
) -> Result<tempfile::TempPath, ExportTransactionError> {
    let mut temporary = tempfile::Builder::new()
        .prefix(prefix)
        .tempfile_in(parent)
        .map_err(ExportTransactionError::io(parent))?;
    temporary
        .write_all(bytes)
        .and_then(|()| temporary.as_file().sync_all())
        .map_err(ExportTransactionError::io(temporary.path()))?;
    Ok(temporary.into_temp_path())
}

/// Only the last successful AI overwrite is reversible. Keep private, randomly
/// named .bak files for the window's lifetime, not user-controlled sibling names.
pub(crate) struct PreviousExport {
    folder: PathBuf,
    files: [PreviousFile; 2],
}

struct PreviousFile {
    path: PathBuf,
    published: String,
    original: Option<(tempfile::TempPath, String)>,
}

fn verify_file(path: &Path, hash: &str) -> Result<(), ExportTransactionError> {
    if !path.symlink_metadata().is_ok_and(|m| m.is_file())
        || export_target_sha256(path)?.as_deref() != Some(hash)
    {
        return Err(ExportTransactionError::changed(path));
    }
    Ok(())
}

fn verified_copy(
    path: &Path,
    hash: &str,
    mut copy: tempfile::NamedTempFile,
) -> Result<tempfile::TempPath, ExportTransactionError> {
    let mut source = std::fs::File::open(path).map_err(ExportTransactionError::io(path))?;
    std::io::copy(&mut source, &mut copy)
        .and_then(|_| copy.as_file().sync_all())
        .map_err(ExportTransactionError::io(copy.path()))?;
    verify_file(copy.path(), hash)?;
    Ok(copy.into_temp_path())
}

impl PreviousFile {
    fn capture(
        path: &Path,
        before: Option<&str>,
        published: &str,
    ) -> Result<Self, ExportTransactionError> {
        let original = if let Some(hash) = before {
            verify_file(path, hash)?;
            let copy = tempfile::Builder::new()
                .prefix("ketchup-previous-")
                .suffix(".bak")
                .tempfile()
                .map_err(ExportTransactionError::io(path))?;
            Some((verified_copy(path, hash, copy)?, hash.to_owned()))
        } else {
            None
        };
        Ok(Self {
            path: path.to_owned(),
            published: published.to_owned(),
            original,
        })
    }

    fn stage(&self, prefix: &str) -> Result<StagedFile, ExportTransactionError> {
        let parent = export_parent(&self.path);
        let Some((backup, hash)) = &self.original else {
            return Ok(StagedFile {
                temporary: empty_export_temp_path(&self.path, prefix)?,
                hash: None,
            });
        };
        let copy = tempfile::Builder::new()
            .prefix(prefix)
            .tempfile_in(parent)
            .map_err(ExportTransactionError::io(parent))?;
        Ok(StagedFile {
            temporary: verified_copy(backup, hash, copy)?,
            hash: Some(hash.clone()),
        })
    }
}

impl PreviousExport {
    pub(crate) fn primary(&self) -> &Path {
        &self.files[0].path
    }
    pub(crate) fn companion(&self) -> &Path {
        &self.files[1].path
    }

    #[cfg(test)]
    pub(crate) fn backups(&self) -> Vec<PathBuf> {
        self.files
            .iter()
            .filter_map(|file| file.original.as_ref().map(|(path, _)| path.to_path_buf()))
            .collect()
    }

    pub(crate) fn restore(&self) -> Result<(), ExportTransactionError> {
        let [primary, report] = &self.files;
        let folder = export_parent(&primary.path);
        let journal = export_bundle_journal_path(&primary.path)?;
        // Preflight is read-only. In particular, do not run crash recovery on a
        // pending journal or stage either file until all four hashes match.
        if folder
            .canonicalize()
            .map_err(ExportTransactionError::io(folder))?
            != self.folder
            || !matches!(journal.symlink_metadata(), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
        {
            return Err(ExportTransactionError::changed(&primary.path));
        }
        for file in &self.files {
            verify_file(&file.path, &file.published)?;
            if let Some((backup, hash)) = &file.original {
                verify_file(backup, hash)?;
            }
        }
        let expected = ExportBundlePrecondition {
            primary_sha256: Some(primary.published.clone()),
            report_sha256: Some(report.published.clone()),
            client: None,
        };
        let first = primary.stage(".ketchup-export-primary-")?;
        let second = report.stage(".ketchup-export-report-")?;
        publish_pair(&primary.path, first, &report.path, second, &expected)?;
        for file in &self.files {
            if export_target_sha256(&file.path)?.as_ref()
                != file.original.as_ref().map(|(_, hash)| hash)
            {
                return Err(ExportTransactionError::changed(&file.path));
            }
        }
        Ok(())
    }
}

struct StagedFile {
    temporary: tempfile::TempPath,
    hash: Option<String>,
}

pub(crate) fn write_export_bundle(
    primary_path: &Path,
    primary: &[u8],
    report_path: &Path,
    report: &[u8],
    precondition: &ExportBundlePrecondition,
) -> Result<(), ExportTransactionError> {
    let primary_parent = export_parent(primary_path);
    if primary_parent != export_parent(report_path) || primary_path == report_path {
        return Err(ExportTransactionError::PairNotSiblings);
    }
    for path in [primary_path, report_path] {
        if path.is_dir() {
            return Err(ExportTransactionError::NotRegularFile {
                path: path.to_path_buf(),
            });
        }
    }
    recover_export_bundle(primary_path, report_path)?;
    let stage = |prefix: &str, bytes: &[u8]| -> Result<StagedFile, ExportTransactionError> {
        Ok(StagedFile {
            temporary: sealed_temporary(primary_parent, prefix, bytes)?,
            hash: Some(ketchup_model::graph::sha256_hex(bytes)),
        })
    };
    publish_pair(
        primary_path,
        stage(".ketchup-export-primary-", primary)?,
        report_path,
        stage(".ketchup-export-report-", report)?,
        precondition,
    )
}

fn publish_pair(
    primary_path: &Path,
    primary: StagedFile,
    report_path: &Path,
    report: StagedFile,
    precondition: &ExportBundlePrecondition,
) -> Result<(), ExportTransactionError> {
    let primary_parent = export_parent(primary_path);
    let remove = if primary.hash.is_none() {
        Some(CreatedFile::Primary)
    } else if report.hash.is_none() {
        Some(CreatedFile::Report)
    } else {
        None
    };
    let primary_temporary = primary.temporary;
    let report_temporary = report.temporary;
    let primary_backup = precondition
        .primary_sha256
        .as_ref()
        .map(|_| empty_export_temp_path(primary_path, ".ketchup-export-backup-"))
        .transpose()?;
    let report_backup = precondition
        .report_sha256
        .as_ref()
        .map(|_| empty_export_temp_path(report_path, ".ketchup-export-backup-"))
        .transpose()?;
    let journal = ExportBundleJournal {
        schema: EXPORT_BUNDLE_JOURNAL_SCHEMA_V1.to_owned(),
        primary_path_sha256: export_path_identity_sha256(primary_path),
        report_path_sha256: export_path_identity_sha256(report_path),
        primary_temporary_name: export_generated_name(&primary_temporary)?,
        report_temporary_name: export_generated_name(&report_temporary)?,
        primary_backup_name: primary_backup
            .as_deref()
            .map(export_generated_name)
            .transpose()?,
        report_backup_name: report_backup
            .as_deref()
            .map(export_generated_name)
            .transpose()?,
        original_primary_sha256: precondition.primary_sha256.clone(),
        original_report_sha256: precondition.report_sha256.clone(),
        published_primary_sha256: primary
            .hash
            .unwrap_or_else(|| ketchup_model::graph::sha256_hex(&[])),
        published_report_sha256: report
            .hash
            .unwrap_or_else(|| ketchup_model::graph::sha256_hex(&[])),
        remove,
    };
    let undo = if let Some((log, request)) = &precondition.client
        && (precondition.primary_sha256.is_some() || precondition.report_sha256.is_some())
    {
        let pair = PreviousExport {
            folder: primary_parent
                .canonicalize()
                .map_err(ExportTransactionError::io(primary_parent))?,
            files: [
                PreviousFile::capture(
                    primary_path,
                    precondition.primary_sha256.as_deref(),
                    &journal.published_primary_sha256,
                )?,
                PreviousFile::capture(
                    report_path,
                    precondition.report_sha256.as_deref(),
                    &journal.published_report_sha256,
                )?,
            ],
        };
        Some((log, request, pair))
    } else {
        None
    };
    persist_export_journal(primary_path, &journal)?;

    let publish = (|| {
        move_export_target_to_backup(
            primary_path,
            precondition.primary_sha256.as_deref(),
            primary_backup.as_deref(),
        )?;
        move_export_target_to_backup(
            report_path,
            precondition.report_sha256.as_deref(),
            report_backup.as_deref(),
        )?;
        if remove != Some(CreatedFile::Primary) {
            persist_export_temporary(primary_temporary, primary_path)?;
            sync_export_parent(primary_parent)?;
        }
        if remove != Some(CreatedFile::Report) {
            persist_export_temporary(report_temporary, report_path)?;
        }
        sync_export_parent(primary_parent)
    })();
    if let Err(error) = publish {
        return Err(match recover_export_bundle(primary_path, report_path) {
            Ok(()) => error,
            Err(recovery) => ExportTransactionError::unrecovered(error, recovery),
        });
    }
    recover_export_bundle(primary_path, report_path)?;
    if let Some((log, request, pair)) = undo {
        log.remember_pair(request, pair);
    }
    Ok(())
}

fn exact_mesh_export_evidence(bundle: &ExactMeshExport) -> Vec<u8> {
    let mut evidence = b"ketchup.exact-mesh-export.v1".to_vec();
    for artifact in [&bundle.mesh_obj, &bundle.loss_report] {
        evidence.extend_from_slice(&(artifact.len() as u64).to_le_bytes());
        evidence.extend_from_slice(artifact.as_bytes());
    }
    evidence
}

fn write_exact_mesh_export(
    path: &Path,
    bundle: ExactMeshExport,
) -> Result<(), ExportTransactionError> {
    let report_path = path.with_extension("obj.loss.txt");
    let precondition = ExportBundlePrecondition::capture(path, &report_path)?;
    write_export_bundle(
        path,
        bundle.mesh_obj.as_bytes(),
        &report_path,
        bundle.loss_report.as_bytes(),
        &precondition,
    )
}

impl KetchupApp {
    pub fn export_exact_occurrence_mesh_to(
        &mut self,
        instance_path: &InstancePath,
        path: &Path,
    ) -> bool {
        let snapshot = self.document.current();
        let result = (|| {
            let occurrence = snapshot
                .scene_query()
                .into_iter()
                .find(|occurrence| &occurrence.instance_path == instance_path)
                .ok_or(ExportError::NothingToExport {
                    subject: "canonical occurrence at this instance path",
                })?;
            let bundle = self
                .exact
                .results
                .get_render(&snapshot, occurrence.definition_id)
                .ok_or(ExportError::NothingToExport {
                    subject: "unique current visible exact body result",
                })?
                .mesh_export(occurrence.transform);
            self.authorize_path_side_effect(
                HighRiskClass::LossyConversion,
                "export-lossy-obj-with-loss-report",
                "Confirm lossy mesh export",
                "lossy exact-to-mesh conversion",
                path,
                &exact_mesh_export_evidence(&bundle),
            )?;
            Ok::<_, ExportError>(write_exact_mesh_export(path, bundle)?)
        })();
        match result {
            Ok(()) => {
                self.digest = format!(
                    "Exported transformed exact occurrence OBJ with explicit loss report to {}",
                    path.display()
                );
                true
            }
            Err(error) => {
                self.digest = format!("Exact occurrence mesh export blocked: {error}");
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_refusals_name_their_typed_reason_and_keep_the_cause() {
        let directory = tempfile::tempdir().unwrap();
        let primary = directory.path().join("model.step");
        let report = directory.path().join("model.step.loss.txt");

        let error = KetchupApp::validate_homag_mpr_path(Path::new("123456789012.nc")).unwrap_err();
        assert!(matches!(
            error,
            ExportError::Destination { requirement } if requirement.contains(".mpr")
        ));
        assert!(matches!(
            KetchupApp::validate_homag_mpr_path(Path::new("short.mpr")).unwrap_err(),
            ExportError::Destination { .. }
        ));

        let precondition = ExportBundlePrecondition::capture(&primary, &report).unwrap();
        let error =
            write_export_bundle(&primary, b"cad", &primary, b"report", &precondition).unwrap_err();
        assert!(matches!(error, ExportTransactionError::PairNotSiblings));

        std::fs::write(export_bundle_journal_path(&primary).unwrap(), b"{").unwrap();
        let error = ExportError::from(recover_export_bundle(&primary, &report).unwrap_err());
        let ExportError::Transaction(ExportTransactionError::InvalidJournal(
            JournalDefect::Malformed(_),
        )) = &error
        else {
            panic!("a malformed journal must be named, got {error:?}");
        };
        assert!(
            error
                .to_string()
                .starts_with("export recovery journal is malformed")
        );

        let error = ExportError::from(ExportTransactionError::Io {
            path: primary.clone(),
            cause: std::io::Error::other("disk gone"),
        });
        let cause = std::error::Error::source(&error).expect("the I/O error stays the cause");
        assert!(cause.downcast_ref::<std::io::Error>().is_some());

        let mut app = KetchupApp::new();
        assert!(
            app.export_current_profiles_dxf_to(&directory.path().join("plan.svg"))
                .is_err()
        );
        assert!(
            app.digest.contains("an explicit .dxf or .dwg destination"),
            "{}",
            app.digest
        );
    }

    #[test]
    fn export_target_sha256_streams_large_existing_artifact() {
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("large.step");
        let mut file = std::fs::File::create(&target).unwrap();
        for _ in 0..1_000 {
            std::io::Write::write_all(&mut file, &[b'a'; 1_000]).unwrap();
        }
        drop(file);

        assert_eq!(
            export_target_sha256(&target).unwrap().as_deref(),
            Some("cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0")
        );
    }

    #[test]
    fn export_recovery_journal_rejects_actual_bytes_above_limit() {
        let directory = tempfile::tempdir().unwrap();
        let primary = directory.path().join("model.step");
        let report = directory.path().join("model.step.loss.txt");
        let journal = export_bundle_journal_path(&primary).unwrap();
        let mut file = std::fs::File::create(journal).unwrap();
        file.set_len(MAX_EXPORT_BUNDLE_JOURNAL_BYTES + 1).unwrap();
        std::io::Write::write_all(&mut file, b"{").unwrap();
        drop(file);

        let error = recover_export_bundle(&primary, &report).unwrap_err();
        assert!(matches!(
            error,
            ExportTransactionError::InvalidJournal(JournalDefect::Unbounded)
        ));
        assert_eq!(
            error.to_string(),
            "export recovery journal is not a bounded regular file"
        );
    }

    /// Review 2026-10-31 P3: every export left `<file>.ketchup-export-lock`
    /// beside the file it wrote.
    #[test]
    fn an_export_leaves_nothing_beside_the_file() {
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("drawing.svg");
        write_export_artifact_if_unchanged(&target, b"first", None).unwrap();
        let sha256 = export_target_sha256(&target).unwrap().unwrap();
        write_export_artifact_if_unchanged(&target, b"second", Some(&sha256)).unwrap();
        let names: Vec<_> = std::fs::read_dir(directory.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, ["drawing.svg"]);
        // Měchenice MECH-3: nor does an export that is refused.
        assert!(write_export_artifact_if_unchanged(&target, b"third", None).is_err());
        let names: Vec<_> = std::fs::read_dir(directory.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, ["drawing.svg"]);
        assert_eq!(std::fs::read(&target).unwrap(), b"second");
    }

    /// Removing the lock file must not let two exports in at once: one that
    /// waited on a file the export before it removed locks nothing. Each holder
    /// reads a count from a file and writes it back one higher, so two inside
    /// at once lose a count.
    #[test]
    fn exports_hold_the_lock_one_at_a_time_while_lock_files_come_and_go() {
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("drawing.svg");
        let count = directory.path().join("count");
        std::fs::write(&count, "0").unwrap();
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    for _ in 0..50 {
                        let lock = lock_export(&target).unwrap();
                        let seen: u32 = std::fs::read_to_string(&count).unwrap().parse().unwrap();
                        std::fs::write(&count, (seen + 1).to_string()).unwrap();
                        drop(lock);
                    }
                });
            }
        });
        assert_eq!(std::fs::read_to_string(&count).unwrap(), "200");
        assert!(!export_artifact_lock_path(&target).exists());
    }

    #[test]
    fn export_single_artifact_preserves_replacement_after_precondition_check() {
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("drawing.svg");
        std::fs::write(&target, b"authorized original").unwrap();
        let original_sha256 = export_target_sha256(&target).unwrap().unwrap();

        let error = write_export_artifact_if_unchanged_after_compare(
            &target,
            b"ketchup export",
            Some(&original_sha256),
            || {
                let replacement = directory.path().join("replacement.tmp");
                std::fs::write(&replacement, b"external replacement").unwrap();
                std::fs::rename(replacement, &target).unwrap();
            },
        )
        .unwrap_err();

        let ExportTransactionError::OriginalPreserved { path, preserved } = &error else {
            panic!("a replaced target must keep the authorized original, got {error:?}");
        };
        assert_eq!(path, &target);
        assert!(error.to_string().contains("changed concurrently"));
        assert_eq!(std::fs::read(preserved).unwrap(), b"authorized original");
        assert_eq!(std::fs::read(&target).unwrap(), b"external replacement");
        let preserved = std::fs::read_dir(directory.path())
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|path| {
                path.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with(".ketchup-export-backup-")
            })
            .unwrap();
        assert_eq!(std::fs::read(preserved).unwrap(), b"authorized original");
    }

    #[test]
    fn export_backup_move_preserves_replacement_after_precondition_check() {
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("model.step");
        std::fs::write(&target, b"authorized original").unwrap();
        let original_sha256 = export_target_sha256(&target).unwrap().unwrap();
        let backup = empty_export_temp_path(&target, ".ketchup-export-backup-").unwrap();
        let backup_path = backup.to_path_buf();

        let error = move_export_target_to_backup_after_compare(
            &target,
            Some(&original_sha256),
            Some(&backup_path),
            || {
                let replacement = directory.path().join("replacement.tmp");
                std::fs::write(&replacement, b"external replacement").unwrap();
                std::fs::rename(replacement, &target).unwrap();
            },
        )
        .unwrap_err();

        assert!(matches!(
            &error,
            ExportTransactionError::TargetChanged { path } if path == &target
        ));
        assert_eq!(std::fs::read(&target).unwrap(), b"external replacement");
        assert!(!backup_path.exists());
    }

    #[test]
    fn export_rollback_preserves_concurrent_destination_and_original_backup() {
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("model.step");
        std::fs::write(&target, b"original").unwrap();
        let original_sha256 = export_target_sha256(&target).unwrap().unwrap();
        let backup = empty_export_temp_path(&target, ".ketchup-export-backup-").unwrap();
        let backup_path = backup.to_path_buf();
        move_export_target_to_backup(&target, Some(&original_sha256), Some(&backup_path)).unwrap();
        std::fs::write(&target, b"concurrent writer").unwrap();

        let error = recover_export_target(
            &target,
            Some(&backup_path),
            Some(&original_sha256),
            Some(&ketchup_model::graph::sha256_hex(b"intended export")),
        )
        .unwrap_err();

        assert!(matches!(
            &error,
            ExportTransactionError::TargetChanged { path } if path == &target
        ));
        assert_eq!(std::fs::read(&target).unwrap(), b"concurrent writer");
        assert_eq!(std::fs::read(backup_path).unwrap(), b"original");
    }

    #[test]
    fn export_rollback_replaces_only_its_own_published_artifact() {
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("model.step");
        std::fs::write(&target, b"original").unwrap();
        let original_sha256 = export_target_sha256(&target).unwrap().unwrap();
        let backup = empty_export_temp_path(&target, ".ketchup-export-backup-").unwrap();
        let backup_path = backup.to_path_buf();
        move_export_target_to_backup(&target, Some(&original_sha256), Some(&backup_path)).unwrap();
        let published = b"ketchup export";
        std::fs::write(&target, published).unwrap();
        let published_sha256 = ketchup_model::graph::sha256_hex(published);

        recover_export_target(
            &target,
            Some(&backup_path),
            Some(&original_sha256),
            Some(&published_sha256),
        )
        .unwrap();

        assert_eq!(std::fs::read(&target).unwrap(), b"original");
        assert!(!backup_path.exists());
    }

    #[test]
    fn exact_mesh_export_failure_does_not_partially_replace_existing_artifact() {
        let directory = tempfile::tempdir().unwrap();
        let mesh_path = directory.path().join("protected.obj");
        let report_path = mesh_path.with_extension("obj.loss.txt");
        std::fs::write(&mesh_path, b"existing mesh").unwrap();
        std::fs::create_dir(&report_path).unwrap();

        let error = write_exact_mesh_export(
            &mesh_path,
            ExactMeshExport {
                mesh_obj: "replacement mesh".to_owned(),
                loss_report: "replacement report".to_owned(),
            },
        )
        .unwrap_err();

        // Unix opens the directory and finds it is not a file; Windows refuses to open it.
        assert!(matches!(
            &error,
            ExportTransactionError::NotRegularFile { path }
                | ExportTransactionError::Io { path, .. } if path == &report_path
        ));
        assert_eq!(std::fs::read(&mesh_path).unwrap(), b"existing mesh");
        assert!(report_path.is_dir());
    }

    fn staged_export_restart_journal(
        primary_path: &Path,
        report_path: &Path,
        original_primary: &[u8],
        original_report: &[u8],
        published_primary: &[u8],
        published_report: &[u8],
    ) -> ExportBundleJournal {
        ExportBundleJournal {
            schema: EXPORT_BUNDLE_JOURNAL_SCHEMA_V1.to_owned(),
            primary_path_sha256: export_path_identity_sha256(primary_path),
            report_path_sha256: export_path_identity_sha256(report_path),
            primary_temporary_name: ".ketchup-export-primary-restart".to_owned(),
            report_temporary_name: ".ketchup-export-report-restart".to_owned(),
            primary_backup_name: Some(".ketchup-export-backup-primary-restart".to_owned()),
            report_backup_name: Some(".ketchup-export-backup-report-restart".to_owned()),
            original_primary_sha256: Some(ketchup_model::graph::sha256_hex(original_primary)),
            original_report_sha256: Some(ketchup_model::graph::sha256_hex(original_report)),
            published_primary_sha256: ketchup_model::graph::sha256_hex(published_primary),
            published_report_sha256: ketchup_model::graph::sha256_hex(published_report),
            remove: None,
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum RestoreStop {
        Journal,
        PrimaryBackedUp,
        BothBackedUp,
        Published,
    }

    fn interrupt_ai_restore(dir: &Path, remove: CreatedFile, stop: RestoreStop) -> [PathBuf; 2] {
        let paths = [dir.join("model.dxf"), dir.join("model.dxf.loss.txt")];
        let [primary, report] = &paths;
        let ai = (b"AI drawing", b"AI report");
        std::fs::write(primary, ai.0).unwrap();
        std::fs::write(report, ai.1).unwrap();
        // The missing pre-export file has an empty digest placeholder but no staged file.
        let (drawing, loss): (&[u8], &[u8]) = match remove {
            CreatedFile::Primary => (b"", b"old report"),
            CreatedFile::Report => (b"old drawing", b""),
        };
        let mut journal = staged_export_restart_journal(primary, report, ai.0, ai.1, drawing, loss);
        journal.remove = Some(remove);
        let (temporary, target, bytes) = match remove {
            CreatedFile::Primary => (&journal.report_temporary_name, report, loss),
            CreatedFile::Report => (&journal.primary_temporary_name, primary, drawing),
        };
        let staged = dir.join(temporary);
        std::fs::write(&staged, bytes).unwrap();
        persist_export_journal(primary, &journal).unwrap();
        if stop == RestoreStop::Journal {
            return paths;
        }
        std::fs::rename(primary, dir.join(journal.primary_backup_name.unwrap())).unwrap();
        if stop == RestoreStop::PrimaryBackedUp {
            return paths;
        }
        std::fs::rename(report, dir.join(journal.report_backup_name.unwrap())).unwrap();
        if stop == RestoreStop::Published {
            std::fs::rename(staged, target).unwrap();
        }
        paths
    }

    #[test]
    fn export_bundle_restart_replays_one_file_ai_restore_only_once() {
        for remove in [CreatedFile::Primary, CreatedFile::Report] {
            for stop in [
                RestoreStop::Journal,
                RestoreStop::PrimaryBackedUp,
                RestoreStop::BothBackedUp,
                RestoreStop::Published,
            ] {
                let dir = tempfile::tempdir().unwrap();
                let [primary, report] = interrupt_ai_restore(dir.path(), remove, stop);
                for _ in 0..2 {
                    recover_export_bundle(&primary, &report).unwrap();
                    let count = std::fs::read_dir(dir.path()).unwrap().count();
                    if stop != RestoreStop::Published {
                        assert_eq!(std::fs::read(&primary).unwrap(), b"AI drawing");
                        assert_eq!(std::fs::read(&report).unwrap(), b"AI report");
                        assert_eq!(count, 2);
                    } else {
                        match remove {
                            CreatedFile::Primary => {
                                assert!(!primary.try_exists().unwrap());
                                assert_eq!(std::fs::read(&report).unwrap(), b"old report");
                            }
                            CreatedFile::Report => {
                                assert_eq!(std::fs::read(&primary).unwrap(), b"old drawing");
                                assert!(!report.try_exists().unwrap());
                            }
                        }
                        assert_eq!(count, 1);
                    }
                }
                eprintln!("remove={remove:?} stop={stop:?}: exact contents and names twice");
            }
        }
    }

    #[test]
    fn export_bundle_restart_refuses_later_edits_to_either_ai_restore_target() {
        for remove in [CreatedFile::Primary, CreatedFile::Report] {
            for stop in [RestoreStop::BothBackedUp, RestoreStop::Published] {
                for edited in [CreatedFile::Primary, CreatedFile::Report] {
                    let dir = tempfile::tempdir().unwrap();
                    let [primary, report] = interrupt_ai_restore(dir.path(), remove, stop);
                    let changed = match edited {
                        CreatedFile::Primary => &primary,
                        CreatedFile::Report => &report,
                    };
                    std::fs::write(changed, b"later user edit").unwrap();
                    let snapshot = || {
                        std::fs::read_dir(dir.path())
                            .unwrap()
                            .map(|entry| {
                                let path = entry.unwrap().path();
                                let bytes = std::fs::read(&path).unwrap();
                                (path, bytes)
                            })
                            .collect::<std::collections::BTreeMap<_, _>>()
                    };
                    let before = snapshot();
                    for _ in 0..2 {
                        let error = recover_export_bundle(&primary, &report).unwrap_err();
                        assert!(matches!(
                            error,
                            ExportTransactionError::TargetChanged { path } if &path == changed
                        ));
                        assert_eq!(snapshot(), before);
                    }
                    eprintln!(
                        "remove={remove:?} stop={stop:?} edit={edited:?}: refused twice, unchanged"
                    );
                }
            }
        }
    }

    #[test]
    fn export_bundle_restart_rolls_back_a_partially_published_pair() {
        let directory = tempfile::tempdir().unwrap();
        let primary_path = directory.path().join("model.step");
        let report_path = directory.path().join("model.step.loss.txt");
        let original_primary = b"original CAD";
        let original_report = b"original loss report";
        let published_primary = b"new CAD";
        let published_report = b"new loss report";
        std::fs::write(&primary_path, original_primary).unwrap();
        std::fs::write(&report_path, original_report).unwrap();
        let journal = staged_export_restart_journal(
            &primary_path,
            &report_path,
            original_primary,
            original_report,
            published_primary,
            published_report,
        );
        let primary_temporary = directory.path().join(&journal.primary_temporary_name);
        let report_temporary = directory.path().join(&journal.report_temporary_name);
        let primary_backup = directory
            .path()
            .join(journal.primary_backup_name.as_deref().unwrap());
        let report_backup = directory
            .path()
            .join(journal.report_backup_name.as_deref().unwrap());
        std::fs::write(&primary_temporary, published_primary).unwrap();
        std::fs::write(&report_temporary, published_report).unwrap();
        persist_export_journal(&primary_path, &journal).unwrap();
        std::fs::rename(&primary_path, &primary_backup).unwrap();
        std::fs::rename(&report_path, &report_backup).unwrap();
        std::fs::rename(&primary_temporary, &primary_path).unwrap();

        recover_export_bundle(&primary_path, &report_path).unwrap();

        assert_eq!(std::fs::read(&primary_path).unwrap(), original_primary);
        assert_eq!(std::fs::read(&report_path).unwrap(), original_report);
        for path in [
            export_bundle_journal_path(&primary_path).unwrap(),
            primary_temporary,
            report_temporary,
            primary_backup,
            report_backup,
        ] {
            assert!(!path.exists(), "recovery residue: {}", path.display());
        }
    }

    #[test]
    fn export_bundle_restart_commits_a_fully_published_pair() {
        let directory = tempfile::tempdir().unwrap();
        let primary_path = directory.path().join("model.iges");
        let report_path = directory.path().join("model.iges.loss.txt");
        let original_primary = b"original CAD";
        let original_report = b"original loss report";
        let published_primary = b"new CAD";
        let published_report = b"new loss report";
        std::fs::write(&primary_path, original_primary).unwrap();
        std::fs::write(&report_path, original_report).unwrap();
        let journal = staged_export_restart_journal(
            &primary_path,
            &report_path,
            original_primary,
            original_report,
            published_primary,
            published_report,
        );
        let primary_temporary = directory.path().join(&journal.primary_temporary_name);
        let report_temporary = directory.path().join(&journal.report_temporary_name);
        let primary_backup = directory
            .path()
            .join(journal.primary_backup_name.as_deref().unwrap());
        let report_backup = directory
            .path()
            .join(journal.report_backup_name.as_deref().unwrap());
        std::fs::write(&primary_temporary, published_primary).unwrap();
        std::fs::write(&report_temporary, published_report).unwrap();
        persist_export_journal(&primary_path, &journal).unwrap();
        std::fs::rename(&primary_path, &primary_backup).unwrap();
        std::fs::rename(&report_path, &report_backup).unwrap();
        std::fs::rename(&primary_temporary, &primary_path).unwrap();
        std::fs::rename(&report_temporary, &report_path).unwrap();

        recover_export_bundle(&primary_path, &report_path).unwrap();

        assert_eq!(std::fs::read(&primary_path).unwrap(), published_primary);
        assert_eq!(std::fs::read(&report_path).unwrap(), published_report);
        for path in [
            export_bundle_journal_path(&primary_path).unwrap(),
            primary_temporary,
            report_temporary,
            primary_backup,
            report_backup,
        ] {
            assert!(!path.exists(), "recovery residue: {}", path.display());
        }
    }

    #[test]
    fn export_bundle_restart_refuses_concurrent_change_before_recovery_mutation() {
        let directory = tempfile::tempdir().unwrap();
        let primary_path = directory.path().join("model.dxf");
        let report_path = directory.path().join("model.dxf.loss.txt");
        let original_primary = b"original CAD";
        let original_report = b"original loss report";
        let published_primary = b"new CAD";
        let published_report = b"new loss report";
        std::fs::write(&primary_path, original_primary).unwrap();
        std::fs::write(&report_path, original_report).unwrap();
        let journal = staged_export_restart_journal(
            &primary_path,
            &report_path,
            original_primary,
            original_report,
            published_primary,
            published_report,
        );
        let primary_temporary = directory.path().join(&journal.primary_temporary_name);
        let report_temporary = directory.path().join(&journal.report_temporary_name);
        let primary_backup = directory
            .path()
            .join(journal.primary_backup_name.as_deref().unwrap());
        let report_backup = directory
            .path()
            .join(journal.report_backup_name.as_deref().unwrap());
        std::fs::write(&primary_temporary, published_primary).unwrap();
        std::fs::write(&report_temporary, published_report).unwrap();
        persist_export_journal(&primary_path, &journal).unwrap();
        std::fs::rename(&primary_path, &primary_backup).unwrap();
        std::fs::rename(&report_path, &report_backup).unwrap();
        std::fs::rename(&primary_temporary, &primary_path).unwrap();
        std::fs::write(&report_path, b"concurrent writer").unwrap();

        let error = recover_export_bundle(&primary_path, &report_path).unwrap_err();

        assert!(matches!(
            &error,
            ExportTransactionError::TargetChanged { path } if path == &report_path
        ));
        assert_eq!(std::fs::read(&primary_path).unwrap(), published_primary);
        assert_eq!(std::fs::read(&report_path).unwrap(), b"concurrent writer");
        assert_eq!(std::fs::read(&primary_backup).unwrap(), original_primary);
        assert_eq!(std::fs::read(&report_backup).unwrap(), original_report);
        assert!(export_bundle_journal_path(&primary_path).unwrap().exists());
    }
}
