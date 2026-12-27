//! What an applied or checked program changed since the last complete report:
//! the numbers before and after of every issue, relation and load the edit
//! touched, bounded in the answer and paged whole by the report.
use super::*;
use crate::delivery::Deliver;
use ketchup_application::program_isolation::{CheckDeadline, run_program};
use ketchup_model::document::RuleProgramSource;
use ketchup_program::changes::{Change, Counts, Renames, renamed_by};
use ketchup_program::{CancelToken, ProgramModel, Report, ReportChanges};

/// Changes of each list an edit's answer shows; the report pages them all.
pub(super) const SHOWN_CHANGES: usize = 8;
/// Characters of an issue's message in the answer; its page has the whole.
const SHOWN_MESSAGE_CHARS: usize = 300;
/// How long an edit waits for the report of the state before it, made beside
/// its plan when none is at hand, counted from the start of the plan.
pub(super) const BASELINE_WAIT: Duration = Duration::from_secs(2);

const ALL_CHANGES: &str = "program action=report with expected=after, section=changes; follow \
    next_offset until null";

/// The last report that lists everything, and what its parts are called now.
#[derive(Clone)]
pub(super) struct Baseline {
    /// The state the report describes: the one before the edit, or an earlier
    /// one when the checks of the states between did not finish.
    since: Stamp,
    report: Arc<Report>,
    renames: Renames,
}

impl Baseline {
    /// `None` for a report that left something out: what it does not list
    /// would read as added by the edit.
    pub(super) fn of(since: &Stamp, report: &Report) -> Option<Self> {
        report.lists_everything().then(|| Self {
            since: since.clone(),
            report: Arc::new(report.clone()),
            renames: Renames::new(),
        })
    }

    /// This baseline for the state `model` makes, with the parts it renamed.
    pub(super) fn followed_by(mut self, model: &ProgramModel) -> Self {
        self.renames = renamed_by(self.renames, model);
        self
    }
}

impl LiveBridge {
    /// What an edit of the state `before` is compared with, when a complete
    /// report is at hand.
    pub(super) fn baseline(&self, before: &Stamp) -> Option<Baseline> {
        let last = self.program_report.as_ref();
        last.filter(|(stamp, ..)| stamp == before)
            .and_then(|(stamp, report, ..)| Baseline::of(stamp, report))
            .or_else(|| {
                let (stamp, baseline) = self.program_baseline.as_ref()?;
                (stamp == before).then(|| baseline.clone())
            })
    }

    /// The program to report beside the plan of an edit of `before`: the
    /// current one when no report of it is at hand (just opened, undone).
    pub(super) fn unreported(&self, app: &KetchupApp, before: &Stamp) -> Option<RuleProgramSource> {
        match self.baseline(before) {
            Some(_) => None,
            None => app.document.current_rule_program().cloned(),
        }
    }
}

/// Runs `work` and, beside it, the report of `program`. The report is given up
/// when `work` fails or `wait` is over since the start: an edit never waits
/// longer for something only its answer compares with.
pub(super) fn beside_report<T, E>(
    program: Option<RuleProgramSource>,
    wait: Duration,
    work: impl FnOnce() -> Result<T, E>,
) -> Result<(T, Option<Report>), E> {
    let Some(program) = program else {
        return work().map(|done| (done, None));
    };
    let started = Instant::now();
    let given_up = Arc::new(AtomicBool::new(false));
    let cancel = CancelToken::from(Arc::clone(&given_up));
    let (sender, receiver) = mpsc::sync_channel(1);
    let spawn = std::thread::Builder::new()
        .name("ketchup-program-baseline".into())
        .spawn(move || {
            let report = run_program(
                &program.file_name,
                &program.source,
                &program.overrides,
                CheckDeadline::start(),
                &cancel,
            );
            sender.deliver(report.ok().map(|(_, report)| report));
        });
    if spawn.is_err() {
        // Without a thread the edit goes on with nothing to compare with.
        return work().map(|done| (done, None));
    }
    let done = work();
    let report = done.is_ok().then(|| {
        receiver
            .recv_timeout(wait.saturating_sub(started.elapsed()))
            .ok()
            .flatten()
    });
    given_up.store(true, Ordering::Release);
    done.map(|done| (done, report.flatten()))
}

/// The changes between a baseline and `report`, or why there are none to tell.
fn compared(baseline: Option<&Baseline>, report: &Report) -> Result<ReportChanges, Value> {
    if report.checks_pending() {
        return Err(json!({"state": "pending", "next": ALL_CHANGES,
            "reason": "The relations are still being checked."}));
    }
    let Some(baseline) = baseline else {
        return Err(json!({"state": "unknown",
            "reason": "No complete report of an earlier state of this program: it is new, or the report was not ready in time. Section relations lists how the parts sit now."}));
    };
    if !report.lists_everything() {
        return Err(json!({"state": "unknown",
            "reason": "The report of this state left some issues or relations out, so what it does not list may still be there. Validate the program or read its issues."}));
    }
    Ok(ReportChanges::between(
        &baseline.report,
        &baseline.renames,
        report,
    ))
}

fn counted(changes: &ReportChanges) -> Value {
    json!({"issues": Counts::of(&changes.issues), "relations": Counts::of(&changes.relations),
        "statics": Counts::of(&changes.statics)})
}

/// Says which kinds of issues the comparison cannot tell whole, if any.
fn admit_incomplete(told: &mut Value, changes: &ReportChanges) {
    if !changes.incomplete.is_empty() {
        told["incomplete"] = json!({"issues": changes.incomplete,
            "reason": "The program has more issues of these kinds than a report lists, so some that came or went are not among the changes. The relations tell how each pair sat before and after."});
    }
}

fn shown(change: &Change) -> Value {
    let mut row = json!(change);
    for side in ["before", "after"] {
        if let Some(message) = row[side].as_str()
            && message.chars().count() > SHOWN_MESSAGE_CHARS
        {
            let start: String = message.chars().take(SHOWN_MESSAGE_CHARS).collect();
            row[side] = json!(format!("{start}\u{2026}"));
        }
    }
    compact_issue(&row)
}

/// Adds the first relations of the model to an answer that compares nothing.
pub(super) fn preview_relations(result: &mut Value, report: &Report) {
    let first = report.relations.iter().take(SHOWN_CHANGES);
    result["report"]["relations"] = first.map(|relation| json!(relation)).collect();
    if report.relations.len() > SHOWN_CHANGES {
        result["truncated"] = json!(true);
    }
}

/// Adds `changes` to the answer of an edit, or without any to tell why, and
/// the model's first relations.
pub(super) fn attach(result: &mut Value, baseline: Option<&Baseline>, report: &Report) {
    let changes = match compared(baseline, report) {
        Ok(changes) => changes,
        Err(untold) => {
            result["changes"] = untold;
            preview_relations(result, report);
            return;
        }
    };
    let lists = [&changes.issues, &changes.relations, &changes.statics];
    let first = |list: &[Change]| {
        list.iter()
            .take(SHOWN_CHANGES)
            .map(shown)
            .collect::<Vec<_>>()
    };
    result["changes"] = json!({
        "state": "compared",
        "since": baseline.map(|baseline| &baseline.since),
        "counts": counted(&changes),
        "issues": first(&changes.issues),
        "relations": first(&changes.relations),
        "statics": first(&changes.statics),
        "truncated": lists.iter().any(|list| list.len() > SHOWN_CHANGES),
        "details": ALL_CHANGES,
    });
    admit_incomplete(&mut result["changes"], &changes);
}

/// What `section=changes` says of a state no edit through the bridge made.
pub(super) fn no_edit_reported() -> Value {
    json!({"state": "unknown",
        "reason": "No applied edit made this state (it was opened, undone or edited by hand), so there is nothing to compare. The next apply or patch is compared with it."})
}

/// Every change as rows of a report page, and what the page says of them.
pub(super) fn rows(baseline: Option<&Baseline>, report: &Report) -> (Vec<Value>, Value) {
    match compared(baseline, report) {
        Ok(changes) => {
            let mut about = json!({"state": "compared", "counts": counted(&changes),
                "since": baseline.map(|baseline| &baseline.since)});
            admit_incomplete(&mut about, &changes);
            let lists = [changes.issues, changes.relations, changes.statics];
            let rows = lists.iter().flatten().map(|change| json!(change)).collect();
            (rows, about)
        }
        Err(untold) => (Vec::new(), untold),
    }
}
