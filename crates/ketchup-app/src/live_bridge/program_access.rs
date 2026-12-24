//! Small program reads, revision-bound source patches and complete report pages.
use super::program_check::ProgramCheckJob;
use super::*;
use crate::delivery::Deliver;
use ketchup_model::document::RuleProgramSource;
#[cfg(test)]
#[path = "program_report_job_tests.rs"]
mod report_job_tests;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SourceEdit {
    pub old: String,
    pub new: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReportSection {
    CutList,
    Hardware,
    BarSchedule,
    Cutting,
    Quote,
    CncDxf,
    Machining,
    Relations,
    Changes,
    Issues,
    MaterialTakeoff,
    SelectionTakeoff,
    Joints,
    Loads,
    Members,
}

pub(super) fn invalid(target: &str, reason: impl Into<String>, hint: &str) -> &'static str {
    record_rejection(
        &rejected("invalid_params")
            .target(target)
            .reason(reason)
            .fix_hint(hint),
        json!({"published": false}),
    );
    "invalid_params"
}

/// The largest piece of a CNC drawing one report row carries: inside the
/// page's frame budget even with every line break escaped in JSON.
const CNC_DXF_CHUNK: usize = 12 * 1024;

/// Most source edits one patch carries; the tool schema states the same bound.
const PATCH_EDITS: usize = 100;

/// Resolve every edit against the original text, never against another edit's output.
fn patched(source: &str, edits: &[SourceEdit]) -> Result<String, &'static str> {
    if edits.is_empty() || edits.len() > PATCH_EDITS {
        return Err(invalid(
            "edits",
            "Expected 1 to 100 source edits.",
            "Provide unique old/new text pairs.",
        ));
    }
    let mut ranges = Vec::new();
    for (index, edit) in edits.iter().enumerate() {
        // char boundaries also find overlapping matches (e.g. 'aa' in 'aaa').
        let matches = source
            .char_indices()
            .filter_map(|(start, _)| source[start..].starts_with(&edit.old).then_some(start))
            .take(2)
            .collect::<Vec<_>>();
        let field = format!("edits[{index}].old");
        if edit.old.is_empty() {
            return Err(invalid(
                &field,
                "Old text is empty.",
                "Give the exact text to replace, with enough surrounding text to identify one occurrence.",
            ));
        }
        match matches.len() {
            0 => {
                return Err(invalid(
                    &field,
                    "Old text does not occur in the current source.",
                    "Read the source again (it may have changed) and copy the old text exactly, including whitespace.",
                ));
            }
            1 => {}
            _ => {
                return Err(invalid(
                    &field,
                    "Old text occurs more than once in the current source.",
                    "Include enough surrounding text to identify one occurrence.",
                ));
            }
        }
        ranges.push((matches[0], matches[0] + edit.old.len(), &edit.new));
    }
    ranges.sort_by_key(|range| range.0);
    if ranges.windows(2).any(|pair| pair[0].1 > pair[1].0) {
        return Err(invalid(
            "edits",
            "Source edits overlap.",
            "Combine overlapping edits into one old/new pair.",
        ));
    }
    let mut output = source.to_owned();
    for (start, end, replacement) in ranges.into_iter().rev() {
        output.replace_range(start..end, replacement);
    }
    Ok(output)
}

pub(super) fn source_diff(before: &str, after: &str) -> Value {
    let before: Vec<_> = before.lines().collect();
    let after: Vec<_> = after.lines().collect();
    let first = before
        .iter()
        .zip(&after)
        .take_while(|(a, b)| a == b)
        .count();
    let suffix = before[first..]
        .iter()
        .rev()
        .zip(after[first..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let old = before[first..before.len() - suffix].join("\n");
    let new = after[first..after.len() - suffix].join("\n");
    json!({"first_line": first + 1, "removed_lines": before.len() - first - suffix,
        "added_lines": after.len() - first - suffix,
        "old": old.chars().take(600).collect::<String>(), "new": new.chars().take(600).collect::<String>(),
        "truncated": old.chars().count() > 600 || new.chars().count() > 600})
}

impl LiveBridge {
    pub(super) fn read_program_request(
        &mut self,
        app: &KetchupApp,
        request: Request,
        cancelled: &AtomicBool,
    ) -> Result<Value, &'static str> {
        match request {
            Request::Program { expected } => {
                Self::guard(app, &expected)?;
                Ok(app.program_source_view().unwrap_or_else(|| json!({"source":null,"hint":"No program owns this document; undo a detaching edit or apply a complete program."})))
            }
            Request::ProgramContext {
                expected,
                selection_context,
            } => {
                Self::guard(app, &expected)?;
                Self::program_context(app, selection_context)
            }
            Request::ProgramPiece {
                expected,
                lines,
                search,
                part,
                outline,
            } => {
                let piece =
                    super::program_navigation::Piece::from_request(lines, search, part, outline)?;
                Self::program_piece(app, &expected, &piece)
            }
            Request::ProgramReport {
                expected,
                section,
                offset,
                limit,
            } => self.program_report_page(app, expected, section, offset, limit),
            Request::MeasureFaces {
                expected,
                faces,
                mode,
                direction,
            } => self.measure_now(
                app,
                expected,
                faces,
                mode,
                direction,
                Arc::new(AtomicBool::new(cancelled.load(Ordering::Acquire))),
            ),
            // R1120ac-EXA-900: the control net, answered in this call.
            Request::SurfaceControlNet(net) => {
                let cancelled = Arc::new(AtomicBool::new(cancelled.load(Ordering::Acquire)));
                Self::require_request_authority(&cancelled)?;
                Self::guard(app, &net.expected)?;
                super::measurement::control_net(
                    app.document.current(),
                    net,
                    Self::worker_path(app),
                    app.file.container_data.clone(),
                    cancelled,
                )
                .map_err(super::measurement::code)
            }
            Request::ValidateProgram {
                expected,
                validators,
                motion,
            } => self.validate_program(
                app,
                expected,
                Arc::new(AtomicBool::new(cancelled.load(Ordering::Acquire))),
                validators,
                motion,
            ),
            _ => Err(invalid(
                "action",
                "Expected a read-only program or measurement request.",
                "Use program read/report/validate or inspect measure.",
            )),
        }
    }
    pub(super) fn expand_program_patch(
        app: &KetchupApp,
        request: Request,
    ) -> Result<Request, &'static str> {
        let (expected, edits) = match request {
            Request::PatchProgram { expected, edits } => (expected, edits),
            Request::SetProgramParams { expected, params } => {
                return Self::expand_set_params(app, expected, params);
            }
            Request::UseProgramVariant { expected, name } => {
                return Self::expand_use_variant(app, expected, &name);
            }
            request @ Request::ProgramFromUnderlay { .. } => {
                return Self::expand_program_from_underlay(app, request);
            }
            request => return Ok(request),
        };
        Self::guard(app, &Some(expected.clone()))?;
        let program = app.document.current_rule_program().ok_or_else(|| {
            invalid(
                "source",
                "No program owns this document.",
                "Undo a detaching edit or apply a complete program first.",
            )
        })?;
        Ok(Request::ApplyProgram {
            expected: Some(expected),
            source: patched(&program.source, &edits)?,
            overrides: Some(program.overrides.clone()),
            file_name: Some(program.file_name.clone()),
            replace_document: false,
            source_folder: None,
        })
    }

    pub(super) fn program_context(
        app: &KetchupApp,
        selection_context: bool,
    ) -> Result<Value, &'static str> {
        let Some(program) = app.document.current_rule_program() else {
            return Ok(
                json!({"source": null, "hint": "No program owns this document; undo a detaching edit or apply a complete program."}),
            );
        };
        if !selection_context {
            let mut read = json!({"file_name": program.file_name, "source": program.source, "overrides": program.overrides});
            if !program.variants.is_empty() {
                read["variants"] = app.program_variants_view(program);
            }
            return Ok(read);
        }
        let snapshot = app.document.current();
        let selected: BTreeSet<_> = app
            .selected_instance_paths()
            .iter()
            .filter_map(|path| ketchup_application::rule_program_part_name(&snapshot, path))
            .collect();
        // A bridge request answers in the same call.
        let evaluated = app
            .program_evaluations
            .get_blocking(program)
            .map_err(|error| failed_because("program_rejected", error))?;
        let sources = &evaluated.part_sources;
        let lines: Vec<_> = program.source.split_inclusive('\n').collect();
        let mut included = BTreeSet::new();
        let mut parts = Vec::new();
        for (name, ranges) in sources.iter().filter(|(name, _)| selected.contains(*name)) {
            let ranges: Vec<_> = ranges
                .iter()
                .map(|range| [range.first, range.last])
                .collect();
            for [first, last] in &ranges {
                included.extend(first.saturating_sub(3)..last.saturating_add(2).min(lines.len()));
            }
            parts.push(json!({"name": name, "lines": ranges}));
        }
        let snippets: Vec<_> = included
            .into_iter()
            .filter_map(|index| {
                lines
                    .get(index)
                    .map(|text| json!({"line": index + 1, "text": text}))
            })
            .collect();
        Ok(
            json!({"file_name": program.file_name, "overrides": program.overrides,
            "parts": parts, "lines": snippets, "selected_context": Self::selected_context(app),
            "hint": "Line text retains line endings: concatenate directly for patch old text. Includes two neighbours, not a dependency closure. Reuse known context; read mode=source for missing dependencies."}),
        )
    }

    /// A report page, making the report again in this call when the cached
    /// one is stale. The window answers through [`Self::start_queued_program_report`].
    pub(super) fn program_report_page(
        &mut self,
        app: &KetchupApp,
        expected: Stamp,
        section: ReportSection,
        offset: usize,
        limit: usize,
    ) -> Result<Value, &'static str> {
        let source = match self.cached_report_page(app, &expected, section, offset, limit)? {
            ReportPage::Ready(page) => return Ok(page),
            ReportPage::Stale(source) => source,
        };
        let report = run_report(&source, &ketchup_program::CancelToken::default())
            .map_err(|error| failed_because("program_rejected", error))?;
        let page = report_page(&report, section, offset, limit, "program_evaluation");
        self.program_report = Some((expected, report, "program_evaluation", None));
        page
    }

    fn cached_report_page(
        &self,
        app: &KetchupApp,
        expected: &Stamp,
        section: ReportSection,
        offset: usize,
        limit: usize,
    ) -> Result<ReportPage, &'static str> {
        Self::guard(app, &Some(expected.clone()))?;
        if let ReportSection::MaterialTakeoff | ReportSection::SelectionTakeoff = section {
            check_page_limit(limit)?;
            let selected = matches!(section, ReportSection::SelectionTakeoff);
            if selected && app.selected_instance_paths().is_empty() {
                return Err(invalid(
                    "selection",
                    "Nothing is selected.",
                    "Select parts with view action=selection, or use material_takeoff for all visible parts.",
                ));
            }
            // A bridge request answers in the same call.
            app.wait_for_program_evaluation();
            let takeoff = if selected {
                app.selected_material_takeoff().map(Arc::new)
            } else {
                app.material_takeoff()
            }
            .map_err(|reason| {
                invalid(
                    "source",
                    app.takeoff_error_text(&reason),
                    "Apply a program; the takeoff counts the parts of a program-owned document.",
                )
            })?;
            let basis = if selected {
                "selected_visible_program_parts"
            } else {
                "visible_program_parts"
            };
            return page(
                section,
                &takeoff_rows(&takeoff),
                offset,
                limit,
                json!({"basis": basis, "counted_parts": takeoff.counted_parts,
                    "excluded_parts": takeoff.excluded_parts, "exact_volume_parts": takeoff.exact_volume_parts,
                    "outside_program_parts": takeoff.outside_program_parts,
                    "hint": "Only visible program parts count: parts on hidden layers (tags) are excluded, and outside_program_parts visible parts not made by the program (drawn or imported) are not in the takeoff. Sizes are blanks; volume_basis says whether volume and area are the exact solid's or the blank's."}),
            )
            .map(ReportPage::Ready);
        }
        if let ReportSection::CncDxf = section {
            check_page_limit(limit)?;
            app.wait_for_program_evaluation();
            let export = app.cnc_drawings().map_err(|reason| {
                invalid(
                    "source",
                    app.takeoff_error_text(&reason),
                    "Apply a program; its made flat parts are drawn.",
                )
            })?;
            // A drawing of many holes outgrows one frame: it comes in pieces
            // of at most CNC_DXF_CHUNK bytes (it is ASCII), joined by file.
            let drawn = export.parts.iter().flat_map(|part| {
                let dxf = part.dxf();
                let chunks = dxf.chunks(CNC_DXF_CHUNK).count();
                dxf.chunks(CNC_DXF_CHUNK)
                    .enumerate()
                    .map(|(index, chunk)| {
                        json!({"part": part.part, "file": part.file, "thickness_mm": part.thickness_mm,
                            "size_mm": part.size_mm, "layers": part.layers(),
                            "chunk": index + 1, "chunks": chunks,
                            "dxf": String::from_utf8_lossy(chunk)})
                    })
                    .collect::<Vec<_>>()
            });
            let missing = export
                .not_drawn
                .iter()
                .map(|part| json!({"part": part.part, "not_drawn": part.reason}));
            return page(
                section,
                &drawn.chain(missing).collect::<Vec<_>>(),
                offset,
                limit,
                json!({"basis": "program_production_scope", "drawn": export.parts.len(),
                    "not_drawn": export.not_drawn.len(),
                    "hint": "One AutoCAD R12 DXF per made flat part (fabrication role manufactured item, an extrusion; a box seen along the thickness of its cut-list blank, the thickness_axis it names or else its thinnest side, x its longer side, as woodWOP lays it), in mm from (0, 0): CONTOUR outline, CUTOUT through cuts, DRILL_D<d>_Z<depth> holes from the face seen (_BOTTOM from below), HDRILL_D<d>_Z<depth>_H<height> edge holes as lines, TAP_<size>X<pitch>_Z<depth> (HTAP_..._H<height> in an edge) threads, POCKET_Z<depth> pockets and blind cuts, PART_NAME the name, SETUP_NOTE what X and Y are measured from (the finished edge, edge banding included; the size is not reduced by it); a decimal point in a layer is _. Join the dxf of a file's chunks 1..chunks in order and write it to the file; not_drawn says why a part has none."}),
            )
            .map(ReportPage::Ready);
        }
        if self.program_check_job.is_some() {
            return Err(failure(
                "busy",
                "Wait for the program check before paging its report.",
                json!({}),
            ));
        }
        check_page_limit(limit)?;
        if app.document.current_rule_program().is_none()
            && let ReportSection::Machining | ReportSection::Hardware = section
        {
            return page(
                section,
                &hole_thread_rows(&app.document.current(), section),
                offset,
                limit,
                json!({"basis": "document_hole_threads",
                    "hint": "No program owns this document: the rows are the threads tapped into its drilled holes."}),
            )
            .map(ReportPage::Ready);
        }
        if let Some((stamp, report, basis, exact)) = self.program_report.as_ref()
            && stamp == expected
        {
            let mut page = if let ReportSection::Changes = section {
                let baseline = (self.program_baseline.as_ref())
                    .filter(|(stamp, _)| stamp == expected)
                    .map(|(_, baseline)| baseline);
                let (rows, about) = program_changes::rows(baseline, report);
                page(section, &rows, offset, limit, about)?
            } else {
                report_page(report, section, offset, limit, basis)?
            };
            if let Some(exact) = exact {
                page["exact_collisions"] = exact.clone();
            }
            return Ok(ReportPage::Ready(page));
        }
        if let ReportSection::Changes = section {
            return page(
                section,
                &[],
                offset,
                limit,
                program_changes::no_edit_reported(),
            )
            .map(ReportPage::Ready);
        }
        app.document
            .current_rule_program()
            .cloned()
            .map(ReportPage::Stale)
            .ok_or_else(|| {
                invalid(
                    "source",
                    "No program owns this document.",
                    "Use inspect query for a detached document.",
                )
            })
    }
}

/// A report page, or the program whose report must be made first.
enum ReportPage {
    Ready(Value),
    Stale(RuleProgramSource),
}

fn run_report(
    source: &RuleProgramSource,
    cancel: &ketchup_program::CancelToken,
) -> Result<ketchup_program::Report, ketchup_program::ProgramError> {
    ketchup_application::program_isolation::run_program(
        &source.file_name,
        &source.source,
        &source.overrides,
        ketchup_application::program_isolation::CheckDeadline::start(),
        cancel,
    )
    .map(|(_, report)| report)
}

/// The page a `program_report` request asks for.
pub(super) struct ReportPageRequest {
    pub(super) expected: Stamp,
    pub(super) section: ReportSection,
    pub(super) offset: usize,
    pub(super) limit: usize,
}

/// A report page whose report is being made in the program worker.
pub(super) struct ProgramReportJob {
    pub(super) answer: program_dry_run::QueuedReply,
    page: ReportPageRequest,
    receiver: mpsc::Receiver<Result<ketchup_program::Report, ketchup_program::ProgramError>>,
}

impl LiveBridge {
    /// Answers a report page in this frame when its report is at hand, and
    /// otherwise makes the report on another thread (review PRG-1), so the
    /// window's frame never waits for the program worker. The worker stops
    /// when the client gives up the request.
    pub(super) fn start_queued_program_report(
        &mut self,
        app: &KetchupApp,
        context: &egui::Context,
        answer: program_dry_run::QueuedReply,
        page: ReportPageRequest,
    ) {
        take_error_details();
        let source = match Self::require_request_authority(&answer.cancelled).and_then(|()| {
            self.cached_report_page(app, &page.expected, page.section, page.offset, page.limit)
        }) {
            Ok(ReportPage::Stale(source)) => source,
            Ok(ReportPage::Ready(page)) => {
                Self::reply(app, answer.id, &answer.reply, Ok(page));
                return;
            }
            Err(error) => {
                Self::reply(app, answer.id, &answer.reply, Err(error));
                return;
            }
        };
        let cancel = ketchup_program::CancelToken::from(Arc::clone(&answer.cancelled));
        let (sender, receiver) = mpsc::sync_channel(1);
        let repaint = context.clone();
        let spawn = std::thread::Builder::new()
            .name("ketchup-program-report".into())
            .spawn(move || {
                sender.deliver(run_report(&source, &cancel));
                repaint.request_repaint();
            });
        if let Err(error) = spawn {
            Self::reply(
                app,
                answer.id,
                &answer.reply,
                Err(failed_because("job_worker_unavailable", error)),
            );
            return;
        }
        self.program_check_job = Some(ProgramCheckJob::Reporting(ProgramReportJob {
            answer,
            page,
            receiver,
        }));
        context.request_repaint_after(Duration::from_millis(10));
    }

    pub(super) fn poll_program_report(
        &mut self,
        app: &KetchupApp,
        context: &egui::Context,
        job: ProgramReportJob,
    ) {
        take_error_details();
        let result = if let Err(error) = Self::require_request_authority(&job.answer.cancelled) {
            Err(error)
        } else if let Err(error) = Self::guard(app, &Some(job.page.expected.clone())) {
            // The document changed while the report was made: it would be the
            // report of another revision, so it is neither kept nor paged.
            Err(error)
        } else {
            match job.receiver.try_recv() {
                Ok(Ok(report)) => {
                    let ReportPageRequest {
                        expected,
                        section,
                        offset,
                        limit,
                    } = job.page;
                    let page = report_page(&report, section, offset, limit, "program_evaluation");
                    self.program_report = Some((expected, report, "program_evaluation", None));
                    page
                }
                Ok(Err(error)) => Err(failed_because("program_rejected", error)),
                Err(mpsc::TryRecvError::Empty) => {
                    self.program_check_job = Some(ProgramCheckJob::Reporting(job));
                    context.request_repaint_after(Duration::from_millis(10));
                    return;
                }
                Err(error) => Err(failed_because("program_worker_disconnected", error)),
            }
        };
        Self::reply(app, job.answer.id, &job.answer.reply, result);
    }
}

fn quote_rows(quote: &ketchup_program::quote::Quote) -> Vec<Value> {
    let currency = &quote.currency;
    let lines = quote.lines.iter().map(|line| {
        let mut row = json!(line);
        row["currency"] = json!(currency);
        row
    });
    // The prices are summed as given, no VAT added (review 2026-10-29 PG-66).
    let total = std::iter::once(json!({"total": quote.total, "currency": currency,
        "unpriced_count": quote.unpriced.len(), "vat_added": false}));
    let unpriced = quote.unpriced.iter().map(|item| json!({"unpriced": item}));
    let unused = quote
        .unused_prices
        .iter()
        .map(|name| json!({"unused_price": name}));
    lines.chain(total).chain(unpriced).chain(unused).collect()
}

/// Flatten unbounded nested lists so even one repeated part or heavily machined part can be paged.
fn report_rows(report: &ketchup_program::Report, section: ReportSection) -> Vec<Value> {
    match section {
        ReportSection::CutList => report
            .bom
            .cut_list
            .iter()
            .enumerate()
            .flat_map(|(group, row)| {
                row.parts.iter().map(move |part| {
                    json!({"group": group, "material": row.material,
                "dimensions_mm": row.dimensions_mm, "group_count": row.count, "part": part})
                })
            })
            .collect(),
        ReportSection::Hardware => report.bom.hardware.iter().map(|row| json!(row)).collect(),
        ReportSection::BarSchedule => report
            .bom
            .bar_schedule
            .iter()
            .map(|row| json!(row))
            .collect(),
        // One row per piece so a sheet of a thousand pieces still pages.
        ReportSection::Cutting => report
            .bom
            .cutting
            .iter()
            .flat_map(|plan| {
                let head = json!({"material": plan.material, "kind": plan.kind,
                    "section_mm": plan.section_mm, "kerf_mm": plan.kerf_mm, "trim_mm": plan.trim_mm,
                    "stock": plan.stock, "plan_used_percent": plan.used_percent});
                let placed = plan.layouts.iter().enumerate().flat_map({
                    let head = head.clone();
                    move |(number, layout)| {
                        let head = head.clone();
                        layout.pieces.iter().map(move |piece| {
                            let mut row = head.clone();
                            row["stock_no"] = json!(number + 1);
                            row["stock_mm"] = json!(layout.stock_mm);
                            row["used_percent"] = json!(layout.used_percent);
                            row["offcut_mm"] = json!(layout.offcut_mm);
                            row["piece"] = json!(piece);
                            row
                        })
                    }
                });
                let unplaced = plan.unplaced.iter().map(move |piece| {
                    let mut row = head.clone();
                    row["unplaced"] = json!(piece);
                    row
                });
                placed.chain(unplaced).collect::<Vec<_>>()
            })
            .collect(),
        // The priced lines, the total, then what has no price.
        ReportSection::Quote => report.bom.quote.iter().flat_map(quote_rows).collect(),
        ReportSection::Machining => report
            .bom
            .machining
            .iter()
            .flat_map(|part| {
                part.operations.iter().map(move |operation| {
                    json!({"part": part.part,
                "size_mm": part.size_mm, "operation": operation})
                })
            })
            .collect(),
        ReportSection::Relations => report.relations.iter().map(|row| json!(row)).collect(),
        ReportSection::Issues => report.issues.iter().map(|row| json!(row)).collect(),
        ReportSection::MaterialTakeoff
        | ReportSection::SelectionTakeoff
        | ReportSection::Changes
        | ReportSection::CncDxf => Vec::new(),
        ReportSection::Joints => report.joints.iter().map(|row| json!(row)).collect(),
        ReportSection::Loads => report.loads.members.iter().map(|row| json!(row)).collect(),
        ReportSection::Members => report.design.members.iter().map(|row| json!(row)).collect(),
    }
}

/// The tapped holes of a document: one machining row per hole, one hardware
/// row per thread with its count.
fn hole_thread_rows(
    snapshot: &ketchup_model::document::Snapshot,
    section: ReportSection,
) -> Vec<Value> {
    let holes = snapshot.hole_threads().filter_map(|(id, thread)| {
        let feature = snapshot.feature(id)?;
        let part = snapshot.definition(feature.definition_id())?.name();
        Some((part, feature.name(), thread))
    });
    if let ReportSection::Hardware = section {
        let mut counts = BTreeMap::<String, usize>::new();
        for (_, _, thread) in holes {
            *counts.entry(thread.label()).or_default() += 1;
        }
        return counts
            .into_iter()
            .map(|(item, count)| json!({"item": item, "count": count, "kind": "tapped_hole"}))
            .collect();
    }
    holes
        .map(|(part, feature, thread)| {
            json!({"part": part, "feature": feature, "operation": {"kind": "tapped_hole",
                "label": thread.label(), "size": thread.size, "pitch_mm": thread.pitch_mm,
                "depth_mm": thread.depth_mm}})
        })
        .collect()
}

fn check_page_limit(limit: usize) -> Result<(), &'static str> {
    if (1..=100).contains(&limit) {
        Ok(())
    } else {
        Err(invalid(
            "limit",
            "Page limit must be 1 to 100.",
            "Use limit=50 and follow next_offset until null.",
        ))
    }
}

/// Category/material/cross-section rows first, then one total per material.
fn takeoff_rows(takeoff: &ketchup_program::takeoff::Takeoff) -> Vec<Value> {
    takeoff
        .rows
        .iter()
        .map(|row| {
            json!({"kind": "row", "category": row.category, "material": row.material,
            "section_mm": row.section_mm, "count": row.count, "length_m": row.length_m,
            "area_m2": row.area_m2, "volume_m3": row.volume_m3, "volume_basis": row.volume_basis,
            "parts": row.parts.len()})
        })
        .chain(takeoff.materials.iter().map(|total| {
            let mut value = json!(total);
            value["kind"] = json!("material_total");
            value
        }))
        .collect()
}

fn report_page(
    report: &ketchup_program::Report,
    section: ReportSection,
    offset: usize,
    limit: usize,
    basis: &str,
) -> Result<Value, &'static str> {
    let mut extra = json!({"basis": basis, "total_parts": report.bom.total_parts,
        "hint": "program_evaluation is not a new native geometry check; unverified is not wrong or passed."});
    if let ReportSection::Machining = section {
        let open = &report.bom.tools_unverified;
        extra["tools"] = if open.is_empty() {
            json!({"state": "checked",
                "not_covered": "A part's own outline and the radius of free curves."})
        } else {
            json!({"state": "not_verified", "part_count": open.len(),
                "parts": open.iter().take(8).collect::<Vec<_>>(),
                "missing": "Declare the tools these parts are made with: workshop(drills=[(diameter, reach)], cutters=[(diameter, reach)]). A part changed by subtract(), intersect(), union(), shell() or push_pull() stays unverified: make its recesses with hole(), pocket() or cut()."})
        };
    }
    page(section, &report_rows(report, section), offset, limit, extra)
}

fn page(
    section: ReportSection,
    rows: &[Value],
    offset: usize,
    limit: usize,
    mut extra: Value,
) -> Result<Value, &'static str> {
    if offset > rows.len() {
        return Err(invalid(
            "offset",
            "Offset exceeds the section's row count.",
            "Use the returned next_offset for the same revision and section.",
        ));
    }
    let mut page = Vec::new();
    let mut bytes = 0;
    for row in rows.iter().skip(offset).take(limit) {
        let size = row.to_string().len();
        if bytes + size > 24 * 1024 {
            if page.is_empty() {
                return Err(invalid(
                    "section",
                    "One report row exceeds the bridge frame budget.",
                    "Shorten unusually long part names or issue messages in the source.",
                ));
            }
            break;
        }
        page.push(row.clone());
        bytes += size;
    }
    let next = offset + page.len();
    extra["section"] = json!(section);
    extra["rows"] = json!(page);
    extra["total"] = json!(rows.len());
    extra["offset"] = json!(offset);
    extra["next_offset"] = json!((next < rows.len()).then_some(next));
    Ok(extra)
}
