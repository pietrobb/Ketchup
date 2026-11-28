//! File > Manufacturing > Shaper Origin: the SVGs a handheld router cuts the
//! made parts from, one per face of each part, with the report, in one ZIP
//! (operator 2026-11-28).

use crate::*;
use ketchup_manufacturing::fabrication::ShaperOriginExport;

impl KetchupApp {
    pub(crate) fn export_current_shaper_origin_to(
        &mut self,
        path: &Path,
    ) -> Result<Written, ExportError> {
        self.side_effect_receipts.clear();
        let snapshot = self.document.current();
        self.rebind_exact_results(&snapshot);
        let result = (|| -> Result<Written, ExportError> {
            if !path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| extension.eq_ignore_ascii_case("zip"))
            {
                return Err(ExportError::Destination {
                    requirement: "an explicit .zip destination",
                });
            }
            let export = self.shaper_origin_export(&snapshot)?;
            let zip = export.zip().map_err(ExportError::failed)?;
            let expected_sha256 = export_target_sha256(path)?;
            let title = self.catalog.text("dialog-export-shaper-origin-title");
            let risk = self.catalog.text("dialog-export-shaper-origin-risk");
            self.authorize_path_side_effect(
                HighRiskClass::ReleaseManufacturingExportWithWarnings,
                "release-shaper-origin",
                &title,
                &risk,
                path,
                &zip,
            )?;
            if expected_sha256.is_some() {
                let title = self.catalog.text("dialog-export-overwrite-title");
                let risk = self.catalog.text("dialog-export-overwrite-risk");
                self.authorize_path_side_effect(
                    HighRiskClass::Overwrite,
                    "overwrite-shaper-origin",
                    &title,
                    &risk,
                    path,
                    &zip,
                )?;
            }
            let current = self.document.current();
            if current.document_id() != snapshot.document_id()
                || current.revision_id() != snapshot.revision_id()
                || current.canonical_digest() != snapshot.canonical_digest()
                || self
                    .shaper_origin_export(&current)?
                    .zip()
                    .map_err(ExportError::failed)?
                    != zip
            {
                return Err(ExportError::ChangedDuringConsent);
            }
            write_export_artifact_if_unchanged(path, &zip, expected_sha256.as_deref())?;
            // What Origin does not cut is named, so it is made another way.
            let lost = export
                .losses
                .iter()
                .map(|loss| format!("{}: {}", loss.part, loss.element))
                .chain(
                    export
                        .not_cut
                        .iter()
                        .map(|part| format!("{}: not cut", part.part)),
                )
                .collect();
            Ok(Written {
                lost,
                ..Written::alone(path)
            })
        })();
        let result = self.report_export_outcome("shaper-origin", path, result);
        self.show_lost(path, &result);
        result
    }

    fn shaper_origin_export(
        &mut self,
        snapshot: &Snapshot,
    ) -> Result<ShaperOriginExport, ExportError> {
        self.current_general_fabrication_projection()?
            .shaper_origin_svgs(snapshot)
            .map_err(ExportError::failed)
    }
}
