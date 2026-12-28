//! Exact worker connection, exact products and topology results, and solid tools.

use super::new_outline::ShapeRefusal;
use crate::length_input::{TypedOffset, parse_offset};
use crate::*;
use ketchup_application::evaluation::{EvaluationReport, EvidenceStatus, ExactEvaluationResult};

/// The one graphics API the app renders with: Direct3D 12 on Windows, Metal on macOS.
#[cfg(not(target_os = "macos"))]
const NATIVE_BACKEND: (eframe::wgpu::Backend, eframe::wgpu::Backends) =
    (eframe::wgpu::Backend::Dx12, eframe::wgpu::Backends::DX12);
#[cfg(target_os = "macos")]
const NATIVE_BACKEND: (eframe::wgpu::Backend, eframe::wgpu::Backends) =
    (eframe::wgpu::Backend::Metal, eframe::wgpu::Backends::METAL);

/// Set to `1` only by tests on machines without a graphics card (the GitHub Windows
/// runner): the window may then fall back to the software rasterizer (WARP).
const SOFTWARE_ADAPTER_FOR_TESTS: &str = "KETCHUP_TEST_SOFTWARE_ADAPTER";

/// Set to `1` only by tests that launch the real window on a desktop someone is using:
/// the window opens far off screen, without focus or a taskbar button. It is not
/// hidden, because a hidden window stops drawing frames and the app works in frames.
const OFFSCREEN_FOR_TESTS: &str = "KETCHUP_TEST_OFFSCREEN";

/// Prefer discrete hardware for normal startup; explicit diagnostics remain unique.
/// A software adapter is refused unless `allow_software`, and even then hardware wins.
fn select_native_adapter(
    candidates: impl IntoIterator<Item = (eframe::wgpu::AdapterInfo, bool)>,
    requirement: Option<&AdapterRequirement>,
    allow_software: bool,
) -> Result<usize, &'static str> {
    use eframe::wgpu::DeviceType;
    let mut selected = None;
    for (index, (info, surface_supported)) in candidates.into_iter().enumerate() {
        let refused_type = match info.device_type {
            DeviceType::Cpu => !allow_software,
            DeviceType::VirtualGpu => true,
            _ => false,
        };
        if !surface_supported
            || info.backend != NATIVE_BACKEND.0
            || refused_type
            || requirement.is_some_and(|r| r.name != info.name || r.device_type != info.device_type)
        {
            continue;
        }
        let rank = match info.device_type {
            DeviceType::DiscreteGpu => 0,
            DeviceType::IntegratedGpu => 1,
            DeviceType::Cpu => 3,
            _ => 2,
        };
        if requirement.is_some() && selected.is_some() {
            return Err("multiple physical graphics adapters matched the frozen requirement");
        }
        if selected.is_none_or(|(_, best)| rank < best) {
            selected = Some((index, rank));
        }
    }
    selected
        .map(|(index, _)| index)
        .ok_or("no physical graphics adapter matched the requested configuration")
}

impl KetchupApp {
    pub(crate) fn validate_exact_exchange_extension(
        path: &Path,
        format: &str,
        allowed_extensions: &[&str],
    ) -> Result<(), Rejection> {
        let extension = path
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default();
        if allowed_extensions
            .iter()
            .any(|allowed| extension.eq_ignore_ascii_case(allowed))
        {
            return Ok(());
        }
        let refusal = |code| {
            Rejection::new(code, RejectionPhase::Validation).target(path.display().to_string())
        };
        Err(match extension.to_ascii_lowercase().as_str() {
            "sldprt" | "sldasm" => refusal("exchange.native_format").reason(
                "native SolidWorks part and assembly files are unsupported; use an audited STEP or IGES exchange file",
            ),
            "x_t" | "x_b" => refusal("exchange.native_format").reason(
                "native Parasolid files are unsupported; use an audited STEP or IGES exchange file",
            ),
            _ => refusal("exchange.extension").reason(format!(
                "{format} requires an explicit .{} file; content sniffing and extension substitution are refused",
                allowed_extensions.join(" or .")
            )),
        })
    }

    pub(crate) fn exact_worker_executable(&mut self) -> Result<PathBuf, Rejection> {
        if !self.exact.worker_attempted {
            self.exact.worker_attempted = true;
            self.exact.worker_path = exact_worker_candidates()
                .into_iter()
                .find(|path| path.is_file());
        }
        self.exact
            .worker_path
            .clone()
            .ok_or_else(exact_worker_unavailable)
    }

    pub(crate) fn current_visible_exact_scene(
        &self,
        snapshot: &Snapshot,
    ) -> Result<Vec<(ExactBodyPackage, SceneOccurrence)>, ExportError> {
        let occurrences = snapshot
            .scene_query()
            .into_iter()
            .filter(|occurrence| match &self.live.client_parts {
                Some(chosen) => chosen.holds(occurrence),
                None => occurrence.visible,
            })
            .filter(|occurrence| {
                snapshot
                    .definition(occurrence.definition_id)
                    .is_some_and(|definition| {
                        definition.feature_ids().iter().any(|feature_id| {
                            snapshot
                                .feature(*feature_id)
                                .is_some_and(|feature| feature.kind().produces_body())
                        })
                    })
            })
            .collect::<Vec<_>>();
        if occurrences.is_empty() {
            return Err(ExportError::NothingToExport {
                subject: "visible body",
            });
        }
        if let Some(occurrence) = occurrences
            .iter()
            .find(|occurrence| definition_mesh_body(snapshot, occurrence.definition_id).is_some())
        {
            return Err(ExportError::OccurrenceNotExportable {
                occurrence: occurrence.instance_path.clone(),
                reason: "is a mesh body without verified exact geometry; exact-derived export is unavailable until explicit exact conversion",
            });
        }
        let mut scene = Vec::new();
        for occurrence in occurrences {
            let packages = self
                .exact
                .results
                .render_values(snapshot)
                .filter(|package| package.definition_id() == occurrence.definition_id)
                .collect::<Vec<_>>();
            if packages.is_empty() {
                return Err(ExportError::OccurrenceNotExportable {
                    occurrence: occurrence.instance_path.clone(),
                    reason: "has no current accepted exact result",
                });
            }
            scene.extend(
                packages
                    .into_iter()
                    .map(|package| ((**package).clone(), occurrence.clone())),
            );
        }
        Ok(scene)
    }

    #[must_use]
    pub fn native_options() -> eframe::NativeOptions {
        Self::native_options_for_adapter(None, Arc::new(Mutex::new(None)))
    }

    #[must_use]
    pub fn native_options_for_adapter(
        requirement: Option<AdapterRequirement>,
        selected_info: SelectedAdapterInfo,
    ) -> eframe::NativeOptions {
        let mut setup = eframe::egui_wgpu::WgpuSetupCreateNew::default();
        setup.instance_descriptor.backends = NATIVE_BACKEND.1;
        let allow_software =
            std::env::var_os(SOFTWARE_ADAPTER_FOR_TESTS).is_some_and(|value| value == "1");
        setup.native_adapter_selector = Some(Arc::new(move |adapters, surface| {
            let candidates = adapters.iter().map(|adapter| {
                (
                    adapter.get_info(),
                    surface.is_none_or(|surface| adapter.is_surface_supported(surface)),
                )
            });
            let index = select_native_adapter(candidates, requirement.as_ref(), allow_software)
                .map_err(str::to_owned)?;
            let selected = &adapters[index];
            let info = selected.get_info();
            *selected_info
                .lock()
                .map_err(|_poisoned: std::sync::PoisonError<_>| {
                    "selected-adapter evidence lock is unavailable".to_owned()
                })? = Some(info);
            Ok(selected.clone())
        }));

        let mut viewport = egui::ViewportBuilder::default()
            .with_inner_size([1_100.0, 720.0])
            .with_min_inner_size([1_100.0, 600.0])
            .with_icon(Self::window_icon());
        let offscreen = std::env::var_os(OFFSCREEN_FOR_TESTS).is_some_and(|value| value == "1");
        if offscreen {
            viewport = viewport
                .with_position([-10_000.0, -10_000.0])
                .with_active(false)
                .with_taskbar(false);
            // macOS pulls a window with a title bar back onto the screen; a borderless one stays put.
            #[cfg(target_os = "macos")]
            {
                viewport = viewport.with_decorations(false);
            }
        }
        eframe::NativeOptions {
            // On macOS: no Dock icon, no menu bar, and the test app never takes focus.
            #[cfg(target_os = "macos")]
            event_loop_builder: offscreen.then(|| -> eframe::EventLoopBuilderHook {
                Box::new(|builder| {
                    use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
                    builder
                        .with_activation_policy(ActivationPolicy::Accessory)
                        .with_activate_ignoring_other_apps(false)
                        .with_default_menu(false);
                })
            }),
            renderer: eframe::Renderer::Wgpu,
            wgpu_options: eframe::egui_wgpu::WgpuConfiguration {
                present_mode: eframe::wgpu::PresentMode::AutoNoVsync,
                wgpu_setup: setup.into(),
                ..Default::default()
            },
            viewport,
            ..Default::default()
        }
    }

    /// The application icon on the title bar and taskbar (from `scripts/make_app_icon.py`).
    #[must_use]
    pub fn window_icon() -> egui::IconData {
        const SIDE: u32 = 128;
        egui::IconData {
            rgba: include_bytes!("../../assets/ketchup-128.rgba").to_vec(),
            width: SIDE,
            height: SIDE,
        }
    }

    /// Carry the exact products of the previous revision over to `snapshot`.
    ///
    /// A viewport drag commits its revision in the same frame that paints it,
    /// so products still bound to the revision before it would leave that one
    /// frame with nothing to draw and nothing to pick. Rebinding here, before
    /// the frame reads them, keeps the frame whole. Nothing is loosened:
    /// carrying forward re-checks every product against `snapshot` and drops
    /// whatever it no longer carries the evidence for.
    pub(crate) fn rebind_exact_results(&mut self, snapshot: &Snapshot) {
        Self::archive_exact_registry(&self.exact.results, &mut self.exact.result_history);
        Self::archive_exact_registry(
            &self.exact.topology_results,
            &mut self.exact.topology_result_history,
        );
        // Include the redo branch as well as Undo/current. Branch replacement and
        // history truncation must release packages that can no longer be restored.
        let reachable: BTreeSet<_> = self
            .document
            .revision_history()
            .map(|revision| ketchup_application::evaluation::exact_source(revision.snapshot()))
            .collect();
        self.exact
            .result_history
            .retain(|source, _| reachable.contains(source));
        self.exact
            .topology_result_history
            .retain(|source, _| reachable.contains(source));
        let source = ketchup_application::evaluation::exact_source(snapshot);
        if let Some(saved) = self.exact.result_history.get(&source) {
            self.exact.results = saved.clone();
        }
        if let Some(saved) = self.exact.topology_result_history.get(&source) {
            self.exact.topology_results = saved.clone();
        }
        ketchup_application::evaluation::rebind_exact_results(
            snapshot,
            &mut self.exact.results,
            &mut self.exact.topology_results,
        );
    }

    pub(crate) fn archive_exact_registry(
        registry: &ExactResultRegistry,
        history: &mut BTreeMap<ExactSource, ExactResultRegistry>,
    ) {
        let mut packages = registry.values();
        let Some(first) = packages.next() else {
            return;
        };
        let key = first.result_key();
        let source = ExactSource::from_source(
            key.document_id,
            key.source_revision,
            key.source_digest.clone(),
        );
        if packages.all(|package| {
            let key = package.result_key();
            key.document_id == source.document_id()
                && key.source_revision == source.source_revision()
                && key.source_digest == source.source_digest()
        }) {
            history.insert(source, registry.clone());
        }
    }

    pub(crate) fn exact_results_for_snapshot(
        &self,
        snapshot: &Snapshot,
    ) -> Option<&ExactResultRegistry> {
        if !self.exact.results.is_empty() && self.exact.results.is_bound_to(snapshot) {
            return Some(&self.exact.results);
        }
        self.exact
            .result_history
            .get(&ketchup_application::evaluation::exact_source(snapshot))
    }

    pub(crate) fn topology_results_for_snapshot(
        &self,
        snapshot: &Snapshot,
    ) -> Option<&ExactResultRegistry> {
        if !self.exact.topology_results.is_empty()
            && self.exact.topology_results.is_bound_to(snapshot)
        {
            return Some(&self.exact.topology_results);
        }
        self.exact
            .topology_result_history
            .get(&ketchup_application::evaluation::exact_source(snapshot))
    }

    pub(crate) fn refresh_exact_products(&mut self, context: &egui::Context) {
        self.poll_live_preview(context);
        self.carry_box_face_selection_to_exact();
        let snapshot = self.document.current();
        let source = ketchup_application::evaluation::exact_source(&snapshot);
        if self
            .exact
            .source
            .as_ref()
            .is_some_and(|known| known != &source)
        {
            self.exact.source = None;
        }
        self.rebind_exact_results(&snapshot);
        if self
            .exact
            .task
            .as_ref()
            .is_some_and(|task| task.source != source)
        {
            self.exact.task.take();
        }
        if let Some(task) = self.exact.task.as_ref() {
            match task.poll() {
                Ok(result) => {
                    let task = self.exact.task.take().expect("completed task exists");
                    // Continue through the shared retry wake-up below.
                    self.publish_exact_evaluation(&task, result, &snapshot, &source);
                }
                Err(TryRecvError::Empty) => {
                    // Wake for the progress indicator of a long evaluation.
                    if let Some(started) = self.exact.task_started {
                        let shown_at = started + Duration::from_secs(1);
                        context.request_repaint_after(
                            shown_at.saturating_duration_since(Instant::now()).max(
                                Duration::from_secs_f32(context.input(|input| input.predicted_dt))
                                    + Duration::from_millis(250),
                            ),
                        );
                    }
                    return;
                }
                Err(TryRecvError::Disconnected) => {
                    self.exact.task.take();
                    self.exact.retry_at = Some(Instant::now() + Duration::from_secs(1));
                }
            }
        }
        if self.exact.source.as_ref() == Some(&source) {
            return;
        }
        if let Some(retry) = self.exact.retry_at {
            let remaining = retry.saturating_duration_since(Instant::now());
            if !remaining.is_zero() {
                context.request_repaint_after(remaining);
                return;
            }
        }
        if !self.exact.worker_attempted {
            self.exact.worker_attempted = true;
            self.exact.worker_path = exact_worker_candidates()
                .into_iter()
                .find(|path| path.is_file());
        }
        let repaint = context.clone();
        self.exact.task_started = Some(Instant::now());
        let task = ketchup_application::evaluation::start_exact_evaluation(
            snapshot,
            &self.file.container_data,
            &self.exact.results,
            &self.exact.topology_results,
            self.exact.worker_path.clone(),
            move || repaint.request_repaint(),
        );
        self.exact.producers_requested += task.requested_producers();
        self.exact.task = Some(task);
    }

    fn publish_exact_evaluation(
        &mut self,
        task: &ExactEvaluationTask,
        result: ExactEvaluationResult,
        snapshot: &Snapshot,
        source: &ExactSource,
    ) {
        let before = self.document.mutation_epoch();
        let published = match result {
            Ok(products) => self.complete_mutation_and_exact_results_with_work_recovery(
                |document, exact_results, topology_results| {
                    ketchup_application::evaluation::publish_exact_products(
                        document,
                        exact_results,
                        topology_results,
                        task,
                        products,
                    )
                },
            ),
            Err(error) => Err(WorkRecoveryMutationError::Mutation(error)),
        };
        match published {
            Ok(report) => {
                self.exact.published_epochs = Some((before, self.document.mutation_epoch()));
                self.rebuild_render_plan(snapshot);
                self.start_scene_part_snaps();
                self.carry_box_face_selection_to_exact();
                self.say_what_has_no_solid(snapshot, &report);
                self.exact.source = (!report.needs_retry()).then(|| source.clone());
                self.exact.retry_at = report
                    .needs_retry()
                    .then(|| Instant::now() + Duration::from_secs(1));
            }
            Err(error) => {
                ketchup_rejection::log!("exact evaluation rejected: {error}");
                self.exact.retry_at = Some(Instant::now() + Duration::from_secs(1));
            }
        }
    }

    /// Names the parts no solid can be built of, which are not in the view, once, and takes
    /// that back when none of them is left.
    fn say_what_has_no_solid(&mut self, snapshot: &Snapshot, report: &EvaluationReport) {
        let refused =
            report.definitions_with(|solid| matches!(solid, EvidenceStatus::Refused { .. }));
        let built = report.definitions_with(EvidenceStatus::is_evaluated);
        let (parts, named): (Vec<_>, BTreeSet<_>) = (snapshot.scene_query().into_iter())
            .filter(|part| part.visible && refused.contains(&part.definition_id))
            .filter(|part| !self.exact.refused.contains(&part.definition_id))
            .map(|part| (part.occurrence_name, part.definition_id))
            .unzip();
        // One the worker did not answer about is what it was before.
        (self.exact.refused).retain(|id| !built.contains(id) && snapshot.definition(*id).is_some());
        self.exact.refused.extend(refused);
        if !parts.is_empty() {
            self.digest = self.catalog.format(
                "digest-parts-without-solid",
                &BTreeMap::from([("parts", parts.join(", "))]),
            );
            self.exact.named_refused = Some((named, self.digest.clone()));
        }
        let shown = (snapshot.scene_query().into_iter())
            .filter(|part| part.visible && self.exact.refused.contains(&part.definition_id))
            .map(|part| part.definition_id)
            .collect::<BTreeSet<_>>();
        let gone = (self.exact.named_refused).take_if(|(named, _)| named.is_disjoint(&shown));
        if gone.is_some_and(|(_, said)| said == self.digest) {
            self.digest.clear();
        }
    }

    /// From now on exact geometry is evaluated by `executable`: an evaluation
    /// the first frames started with the discovered worker is cancelled, or it
    /// would still publish a body, and the next frame evaluates again.
    #[cfg(feature = "testing")]
    pub fn headless_force_exact_worker_path(&mut self, executable: impl AsRef<Path>) {
        if let Some(task) = self.exact.task.take() {
            task.cancelled.store(true, Ordering::Release);
            self.exact.source = None;
            self.exact.retry_at = None;
        }
        self.exact.worker_path = Some(executable.as_ref().to_owned());
        self.exact.worker_attempted = true;
    }

    /// From now on no exact worker is there: what is shown is what is installed, and edits are
    /// made unchecked.
    #[cfg(feature = "testing")]
    pub fn headless_forget_exact_worker(&mut self) {
        self.headless_force_exact_worker_path("");
        self.exact.worker_path = None;
    }

    #[cfg(feature = "testing")]
    pub fn headless_install_exact_package(&mut self, package: ExactBodyPackage) -> bool {
        if let Some(task) = self.exact.task.take() {
            task.cancelled.store(true, Ordering::Release);
        }
        let snapshot = self.document.current();
        let source = ketchup_application::evaluation::exact_source(&snapshot);
        let package = Arc::new(package);
        let mut exact_results = ExactResultRegistry::default();
        let mut topology_results = ExactResultRegistry::default();
        let inserted = exact_results
            .insert_current(&snapshot, Arc::clone(&package))
            .is_ok()
            && (package.topological_references().is_empty()
                || topology_results.insert_current(&snapshot, package).is_ok());
        if inserted {
            self.exact.results = exact_results;
            self.exact.topology_results = topology_results;
            self.exact.source = Some(source);
            self.exact.retry_at = None;
        }
        inserted
    }

    pub fn connect_exact_worker(
        &mut self,
        executable: impl AsRef<Path>,
    ) -> Result<(), std::io::Error> {
        let executable = executable.as_ref();
        if !executable.is_file() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!(
                    "exact worker executable {} was not found",
                    executable.display()
                ),
            ));
        }
        if let Some(task) = self.exact.task.take() {
            task.cancelled.store(true, Ordering::Release);
        }
        self.exact.worker_path = Some(executable.to_owned());
        self.exact.worker_attempted = true;
        self.exact.results.clear();
        self.exact.topology_results.clear();
        self.exact.result_history.clear();
        self.exact.topology_result_history.clear();
        self.exact.source = None;
        self.exact.retry_at = None;
        Ok(())
    }

    pub(crate) fn visible_exact_packages<'a>(
        &'a self,
        snapshot: &'a Snapshot,
    ) -> Vec<&'a Arc<ExactBodyPackage>> {
        let visible_definitions = snapshot
            .scene_query()
            .into_iter()
            .filter(|occurrence| occurrence.visible)
            .map(|occurrence| occurrence.definition_id)
            .collect::<BTreeSet<_>>();
        self.exact
            .results
            .render_values(snapshot)
            .filter(|package| visible_definitions.contains(&package.definition_id()))
            .collect()
    }

    /// Finished and total bodies while exact geometry has been computing for
    /// over a second; quick edits do not flash an indicator.
    #[must_use]
    pub fn exact_geometry_progress(&self) -> Option<(usize, usize)> {
        if self.exact.task_started?.elapsed() < Duration::from_secs(1) {
            return None;
        }
        let progress = self.exact.task.as_ref()?.progress();
        (progress.completed_producers < progress.total_producers)
            .then_some((progress.completed_producers, progress.total_producers))
    }

    /// Whether exact geometry is still being computed, so a test waits for the
    /// scene to settle instead of guessing how long the worker takes.
    #[cfg(feature = "testing")]
    #[must_use]
    pub fn exact_evaluation_running(&self) -> bool {
        self.exact.task.is_some()
    }

    #[must_use]
    pub fn exact_render_body_count(&self) -> usize {
        let snapshot = self.document.current();
        self.visible_exact_packages(&snapshot).len()
    }

    #[doc(hidden)]
    #[must_use]
    pub fn exact_current_producer_ids(&self) -> Vec<FeatureId> {
        let snapshot = self.document.current();
        self.visible_exact_packages(&snapshot)
            .into_iter()
            .map(|package| package.producer_feature_id())
            .collect()
    }

    #[must_use]
    pub fn exact_render_bounds(&self) -> Vec<[[f64; 3]; 2]> {
        let snapshot = self.document.current();
        self.visible_exact_packages(&snapshot)
            .into_iter()
            .map(|package| package.bounds_mm())
            .collect()
    }

    /// How many triangles the current exact render products actually carry.
    ///
    /// An exact body with no triangles is invisible and unpickable, which is
    /// indistinguishable from a failed import, so tests assert on this.
    #[must_use]
    pub fn exact_render_triangle_count(&self) -> usize {
        let snapshot = self.document.current();
        self.visible_exact_packages(&snapshot)
            .into_iter()
            .map(|package| package.triangles().len())
            .sum()
    }

    /// Visible exact bodies and their stable references, as the status bar
    /// shows them; recounted only when the document or exact results change.
    pub(crate) fn exact_status_counts(&self) -> (usize, usize) {
        let snapshot = self.document.current();
        let key = (
            snapshot.document_id(),
            snapshot.revision_id(),
            self.exact.results.contents_stamp(),
        );
        if let Some((cached, bodies, refs)) = self.exact.status_counts.get()
            && cached == key
        {
            return (bodies, refs);
        }
        let packages = self.visible_exact_packages(&snapshot);
        let bodies = packages.len();
        let refs = packages
            .iter()
            .map(|package| package.references().len())
            .sum();
        self.exact.status_counts.set(Some((key, bodies, refs)));
        (bodies, refs)
    }

    #[must_use]
    pub fn exact_stable_reference_count(&self) -> usize {
        let snapshot = self.document.current();
        self.visible_exact_packages(&snapshot)
            .into_iter()
            .map(|package| package.references().len())
            .sum()
    }

    /// Every exact part of `snapshot` for picking. It is kept until the
    /// snapshot or its exact results change, with each part's triangles
    /// indexed off the UI thread, so the picks of every zoom step or orbit
    /// start do not test every triangle of a large imported model.
    pub(crate) fn exact_projection(&self, snapshot: &Snapshot) -> ExactInteractionProjection {
        let results = self
            .exact_results_for_snapshot(snapshot)
            .unwrap_or(&self.exact.results);
        let key = (
            snapshot.document_id(),
            snapshot.revision_id(),
            snapshot.canonical_digest(),
            results.contents_stamp(),
        );
        let mut cache = self.hover.exact_projection_cache.borrow_mut();
        if let Some((cached_key, projection)) = cache.as_ref()
            && *cached_key == key
        {
            return projection.clone();
        }
        let projection = ExactInteractionProjection::from_snapshot(snapshot, results)
            .with_triangle_index(&self.hover.triangle_indices);
        *cache = Some((key, projection.clone()));
        projection
    }

    #[must_use]
    pub fn exact_pick_durable(&self, ray: Ray) -> Option<AssemblySelectionTarget> {
        let snapshot = self.document.current();
        self.exact_projection(&snapshot)
            .exact_pick(ray)
            .map(|hit| hit.target)
    }

    #[must_use]
    pub fn latest_topology_shell_parameters(
        &self,
    ) -> Option<(FeatureId, TopologicalElementRef, f64)> {
        let (feature, references, thickness) = self.latest_topology_shell_set_parameters()?;
        Some((feature, references.into_iter().next()?, thickness))
    }

    #[must_use]
    pub fn latest_topology_shell_set_parameters(
        &self,
    ) -> Option<(FeatureId, Vec<TopologicalElementRef>, f64)> {
        self.document
            .current()
            .features()
            .filter_map(|feature| {
                let FeatureKind::Shell {
                    removed_faces,
                    thickness,
                    ..
                } = feature.kind()
                else {
                    return None;
                };
                Some((
                    feature.id(),
                    removed_faces
                        .iter()
                        .filter_map(FaceRef::topological)
                        .cloned()
                        .collect(),
                    thickness.millimetres(),
                ))
            })
            .last()
    }

    #[must_use]
    pub fn latest_topology_edge_finish_parameters(
        &self,
    ) -> Option<(FeatureId, TopologicalElementRef, EdgeFinishKind, f64)> {
        let (feature, references, kind, amount) =
            self.latest_topology_edge_finish_set_parameters()?;
        Some((feature, references.into_iter().next()?, kind, amount))
    }

    #[must_use]
    pub fn latest_topology_edge_finish_set_parameters(
        &self,
    ) -> Option<(FeatureId, Vec<TopologicalElementRef>, EdgeFinishKind, f64)> {
        self.document
            .current()
            .features()
            .filter_map(|feature| {
                let FeatureKind::EdgeFinish {
                    edges,
                    kind,
                    amount,
                    ..
                } = feature.kind()
                else {
                    return None;
                };
                Some((
                    feature.id(),
                    edges
                        .iter()
                        .filter_map(EdgeRef::topological)
                        .cloned()
                        .collect(),
                    *kind,
                    amount.millimetres(),
                ))
            })
            .last()
    }

    pub(crate) fn active_solid_tool_operation(&self) -> Option<BooleanOperation> {
        match self.active_tool {
            ActiveTool::SolidSubtract | ActiveTool::SolidTrim => Some(BooleanOperation::Cut),
            ActiveTool::SolidUnion => Some(BooleanOperation::Union),
            ActiveTool::SolidIntersect => Some(BooleanOperation::Intersect),
            ActiveTool::SolidSplit => Some(BooleanOperation::Split),
            _ => None,
        }
    }

    pub(crate) fn solid_tool_candidate(
        &self,
        selection: &SelectionId,
    ) -> Option<(RenderBox, FeatureId)> {
        if !selection.instance_path.is_root()
            || !self.occurrence_in_active_context(&selection.instance_path)
        {
            return None;
        }
        let item = self
            .active_boxes()
            .into_iter()
            .find(|item| item.instance_path == selection.instance_path)?;
        let snapshot = self.document.current();
        let body_feature_id = exact_solid_tool_feature_id(&snapshot, selection.definition_id)?;
        let occurrence = snapshot.occurrence(selection.instance_path.root_occurrence())?;
        snapshot
            .world_transform_for_occurrence(occurrence.id())?
            .rigid_inverse()?;
        let feature = snapshot.feature(body_feature_id)?;
        if !matches!(
            feature.kind(),
            FeatureKind::Pad(PadSpec {
                profile: PadProfile::Feature(_),
                extent: FeatureExtent::Blind(_),
                operation: PadOperation::NewBody,
                ..
            }) | FeatureKind::ImportedExactBody(_)
        ) && self
            .exact
            .results
            .get_render(&snapshot, selection.definition_id)
            .is_none()
        {
            return None;
        }
        if occurrence.definition_id() != selection.definition_id
            || feature.definition_id() != selection.definition_id
        {
            return None;
        }
        Some((item, body_feature_id))
    }

    pub(crate) fn solid_tool_source_plan(
        &self,
        target_selection: SelectionId,
        tool_selection: SelectionId,
        keep_tool: bool,
    ) -> Option<SolidToolSourcePlan> {
        let operation = self.active_solid_tool_operation()?;
        let keep_tool = operation == BooleanOperation::Split || keep_tool;
        if target_selection.instance_path == tool_selection.instance_path {
            return None;
        }
        let (target_box, target_feature_id) = self.solid_tool_candidate(&target_selection)?;
        let (tool_box, tool_feature_id) = self.solid_tool_candidate(&tool_selection)?;
        let snapshot = self.document.current();
        let target = snapshot.occurrence(target_selection.instance_path.root_occurrence())?;
        let tool = snapshot.occurrence(tool_selection.instance_path.root_occurrence())?;
        let result_definition_id = DefinitionId(
            snapshot
                .definitions()
                .map(|definition| definition.id().0)
                .max()
                .unwrap_or(0)
                .checked_add(1)?,
        );
        let first_feature_value = snapshot
            .features()
            .map(|feature| feature.id().0)
            .max()
            .unwrap_or(0)
            .checked_add(1)?;
        let result_feature_count = snapshot
            .solid_tool_result_feature_count(target_feature_id, tool_feature_id)
            .ok()?;
        let result_feature_ids = (0..result_feature_count)
            .map(|offset| {
                u64::try_from(offset)
                    .ok()
                    .and_then(|offset| first_feature_value.checked_add(offset))
                    .map(FeatureId)
            })
            .collect::<Option<Vec<_>>>()?;
        Some(SolidToolSourcePlan {
            source_document_id: snapshot.document_id(),
            source_revision: snapshot.revision_id(),
            source_digest: snapshot.canonical_digest(),
            source_primary: self.selection.primary.clone(),
            source_groups: self.selection.groups.clone(),
            edit_context: self.selection.edit_context.clone(),
            operation,
            keep_tool,
            target_selection,
            target_name: target.name().to_owned(),
            target_transform: target.transform(),
            target_parent: target.parent(),
            target_tags: target.tags().clone(),
            target_visible: target.visible(),
            target_box,
            target_feature_id,
            tool_selection,
            tool_name: tool.name().to_owned(),
            tool_transform: tool.transform(),
            tool_parent: tool.parent(),
            tool_tags: tool.tags().clone(),
            tool_visible: tool.visible(),
            tool_box,
            tool_feature_id,
            result_definition_id,
            result_feature_ids,
        })
    }

    pub(crate) fn solid_tool_preview_plan(
        &self,
        source: &SolidToolSourcePlan,
    ) -> Option<SolidToolPreviewPlan> {
        let current = self.solid_tool_source_plan(
            source.target_selection.clone(),
            source.tool_selection.clone(),
            source.keep_tool,
        )?;
        if !source.same_canonical_identity(&current) {
            return None;
        }
        let operation_label = self
            .catalog
            .text(match (source.operation, source.keep_tool) {
                (BooleanOperation::Cut, true) => "solid-tool-trim",
                (BooleanOperation::Cut, false) => "solid-tool-subtract",
                (BooleanOperation::Union, _) => "solid-tool-union",
                (BooleanOperation::Intersect, _) => "solid-tool-intersect",
                (BooleanOperation::Split, _) => "solid-tool-split",
            });
        let command = CanonicalCommand::ApplySolidTool(SolidToolPlan {
            operation: source.operation,
            target_occurrence_id: source.target_selection.instance_path.root_occurrence(),
            target_feature_id: source.target_feature_id,
            tool_occurrence_id: source.tool_selection.instance_path.root_occurrence(),
            tool_feature_id: source.tool_feature_id,
            result_definition_id: source.result_definition_id,
            result_feature_ids: source.result_feature_ids.clone(),
            result_definition_name: self.catalog.format(
                "solid-tool-result-definition",
                &BTreeMap::from([("operation", operation_label.clone())]),
            ),
            result_feature_name: self.catalog.format(
                "solid-tool-result-feature",
                &BTreeMap::from([("operation", operation_label)]),
            ),
            keep_tool: source.keep_tool,
        });
        let batch = CommandBatch::new(vec![command.clone()]);
        self.document.validate_batch(&batch).ok()?;

        let mut preview_box = source.target_box.clone();
        preview_box.definition_id = source.result_definition_id;
        if source.result_feature_ids.len() == 5 && source.target_box.extrusion_feature_id.is_some()
        {
            preview_box.profile_feature_id = source.result_feature_ids[0];
            preview_box.extrusion_feature_id = Some(source.result_feature_ids[1]);
        } else {
            preview_box.profile_feature_id = *source.result_feature_ids.last()?;
            preview_box.extrusion_feature_id = None;
        }
        let common = common_box(&source.target_box, &source.tool_box);
        match source.operation {
            BooleanOperation::Union => {
                let ends = [&source.target_box, &source.tool_box]
                    .map(|item| [item.origin_mm, item.origin_mm + item.size_mm]);
                let [minimum, maximum] = bounds_of(ends.into_iter().flatten())?;
                (preview_box.origin_mm, preview_box.size_mm) = (minimum, maximum - minimum);
            }
            BooleanOperation::Intersect => (preview_box.origin_mm, preview_box.size_mm) = common?,
            BooleanOperation::Cut | BooleanOperation::Split => {
                common?;
            }
        }
        let tool_occurrence_id = source.tool_selection.instance_path.root_occurrence();
        Some(SolidToolPreviewPlan {
            source: source.clone(),
            command,
            preview_box,
            hidden_occurrences: (!source.keep_tool)
                .then_some(tool_occurrence_id)
                .into_iter()
                .collect(),
            selection_after: SelectionId {
                definition_id: source.result_definition_id,
                instance_path: source.target_selection.instance_path.clone(),
                element: ElementId::Face {
                    axis: Axis::Z,
                    side: Side::Maximum,
                },
            },
            committed_digest_key: match (source.operation, source.keep_tool) {
                (BooleanOperation::Cut, false) => "digest-solid-subtract-committed",
                (BooleanOperation::Cut, true) => "digest-solid-trim-committed",
                (BooleanOperation::Union, false) => "digest-solid-union-committed",
                (BooleanOperation::Union, true) => "digest-solid-union-kept-committed",
                (BooleanOperation::Intersect, false) => "digest-solid-intersect-committed",
                (BooleanOperation::Intersect, true) => "digest-solid-intersect-kept-committed",
                (BooleanOperation::Split, _) => "digest-solid-split-committed",
            },
        })
    }

    pub(crate) fn prepare_solid_tool_preview(
        &mut self,
        tool_selection: SelectionId,
        keep_tool: bool,
    ) -> bool {
        let Some(target_selection) = self.solid_tools.target.clone() else {
            return false;
        };
        if target_selection.instance_path == tool_selection.instance_path {
            self.digest = self.catalog.text("digest-solid-tool-distinct");
            return false;
        }
        let Some(source) = self.solid_tool_source_plan(target_selection, tool_selection, keep_tool)
        else {
            self.digest = self.catalog.text("digest-solid-tool-invalid");
            return false;
        };
        if source.operation != BooleanOperation::Union
            && common_box(&source.target_box, &source.tool_box).is_none()
        {
            self.digest = self.catalog.text("digest-solid-tool-removes-nothing");
            return false;
        }
        let Some(plan) = self.solid_tool_preview_plan(&source) else {
            self.digest = self.catalog.text("digest-solid-tool-invalid");
            return false;
        };
        let operation_label = self
            .catalog
            .text(match (source.operation, source.keep_tool) {
                (BooleanOperation::Cut, true) => "solid-tool-trim",
                (BooleanOperation::Cut, false) => "solid-tool-subtract",
                (BooleanOperation::Union, _) => "solid-tool-union",
                (BooleanOperation::Intersect, _) => "solid-tool-intersect",
                (BooleanOperation::Split, _) => "solid-tool-split",
            });
        let batch = CommandBatch::new(vec![plan.command.clone()]);
        let target_path = source.target_selection.instance_path.clone();
        self.tool_preview.open(OccurrenceOperationPreview {
            source_revision: source.source_revision,
            command_digest: batch.digest(),
            batch,
            boxes: BTreeMap::from([(target_path, plan.preview_box.clone())]),
            hidden_occurrences: plan.hidden_occurrences.clone(),
            selection_after: Some(plan.selection_after.clone()),
            committed_digest_key: plan.committed_digest_key,
            canonical_plan: None,
            solid_tool_plan: Some(plan),
        });
        self.status_key = "status-solid-tool-preview";
        self.digest = self.catalog.format(
            "digest-solid-tool-live",
            &BTreeMap::from([
                ("operation", operation_label),
                (
                    "tool",
                    self.catalog.text(if source.keep_tool {
                        "solid-tool-keep-enabled"
                    } else {
                        "solid-tool-keep-disabled"
                    }),
                ),
            ]),
        );
        true
    }

    pub(crate) fn complete_mutation_and_exact_results_with_work_recovery<T, E>(
        &mut self,
        mutate: impl FnOnce(
            &mut DocumentStore,
            &mut ExactResultRegistry,
            &mut ExactResultRegistry,
        ) -> Result<T, E>,
    ) -> Result<T, WorkRecoveryMutationError<E>> {
        let mut exact_results = self.exact.results.clone();
        let mut topology_results = self.exact.topology_results.clone();
        self.complete_mutation_with_publication(
            super::work_recovery_activity::Checkpoint::WithEdit,
            move |document| {
                let value = mutate(document, &mut exact_results, &mut topology_results)?;
                Ok((value, (exact_results, topology_results)))
            },
            |app, (exact_results, topology_results)| {
                app.exact.results = exact_results;
                app.exact.topology_results = topology_results;
            },
        )
    }

    /// The length typed for the shape in progress, or `None` with the refusal
    /// named when it is not a length greater than zero.
    fn typed_sketch_length_mm(&mut self) -> Option<f64> {
        let length_mm = parse_distance_mm(&self.value_box.input, self.window.decimal)
            .filter(|length_mm| *length_mm > limits::MIN_LENGTH_MM);
        if length_mm.is_none() {
            self.digest = self.catalog.text("digest-sketch-invalid-length");
        }
        length_mm
    }

    /// Where the typed value puts the next point from `from`: a distance the way the
    /// pointer shows, an offset or a length at an angle in the plane drawn in, or an
    /// offset in space. `None` with the refusal named.
    fn typed_next_point(&mut self, from: Vec3) -> Option<Vec3> {
        let next = match parse_offset(&self.value_box.input, self.window.decimal) {
            Some(TypedOffset::Distance(distance_mm)) if distance_mm > limits::MIN_LENGTH_MM => {
                let shown = (self.gesture.sketch.cursor)
                    .map(|cursor| cursor - from)
                    .filter(|way| length(*way) > limits::MIN_LENGTH_MM)
                    .unwrap_or_else(|| match self.gesture.sketch.axis_lock {
                        Some(axis) => axis_direction(axis),
                        None => self.drawing_world_delta(from, Vec3::new(1.0, 0.0, 0.0)) - from,
                    });
                from + shown * (distance_mm / length(shown))
            }
            Some(TypedOffset::InPlane([x, y])) => {
                self.drawing_world_delta(from, Vec3::new(x, y, 0.0))
            }
            // A drawing is flat.
            Some(TypedOffset::InSpace([x, y, z]))
                if z == 0.0 || self.gesture.underlay_draw.is_none() =>
            {
                from + Vec3::new(x, y, z)
            }
            Some(TypedOffset::InSpace(_) | TypedOffset::Distance(_)) | None => {
                self.digest = self.catalog.text("digest-offset-invalid");
                return None;
            }
        };
        if length(next - from) <= limits::MIN_LENGTH_MM {
            self.refuse_shape(ShapeRefusal::TooSmall);
            return None;
        }
        Some(next)
    }

    pub(crate) fn complete_exact_line(&mut self) -> bool {
        let Some(start) = self.gesture.sketch.start else {
            return false;
        };
        let Some(end) = self.typed_next_point(start) else {
            return false;
        };
        self.complete_line_sketch(start, end)
    }

    pub(crate) fn complete_exact_circle(&mut self) -> bool {
        let Some(center) = self.gesture.sketch.start else {
            return false;
        };
        let Some(radius_mm) = self.typed_sketch_length_mm() else {
            return false;
        };
        let direction = self
            .gesture
            .sketch
            .cursor
            .map(|cursor| cursor - center)
            .unwrap_or(Vec3::new(1.0, 0.0, 0.0));
        self.complete_circle(center, radius_mm, direction)
    }

    pub(crate) fn complete_exact_polygon(&mut self) -> bool {
        let Some(center) = self.gesture.sketch.start else {
            return false;
        };
        let Some(radius_mm) = self.typed_sketch_length_mm() else {
            return false;
        };
        let direction = self
            .gesture
            .sketch
            .cursor
            .map_or(Vec3::new(1.0, 0.0, 0.0), |cursor| cursor - center);
        self.complete_polygon(center, radius_mm, direction)
    }

    /// The typed value is the first half-axis until its end is placed, then
    /// the second one.
    pub(crate) fn complete_exact_ellipse(&mut self) -> bool {
        let Some(center) = self.gesture.sketch.start else {
            return false;
        };
        let Some(radius_mm) = self.typed_sketch_length_mm() else {
            return false;
        };
        let Some(major_end) = self.gesture.sketch.end else {
            let direction = self
                .gesture
                .sketch
                .cursor
                .map(|cursor| self.drawing_local_delta(center, cursor))
                .filter(|direction| length(*direction) > limits::MIN_LENGTH_MM)
                .unwrap_or(Vec3::new(1.0, 0.0, 0.0));
            let unit = direction * (1.0 / length(direction));
            self.place_sketch_point(self.drawing_world_delta(center, unit * radius_mm));
            return true;
        };
        let major = self.drawing_local_delta(center, major_end);
        self.complete_ellipse(center, length(major), radius_mm, major.y.atan2(major.x))
    }

    /// The typed distance places the next spline point that far from the last
    /// one, toward the pointer.
    pub(crate) fn complete_exact_spline(&mut self) -> bool {
        let Some(&last) = self.gesture.sketch.chain_points.last() else {
            return false;
        };
        let Some(next) = self.typed_flat_point(last) else {
            return false;
        };
        self.add_spline_point(next)
    }

    /// The typed distance, offset or length and angle places the end of the arc.
    fn typed_end_of_arc(&mut self, start: Vec3) -> bool {
        let Some(end) = self.typed_flat_point(start) else {
            return false;
        };
        self.place_sketch_point(end);
        true
    }

    /// [`Self::typed_next_point`] of a shape that lies in the plane it is drawn in: a point
    /// off it would be laid into it.
    fn typed_flat_point(&mut self, from: Vec3) -> Option<Vec3> {
        let next = self.typed_next_point(from)?;
        if self.drawing_local_delta(from, next).z.abs() > limits::MIN_LENGTH_MM {
            self.refuse_shape(ShapeRefusal::NotFlat);
            return None;
        }
        Some(next)
    }

    pub(crate) fn complete_exact_arc(&mut self) -> bool {
        let Some(start) = self.gesture.sketch.start else {
            return false;
        };
        let Some(end) = self.gesture.sketch.end else {
            return self.typed_end_of_arc(start);
        };
        // A negative bulge bows the arc to the other side of the pointer.
        let Some(bulge_mm) = parse_distance_mm(&self.value_box.input, self.window.decimal)
            .filter(|value| value.abs() > limits::MIN_LENGTH_MM)
        else {
            self.digest = self.catalog.text("digest-sketch-invalid-length");
            return false;
        };
        let chord = end - start;
        let local_chord = self.drawing_local_delta(start, end);
        let chord_length = length(local_chord);
        if chord_length <= limits::MIN_LENGTH_MM {
            return self.refuse_shape(ShapeRefusal::TooSmall);
        }
        let midpoint = (start + end) * 0.5;
        let normal = self.drawing_world_delta(
            Vec3::ZERO,
            Vec3::new(
                -local_chord.y / chord_length,
                local_chord.x / chord_length,
                0.0,
            ),
        );
        let cursor_side = self.gesture.sketch.cursor.map_or(1.0, |cursor| {
            if self.drawing_bulge(start, end, cursor) < 0.0 {
                -1.0
            } else {
                1.0
            }
        });
        self.complete_arc_sketch(
            midpoint - chord * 0.5,
            end,
            midpoint + normal * bulge_mm * cursor_side,
        )
    }

    pub(crate) fn complete_exact_rectangle(&mut self) -> bool {
        let Some(start) = self.gesture.sketch.start else {
            return false;
        };
        let Some([width, depth]) =
            parse_rectangle_dimensions(&self.value_box.input, self.window.decimal)
        else {
            self.digest = self.catalog.text("digest-rectangle-invalid-size");
            return false;
        };
        let frame = self.drawing_frame(Some(start));
        let frame_x = Vec3::new(frame.x_axis[0], frame.x_axis[1], frame.x_axis[2]);
        let frame_y = Vec3::new(frame.y_axis[0], frame.y_axis[1], frame.y_axis[2]);
        let cursor = self
            .gesture
            .sketch
            .cursor
            .unwrap_or(start + frame_x + frame_y);
        let x_direction = if dot(cursor - start, frame_x) < 0.0 {
            -1.0
        } else {
            1.0
        };
        let y_direction = if dot(cursor - start, frame_y) < 0.0 {
            -1.0
        } else {
            1.0
        };
        self.complete_rectangle_sketch(
            start,
            start + frame_x * width * x_direction + frame_y * depth * y_direction,
        )
    }
}

/// Origin and size of what two boxes share, which is nothing when they only touch.
fn common_box(a: &RenderBox, b: &RenderBox) -> Option<(Vec3, Vec3)> {
    let [a, b] = [a, b].map(|item| {
        let end = item.origin_mm + item.size_mm;
        [item.origin_mm, end].map(|point| [point.x, point.y, point.z])
    });
    let low: [f64; 3] = std::array::from_fn(|axis| a[0][axis].max(b[0][axis]));
    let high: [f64; 3] = std::array::from_fn(|axis| a[1][axis].min(b[1][axis]));
    let size = Vec3::from(high) - Vec3::from(low);
    (size.x.min(size.y).min(size.z) > 0.0).then_some((low.into(), size))
}

/// The one refusal for a missing exact worker executable.
pub(crate) fn exact_worker_unavailable() -> Rejection {
    Rejection::new("exact_worker.unavailable", RejectionPhase::Io)
        .reason("exact worker is unavailable")
        .fix_hint("Install or rebuild ketchup-exact-worker next to the application.")
}

#[cfg(test)]
mod adapter_tests {
    use super::*;
    use eframe::wgpu::{AdapterInfo, DeviceType};

    fn adapter(name: &str, device_type: DeviceType) -> (AdapterInfo, bool) {
        (
            AdapterInfo {
                name: name.into(),
                vendor: 0,
                device: 0,
                device_type,
                driver: String::new(),
                driver_info: String::new(),
                backend: NATIVE_BACKEND.0,
            },
            true,
        )
    }

    #[test]
    fn normal_start_selects_preferred_hardware_for_zero_one_and_two_gpus() {
        assert!(select_native_adapter([], None, false).is_err());
        let integrated = adapter("integrated", DeviceType::IntegratedGpu);
        let discrete = adapter("discrete", DeviceType::DiscreteGpu);
        assert_eq!(
            select_native_adapter([integrated.clone()], None, false),
            Ok(0)
        );
        assert_eq!(
            select_native_adapter([integrated.clone(), discrete.clone()], None, false),
            Ok(1)
        );
        assert_eq!(
            select_native_adapter([discrete.clone(), integrated], None, false),
            Ok(0)
        );
        let mut unsupported = discrete;
        unsupported.1 = false;
        assert!(
            select_native_adapter([unsupported, adapter("cpu", DeviceType::Cpu)], None, false)
                .is_err()
        );
    }

    #[test]
    fn software_adapter_only_when_tests_allow_it_and_never_over_hardware() {
        let cpu = adapter("warp", DeviceType::Cpu);
        let virtual_gpu = adapter("virtual", DeviceType::VirtualGpu);
        assert!(select_native_adapter([cpu.clone()], None, false).is_err());
        assert_eq!(select_native_adapter([cpu.clone()], None, true), Ok(0));
        assert_eq!(
            select_native_adapter(
                [
                    cpu.clone(),
                    adapter("integrated", DeviceType::IntegratedGpu)
                ],
                None,
                true
            ),
            Ok(1)
        );
        assert!(select_native_adapter([virtual_gpu], None, true).is_err());
    }

    #[test]
    fn diagnostic_selection_still_requires_one_exact_match() {
        let gpu = adapter("requested", DeviceType::IntegratedGpu);
        let requirement = AdapterRequirement {
            name: "requested".into(),
            device_type: DeviceType::IntegratedGpu,
        };
        assert_eq!(
            select_native_adapter(
                [gpu.clone(), adapter("other", DeviceType::DiscreteGpu)],
                Some(&requirement),
                false
            ),
            Ok(0)
        );
        assert!(select_native_adapter([gpu.clone(), gpu], Some(&requirement), false).is_err());
        assert!(select_native_adapter([], Some(&requirement), false).is_err());
    }
}
