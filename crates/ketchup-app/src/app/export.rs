//! Exports of the current model and profiles (DXF, STL, 3MF, GLB, STEP, IGES, CAM, cut lists).

use super::mesh_export_activity::MeshFormat;
use crate::*;
use ketchup_manufacturing::dxf_annotations::DEFAULT_PLAN_SCALE;
use ketchup_manufacturing::fabrication::{
    GeneralFabricationError, ShopElement, ShopFormat, ShopLoss, WoodwopMprOptions,
};

impl KetchupApp {
    pub(crate) fn homag_mpr_program_name(stem: &str) -> String {
        let mut name = stem
            .chars()
            .filter(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '-'))
            .map(|character| character.to_ascii_uppercase())
            .take(12)
            .collect::<String>();
        while name.len() < 12 {
            name.push('0');
        }
        name
    }

    /// A `.zip` destination of HOMAG MPR is the production package: one
    /// program per piece, named by its production code (review 2026-11-01 MF-102).
    pub(crate) fn is_homag_mpr_package_path(path: &Path) -> bool {
        path.extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("zip"))
    }

    pub(crate) fn validate_homag_mpr_path(path: &Path) -> Result<(), ExportError> {
        let invalid_name = || ExportError::Destination {
            requirement: "a program name of exactly 12 ASCII letters, digits, '-' or '_'",
        };
        if Self::is_homag_mpr_package_path(path) {
            return Ok(());
        }
        if !path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("mpr"))
        {
            return Err(ExportError::Destination {
                requirement: "an explicit .mpr destination, or .zip for one program per piece",
            });
        }
        let stem = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .ok_or_else(invalid_name)?;
        if stem.len() != 12
            || !stem
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        {
            return Err(invalid_name());
        }
        Ok(())
    }

    pub(crate) fn choose_export_path(&mut self, extension: &str) -> Option<PathBuf> {
        let (filter_key, suffix) = match extension {
            "dxf" => ("file-filter-dxf", "dxf"),
            "step" => ("file-filter-step", "step"),
            "iges" => ("file-filter-iges", "iges"),
            "stl" => ("file-filter-stl", "stl"),
            "3mf" => ("file-filter-3mf", "3mf"),
            "glb" => ("file-filter-glb", "glb"),
            "dae" => ("file-filter-dae", "dae"),
            "skp" => ("file-filter-skp", "skp"),
            "ketchup-view" => ("file-filter-viewer", "ketchup-view"),
            "csv" => ("file-filter-general-bom", "csv"),
            "xlsx" => ("file-filter-cut-list-xlsx", "xlsx"),
            "nc" => ("file-filter-cam-gcode", "nc"),
            "mpr" => ("file-filter-homag-mpr", "mpr"),
            "mpr-zip" => ("file-filter-homag-mpr-zip", "zip"),
            "jaf-zip" => ("file-jaf-zip", "zip"),
            "btlx" => ("file-filter-btlx", "btlx"),
            "svg" => ("file-filter-svg", "svg"),
            "pdf" => ("file-filter-pdf", "pdf"),
            "png" => ("file-filter-png", "png"),
            "dwg" => ("file-filter-dwg", "dwg"),
            "zip" => ("file-filter-cnc-dxf-zip", "zip"),
            "workshop-zip" => ("file-filter-workshop-package", "zip"),
            "shaper-zip" => ("file-filter-shaper-origin", "zip"),
            _ => unreachable!(
                "the File menu and the takeoff and drawings windows export only DXF, STEP, IGES, STL, 3MF, GLB, DAE, KETCHUP-VIEW, CSV, XLSX, NC, MPR (alone or as a ZIP), BTLx, SVG, PDF, PNG, DWG, ZIP and the workshop package ZIP"
            ),
        };
        let filter_label = self.catalog.text(filter_key);
        let stem = self
            .file
            .path
            .as_deref()
            .and_then(Path::file_stem)
            .and_then(|stem| stem.to_str())
            .filter(|stem| !stem.trim().is_empty())
            .unwrap_or("Untitled");
        let suggested_name = if extension == "jaf-zip" {
            format!("{stem}-JAF.zip")
        } else if extension == "mpr" {
            format!("{}.mpr", Self::homag_mpr_program_name(stem))
        } else {
            format!("{stem}.{suffix}")
        };
        self.dialogs.pick_export_path(ExportRequest {
            filter_label: &filter_label,
            extension: suffix,
            suggested_name: &suggested_name,
        })
    }

    pub(crate) fn export_current_profiles_dxf_to(
        &mut self,
        path: &Path,
    ) -> Result<Written, ExportError> {
        self.export_current_plan_dxf_to(path, DEFAULT_PLAN_SCALE)
    }

    /// The visible profiles and annotations as a DXF plan, its texts sized for `1:scale`;
    /// to a `.dwg` destination the same drawing written as DWG, its dimensions still
    /// DIMENSION entities on the layers of their tags.
    pub(crate) fn export_current_plan_dxf_to(
        &mut self,
        path: &Path,
        scale: f64,
    ) -> Result<Written, ExportError> {
        self.side_effect_receipts.clear();
        let snapshot = self.document.current();
        // As the sheets of the document write it (review 2026-11-04 r19 P3).
        let separator = crate::app::project_drawings::sheet_decimal_mark(
            &self.sheet_catalog(self.sheet_settings().language),
        );
        let extension = path
            .extension()
            .and_then(|extension| extension.to_str())
            .map(str::to_ascii_lowercase);
        let result = match extension.as_deref() {
            Some(format @ ("dxf" | "dwg")) => self
                .annotations_to_export()
                .map_err(ExportError::from)
                .and_then(|annotations| {
                    export_visible_plan_dxf(&snapshot, &annotations, scale, separator)
                        .map_err(ExportError::failed)
                })
                .and_then(|bundle| {
                    let written = if format == "dwg" {
                        ketchup_dwg::dxf_to_dwg(&bundle.dxf).map_err(ExportError::failed)?
                    } else {
                        bundle.dxf.clone()
                    };
                    Ok((format, bundle, written))
                }),
            _ => Err(ExportError::Destination {
                requirement: "an explicit .dxf or .dwg destination",
            }),
        }
        .and_then(|(format, bundle, written)| {
            let report_path = path.with_extension(format!("{format}.loss.txt"));
            let precondition = self.export_precondition(path, &report_path)?;
            let evidence = export_bundle_evidence(
                b"ketchup.current-profiles-dxf-export.v1",
                path,
                &written,
                &report_path,
                bundle.loss_report.as_bytes(),
            );
            self.authorize_export_bundle(
                ExportConsent {
                    class: HighRiskClass::LossyConversion,
                    operation: "export-current-profiles-dxf-with-loss-report",
                    title_key: "dialog-export-dxf-title",
                    risk_key: "dialog-export-dxf-risk",
                    overwrite_title_key: "dialog-export-overwrite-title",
                    overwrite_operations: [
                        "overwrite-current-profiles-dxf-export",
                        "overwrite-current-profiles-dxf-loss-report",
                    ],
                },
                path,
                &report_path,
                &precondition,
                &evidence,
            )?;
            write_export_bundle(
                path,
                &written,
                &report_path,
                bundle.loss_report.as_bytes(),
                &precondition,
            )?;
            Ok(Written {
                omitted_parts: bundle.omitted_parts,
                lost_dimensions: bundle.lost_dimensions,
                ..Written::with_loss_report(path, &report_path)
            })
        });
        let result = self.report_export_outcome("dxf", path, result);
        if let Ok(written) = &result {
            if !written.omitted_parts.is_empty() {
                self.digest = self.catalog.format(
                    "digest-exported-dxf-omitted",
                    &BTreeMap::from([
                        ("path", path.display().to_string()),
                        ("parts", written.omitted_parts.join(", ")),
                    ]),
                );
            }
            if !written.lost_dimensions.is_empty() {
                let lost = self.catalog.format(
                    "digest-exported-lost-dimensions",
                    &BTreeMap::from([("names", written.lost_dimensions.join(", "))]),
                );
                self.digest = format!("{} {lost}", self.digest);
            }
        }
        result
    }

    pub(crate) fn export_current_model_stl_to(
        &mut self,
        path: &Path,
    ) -> Result<Written, ExportError> {
        self.export_mesh_to(MeshFormat::Stl, path)
    }

    pub(crate) fn export_current_model_three_mf_to(
        &mut self,
        path: &Path,
    ) -> Result<Written, ExportError> {
        self.export_mesh_to(MeshFormat::ThreeMf, path)
    }

    pub(crate) fn export_current_model_glb_to(
        &mut self,
        path: &Path,
    ) -> Result<Written, ExportError> {
        self.export_mesh_to(MeshFormat::Glb, path)
    }

    /// COLLADA for SketchUp from the same visible meshes as the GLB export.
    pub(crate) fn export_current_model_dae_to(
        &mut self,
        path: &Path,
    ) -> Result<Written, ExportError> {
        self.export_mesh_to(MeshFormat::Dae, path)
    }

    /// Exports the current visible mesh scene as a native SketchUp 2017 file.
    pub(crate) fn export_current_model_skp_to(
        &mut self,
        path: &Path,
    ) -> Result<Written, ExportError> {
        self.export_mesh_to(MeshFormat::Skp, path)
    }

    pub(crate) fn btlx_export_options(&self) -> BtlxExportOptions {
        let profile_processing_request = match self.window.btlx.profile_strategy {
            BtlxProfileStrategy::PortableFreeContour => {
                BtlxProfileProcessingRequest::PortableFreeContour
            }
            BtlxProfileStrategy::EdgeSawCutsThenMillContour => {
                BtlxProfileProcessingRequest::EdgeSawCutsThenMillContour {
                    intermediate_saw_cuts: self.window.btlx.intermediate_saw_cuts,
                }
            }
        };
        BtlxExportOptions {
            profile_processing_request,
            largest_drill_mm: (self.window.btlx.largest_drill_mm > 0.0)
                .then_some(self.window.btlx.largest_drill_mm),
        }
    }

    pub(crate) fn sole_exportable_sheet_metal_feature_id(&self) -> Result<FeatureId, ExportError> {
        let snapshot = self.document.current();
        let feature_ids = snapshot
            .features()
            .filter(|feature| {
                matches!(feature.kind(), FeatureKind::SheetMetal(_))
                    && !snapshot.feature_is_suppressed(feature.id())
            })
            .map(|feature| feature.id())
            .collect::<Vec<_>>();
        match feature_ids.as_slice() {
            [feature_id] => Ok(*feature_id),
            [] => Err(ExportError::NothingToExport {
                subject: "sheet-metal feature",
            }),
            _ => Err(ExportError::Ambiguous {
                subject: "unsuppressed sheet-metal feature",
            }),
        }
    }

    pub(crate) fn export_current_sheet_metal_manufacturing_to(
        &mut self,
        feature_id: FeatureId,
        path: &Path,
    ) -> Result<Written, ExportError> {
        self.side_effect_receipts.clear();
        let snapshot = self.document.current();
        let result = (|| -> Result<Written, ExportError> {
            if !path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| extension.eq_ignore_ascii_case("dxf"))
            {
                return Err(ExportError::Destination {
                    requirement: "an explicit .dxf destination",
                });
            }
            let projection = project_sheet_metal_manufacturing(&snapshot, feature_id)
                .map_err(ExportError::failed)?;
            let artifacts = projection
                .artifacts(&snapshot)
                .map_err(ExportError::failed)?;
            let bend_table_path = path.with_extension("bends.csv");
            let precondition = self.export_precondition(path, &bend_table_path)?;
            let evidence = export_bundle_evidence(
                b"ketchup.sheet-metal-manufacturing-export.v1",
                path,
                &artifacts.flat_pattern_dxf,
                &bend_table_path,
                &artifacts.bend_table_csv,
            );
            self.authorize_export_bundle(
                ExportConsent {
                    class: HighRiskClass::ReleaseManufacturingExportWithWarnings,
                    operation: "release-sheet-metal-flat-pattern-and-bend-table",
                    title_key: "dialog-export-general-fabrication-title",
                    risk_key: "dialog-export-general-fabrication-risk",
                    overwrite_title_key: "dialog-export-overwrite-title",
                    overwrite_operations: [
                        "overwrite-sheet-metal-flat-pattern",
                        "overwrite-sheet-metal-bend-table",
                    ],
                },
                path,
                &bend_table_path,
                &precondition,
                &evidence,
            )?;
            projection
                .artifacts(&self.document.current())
                .map_err(ExportError::failed)?;
            write_export_bundle(
                path,
                &artifacts.flat_pattern_dxf,
                &bend_table_path,
                &artifacts.bend_table_csv,
                &precondition,
            )?;
            Ok(Written::with_companion(path, &bend_table_path))
        })();
        self.report_export_outcome("general-fabrication", path, result)
    }

    pub(crate) fn export_current_general_fabrication_to(
        &mut self,
        path: &Path,
    ) -> Result<Written, ExportError> {
        self.side_effect_receipts.clear();
        let snapshot = self.document.current();
        let result = (|| -> Result<Written, ExportError> {
            if !path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| extension.eq_ignore_ascii_case("csv"))
            {
                return Err(ExportError::Destination {
                    requirement: "an explicit .csv destination",
                });
            }
            let projection = self.current_general_fabrication_projection()?;
            let bom = projection
                .bom_export(&snapshot)
                .map_err(ExportError::failed)?;
            let drawings = projection
                .drawing_svg(&snapshot)
                .map_err(ExportError::failed)?;
            let drawing_path = path.with_extension("drawings.svg");
            let precondition = self.export_precondition(path, &drawing_path)?;
            let evidence = export_bundle_evidence(
                b"ketchup.general-fabrication-export.v1",
                path,
                &bom,
                &drawing_path,
                &drawings,
            );
            self.authorize_export_bundle(
                ExportConsent {
                    class: HighRiskClass::ReleaseManufacturingExportWithWarnings,
                    operation: "release-general-fabrication-bom-and-drawings",
                    title_key: "dialog-export-general-fabrication-title",
                    risk_key: "dialog-export-general-fabrication-risk",
                    overwrite_title_key: "dialog-export-overwrite-title",
                    overwrite_operations: [
                        "overwrite-general-fabrication-bom",
                        "overwrite-general-fabrication-drawings",
                    ],
                },
                path,
                &drawing_path,
                &precondition,
                &evidence,
            )?;
            write_export_bundle(path, &bom, &drawing_path, &drawings, &precondition)?;
            Ok(Written::with_companion(path, &drawing_path))
        })();
        self.report_export_outcome("general-fabrication", path, result)
    }

    pub(crate) fn export_current_member_cut_list_to(
        &mut self,
        path: &Path,
    ) -> Result<Written, ExportError> {
        self.side_effect_receipts.clear();
        let snapshot = self.document.current();
        let result = (|| -> Result<Written, ExportError> {
            if !path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| extension.eq_ignore_ascii_case("csv"))
            {
                return Err(ExportError::Destination {
                    requirement: "an explicit .csv destination",
                });
            }
            let weldment = self
                .current_general_fabrication_projection()?
                .weldment
                .ok_or(ExportError::NothingToExport {
                    subject: "weldment",
                })?;
            let cut_list = weldment
                .cut_list_export(&snapshot)
                .map_err(ExportError::failed)?;
            let drawing = weldment
                .drawing_svg(&snapshot)
                .map_err(ExportError::failed)?;
            let drawing_path = path.with_extension("svg");
            let precondition = self.export_precondition(path, &drawing_path)?;
            let evidence = export_bundle_evidence(
                b"ketchup.weldment-cut-list-export.v1",
                path,
                &cut_list,
                &drawing_path,
                &drawing,
            );
            self.authorize_export_bundle(
                ExportConsent {
                    class: HighRiskClass::ReleaseManufacturingExportWithWarnings,
                    operation: "release-weldment-cut-list-and-drawing",
                    title_key: "dialog-export-general-fabrication-title",
                    risk_key: "dialog-export-general-fabrication-risk",
                    overwrite_title_key: "dialog-export-overwrite-title",
                    overwrite_operations: [
                        "overwrite-weldment-cut-list",
                        "overwrite-weldment-drawing",
                    ],
                },
                path,
                &drawing_path,
                &precondition,
                &evidence,
            )?;
            let current = self.document.current();
            let current_weldment = self
                .current_general_fabrication_projection()?
                .weldment
                .ok_or(ExportError::NothingToExport {
                    subject: "weldment",
                })?;
            if current_weldment
                .cut_list_export(&current)
                .map_err(ExportError::failed)?
                != cut_list
                || current_weldment
                    .drawing_svg(&current)
                    .map_err(ExportError::failed)?
                    != drawing
            {
                return Err(ExportError::ChangedDuringConsent);
            }
            write_export_bundle(path, &cut_list, &drawing_path, &drawing, &precondition)?;
            Ok(Written::with_companion(path, &drawing_path))
        })();
        self.report_export_outcome("general-fabrication", path, result)
    }

    /// The woodWOP options of File > Manufacturing: the router tool chosen there.
    pub(crate) fn woodwop_options(&self) -> WoodwopMprOptions {
        WoodwopMprOptions {
            vertical_pocket_tool_number: Some(self.window.btlx.homag_router_tool)
                .filter(|tool| *tool != 0),
        }
    }

    pub(crate) fn export_current_model_homag_mpr_to(
        &mut self,
        path: &Path,
    ) -> Result<Written, ExportError> {
        self.export_homag_to(path, false)
    }

    pub(super) fn export_jaf_to(&mut self, path: &Path) -> Result<Written, ExportError> {
        self.export_homag_to(path, true)
    }

    fn export_homag_to(&mut self, path: &Path, jaf: bool) -> Result<Written, ExportError> {
        self.side_effect_receipts.clear();
        let snapshot = self.document.current();
        let result = (|| -> Result<Written, ExportError> {
            if jaf && !Self::is_homag_mpr_package_path(path) {
                return Err(ExportError::Destination {
                    requirement: "a .zip package for JAF setups",
                });
            }
            Self::validate_homag_mpr_path(path)?;
            let package = Self::is_homag_mpr_package_path(path);
            let options = self.woodwop_options();
            let render = |projection: &GeneralFabricationProjection, snapshot: &Snapshot| {
                if jaf {
                    projection.woodwop_mpr_4_0_jaf_zip(snapshot, options)
                } else if package {
                    projection.woodwop_mpr_4_0_production_zip(snapshot, options)
                } else {
                    projection.woodwop_mpr_4_0_drill_export(snapshot)
                }
                .map_err(ExportError::failed)
            };
            let projection = self.current_general_fabrication_projection()?;
            let mpr = render(&projection, &snapshot)?;
            let woodwop = ShopFormat::Woodwop {
                vertical_pocket_tool: package && options.vertical_pocket_tool_number.is_some(),
            };
            let lost = lost(projection.admit(&snapshot, woodwop))?;
            let expected_sha256 = export_target_sha256(path)?;
            let title = self.catalog.text(if jaf {
                "file-jaf-zip"
            } else {
                "dialog-export-homag-mpr-title"
            });
            let risk = self.catalog.text(if jaf {
                "dialog-export-jaf-risk"
            } else {
                "dialog-export-homag-mpr-risk"
            });
            self.authorize_path_side_effect(
                HighRiskClass::ReleaseManufacturingExportWithWarnings,
                "release-homag-woodwop-mpr",
                &title,
                &risk,
                path,
                &mpr,
            )?;
            if expected_sha256.is_some() {
                let title = self.catalog.text("dialog-export-overwrite-title");
                let risk = self.catalog.text("dialog-export-overwrite-risk");
                self.authorize_path_side_effect(
                    HighRiskClass::Overwrite,
                    "overwrite-homag-woodwop-mpr",
                    &title,
                    &risk,
                    path,
                    &mpr,
                )?;
            }
            let current = self.document.current();
            let current_projection = self.current_general_fabrication_projection()?;
            if current.document_id() != snapshot.document_id()
                || current.revision_id() != snapshot.revision_id()
                || current.canonical_digest() != snapshot.canonical_digest()
                || render(&current_projection, &current)? != mpr
            {
                return Err(ExportError::ChangedDuringConsent);
            }
            write_export_artifact_if_unchanged(path, &mpr, expected_sha256.as_deref())?;
            Ok(Written {
                lost,
                ..Written::alone(path)
            })
        })();
        let format = if jaf { "jaf" } else { "homag-mpr" };
        let result = self.report_export_outcome(format, path, result);
        self.show_lost(path, &result);
        result
    }

    /// Tells the user what a machine file leaves unmade (review 2026-11-09 MF-305).
    pub(super) fn show_lost(&mut self, path: &Path, result: &Result<Written, ExportError>) {
        if let Ok(written) = result
            && !written.lost.is_empty()
        {
            self.digest = self.catalog.format(
                "digest-exported-lost",
                &BTreeMap::from([
                    ("path", path.display().to_string()),
                    ("lost", written.lost.join("; ")),
                ]),
            );
        }
    }

    /// Tools > Assign production codes: every made piece without a code a HOMAG
    /// program can be named by gets the next free 12-digit one, one Undo step;
    /// pieces with a usable code keep it (review 2026-11-02 MF-120). False when
    /// no piece needs one or the made pieces are not known yet.
    pub(crate) fn assign_production_codes(&mut self) -> bool {
        let snapshot = self.document.current();
        let assignments = match self.current_general_fabrication_projection() {
            Ok(projection) => projection.production_code_assignments(&snapshot),
            Err(rejection) => {
                self.digest = self.catalog.format(
                    "digest-production-codes-failed",
                    &BTreeMap::from([("reason", rejection.to_string())]),
                );
                return false;
            }
        };
        if assignments.is_empty() {
            self.digest = self.catalog.text("digest-production-codes-kept");
            return false;
        }
        let count = assignments.len();
        let commands = assignments
            .into_iter()
            .map(
                |(instance_path, code)| CanonicalCommand::SetProductionCode {
                    instance_path,
                    code: Some(code),
                },
            )
            .collect();
        if let Err(error) = self.apply_batch_with_work_recovery(&CommandBatch::new(commands)) {
            self.digest = self.catalog.format(
                "digest-production-codes-failed",
                &BTreeMap::from([("reason", error.to_string())]),
            );
            return false;
        }
        self.digest = self.catalog.format(
            "digest-production-codes-assigned",
            &BTreeMap::from([("count", count.to_string())]),
        );
        true
    }

    pub(crate) fn export_current_model_btlx_to(
        &mut self,
        path: &Path,
    ) -> Result<Written, ExportError> {
        self.side_effect_receipts.clear();
        let snapshot = self.document.current();
        self.rebind_exact_results(&snapshot);
        let options = self.btlx_export_options();
        let result = (|| -> Result<Written, ExportError> {
            let projection = self.current_general_fabrication_projection()?;
            let btlx = projection
                .btlx_2_3_1_export_with_options(&snapshot, options)
                .map_err(ExportError::failed)?;
            let support_report = projection
                .btlx_support_report(&snapshot, options)
                .map_err(ExportError::failed)?;
            let lost = lost(projection.admit(&snapshot, ShopFormat::Btlx))?;
            let report_path = path.with_extension("btlx.support.txt");
            let precondition = self.export_precondition(path, &report_path)?;
            let mut evidence = btlx.clone();
            evidence.extend_from_slice(support_report.as_bytes());
            self.authorize_export_bundle(
                ExportConsent {
                    class: HighRiskClass::ReleaseManufacturingExportWithWarnings,
                    operation: "release-hundegger-btlx-with-support-report",
                    title_key: "dialog-export-btlx-title",
                    risk_key: "dialog-export-btlx-risk",
                    overwrite_title_key: "dialog-export-overwrite-title",
                    overwrite_operations: [
                        "overwrite-hundegger-btlx-export",
                        "overwrite-hundegger-btlx-support-report",
                    ],
                },
                path,
                &report_path,
                &precondition,
                &evidence,
            )?;
            write_export_bundle(
                path,
                &btlx,
                &report_path,
                support_report.as_bytes(),
                &precondition,
            )?;
            Ok(Written {
                lost,
                ..Written::with_support_report(path, &report_path)
            })
        })();
        let result = self.report_export_outcome("btlx", path, result);
        self.show_lost(path, &result);
        result
    }

    pub(crate) fn export_current_model_step_to(
        &mut self,
        path: &Path,
    ) -> Result<Written, ExportError> {
        self.export_exchange_to(super::exchange_export::ExchangeFormat::Step, path)
    }

    pub(crate) fn export_current_model_iges_to(
        &mut self,
        path: &Path,
    ) -> Result<Written, ExportError> {
        self.export_exchange_to(super::exchange_export::ExchangeFormat::Iges, path)
    }
}

pub(super) fn export_bundle_evidence(
    domain: &[u8],
    primary_path: &Path,
    primary: &[u8],
    report_path: &Path,
    report: &[u8],
) -> Vec<u8> {
    let mut evidence = domain.to_vec();
    for (path, artifact) in [(primary_path, primary), (report_path, report)] {
        let path = path.to_string_lossy();
        evidence.extend_from_slice(&(path.len() as u64).to_le_bytes());
        evidence.extend_from_slice(path.as_bytes());
        evidence.extend_from_slice(&(artifact.len() as u64).to_le_bytes());
        evidence.extend_from_slice(artifact);
    }
    evidence
}

/// The pin holes a machine file leaves unmade in bought parts, as
/// `<part>: <element>` (review 2026-11-09 MF-305).
fn lost(
    losses: Result<Vec<ShopLoss>, GeneralFabricationError>,
) -> Result<Vec<String>, ExportError> {
    Ok(losses
        .map_err(ExportError::failed)?
        .into_iter()
        .filter(|loss| matches!(loss.element, ShopElement::UnmadePinHole(_)))
        .map(|loss| format!("{}: {}", loss.part, loss.element))
        .collect())
}
