//! Rule programs for Ketchup.
//!
//! A program is a Starlark source file that describes parameters, parts,
//! machining and joints. Evaluating it yields a [`ProgramModel`]; the model is
//! checked by [`validate`], listed by [`bom`] and turned into canonical panel
//! operations by [`cad`]. Evaluation needs neither OCCT nor a GUI.
//!
//! Domain vocabulary (boards, dowels, grooves) lives in
//! `library/prelude.star`, not in Rust.
// An error is carried, never dropped (review 2026-11-02 TST-121).
#![deny(clippy::map_err_ignore)]

pub mod bom;
pub mod cad;
pub mod calculation;
mod certain_overlap;
pub mod changes;
pub mod clearance;
pub mod cnc_dxf;
mod connectivity;
pub mod contact;
mod continuous_span;
pub mod cut_list;
pub mod cutting;
pub mod declared_checks;
pub mod document;
mod edge_finish_fit;
pub mod eval;
pub mod exact;
mod execution_budget;
pub mod expect;
mod extent;
mod face_at;
mod face_feature;
mod face_label;
pub mod faces;
pub mod frame;
pub mod imported;
pub mod joint_check;
pub mod joint_kind;
pub mod load_path;
pub mod loads;
mod loop_overwrites;
mod material;
pub mod measured;
pub mod member_check;
pub mod model;
pub mod motion;
pub mod near_gap;
mod near_pairs;
mod nesting;
mod opposing_holes;
pub mod path;
pub mod play;
pub mod quote;
pub mod relations;
pub mod sheet;
pub mod shop_drawing;
pub mod site;
pub mod snap_fit;
pub mod source_edit;
pub mod source_statements;
mod stated;
pub mod table;
pub mod takeoff;
pub mod thermal;
mod unread_supports;
mod unused_override;
pub mod validate;
mod wire_names;
pub mod workshop;

pub use bom::{Bom, bom};
pub use changes::ReportChanges;
pub use connectivity::{UnstatedSeparation, unstated_separations};
pub use cutting::StockVerdict;
pub use eval::{
    CallFrame, CancelToken, ERROR_CODES, ErrorLocation, Evaluated, MetricThread, NumberedLine,
    PRELUDE, Position, ProgramError, SourceLines, evaluate, evaluate_cancellable,
    library_material_weights, library_metric_threads, use_prelude,
};
pub use exact::{ExactPair, ExactShapes, exact_candidates, needs_exact_check, rechecked};
pub use execution_budget::{MAX_HEAP_BYTES as EVALUATION_HEAP_BYTES, MAX_TIME as EVALUATION_TIME};
pub use face_at::FaceSample;
pub use face_feature::FeatureKind;

/// How long evaluating a program and every check of its model may take
/// together, in the window's worker and in `ketchup-program check` alike
/// (review 2026-11-22 R1122ac-PG-1102: the command had no deadline): the
/// checks of the largest example program (1 854 parts) take far longer than
/// its evaluation, 1.5 s in a release build and 28 s in a debug build.
pub const CHECK_TIME: std::time::Duration = std::time::Duration::from_secs(60);

/// The program and its checks stopped together at `total`, the deadline they
/// share ([`CHECK_TIME`]), with the causes and what to change (review
/// 2026-11-24 og PG-908, PG-909: the command line gave no advice, and the
/// window's worker named its own time and blamed the program alone).
#[must_use]
pub fn check_time_limit(total: std::time::Duration) -> ProgramError {
    ProgramError {
        code: "time_limit",
        message: format!(
            "evaluating the program and its checks took longer than {} s together and were \
             stopped; shorten the program's loops, or move apart parts that lie in one place \
             or within {} mm of many others (a loop that does not move its parts, thousands \
             of parts side by side), which the checks compare pair by pair",
            total.as_secs(),
            relations::GAP_LIMIT_MM
        ),
        location: None,
    }
}

pub use loop_overwrites::{LOOP_OVERWRITES_VARIABLE, LoopOverwrite};
pub use measured::Measured;
pub use model::{
    ProgramFeature, ProgramFeatureKind, ProgramFeatureParameter, ProgramModel,
    ProgramParameterValueType, ProgramPartBody, ProgramProfileSegment,
};
pub use relations::{
    OverlapStatus, RELATIONS_TRUNCATED, Relation, RelationKind, relations, relations_with,
};
pub use unused_override::unused_override_message;
pub use validate::{
    ALTERNATIVES_COUNTED, CHECKS_UNVERIFIED, COLLISION_UNVERIFIED, HOLE_UNVERIFIED, Issue,
    JOINT_UNVERIFIED, PRODUCTION_TAG_UNUSED, REPORT_TRUNCATED, Severity, production_issues,
    validate, validate_with,
};

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The library's validation rules: material stiffness and the normative
/// limits (passage width, anchoring height, hole material, ...) that the
/// document validators evaluate. Norms differ by country and product, so
/// they are data here, not constants in the validators.
#[must_use]
pub fn library_validation_rules() -> &'static str {
    include_str!("../library/validation_rules.json")
}

/// Everything a caller (person, AI agent, UI) needs after one evaluation.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Report {
    pub ok: bool,
    pub errors: usize,
    pub warnings: usize,
    #[serde(deserialize_with = "validate::report_issues")]
    pub issues: Vec<Issue>,
    /// How parts touch, reach into each other or nearly meet.
    pub relations: Vec<Relation>,
    pub params: Vec<model::Param>,
    pub bom: Bom,
    /// Every bearing joint with its rating, or why it is not verified.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub joints: Vec<joint_check::JointCheck>,
    /// Characteristic loads on every load-path member, when the program declares them.
    #[serde(default, skip_serializing_if = "loads::LoadReport::is_empty")]
    pub loads: loads::LoadReport,
    /// EN 1995-1-1 check of every load-path member, when timber strength classes are declared.
    #[serde(default, skip_serializing_if = "member_check::DesignReport::is_empty")]
    pub design: member_check::DesignReport,
    /// The thermal check of every `thermal_check()` build-up.
    #[serde(default, skip_serializing_if = "thermal::ThermalReport::is_empty")]
    pub thermal: thermal::ThermalReport,
    /// Every `snap_fit()` tongue in every plastic with known values.
    #[serde(default, skip_serializing_if = "snap_fit::SnapFitReport::is_empty")]
    pub snap_fit: snap_fit::SnapFitReport,
    pub log: Vec<String>,
    pub unused_overrides: Vec<String>,
    /// The counts of the whole report when this one lists only its first issues
    /// and relations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<Truncated>,
    /// The program lines of every part, to name the lines of later issues.
    #[serde(skip)]
    part_sources: BTreeMap<String, Vec<SourceLines>>,
    /// The print of every part, to tell which parts an edit changed.
    #[serde(skip)]
    part_prints: BTreeMap<String, u64>,
    /// The box of every part, to tell which parts reach into each other's.
    #[serde(skip)]
    part_boxes: BTreeMap<String, frame::Obb>,
    /// The checks of `workshop()` not made of every part, whose issues are not gone.
    #[serde(skip)]
    unchecked: BTreeMap<String, workshop::Unchecked>,
    /// What the loads do not look at, so that it does not read as gone.
    #[serde(skip)]
    unread_supports: unread_supports::UnreadSupports,
    /// The conditions of the program, to tell one that holds from one not stated.
    #[serde(skip)]
    stated: stated::Stated,
    /// Made by [`report_before_exact`]: only the collisions are listed yet.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    checks_pending: bool,
}

/// How many issues (errors among them) and relations a whole report holds,
/// kept on a report that lists only its first ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Truncated {
    pub issues: usize,
    pub errors: usize,
    pub relations: usize,
}

/// What the statics checks of a report found, apart from `ok`, which counts
/// error-level issues (review 2026-10-31 P3, PG-40: a member left not verified
/// passed the command line with `ok` and exit code 0).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Statics {
    /// The program declares no load path members or bearing joints, and no
    /// loads or strength classes that ask for them.
    None,
    /// Every member and bearing joint passes and every load reaches a member.
    Verified,
    /// Some member or joint fails.
    Failed,
    /// None fails, but some member or joint is not verified, some load
    /// reaches no member, no member is checked with what is declared, no
    /// part carries a tag of a load or of `load_path()`, or a declared brace
    /// or diaphragm holds nothing.
    NotVerified,
}

/// What the check of the machining against `workshop()` found, apart from `ok`:
/// a missed limit is a warning (review run 1845: the window called it failed
/// and the command line exited 0).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkshopVerdict {
    /// The program declares no `workshop()`.
    None,
    Pass,
    /// Some machining misses a limit no `accept_limit()` states as meant.
    Fail,
    /// None is missed, but some machining, wall or finish was not checked.
    NotVerified,
}

impl Report {
    /// The verdict of the machining checks `workshop()` asks for.
    #[must_use]
    pub fn workshop(&self) -> WorkshopVerdict {
        let bom = &self.bom;
        if !bom.workshop_declared {
            WorkshopVerdict::None
        } else if !bom.limits_missed.is_empty() {
            WorkshopVerdict::Fail
        } else if bom.tools_unverified.is_empty()
            && bom.walls_unverified.is_empty()
            && bom.finishes_unverified.is_empty()
        {
            WorkshopVerdict::Pass
        } else {
            WorkshopVerdict::NotVerified
        }
    }

    /// The verdict of the member and joint checks and the loads.
    #[must_use]
    pub fn statics(&self) -> Statics {
        let statuses = self
            .design
            .members
            .iter()
            .map(|member| member.status)
            .chain(self.joints.iter().map(|joint| joint.status));
        let mut verdict = Statics::None;
        for status in statuses {
            match status {
                "fail" => return Statics::Failed,
                "pass" if verdict == Statics::None => verdict = Statics::Verified,
                "pass" => {}
                _ => verdict = Statics::NotVerified,
            }
        }
        if !self.loads.unassigned.is_empty()
            || !self.loads.uncalculated.is_empty()
            || !self.loads.tags_unused.is_empty()
            || !self.loads.edge_on.is_empty()
            || !self.loads.ignored_bracing.is_empty()
        {
            verdict = Statics::NotVerified;
        }
        verdict
    }

    /// The exit code of the command line for this report: 2 when a `--set`
    /// named no parameter of the program (review 2026-11-09 PG-245: it was
    /// evaluated otherwise than asked, so its verdict is not one), 1 when an
    /// error stands or a member or joint fails, 3 when something is not
    /// verified, a load reaches no member or a part it is on takes none of it
    /// (review run 2055), else 0. A build-up whose thermal
    /// check is not verified (e.g. Glaser finds condensation, review
    /// 2026-11-20 ac TH-900) exits 3 like statics; a failed one is an error.
    /// So does a condition the program states that nothing settled (review run
    /// 1816: a motion straight into another part exited 0 without the solids),
    /// the `max_gap` of a joint (review run 1851) and a free space (review run
    /// 1855) among them, a fastener a joint names where it holds nothing (review
    /// run 2059), and a `snap_fit()` tongue that is not evaluated. What
    /// the program does not state but every program is checked for (collisions,
    /// near gaps, holes) stays a warning.
    /// Machining that misses a limit of `workshop()` exits 1, machining not
    /// checked against it 3; so do a piece no declared `stock()` holds and one
    /// not tried on it (review run 2040) or cut more than once for one thing
    /// (`alternatives()`, review run 2049).
    #[must_use]
    pub fn exit_code(&self) -> u8 {
        let (workshop, stock) = (self.workshop(), self.stock());
        match self.exit_code_without_production() {
            0 | 3 if workshop == WorkshopVerdict::Fail || stock == StockVerdict::Fail => 1,
            0 if workshop == WorkshopVerdict::NotVerified || stock == StockVerdict::NotVerified => {
                3
            }
            code => code,
        }
    }

    /// The verdict of the cutting plans `stock()` asks for.
    #[must_use]
    pub fn stock(&self) -> StockVerdict {
        cutting::verdict(&self.bom.cutting, &self.bom.cutting_counted_twice)
    }

    /// [`Self::exit_code`] of everything but the machining and stock checks.
    pub(crate) fn exit_code_without_production(&self) -> u8 {
        let thermal_unverified = self
            .thermal
            .buildups
            .iter()
            .any(|check| check.status == "not_verified");
        let open = (self.issues.iter()).any(|issue| {
            [
                clearance::FREE_SPACE_UNVERIFIED,
                validate::IMPORT_UNREAD,
                validate::JOINT_UNVERIFIED,
                motion::MOTION_UNVERIFIED,
                expect::EXPECTATION_UNVERIFIED,
            ]
            .contains(&issue.kind)
        });
        match (self.ok, self.statics()) {
            _ if !self.unused_overrides.is_empty() => 2,
            (false, _) | (_, Statics::Failed) => 1,
            (true, Statics::NotVerified) => 3,
            _ if thermal_unverified
                || self.snap_fit.unverified()
                || !self.loads.stray_fasteners.is_empty()
                || open =>
            {
                3
            }
            _ => 0,
        }
    }

    /// Whether the program this report describes makes a part called `name`.
    #[must_use]
    pub fn has_part(&self, name: &str) -> bool {
        self.part_prints.contains_key(name)
    }

    /// Replaces the issues (e.g. after an exact check) and recounts them. A
    /// report whose checks did not finish is not `ok`: nothing says it is.
    pub fn set_issues(&mut self, mut issues: Vec<Issue>) {
        locate_issues(&mut issues, &self.part_sources);
        issues.sort_by_key(|issue| issue.severity);
        self.errors = issues
            .iter()
            .filter(|issue| issue.severity == Severity::Error)
            .count();
        self.warnings = issues.len() - self.errors;
        self.ok = self.errors == 0 && !issues.iter().any(|issue| issue.kind == CHECKS_UNVERIFIED);
        relations::sync_with_issues(&mut self.relations, &issues);
        self.issues = issues;
    }

    /// A report read back from the program worker names the program lines of
    /// its parts again from the evaluation it describes, and knows their shapes and
    /// which supports its loads do not look at.
    #[must_use]
    pub fn with_part_sources(mut self, evaluated: &Evaluated) -> Self {
        self.part_sources.clone_from(&evaluated.part_sources);
        self.part_prints = part_prints(&evaluated.model);
        self.part_boxes = part_boxes(&evaluated.model);
        self.unchecked = workshop::unchecked(&evaluated.model);
        self.unread_supports = unread_supports::UnreadSupports::of(&evaluated.model);
        self.stated = stated::Stated::of(&evaluated.model);
        self
    }

    /// The report of `evaluated` whose checks stopped at `stopped` (a limit of
    /// the program worker): its parameters, bill of materials and log, and one
    /// issue saying that no collision, relation, joint or load was checked.
    /// Validation reports and does not block editing, so the edit stands.
    #[must_use]
    pub fn unfinished(evaluated: &Evaluated, stopped: &ProgramError) -> Self {
        let mut report = Self {
            ok: true,
            errors: 0,
            warnings: 0,
            issues: Vec::new(),
            relations: Vec::new(),
            params: evaluated.model.params.clone(),
            bom: bom(&evaluated.model),
            joints: Vec::new(),
            loads: loads::LoadReport::default(),
            design: member_check::DesignReport::default(),
            thermal: thermal::ThermalReport::default(),
            snap_fit: snap_fit::SnapFitReport::default(),
            log: evaluated.log.clone(),
            unused_overrides: evaluated.unused_overrides.clone(),
            truncated: None,
            part_sources: evaluated.part_sources.clone(),
            part_prints: part_prints(&evaluated.model),
            part_boxes: part_boxes(&evaluated.model),
            unchecked: workshop::unchecked(&evaluated.model),
            unread_supports: unread_supports::UnreadSupports::of(&evaluated.model),
            stated: stated::Stated::of(&evaluated.model),
            checks_pending: false,
        };
        let mut issues = vec![Issue {
            measured: None,
            severity: Severity::Warning,
            kind: CHECKS_UNVERIFIED,
            parts: Vec::new(),
            message: format!(
                "The checks of the program did not finish ({}: {}); the edit was applied, but no collision, relation, joint or load was checked.",
                stopped.code, stopped.message
            ),
            where_mm: None,
            hint: "Ask for the report again, or check fewer parts at a time.".to_owned(),
            source_lines: Vec::new(),
            subject: None,
        }];
        issues.extend(loop_overwrites::issues(&evaluated.loop_overwrites));
        report.set_issues(issues);
        report
    }

    /// Takes the issues and relations [`refine`] re-derived. Refining checks
    /// collisions and relations only, so a report whose checks stopped keeps
    /// saying that joints and loads were not checked, and the issues of its
    /// loads, cutting plans, thermal checks, snap-fit tongues and loops stay.
    pub fn apply_refined(&mut self, refined: Refined) {
        let mut issues = refined.issues;
        issues.extend(
            self.issues
                .iter()
                .filter(|issue| {
                    [
                        CHECKS_UNVERIFIED,
                        loads::LOAD_UNASSIGNED,
                        loads::LOADS_UNVERIFIED,
                        loads::LOAD_TAG_UNUSED,
                        loads::OWN_WEIGHT_UNCOUNTED,
                        loads::DECLARED_BRACING_IGNORED,
                        loads::FASTENER_OFF_CONTACT,
                        loads::AREA_LOAD_EDGE_ON,
                        loads::ANCHORAGE_SMALL,
                        loads::JOINT_KIND_DOUBTFUL,
                        loads::JOINT_KIND_UNKNOWN,
                        cutting::CUTTING_UNPLACED,
                        thermal::THERMAL_FAILED,
                        thermal::THERMAL_NOT_VERIFIED,
                        snap_fit::SNAP_FIT_FAILED,
                        snap_fit::SNAP_FIT_NOT_EVALUATED,
                        LOOP_OVERWRITES_VARIABLE,
                    ]
                    .contains(&issue.kind)
                })
                .cloned(),
        );
        self.relations = refined.relations;
        self.truncated = refined.truncated;
        self.checks_pending = false;
        self.set_issues(issues);
    }

    /// Whether this report lists only its collisions ([`report_before_exact`]):
    /// before it is published without the exact check that re-derives its
    /// issues and relations, [`Self::apply_refined`] has to give them the
    /// result of [`refine`] without exact answers.
    #[must_use]
    pub fn checks_pending(&self) -> bool {
        self.checks_pending
    }

    /// The checks [`report_before_exact`] left out did not finish: the report
    /// keeps its collisions, joints and loads, and says what is missing.
    pub fn stop_pending_checks(&mut self, stopped: &ProgramError) {
        self.checks_pending = false;
        let mut issues = std::mem::take(&mut self.issues);
        issues.push(Issue {
            measured: None,
            severity: Severity::Warning,
            kind: CHECKS_UNVERIFIED,
            parts: Vec::new(),
            message: format!(
                "The checks of the program did not finish ({}: {}); the edit was applied, and its collisions, joints and loads were checked, but no relation and no other issue.",
                stopped.code, stopped.message
            ),
            where_mm: None,
            hint: "Ask for the report again, or check fewer parts at a time.".to_owned(),
            source_lines: Vec::new(),
            subject: None,
        });
        self.set_issues(issues);
    }

    /// This report listing only its first `issues` issues, errors first, and
    /// first `relations` relations, plus one issue naming what is left out,
    /// for a reply that cannot hold the whole report.
    #[must_use]
    pub fn first(&self, issues: usize, relations: usize) -> Self {
        let mut report = self.clone();
        let listed = first_listed(
            &self.issues,
            &self.relations,
            self.truncated,
            issues,
            relations,
        );
        report.truncated = listed.truncated;
        report.set_issues(listed.issues);
        report.relations = listed.relations;
        report
    }
}

impl Refined {
    /// [`Report::first`] for the issues and relations [`refine`] re-derived.
    #[must_use]
    pub fn first(&self, issues: usize, relations: usize) -> Self {
        first_listed(
            &self.issues,
            &self.relations,
            self.truncated,
            issues,
            relations,
        )
    }
}

/// The first `kept` issues, errors first, and `kept_relations` relations, and
/// one more issue naming what is left out: an error when an error is, so a
/// shortened report is never `ok` when the whole one is not. The counts of the
/// whole report go along (`whole` when the issues were shortened before).
fn first_listed(
    issues: &[Issue],
    relations: &[Relation],
    whole: Option<Truncated>,
    kept: usize,
    kept_relations: usize,
) -> Refined {
    let mut listed = issues.to_vec();
    listed.sort_by_key(|issue| issue.severity);
    let left_out = listed.split_off(kept.min(listed.len()));
    let first_relations = relations[..kept_relations.min(relations.len())].to_vec();
    let errors = issues
        .iter()
        .filter(|issue| issue.severity == Severity::Error)
        .count();
    listed.push(Issue {
        measured: None,
        severity: if left_out.iter().any(|issue| issue.severity == Severity::Error) {
            Severity::Error
        } else {
            Severity::Warning
        },
        kind: REPORT_TRUNCATED,
        parts: Vec::new(),
        message: format!(
            "The report lists {} of its {} issues ({errors} errors) and {} of its {} relations; the whole one did not fit the program worker's reply.",
            listed.len(),
            issues.len(),
            first_relations.len(),
            relations.len(),
        ),
        where_mm: None,
        hint: "Fix the issues listed and ask for the report again, or check fewer parts at a time."
            .to_owned(),
        source_lines: Vec::new(),
        subject: None,
    });
    Refined {
        issues: listed,
        relations: first_relations,
        truncated: Some(whole.unwrap_or(Truncated {
            issues: issues.len(),
            errors,
            relations: relations.len(),
        })),
    }
}

/// The issues and relations of a model re-derived with exact answers.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Refined {
    #[serde(deserialize_with = "validate::report_issues")]
    pub issues: Vec<Issue>,
    pub relations: Vec<Relation>,
    /// The counts of the whole list when this one holds only its first entries.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<Truncated>,
}

/// Re-derives the issues and relations of `model` with the exact answers for
/// the pairs whose boxes misstate their solids. It costs as much as the checks
/// of [`report`], so the editor runs it in the program worker too.
#[must_use]
pub fn refine(model: &ProgramModel, exact: &ExactShapes) -> Refined {
    // The relations reuse the faces the checks took of each part.
    let mut faces = contact::ContactFaces::default();
    let mut issues = validate::validate_with_faces(model, exact, &mut faces);
    let (relations, truncated) = relations::relations_with_faces(model, &[], exact, &mut faces);
    issues.extend(truncated);
    Refined {
        relations,
        issues,
        truncated: None,
    }
}

/// Evaluates, validates and lists a program in one call.
///
/// # Errors
/// Returns the interpreter error when the program cannot be evaluated.
pub fn run(
    file_name: &str,
    source: &str,
    overrides: &BTreeMap<String, f64>,
) -> Result<(Evaluated, Report), ProgramError> {
    let evaluated = evaluate(file_name, source, overrides)?;
    let report = report(&evaluated);
    Ok((evaluated, report))
}

/// Validates and lists an evaluated program. On a large model this takes far
/// longer than the evaluation itself, so callers that only publish geometry
/// skip it.
#[must_use]
pub fn report(evaluated: &Evaluated) -> Report {
    // The loads reuse the contacts the load path measured.
    let mut faces = contact::ContactFaces::default();
    let mut issues =
        validate::validate_with_faces(&evaluated.model, &ExactShapes::default(), &mut faces);
    let loads = loads::loads_with(&evaluated.model, &mut faces);
    issues.extend(loads.issues());
    let bom = bom(&evaluated.model);
    issues.extend(cutting::issues(&bom.cutting));
    let thermal = thermal::thermal_checks(&evaluated.model);
    issues.extend(thermal.issues());
    let snap_fit = snap_fit::snap_fit_checks(&evaluated.model);
    issues.extend(snap_fit.issues());
    issues.extend(loop_overwrites::issues(&evaluated.loop_overwrites));
    let (relations, truncated) = relations::relations_with_faces(
        &evaluated.model,
        &issues,
        &ExactShapes::default(),
        &mut faces,
    );
    issues.extend(truncated);
    locate_issues(&mut issues, &evaluated.part_sources);
    let errors = issues
        .iter()
        .filter(|issue| issue.severity == Severity::Error)
        .count();
    Report {
        ok: errors == 0,
        errors,
        warnings: issues.len() - errors,
        relations,
        issues,
        params: evaluated.model.params.clone(),
        bom,
        joints: joint_check::joint_checks(&evaluated.model, &loads),
        design: member_check::member_checks(&evaluated.model, &loads),
        thermal,
        snap_fit,
        loads,
        log: evaluated.log.clone(),
        unused_overrides: evaluated.unused_overrides.clone(),
        truncated: None,
        part_sources: evaluated.part_sources.clone(),
        part_prints: part_prints(&evaluated.model),
        part_boxes: part_boxes(&evaluated.model),
        unchecked: workshop::unchecked(&evaluated.model),
        unread_supports: unread_supports::UnreadSupports::of(&evaluated.model),
        stated: stated::Stated::of(&evaluated.model),
        checks_pending: false,
    }
}

/// [`report`] of an edit whose exact check follows and re-derives every issue
/// and relation anyway: it lists only the collisions on the boxes, which say
/// what that check cleared, and no relation. Its joints, loads and the rest
/// are those of [`report`]. Published without the exact check, it needs
/// [`refine`] without exact answers first ([`Report::checks_pending`]).
#[must_use]
pub fn report_before_exact(evaluated: &Evaluated) -> Report {
    let loads = loads::loads(&evaluated.model);
    let mut report = Report {
        ok: true,
        errors: 0,
        warnings: 0,
        issues: Vec::new(),
        relations: Vec::new(),
        params: evaluated.model.params.clone(),
        bom: bom(&evaluated.model),
        joints: joint_check::joint_checks(&evaluated.model, &loads),
        design: member_check::member_checks(&evaluated.model, &loads),
        thermal: thermal::thermal_checks(&evaluated.model),
        snap_fit: snap_fit::snap_fit_checks(&evaluated.model),
        loads,
        log: evaluated.log.clone(),
        unused_overrides: evaluated.unused_overrides.clone(),
        truncated: None,
        part_sources: evaluated.part_sources.clone(),
        part_prints: part_prints(&evaluated.model),
        part_boxes: part_boxes(&evaluated.model),
        unchecked: workshop::unchecked(&evaluated.model),
        unread_supports: unread_supports::UnreadSupports::of(&evaluated.model),
        stated: stated::Stated::of(&evaluated.model),
        checks_pending: true,
    };
    let mut issues = validate::collisions_only(&evaluated.model);
    issues.extend(report.loads.issues());
    issues.extend(report.thermal.issues());
    issues.extend(report.snap_fit.issues());
    issues.extend(cutting::issues(&report.bom.cutting));
    issues.extend(loop_overwrites::issues(&evaluated.loop_overwrites));
    report.set_issues(issues);
    report
}

/// A number for the shape and place of each part, its name and those of its
/// tools, holes and pockets aside, which may hold it (`joint:a:1`): an
/// edit that leaves the number leaves the solid.
fn part_prints(model: &ProgramModel) -> BTreeMap<String, u64> {
    use model::{Hole, Part, Pocket, ProgramOperation};
    use std::hash::{DefaultHasher, Hash, Hasher};
    fn add(part: &Part, hasher: &mut DefaultHasher) {
        let placed = (part.size_mm, part.at_mm, &part.rotation);
        format!("{:?}", (placed, &part.body)).hash(hasher);
        for operation in &part.operations {
            let unnamed = match operation {
                ProgramOperation::Boolean(boolean) => {
                    format!("{:?}", boolean.kind).hash(hasher);
                    add(&boolean.tool, hasher);
                    continue;
                }
                ProgramOperation::Hole(hole) => ProgramOperation::Hole(Hole {
                    id: String::new(),
                    ..hole.clone()
                }),
                ProgramOperation::Pocket(pocket) => ProgramOperation::Pocket(Pocket {
                    id: String::new(),
                    ..pocket.clone()
                }),
                other => other.clone(),
            };
            format!("{unnamed:?}").hash(hasher);
        }
    }
    let print = |part: &Part| {
        let mut hasher = DefaultHasher::new();
        add(part, &mut hasher);
        hasher.finish()
    };
    (model.parts.iter())
        .map(|part| (part.name.clone(), print(part)))
        .collect()
}

fn part_boxes(model: &ProgramModel) -> BTreeMap<String, frame::Obb> {
    (model.parts.iter())
        .map(|part| (part.name.clone(), part.obb()))
        .collect()
}

/// Names on every issue the program lines that define its parts, in order and
/// without repeats; an issue that already names its lines keeps them.
fn locate_issues(issues: &mut [Issue], part_sources: &BTreeMap<String, Vec<SourceLines>>) {
    for issue in issues
        .iter_mut()
        .filter(|issue| issue.source_lines.is_empty())
    {
        let mut lines = issue
            .parts
            .iter()
            .filter_map(|part| part_sources.get(part))
            .flatten()
            .copied()
            .collect::<Vec<_>>();
        lines.sort_unstable();
        lines.dedup();
        issue.source_lines = lines;
    }
}
