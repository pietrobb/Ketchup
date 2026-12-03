//! One sealed import source shared by every import format: the read, the seal taken
//! when the user picks the file, and the checks that make an import publish exactly what the
//! user reviewed. Every failure names its format and keeps its cause.

use super::*;
use ketchup_model::import::{StlImportError, max_stl_source_bytes};
use ketchup_model::underlay::raster::RasterFormat;
use std::io::{Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, Ordering};

/// The picked source bytes sealed against the document revision they were reviewed for.
/// `unit` carries the format's own review choice (the declared length unit for STL and DXF).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ImportSourcePlan<U = ()> {
    pub(crate) format: ImportFormat,
    pub(crate) path: PathBuf,
    pub(crate) source: Vec<u8>,
    pub(crate) unit: U,
    pub(crate) document_id: DocumentId,
    pub(crate) revision_id: u64,
    pub(crate) canonical_digest: String,
    pub(crate) source_sha256: [u8; 32],
    pub(crate) source_byte_len: u64,
}

impl<U> ImportSourcePlan<U> {
    pub(crate) fn seal(
        format: ImportFormat,
        path: PathBuf,
        source: Vec<u8>,
        unit: U,
        snapshot: &Snapshot,
    ) -> Self {
        Self {
            format,
            path,
            source_sha256: sha256_bytes(&source),
            source_byte_len: source.len() as u64,
            source,
            unit,
            document_id: snapshot.document_id(),
            revision_id: snapshot.revision_id(),
            canonical_digest: snapshot.canonical_digest(),
        }
    }

    pub(crate) fn error(&self, failure: ImportFailure) -> ImportError {
        ImportError {
            format: self.format.into(),
            failure,
        }
    }

    pub(crate) fn failed(&self, cause: impl Into<BoxedCause>) -> ImportError {
        self.error(ImportFailure::Failed(cause.into()))
    }

    /// Requires the seal to still describe the active document and its own bytes; returns the
    /// source file name every planner records in the import receipt.
    pub(crate) fn verify_seal(&self, snapshot: &Snapshot) -> Result<&str, ImportError> {
        if snapshot.document_id() != self.document_id
            || snapshot.revision_id() != self.revision_id
            || snapshot.canonical_digest() != self.canonical_digest
        {
            return Err(self.error(ImportFailure::ReviewStale));
        }
        if self.source.len() as u64 != self.source_byte_len
            || sha256_bytes(&self.source) != self.source_sha256
        {
            return Err(self.error(ImportFailure::SealBroken));
        }
        self.path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| self.error(ImportFailure::SourceNameNotUtf8))
    }

    /// Reads the file again at publication and requires the reviewed bytes.
    pub(crate) fn reread_unchanged(&self) -> Result<Vec<u8>, ImportError> {
        let source = read_import_source(self.format, &self.path)?;
        if source.len() as u64 != self.source_byte_len
            || sha256_bytes(&source) != self.source_sha256
            || source != self.source
        {
            return Err(self.error(ImportFailure::SourceChanged));
        }
        Ok(source)
    }
}

/// Reads the whole file. Each reader bounds what it allocates by the bytes the file holds
/// and by its own count limits; an STL larger than any the parser accepts is refused
/// before it is read (review 2026-12-02 R1202ac-STL-1300).
pub(crate) fn read_import_source(
    format: ImportFormat,
    path: &Path,
) -> Result<Vec<u8>, ImportError> {
    read_import_source_until(format, path, &AtomicBool::new(false))
}

/// The bytes read between two looks at whether the read was cancelled.
const READ_CANCEL_STRIDE: u64 = 16 * 1024 * 1024;

/// [`read_import_source`] that stops soon after `cancelled` is set.
pub(crate) fn read_import_source_until(
    format: ImportFormat,
    path: &Path,
    cancelled: &AtomicBool,
) -> Result<Vec<u8>, ImportError> {
    let failed = |cause: std::io::Error| ImportError::failed(format, cause);
    let mut file = std::fs::File::open(path).map_err(failed)?;
    let length = file.metadata().map_err(failed)?.len();
    let limit = if format == ImportFormat::Stl {
        let mut head = Vec::new();
        (&mut file).take(5).read_to_end(&mut head).map_err(failed)?;
        file.seek(SeekFrom::Start(0)).map_err(failed)?;
        let limit = max_stl_source_bytes(&head);
        if length > limit {
            return Err(ImportError::failed(
                format,
                StlImportError::SourceTooLarge {
                    bytes: length,
                    limit,
                },
            ));
        }
        limit
    } else {
        u64::MAX
    };
    let mut source = Vec::with_capacity(usize::try_from(length).unwrap_or(0));
    let mut file = file.take(limit);
    loop {
        if cancelled.load(Ordering::Relaxed) {
            return Err(ImportError::failed(
                format,
                "reading the file was cancelled",
            ));
        }
        let read = (&mut file)
            .take(READ_CANCEL_STRIDE)
            .read_to_end(&mut source)
            .map_err(failed)?;
        if read == 0 {
            return Ok(source);
        }
    }
}

pub(crate) type BoxedCause = Box<dyn std::error::Error + Send + Sync>;

/// What one import reads: a file of an import format, or an image read as an underlay
/// (MECH-10(a)), which is no drawing and names itself so.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ImportKind {
    File(ImportFormat),
    Image(RasterFormat),
}

impl From<ImportFormat> for ImportKind {
    fn from(format: ImportFormat) -> Self {
        Self::File(format)
    }
}

impl std::fmt::Display for ImportKind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::File(format) => format.fmt(formatter),
            Self::Image(RasterFormat::Png) => formatter.write_str("PNG image"),
            Self::Image(RasterFormat::Jpeg) => formatter.write_str("JPEG image"),
        }
    }
}

/// Why one import of one format was refused.
#[derive(Debug)]
pub(crate) struct ImportError {
    pub(crate) format: ImportKind,
    pub(crate) failure: ImportFailure,
}

impl ImportError {
    pub(crate) fn failed(format: impl Into<ImportKind>, cause: impl Into<BoxedCause>) -> Self {
        Self {
            format: format.into(),
            failure: ImportFailure::Failed(cause.into()),
        }
    }
}

#[derive(Debug)]
pub(crate) enum ImportFailure {
    /// The document changed after the review was prepared, or the review was invalidated.
    ReviewStale,
    /// The review still reports an error or awaits a required confirmation.
    ReviewIncomplete,
    /// The sealed bytes no longer match their recorded identity.
    SealBroken,
    SourceNameNotUtf8,
    /// The file on disk differs from the bytes that were reviewed.
    SourceChanged,
    /// Re-deriving the review, proposal or stored source no longer gives what was previewed.
    ReviewChanged,
    /// A reader, parser, worker or document step refused; its error is the cause.
    Failed(BoxedCause),
}

impl std::fmt::Display for ImportError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let format = self.format;
        match &self.failure {
            ImportFailure::ReviewStale => {
                write!(
                    formatter,
                    "{format} import review is stale for the active document"
                )
            }
            ImportFailure::ReviewIncomplete => {
                write!(formatter, "{format} import review is incomplete")
            }
            ImportFailure::SealBroken => {
                write!(
                    formatter,
                    "sealed {format} source identity does not match its bytes"
                )
            }
            ImportFailure::SourceNameNotUtf8 => {
                write!(formatter, "{format} source name is not valid UTF-8")
            }
            ImportFailure::SourceChanged => write!(
                formatter,
                "{format} source changed after it was selected for review"
            ),
            ImportFailure::ReviewChanged => write!(
                formatter,
                "{format} review, proposal or stored source changed after preview"
            ),
            ImportFailure::Failed(cause) => cause.fmt(formatter),
        }
    }
}

impl std::error::Error for ImportError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match &self.failure {
            ImportFailure::Failed(cause) => cause.source(),
            _ => None,
        }
    }
}

impl KetchupApp {
    /// Reports one finished import in the action digest; a refusal names its typed reason.
    /// After an import the view frames the whole document. The result is passed on.
    pub(crate) fn report_import_outcome(
        &mut self,
        source: &ImportSourcePlan<impl Sized>,
        result: Result<(), ImportError>,
    ) -> Result<(), ImportError> {
        match &result {
            Ok(()) => {
                self.frame_after_import();
                self.digest = self.catalog.format(
                    &format!(
                        "digest-imported-{}",
                        import_catalog_key(source.format.into())
                    ),
                    &BTreeMap::from([("path", source.path.display().to_string())]),
                );
            }
            Err(error) => self.report_import_failure(&source.path, error),
        }
        result
    }

    pub(crate) fn report_import_failure(&mut self, path: &Path, error: &ImportError) {
        self.digest = self.catalog.format(
            &format!("error-import-{}", import_catalog_key(error.format)),
            &BTreeMap::from([
                ("path", path.display().to_string()),
                ("reason", error.to_string()),
            ]),
        );
    }
}

const fn import_catalog_key(format: ImportKind) -> &'static str {
    match format {
        ImportKind::File(ImportFormat::Stl) => "stl",
        ImportKind::File(ImportFormat::Dxf) => "dxf",
        ImportKind::File(ImportFormat::Step) => "step",
        ImportKind::File(ImportFormat::Iges) => "iges",
        ImportKind::File(ImportFormat::SketchupScene) => "sketchup-scene",
        ImportKind::File(ImportFormat::Glb) => "glb",
        ImportKind::Image(_) => "image",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_import_refusal_names_its_format_its_typed_reason_and_keeps_its_cause() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("part.glb");
        std::fs::write(&path, b"reviewed").unwrap();
        let snapshot = DocumentStore::new().current();
        let source = read_import_source(ImportFormat::Glb, &path).unwrap();
        let plan = ImportSourcePlan::seal(ImportFormat::Glb, path.clone(), source, (), &snapshot);
        assert_eq!(plan.verify_seal(&snapshot).unwrap(), "part.glb");
        assert_eq!(plan.reread_unchanged().unwrap(), b"reviewed");

        let mut stale = plan.clone();
        stale.revision_id += 1;
        let error = stale.verify_seal(&snapshot).unwrap_err();
        assert!(matches!(error.failure, ImportFailure::ReviewStale));
        assert_eq!(
            error.to_string(),
            "GLB import review is stale for the active document"
        );

        let mut broken = plan.clone();
        broken.source.push(0);
        let error = broken.verify_seal(&snapshot).unwrap_err();
        assert!(matches!(error.failure, ImportFailure::SealBroken));

        std::fs::write(&path, b"replaced").unwrap();
        let error = plan.reread_unchanged().unwrap_err();
        assert!(matches!(error.failure, ImportFailure::SourceChanged));
        assert_eq!(
            error.to_string(),
            "GLB source changed after it was selected for review"
        );

        // Past the 8 MiB the DXF reader once refused, read whole and not refused for its size.
        let large = directory.path().join("large.dxf");
        let large_len = 8 * 1024 * 1024 + 1;
        std::fs::File::create(&large)
            .unwrap()
            .set_len(large_len)
            .unwrap();
        let source = read_import_source(ImportFormat::Dxf, &large).unwrap();
        assert_eq!(source.len() as u64, large_len);

        let error = read_import_source(ImportFormat::Step, &directory.path().join("missing.step"))
            .unwrap_err();
        let ImportFailure::Failed(cause) = &error.failure else {
            panic!("a missing file must keep its I/O error, got {error:?}");
        };
        assert!(cause.downcast_ref::<std::io::Error>().is_some());
    }

    /// Review 2026-12-02 R1202ac-STL-1300: a binary STL one byte past the most any binary
    /// STL can hold is refused for its size before it is read; a smaller one is read whole;
    /// a cancelled read stops.
    #[test]
    fn an_stl_too_large_to_be_one_is_refused_before_it_is_read_and_a_read_can_be_cancelled() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("huge.stl");
        // As many bytes as the most triangles a binary STL may hold; an ASCII one (10 GB,
        // too large to write here) of the most lines of the longest the parser reads.
        let limit = max_stl_source_bytes(b"\x00");
        assert_eq!(
            limit,
            84 + 50 * ketchup_model::tolerance::limits::MESH_TRIANGLES as u64
        );
        assert_eq!(
            max_stl_source_bytes(b"solid huge"),
            (ketchup_model::tolerance::limits::MESH_TRIANGLES as u64 * 8 + 2) * 130
        );
        std::fs::File::create(&path)
            .unwrap()
            .set_len(limit + 1)
            .unwrap();
        let error = read_import_source(ImportFormat::Stl, &path).unwrap_err();
        let ImportFailure::Failed(cause) = &error.failure else {
            panic!("{error:?}");
        };
        assert_eq!(
            cause.downcast_ref::<StlImportError>(),
            Some(&StlImportError::SourceTooLarge {
                bytes: limit + 1,
                limit
            }),
            "{error}"
        );
        std::fs::write(&path, b"solid small\nendsolid small\n").unwrap();
        assert_eq!(
            read_import_source(ImportFormat::Stl, &path).unwrap(),
            b"solid small\nendsolid small\n"
        );
        let cancelled = AtomicBool::new(true);
        let error = read_import_source_until(ImportFormat::Stl, &path, &cancelled).unwrap_err();
        assert!(error.to_string().contains("cancelled"), "{error}");
    }
}
