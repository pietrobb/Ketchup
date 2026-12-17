//! Which protocol error code each PDM refusal answers with.
use super::Error;
use ketchup_application::pdm_workflow::PdmWorkflowError;
use ketchup_pdm::local::LocalPdmError;

impl From<PdmWorkflowError> for Error {
    fn from(error: PdmWorkflowError) -> Self {
        let code = match &error {
            PdmWorkflowError::ConfirmationRequired => "confirmation_required",
            PdmWorkflowError::Cancelled => "cancelled",
            PdmWorkflowError::StaleState => "stale_state",
            PdmWorkflowError::Core(error) => match error {
                LocalPdmError::Io(_) | LocalPdmError::Json(_) | LocalPdmError::Persistence(_) => {
                    "pdm_io_error"
                }
                LocalPdmError::StaleSnapshot => "stale_state",
                LocalPdmError::InvalidAudit => "pdm_audit_invalid",
                LocalPdmError::TooManyDependencies
                | LocalPdmError::DependencyTooLarge
                | LocalPdmError::DependenciesTooLarge => "pdm_dependency_limit",
                LocalPdmError::TooManyReleases | LocalPdmError::LineageTooDeep => "pdm_limit",
                LocalPdmError::ParentDocumentMismatch => "pdm_parent_document_mismatch",
                LocalPdmError::NoChangesAgainstParent => "pdm_no_changes",
                LocalPdmError::InvalidLogicalPath | LocalPdmError::DuplicateLogicalPath => {
                    "pdm_dependency_invalid"
                }
                LocalPdmError::DependencyOutsideFolder(..) => "pdm_dependency_outside_folder",
                LocalPdmError::InvalidReleaseId
                | LocalPdmError::ManifestTooLarge
                | LocalPdmError::InvalidManifest
                | LocalPdmError::NonUtf8ReleaseEntry(_)
                | LocalPdmError::InvalidReleaseEntry(_)
                | LocalPdmError::ManifestIdentityMismatch => "pdm_manifest_invalid",
                LocalPdmError::InvalidRepositoryPath => "pdm_repository_invalid",
                LocalPdmError::ReleaseAlreadyExists => "pdm_release_exists",
                LocalPdmError::MissingRelease { .. } => "pdm_release_missing",
                LocalPdmError::MissingObject { .. }
                | LocalPdmError::ObjectTampered { .. }
                | LocalPdmError::ObjectConflict { .. }
                | LocalPdmError::DocumentIdentityMismatch => "pdm_verification_failed",
                LocalPdmError::Cancelled => "cancelled",
            },
        };
        Self::caused_by(code, &error)
    }
}
