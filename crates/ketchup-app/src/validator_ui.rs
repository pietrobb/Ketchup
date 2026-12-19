//! Background orchestration only; all validation rules live in ketchup-application.

use super::*;
use crate::delivery::Deliver;

/// The result of one manual validator run, bound to the revision it was run on.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ValidatorPanelReport {
    pub revision: u64,
    pub canonical_digest: String,
    pub executed: Vec<&'static str>,
    pub state: String,
    pub complete: bool,
    pub issue_count: usize,
    pub findings: Vec<ValidatorPanelFinding>,
    pub not_evaluated: Vec<(String, String)>,
}

#[derive(Clone)]
pub(super) struct ValidatorSnapshot {
    document_id: DocumentId,
    revision: u64,
    canonical_digest: String,
}

impl ValidatorSnapshot {
    pub(super) fn new(snapshot: &Snapshot) -> Self {
        Self {
            document_id: snapshot.document_id(),
            revision: snapshot.revision_id(),
            canonical_digest: snapshot.canonical_digest(),
        }
    }

    pub(super) fn matches(&self, snapshot: &Snapshot) -> bool {
        self.document_id == snapshot.document_id()
            && self.revision == snapshot.revision_id()
            && self.canonical_digest == snapshot.canonical_digest()
    }
}

/// The parts a validator finding names: each occurrence id with its label.
pub(super) fn validator_finding_parts(issue: &serde_json::Value) -> Vec<(OccurrenceId, String)> {
    let labelled = |id: &serde_json::Value, name: &serde_json::Value| {
        let id = id.as_u64()?;
        let label = match name.as_str() {
            Some(name) => format!("{name} (#{id})"),
            None => format!("#{id}"),
        };
        Some((OccurrenceId(id), label))
    };
    let mut parts = Vec::new();
    parts.extend(labelled(&issue["occurrence_id"], &issue["name"]));
    parts.extend(labelled(&issue["left_occurrence_id"], &issue["left_name"]));
    parts.extend(labelled(
        &issue["right_occurrence_id"],
        &issue["right_name"],
    ));
    if let Some(ids) = issue["occurrence_ids"].as_array() {
        let names = issue["names"].as_array();
        for (index, id) in ids.iter().enumerate() {
            let name = names
                .and_then(|names| names.get(index))
                .unwrap_or(&serde_json::Value::Null);
            parts.extend(labelled(id, name));
        }
    }
    parts
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum SwayWarning {
    Unverified,
    Exceeded(BTreeMap<&'static str, String>),
}

impl SwayWarning {
    pub(super) fn from_issue(
        report: &serde_json::Value,
        issue: &serde_json::Value,
    ) -> Option<Self> {
        match issue["code"].as_str()? {
            "physics.lateral_sway_unverified" => Some(Self::Unverified),
            "physics.lateral_sway_exceeded" => {
                let movement = issue["displacement_mm"].as_f64()?;
                let force = report["assumptions"]["force_n"].as_f64()?;
                let stiffness = report["evaluations"][0]["stiffness_n_per_mm"].as_f64()?;
                let limit = issue["limit_mm"].as_f64()?;
                Some(Self::Exceeded(BTreeMap::from([
                    ("movement", format!("{movement:.2}")),
                    ("force", force.to_string()),
                    ("stiffness", format!("{stiffness:.2}")),
                    ("limit", limit.to_string()),
                ])))
            }
            _ => None,
        }
    }

    pub(super) fn text(&self, catalog: &LocaleCatalog) -> String {
        match self {
            Self::Unverified => catalog.text("validator-lateral_sway-unverified"),
            Self::Exceeded(values) => {
                let separator = catalog.text("drawings-sheet-decimal-separator");
                let args = values
                    .iter()
                    .map(|(&key, value)| (key, value.replace('.', &separator)))
                    .collect();
                catalog.format("validator-lateral_sway-exceeded", &args)
            }
        }
    }
}

struct ValidatorPanelTask {
    source: ValidatorSnapshot,
    receiver: Receiver<ValidatorPanelReport>,
    stale: bool,
}

#[derive(Default)]
pub(super) struct ValidatorPanelState {
    task: Option<ValidatorPanelTask>,
    pub(super) report_source: Option<ValidatorSnapshot>,
    pub(super) notice: Option<&'static str>,
}

impl KetchupApp {
    /// Whether a manual validation is still running, including a stale run that
    /// must finish before another expensive worker can be started.
    #[must_use]
    pub fn validator_panel_pending(&self) -> bool {
        self.validator_panel.state.task.is_some()
    }

    /// Starts read-only validation in the background. Returns false for an empty
    /// selection, a duplicate request, or failure to start the background thread.
    pub fn start_validator_panel(&mut self, context: &egui::Context) -> bool {
        if self.validator_panel_pending() || self.validator_panel.selection.is_empty() {
            return false;
        }
        let snapshot = self.document.current();
        self.rebind_exact_results(&snapshot);
        let source = ValidatorSnapshot::new(&snapshot);
        let exact_results = self.exact.results.clone();
        let container = self.file.container_data.clone();
        let executable = self.validator_worker_path();
        let selection = ketchup_application::validation::AssistantValidationSelection {
            mode: "only",
            requested: self.validator_panel.selection.clone(),
            unknown: Vec::new(),
        };
        let (sender, receiver) = mpsc::channel();
        let repaint = context.clone();
        let started = std::thread::Builder::new()
            .name("manual-validator".to_owned())
            .spawn(move || {
                let validation =
                    ketchup_application::validation::assistant_validation_context_with_worker(
                        &snapshot,
                        &exact_results,
                        &selection,
                        &container,
                        executable,
                        Duration::from_secs(30),
                    );
                sender.deliver(validator_report(&validation));
                repaint.request_repaint();
            });
        self.validator_panel.report = None;
        self.validator_panel.state.report_source = None;
        if started.is_err() {
            self.validator_panel.state.notice = Some("validators-run-unavailable");
            return false;
        }
        self.validator_panel.state.notice = None;
        self.validator_panel.state.task = Some(ValidatorPanelTask {
            source,
            receiver,
            stale: false,
        });
        context.request_repaint();
        true
    }

    pub(super) fn validator_worker_path(&self) -> Option<PathBuf> {
        self.exact.worker_path.clone().or_else(|| {
            exact_worker_candidates()
                .into_iter()
                .find(|path| path.is_file())
        })
    }

    pub(super) fn poll_validator_panel(&mut self, context: &egui::Context) {
        let snapshot = self.document.current();
        if self
            .validator_panel
            .state
            .report_source
            .as_ref()
            .is_some_and(|source| !source.matches(&snapshot))
        {
            self.validator_panel.report = None;
            self.validator_panel.state.report_source = None;
            self.validator_panel.state.notice = Some("validators-stale");
        }
        let Some(task) = self.validator_panel.state.task.as_mut() else {
            return;
        };
        task.stale |= !task.source.matches(&snapshot);
        if task.stale {
            self.validator_panel.state.notice = Some("validators-stale");
        }
        let received = task.receiver.try_recv();
        match received {
            Ok(report) => {
                let task = self
                    .validator_panel
                    .state
                    .task
                    .take()
                    .expect("pending validation");
                if task.stale
                    || report.revision != task.source.revision
                    || report.canonical_digest != task.source.canonical_digest
                {
                    self.validator_panel.state.notice = Some("validators-stale");
                } else {
                    self.validator_panel.state.report_source = Some(task.source);
                    self.validator_panel.state.notice = None;
                    self.validator_panel.report = Some(report);
                }
            }
            Err(TryRecvError::Empty) => {
                // Also polls a disconnected/panicked thread, even with the panel closed.
                context.request_repaint_after(Duration::from_millis(50));
            }
            Err(TryRecvError::Disconnected) => {
                self.validator_panel.state.task = None;
                self.validator_panel.state.notice = Some("validators-run-unavailable");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT as _, Queryable as _};

    fn check_sway_panel(catalog: LocaleCatalog, kind: &str, code: &str, expected: &[&str]) {
        let mut app = KetchupApp::with_catalog(catalog);
        app.apply_program_source(
            ketchup_model::document::RuleProgramSource {
                file_name: "frame.star".into(),
                variants: Default::default(),
                overrides: BTreeMap::new(),
                source: format!(
                    "floor(0)\n\
                     t=board('top',(2200,970,29),at=(0,0,731))\n\
                     l=board('left',(29,810,731),at=(61,80,0))\n\
                     r=board('right',(29,810,731),at=(2110,80,0))\n\
                     a=board('apron',(2020,29,170),at=(90,780,561))\n\
                     joint(l,t,kind='{kind}',name='lt')\njoint(r,t,kind='{kind}',name='rt')\n\
                     joint(l,a,kind='dowel',name='la')\njoint(r,a,kind='dowel',name='ra')\n"
                ),
            },
            true,
        )
        .unwrap();
        app.validator_panel.selection = BTreeSet::from(["lateral_sway"]);
        let run = app.catalog.text("validators-run");
        let mut harness = Harness::builder()
            .with_size(egui::vec2(1600.0, 1400.0))
            .build_state(
                |context, app: &mut KetchupApp| {
                    app.poll_validator_panel(context);
                    egui::CentralPanel::default()
                        .show(context, |ui| app.show_validator_content(ui));
                },
                app,
            );
        harness.get_by_label(&run).click();
        harness.step();
        while harness.state().validator_panel_pending() {
            harness.step();
        }
        harness.step();
        let report = harness.state().validator_report().unwrap();
        assert_eq!(report.state, "not_evaluated", "{report:?}");
        assert!(!report.complete);
        assert_eq!(report.findings.len(), 1, "{report:?}");
        assert_eq!(report.findings[0].code, code);
        assert_eq!(report.findings[0].severity, "warning");
        let catalog = &harness.state().catalog;
        assert!(
            harness
                .query_by_label_contains(&catalog.text("validators-state-passed"))
                .is_none()
        );
        assert!(harness.query_by_label_contains("vyhovuje").is_none());
        let warning = catalog.text("validator-lateral_sway-warning");
        assert!(
            harness
                .query_by_label_contains(&format!("{warning} {code}"))
                .is_some()
        );
        if warning != "Warning" {
            assert!(
                harness
                    .query_by_label_contains(&report.findings[0].detail)
                    .is_none()
            );
        }
        for text in expected {
            assert!(
                harness.query_by_label_contains(text).is_some(),
                "missing {text}: {report:?}"
            );
        }
    }

    #[test]
    fn lateral_sway_panel_warns_about_unconfirmed_fastening() {
        for (catalog, warning) in [
            (
                LocaleCatalog::slovak(),
                "Upevnenie hornej dosky k obom bočniciam nie je potvrdené",
            ),
            (
                LocaleCatalog::english(),
                "confirm fastenings between the top and both sides",
            ),
            (
                LocaleCatalog::hungarian(),
                "A felső lap rögzítése mindkét oldallaphoz nincs igazolva",
            ),
        ] {
            check_sway_panel(
                catalog,
                "rests",
                "physics.lateral_sway_unverified",
                &[warning],
            );
        }
    }

    #[test]
    fn lateral_sway_panel_shows_estimate_force_and_assumed_limit() {
        for (catalog, movement, limit) in [
            (
                LocaleCatalog::slovak(),
                "Odhadovaný bočný posun ±2,82 mm",
                "predpokladaný limit 1 mm",
            ),
            (
                LocaleCatalog::english(),
                "Estimated lateral movement ±2.82 mm",
                "assumed limit of 1 mm",
            ),
            (
                LocaleCatalog::hungarian(),
                "A becsült oldalirányú elmozdulás ±2,82 mm",
                "feltételezett 1 mm",
            ),
        ] {
            check_sway_panel(
                catalog,
                "dowel",
                "physics.lateral_sway_exceeded",
                &[movement, "±30 N", limit],
            );
        }
    }

    fn pending(app: &mut KetchupApp) -> (mpsc::Sender<ValidatorPanelReport>, ValidatorPanelReport) {
        let snapshot = app.document.current();
        let report = validator_report(&serde_json::json!({
            "revision": snapshot.revision_id(),
            "canonical_digest": snapshot.canonical_digest(),
            "state": "not_evaluated", "complete": false,
            "executed": ["collision"], "issue_count": 0,
            "not_evaluated": [{"validator": "collision", "reason": "worker_unavailable"}]
        }));
        let (sender, receiver) = mpsc::channel();
        app.validator_panel.state.task = Some(ValidatorPanelTask {
            source: ValidatorSnapshot::new(&snapshot),
            receiver,
            stale: false,
        });
        (sender, report)
    }

    #[test]
    fn pending_indicator_disables_duplicate_runs_without_desktop_input() {
        let mut app = KetchupApp::new();
        let (sender, report) = pending(&mut app);
        let context = egui::Context::default();
        assert!(!app.start_validator_panel(&context));
        app.run_validator_panel();
        assert!(app.validator_report().is_none());
        let run = app.catalog.text("validators-run");
        let pending_label = app.catalog.text("validators-pending");
        let mut harness = Harness::new_state(
            |context, app: &mut KetchupApp| {
                app.poll_validator_panel(context);
                egui::CentralPanel::default().show(context, |ui| app.show_validator_content(ui));
            },
            app,
        );
        harness.step();
        harness.step();
        assert!(harness.query_by_label(&pending_label).is_some());
        assert!(harness.get_by_label(&run).accesskit_node().is_disabled());
        sender.send(report).unwrap();
        harness.step();
        harness.step();
        assert!(!harness.state().validator_panel_pending());
        let report = harness.state().validator_report().unwrap();
        assert!(!report.complete);
        assert!(report.findings.is_empty());
        assert_eq!(report.not_evaluated[0].1, "worker_unavailable");
        assert!(
            harness
                .query_by_label(
                    &harness
                        .state()
                        .catalog
                        .text("validators-no-confirmed-findings")
                )
                .is_some()
        );
    }

    #[test]
    fn stale_snapshot_revision_digest_and_document_are_rejected() {
        for field in ["document", "revision", "digest"] {
            let mut app = KetchupApp::new();
            let (sender, report) = pending(&mut app);
            let source = &mut app.validator_panel.state.task.as_mut().unwrap().source;
            match field {
                "document" => source.document_id = DocumentId(source.document_id.0 + 1),
                "revision" => source.revision += 1,
                _ => source.canonical_digest.push_str("stale"),
            }
            app.poll_validator_panel(&egui::Context::default());
            assert!(app.validator_panel_pending());
            assert!(!app.start_validator_panel(&egui::Context::default()));
            sender.send(report).unwrap();
            app.poll_validator_panel(&egui::Context::default());
            assert!(!app.validator_panel_pending());
            assert!(app.validator_report().is_none());
            assert_eq!(app.validator_panel.state.notice, Some("validators-stale"));
        }
    }

    #[test]
    fn disconnected_validation_clears_pending_without_confirming_collisions() {
        let mut app = KetchupApp::new();
        let (sender, _) = pending(&mut app);
        drop(sender);
        app.poll_validator_panel(&egui::Context::default());
        assert!(!app.validator_panel_pending());
        assert!(app.validator_report().is_none());
        assert_eq!(
            app.validator_panel.state.notice,
            Some("validators-run-unavailable")
        );
    }

    #[test]
    fn completed_report_is_hidden_when_document_changes() {
        let mut app = KetchupApp::new();
        let (sender, report) = pending(&mut app);
        sender.send(report).unwrap();
        app.poll_validator_panel(&egui::Context::default());
        assert!(app.validator_report().is_some());
        app.validator_panel
            .state
            .report_source
            .as_mut()
            .unwrap()
            .revision += 1;
        assert!(app.validator_report().is_none());
        app.poll_validator_panel(&egui::Context::default());
        assert!(app.validator_panel.report.is_none());
        assert_eq!(app.validator_panel.state.notice, Some("validators-stale"));
    }
}
