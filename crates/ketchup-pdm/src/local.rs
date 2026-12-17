use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use ketchup_model::document::{Snapshot, UnitSystem};
use ketchup_model::graph::sha256_hex;
use ketchup_model::persistence::{self, ContainerData, PersistenceError};

use crate::repository::{Placed, RepositoryFolder, Staged};

pub const LOCAL_PDM_RELEASE_SCHEMA_V1: &str = "ketchup.local-pdm.release.v1";
pub const MAX_RELEASE_DEPENDENCIES: usize = 256;
pub const MAX_RELEASE_DEPENDENCY_BYTES: usize = 256 * 1024 * 1024;
pub const MAX_RELEASE_TOTAL_DEPENDENCY_BYTES: usize = 256 * 1024 * 1024;
const MAX_RELEASE_MANIFEST_BYTES: usize = 1024 * 1024;
const MAX_LOGICAL_PATH_BYTES: usize = 512;
const MAX_AUDIT_ACTOR_BYTES: usize = 128;
const MAX_AUDIT_NOTE_BYTES: usize = 2_048;
const MAX_RELEASE_CATALOG_ENTRIES: usize = 4_096;
const MAX_RELEASE_LINEAGE_DEPTH: usize = 256;
/// How much of a file is read or written between two looks at [`Stop`].
pub(crate) const STOP_CHUNK_BYTES: usize = 1024 * 1024;

pub type ReleaseSource<'a> = (&'a Snapshot, &'a ContainerData);

/// Asked between files and between chunks of one file; `true` stops the
/// operation. PDM ran on the window's thread with a cancel flag nobody could
/// set (review 2026-11-26 R1126ac §6.4); the window now runs it on a thread
/// and stops it through this.
pub type Stop<'a> = &'a dyn Fn() -> bool;

pub(crate) fn check(stop: Stop<'_>) -> Result<(), LocalPdmError> {
    if stop() {
        return Err(LocalPdmError::Cancelled);
    }
    Ok(())
}

/// How a release being created is cancelled. `stop` is asked between files
/// and chunks. `write` is asked once, after everything is staged and before
/// the first file gets its name: `false` stops the release there, `true`
/// claims it, and a cancel that comes after can no longer stop it. A canceller
/// that races `write` atomically therefore either leaves no file or knows the
/// release was written.
#[derive(Clone, Copy)]
pub struct ReleaseCancel<'a> {
    pub stop: Stop<'a>,
    pub write: Stop<'a>,
}

impl ReleaseCancel<'static> {
    /// A release nobody cancels.
    pub const NEVER: Self = Self {
        stop: &never,
        write: &always,
    };
}

const fn never() -> bool {
    false
}

const fn always() -> bool {
    true
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReleaseDependencyInput {
    pub logical_path: String,
    pub source_path: PathBuf,
}

impl ReleaseDependencyInput {
    #[must_use]
    pub fn new(logical_path: impl Into<String>, source_path: impl Into<PathBuf>) -> Self {
        Self {
            logical_path: logical_path.into(),
            source_path: source_path.into(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReleaseAudit {
    pub actor: String,
    pub created_unix_ms: u64,
    pub note: String,
}

impl ReleaseAudit {
    #[must_use]
    pub fn new(actor: impl Into<String>, created_unix_ms: u64, note: impl Into<String>) -> Self {
        Self {
            actor: actor.into(),
            created_unix_ms,
            note: note.into(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReleaseObjectIdentity {
    pub sha256: String,
    pub byte_len: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReleasedDocument {
    pub document_id: u64,
    pub revision: u64,
    pub canonical_digest: String,
    pub units: String,
    pub object: ReleaseObjectIdentity,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReleasedDependency {
    pub logical_path: String,
    pub object: ReleaseObjectIdentity,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReleasePayload {
    schema: String,
    parent_release_id: Option<String>,
    document: ReleasedDocument,
    dependencies: Vec<ReleasedDependency>,
    audit: ReleaseAudit,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReleaseManifest {
    pub schema: String,
    pub release_id: String,
    pub parent_release_id: Option<String>,
    pub document: ReleasedDocument,
    pub dependencies: Vec<ReleasedDependency>,
    pub audit: ReleaseAudit,
}

impl ReleaseManifest {
    fn payload(&self) -> ReleasePayload {
        ReleasePayload {
            schema: self.schema.clone(),
            parent_release_id: self.parent_release_id.clone(),
            document: self.document.clone(),
            dependencies: self.dependencies.clone(),
            audit: self.audit.clone(),
        }
    }

    fn computed_release_id(&self) -> Result<String, LocalPdmError> {
        canonical_payload_identity(&self.payload())
    }
}

#[derive(Clone)]
pub struct VerifiedRelease {
    pub manifest: ReleaseManifest,
    pub snapshot: Snapshot,
    pub container_data: ContainerData,
    pub dependency_objects: BTreeMap<String, ReleaseObjectIdentity>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReleaseCatalogEntry {
    pub release_id: String,
    pub parent_release_id: Option<String>,
    pub document_id: u64,
    pub revision: u64,
    pub canonical_digest: String,
    pub dependency_count: usize,
    pub audit: ReleaseAudit,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DependencyChangeKind {
    Added,
    Removed,
    Modified,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DependencyChange {
    pub logical_path: String,
    pub kind: DependencyChangeKind,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ReleaseRelationship {
    Same,
    LeftAncestor,
    RightAncestor,
    Diverged { common_ancestor: String },
    Unrelated,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ReleaseConflictVerdict {
    AlreadyCurrent,
    FastForward,
    IncomingBehind,
    DivergedConflict,
    UnrelatedConflict,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReleaseComparison {
    pub left_release_id: String,
    pub right_release_id: String,
    pub relationship: ReleaseRelationship,
    pub conflict_verdict: ReleaseConflictVerdict,
    pub document_changed: bool,
    pub dependency_changes: Vec<DependencyChange>,
}

#[derive(Debug)]
pub enum LocalPdmError {
    Io(io::Error),
    Json(serde_json::Error),
    Persistence(PersistenceError),
    StaleSnapshot,
    InvalidAudit,
    TooManyDependencies,
    TooManyReleases,
    LineageTooDeep,
    ParentDocumentMismatch,
    NoChangesAgainstParent,
    InvalidLogicalPath,
    DuplicateLogicalPath,
    /// A dependency file named outside the folder it must come from.
    DependencyOutsideFolder(PathBuf),
    DependencyTooLarge,
    DependenciesTooLarge,
    InvalidReleaseId,
    ManifestTooLarge,
    InvalidManifest,
    NonUtf8ReleaseEntry(std::ffi::OsString),
    /// An entry of `releases/` that is neither hidden nor a release manifest.
    InvalidReleaseEntry(String),
    InvalidRepositoryPath,
    ManifestIdentityMismatch,
    ReleaseAlreadyExists,
    MissingRelease {
        release_id: String,
    },
    MissingObject {
        sha256: String,
    },
    ObjectTampered {
        sha256: String,
    },
    ObjectConflict {
        sha256: String,
    },
    DocumentIdentityMismatch,
    /// Stopped through [`Stop`] before it changed the repository.
    Cancelled,
}

impl fmt::Display for LocalPdmError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonUtf8ReleaseEntry(name) => write!(
                formatter,
                "release catalog entry {} is not a UTF-8 file name",
                name.to_string_lossy()
            ),
            Self::InvalidReleaseEntry(name) => write!(
                formatter,
                "release catalog entry {name} is not a release manifest (<sha256>.json)"
            ),
            Self::Io(error) => write!(formatter, "local PDM I/O failed: {error}"),
            Self::Json(error) => write!(formatter, "local PDM manifest JSON is invalid: {error}"),
            Self::Persistence(error) => write!(formatter, "released document is invalid: {error}"),
            Self::StaleSnapshot => formatter.write_str("release request is stale"),
            Self::InvalidAudit => formatter.write_str("release audit metadata is invalid"),
            Self::TooManyDependencies => formatter.write_str("release has too many dependencies"),
            Self::TooManyReleases => {
                formatter.write_str("local release catalog exceeds its resource bound")
            }
            Self::LineageTooDeep => {
                formatter.write_str("local release lineage exceeds its resource bound")
            }
            Self::ParentDocumentMismatch => {
                formatter.write_str("parent release belongs to another document")
            }
            Self::NoChangesAgainstParent => {
                formatter.write_str("child release has no document or dependency changes")
            }
            Self::InvalidLogicalPath => formatter.write_str("dependency logical path is invalid"),
            Self::DuplicateLogicalPath => {
                formatter.write_str("dependency logical path is duplicated")
            }
            Self::DependencyOutsideFolder(path) => write!(
                formatter,
                "dependency file {} is not in the document's folder, or is reached \
                 through a link",
                path.display()
            ),
            Self::DependencyTooLarge => {
                formatter.write_str("release dependency exceeds its resource bound")
            }
            Self::DependenciesTooLarge => {
                formatter.write_str("release dependencies exceed their aggregate resource bound")
            }
            Self::InvalidReleaseId => formatter.write_str("release identifier is invalid"),
            Self::ManifestTooLarge => {
                formatter.write_str("release manifest exceeds its resource bound")
            }
            Self::InvalidManifest => {
                formatter.write_str("release manifest violates the canonical contract")
            }
            Self::InvalidRepositoryPath => {
                formatter.write_str("local PDM repository path is not a physical directory or file")
            }
            Self::ManifestIdentityMismatch => {
                formatter.write_str("release manifest identity does not match its content")
            }
            Self::ReleaseAlreadyExists => formatter.write_str("immutable release already exists"),
            Self::MissingRelease { release_id } => {
                write!(formatter, "parent release {release_id} is missing")
            }
            Self::MissingObject { sha256 } => {
                write!(formatter, "release object {sha256} is missing")
            }
            Self::ObjectTampered { sha256 } => {
                write!(formatter, "release object {sha256} was modified")
            }
            Self::ObjectConflict { sha256 } => write!(
                formatter,
                "content-addressed object {sha256} conflicts with existing content"
            ),
            Self::DocumentIdentityMismatch => {
                formatter.write_str("released document identity does not match the manifest")
            }
            Self::Cancelled => formatter.write_str("local PDM operation was cancelled"),
        }
    }
}

impl std::error::Error for LocalPdmError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Json(error) => Some(error),
            Self::Persistence(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for LocalPdmError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<serde_json::Error> for LocalPdmError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

impl From<PersistenceError> for LocalPdmError {
    fn from(error: PersistenceError) -> Self {
        Self::Persistence(error)
    }
}

pub fn create_release(
    repository: impl AsRef<Path>,
    snapshot: &Snapshot,
    expected_revision: u64,
    expected_canonical_digest: &str,
    dependencies: &[ReleaseDependencyInput],
    audit: ReleaseAudit,
) -> Result<ReleaseManifest, LocalPdmError> {
    let container_data = ContainerData::default();
    create_release_with_container(
        repository,
        (snapshot, &container_data),
        (expected_revision, expected_canonical_digest),
        dependencies,
        audit,
        ReleaseCancel::NEVER,
    )
}

/// A cancel before `cancel.write` claims the release leaves no file in the
/// repository; once claimed, the release is finished and returned.
pub fn create_release_with_container(
    repository: impl AsRef<Path>,
    source: ReleaseSource<'_>,
    expected: (u64, &str),
    dependencies: &[ReleaseDependencyInput],
    audit: ReleaseAudit,
    cancel: ReleaseCancel<'_>,
) -> Result<ReleaseManifest, LocalPdmError> {
    create_release_internal(
        repository.as_ref(),
        None,
        source,
        expected,
        dependencies,
        audit,
        cancel,
    )
}

pub fn create_child_release(
    repository: impl AsRef<Path>,
    parent_release_id: &str,
    snapshot: &Snapshot,
    expected_revision: u64,
    expected_canonical_digest: &str,
    dependencies: &[ReleaseDependencyInput],
    audit: ReleaseAudit,
) -> Result<ReleaseManifest, LocalPdmError> {
    let container_data = ContainerData::default();
    create_child_release_with_container(
        repository,
        parent_release_id,
        (snapshot, &container_data),
        (expected_revision, expected_canonical_digest),
        dependencies,
        audit,
        ReleaseCancel::NEVER,
    )
}

/// Cancelled as [`create_release_with_container`] is.
pub fn create_child_release_with_container(
    repository: impl AsRef<Path>,
    parent_release_id: &str,
    source: ReleaseSource<'_>,
    expected: (u64, &str),
    dependencies: &[ReleaseDependencyInput],
    audit: ReleaseAudit,
    cancel: ReleaseCancel<'_>,
) -> Result<ReleaseManifest, LocalPdmError> {
    let repository = repository.as_ref();
    let (snapshot, _) = source;
    let stop = cancel.stop;
    let parent = open_release_until(repository, parent_release_id, stop)?.manifest;
    if parent.document.document_id != snapshot.document_id().0 {
        return Err(LocalPdmError::ParentDocumentMismatch);
    }
    // A child past the deepest lineage the catalog reads would be written and
    // then refuse the catalog of the whole repository for good, as releases
    // are immutable (review 2026-11-26 R1126ac-PDM-1200).
    if release_ancestry(repository, &parent, stop)?.len() >= MAX_RELEASE_LINEAGE_DEPTH {
        return Err(LocalPdmError::LineageTooDeep);
    }
    create_release_internal(
        repository,
        Some(&parent),
        source,
        expected,
        dependencies,
        audit,
        cancel,
    )
}

/// The file `source` names inside `folder`: a path relative to the folder, or
/// an absolute one under it, that steps through no link, junction or `..`.
/// A client that may not read the whole disk names a release's files with it
/// (review 2026-11-26 R1126ac P3 PDM: `ketchup-headless` copied any readable
/// file into the repository). The text is checked before the disk is touched,
/// so a share named by the client is never contacted.
pub fn dependency_source_in_folder(folder: &Path, source: &Path) -> Result<PathBuf, LocalPdmError> {
    let outside = || LocalPdmError::DependencyOutsideFolder(source.to_path_buf());
    let relative = if source.is_absolute() {
        source
            .strip_prefix(folder)
            .map_err(|_elsewhere: std::path::StripPrefixError| outside())?
    } else {
        source
    };
    let mut names = Vec::new();
    for component in relative.components() {
        match component {
            Component::Normal(name) => names.push(name),
            Component::CurDir => {}
            _ => return Err(outside()),
        }
    }
    if names.is_empty() {
        return Err(outside());
    }
    let mut current = folder.to_path_buf();
    for name in names {
        current.push(name);
        if repository_metadata_is_link(&fs::symlink_metadata(&current)?) {
            return Err(outside());
        }
    }
    Ok(current)
}

fn read_release_dependencies(
    dependencies: &[ReleaseDependencyInput],
    maximum_dependency_bytes: usize,
    maximum_total_bytes: usize,
    stop: Stop<'_>,
) -> Result<Vec<(ReleasedDependency, Vec<u8>)>, LocalPdmError> {
    let mut dependency_objects = Vec::with_capacity(dependencies.len());
    let mut logical_paths = BTreeSet::new();
    let mut total_bytes = 0_usize;
    for dependency in dependencies {
        validate_logical_path(&dependency.logical_path)?;
        if !logical_paths.insert(dependency.logical_path.clone()) {
            return Err(LocalPdmError::DuplicateLogicalPath);
        }
        let remaining_bytes = maximum_total_bytes.saturating_sub(total_bytes);
        let read_limit = maximum_dependency_bytes.min(remaining_bytes);
        let limit_error = if maximum_dependency_bytes <= remaining_bytes {
            LocalPdmError::DependencyTooLarge
        } else {
            LocalPdmError::DependenciesTooLarge
        };
        let bytes = read_bounded_file(&dependency.source_path, read_limit, limit_error, stop)?;
        total_bytes += bytes.len();
        dependency_objects.push((
            ReleasedDependency {
                logical_path: dependency.logical_path.clone(),
                object: identity(&bytes),
            },
            bytes,
        ));
    }
    dependency_objects.sort_by(|left, right| left.0.logical_path.cmp(&right.0.logical_path));
    Ok(dependency_objects)
}

fn create_release_internal(
    repository: &Path,
    parent: Option<&ReleaseManifest>,
    source: ReleaseSource<'_>,
    (expected_revision, expected_canonical_digest): (u64, &str),
    dependencies: &[ReleaseDependencyInput],
    audit: ReleaseAudit,
    cancel: ReleaseCancel<'_>,
) -> Result<ReleaseManifest, LocalPdmError> {
    let stop = cancel.stop;
    let (snapshot, container_data) = source;
    if snapshot.revision_id() != expected_revision
        || snapshot.canonical_digest() != expected_canonical_digest
    {
        return Err(LocalPdmError::StaleSnapshot);
    }
    validate_audit(&audit)?;
    if dependencies.len() > MAX_RELEASE_DEPENDENCIES {
        return Err(LocalPdmError::TooManyDependencies);
    }

    check(stop)?;
    let document_bytes = persistence::save_container(snapshot, container_data)?;
    let document_object = identity(&document_bytes);
    let dependency_objects = read_release_dependencies(
        dependencies,
        MAX_RELEASE_DEPENDENCY_BYTES,
        MAX_RELEASE_TOTAL_DEPENDENCY_BYTES,
        stop,
    )?;

    let payload = ReleasePayload {
        schema: LOCAL_PDM_RELEASE_SCHEMA_V1.to_owned(),
        parent_release_id: parent.map(|manifest| manifest.release_id.clone()),
        document: ReleasedDocument {
            document_id: snapshot.document_id().0,
            revision: snapshot.revision_id(),
            canonical_digest: snapshot.canonical_digest(),
            units: match snapshot.units() {
                UnitSystem::Millimetres => "millimetres".to_owned(),
            },
            object: document_object.clone(),
        },
        dependencies: dependency_objects
            .iter()
            .map(|(dependency, _)| dependency.clone())
            .collect(),
        audit,
    };
    if parent.is_some_and(|manifest| {
        manifest.document.object == payload.document.object
            && manifest.dependencies == payload.dependencies
    }) {
        return Err(LocalPdmError::NoChangesAgainstParent);
    }
    let release_id = canonical_payload_identity(&payload)?;
    let manifest = ReleaseManifest {
        schema: payload.schema,
        release_id: release_id.clone(),
        parent_release_id: payload.parent_release_id,
        document: payload.document,
        dependencies: payload.dependencies,
        audit: payload.audit,
    };
    let manifest_bytes = serde_json::to_vec_pretty(&manifest)?;
    if manifest_bytes.len() > MAX_RELEASE_MANIFEST_BYTES {
        return Err(LocalPdmError::ManifestTooLarge);
    }

    // Every file is written under a fresh name first and gets its name only
    // once `write` claims the release, the manifest last: a cancel before
    // that leaves no file, and no release that is only partly there.
    let mut objects = Vec::with_capacity(dependency_objects.len() + 1);
    for (object, bytes) in std::iter::once((&document_object, document_bytes.as_slice())).chain(
        dependency_objects
            .iter()
            .map(|(dependency, bytes)| (&dependency.object, bytes.as_slice())),
    ) {
        if let Some(staged) = stage_content_addressed_object(repository, object, bytes, stop)? {
            objects.push((staged, object, bytes));
        }
    }
    let staged_manifest = stage_manifest(repository, &release_id, &manifest_bytes, stop)?;
    if !(cancel.write)() {
        return Err(LocalPdmError::Cancelled);
    }
    for (staged, object, bytes) in objects {
        staged.place(repository, object, bytes)?;
    }
    match staged_manifest.place()? {
        Placed::Written => Ok(manifest),
        Placed::AlreadyExists => Err(LocalPdmError::ReleaseAlreadyExists),
    }
}

pub fn open_release(
    repository: impl AsRef<Path>,
    release_id: &str,
) -> Result<VerifiedRelease, LocalPdmError> {
    open_release_until(repository, release_id, &|| false)
}

pub fn open_release_until(
    repository: impl AsRef<Path>,
    release_id: &str,
    stop: Stop<'_>,
) -> Result<VerifiedRelease, LocalPdmError> {
    let repository = repository.as_ref();
    let manifest = read_manifest(repository, release_id, stop)?;

    let document_bytes = read_object(repository, &manifest.document.object, stop)?;
    let loaded = persistence::load(&document_bytes)?;
    let snapshot = loaded.snapshot().clone();
    let container_data = loaded.container_data().clone();
    if snapshot.document_id().0 != manifest.document.document_id
        || snapshot.revision_id() != manifest.document.revision
        || loaded.audit().source_canonical_digest != manifest.document.canonical_digest
        || manifest.document.units != "millimetres"
    {
        return Err(LocalPdmError::DocumentIdentityMismatch);
    }

    let mut dependency_objects = BTreeMap::new();
    for dependency in &manifest.dependencies {
        read_object(repository, &dependency.object, stop)?;
        dependency_objects.insert(dependency.logical_path.clone(), dependency.object.clone());
    }
    Ok(VerifiedRelease {
        manifest,
        snapshot,
        container_data,
        dependency_objects,
    })
}

pub fn release_catalog(
    repository: impl AsRef<Path>,
) -> Result<Vec<ReleaseCatalogEntry>, LocalPdmError> {
    release_catalog_until(repository, &|| false)
}

pub fn release_catalog_until(
    repository: impl AsRef<Path>,
    stop: Stop<'_>,
) -> Result<Vec<ReleaseCatalogEntry>, LocalPdmError> {
    let repository = repository.as_ref();
    let releases_path = repository.join("releases");
    match ensure_repository_directory(repository, &releases_path, false) {
        Ok(()) => {}
        Err(LocalPdmError::Io(error)) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(Vec::new());
        }
        Err(error) => return Err(error),
    }
    let entries = match fs::read_dir(&releases_path) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(LocalPdmError::Io(error)),
    };
    let mut release_ids = Vec::new();
    for entry in entries {
        let entry = entry?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(LocalPdmError::NonUtf8ReleaseEntry)?;
        // What a file manager, a sync service or a save cut short leaves here
        // (`.DS_Store`, `desktop.ini`, a `.tmp…` file, a sync service's
        // conflicted copy of a release) is no release: one such file refused
        // the whole repository (review 2026-11-26 R1126ac-PDM-1201). Only a
        // name that is a release id is a release.
        let Some(release_id) = name
            .strip_suffix(".json")
            .filter(|_| !name.starts_with('.'))
            .filter(|release_id| validate_sha256(release_id).is_ok())
        else {
            continue;
        };
        if release_ids.len() == MAX_RELEASE_CATALOG_ENTRIES {
            return Err(LocalPdmError::TooManyReleases);
        }
        if !entry.file_type()?.is_file() {
            return Err(LocalPdmError::InvalidReleaseEntry(name));
        }
        release_ids.push(release_id.to_owned());
    }
    release_ids.sort();
    let mut catalog = Vec::with_capacity(release_ids.len());
    for release_id in release_ids {
        let manifest = read_manifest(repository, &release_id, stop)?;
        catalog.push(ReleaseCatalogEntry {
            release_id: manifest.release_id,
            parent_release_id: manifest.parent_release_id,
            document_id: manifest.document.document_id,
            revision: manifest.document.revision,
            canonical_digest: manifest.document.canonical_digest,
            dependency_count: manifest.dependencies.len(),
            audit: manifest.audit,
        });
    }
    validate_catalog_lineage(&catalog)?;
    catalog.sort_by(|left, right| {
        left.audit
            .created_unix_ms
            .cmp(&right.audit.created_unix_ms)
            .then_with(|| left.release_id.cmp(&right.release_id))
    });
    Ok(catalog)
}

fn validate_catalog_lineage(catalog: &[ReleaseCatalogEntry]) -> Result<(), LocalPdmError> {
    let by_id = catalog
        .iter()
        .map(|entry| (entry.release_id.as_str(), entry))
        .collect::<BTreeMap<_, _>>();
    for entry in catalog {
        let mut seen = BTreeSet::new();
        let mut current = entry;
        loop {
            if seen.len() == MAX_RELEASE_LINEAGE_DEPTH {
                return Err(LocalPdmError::LineageTooDeep);
            }
            if !seen.insert(current.release_id.as_str()) {
                return Err(LocalPdmError::InvalidManifest);
            }
            let Some(parent_release_id) = &current.parent_release_id else {
                break;
            };
            let parent = by_id.get(parent_release_id.as_str()).ok_or_else(|| {
                LocalPdmError::MissingRelease {
                    release_id: parent_release_id.clone(),
                }
            })?;
            if parent.document_id != entry.document_id {
                return Err(LocalPdmError::ParentDocumentMismatch);
            }
            current = parent;
        }
    }
    Ok(())
}

pub fn compare_releases(
    repository: impl AsRef<Path>,
    left_release_id: &str,
    right_release_id: &str,
) -> Result<ReleaseComparison, LocalPdmError> {
    compare_releases_until(repository, left_release_id, right_release_id, &|| false)
}

pub fn compare_releases_until(
    repository: impl AsRef<Path>,
    left_release_id: &str,
    right_release_id: &str,
    stop: Stop<'_>,
) -> Result<ReleaseComparison, LocalPdmError> {
    let repository = repository.as_ref();
    let left = read_manifest(repository, left_release_id, stop)?;
    let right = read_manifest(repository, right_release_id, stop)?;
    let relationship = if left.release_id == right.release_id {
        release_ancestry(repository, &left, stop)?;
        ReleaseRelationship::Same
    } else if left.document.document_id != right.document.document_id {
        release_ancestry(repository, &left, stop)?;
        release_ancestry(repository, &right, stop)?;
        ReleaseRelationship::Unrelated
    } else {
        release_relationship(repository, &left, &right, stop)?
    };
    let conflict_verdict = match relationship {
        ReleaseRelationship::Same => ReleaseConflictVerdict::AlreadyCurrent,
        ReleaseRelationship::LeftAncestor => ReleaseConflictVerdict::FastForward,
        ReleaseRelationship::RightAncestor => ReleaseConflictVerdict::IncomingBehind,
        ReleaseRelationship::Diverged { .. } => ReleaseConflictVerdict::DivergedConflict,
        ReleaseRelationship::Unrelated => ReleaseConflictVerdict::UnrelatedConflict,
    };

    let left_dependencies = left
        .dependencies
        .iter()
        .map(|dependency| (dependency.logical_path.as_str(), &dependency.object))
        .collect::<BTreeMap<_, _>>();
    let right_dependencies = right
        .dependencies
        .iter()
        .map(|dependency| (dependency.logical_path.as_str(), &dependency.object))
        .collect::<BTreeMap<_, _>>();
    let paths = left_dependencies
        .keys()
        .chain(right_dependencies.keys())
        .copied()
        .collect::<BTreeSet<_>>();
    let mut dependency_changes = Vec::new();
    for path in paths {
        let kind = match (left_dependencies.get(path), right_dependencies.get(path)) {
            (None, Some(_)) => Some(DependencyChangeKind::Added),
            (Some(_), None) => Some(DependencyChangeKind::Removed),
            (Some(left), Some(right)) if left != right => Some(DependencyChangeKind::Modified),
            _ => None,
        };
        if let Some(kind) = kind {
            dependency_changes.push(DependencyChange {
                logical_path: path.to_owned(),
                kind,
            });
        }
    }

    Ok(ReleaseComparison {
        left_release_id: left.release_id,
        right_release_id: right.release_id,
        relationship,
        conflict_verdict,
        document_changed: left.document.object != right.document.object
            || left.document.canonical_digest != right.document.canonical_digest,
        dependency_changes,
    })
}

fn release_relationship(
    repository: &Path,
    left: &ReleaseManifest,
    right: &ReleaseManifest,
    stop: Stop<'_>,
) -> Result<ReleaseRelationship, LocalPdmError> {
    let left_ancestry = release_ancestry(repository, left, stop)?;
    let right_ancestry = release_ancestry(repository, right, stop)?;
    if right_ancestry.contains(&left.release_id) {
        return Ok(ReleaseRelationship::LeftAncestor);
    }
    if left_ancestry.contains(&right.release_id) {
        return Ok(ReleaseRelationship::RightAncestor);
    }
    let right_ids = right_ancestry.into_iter().collect::<BTreeSet<_>>();
    if let Some(common_ancestor) = left_ancestry
        .into_iter()
        .find(|release_id| right_ids.contains(release_id))
    {
        return Ok(ReleaseRelationship::Diverged { common_ancestor });
    }
    Ok(ReleaseRelationship::Unrelated)
}

fn release_ancestry(
    repository: &Path,
    release: &ReleaseManifest,
    stop: Stop<'_>,
) -> Result<Vec<String>, LocalPdmError> {
    let document_id = release.document.document_id;
    let mut ancestry = Vec::new();
    let mut current = release.clone();
    loop {
        if ancestry.len() == MAX_RELEASE_LINEAGE_DEPTH {
            return Err(LocalPdmError::LineageTooDeep);
        }
        if current.document.document_id != document_id || ancestry.contains(&current.release_id) {
            return Err(LocalPdmError::InvalidManifest);
        }
        ancestry.push(current.release_id.clone());
        let Some(parent_release_id) = current.parent_release_id else {
            break;
        };
        current = read_manifest(repository, &parent_release_id, stop)?;
    }
    Ok(ancestry)
}

fn read_manifest(
    repository: &Path,
    release_id: &str,
    stop: Stop<'_>,
) -> Result<ReleaseManifest, LocalPdmError> {
    validate_sha256(release_id)?;
    let manifest_path = release_manifest_path(repository, release_id)?;
    let manifest_bytes = match read_bounded_repository_file(
        repository,
        &manifest_path,
        MAX_RELEASE_MANIFEST_BYTES,
        LocalPdmError::ManifestTooLarge,
        stop,
    ) {
        Err(LocalPdmError::Io(error)) if error.kind() == io::ErrorKind::NotFound => {
            return Err(LocalPdmError::MissingRelease {
                release_id: release_id.to_owned(),
            });
        }
        result => result?,
    };
    let manifest: ReleaseManifest = serde_json::from_slice(&manifest_bytes)?;
    validate_manifest(&manifest, release_id)?;
    Ok(manifest)
}

pub fn release_manifest_path(
    repository: impl AsRef<Path>,
    release_id: &str,
) -> Result<PathBuf, LocalPdmError> {
    validate_sha256(release_id)?;
    Ok(repository
        .as_ref()
        .join("releases")
        .join(format!("{release_id}.json")))
}

pub fn release_object_path(
    repository: impl AsRef<Path>,
    sha256: &str,
) -> Result<PathBuf, LocalPdmError> {
    validate_sha256(sha256)?;
    Ok(repository
        .as_ref()
        .join("objects")
        .join(&sha256[..2])
        .join(sha256))
}

fn validate_manifest(
    manifest: &ReleaseManifest,
    expected_release_id: &str,
) -> Result<(), LocalPdmError> {
    if manifest.schema != LOCAL_PDM_RELEASE_SCHEMA_V1
        || manifest.release_id != expected_release_id
        || manifest.computed_release_id()? != expected_release_id
        || manifest.dependencies.len() > MAX_RELEASE_DEPENDENCIES
        || manifest.document.units != "millimetres"
    {
        return Err(LocalPdmError::ManifestIdentityMismatch);
    }
    if let Some(parent_release_id) = &manifest.parent_release_id {
        validate_sha256(parent_release_id)?;
        if parent_release_id == expected_release_id {
            return Err(LocalPdmError::InvalidManifest);
        }
    }
    validate_audit(&manifest.audit)?;
    validate_object_identity(&manifest.document.object)?;
    let mut previous = None;
    let mut total_dependency_bytes = 0_u64;
    for dependency in &manifest.dependencies {
        validate_logical_path(&dependency.logical_path)?;
        validate_object_identity(&dependency.object)?;
        total_dependency_bytes = total_dependency_bytes
            .checked_add(dependency.object.byte_len)
            .ok_or(LocalPdmError::DependenciesTooLarge)?;
        if total_dependency_bytes > MAX_RELEASE_TOTAL_DEPENDENCY_BYTES as u64 {
            return Err(LocalPdmError::DependenciesTooLarge);
        }
        if previous.is_some_and(|path: &str| path >= dependency.logical_path.as_str()) {
            return Err(LocalPdmError::InvalidManifest);
        }
        previous = Some(dependency.logical_path.as_str());
    }
    Ok(())
}

fn validate_audit(audit: &ReleaseAudit) -> Result<(), LocalPdmError> {
    if audit.actor.trim() != audit.actor
        || audit.actor.is_empty()
        || audit.actor.len() > MAX_AUDIT_ACTOR_BYTES
        || audit.actor.chars().any(char::is_control)
        || audit.created_unix_ms == 0
        || audit.note.trim() != audit.note
        || audit.note.len() > MAX_AUDIT_NOTE_BYTES
        || audit.note.chars().any(char::is_control)
    {
        return Err(LocalPdmError::InvalidAudit);
    }
    Ok(())
}

fn validate_logical_path(path: &str) -> Result<(), LocalPdmError> {
    if path.is_empty()
        || path.len() > MAX_LOGICAL_PATH_BYTES
        || path.contains('\\')
        || path.chars().any(char::is_control)
    {
        return Err(LocalPdmError::InvalidLogicalPath);
    }
    let parsed = Path::new(path);
    if parsed.is_absolute()
        || parsed
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(LocalPdmError::InvalidLogicalPath);
    }
    Ok(())
}

fn validate_object_identity(identity: &ReleaseObjectIdentity) -> Result<(), LocalPdmError> {
    validate_sha256(&identity.sha256)?;
    if identity.byte_len > MAX_RELEASE_DEPENDENCY_BYTES as u64 {
        return Err(LocalPdmError::InvalidManifest);
    }
    Ok(())
}

fn validate_sha256(value: &str) -> Result<(), LocalPdmError> {
    if value.len() != 64
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(LocalPdmError::InvalidReleaseId);
    }
    Ok(())
}

fn canonical_payload_identity(payload: &ReleasePayload) -> Result<String, LocalPdmError> {
    Ok(sha256_hex(&serde_json::to_vec(payload)?))
}

fn identity(bytes: &[u8]) -> ReleaseObjectIdentity {
    ReleaseObjectIdentity {
        sha256: sha256_hex(bytes),
        byte_len: bytes.len() as u64,
    }
}

fn repository_metadata_is_link(metadata: &fs::Metadata) -> bool {
    if metadata.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        false
    }
}

fn ensure_repository_directory(
    repository: &Path,
    directory: &Path,
    create: bool,
) -> Result<(), LocalPdmError> {
    let relative = directory
        .strip_prefix(repository)
        .map_err(|_outside: std::path::StripPrefixError| LocalPdmError::InvalidRepositoryPath)?;
    if create {
        fs::create_dir_all(repository)?;
    }
    let mut current = repository.to_path_buf();
    validate_repository_directory(&current)?;
    for component in relative.components() {
        let Component::Normal(name) = component else {
            return Err(LocalPdmError::InvalidRepositoryPath);
        };
        current.push(name);
        if create {
            match fs::create_dir(&current) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(LocalPdmError::Io(error)),
            }
        }
        validate_repository_directory(&current)?;
    }
    Ok(())
}

fn validate_repository_directory(path: &Path) -> Result<(), LocalPdmError> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_dir() || repository_metadata_is_link(&metadata) {
        return Err(LocalPdmError::InvalidRepositoryPath);
    }
    Ok(())
}

fn validate_repository_file(path: &Path) -> Result<(), LocalPdmError> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_file() || repository_metadata_is_link(&metadata) {
        return Err(LocalPdmError::InvalidRepositoryPath);
    }
    Ok(())
}

fn read_bounded_repository_file(
    repository: &Path,
    path: &Path,
    limit: usize,
    limit_error: LocalPdmError,
    stop: Stop<'_>,
) -> Result<Vec<u8>, LocalPdmError> {
    let parent = path.parent().ok_or(LocalPdmError::InvalidRepositoryPath)?;
    ensure_repository_directory(repository, parent, false)?;
    validate_repository_file(path)?;
    let bytes = read_bounded_file(path, limit, limit_error, stop)?;
    ensure_repository_directory(repository, parent, false)?;
    validate_repository_file(path)?;
    Ok(bytes)
}

fn read_bounded_file(
    path: &Path,
    limit: usize,
    limit_error: LocalPdmError,
    stop: Stop<'_>,
) -> Result<Vec<u8>, LocalPdmError> {
    // A FIFO named as a dependency kept the window waiting for a writer for
    // ever, on opening it and on reading it (review 2026-11-26 R1126ac §3 P3):
    // the open does not wait, and only a regular file is read.
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    let file = options.open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(LocalPdmError::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{} is not a regular file", path.display()),
        )));
    }
    if metadata.len() > limit as u64 {
        return Err(limit_error);
    }
    let mut bytes = Vec::new();
    let mut file = file.take(limit as u64 + 1);
    let mut chunk = vec![0; STOP_CHUNK_BYTES];
    loop {
        check(stop)?;
        match file.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => bytes.extend(chunk.iter().take(read)),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(LocalPdmError::Io(error)),
        }
    }
    if bytes.len() > limit {
        return Err(limit_error);
    }
    Ok(bytes)
}

/// An object the repository lacked, written under a fresh name in its folder.
struct StagedObject {
    staged: Staged,
    path: PathBuf,
}

impl StagedObject {
    /// Gives the object its name; one placed there meanwhile must hold the
    /// same bytes.
    fn place(
        self,
        repository: &Path,
        identity: &ReleaseObjectIdentity,
        bytes: &[u8],
    ) -> Result<(), LocalPdmError> {
        match self.staged.place()? {
            Placed::Written => Ok(()),
            Placed::AlreadyExists => {
                validate_repository_file(&self.path)?;
                verify_existing_object(repository, &self.path, identity, bytes, &|| false)
            }
        }
    }
}

/// `None` when the repository already holds the object with these bytes.
fn stage_content_addressed_object(
    repository: &Path,
    identity: &ReleaseObjectIdentity,
    bytes: &[u8],
    stop: Stop<'_>,
) -> Result<Option<StagedObject>, LocalPdmError> {
    let path = release_object_path(repository, &identity.sha256)?;
    match fs::symlink_metadata(&path) {
        Ok(_) => {
            validate_repository_file(&path)?;
            verify_existing_object(repository, &path, identity, bytes, stop)?;
            return Ok(None);
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(LocalPdmError::Io(error)),
    }
    let parent = path.parent().ok_or(LocalPdmError::InvalidRepositoryPath)?;
    let name = path
        .file_name()
        .ok_or(LocalPdmError::InvalidRepositoryPath)?;
    let staging = RepositoryFolder::open(repository, parent, true)?;
    let target = RepositoryFolder::open(repository, parent, false)?;
    let staged = staging.stage(bytes, target, name, stop)?;
    Ok(Some(StagedObject { staged, path }))
}

fn verify_existing_object(
    repository: &Path,
    path: &Path,
    identity: &ReleaseObjectIdentity,
    expected_bytes: &[u8],
    stop: Stop<'_>,
) -> Result<(), LocalPdmError> {
    let actual = read_bounded_repository_file(
        repository,
        path,
        MAX_RELEASE_DEPENDENCY_BYTES,
        LocalPdmError::ObjectConflict {
            sha256: identity.sha256.clone(),
        },
        stop,
    )?;
    if actual != expected_bytes || self::identity(&actual) != *identity {
        return Err(LocalPdmError::ObjectConflict {
            sha256: identity.sha256.clone(),
        });
    }
    Ok(())
}

fn stage_manifest(
    repository: &Path,
    release_id: &str,
    bytes: &[u8],
    stop: Stop<'_>,
) -> Result<Staged, LocalPdmError> {
    let path = release_manifest_path(repository, release_id)?;
    let parent = path.parent().ok_or(LocalPdmError::InvalidRepositoryPath)?;
    let name = path
        .file_name()
        .ok_or(LocalPdmError::InvalidRepositoryPath)?;
    let releases = RepositoryFolder::open(repository, parent, true)?;
    match fs::symlink_metadata(&path) {
        Ok(_) => {
            validate_repository_file(&path)?;
            return Err(LocalPdmError::ReleaseAlreadyExists);
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(LocalPdmError::Io(error)),
    }
    // Written beside `releases/`, not in it: a save cut short leaves its
    // temporary file where the catalog does not read (review 2026-11-26
    // R1126ac-PDM-1201).
    let staging = RepositoryFolder::open(repository, &repository.join("tmp"), true)?;
    staging.stage(bytes, releases, name, stop)
}

fn read_object(
    repository: &Path,
    expected: &ReleaseObjectIdentity,
    stop: Stop<'_>,
) -> Result<Vec<u8>, LocalPdmError> {
    validate_object_identity(expected)?;
    let path = release_object_path(repository, &expected.sha256)?;
    let bytes = match read_bounded_repository_file(
        repository,
        &path,
        MAX_RELEASE_DEPENDENCY_BYTES,
        LocalPdmError::ObjectTampered {
            sha256: expected.sha256.clone(),
        },
        stop,
    ) {
        Err(LocalPdmError::Io(error)) if error.kind() == io::ErrorKind::NotFound => {
            return Err(LocalPdmError::MissingObject {
                sha256: expected.sha256.clone(),
            });
        }
        result => result?,
    };
    if identity(&bytes) != *expected {
        return Err(LocalPdmError::ObjectTampered {
            sha256: expected.sha256.clone(),
        });
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dependency_names_a_file_in_the_folder_relative_or_absolute() {
        let directory = tempfile::tempdir().unwrap();
        let folder = std::path::absolute(directory.path().join("project")).unwrap();
        fs::create_dir_all(folder.join("supplier")).unwrap();
        let part = folder.join("supplier").join("part.step");
        fs::write(&part, b"part").unwrap();

        assert_eq!(
            dependency_source_in_folder(&folder, Path::new("supplier/part.step")).unwrap(),
            part
        );
        assert_eq!(dependency_source_in_folder(&folder, &part).unwrap(), part);
        assert_eq!(
            dependency_source_in_folder(&folder, Path::new("./supplier/part.step")).unwrap(),
            part
        );
        for outside in [
            directory.path().join("part.step"),
            folder
                .join("supplier")
                .join("..")
                .join("..")
                .join("part.step"),
            PathBuf::from("."),
            PathBuf::new(),
        ] {
            assert!(
                matches!(
                    dependency_source_in_folder(&folder, &outside),
                    Err(LocalPdmError::DependencyOutsideFolder(path)) if path == outside
                ),
                "{}",
                outside.display()
            );
        }
    }

    #[test]
    fn dependency_collection_rejects_aggregate_bytes_before_retaining_them() {
        let directory = tempfile::tempdir().unwrap();
        let first = directory.path().join("first.step");
        let second = directory.path().join("second.step");
        fs::write(&first, b"first!").unwrap();
        fs::write(&second, b"second").unwrap();
        let dependencies = [
            ReleaseDependencyInput::new("parts/first.step", first),
            ReleaseDependencyInput::new("parts/second.step", second),
        ];

        assert!(matches!(
            read_release_dependencies(&dependencies, 8, 8, &|| false),
            Err(LocalPdmError::DependenciesTooLarge)
        ));
    }

    fn aggregate_oversized_manifest() -> ReleaseManifest {
        let repeated_object = ReleaseObjectIdentity {
            sha256: "a".repeat(64),
            byte_len: MAX_RELEASE_TOTAL_DEPENDENCY_BYTES as u64 / 2 + 1,
        };
        let payload = ReleasePayload {
            schema: LOCAL_PDM_RELEASE_SCHEMA_V1.to_owned(),
            parent_release_id: None,
            document: ReleasedDocument {
                document_id: 1,
                revision: 0,
                canonical_digest: "digest".to_owned(),
                units: "millimetres".to_owned(),
                object: ReleaseObjectIdentity {
                    sha256: "b".repeat(64),
                    byte_len: 1,
                },
            },
            dependencies: vec![
                ReleasedDependency {
                    logical_path: "parts/first.step".to_owned(),
                    object: repeated_object.clone(),
                },
                ReleasedDependency {
                    logical_path: "parts/second.step".to_owned(),
                    object: repeated_object,
                },
            ],
            audit: ReleaseAudit::new("test", 1, "aggregate bound"),
        };
        let release_id = canonical_payload_identity(&payload).unwrap();
        ReleaseManifest {
            schema: payload.schema,
            release_id,
            parent_release_id: payload.parent_release_id,
            document: payload.document,
            dependencies: payload.dependencies,
            audit: payload.audit,
        }
    }

    #[test]
    fn manifest_rejects_aggregate_dependency_bytes_from_metadata() {
        let manifest = aggregate_oversized_manifest();

        assert!(matches!(
            validate_manifest(&manifest, &manifest.release_id),
            Err(LocalPdmError::DependenciesTooLarge)
        ));
    }

    #[test]
    fn open_rejects_aggregate_dependency_bytes_before_object_io() {
        let directory = tempfile::tempdir().unwrap();
        let manifest = aggregate_oversized_manifest();
        let manifest_path = release_manifest_path(directory.path(), &manifest.release_id).unwrap();
        fs::create_dir_all(manifest_path.parent().unwrap()).unwrap();
        fs::write(&manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();

        assert!(matches!(
            open_release(directory.path(), &manifest.release_id),
            Err(LocalPdmError::DependenciesTooLarge)
        ));
    }
}
