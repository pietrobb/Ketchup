//! The release a `pdm_release_create` request asks for.
use super::{Error, Result, string};
use ketchup_application::pdm_workflow::{PdmCreateReleaseRequest, PdmWorkflowError};
use ketchup_pdm::local::{
    LocalPdmError, ReleaseAudit, ReleaseDependencyInput, dependency_source_in_folder,
};
use serde::Deserialize;
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PdmDependencyInput {
    logical_path: String,
    source_path: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PdmAuditInput {
    actor: String,
    created_unix_ms: u64,
    note: String,
}

/// The request with each dependency's file resolved in the folder of
/// `document`, the saved document: a client copies no file from elsewhere.
pub(super) fn pdm_create_request(
    p: &Map<String, Value>,
    document: Option<&Path>,
) -> Result<PdmCreateReleaseRequest> {
    let dependencies: Vec<PdmDependencyInput> = serde_json::from_value(
        p.get("dependencies")
            .cloned()
            .unwrap_or_else(|| Value::Array(Vec::new())),
    )
    .map_err(|error| Error::invalid_because(&error))?;
    let audit: PdmAuditInput = serde_json::from_value(
        p.get("audit")
            .cloned()
            .ok_or_else(|| Error::invalid("missing audit"))?,
    )
    .map_err(|error| Error::invalid_because(&error))?;
    let parent_release_id = match p.get("parent_release_id") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) if !value.is_empty() => Some(value.clone()),
        _ => {
            return Err(Error::invalid(
                "parent_release_id must be null or nonempty string",
            ));
        }
    };
    let folder = document
        .and_then(Path::parent)
        .map(std::path::absolute)
        .transpose()
        .map_err(|error| Error::from(PdmWorkflowError::Core(LocalPdmError::Io(error))))?;
    let dependencies = dependencies
        .into_iter()
        .map(|dependency| {
            let outside = || LocalPdmError::DependencyOutsideFolder(dependency.source_path.clone());
            folder
                .as_deref()
                .ok_or_else(outside)
                .and_then(|folder| dependency_source_in_folder(folder, &dependency.source_path))
                .map(|source| ReleaseDependencyInput::new(dependency.logical_path, source))
                .map_err(|error| Error::from(PdmWorkflowError::Core(error)))
        })
        .collect::<Result<_>>()?;
    Ok(PdmCreateReleaseRequest {
        repository: PathBuf::from(string(p, "repository")?),
        parent_release_id,
        dependencies,
        audit: ReleaseAudit::new(audit.actor, audit.created_unix_ms, audit.note),
    })
}
