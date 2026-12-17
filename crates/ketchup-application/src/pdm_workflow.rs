use ketchup_model::document::Snapshot;
use ketchup_model::persistence::ContainerData;
use ketchup_pdm::local::{
    LocalPdmError, ReleaseAudit, ReleaseCancel, ReleaseCatalogEntry, ReleaseComparison,
    ReleaseDependencyInput, ReleaseManifest, VerifiedRelease, compare_releases_until,
    create_child_release_with_container, create_release_with_container, open_release_until,
    release_catalog_until,
};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};

const RUNNING: u8 = 0;
const CANCELLED: u8 = 1;
const WRITING: u8 = 2;

/// The cancel of a PDM operation on another thread. A cancel and the release
/// claiming its write race for one atomic state and exactly one wins: a
/// cancelled release leaves no file, and a release that is written was not
/// cancelled (review 2026-11-26 R1126ac §6.4).
#[derive(Debug, Default)]
pub struct PdmCancel(AtomicU8);

impl PdmCancel {
    /// Stops the operation. `false` when its release was already claimed: it
    /// is then written and returned, and the cancel changed nothing.
    pub fn cancel(&self) -> bool {
        match self
            .0
            .compare_exchange(RUNNING, CANCELLED, Ordering::AcqRel, Ordering::Acquire)
        {
            Ok(_) => true,
            Err(state) => state == CANCELLED,
        }
    }

    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire) == CANCELLED
    }

    /// Claims the release's write; `false` when it was cancelled first.
    fn claim_write(&self) -> bool {
        self.0
            .compare_exchange(RUNNING, WRITING, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PdmSourceIdentity {
    pub revision: u64,
    pub canonical_digest: String,
    pub mutation_epoch: u64,
}

impl PdmSourceIdentity {
    #[must_use]
    pub fn observed(snapshot: &Snapshot, mutation_epoch: u64) -> Self {
        Self {
            revision: snapshot.revision_id(),
            canonical_digest: snapshot.canonical_digest(),
            mutation_epoch,
        }
    }
}

#[derive(Clone)]
pub struct PdmDocumentState {
    snapshot: Snapshot,
    mutation_epoch: u64,
}

impl PdmDocumentState {
    #[must_use]
    pub fn observed(snapshot: Snapshot, mutation_epoch: u64) -> Self {
        Self {
            snapshot,
            mutation_epoch,
        }
    }

    #[must_use]
    pub fn source_identity(&self) -> PdmSourceIdentity {
        PdmSourceIdentity::observed(&self.snapshot, self.mutation_epoch)
    }

    #[must_use]
    pub fn snapshot(&self) -> &Snapshot {
        &self.snapshot
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PdmCreateReleaseRequest {
    pub repository: PathBuf,
    pub parent_release_id: Option<String>,
    pub dependencies: Vec<ReleaseDependencyInput>,
    pub audit: ReleaseAudit,
}

#[derive(Debug)]
pub enum PdmWorkflowError {
    ConfirmationRequired,
    Cancelled,
    StaleState,
    Core(LocalPdmError),
}

impl std::fmt::Display for PdmWorkflowError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ConfirmationRequired => formatter
                .write_str("creating an immutable PDM release requires explicit confirmation"),
            Self::Cancelled => formatter.write_str("local PDM operation was cancelled"),
            Self::StaleState => {
                formatter.write_str("local PDM request no longer matches the current document")
            }
            Self::Core(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for PdmWorkflowError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Core(error) => Some(error),
            _ => None,
        }
    }
}

impl From<LocalPdmError> for PdmWorkflowError {
    fn from(error: LocalPdmError) -> Self {
        match error {
            LocalPdmError::StaleSnapshot => Self::StaleState,
            LocalPdmError::Cancelled => Self::Cancelled,
            error => Self::Core(error),
        }
    }
}

#[derive(Default)]
pub struct LocalPdmWorkflow;

impl LocalPdmWorkflow {
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    pub fn create(
        &self,
        current: &PdmDocumentState,
        container_data: &ContainerData,
        source: &PdmSourceIdentity,
        request: &PdmCreateReleaseRequest,
        confirmed: bool,
        cancelled: &PdmCancel,
    ) -> Result<ReleaseManifest, PdmWorkflowError> {
        if !confirmed {
            return Err(PdmWorkflowError::ConfirmationRequired);
        }
        ensure_current(current, source)?;
        let stop = || cancelled.is_cancelled();
        let write = || cancelled.claim_write();
        let cancel = ReleaseCancel {
            stop: &stop,
            write: &write,
        };
        let snapshot = &current.snapshot;
        let expected = (source.revision, source.canonical_digest.as_str());
        // A cancel that comes once the release is claimed is refused by
        // `PdmCancel::cancel`: the release is written and returned.
        let manifest = match request.parent_release_id.as_deref() {
            Some(parent_release_id) => create_child_release_with_container(
                &request.repository,
                parent_release_id,
                (snapshot, container_data),
                expected,
                &request.dependencies,
                request.audit.clone(),
                cancel,
            ),
            None => create_release_with_container(
                &request.repository,
                (snapshot, container_data),
                expected,
                &request.dependencies,
                request.audit.clone(),
                cancel,
            ),
        }?;
        Ok(manifest)
    }

    pub fn open(
        &self,
        current: &PdmDocumentState,
        source: &PdmSourceIdentity,
        repository: impl AsRef<Path>,
        release_id: &str,
        cancelled: &PdmCancel,
    ) -> Result<VerifiedRelease, PdmWorkflowError> {
        ensure_current(current, source)?;
        let release = open_release_until(repository, release_id, &|| cancelled.is_cancelled())?;
        ensure_not_cancelled(cancelled)?;
        Ok(release)
    }

    pub fn catalog(
        &self,
        current: &PdmDocumentState,
        source: &PdmSourceIdentity,
        repository: impl AsRef<Path>,
        cancelled: &PdmCancel,
    ) -> Result<Vec<ReleaseCatalogEntry>, PdmWorkflowError> {
        ensure_current(current, source)?;
        let catalog = release_catalog_until(repository, &|| cancelled.is_cancelled())?;
        ensure_not_cancelled(cancelled)?;
        Ok(catalog)
    }

    pub fn compare(
        &self,
        current: &PdmDocumentState,
        source: &PdmSourceIdentity,
        repository: impl AsRef<Path>,
        left_release_id: &str,
        right_release_id: &str,
        cancelled: &PdmCancel,
    ) -> Result<ReleaseComparison, PdmWorkflowError> {
        ensure_current(current, source)?;
        let comparison =
            compare_releases_until(repository, left_release_id, right_release_id, &|| {
                cancelled.is_cancelled()
            })?;
        ensure_not_cancelled(cancelled)?;
        Ok(comparison)
    }
}

fn ensure_current(
    current: &PdmDocumentState,
    source: &PdmSourceIdentity,
) -> Result<(), PdmWorkflowError> {
    if current.snapshot.revision_id() != source.revision
        || current.snapshot.canonical_digest() != source.canonical_digest
        || current.mutation_epoch != source.mutation_epoch
    {
        return Err(PdmWorkflowError::StaleState);
    }
    Ok(())
}

fn ensure_not_cancelled(cancelled: &PdmCancel) -> Result<(), PdmWorkflowError> {
    if cancelled.is_cancelled() {
        return Err(PdmWorkflowError::Cancelled);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ketchup_model::document::DocumentStore;

    #[test]
    fn undo_aba_cannot_revive_reviewed_release_authority() {
        use ketchup_model::document::{CanonicalCommand, CommandBatch, DefinitionId};

        let mut document = DocumentStore::new();
        document
            .apply_batch(&CommandBatch::new(vec![
                CanonicalCommand::CreateDefinition {
                    id: DefinitionId(1),
                    name: "Reviewed part".into(),
                },
            ]))
            .unwrap();
        let reviewed = document.current();
        let reviewed_epoch = document.mutation_epoch();
        let source = PdmSourceIdentity::observed(&reviewed, reviewed_epoch);

        document
            .apply_batch(&CommandBatch::new(vec![
                CanonicalCommand::CreateDefinition {
                    id: DefinitionId(2),
                    name: "Changed part".into(),
                },
            ]))
            .unwrap();
        document.undo().unwrap();
        let restored = document.current();
        assert_eq!(restored.revision_id(), reviewed.revision_id());
        assert_eq!(restored.canonical_digest(), reviewed.canonical_digest());
        assert_ne!(document.mutation_epoch(), reviewed_epoch);

        let directory = tempfile::tempdir().unwrap();
        let repository = directory.path().join("repository");
        let current = PdmDocumentState::observed(restored, document.mutation_epoch());
        let result = LocalPdmWorkflow::new().create(
            &current,
            &ContainerData::default(),
            &source,
            &PdmCreateReleaseRequest {
                repository: repository.clone(),
                parent_release_id: None,
                dependencies: Vec::new(),
                audit: ReleaseAudit::new("reviewer", 1, "approved before Undo ABA"),
            },
            true,
            &PdmCancel::default(),
        );
        assert!(matches!(result, Err(PdmWorkflowError::StaleState)));
        assert!(!repository.exists());
    }

    #[test]
    fn observation_and_cancellation_are_fail_closed() {
        let document = DocumentStore::new();
        let current = PdmDocumentState::observed(document.current(), document.mutation_epoch());
        let source = current.source_identity();
        let cancelled = PdmCancel::default();
        assert!(cancelled.cancel());
        let error = LocalPdmWorkflow::new()
            .catalog(&current, &source, ".", &cancelled)
            .unwrap_err();
        assert!(matches!(error, PdmWorkflowError::Cancelled));

        let stale = PdmSourceIdentity {
            revision: source.revision + 1,
            canonical_digest: source.canonical_digest,
            mutation_epoch: source.mutation_epoch,
        };
        let error = LocalPdmWorkflow::new()
            .catalog(&current, &stale, ".", &PdmCancel::default())
            .unwrap_err();
        assert!(matches!(error, PdmWorkflowError::StaleState));
    }

    /// A cancel and the release's write race once; whichever comes first
    /// wins and the other learns it.
    #[test]
    fn a_cancel_and_the_write_of_a_release_exclude_each_other() {
        let cancelled_first = PdmCancel::default();
        assert!(cancelled_first.cancel());
        assert!(!cancelled_first.claim_write());
        assert!(cancelled_first.cancel());
        assert!(cancelled_first.is_cancelled());

        let written_first = PdmCancel::default();
        assert!(written_first.claim_write());
        assert!(!written_first.cancel());
        assert!(!written_first.is_cancelled());
    }
}
