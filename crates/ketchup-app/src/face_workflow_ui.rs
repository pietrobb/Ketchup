use super::*;
use ketchup_geometry::sketch::PrincipalPlane;

#[doc(hidden)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HeadlessFaceWorkflowFailure {
    FailedEvaluation,
    Ambiguous,
    Lost,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum FaceWorkflowDatum {
    Xy,
    Xz,
    Yz,
}

impl FaceWorkflowDatum {
    const ALL: [Option<Self>; 4] = [None, Some(Self::Xy), Some(Self::Xz), Some(Self::Yz)];

    const fn label_key(self) -> &'static str {
        match self {
            Self::Xy => "face-workflow-datum-xy",
            Self::Xz => "face-workflow-datum-xz",
            Self::Yz => "face-workflow-datum-yz",
        }
    }

    pub(super) const fn plane(self) -> PrincipalPlane {
        match self {
            Self::Xy => PrincipalPlane::Xy,
            Self::Xz => PrincipalPlane::Xz,
            Self::Yz => PrincipalPlane::Yz,
        }
    }
}

const fn datum_label_key(datum: Option<FaceWorkflowDatum>) -> &'static str {
    match datum {
        None => "face-workflow-datum-auto",
        Some(datum) => datum.label_key(),
    }
}

#[derive(Debug)]
pub(super) struct FaceWorkflowUiState {
    /// The plane pinned to draw in; without one it follows the face pointed at and the view.
    datum: Option<FaceWorkflowDatum>,
    snaps_enabled: bool,
    xray_preview: bool,
    alt_pick_through_held: bool,
    headless_failure: Option<HeadlessFaceWorkflowFailure>,
}

impl Default for FaceWorkflowUiState {
    fn default() -> Self {
        Self {
            datum: None,
            snaps_enabled: true,
            xray_preview: false,
            alt_pick_through_held: false,
            headless_failure: None,
        }
    }
}

impl FaceWorkflowUiState {
    pub(super) fn set_datum(&mut self, plane: Option<PrincipalPlane>) {
        self.datum = plane.map(|plane| match plane {
            PrincipalPlane::Xy => FaceWorkflowDatum::Xy,
            PrincipalPlane::Xz => FaceWorkflowDatum::Xz,
            PrincipalPlane::Yz => FaceWorkflowDatum::Yz,
        });
    }

    pub(super) const fn snaps_enabled(&self) -> bool {
        self.snaps_enabled
    }

    #[cfg(test)]
    pub(super) fn set_snaps_enabled(&mut self, enabled: bool) {
        self.snaps_enabled = enabled;
    }

    pub(super) const fn xray_preview(&self) -> bool {
        self.xray_preview
    }

    pub(super) fn set_xray_preview(&mut self, active: bool) {
        self.xray_preview = active;
    }

    pub(super) const fn alt_pick_through_held(&self) -> bool {
        self.alt_pick_through_held
    }

    pub(super) fn update_alt_pick_through(&mut self, held: bool) -> bool {
        let pressed = held && !self.alt_pick_through_held;
        self.alt_pick_through_held = held;
        pressed
    }

    pub(super) fn take_headless_failure(&mut self) -> Option<HeadlessFaceWorkflowFailure> {
        self.headless_failure.take()
    }
}

impl KetchupApp {
    pub(super) fn show_face_workflow_ui(&mut self, ui: &mut egui::Ui) {
        if !(self.uses_drawing_plane() || matches!(self.active_tool, ActiveTool::PushPull)) {
            return;
        }
        let title = self.catalog.text("face-workflow-title");
        let datum_label = self.catalog.text("face-workflow-datum");
        let snap_label = self.catalog.text("face-workflow-snaps");
        let target = self.hover_readout();
        let diagnostic = self.digest.clone();
        let xray = self.face_workflow.xray_preview;
        let overlap = self.hovered_overlap_choice();
        let mut datum = self.face_workflow.datum;
        let mut snaps_enabled = self.face_workflow.snaps_enabled;

        egui::CollapsingHeader::new(title)
            .id_salt("face-workflow")
            .default_open(false)
            .show(ui, |ui| {
                ui.label(datum_label);
                ui.horizontal(|ui| {
                    for choice in FaceWorkflowDatum::ALL {
                        let label = self.catalog.text(datum_label_key(choice));
                        ui.radio_value(&mut datum, choice, label);
                    }
                });
                ui.checkbox(&mut snaps_enabled, snap_label);
                ui.label(self.catalog.format(
                    "face-workflow-target",
                    &BTreeMap::from([("target", target)]),
                ));
                if xray {
                    let (index, count) = overlap.unwrap_or((0, 0));
                    ui.label(self.catalog.format(
                        "face-workflow-xray",
                        &BTreeMap::from([
                            ("index", (index + 1).to_string()),
                            ("count", count.to_string()),
                        ]),
                    ));
                } else {
                    ui.label(self.catalog.text("face-workflow-pick-through-hint"));
                }
                ui.label(self.catalog.format(
                    "face-workflow-diagnostic",
                    &BTreeMap::from([("message", diagnostic)]),
                ));
            });

        if datum != self.face_workflow.datum {
            self.in_turn(move |app| app.pin_drawing_plane(datum.map(FaceWorkflowDatum::plane)));
        }
        if snaps_enabled != self.face_workflow.snaps_enabled {
            self.face_workflow.snaps_enabled = snaps_enabled;
            self.hover.snap = None;
            self.digest = self.catalog.text(if snaps_enabled {
                "digest-face-workflow-snaps-on"
            } else {
                "digest-face-workflow-snaps-off"
            });
        }
    }

    /// The plane pinned to draw in, or the ground.
    #[must_use]
    pub fn face_workflow_datum(&self) -> PrincipalPlane {
        self.pinned_drawing_plane().unwrap_or(PrincipalPlane::Xy)
    }

    /// The plane pinned to draw in, if any.
    pub(super) fn pinned_drawing_plane(&self) -> Option<PrincipalPlane> {
        self.face_workflow.datum.map(FaceWorkflowDatum::plane)
    }

    pub(super) fn drawing_plane_label(&self) -> &'static str {
        datum_label_key(self.face_workflow.datum)
    }

    #[must_use]
    pub const fn face_workflow_snaps_enabled(&self) -> bool {
        self.face_workflow.snaps_enabled
    }

    #[must_use]
    pub const fn face_workflow_xray_active(&self) -> bool {
        self.face_workflow.xray_preview
    }

    #[must_use]
    pub fn face_workflow_target_feedback(&self) -> String {
        self.hover_readout()
    }

    #[doc(hidden)]
    pub fn arm_headless_face_workflow_failure(&mut self, failure: HeadlessFaceWorkflowFailure) {
        self.face_workflow.headless_failure = Some(failure);
    }

    #[doc(hidden)]
    pub fn seed_headless_face_workflow_last_valid_output(
        &mut self,
        exact_worker: &Path,
    ) -> Result<(), Rejection> {
        let snapshot = self.document.current();
        let graphs = ketchup_model::exact_product::terminal_body_exact_graphs(
            &snapshot,
            INITIAL_BOX_DEFINITION,
        )
        .map_err(|error| failed("exact.graphs", error))?;
        let mut worker = ExactWorkerSupervisor::spawn(exact_worker)
            .map_err(|error| failed("exact_worker.spawn", error))?;
        let package = graphs
            .values()
            .next()
            .ok_or_else(|| {
                Rejection::new("exact.no_body", RejectionPhase::Evaluation)
                    .reason("the initial box has no exact body")
            })
            .and_then(|graph| {
                worker
                    .evaluate_exact_brep_graph(graph)
                    .map_err(|error| failed("exact.evaluate", error))
            })
            .map(ExactBodyPackage::from)
            .map(Arc::new)?;
        if let Some(task) = self.exact.task.take() {
            task.cancelled.store(true, Ordering::Release);
        }
        self.exact.results = ExactResultRegistry::accept(&snapshot, [package])
            .map_err(|error| failed("exact.accept", error))?;
        self.exact.worker_attempted = true;
        self.exact.worker_path = None;
        self.exact.source = Some(ketchup_application::evaluation::exact_source(&snapshot));
        Ok(())
    }

    #[cfg(feature = "testing")]
    #[must_use]
    pub fn headless_face_workflow_exact_output_stamp(&self) -> u64 {
        self.exact.results.contents_stamp()
    }

    #[cfg(feature = "testing")]
    #[must_use]
    pub fn headless_face_workflow_exact_output_fingerprints(&self) -> Vec<String> {
        self.exact
            .results
            .values()
            .map(|package| package.result_key().result_fingerprint)
            .collect()
    }
}
