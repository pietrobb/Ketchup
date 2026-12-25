//! `file action=export_drawings`: the project drawings of the visible layers as
//! a numbered set of sheets (a plan per storey, sections, elevations), one PDF
//! or a DXF or DWG per sheet, with the title block and format kept in the
//! document; with `sheet_id`, a drawing sheet of the document as DXF or DWG.

use super::consent::replace_consent::{ANSWER_HOLDS, Consent, Replacing};
use super::project_drawings_job::exports_project_drawings;
use super::{LiveBridge, Request, Stamp, failed_because, failure, record_rejection, rejected};
use crate::KetchupApp;
use crate::app::drawing_sheet_export::{
    DrawingSheetExportError, ExportedDrawingSheet, SheetFileFormat, drawing_sheet_bytes,
    drawing_sheet_target, publish_drawing_sheet,
};
use crate::app::project_drawings::{
    ExportedSet, ProjectDrawingsError, ProjectDrawingsJob, SetFileFormat, SetOwner, SetTargets,
    SheetRequest, keep_free_fields_of, project_drawings_targets, publish_project_drawings,
    removed_sheets, set_list_path, sheet_decimal_mark, written_files,
};
use crate::app::room_table_file::room_table_bytes;
use crate::app::underlay_export::PublishGate;
use crate::export_bundle::ExportTransactionError;
use ketchup_manufacturing::dxf_annotations::MAX_PLAN_SCALE;
use ketchup_manufacturing::project_drawings::{
    DetailError, DetailView, DrawingSet, FARTHEST_PLACE_MM, ProjectView, Room, SCALES, SheetLabel,
    StoreyTableProblem, ViewId, ViewPlace, ViewScale,
};
use ketchup_manufacturing::revision_table::SheetRevision;
use ketchup_manufacturing::title_block::{
    SheetFormat, SheetLanguage, SheetSettings, StoreyLevels, TitleBlockTemplate, TitleField,
};
use ketchup_model::drawing::DrawingSheetId;
use ketchup_model::drawing_export::{DxfCurves, SheetAnnotations};
use ketchup_model::drawing_pens::{PenTable, PenTableError};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// The parameters of `file action=export_drawings`: the project set of the
/// visible layers, its settings kept in the document first, or with
/// `sheet_id` a drawing sheet of the document.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ExportDrawingsRequest {
    #[serde(default)]
    pub expected: Option<Stamp>,
    pub path: String,
    #[serde(default)]
    pub sheet_id: Option<u64>,
    #[serde(default)]
    pub format: Option<String>,
    #[serde(default)]
    pub title_block: BTreeMap<TitleField, String>,
    /// Only the plan, with the annotations, rather than all seven views.
    #[serde(default)]
    pub plan_only: bool,
    /// N of the scale 1:N the sheet is drawn at; the sheet picks it when absent.
    #[serde(default)]
    pub drawing_scale: Option<f64>,
    /// The language the sheets are titled in, kept in the document:
    /// cs, sk or en, auto for the window's; absent keeps the document's.
    #[serde(default)]
    pub sheet_language: Option<String>,
    /// Replaces a PDF or a drawing sheet's file at `path` that is not the
    /// one the document last wrote there (review 2026-11-04 MCP-140), as
    /// the user agreed when asked (r19 SEC-161).
    #[serde(default)]
    pub replace: bool,
    /// Takes the DXF or DWG set at `path` of another project for this
    /// one's, as the user agreed when asked (review 2026-11-04 r19 MF-162).
    #[serde(default)]
    pub take_over: bool,
    /// Preview the project set without keeping settings, asking or publishing.
    #[serde(default)]
    pub dry_run: bool,
    /// The height of ±0,000 in whole millimetres, kept in the document:
    /// `"auto"` finds it from the model; absent keeps the document's
    /// (review 2026-11-04 r19 P3).
    #[serde(default)]
    pub zero_level_mm: Option<Value>,
    /// The table of storeys, kept in the document: a list of
    /// `{finished_floor_mm, structural_mm}`, or `"auto"` to find them from
    /// the model; absent keeps the document's (review 2026-11-08 MF-241).
    #[serde(default)]
    pub storeys: Option<Value>,
    /// The altitude of ±0,000 above sea level in whole millimetres, kept
    /// in the document and written beside its level mark; `"none"`
    /// writes none; absent keeps the document's.
    #[serde(default)]
    pub zero_altitude_mm: Option<Value>,
    /// The direction of north in degrees counter-clockwise from the model's
    /// +y, kept in the document; `"none"` takes it away; absent keeps the
    /// document's (review 2026-11-08 §5.2).
    #[serde(default)]
    pub north_deg: Option<Value>,
    /// The revisions of the set, oldest first, kept in the document in place
    /// of its own; absent keeps the document's (review 2026-11-08 §5.3).
    #[serde(default)]
    pub revisions: Option<Vec<SheetRevision>>,
    /// The number each sheet's title block writes in place of "n / N" ("C.1"), in
    /// the set's order, for this export alone; a blank one keeps the sheet's own.
    #[serde(default)]
    pub sheet_numbers: Vec<String>,
    /// The title of each sheet in place of what it shows, as `sheet_numbers`.
    #[serde(default)]
    pub sheet_titles: Vec<String>,
    /// The captions under each sheet's views in their order, as `sheet_numbers`
    /// (review 2026-11-27 R1127-SH-1).
    #[serde(default)]
    pub sheet_view_titles: Vec<Vec<String>>,
    /// The user's pen table (`ketchup.drawing-pens.v1`) laid over the standard one, for
    /// this export alone: the pens and roles it names change, the rest stay.
    #[serde(default)]
    pub pen_table: Option<Box<Value>>,
    /// The values of the title block template's free fields by their keys, kept in the
    /// document; an empty value empties its cell (permit roadmap WP-1.8).
    #[serde(default)]
    pub title_free_fields: BTreeMap<String, String>,
    /// The office's title block layout (`ketchup.title-block.v1`) in place of the
    /// library's for the sheet language, kept in the document for every later
    /// export; the string `standard` goes back to the library's.
    #[serde(default)]
    pub title_block_template: Option<Box<Value>>,
    /// The named rooms (permit roadmap WP-1.5), kept in the document in place of
    /// its own: each a point inside it and its number, name, floor finish,
    /// clear height and free fields; absent keeps the document's.
    #[serde(default)]
    pub rooms: Option<Vec<Room>>,
    /// Where the room table is also written as a spreadsheet: a local
    /// absolute path ending in .csv or .xlsx, beside the set (WP-1.5).
    #[serde(default)]
    pub room_table_path: Option<Box<str>>,
    /// Ends the set with a drawing register listing every sheet: its number,
    /// title, scale and format (permit roadmap WP-1.9).
    #[serde(default)]
    pub drawing_register: bool,
    /// A `.pdf` path gets a PDF of each sheet beside it, numbered as a DXF
    /// set's sheets, in place of one PDF of all sheets (permit roadmap WP-1.10).
    #[serde(default)]
    pub pdf_per_sheet: bool,
    /// The details cropped from the sections, each at its own scale of 1:5 to 1:20,
    /// on a sheet per scale after the elevations (permit roadmap WP-1.9).
    #[serde(default)]
    pub details: Vec<DetailRequest>,
    /// Where the user places views on their sheets (permit roadmap WP-1.9), kept in the
    /// document in place of its own for every later export; absent keeps the document's.
    #[serde(default)]
    pub view_places: Option<Vec<ViewPlace>>,
    /// The scales the user gives plans, sections and elevations of their own (permit
    /// roadmap WP-1.9), kept in the document in place of its own for every later export;
    /// absent keeps the document's.
    #[serde(default)]
    pub view_scales: Option<Vec<ViewScale>>,
}

/// A detail of the set: a crop of a section drawn again at a scale of its own.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DetailRequest {
    pub section: DetailSection,
    /// The lower-left and upper-right corners of the crop in the section's view
    /// millimetres: up the world's z, along the longitudinal section the world's x and
    /// along the cross section its -y (y and x when the model is longer in y).
    pub corners_mm: [[f64; 2]; 2],
    /// The scale 1:N: 5, 10 or 20.
    pub scale: u32,
    /// Its caption; "Detail n" in the sheet language when absent or blank.
    #[serde(default)]
    pub title: String,
    /// Drawn on the sheet of the section it crops, at its own scale, rather than on a
    /// sheet of details.
    #[serde(default)]
    pub beside_section: bool,
}

/// The section a detail crops.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DetailSection {
    LongitudinalSection,
    CrossSection,
}

/// The export `request` asks for, if it is one.
fn export_of(request: Request) -> Option<ExportDrawingsRequest> {
    match request {
        Request::ExportDrawings(export) => Some(*export),
        _ => None,
    }
}

/// The details of `requested`, checked.
///
/// # Errors
/// The [`DetailError`] of the first that cannot be drawn.
fn detail_views(requested: Vec<DetailRequest>) -> Result<Vec<DetailView>, DetailError> {
    requested
        .into_iter()
        .enumerate()
        .map(|(index, detail)| {
            let view = DetailView {
                section: match detail.section {
                    DetailSection::LongitudinalSection => ProjectView::LongitudinalSection,
                    DetailSection::CrossSection => ProjectView::CrossSection,
                },
                corners: detail.corners_mm,
                scale: detail.scale,
                title: detail.title,
                beside_section: detail.beside_section,
            };
            view.check(index).map(|()| view)
        })
        .collect()
}

fn sheet_format(name: &str) -> Result<Option<SheetFormat>, &'static str> {
    if name.eq_ignore_ascii_case("auto") {
        return Ok(None);
    }
    SheetFormat::ALL
        .into_iter()
        .find(|format| format.name().eq_ignore_ascii_case(name))
        .map(Some)
        .ok_or("invalid_sheet_format")
}

impl LiveBridge {
    pub(super) fn export_drawings(
        app: &mut KetchupApp,
        request: Request,
        ui_busy: bool,
    ) -> Result<Value, &'static str> {
        if exports_project_drawings(&request) {
            // The project set, drawn here: only the in-process caller waits
            // for it, as a client's export is a job (review 2026-11-01 UI-100).
            let (started, job) = start_export(app, request, ui_busy)?;
            let made = job.render(started.file_format, &AtomicBool::new(false));
            return finish_export(app, started, made, None).map_err(export_failed);
        }
        let export = Self::sheet_export_of(app, request, ui_busy)?;
        let target = export.target.clone();
        let made = export.run(&PublishGate::default());
        finish_sheet(app, &target, made).map_err(|refusal| sheet_refused(&target, refusal))
    }

    /// The export of the drawing sheet `request` names, checked; a client's
    /// runs it as a job (review 2026-11-06 P3).
    pub(super) fn sheet_export_of(
        app: &mut KetchupApp,
        request: Request,
        ui_busy: bool,
    ) -> Result<SheetExport, &'static str> {
        let Some(ExportDrawingsRequest {
            expected,
            path,
            sheet_id: Some(id),
            format,
            title_block,
            plan_only,
            drawing_scale,
            sheet_language,
            replace,
            take_over,
            dry_run,
            zero_level_mm,
            storeys,
            zero_altitude_mm,
            north_deg,
            revisions,
            sheet_numbers,
            sheet_titles,
            sheet_view_titles,
            pen_table,
            title_free_fields,
            title_block_template,
            rooms,
            room_table_path,
            drawing_register,
            pdf_per_sheet,
            details,
            view_places,
            view_scales,
        }) = export_of(request)
        else {
            return Err(failure(
                "invalid_params",
                "export_drawings of a drawing sheet needs its sheet_id.",
                json!({}),
            ));
        };
        Self::guard(app, &expected)?;
        Self::available(app, ui_busy)?;
        if format.is_some()
            || !title_block.is_empty()
            || plan_only
            || drawing_scale.is_some()
            || sheet_language.is_some()
            || take_over
            || dry_run
            || zero_level_mm.is_some()
            || storeys.is_some()
            || zero_altitude_mm.is_some()
            || north_deg.is_some()
            || revisions.is_some()
            || !sheet_numbers.is_empty()
            || !sheet_titles.is_empty()
            || !sheet_view_titles.is_empty()
            || pen_table.is_some()
            || !title_free_fields.is_empty()
            || title_block_template.is_some()
            || rooms.is_some()
            || room_table_path.is_some()
            || drawing_register
            || pdf_per_sheet
            || !details.is_empty()
            || view_places.is_some()
            || view_scales.is_some()
        {
            return Err(failure(
                "invalid_params",
                "format, title_block, title_free_fields, title_block_template, plan_only, drawing_scale, sheet_language, zero_level_mm, storeys, zero_altitude_mm, north_deg, revisions, sheet_numbers, sheet_titles, sheet_view_titles, pen_table, rooms, room_table_path, drawing_register, pdf_per_sheet, details, view_places, view_scales, dry_run and take_over belong to the project sheets; a drawing sheet keeps its own page, views, scale and title block.",
                json!({"sheet_id": id}),
            ));
        }
        let format =
            SheetFileFormat::of_path(Path::new(&path)).filter(|_| local_absolute_path(&path));
        let Some(format) = format else {
            return Err(failure(
                "invalid_path",
                "A drawing sheet is written to a local absolute path ending in .dxf, .dwg, .svg or .pdf (no network share, device or stream).",
                json!({"path": path}),
            ));
        };
        let target = SheetTarget {
            path: PathBuf::from(path),
            id: DrawingSheetId(id),
            format,
        };
        if app.exact.task.is_some() {
            return Err(sheet_failed(&target, DrawingSheetExportError::Evaluating));
        }
        // Whether the file there is the document's own is told off the
        // window, by its SHA-256; one there at all is asked about.
        if replace
            && std::fs::symlink_metadata(&target.path).is_ok()
            && let Some(code) = replace_declined(app, &target.path)
        {
            return Err(code);
        }
        Ok(SheetExport {
            target,
            replace,
            snapshot: app.document.current(),
            results: app.exact.results.clone(),
            annotations: app.followed_annotations(),
            words: app.parts_list_words(),
            written: app.written_drawings(),
        })
    }
}

/// N of a scale 1:N a sheet is drawn at: a whole number from 1 to 100 000.
fn sheet_scale(scale: f64) -> Result<u32, &'static str> {
    let whole = (scale.fract() == 0.0 && (1.0..=MAX_PLAN_SCALE).contains(&scale))
        .then(|| format!("{scale:.0}").parse::<u32>().ok())
        .flatten();
    whole.ok_or_else(|| {
        failure(
            "invalid_params",
            format!(
                "drawing_scale is N of the scale 1:N of the sheet, a whole number from 1 to {MAX_PLAN_SCALE}."
            ),
            json!({"drawing_scale": scale}),
        )
    })
}

/// Whether the file at `path`, of SHA-256 `existing`, is kept: it is not the
/// last one the document wrote there and the client did not say `replace`. No
/// one confirms an overwrite for a client, as the window's Save dialog does for
/// the user, so a PDF the user added pages to or a DWG of someone else's is
/// kept (review 2026-11-04 MCP-140) and the client is told to ask the user
/// (r19 SEC-161).
fn kept_unless_asked(app: &KetchupApp, path: &Path, existing: Option<&str>, replace: bool) -> bool {
    existing.is_some_and(|sha256| !replace && !app.wrote_drawing(path, sha256))
}

/// The answer to an export [`kept_unless_asked`] refused.
fn not_its_own(path: &Path) -> &'static str {
    failure(
        "drawings_target_exists",
        format!(
            "{} is not the file this document's last export wrote there (another program's, or changed since), so it is not replaced. Export to another path, or export again with replace: true and the window asks the user whether to replace it.",
            path.display()
        ),
        json!({"path": path.display().to_string()}),
    )
}

/// The code refusing a client's `replace` or `take_over` of the file at
/// `path`, which the export did not write, unless the user agreed in the
/// window (review 2026-11-08 SEC-182). Before, the schema told the AI to ask
/// and the flag alone replaced the file. The window asks once this request is
/// answered, so the client hears at once that it asks (VRAT-8b).
pub(super) fn replace_declined(app: &mut KetchupApp, path: &Path) -> Option<&'static str> {
    let details = json!({"path": path.display().to_string()});
    match app.client_replace_consent(Replacing::File(path.to_path_buf())) {
        Consent::Agreed => None,
        Consent::Asking => Some(asking(
            format!("{} is not replaced yet", path.display()),
            details,
        )),
        Consent::Declined(reason) => Some(failure(
            "drawings_replace_declined",
            format!(
                "{reason} {} was not replaced and nothing was written; export to another path, or ask the user again.",
                path.display()
            ),
            details,
        )),
    }
}

/// The code refusing a client's `take_over` of the set listed at `list` unless
/// the user, shown every file of it the export replaces, agreed in the window.
fn take_over_declined(
    app: &mut KetchupApp,
    list: &Path,
    taken: &SetTargets,
) -> Option<&'static str> {
    let files: Vec<PathBuf> = taken.keys().cloned().collect();
    let details = json!({"path": list.display().to_string(), "files": files.len()});
    let replacing = Replacing::Set {
        list: list.to_path_buf(),
        files,
    };
    match app.client_replace_consent(replacing) {
        Consent::Agreed => None,
        Consent::Asking => Some(asking(
            format!("The set listed in {} is not taken over yet", list.display()),
            details,
        )),
        Consent::Declined(reason) => Some(failure(
            "drawings_replace_declined",
            format!(
                "{reason} The set listed in {} was not taken over and nothing was written; export to another path, or ask the user again.",
                list.display()
            ),
            details,
        )),
    }
}

/// The answer to a replace the window now asks the user about: `what` is not
/// done yet.
fn asking(what: String, mut details: Value) -> &'static str {
    let minutes = ANSWER_HOLDS.as_secs() / 60;
    details["asked_in_window"] = json!(true);
    details["answer_holds_minutes"] = json!(minutes);
    failure(
        "awaiting_user_confirmation",
        format!(
            "{what}: the window now asks the user whether to, and nothing was written. Tell the user to answer in the Kečup window, then send the same export again within {minutes} minutes; their answer holds for the file as it is now."
        ),
        details,
    )
}

/// The export transaction's own reason within `error`.
fn transaction_error<'a>(
    error: &'a (dyn std::error::Error + 'static),
) -> Option<&'a ExportTransactionError> {
    let mut next = Some(error);
    while let Some(error) = next {
        if let Some(found) = error.downcast_ref::<ExportTransactionError>() {
            return Some(found);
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

/// The answer to a drawing that could not be written because of `error`; a
/// file another program holds open (a PDF viewer, a CAD program, which
/// Windows will not let be replaced) or one the export may not replace is
/// named, with what the user can do about it.
fn write_failed(error: impl std::error::Error + Send + Sync + 'static) -> &'static str {
    const ERROR_SHARING_VIOLATION: i32 = 32;
    const ERROR_LOCK_VIOLATION: i32 = 33;
    let (code, reason, file) = match transaction_error(&error) {
        Some(ExportTransactionError::Io { path, cause })
            if cfg!(windows)
                && matches!(
                    cause.raw_os_error(),
                    Some(ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION)
                ) =>
        {
            (
                "drawings_target_in_use",
                "is open in another program (a PDF viewer or a CAD program), so it cannot be replaced; close it there and export again",
                path,
            )
        }
        // The file there is another program's; the one it replaced is kept
        // beside it, hidden, and named (review 2026-11-04 P3).
        Some(ExportTransactionError::OriginalPreserved { path, preserved }) => {
            return failure(
                "drawings_target_exists",
                format!(
                    "{} was replaced by another program while the drawings were written, so they were not written there; the file it replaced is kept as {}. Rename it back if it is the one you want, or export to another path.",
                    path.display(),
                    preserved.display()
                ),
                json!({
                    "path": path.display().to_string(),
                    "preserved": preserved.display().to_string(),
                    "changed_by_another": path.display().to_string(),
                }),
            );
        }
        Some(ExportTransactionError::TargetChanged { path }) => {
            return failure(
                "drawings_target_exists",
                format!(
                    "{} is not a file this project's earlier export of these drawings wrote (or it changed while they were drawn), so it is not replaced; rename or move it, or export the drawings to another folder. Nothing was written; the file is as it was.",
                    path.display()
                ),
                json!({
                    "path": path.display().to_string(),
                    "changed_by_another": path.display().to_string(),
                }),
            );
        }
        _ => return failed_because("drawings_write_failed", error),
    };
    failure(
        code,
        format!(
            "{} {reason}. Nothing was written; the file is as it was.",
            file.display()
        ),
        json!({"path": file.display().to_string()}),
    )
}

/// Which sheet is written where, as a format.
#[derive(Clone)]
pub(super) struct SheetTarget {
    path: PathBuf,
    id: DrawingSheetId,
    format: SheetFileFormat,
}

/// A drawing sheet's export as it runs off the window (review 2026-11-06 P3:
/// the SHA-256 of the file at the path was taken on the window's thread):
/// what the sheet is drawn from and which files are the document's own.
pub(super) struct SheetExport {
    pub(super) target: SheetTarget,
    replace: bool,
    snapshot: ketchup_model::document::Snapshot,
    results: ketchup_model::exact_product::ExactResultRegistry,
    annotations: std::sync::Arc<ketchup_model::annotation::follow::FollowedAnnotations>,
    words: ketchup_model::drawing::PartsListWords,
    /// The drawing files the document wrote, by their key.
    written: std::collections::BTreeMap<String, String>,
}

impl SheetTarget {
    pub(super) fn path(&self) -> &Path {
        &self.path
    }
}

/// Why a sheet was not written.
pub(super) enum SheetRefusal {
    /// The file at the path is not the one the document last wrote there.
    NotItsOwn,
    /// Cancelled before the sheet took the place of the file.
    Cancelled,
    Failed(DrawingSheetExportError),
}

pub(super) type SheetMade = Result<ExportedDrawingSheet, SheetRefusal>;

impl SheetExport {
    /// Draws drawing sheet as DXF, or that DXF as an AutoCAD 2018 DWG (exact
    /// views, hidden edges on their own layer), and writes it, unless `gate`
    /// was cancelled first.
    pub(super) fn run(self, gate: &PublishGate) -> SheetMade {
        let SheetTarget { path, id, format } = self.target;
        // The sheet's own file is replaced, as it is exported again after an
        // edit (Měchenice MECH-2); one saved there while the sheet was
        // projected is kept (review 2026-10-18 MCP-3).
        let replacing = drawing_sheet_target(&path).map_err(SheetRefusal::Failed)?;
        if replacing.as_deref().is_some_and(|sha256| {
            !self.replace && !crate::app::written_drawings::listed(&self.written, &path, sha256)
        }) {
            return Err(SheetRefusal::NotItsOwn);
        }
        let (exported, bytes) = drawing_sheet_bytes(
            &self.snapshot,
            &self.results,
            &self.annotations,
            &self.words,
            id,
            format,
        )
        .map_err(SheetRefusal::Failed)?;
        if !gate.begin_publish() {
            return Err(SheetRefusal::Cancelled);
        }
        publish_drawing_sheet(&path, &bytes, replacing.as_deref()).map_err(SheetRefusal::Failed)?;
        Ok(exported)
    }
}

/// The answer to a sheet that could not be written because of `error`.
fn sheet_failed(target: &SheetTarget, error: DrawingSheetExportError) -> &'static str {
    let id = target.id;
    match error {
        DrawingSheetExportError::NotFound(_) => failure(
            "drawing_sheet_not_found",
            format!(
                "The document has no drawing sheet {}; inspect action=summary lists its drawing_sheets.",
                id.0
            ),
            json!({"sheet_id": id.0}),
        ),
        DrawingSheetExportError::Evaluating => failure(
            "drawings_unavailable",
            "The exact evaluation is still running; the sheet would draw old solids.",
            json!({"sheet_id": id.0}),
        ),
        DrawingSheetExportError::Projection(_) | DrawingSheetExportError::Export(_) => {
            failed_because("drawings_unavailable", error)
        }
        DrawingSheetExportError::Dwg(_) => failed_because("dwg_conversion_failed", error),
        DrawingSheetExportError::Write(_) => write_failed(error),
    }
}

/// The answer to a sheet for `target` that was not written.
pub(super) fn sheet_refused(target: &SheetTarget, refusal: SheetRefusal) -> &'static str {
    match refusal {
        SheetRefusal::NotItsOwn => not_its_own(&target.path),
        SheetRefusal::Cancelled => "request_cancelled",
        SheetRefusal::Failed(error) => sheet_failed(target, error),
    }
}

/// The answer to the sheet `made` for `target`; a sheet written is noted as
/// the document's.
pub(super) fn finish_sheet(
    app: &mut KetchupApp,
    target: &SheetTarget,
    made: SheetMade,
) -> Result<Value, SheetRefusal> {
    let SheetTarget { path, id, format } = target;
    let sheet = made?;
    app.wrote_drawings([(path.clone(), sheet.sha256.clone())]);
    let (id, format, path) = (*id, *format, path.display().to_string());
    Ok(json!({
        "exported": true,
        "path": path,
        "sheet_id": id.0,
        "sheet": sheet.name,
        "file_format": format.extension(),
        "views": sheet.views,
        "visible_lines": sheet.visible_lines,
        "hidden_lines": sheet.hidden_lines,
        "dxf_curves": dxf_curves(&sheet.curves),
        "annotations": sheet_annotations(&sheet.annotations),
        "bytes": sheet.bytes,
        "basis": "drawing_sheet_exact_projection",
        "dirty": app.is_dirty(),
    }))
}

/// Most exact curves named one by one in an export result; the count is complete.
const NAMED_CURVES: usize = 100;

/// The plan annotations the sheet's top views drew, by kind, and those left
/// out: all of them without a top view, a dimension straight up or down, and by
/// name one that would reach past the border and one written as `?` because what it
/// measured is gone.
fn sheet_annotations(annotations: &SheetAnnotations) -> Value {
    json!({
        "texts": annotations.texts,
        "dimensions": annotations.dimensions,
        "leaders": annotations.leaders,
        "lines": annotations.lines,
        "without_plan_view": annotations.without_plan_view,
        "outside_plan": annotations.outside_plan,
        "off_sheet": annotations.off_sheet.iter().take(NAMED_CURVES).collect::<Vec<_>>(),
        "off_sheet_count": annotations.off_sheet.len(),
        "lost": annotations.lost.iter().take(NAMED_CURVES).collect::<Vec<_>>(),
        "lost_count": annotations.lost.len(),
    })
}

/// Exact circles written as CIRCLE/ARC, the projected lines they replace, and
/// every exact curve the DXF keeps as lines, named with the reason.
fn dxf_curves(curves: &DxfCurves) -> Value {
    json!({
        "circles": curves.circles,
        "arcs": curves.arcs,
        "replaced_lines": curves.replaced_lines,
        "curves_as_lines": curves.polyline_curves.iter().take(NAMED_CURVES).map(|curve| json!({
            "id": curve.stable_curve_id,
            "curve": curve.curve_kind,
            "reason": curve.reason,
        })).collect::<Vec<_>>(),
        "curves_as_lines_count": curves.polyline_curves.len(),
    })
}

/// The one path policy, shared with the MCP server.
pub(super) use ketchup_mcp::path_policy::local_absolute_path;

/// A project drawings export the window has taken: the settings it keeps in
/// the document and what restores them when no file is written.
pub(super) struct StartedDrawings {
    pub(super) path: String,
    pub(super) file_format: SetFileFormat,
    /// The files there the set may replace, taken before it is drawn.
    targets: SetTargets,
    /// Before hashes for Connect, only where the user agreed to replace a file.
    approved_replacements: SetTargets,
    preview: Option<SetPreview>,
    previous: SheetSettings,
    previously_unsaved: bool,
    /// The project the set is drawn from and its file.
    owner: SetOwner,
    /// The settings as the export left them in the document.
    kept: Option<SheetSettings>,
    /// Where the room table is also written as a spreadsheet.
    room_table: Option<RoomTableTarget>,
}

/// Where a set export also writes its room table, and the SHA-256 of the file
/// there it may replace (none: no file may be there).
pub(super) struct RoomTableTarget {
    path: PathBuf,
    xlsx: bool,
    replacing: Option<String>,
}

/// Whether a room table at `path` is an XLSX (else a CSV); none when it is not
/// a local absolute path ending in .csv or .xlsx.
fn room_table_xlsx(path: &str) -> Option<bool> {
    let extension = Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase);
    match extension.as_deref() {
        Some("csv") if local_absolute_path(path) => Some(false),
        Some("xlsx") if local_absolute_path(path) => Some(true),
        _ => None,
    }
}

/// Writes the room table `bytes` at `target` through a temporary file, in
/// place only of the file it may replace; gives what the file there held
/// (none: it was new).
fn write_room_table(
    target: &RoomTableTarget,
    bytes: &[u8],
) -> Result<Option<Vec<u8>>, ProjectDrawingsError> {
    let previous = target
        .replacing
        .as_ref()
        .map(|_| std::fs::read(&target.path))
        .transpose()
        .map_err(ProjectDrawingsError::Write)?;
    crate::export_bundle::write_export_artifact_if_unchanged(
        &target.path,
        bytes,
        target.replacing.as_deref(),
    )
    .map_err(|error| ProjectDrawingsError::Write(std::io::Error::other(error)))?;
    Ok(previous)
}

/// Puts back what the room table `bytes` written at `target` replaced (none:
/// removes it), while the file still holds them; a set that was not written
/// leaves no table of it.
fn take_back_room_table(target: &RoomTableTarget, bytes: &[u8], previous: Option<Vec<u8>>) {
    let result = match previous {
        Some(previous) => crate::export_bundle::write_export_artifact_if_unchanged(
            &target.path,
            &previous,
            Some(&ketchup_model::graph::sha256_hex(bytes)),
        )
        .map_err(std::io::Error::other),
        None => std::fs::remove_file(&target.path),
    };
    if let Err(error) = result {
        ketchup_rejection::log!(
            "the room table {} of a set that was not written was not taken back: {error}",
            target.path.display()
        );
    }
}

impl StartedDrawings {
    /// Puts back the settings the export kept: nothing was written. Settings
    /// the user changed since, or another document's, stay as they are; they
    /// are kept in the file, outside Undo (review 2026-11-02 MCP-122).
    pub(super) fn undo(&self, app: &mut KetchupApp) {
        if app.document.current().document_id() != self.owner.document
            || app.stored_sheet_settings().ok() != self.kept
        {
            return;
        }
        app.store_sheet_settings(self.previous.clone());
        app.drawings.unsaved = self.previously_unsaved;
    }
}

/// The height of ±0,000 a client names: whole millimetres, or `"auto"`
/// (none kept) for the one found from the model; none for any other value.
fn zero_level(value: &Value) -> Option<Option<i32>> {
    if value == "auto" {
        return Some(None);
    }
    value
        .as_i64()
        .and_then(|height| i32::try_from(height).ok())
        .map(Some)
}

/// The table of storeys a client names: a list of `{finished_floor_mm,
/// structural_mm}` in whole millimetres, or `"auto"` (none kept) to find the
/// storeys from the model; none for any other value.
fn storey_table(value: &Value) -> Option<Vec<StoreyLevels>> {
    if value == "auto" {
        return Some(Vec::new());
    }
    serde_json::from_value::<Vec<StoreyLevels>>(value.clone())
        .ok()
        .filter(|table| !table.is_empty())
}

/// The altitude of ±0,000 a client names: whole millimetres, or `"none"`.
fn zero_altitude(value: &Value) -> Option<Option<i32>> {
    if value == "none" {
        return Some(None);
    }
    value
        .as_i64()
        .and_then(|altitude| i32::try_from(altitude).ok())
        .map(Some)
}

/// The direction of north a client names in degrees, in tenths of a degree
/// as the document keeps it, or `"none"`.
fn north_tenths(value: &Value) -> Option<Option<i32>> {
    if value == "none" {
        return Some(None);
    }
    // The range the drawings window's field keeps.
    let degrees = value
        .as_f64()
        .filter(|degrees| (-360.0..=360.0).contains(degrees))?;
    format!("{:.0}", degrees * 10.0).parse().ok().map(Some)
}

/// Why a row of the table of storeys was refused or reported, as the answer
/// names it.
fn storey_problem(problem: StoreyTableProblem) -> Value {
    match problem {
        StoreyTableProblem::StructureAboveFloor => json!("structure_above_floor"),
        StoreyTableProblem::SameFloorAs(other) => json!({"same_floor_as": other}),
        StoreyTableProblem::OutsideModel => json!("outside_model"),
        StoreyTableProblem::ThickBuildUp => json!("thick_build_up"),
        StoreyTableProblem::NoFloorInModel => json!("no_floor_in_model"),
        StoreyTableProblem::NotInTable => json!("not_in_table"),
    }
}

/// The standard pen table with the user's `pen_table` laid over it.
fn pens(pen_table: &Value) -> Result<PenTable, PenTableError> {
    PenTable::standard().and_then(|standard| standard.with_user_json(&pen_table.to_string()))
}

/// The field and sheet index of the first sheet number, title or view caption
/// holding a control character. Each is one line of the title block or of a
/// DXF/DWG TEXT, so a line break among them is refused (review 2026-11-27 LBL-1).
fn label_with_control(
    numbers: &[String],
    titles: &[String],
    view_titles: &[Vec<String>],
) -> Option<(&'static str, usize)> {
    let control = |value: &String| value.chars().any(char::is_control);
    let single = |field, values: &[String]| Some((field, values.iter().position(control)?));
    single("sheet_numbers", numbers)
        .or_else(|| single("sheet_titles", titles))
        .or_else(|| {
            let index = view_titles
                .iter()
                .position(|captions| captions.iter().any(control))?;
            Some(("sheet_view_titles", index))
        })
}

/// The number, title and view captions of each sheet a client names, in the set's order.
fn sheet_labels(
    numbers: Vec<String>,
    titles: Vec<String>,
    view_titles: Vec<Vec<String>>,
) -> Vec<SheetLabel> {
    let count = numbers.len().max(titles.len()).max(view_titles.len());
    let mut labels = vec![SheetLabel::default(); count];
    for (label, number) in labels.iter_mut().zip(numbers) {
        label.number = number;
    }
    for (label, title) in labels.iter_mut().zip(titles) {
        label.title = title;
    }
    for (label, captions) in labels.iter_mut().zip(view_titles) {
        label.view_titles = captions;
    }
    labels
}

/// The most rooms a document names.
const MOST_ROOMS: usize = 5000;

/// The most view places a document keeps.
const MOST_VIEW_PLACES: usize = 1000;

/// The index of the first of `places` no sheet can take, and why.
fn view_place_problem(places: &[ViewPlace]) -> Option<(usize, &'static str)> {
    if places.len() > MOST_VIEW_PLACES {
        return Some((
            MOST_VIEW_PLACES,
            "a document keeps at most 1000 view places.",
        ));
    }
    places.iter().enumerate().find_map(|(index, place)| {
        if place
            .at_mm
            .iter()
            .any(|value| !(0..=FARTHEST_PLACE_MM).contains(value))
        {
            Some((index, "at_mm is whole millimetres from 0 to 10000 right of and below the sheet's top left corner."))
        } else if places[..index]
            .iter()
            .any(|earlier| earlier.view == place.view)
        {
            Some((index, "another place places the same view."))
        } else {
            None
        }
    })
}

/// The index of the first of `scales` no view can take, and why.
fn view_scale_problem(scales: &[ViewScale]) -> Option<(usize, &'static str)> {
    if scales.len() > MOST_VIEW_PLACES {
        return Some((
            MOST_VIEW_PLACES,
            "a document keeps at most 1000 view scales.",
        ));
    }
    scales.iter().enumerate().find_map(|(index, scale)| {
        if matches!(scale.view, ViewId::Situation | ViewId::Detail { .. }) {
            Some((index, "a plan, a section or an elevation takes a scale of its own; a detail keeps its own and the site plan its sheet's."))
        } else if !SCALES.contains(&scale.scale) {
            Some((index, "scale is one of 10, 20, 25, 50, 75, 100, 200, 250, 500 or 1000."))
        } else if scales[..index]
            .iter()
            .any(|earlier| earlier.view == scale.view)
        {
            Some((index, "another scale is given for the same view."))
        } else {
            None
        }
    })
}

/// The index of the first of the named `rooms` a plan cannot label, and why.
fn room_problem(rooms: &[Room]) -> Option<(usize, &'static str)> {
    if rooms.len() > MOST_ROOMS {
        return Some((MOST_ROOMS, "a document names at most 5000 rooms."));
    }
    let mut numbers = std::collections::BTreeSet::new();
    rooms.iter().enumerate().find_map(|(index, room)| {
        let mut texts = [&room.number, &room.name, &room.floor_finish]
            .into_iter()
            .chain(room.fields.keys())
            .chain(room.fields.values());
        let problem = if room.number.trim().is_empty() {
            Some("a room is labelled by its number, which is empty.")
        } else if texts.any(|text| text.chars().any(char::is_control)) {
            Some(
                "a room's number, name, floor finish and fields are one line each, without a line break, tab or other control character.",
            )
        } else if !numbers.insert(room.number.trim()) {
            Some("another room has the same number.")
        } else {
            None
        };
        problem.map(|problem| (index, problem))
    })
}

/// The table of storeys as an answer names it, and where its storeys came from.
fn storeys_answer(settings: &SheetSettings) -> Value {
    if settings.storeys.is_empty() {
        json!("auto")
    } else {
        json!(settings.storeys)
    }
}

/// Takes the project set export `request`: keeps its settings in the document
/// and takes what the set is drawn from; [`finish_export`] writes what was
/// drawn from it.
pub(super) fn start_export(
    app: &mut KetchupApp,
    request: Request,
    ui_busy: bool,
) -> Result<(StartedDrawings, ProjectDrawingsJob), &'static str> {
    let Some(ExportDrawingsRequest {
        expected,
        path,
        sheet_id: None,
        format,
        title_block,
        plan_only,
        drawing_scale,
        sheet_language,
        replace,
        take_over,
        dry_run,
        zero_level_mm,
        storeys,
        zero_altitude_mm,
        north_deg,
        revisions,
        sheet_numbers,
        sheet_titles,
        sheet_view_titles,
        pen_table,
        title_free_fields,
        title_block_template,
        rooms,
        room_table_path,
        drawing_register,
        pdf_per_sheet,
        details,
        view_places,
        view_scales,
    }) = export_of(request)
    else {
        return Err("invalid_request");
    };
    LiveBridge::guard(app, &expected)?;
    LiveBridge::available(app, ui_busy)?;
    if let Some((field, index)) =
        label_with_control(&sheet_numbers, &sheet_titles, &sheet_view_titles)
    {
        return Err(failure(
            "invalid_params",
            format!(
                "{field} are one line each, without a line break, tab or other control character."
            ),
            json!({"field": field, "index": index}),
        ));
    }
    let request = SheetRequest {
        plan_only,
        register: drawing_register,
        details: detail_views(details).map_err(|error| {
            record_rejection(
                &rejected("invalid_params").caused_by(error),
                json!({"field": "details"}),
            );
            "invalid_params"
        })?,
        scale: drawing_scale.map(sheet_scale).transpose()?,
        labels: sheet_labels(sheet_numbers, sheet_titles, sheet_view_titles),
        pens: pen_table
            .as_deref()
            .map(pens)
            .transpose()
            .map_err(|error| {
                record_rejection(
                    &rejected("invalid_params").caused_by(error),
                    json!({"field": "pen_table"}),
                );
                "invalid_params"
            })?,
    };
    // Kept in the document: "standard" goes back to the library's layout.
    let title_template = match title_block_template.as_deref() {
        None => None,
        Some(Value::String(name)) if name == "standard" => Some(None),
        Some(template) => {
            let json = template.to_string();
            let template = TitleBlockTemplate::from_json(&json).map_err(|error| {
                record_rejection(
                    &rejected("invalid_params").caused_by(error),
                    json!({"field": "title_block_template"}),
                );
                "invalid_params"
            })?;
            Some(Some((json, template)))
        }
    };
    let path = path.as_str();
    let target = Path::new(path);
    let file_format = SetFileFormat::of_path(target).filter(|_| local_absolute_path(path));
    let Some(file_format) = file_format else {
        return Err(failure(
            "invalid_path",
            "The drawings are written to a local absolute path ending in .pdf (one file of all sheets, or with pdf_per_sheet a file per sheet beside it), or .dxf or .dwg (a file per sheet beside it, numbered: plan-01.dxf, plan-02.dxf, …); no network share, device or stream.",
            json!({"path": path}),
        ));
    };
    let file_format = match (file_format, pdf_per_sheet) {
        (SetFileFormat::Pdf, true) => SetFileFormat::SheetPdfs,
        (format, false) => format,
        (_, true) => {
            return Err(failure(
                "invalid_params",
                "pdf_per_sheet writes the sheets of a .pdf path each as a PDF; a .dxf or .dwg set is a file per sheet anyway.",
                json!({"path": path}),
            ));
        }
    };
    let format = format.as_deref().map(sheet_format).transpose()?;
    // Unset keeps the stored language; `auto` stores none, the window's language.
    let language = match sheet_language.as_deref() {
        None => None,
        Some("auto") => Some(None),
        Some(code) => Some(Some(SheetLanguage::from_code(code).ok_or_else(|| {
            failure(
                "invalid_params",
                "sheet_language is cs, sk or en, the language the sheets are titled in, or auto for the window's language.",
                json!({"sheet_language": code}),
            )
        })?)),
    };
    let zero_level = zero_level_mm
        .as_ref()
        .map(|value| {
            zero_level(value).ok_or_else(|| {
                failure(
                    "invalid_params",
                    "zero_level_mm is the height of ±0,000 in whole millimetres of the model, or auto to find it from the model.",
                    json!({"zero_level_mm": value}),
                )
            })
        })
        .transpose()?;
    let storeys = storeys
        .as_ref()
        .map(|value| {
            storey_table(value).ok_or_else(|| {
                failure(
                    "invalid_params",
                    "storeys is a list of {finished_floor_mm, structural_mm} in whole millimetres of the model, one per storey, or auto to find the storeys from the model.",
                    json!({"storeys": value}),
                )
            })
        })
        .transpose()?;
    let zero_altitude_mm = zero_altitude_mm
        .as_ref()
        .map(|value| {
            zero_altitude(value).ok_or_else(|| {
                failure(
                    "invalid_params",
                    "zero_altitude_mm is the altitude of ±0,000 above sea level in whole millimetres (245300 for 245,300 m), or none to write none.",
                    json!({"zero_altitude_mm": value}),
                )
            })
        })
        .transpose()?;
    let north_tenths_deg = north_deg
        .as_ref()
        .map(|value| {
            north_tenths(value).ok_or_else(|| {
                failure(
                    "invalid_params",
                    "north_deg is the direction of north in degrees counter-clockwise from the model's +y, from -360 to 360, or none when it is not known.",
                    json!({"north_deg": value}),
                )
            })
        })
        .transpose()?;
    if let Some((index, problem)) = rooms.as_deref().and_then(room_problem) {
        return Err(failure(
            "invalid_params",
            format!("rooms[{index}]: {problem}"),
            json!({"field": "rooms", "index": index}),
        ));
    }
    if let Some((index, problem)) = view_places.as_deref().and_then(view_place_problem) {
        return Err(failure(
            "invalid_params",
            format!("view_places[{index}]: {problem}"),
            json!({"field": "view_places", "index": index}),
        ));
    }
    if let Some((index, problem)) = view_scales.as_deref().and_then(view_scale_problem) {
        return Err(failure(
            "invalid_params",
            format!("view_scales[{index}]: {problem}"),
            json!({"field": "view_scales", "index": index}),
        ));
    }
    if app.exact.task.is_some() {
        return Err(failure(
            "drawings_unavailable",
            "The exact evaluation is still running; the sheet would miss parts.",
            json!({}),
        ));
    }
    if let Some(field) = title_block
        .keys()
        .find(|field| !TitleField::EDITABLE.contains(field))
    {
        return Err(failure(
            "invalid_params",
            format!(
                "title_block.{} is filled in by the sheet itself.",
                field.key()
            ),
            json!({}),
        ));
    }
    // The set exported again after an edit replaces its files (Měchenice
    // MECH-2): the PDF the window last wrote at the path, or the sheets of
    // this project's earlier set its list names; one saved there while the
    // set is drawn is kept (review 2026-10-18 MCP-3).
    let owner = app.drawing_set_owner();
    let mut preview = dry_run.then(SetPreview::default);
    let mut approved_replacements = SetTargets::new();
    let targets = match project_drawings_targets(target, file_format, &owner, false) {
        Err(ProjectDrawingsError::SetOfAnotherProject { list, .. }) if take_over || dry_run => {
            let taken = project_drawings_targets(target, file_format, &owner, true)
                .map_err(export_failed)?;
            if let Some(plan) = &mut preview {
                plan.take_over = true;
            } else if let Some(code) = take_over_declined(app, &list, &taken) {
                return Err(code);
            } else {
                approved_replacements.clone_from(&taken);
            }
            Ok(taken)
        }
        targets => targets,
    }
    .map_err(export_failed)?;
    let mut check_replace = |path: &Path, existing: Option<&str>| {
        if kept_unless_asked(app, path, existing, false) {
            if let Some(plan) = &mut preview {
                plan.replace.push(path.to_path_buf());
            } else if !replace {
                return Err(not_its_own(path));
            } else if let Some(code) = replace_declined(app, path) {
                return Err(code);
            } else if let Some(before) = existing {
                approved_replacements.insert(path.to_path_buf(), before.to_owned());
            }
        }
        Ok(())
    };
    if file_format == SetFileFormat::Pdf {
        check_replace(target, targets.get(target).map(String::as_str))?;
    }
    // The room table's file is checked as the PDF is: one there is replaced
    // only when the document's last export wrote it, or once the user agrees.
    let room_table = match room_table_path.as_deref() {
        None => None,
        Some(room_path) => {
            let Some(xlsx) = room_table_xlsx(room_path) else {
                return Err(failure(
                    "invalid_path",
                    "room_table_path is a local absolute path ending in .csv or .xlsx; no network share, device or stream.",
                    json!({"room_table_path": room_path}),
                ));
            };
            let room_target = PathBuf::from(room_path);
            let replacing =
                crate::export_bundle::export_target_sha256(&room_target).map_err(write_failed)?;
            check_replace(&room_target, replacing.as_deref())?;
            Some(RoomTableTarget {
                path: room_target,
                xlsx,
                replacing,
            })
        }
    };
    let previous = app.stored_sheet_settings().map_err(|reason| {
        failure(
            "drawings_unavailable",
            format!(
                "The sheet settings stored in the document do not read ({reason}); they are kept as they are. The user can fill in the title block again in the window."
            ),
            json!({}),
        )
    })?;
    let mut started = StartedDrawings {
        path: path.to_owned(),
        file_format,
        targets,
        approved_replacements,
        preview,
        previous: previous.clone(),
        previously_unsaved: app.drawings.unsaved,
        owner,
        kept: None,
        room_table,
    };
    let mut settings = previous;
    if let Some(format) = format {
        settings.format = format;
    }
    if let Some(language) = language {
        settings.language = language;
    }
    if let Some(zero_level) = zero_level {
        settings.zero_level_mm = zero_level;
    }
    if let Some(storeys) = storeys {
        settings.storeys = storeys;
    }
    if let Some(zero_altitude_mm) = zero_altitude_mm {
        settings.zero_altitude_mm = zero_altitude_mm;
    }
    if let Some(north_tenths_deg) = north_tenths_deg {
        settings.north_tenths_deg = north_tenths_deg;
    }
    if let Some(revisions) = revisions {
        settings.revisions = revisions;
    }
    if let Some(rooms) = rooms {
        settings.rooms = rooms;
    }
    if let Some(view_places) = view_places {
        settings.view_places = view_places;
    }
    if let Some(view_scales) = view_scales {
        settings.view_scales = view_scales;
    }
    settings.title_block.extend(title_block);
    let replaces_template = title_template.is_some();
    if let Some(template) = title_template {
        settings.title_template = template.map(|(json, _)| json);
    }
    let free_keys = title_free_fields.keys().cloned().collect::<Vec<_>>();
    settings.free_fields.extend(title_free_fields);
    // Validate the proposed settings without touching the document during a preview.
    let template = settings.title_template(app.sheet_language_for(&settings));
    if let Ok(template) = &template
        && let Some(key) = free_keys
            .iter()
            .find(|key| !template.free_fields.iter().any(|free| &free.key == *key))
    {
        let keys = template
            .free_fields
            .iter()
            .map(|free| free.key.as_str())
            .collect::<Vec<_>>();
        return Err(failure(
            "invalid_params",
            format!(
                "title_free_fields.{key} is not a free field of the title block template; its free fields are {}.",
                if keys.is_empty() {
                    "none".to_owned()
                } else {
                    keys.join(", ")
                }
            ),
            json!({"field": format!("title_free_fields.{key}"), "free_fields": keys}),
        ));
    }
    // Another template keeps only the free values it shows.
    if replaces_template && let Ok(template) = &template {
        keep_free_fields_of(&mut settings, template);
    }
    if dry_run {
        let job = app
            .project_drawings_job_with_settings(request, app.without_title_defaults(settings))
            .map_err(export_failed)?;
        return Ok((started, job));
    }
    app.store_sheet_settings(settings);
    started.kept = app.stored_sheet_settings().ok();
    match app.project_drawings_job_for(request) {
        Ok(job) => Ok((started, job)),
        Err(error) => {
            started.undo(app);
            Err(export_failed(error))
        }
    }
}

/// Permissions a real export would still have to obtain. No consent is consumed.
#[derive(Default)]
struct SetPreview {
    take_over: bool,
    replace: Vec<PathBuf>,
}

impl SetPreview {
    fn answer(
        &self,
        started: &StartedDrawings,
        set: &DrawingSet,
    ) -> Result<Value, ProjectDrawingsError> {
        use crate::app::project_drawings::{numbered_sheet_files, set_file_paths};
        let path = Path::new(&started.path);
        let format = started.file_format;
        let paths = set_file_paths(path, format, set.sheets.len());
        let remove = removed_sheets(path, format, &started.targets, &paths);
        let mut create = Vec::new();
        let mut replace = Vec::new();
        let mut blocked = Vec::new();
        let list = (format != SetFileFormat::Pdf).then(|| set_list_path(path, format));
        for file in paths.iter().chain(list.iter()) {
            if started.targets.contains_key(file) {
                replace.push(file.clone());
            } else {
                // An unlisted or edited sheet (or an unrelated list) cannot be taken over.
                match std::fs::symlink_metadata(file) {
                    Ok(_) => blocked.push(file.clone()),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => create.push(file.clone()),
                    Err(e) => return Err(ProjectDrawingsError::Write(e)),
                }
            }
        }
        if list.is_some() {
            blocked.extend(
                numbered_sheet_files(path, format)
                    .into_iter()
                    .filter(|file| !paths.contains(file) && !started.targets.contains_key(file)),
            );
            blocked.sort();
        }
        let mut foreign = self.replace.clone();
        if self.take_over {
            foreign.extend(started.targets.keys().cloned());
        }
        foreign.extend(blocked.iter().cloned());
        if let Some(table) = &started.room_table {
            if table.replacing.is_some() {
                replace.push(table.path.clone());
            } else {
                create.push(table.path.clone());
            }
        }
        let sheets = set
            .sheets
            .iter()
            .enumerate()
            .map(|(index, sheet)| {
                let file = paths.get(index).unwrap_or(&paths[0]);
                json!({"number": sheet.number, "title": sheet.title, "path": file})
            })
            .collect::<Vec<_>>();
        Ok(json!({
            "dry_run": true, "exported": false, "sheets": sheets,
            "create": create, "replace": replace, "remove": remove,
            "foreign": foreign, "blocked": blocked,
            "requires_take_over": self.take_over, "requires_replace": !self.replace.is_empty(),
        }))
    }
}

/// Writes what was `made` for the export `started`, or puts back its
/// settings. The settings stay in the document only with the sheet they were
/// written on, and the sheet only as a new file: one saved at the path while
/// it was projected is kept (review 2026-10-18 MCP-3).
pub(super) fn finish_export(
    app: &mut KetchupApp,
    started: StartedDrawings,
    made: Result<(DrawingSet, Vec<Vec<u8>>), ProjectDrawingsError>,
    request: Option<&Arc<AtomicBool>>,
) -> Result<Value, ProjectDrawingsError> {
    if let Some(preview) = &started.preview {
        let (set, _) = made?;
        return preview.answer(&started, &set);
    }
    let path = started.path.clone();
    let file_format = started.file_format;
    let mut written = Vec::new();
    let language = app.sheet_settings().language;
    let exported = made.and_then(|(set, files)| {
        // The room table in the sheets' language, written first and taken back
        // when the set is not: the set and its table are written together or
        // not at all.
        let table = started.room_table.as_ref().map(|target| {
            let catalog = app.sheet_catalog(language);
            let bytes = room_table_bytes(
                &set.rooms,
                &catalog,
                target.xlsx,
                sheet_decimal_mark(&catalog),
            );
            (target, bytes)
        });
        let previous_table = table
            .as_ref()
            .map(|(target, bytes)| write_room_table(target, bytes))
            .transpose()?;
        let published = publish_project_drawings(
            Path::new(&path),
            file_format,
            &files,
            &started.targets,
            &started.owner,
        );
        let paths = match published {
            Ok(paths) => paths,
            Err(error) => {
                if let (Some((target, bytes)), Some(previous)) = (&table, previous_table) {
                    take_back_room_table(target, bytes, previous);
                }
                return Err(error);
            }
        };
        written = written_files(
            Path::new(&path),
            file_format,
            &started.owner,
            &paths,
            &files,
        );
        written.extend(table.map(|(target, bytes)| {
            (
                target.path.clone(),
                ketchup_model::graph::sha256_hex(&bytes),
            )
        }));
        if let Some(request) = request {
            app.live.write_log.published_drawings(
                request,
                &written,
                &started.approved_replacements,
            );
        }
        Ok(ExportedSet { set, paths })
    });
    app.wrote_drawings(written);
    let exported = match exported {
        Ok(exported) => exported,
        Err(error) => {
            started.undo(app);
            return Err(error);
        }
    };
    let settings = app.sheet_settings();
    // The kept office template by its name, else the library's.
    let template_name = match app.title_template() {
        Ok(template) if settings.title_template.is_some() => template.name,
        _ => "standard".to_owned(),
    };
    let set = &exported.set;
    let sheets = set
        .sheets
        .iter()
        .enumerate()
        .map(|(index, sheet)| {
            let file = exported.paths.get(index).or(exported.paths.first());
            json!({
                "number": sheet.number,
                "shows": sheet.kind,
                "title": sheet.title,
                "format": sheet.format.name(),
                "views": sheet.views,
                "annotations": sheet.annotations,
                "underlay_lines": sheet.underlay_lines,
                "underlay_images": sheet.underlay_images,
                "underlay_images_left_out": sheet.underlay_images_left_out,
                "legend": sheet.legend,
                "legend_left_out": sheet.legend_left_out,
                "buildups": sheet.buildups,
                "situation": sheet.situation,
                "path": file.map(|file| file.display().to_string()),
            })
        })
        .collect::<Vec<_>>();
    Ok(json!({
        "exported": true,
        "path": path,
        "file_format": file_format.extension(),
        "files": exported.paths.iter().map(|file| file.display().to_string()).collect::<Vec<_>>(),
        // A DXF or DWG set's list of its sheets, written beside them.
        "set_list": (file_format != SetFileFormat::Pdf)
            .then(|| set_list_path(Path::new(&path), file_format).display().to_string()),
        // The old sheets beyond the new last, removed with the set.
        "removed_files": removed_sheets(Path::new(&path), file_format, &started.targets, &exported.paths)
            .iter()
            .map(|file| file.display().to_string())
            .collect::<Vec<_>>(),
        "scale": format!("1:{}", set.scale),
        "sheet_count": set.sheets.len(),
        "sheets": sheets,
        "annotations": set.annotations(),
        "printed_as_question_mark": set.printed_as_question_mark(),
        "underlay_images_left_out": set.underlay_images_left_out(),
        "rooms_not_dimensioned": set.rooms_not_dimensioned(),
        // Each storey's measured rooms, unnamed spaces, unmeasured rooms and
        // area, the usable floor area the room table states, the named rooms'
        // sum and the floor the walls close unrounded.
        "room_table": json!({
            "storeys": set.rooms.storeys.iter().map(|storey| json!({
                "storey": storey.storey,
                "rooms": storey.rooms.len(),
                "unnamed_spaces": storey.unnamed_spaces.len(),
                "rooms_not_measured": storey.rooms_not_measured.len(),
                "area_m2": storey.area_m2,
            })).collect::<Vec<_>>(),
            "area_m2": set.rooms.area_m2,
            "rooms_area_m2": set.rooms.rooms_area_m2,
            "usable_area_m2": set.rooms.usable_area_m2,
            "complete": set.rooms.is_complete(),
            // The spreadsheet room_table_path asked for, written with the set.
            "file": started.room_table.as_ref().map(|target| target.path.display().to_string()),
        }),
        // The places kept in the document, and the indices of those that place no view.
        "view_places": settings.view_places,
        "view_places_unused": set.view_places_unused,
        // The scales kept in the document, and the indices of those that scale no view.
        "view_scales": settings.view_scales,
        "view_scales_unused": set.view_scales_unused,
        "format_setting": settings.format.map_or("auto", SheetFormat::name),
        "sheet_language": settings.language.map_or("auto", SheetLanguage::code),
        "zero_level_mm": settings.zero_level_mm.map_or(json!("auto"), |height| json!(height)),
        // The height `auto` found, or the one set (review 2026-11-06 P3).
        "zero_level_used_mm": set.zero_level_mm,
        // Given, or found from the faces of the model, which a layered floor
        // misleads (review 2026-11-08 MF-241).
        "storeys": storeys_answer(&settings),
        "storeys_from": if settings.storeys.is_empty() { "model" } else { "table" },
        // Rows the model does not bear out, reported, not refused (review
        // 2026-11-10 R1110-MF-400).
        "storey_table_issues": set.storey_table_issues.iter().map(|issue| json!({
            "storey": issue.storey,
            "finished_floor_mm": issue.levels.finished_floor_mm,
            "structural_mm": issue.levels.structural_mm,
            "problem": storey_problem(issue.problem),
            "message": if issue.problem == StoreyTableProblem::NotInTable {
                format!("{issue}. Add a row for it, or pass storeys: auto, if the model is right.")
            } else {
                format!("{issue}; the sheets mark the table's levels. Correct the row if the model is right.")
            },
        })).collect::<Vec<_>>(),
        "zero_altitude_mm": settings.zero_altitude_mm.map_or(json!("none"), |altitude| json!(altitude)),
        "north_deg": settings.north_deg().map_or(json!("none"), |north| json!(north)),
        "revisions": settings.revisions,
        "title_block": settings.title_block,
        "title_block_template": template_name,
        "title_free_fields": settings.free_fields,
        "basis": "visible_layers_exact_solids",
        "dirty": app.is_dirty(),
    }))
}

/// The answer to an export of the set that failed with `error`, its cause
/// recorded.
pub(super) fn export_failed(error: ProjectDrawingsError) -> &'static str {
    match error {
        ProjectDrawingsError::Drawing(
            error @ ketchup_manufacturing::project_drawings::ProjectDrawingError::DoesNotFit {
                ..
            },
        ) => failure(
            "drawings_do_not_fit",
            format!("{error}; choose a coarser drawing_scale or a larger format."),
            json!({}),
        ),
        ProjectDrawingsError::Drawing(
            ketchup_manufacturing::project_drawings::ProjectDrawingError::TitleValueDoesNotFit(
                error,
            ),
        ) => failure(
            "title_value_does_not_fit",
            format!("{error}. Shorten the value; it is never cut short."),
            json!({
                "field": error.field,
                "lines": error.lines,
                "characters_that_fit": error.characters,
                "length": error.length,
            }),
        ),
        ProjectDrawingsError::Drawing(
            ketchup_manufacturing::project_drawings::ProjectDrawingError::RevisionsDoNotFit(error),
        ) => {
            let details = json!({"revisions": error.revisions, "fit": error.fit});
            super::record_rejection(
                &super::rejected("revisions_do_not_fit").caused_by(error),
                details,
            );
            "revisions_do_not_fit"
        }
        ProjectDrawingsError::Drawing(
            ketchup_manufacturing::project_drawings::ProjectDrawingError::StoreyTable(error),
        ) => {
            // Review 2026-11-09 MF-300: a table the model contradicts.
            let details = json!({
                "storey": error.storey,
                "finished_floor_mm": error.levels.finished_floor_mm,
                "structural_mm": error.levels.structural_mm,
                "problem": storey_problem(error.problem),
            });
            super::record_rejection(
                &super::rejected("storey_table_contradicts_model").caused_by(error),
                details,
            );
            "storey_table_contradicts_model"
        }
        ProjectDrawingsError::Drawing(error) => failed_because("drawings_unavailable", error),
        ProjectDrawingsError::NotEvaluated(parts) => failure(
            "drawings_unavailable",
            format!(
                "{} visible parts have no exact solid, so the sheet would leave them out: {}. Fix or hide them, wait for the exact evaluation, then export again.",
                parts.len(),
                crate::app::project_drawings::missing_parts_list(&parts)
            ),
            json!({"parts_without_exact_solid": parts}),
        ),
        ProjectDrawingsError::UnresolvedBodies(part, cause) => failure(
            "drawings_unavailable",
            format!(
                "The bodies of {part} do not resolve to one exact solid each ({cause}), so the sheet would leave it out. Give each extrusion its own body, or suppress one, then export again."
            ),
            json!({"part": part}),
        ),
        ProjectDrawingsError::ExactResults(cause) => failed_because("drawings_unavailable", cause),
        ProjectDrawingsError::Materials(cause) => failed_because("drawings_unavailable", cause),
        ProjectDrawingsError::ProgramPlanning => failure(
            "drawings_unavailable",
            "The program is still being evaluated, so the threads of its parts are not known yet. Export again when it is done.",
            json!({"program_planning": true}),
        ),
        ProjectDrawingsError::SettingsUnreadable(error) => {
            failed_because("drawings_unavailable", error)
        }
        ProjectDrawingsError::CosmeticThreads(part, cause) => failure(
            "drawings_unavailable",
            format!(
                "The modelled threads of {part} could not be drawn by ISO 6410 ({cause}); the sheet would show every edge of their helices. Export again, or switch the threads to cosmetic."
            ),
            json!({"part": part}),
        ),
        ProjectDrawingsError::UnderlayUnreadable(name, cause) => failure(
            "drawings_unavailable",
            format!(
                "The lines of the shown underlay {name} cannot be read ({}), so the plans would leave it out. Import the drawing again, or hide the underlay to draw the plans without it.",
                crate::app::project_drawings::underlay_unreadable_reason(cause.as_ref())
            ),
            json!({"underlay": name}),
        ),
        ProjectDrawingsError::UnderlayImage(name, cause) => {
            record_rejection(
                &rejected("drawings_unavailable")
                    .reason(format!(
                        "The image of underlay {name} cannot be read, so the site plan would leave the orthophoto out."
                    ))
                    .fix_hint(
                        "Hide that underlay or import its image again, then export again."
                            .to_owned(),
                    )
                    .caused_by(cause),
                json!({"underlay": name}),
            );
            "drawings_unavailable"
        }
        ProjectDrawingsError::Dwg(error) => failed_because("dwg_conversion_failed", error),
        ProjectDrawingsError::SetOfAnotherProject {
            list,
            project,
            sheets,
        } => {
            let names = crate::app::project_drawings::sheet_names(&sheets);
            let deletes = "deletes those beyond the last sheet of this project's set";
            let has = match sheets.len() {
                0 => "no sheets listed, so taking it over only writes this project's set there"
                    .to_owned(),
                1 => format!("1 sheet, {names}: taking it over replaces it and {deletes}"),
                count => {
                    format!("{count} sheets, {names}: taking it over replaces them and {deletes}")
                }
            };
            failure(
                "drawings_set_of_another_project",
                format!(
                    "The drawing set listed in {} was exported from {}, not from this document, so none of its sheets is replaced. It has {has}. Export to another folder or file name, or export again with take_over: true and the window asks the user whether to take that set over for this project.",
                    list.display(),
                    project.as_deref().unwrap_or("a project not saved"),
                ),
                json!({
                    "list": list.display().to_string(),
                    "exported_from": project,
                    "sheets": sheets.len(),
                    "sheet_files": crate::app::project_drawings::listed_sheets(&sheets),
                }),
            )
        }
        ProjectDrawingsError::Write(error) => write_failed(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ketchup_manufacturing::project_drawings::ViewId;
    use std::collections::BTreeMap;

    /// The project set to `path`, drawn and written here.
    fn export(
        app: &mut KetchupApp,
        path: &str,
        format: Option<&str>,
        title_block: BTreeMap<TitleField, String>,
        request: SheetRequest,
    ) -> Result<Value, &'static str> {
        LiveBridge::export_drawings(
            app,
            Request::ExportDrawings(Box::new(ExportDrawingsRequest {
                expected: None,
                path: path.to_owned(),
                sheet_id: None,
                format: format.map(str::to_owned),
                title_block,
                plan_only: request.plan_only,
                drawing_scale: request.scale.map(f64::from),
                sheet_language: None,
                replace: false,
                take_over: false,
                dry_run: false,
                zero_level_mm: None,
                storeys: None,
                zero_altitude_mm: None,
                north_deg: None,
                revisions: None,
                sheet_numbers: Vec::new(),
                sheet_titles: Vec::new(),
                sheet_view_titles: Vec::new(),
                pen_table: None,
                title_free_fields: BTreeMap::new(),
                title_block_template: None,
                rooms: None,
                room_table_path: None,
                drawing_register: false,
                pdf_per_sheet: false,
                details: Vec::new(),
                view_places: None,
                view_scales: None,
            })),
            false,
        )
    }

    /// Permit roadmap WP-1.5: a room a plan could not label is refused by its
    /// index before anything is kept.
    #[test]
    fn a_room_without_a_number_with_a_line_break_or_a_taken_number_is_refused() {
        let room = |number: &str, name: &str| Room {
            at_mm: [1000, 1000, 100],
            number: number.to_owned(),
            name: name.to_owned(),
            ..Room::default()
        };
        assert_eq!(
            room_problem(&[room("1.01", "Hala"), room("1.02", "Kuchyňa")]),
            None
        );
        assert_eq!(
            room_problem(&[room("1.01", "Hala"), room(" ", "Sklad")]).map(|p| p.0),
            Some(1)
        );
        assert_eq!(
            room_problem(&[room("1.01", "Obývacia\nizba")]).map(|p| p.0),
            Some(0)
        );
        assert_eq!(
            room_problem(&[
                room("1.01", "Hala"),
                room("1.02", "WC"),
                room(" 1.01", "Sklad")
            ])
            .map(|p| p.0),
            Some(2)
        );
        let mut fields = room("1.01", "Hala");
        fields.fields.insert("trieda".to_owned(), "A\tB".to_owned());
        assert_eq!(room_problem(&[fields]).map(|p| p.0), Some(0));
    }

    /// Review 2026-11-07 P3: a list of no sheets was told as "It has 0 sheets,
    /// : taking it over replaces them", and the names a list on a share holds
    /// went to the client however long.
    #[test]
    fn the_answer_for_another_projects_set_says_no_sheets_and_cuts_long_names() {
        use crate::app::project_drawings::SHEET_NAME_CHARS;
        let refused = |sheets: Vec<String>| {
            let code = export_failed(ProjectDrawingsError::SetOfAnotherProject {
                list: PathBuf::from("house.dxf.sheets.txt"),
                project: Some("barn.ketchup".to_owned()),
                sheets,
            });
            assert_eq!(code, "drawings_set_of_another_project");
            crate::live_bridge::take_error_details().unwrap_or_default()
        };
        let none = refused(Vec::new()).to_string();
        assert!(none.contains("It has no sheets listed"), "{none}");
        assert!(!none.contains(", :"), "{none}");
        let long = "a".repeat(10_000);
        let answer = refused(vec![long.clone(), "house-02.dxf".to_owned()]);
        let text = answer.to_string();
        assert!(text.len() < 2_000, "{} characters", text.len());
        assert!(text.contains("house-02.dxf"), "{text}");
        assert!(
            text.contains(&format!("{}…", &long[..SHEET_NAME_CHARS])),
            "{text}"
        );
    }

    /// Permit roadmap WP-1.8: a free field value is checked against the template of
    /// the sheet language, the library's or the one the export brings, and a broken
    /// template refuses the export; neither keeps anything in the document.
    #[test]
    fn free_fields_are_those_of_the_template_and_a_broken_template_is_refused() {
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("set.pdf");
        let mut app = KetchupApp::new();
        let before = app.stored_sheet_settings().unwrap();
        let mut asked = |free: &[(&str, &str)], template: Option<Value>| {
            let answer = LiveBridge::export_drawings(
                &mut app,
                Request::ExportDrawings(Box::new(ExportDrawingsRequest {
                    expected: None,
                    path: target.display().to_string(),
                    sheet_id: None,
                    format: None,
                    title_block: BTreeMap::new(),
                    plan_only: false,
                    drawing_scale: None,
                    sheet_language: Some("sk".to_owned()),
                    replace: false,
                    take_over: false,
                    dry_run: false,
                    zero_level_mm: None,
                    storeys: None,
                    zero_altitude_mm: None,
                    north_deg: None,
                    revisions: None,
                    sheet_numbers: Vec::new(),
                    sheet_titles: Vec::new(),
                    sheet_view_titles: Vec::new(),
                    pen_table: None,
                    title_free_fields: free
                        .iter()
                        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
                        .collect(),
                    title_block_template: template.map(Box::new),
                    rooms: None,
                    room_table_path: None,
                    drawing_register: false,
                    pdf_per_sheet: false,
                    details: Vec::new(),
                    view_places: None,
                    view_scales: None,
                })),
                false,
            );
            (answer, crate::live_bridge::take_error_details())
        };
        let (answer, details) = asked(&[("permit_no", "12/2026")], None);
        assert_eq!(answer, Err("invalid_params"));
        let details = details.unwrap();
        assert_eq!(
            details["details"]["field"], "title_free_fields.permit_no",
            "{details}"
        );
        assert_eq!(
            details["details"]["free_fields"],
            json!(["parcel", "cadastral_area", "client_address"]),
            "{details}"
        );
        // A free field of the library's template passes; the empty document has
        // nothing to draw.
        let (answer, _) = asked(&[("parcel", "1234/5")], None);
        assert_eq!(answer, Err("drawings_unavailable"));
        let own = json!({
            "schema": "ketchup.title-block.v1",
            "name": "Office",
            "free_fields": [{"key": "permit_no", "label": "Permit no."}],
            "rows": [
                {"height_mm": 10, "cells": [
                    {"field": "project", "width_mm": 120},
                    {"field": "permit_no", "width_mm": 60}
                ]},
                {"height_mm": 12, "cells": [
                    {"field": "drawing", "width_mm": 140},
                    {"field": "sheet", "width_mm": 40}
                ]}
            ]
        });
        let (answer, _) = asked(&[("permit_no", "12/2026")], Some(own.clone()));
        assert_eq!(answer, Err("drawings_unavailable"));
        let mut crooked = own;
        crooked["rows"][1]["cells"][1]["width_mm"] = json!(30);
        let (answer, details) = asked(&[], Some(crooked));
        assert_eq!(answer, Err("invalid_params"));
        let details = details.unwrap();
        assert_eq!(
            details["details"]["field"], "title_block_template",
            "{details}"
        );
        assert_eq!(app.stored_sheet_settings().unwrap(), before);
    }

    /// Permit roadmap WP-1.8 (capability review run 1630): the office's own
    /// title block is kept in the document, so the window's next export draws
    /// it with its free field again; going back to the library's drops the
    /// value no cell of it shows.
    #[test]
    fn the_offices_title_block_template_is_kept_for_every_later_export() {
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("set.pdf");
        // The initial box, with its exact solid to draw.
        let mut app = KetchupApp::new();
        crate::drawn_shape::tests::evaluate_exact(&mut app);
        let asked = |app: &mut KetchupApp, free: &[(&str, &str)], template: Option<Value>| {
            LiveBridge::export_drawings(
                app,
                Request::ExportDrawings(Box::new(ExportDrawingsRequest {
                    expected: None,
                    path: target.display().to_string(),
                    sheet_id: None,
                    format: None,
                    title_block: BTreeMap::new(),
                    plan_only: false,
                    drawing_scale: None,
                    sheet_language: Some("sk".to_owned()),
                    replace: true,
                    take_over: false,
                    dry_run: false,
                    zero_level_mm: None,
                    storeys: None,
                    zero_altitude_mm: None,
                    north_deg: None,
                    revisions: None,
                    sheet_numbers: Vec::new(),
                    sheet_titles: Vec::new(),
                    sheet_view_titles: Vec::new(),
                    pen_table: None,
                    title_free_fields: free
                        .iter()
                        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
                        .collect(),
                    title_block_template: template.map(Box::new),
                    rooms: None,
                    room_table_path: None,
                    drawing_register: false,
                    pdf_per_sheet: false,
                    details: Vec::new(),
                    view_places: None,
                    view_scales: None,
                })),
                false,
            )
        };
        let office = json!({
            "schema": "ketchup.title-block.v1",
            "name": "Ateliér Novák",
            "free_fields": [{"key": "permit", "label": "Číslo konania"}],
            "rows": [
                {"height_mm": 10, "cells": [
                    {"field": "project", "width_mm": 120},
                    {"field": "permit", "width_mm": 60}
                ]},
                {"height_mm": 12, "cells": [
                    {"field": "drawing", "width_mm": 140},
                    {"field": "sheet", "width_mm": 40}
                ]}
            ]
        });
        let answer = asked(&mut app, &[("permit", "OU-123/2026")], Some(office)).unwrap();
        assert_eq!(answer["title_block_template"], "Ateliér Novák", "{answer}");
        // The window's export brings no template: the kept one is drawn.
        let texts = |app: &KetchupApp| {
            let set = app.project_drawings().unwrap();
            set.sheets
                .iter()
                .flat_map(|sheet| sheet.page.texts())
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        let drawn = texts(&app);
        assert!(drawn.iter().any(|text| text == "OU-123/2026"), "{drawn:?}");
        assert!(
            drawn.iter().any(|text| text == "Číslo konania"),
            "{drawn:?}"
        );
        // A client's later export without the template keeps it too.
        let answer = asked(&mut app, &[], None).unwrap();
        assert_eq!(answer["title_block_template"], "Ateliér Novák", "{answer}");
        assert_eq!(answer["title_free_fields"]["permit"], "OU-123/2026");
        // Back to the library's: the permit value has no cell there.
        let answer = asked(&mut app, &[], Some(json!("standard"))).unwrap();
        assert_eq!(answer["title_block_template"], "standard", "{answer}");
        let kept = app.stored_sheet_settings().unwrap();
        assert_eq!(kept.title_template, None);
        assert!(kept.free_fields.is_empty(), "{:?}", kept.free_fields);
        assert!(!texts(&app).iter().any(|text| text == "OU-123/2026"));
    }

    /// Exports the project set as an A1 PDF at 1:50 to `target` with `places` and `scales`.
    fn export_placed(
        app: &mut KetchupApp,
        target: &std::path::Path,
        view_places: Option<Vec<ViewPlace>>,
        view_scales: Option<Vec<ViewScale>>,
    ) -> Result<Value, &'static str> {
        LiveBridge::export_drawings(
            app,
            Request::ExportDrawings(Box::new(ExportDrawingsRequest {
                expected: None,
                path: target.display().to_string(),
                sheet_id: None,
                format: Some("A1".to_owned()),
                title_block: BTreeMap::new(),
                plan_only: false,
                drawing_scale: Some(50.0),
                sheet_language: None,
                replace: true,
                take_over: false,
                dry_run: false,
                zero_level_mm: None,
                storeys: None,
                zero_altitude_mm: None,
                north_deg: None,
                revisions: None,
                sheet_numbers: Vec::new(),
                sheet_titles: Vec::new(),
                sheet_view_titles: Vec::new(),
                pen_table: None,
                title_free_fields: BTreeMap::new(),
                title_block_template: None,
                rooms: None,
                room_table_path: None,
                drawing_register: false,
                pdf_per_sheet: false,
                details: Vec::new(),
                view_places,
                view_scales,
            })),
            false,
        )
    }

    /// The sheet of the sections in `answer`.
    fn sections_of(answer: &Value) -> Value {
        answer["sheets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|sheet| sheet["shows"]["kind"] == "sections")
            .cloned()
            .unwrap_or_else(|| panic!("{answer}"))
    }

    /// Permit roadmap WP-1.9: where the user places a view is kept in the document, so a
    /// later export without it lays the sheet out alike; [] goes back to the rows.
    #[test]
    fn a_placed_view_stays_where_it_was_placed_in_every_later_export() {
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("set.pdf");
        let mut app = KetchupApp::new();
        crate::drawn_shape::tests::evaluate_exact(&mut app);
        let asked = |app: &mut KetchupApp, places: Option<Vec<ViewPlace>>| {
            export_placed(app, &target, places, None)
        };
        let sections = sections_of;
        let answer = asked(&mut app, None).unwrap();
        let sheet = sections(&answer);
        assert_eq!(sheet["views"][1]["place"]["how"], "rows", "{sheet}");
        assert_eq!(sheet["views"][1]["id"], json!({"kind": "cross_section"}));
        let place = ViewPlace {
            view: ViewId::CrossSection,
            at_mm: [30, 300],
        };
        let answer = asked(&mut app, Some(vec![place])).unwrap();
        let placed = &sections(&answer)["views"][1]["place"];
        assert_eq!(placed["at_mm"], json!([30.0, 300.0]), "{answer}");
        assert_eq!(placed["how"], "placed", "{answer}");
        assert!(
            placed["size_mm"][0].as_f64().unwrap() > 0.0,
            "the room's width and height: {answer}"
        );
        assert_eq!(answer["view_places_unused"], json!([]));
        // A later export that names no places keeps the document's.
        let answer = asked(&mut app, None).unwrap();
        assert_eq!(sections(&answer)["views"][1]["place"], *placed, "{answer}");
        assert_eq!(app.stored_sheet_settings().unwrap().view_places, [place]);
        assert_eq!(
            answer["view_places"],
            json!([{"view": {"kind": "cross_section"}, "at_mm": [30, 300]}])
        );
        // A place the sheets cannot take is refused and nothing is kept.
        let crooked = ViewPlace {
            at_mm: [-1, 300],
            ..place
        };
        assert_eq!(asked(&mut app, Some(vec![crooked])), Err("invalid_params"));
        let twice = vec![
            place,
            ViewPlace {
                at_mm: [400, 300],
                ..place
            },
        ];
        assert_eq!(asked(&mut app, Some(twice)), Err("invalid_params"));
        assert_eq!(app.stored_sheet_settings().unwrap().view_places, [place]);
        // [] lays the views in their rows again.
        let answer = asked(&mut app, Some(Vec::new())).unwrap();
        assert_eq!(
            sections(&answer)["views"][1]["place"]["how"],
            "rows",
            "{answer}"
        );
        assert!(app.stored_sheet_settings().unwrap().view_places.is_empty());
    }

    /// Permit roadmap WP-1.9: a view given a scale of its own is drawn at it on its sheet of
    /// the set's scale, kept in the document for every later export; a scale no view can
    /// take is refused and nothing is kept; [] draws every view at the set's scale again.
    #[test]
    fn a_view_given_a_scale_of_its_own_keeps_it_in_every_later_export() {
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("set.pdf");
        let mut app = KetchupApp::new();
        crate::drawn_shape::tests::evaluate_exact(&mut app);
        let cross = |answer: &Value| sections_of(answer)["views"][1].clone();
        let scale = ViewScale {
            view: ViewId::CrossSection,
            scale: 20,
        };
        let answer = export_placed(&mut app, &target, None, Some(vec![scale])).unwrap();
        assert_eq!(cross(&answer)["own_scale"], 20, "{answer}");
        assert_eq!(answer["view_scales_unused"], json!([]));
        assert_eq!(
            answer["view_scales"],
            json!([{"view": {"kind": "cross_section"}, "scale": 20}])
        );
        // A later export that names no scales keeps the document's.
        let answer = export_placed(&mut app, &target, None, None).unwrap();
        assert_eq!(cross(&answer)["own_scale"], 20, "{answer}");
        assert_eq!(app.stored_sheet_settings().unwrap().view_scales, [scale]);
        // A scale no view can take is refused and nothing is kept.
        for refused in [
            vec![ViewScale { scale: 33, ..scale }],
            vec![ViewScale {
                view: ViewId::Detail { detail: 0 },
                ..scale
            }],
            vec![ViewScale {
                view: ViewId::Situation,
                ..scale
            }],
            vec![scale, ViewScale { scale: 50, ..scale }],
        ] {
            let answer = export_placed(&mut app, &target, None, Some(refused.clone()));
            assert_eq!(answer, Err("invalid_params"), "{refused:?}");
        }
        assert_eq!(app.stored_sheet_settings().unwrap().view_scales, [scale]);
        // [] draws the views at the set's scale again.
        let answer = export_placed(&mut app, &target, None, Some(Vec::new())).unwrap();
        assert_eq!(cross(&answer)["own_scale"], Value::Null, "{answer}");
        assert!(app.stored_sheet_settings().unwrap().view_scales.is_empty());
    }

    #[test]
    fn a_failed_export_keeps_the_file_there_and_not_its_settings() {
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("sheet.pdf");
        std::fs::write(&target, b"user file").unwrap();
        let dialogs = crate::dialogs::ScriptedFileDialogs::new()
            .queue_refused_high_risk()
            .queue_high_risk_approval(9);
        let probe = dialogs.clone();
        let mut app = KetchupApp::new().with_dialogs(Box::new(dialogs));
        let before = app.stored_sheet_settings().unwrap();
        let title = BTreeMap::from([(TitleField::Author, "AI".to_owned())]);
        // A file the window did not write is not replaced unless asked
        // (review 2026-11-04 MCP-140).
        assert_eq!(
            export(
                &mut app,
                target.to_str().unwrap(),
                Some("A1"),
                title.clone(),
                SheetRequest::default()
            ),
            Err("drawings_target_exists")
        );
        assert_eq!(std::fs::read(&target).unwrap(), b"user file");
        assert!(probe.high_risk_prompts().is_empty());
        // replace: true asks the user in the window (review 2026-11-08
        // SEC-182); declined, the file is kept. Agreed, it is still kept: the
        // empty document has no exact solid to draw.
        let asked = Request::ExportDrawings(Box::new(ExportDrawingsRequest {
            expected: None,
            path: target.display().to_string(),
            sheet_id: None,
            format: Some("A1".to_owned()),
            title_block: title,
            plan_only: false,
            drawing_scale: None,
            sheet_language: None,
            replace: true,
            take_over: false,
            dry_run: false,
            zero_level_mm: None,
            storeys: None,
            zero_altitude_mm: None,
            north_deg: None,
            revisions: None,
            sheet_numbers: Vec::new(),
            sheet_titles: Vec::new(),
            sheet_view_titles: Vec::new(),
            pen_table: None,
            title_free_fields: BTreeMap::new(),
            title_block_template: None,
            rooms: None,
            room_table_path: None,
            drawing_register: false,
            pdf_per_sheet: false,
            details: Vec::new(),
            view_places: None,
            view_scales: None,
        }));
        // The window asks once the request is answered (VRAT-8b).
        let answered = |app: &mut KetchupApp| {
            assert_eq!(
                LiveBridge::export_drawings(app, asked.clone(), false),
                Err("awaiting_user_confirmation")
            );
            app.ask_client_replace();
            LiveBridge::export_drawings(app, asked.clone(), false)
        };
        assert_eq!(answered(&mut app), Err("drawings_replace_declined"));
        assert_eq!(std::fs::read(&target).unwrap(), b"user file");
        assert_eq!(answered(&mut app), Err("drawings_unavailable"));
        assert_eq!(probe.high_risk_prompts().len(), 2);
        assert_eq!(std::fs::read(&target).unwrap(), b"user file");
        assert_eq!(app.stored_sheet_settings().unwrap(), before);
        assert!(!app.drawings.unsaved);
    }

    #[test]
    fn a_failed_export_does_not_keep_its_settings() {
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("sheet.pdf");
        let mut app = KetchupApp::new();
        let before = app.stored_sheet_settings().unwrap();
        let title = BTreeMap::from([(TitleField::Author, "AI".to_owned())]);
        // The empty document has no exact solid to draw.
        assert!(
            export(
                &mut app,
                target.to_str().unwrap(),
                Some("A1"),
                title,
                SheetRequest::default()
            )
            .is_err()
        );
        assert!(!target.exists());
        assert_eq!(app.stored_sheet_settings().unwrap(), before);
        assert!(!app.drawings.unsaved);
    }

    #[test]
    fn unreadable_stored_settings_are_kept_and_stop_the_export() {
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("sheet.pdf");
        let mut app = KetchupApp::new();
        let corrupt = b"{\"title_block\": {\"client\": \"J\xc3\xa1n\"".to_vec();
        app.file.container_data.set_extension(
            ketchup_model::persistence::ExtensionEntry::new(
                "org.ketchup.drawings",
                "sheet-v1.json",
                false,
                corrupt.clone(),
            )
            .unwrap(),
        );
        let stored = |app: &KetchupApp| {
            app.file
                .container_data
                .extensions()
                .find(|entry| entry.path() == "sheet-v1.json")
                .map(|entry| entry.bytes().to_vec())
        };
        assert!(app.stored_sheet_settings().is_err());
        let title = BTreeMap::from([(TitleField::Author, "AI".to_owned())]);
        assert!(
            export(
                &mut app,
                target.to_str().unwrap(),
                Some("A1"),
                title,
                SheetRequest::default()
            )
            .is_err()
        );
        assert_eq!(
            stored(&app),
            Some(corrupt.clone()),
            "the stored settings are kept"
        );
        assert!(!target.exists());

        let error = app
            .write_project_drawings(
                &target,
                SetFileFormat::Pdf,
                SheetRequest::default(),
                &Default::default(),
                &AtomicBool::new(false),
            )
            .err()
            .unwrap();
        assert!(matches!(error, ProjectDrawingsError::SettingsUnreadable(_)));
        assert!(!target.exists());
        assert_eq!(stored(&app), Some(corrupt));
    }

    /// Review 2026-10-18 MCP-3: the sheet is written only as a new file, so
    /// one saved at the path while it was projected is kept.
    #[test]
    fn a_sheet_is_published_only_as_a_new_file() {
        let directory = tempfile::tempdir().unwrap();
        let pdf = directory.path().join("sheet.pdf");
        let dxf = directory.path().join("sheet.dxf");
        std::fs::write(&pdf, b"saved meanwhile").unwrap();
        std::fs::write(&dxf, b"saved meanwhile").unwrap();
        assert!(
            crate::app::project_drawings::publish_project_drawings(
                &pdf,
                SetFileFormat::Pdf,
                &[b"%PDF-".to_vec()],
                &Default::default(),
                &crate::app::project_drawings::SetOwner {
                    document: ketchup_model::document::DocumentId(1),
                    file: None,
                    token: None,
                    written: BTreeMap::new(),
                },
            )
            .is_err()
        );
        assert!(
            crate::app::drawing_sheet_export::publish_drawing_sheet(&dxf, b"0\nEOF\n", None)
                .is_err()
        );
        assert_eq!(std::fs::read(&pdf).unwrap(), b"saved meanwhile");
        assert_eq!(std::fs::read(&dxf).unwrap(), b"saved meanwhile");
    }

    /// Review 2026-10-17 MCP-2: a sheet that could not be drawn, or settings
    /// that did not read, answered a bare code and dropped why (AGENTS.md §2).
    #[test]
    fn a_sheet_that_cannot_be_written_answers_with_its_cause() {
        let unreadable = serde_json::from_slice::<Value>(b"{").unwrap_err();
        let unreadable_reason = unreadable.to_string();
        let empty = ketchup_manufacturing::project_drawings::ProjectDrawingError::Empty;
        let empty_reason = empty.to_string();
        for (error, cause) in [
            (ProjectDrawingsError::Drawing(empty), empty_reason),
            (
                ProjectDrawingsError::SettingsUnreadable(unreadable),
                unreadable_reason,
            ),
        ] {
            assert_eq!(export_failed(error), "drawings_unavailable");
            let details = crate::live_bridge::take_error_details().unwrap_or_default();
            assert!(
                details.to_string().contains(&cause),
                "{cause} not in {details}"
            );
        }
    }

    /// Review 2026-10-19 P3: a title block value too long for its cell is
    /// refused with the field and what fits, not cut short.
    #[test]
    fn a_title_value_too_long_for_its_cell_answers_with_the_field_and_what_fits() {
        let refused = ketchup_manufacturing::title_block::TitleValueDoesNotFit {
            field: "drawing_number".to_owned(),
            lines: 4,
            characters: 96,
            length: 240,
        };
        assert_eq!(
            export_failed(ProjectDrawingsError::Drawing(refused.into())),
            "title_value_does_not_fit"
        );
        let answer = crate::live_bridge::take_error_details().unwrap_or_default();
        let details = &answer["details"];
        assert_eq!(details["field"], "drawing_number", "{answer}");
        assert_eq!(details["lines"], 4, "{answer}");
        assert_eq!(details["characters_that_fit"], 96, "{answer}");
        assert_eq!(details["length"], 240, "{answer}");
    }

    /// Review 2026-11-04 P3: a file another program put in place while the
    /// sheet was being written was answered "Nothing was written; the file is
    /// as it was", but the file is that program's and the one it replaced is
    /// kept in a hidden `.ketchup-export-backup-*` beside it. The answer names
    /// where that one is.
    #[test]
    fn a_file_replaced_during_the_export_names_where_the_original_is_kept() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("sheet.pdf");
        let preserved = directory.path().join(".ketchup-export-backup-x1");
        let error = ExportTransactionError::OriginalPreserved {
            path: path.clone(),
            preserved: preserved.clone(),
        };
        assert_eq!(write_failed(error), "drawings_target_exists");
        let answer = crate::live_bridge::take_error_details().unwrap_or_default();
        let reason = answer["reason"].as_str().unwrap_or_default();
        assert!(!reason.contains("as it was"), "{answer}");
        assert!(
            reason.contains(&preserved.display().to_string()),
            "{answer}"
        );
        assert_eq!(
            answer["details"]["preserved"],
            preserved.display().to_string(),
            "{answer}"
        );
        // R1122ac, review §4 P3: the file another program changed is named,
        // so the Connect tab does not list it as the client's write; through
        // an export's cause chain as well.
        let shown = path.display().to_string();
        assert_eq!(answer["details"]["changed_by_another"], shown, "{answer}");
        assert_eq!(
            write_failed(ExportTransactionError::changed(&path)),
            "drawings_target_exists"
        );
        let answer = crate::live_bridge::take_error_details().unwrap_or_default();
        assert_eq!(answer["details"]["changed_by_another"], shown, "{answer}");
        let export =
            crate::export_bundle::ExportError::Transaction(ExportTransactionError::unrecovered(
                ExportTransactionError::changed(&path),
                ExportTransactionError::BackupMissing { path: preserved },
            ));
        crate::live_bridge::LiveBridge::export_failed(&shown, "dxf", export);
        let answer = crate::live_bridge::take_error_details().unwrap_or_default();
        assert_eq!(answer["details"]["changed_by_another"], shown, "{answer}");
    }
}
