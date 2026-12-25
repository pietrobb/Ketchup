//! Construction of the application, the per-frame entry point `ui`, theme, top bar, menu bar, status bar and About window.

use super::tool_gesture::TypedMove;
use crate::*;

impl KetchupApp {
    #[must_use]
    pub fn new() -> Self {
        Self::with_catalog(LocaleCatalog::english())
    }

    #[must_use]
    pub fn with_catalog(catalog: LocaleCatalog) -> Self {
        Self::with_catalog_and_initial_box(catalog, true)
    }

    pub(crate) fn with_catalog_and_initial_box(
        catalog: LocaleCatalog,
        include_initial_box: bool,
    ) -> Self {
        catalog
            .validate_complete_against(&LocaleCatalog::english())
            .expect("the active locale must match the complete English key set");
        let mut confirmation_key = [0; 32];
        getrandom::fill(&mut confirmation_key)
            .expect("the operating system must provide confirmation-key entropy");
        let confirmation_surface = TrustedConfirmationSurface::new(confirmation_key, 1)
            .expect("the built-in non-zero confirmation policy is valid");
        let mut document = DocumentStore::new();
        document
            .configure_human_confirmation_policy(confirmation_surface.verifying_key(), 1)
            .expect("a fresh document accepts the application confirmation policy");
        if include_initial_box {
            let box_name = catalog.format(
                "model-default-box",
                &BTreeMap::from([("number", "1".to_owned())]),
            );
            let occurrence_name = catalog.format(
                "model-default-occurrence",
                &BTreeMap::from([("name", box_name.clone())]),
            );
            document
                .apply_batch(&create_box_batch(
                    DefinitionId(1),
                    [FeatureId(1), FeatureId(2)],
                    OccurrenceId(1),
                    [
                        &box_name,
                        &catalog.text("model-default-profile"),
                        &catalog.text("model-default-extrusion"),
                        &occurrence_name,
                    ],
                    Vec3::ZERO,
                    Vec3::new(BOX_WIDTH_MM, BOX_DEPTH_MM, 20.0),
                ))
                .expect("the built-in initial document is valid");
            document.discard_history_before_current();
        }
        let saved_digest = document.history_digest();
        let digest = catalog.text("status-ready");
        Self {
            document,
            live: app_state::LiveState {
                bridge: None,
                consent_broker: None,
                consent_attached: false,
                launch_attached: false,
                client_name: None,
                previous_client: None,
                write_log: Default::default(),
                client_export: None,
                client_overwrite: false,
                replace_asks: Default::default(),
                plugin_consents: Vec::new(),
                plugin_menu: live_bridge::plugin_menu::PluginMenu::new(),
                variants: Default::default(),
                edits: Default::default(),
                harnesses: None,
                harness_rows: crate::app::connect_ai::read_harness_rows,
                harness_work: None,
                chosen_window_error: None,
                stale_clients: crate::app::stale_ai_clients::StaleClientCheck::Off,
            },
            close_guard: close_guard::CloseGuard::default(),
            file: app_state::FileState {
                activity: Default::default(),
                container_data: ketchup_model::persistence::ContainerData::default(),
                review_candidate: None,
                migration_review_plan: None,
                recovery_open: None,
                path: None,
                identity: None,
                work_recovery_identity: None,
                work_recovery_lock: None,
                work_recovery_off: false,
                pending_work_recovery_cleanup: None,
                work_recovery_digest: None,
                saved_digest,
                generation: 0,
            },
            confirmation_surface,
            side_effect_receipts: Vec::new(),
            language: language::UiLanguage::ALL
                .into_iter()
                .find(|language| language.catalog() == catalog),
            program_detach_notice: None,
            program_detach_warned: false,
            catalog,
            assembly_editor: assembly_ui::AssemblyEditorState::default(),
            body_editor: body_ui::BodyEditorState::default(),
            face_workflow: face_workflow_ui::FaceWorkflowUiState::default(),
            feature_history: feature_history_ui::FeatureHistoryUiState::default(),
            push_pull: app_state::PushPullState {
                distance_input: String::new(),
                face_offset_evaluation: None,
                face_offset_preview_due: None,
                smart_proposal: None,
                smart_planning: None,
                last: None,
                repeats_mm: None,
                pressed: None,
                preview_check: std::cell::RefCell::new(None),
            },
            program_evaluations: Default::default(),
            value_input_awaits_program: None,
            solid_tools: app_state::SolidToolInputs {
                target: None,
                revolve: None,
                loft_input_sections: None,
                pocket_editor_feature: None,
                pocket_depth_input: String::new(),
                pocket_depth_source: String::new(),
                area_click_awaits_regions: None,
                hatch_clicks_await_regions: Vec::new(),
                drawing_edit_awaits_regions: None,
            },
            helix_tool: helix_ui::HelixUiState::default(),
            parameter: app_state::ParameterEditor {
                editor_node: None,
                expression_input: String::new(),
                canonical_source: String::new(),
                provenance: None,
                last_recomputed_nodes: BTreeSet::new(),
            },
            validator_panel: app_state::ValidatorPanel {
                selection: ASSISTANT_VALIDATOR_IDS.into_iter().collect(),
                report: None,
                state: validator_ui::ValidatorPanelState::default(),
            },
            status_key: "status-ready",
            window: app_state::WindowSettings {
                theme: ThemeKind::default(),
                background_brightness: [0; 4],
                ortho: false,
                lineweights: true,
                thin_black_edges: false,
                dimension: super::dimension_style::DimensionSettings::default(),
                decimal: crate::length_input::DecimalSeparator::Point,
                remember_language: false,
                panes: app_state::Panes {
                    outliner_visible: true,
                    tags_visible: true,
                    dimensions_visible: true,
                    manual_cad_tools_visible: false,
                    shortcuts_open: false,
                    about_open: false,
                    dock_collapsed: false,
                },
                dock_tab: None,
                recent: recent_files::RecentFiles::default(),
                written_drawings: None,
                btlx: app_state::BtlxSettings::default(),
                btlx_settings: None,
                btlx_saving: Default::default(),
                display_settings: None,
                display_saving: Default::default(),
                styles: Default::default(),
            },
            camera: app_state::CameraState {
                projection_mode: ProjectionMode::Parallel,
                distance_mm: 420.0 / 2.8,
                yaw: -0.65,
                pitch: -0.5,
                target_z: 10.0,
                zoom: 2.8,
                pan: Vec2::ZERO,
                previous_view: None,
                drag_active: false,
                orbit_anchor: None,
                wheel_active: false,
                viewport_rect: None,
                zoom_fit_pending: false,
                zoom_fit_pending_quiet: false,
            },
            view: ViewSettings::default(),
            selection: SelectionState::default(),
            selection_mass: RefCell::default(),
            picked_space: None,
            space_fields: Default::default(),
            picked_dimension: None,
            dimension_fields: Default::default(),
            picked_joint: None,
            joint_fields: Default::default(),
            picked_annotation: None,
            hover: app_state::HoverState {
                target: None,
                object: None,
                drawn_profile: None,
                pick: None,
                snap: None,
                overlap_index: 0,
                alt_choice: false,
                kept_tie: false,
                pointer: None,
                flat_face: RefCell::default(),
                projection_cache: RefCell::new(None),
                reach: RefCell::default(),
                selected_parts: RefCell::default(),
                copy_source: RefCell::default(),
                answered_parts_only: std::cell::Cell::new(false),
                background_snap_triangles: scene_snapping::BACKGROUND_SNAP_TRIANGLES,
                snap_parts: scene_snapping::SnapPartStore::default(),
                exact_projection_cache: RefCell::new(None),
                mesh_projection_cache: RefCell::new(None),
                mesh_share: Default::default(),
                mesh_indexing: Default::default(),
                triangle_indices:
                    ketchup_interaction::exact_projection::TriangleIndexStore::background(),
                presses: [None, None],
                press_points: [None, None],
                underlay_object: None,
                layer_row: None,
            },
            active_tool: ActiveTool::Select,
            dock: app_state::Dock::default(),
            command_search: app_state::CommandSearch::default(),
            takeoff: app_state::TakeoffState::default(),
            drawings: app_state::DrawingsState::default(),
            viewer_prep: app_state::ViewerPrepState::default(),
            saved_views_ui: Default::default(),
            section: None,
            digest,
            classification: app_state::ClassificationInputs {
                dimension_name_input: String::new(),
                category_name_input: String::new(),
                selected_dimension: None,
            },
            transform_tool: app_state::TransformToolState {
                session: None,
                input: TransformInputInterpreter::default(),
                correction: None,
                drawing_copy: None,
            },
            value_box: app_state::ValueBox {
                input: String::new(),
                focus: false,
            },
            clipboard: app_state::Clipboard::default(),
            modal: None,
            tool_preview: None,
            gesture: Gesture::default(),
            mesh_conversion_state: mesh_conversion_ui::MeshConversionUiState::default(),
            // A unit test never shows a native dialog on the desktop: one it
            // did not script is declined (review 2026-11-08 SEC-240).
            #[cfg(not(test))]
            dialogs: Box::new(NativeFileDialogs::default()),
            #[cfg(test)]
            dialogs: Box::new(crate::dialogs::ScriptedFileDialogs::new()),
            reviews: app_state::ReviewWorkflows {
                cam_reviews: CamReviewWorkflow::new(None),
                cam_export_dialog: None,
                fea_review_dialog: None,
                thermal_review_dialog: None,
                pdm_review_dialog: None,
                pdm_job: None,
                #[cfg(feature = "testing")]
                pdm_gate: None,
            },
            exact: app_state::ExactState {
                worker_path: None,
                worker_attempted: false,
                confirmation_wait: exact_candidate::CONFIRMATION_WAIT,
                confirming: None,
                confirmed_answer: None,
                confirmed_plan: None,
                waiting: Default::default(),
                task: None,
                task_started: None,
                producers_requested: 0,
                mutation_readiness: MutationReadiness::Ready,
                results: ExactResultRegistry::default(),
                topology_results: ExactResultRegistry::default(),
                result_history: BTreeMap::new(),
                topology_result_history: BTreeMap::new(),
                source: None,
                retry_at: None,
                status_counts: std::cell::Cell::new(None),
                topology_by_definition: std::cell::RefCell::new(None),
                clicked_box_face: None,
                published_epochs: None,
            },
            render: app_state::RenderState {
                cache: DerivedRenderCache::for_viewport(),
                plan: None,
                plan_awaits_program: false,
                moved_plan: None,
                overlay_edge_cache: RefCell::new(BTreeMap::new()),
                projected_overlay_edges: RefCell::default(),
                occurrence_overlays: RefCell::default(),
                mesh_overlays: RefCell::default(),
                underlays: BTreeMap::new(),
                underlay_snaps: RefCell::new(BTreeMap::new()),
                underlay_extents: RefCell::new(BTreeMap::new()),
                underlay_lines: RefCell::new(BTreeMap::new()),
                underlay_decoded: RefCell::new(BTreeMap::new()),
                underlay_object_trees: RefCell::new(BTreeMap::new()),
                underlay_rasters: BTreeMap::new(),
                underlay_frame: Vec::new(),
                wgpu_target_format: None,
                wgpu_device: None,
                wgpu_queue: None,
            },
        }
    }

    pub(super) fn startup_window(catalog: LocaleCatalog) -> Self {
        let mut app = Self::with_catalog_and_initial_box(catalog, false);
        app.camera.projection_mode = ProjectionMode::Perspective;
        app
    }

    #[must_use]
    pub fn from_creation_context(context: &eframe::CreationContext<'_>) -> Self {
        let mut app = Self::startup_window(language::UiLanguage::at_startup().catalog());
        app.window.remember_language = true;
        #[cfg(windows)]
        {
            app.window.recent = recent_files::RecentFiles::from_store(Box::new(
                recent_files::RegistryRecentFiles::user_settings(),
            ));
        }
        #[cfg(not(windows))]
        if let Some(settings) = recent_files::user_settings::SettingsFile::of_user() {
            app.window.recent = recent_files::RecentFiles::from_store(Box::new(settings));
        }
        app.window.written_drawings = crate::app::written_drawings::of_user();
        if let Some(file) = crate::app::btlx_settings::of_user() {
            app.keep_btlx_settings_in(file);
        }
        if let Some(file) = crate::app::display_settings::of_user() {
            app.keep_display_settings_in(file);
        }
        if let Some(file) = crate::app::style_library::of_user() {
            app.keep_style_library_in(file);
        }
        app.window.decimal = crate::length_input::DecimalSeparator::at_startup();
        app.live.stale_clients = crate::app::stale_ai_clients::StaleClientCheck::Due;
        app.dialogs = Box::new(NativeFileDialogs::with_parent(
            DialogParentWindow::from_creation_context(context),
        ));
        if let Some(render_state) = context.wgpu_render_state.as_ref() {
            let mut renderer = render_state.renderer.write();
            let resources = &mut renderer.callback_resources;
            // 24 MiB a frame: a 2.6M-triangle scan (~440 MB) appears within
            // seconds of frames that each stay short, instead of one frozen frame.
            resources.insert(
                GpuInstancedRenderer::new(
                    &render_state.device,
                    &render_state.queue,
                    render_state.target_format,
                )
                .with_frame_upload_budget(24 << 20, context.egui_ctx.clone()),
            );
            // The same for an orthophoto: 256 MB of an 8 192² one took a 112 ms frame.
            resources.insert(
                crate::renderer::underlay::GpuUnderlayRenderer::new(
                    &render_state.device,
                    render_state.target_format,
                )
                .with_frame_upload_budget(24 << 20, context.egui_ctx.clone()),
            );
            app.render.wgpu_target_format = Some(render_state.target_format);
            app.render.wgpu_device = Some(render_state.device.clone());
            app.render.wgpu_queue = Some(render_state.queue.clone());
        }
        app
    }

    /// Answer file dialogs from `dialogs` instead of the operating system.
    #[must_use]
    pub fn with_dialogs(mut self, dialogs: Box<dyn FileDialogs>) -> Self {
        self.dialogs = dialogs;
        self
    }

    /// Keep File > Open Recent in `store` instead of in memory.
    #[must_use]
    pub fn with_recent_files(mut self, store: Box<dyn recent_files::RecentFilesStore>) -> Self {
        self.window.recent = recent_files::RecentFiles::from_store(store);
        self
    }

    /// Keep the drawing files each saved document wrote in the file at `path`.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn with_written_drawings(mut self, path: &Path) -> Self {
        self.window.written_drawings = Some(recent_files::user_settings::SettingsFile::at(
            path.to_path_buf(),
        ));
        self
    }

    /// The documents File > Open Recent offers, newest first.
    #[must_use]
    pub fn recent_files(&self) -> &[PathBuf] {
        self.window.recent.files()
    }

    pub(crate) fn choose_open_path(&mut self) -> Option<PathBuf> {
        let filter_label = self.catalog.text("file-filter-ketchup");
        self.dialogs.pick_open_path(&filter_label)
    }

    pub(crate) fn current_visible_mesh_scene(
        &self,
        snapshot: &Snapshot,
    ) -> Result<Vec<CurrentVisibleMesh>, ExportError> {
        self.current_mesh_scene(snapshot, false)
    }

    pub(crate) fn current_mesh_scene(
        &self,
        snapshot: &Snapshot,
        include_hidden: bool,
    ) -> Result<Vec<CurrentVisibleMesh>, ExportError> {
        Self::mesh_scene(snapshot, &self.exact.results, include_hidden)
    }

    pub(super) fn mesh_scene(
        snapshot: &Snapshot,
        results: &ExactResultRegistry,
        include_hidden: bool,
    ) -> Result<Vec<CurrentVisibleMesh>, ExportError> {
        let occurrences = snapshot
            .scene_query()
            .into_iter()
            .filter(|occurrence| include_hidden || occurrence.visible)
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
                subject: if include_hidden {
                    "body"
                } else {
                    "visible body"
                },
            });
        }

        // Resolved once: per occurrence this rescanned every result of the
        // document, which froze large models (1 854 parts) for minutes.
        let mut packages = BTreeMap::new();
        for package in results.render_values(snapshot) {
            packages
                .entry((package.definition_id(), package.producer_feature_id()))
                .or_insert(package);
        }
        let mut terminals_by_definition = BTreeMap::new();
        let mut scene = Vec::new();
        for occurrence in occurrences {
            let terminals = match terminals_by_definition.entry(occurrence.definition_id) {
                std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
                std::collections::btree_map::Entry::Vacant(entry) => entry.insert(
                    exact_body_terminal_features(snapshot, occurrence.definition_id)
                        .map_err(ExportError::failed)?,
                ),
            };
            if terminals.is_empty() {
                return Err(ExportError::OccurrenceNotExportable {
                    occurrence: occurrence.instance_path.clone(),
                    reason: "has no unambiguous terminal body",
                });
            }
            for producer_feature_id in terminals.values() {
                let feature = snapshot.feature(*producer_feature_id).ok_or_else(|| {
                    ExportError::OccurrenceNotExportable {
                        occurrence: occurrence.instance_path.clone(),
                        reason: "has a missing terminal body feature",
                    }
                })?;
                let source = if let FeatureKind::MeshBody(mesh) = feature.kind() {
                    CurrentVisibleMeshSource::Canonical {
                        definition_id: occurrence.definition_id,
                        producer_feature_id: *producer_feature_id,
                        mesh: Box::new(mesh.clone()),
                    }
                } else {
                    let package = packages
                        .get(&(occurrence.definition_id, *producer_feature_id))
                        .ok_or_else(|| ExportError::OccurrenceNotExportable {
                            occurrence: occurrence.instance_path.clone(),
                            reason: "has no current accepted exact result for a terminal body feature",
                        })?;
                    CurrentVisibleMeshSource::Exact(Arc::clone(package))
                };
                scene.push(CurrentVisibleMesh {
                    source,
                    occurrence: occurrence.clone(),
                });
            }
        }
        Ok(scene)
    }

    /// Whether the active document carries unsaved changes.
    #[must_use]
    pub fn has_review_candidate(&self) -> bool {
        self.file.review_candidate.is_some()
    }

    /// The cached feature edges of `definition_id`, rebuilt only when
    /// `identity` changes.
    ///
    /// Deriving them costs seconds on an imported mesh, so recomputing them
    /// every frame freezes the viewport while a body is hovered or selected.
    pub(crate) fn overlay_feature_edges<G: Copy + Ord>(
        &self,
        definition_id: DefinitionId,
        identity: &str,
        build: impl FnOnce() -> (Vec<[f32; 3]>, Vec<[u32; 3]>, Vec<Option<G>>),
    ) -> Arc<Vec<([u32; 2], Vec<u32>)>> {
        let mut cache = self.render.overlay_edge_cache.borrow_mut();
        if let Some(cached) = cache.get(&definition_id)
            && cached.identity == identity
        {
            return Arc::clone(&cached.edges);
        }
        let (positions, triangles, face_groups) = build();
        let edges = Arc::new(renderer::feature_edge_triangles(
            &positions,
            &triangles,
            &face_groups,
        ));
        cache.insert(
            definition_id,
            OverlayEdges {
                identity: identity.to_owned(),
                mesh: None,
                edges: Arc::clone(&edges),
            },
        );
        edges
    }

    #[must_use]
    pub fn feature_count(&self) -> usize {
        self.document.current().features().count()
    }

    #[must_use]
    pub fn mesh_body_count(&self) -> usize {
        self.document
            .current()
            .features()
            .filter(|feature| matches!(feature.kind(), FeatureKind::MeshBody(_)))
            .count()
    }

    /// How deep the shell is inside group or component edit contexts.
    #[must_use]
    pub fn edit_context_depth(&self) -> usize {
        self.selection.edit_context.len()
    }

    pub(crate) fn active_scene_query(&self) -> Vec<SceneOccurrence> {
        self.active_scene_query_for_snapshot(&self.document.current())
    }

    pub(crate) fn active_scene_query_for_snapshot(
        &self,
        snapshot: &Snapshot,
    ) -> Vec<SceneOccurrence> {
        self.active_scene_from(snapshot, None)
    }

    /// [`Self::active_scene_query_for_snapshot`] reusing `scene`, the whole
    /// `snapshot.scene_query()` a caller already has, outside an edit context.
    pub(crate) fn active_scene_from(
        &self,
        snapshot: &Snapshot,
        scene: Option<&[SceneOccurrence]>,
    ) -> Vec<SceneOccurrence> {
        let Some(context) = self.selection.edit_context.last() else {
            let visible_root = |occurrence: &SceneOccurrence| {
                occurrence.visible && occurrence.instance_path.is_root()
            };
            return match scene {
                Some(scene) => scene.iter().filter(|o| visible_root(o)).cloned().collect(),
                None => snapshot
                    .scene_query()
                    .into_iter()
                    .filter(visible_root)
                    .collect(),
            };
        };
        let context = match context {
            EditContext::Group(group_id) => SceneQueryContext::Group(*group_id),
            EditContext::Definition {
                definition_id,
                instance_path,
            } => SceneQueryContext::Definition {
                definition_id: *definition_id,
                instance_path: instance_path.clone(),
            },
        };
        snapshot
            .bind_scene_query(context)
            .and_then(|query| snapshot.scene_query_in(&query))
            .unwrap_or_default()
    }

    pub(crate) fn correction_session_is_current(&self, session: &CorrectionSession) -> bool {
        let current = self.document.current();
        session.revision == current.revision_id()
            && session.canonical_digest == current.canonical_digest()
            && self.correction_selection_is_current(&session.selection)
    }

    pub(crate) fn exit_edit_context(&mut self) -> bool {
        if self.selection.edit_context.is_empty() {
            return false;
        }
        self.cancel_transform_session();
        self.end_transform_correction();
        self.selection.edit_context.pop();
        self.invalidate_pending_import_reviews();
        self.selection.clear();
        self.digest = self.catalog.text("digest-exited-edit-context");
        true
    }

    pub(crate) fn ephemeral_edit_active(&self) -> bool {
        self.clipboard.pending.is_some()
            || self.has_preview()
            || self.gesture_holds_undo()
            || self.has_drawn_shape_preview()
            || self.has_occurrence_operation_preview()
            || self.solid_tools.target.is_some()
    }

    /// Whether the About window is on screen.
    #[must_use]
    pub const fn about_visible(&self) -> bool {
        self.window.panes.about_open
    }

    #[must_use]
    pub const fn manual_cad_tools_visible(&self) -> bool {
        self.window.panes.manual_cad_tools_visible
    }

    pub fn set_manual_cad_tools_visible(&mut self, visible: bool) {
        self.window.panes.manual_cad_tools_visible = visible;
    }

    #[must_use]
    pub const fn ui_language(&self) -> Option<language::UiLanguage> {
        self.language
    }

    /// Switch the whole interface to `language` at once; the window started
    /// by the user also remembers it for the next start.
    pub fn set_ui_language(&mut self, language: language::UiLanguage) {
        self.catalog = language.catalog();
        self.language = Some(language);
        self.digest = self.catalog.text("digest-language-changed");
        if self.window.remember_language
            && let Err(error) = language::save_choice(language)
        {
            self.digest = self.catalog.format(
                "digest-language-not-remembered",
                &BTreeMap::from([("error", error.to_string())]),
            );
        }
    }

    /// Restore ordinary material and tonal face painting without changing independent overlays.
    pub fn restore_shaded(&mut self) {
        self.view.set(ViewFlag::Wireframe, false);
        self.view.set(ViewFlag::Monochrome, false);
        self.view.set(ViewFlag::HiddenLine, false);
        self.digest = self.catalog.text("digest-shaded-restored");
    }

    pub(crate) fn clear_ephemeral_edit_state(&mut self) {
        self.clear_push_pull_preview();
        self.tool_preview = None;
        self.solid_tools.target = None;
        self.solid_tools.revolve = None;
        self.clear_helix_preview();
        self.gesture.drag.close::<PushPullDrag>();
        self.gesture.drag.close::<PushPullAnchor>();
        self.reset_transform_interaction();
        self.gesture.drag.close::<ZoomWindowDrag>();
        self.gesture.drag.close::<SelectionWindowDrag>();
        self.gesture
            .drag
            .close::<super::underlay_grips::UnderlayGripDrag>();
        self.clear_clicked_points();
        self.gesture.underlay_text = None;
        self.gesture.underlay_elevation_datum = None;
        self.gesture.underlay_quick_points = None;
        self.gesture.mirror = None;
        self.gesture.planar_offset_mm = None;
    }

    pub(crate) fn value_label_key(&self) -> &'static str {
        match self.active_tool {
            ActiveTool::Line => "value-label-distance",
            ActiveTool::Rectangle => "value-label-width-depth",
            ActiveTool::Circle => "value-label-radius",
            ActiveTool::Polygon if self.gesture.sketch.start.is_none() => "value-label-sides",
            ActiveTool::Polygon => "value-label-radius",
            ActiveTool::Ellipse if self.gesture.sketch.end.is_none() => "value-label-radius",
            ActiveTool::Ellipse => "value-label-second-radius",
            ActiveTool::Spline => "value-label-distance",
            ActiveTool::Arc => "value-label-bulge",
            ActiveTool::Revolve => "value-label-angle",
            ActiveTool::Shell => "value-label-thickness",
            ActiveTool::Fillet | ActiveTool::Chamfer => "value-label-radius-distance",
            ActiveTool::Rotate | ActiveTool::Draft => "value-label-angle",
            ActiveTool::Mirror => "value-label-mirror-offset",
            ActiveTool::Hole => "value-label-hole",
            ActiveTool::Scale => "value-label-scale-factor",
            ActiveTool::PushPull | ActiveTool::Move | ActiveTool::Measure => "value-label-distance",
            ActiveTool::Select
                if (self.gesture.drag)
                    .get::<super::underlay_grips::UnderlayGripDrag>()
                    .is_some() =>
            {
                "value-label-distance"
            }
            _ if self.places_dimension_line() => "value-label-distance",
            _ => "value-label-dimensions",
        }
    }

    /// The unit of the value box: that of what [`Self::value_label_key`] names.
    pub(crate) fn value_unit(&self) -> String {
        self.catalog.text(match self.value_label_key() {
            "value-label-angle" => "unit-degree",
            "value-label-scale-factor" => "unit-factor",
            // A count.
            "value-label-sides" => return String::new(),
            _ => "unit-mm",
        })
    }

    /// What a typed length expression comes to, shown above the value box
    /// ("600+2*18" â†’ "= 636 mm"). Angles, counts and factors get none.
    pub(crate) fn value_box_length_preview(&self) -> Option<String> {
        if self.value_box_refuses_comma() {
            return Some(self.catalog.text("value-comma-not-decimal"));
        }
        if self.active_tool == ActiveTool::Move {
            return self.move_preview();
        }
        // How far a grip has gone, live, until a distance is typed (Peťo #16414 bod 5).
        if self.value_box.input.trim().is_empty()
            && let Some(travel) = self.underlay_grip_travel_mm()
        {
            return Some(self.catalog.format(
                "value-length-preview",
                &BTreeMap::from([("value", self.preview_number(travel))]),
            ));
        }
        if self.active_tool == ActiveTool::Rectangle {
            return self.rectangle_preview();
        }
        if self.value_box_separates_one_length() {
            return Some(self.catalog.text("value-x-separates"));
        }
        if let Some(offset) = self.offset_preview() {
            return Some(offset);
        }
        let value = self
            .value_box_takes_one_length()
            .then(|| {
                crate::length_input::length_preview_mm(&self.value_box.input, self.window.decimal)
            })
            .flatten()?;
        Some(self.catalog.format(
            "value-length-preview",
            &BTreeMap::from([("value", self.preview_number(value))]),
        ))
    }

    /// A number of a value preview, written the way the user types numbers:
    /// with the system's decimal separator (#2691). Values stay apart by
    /// `; `, so a decimal comma never reads as a separator.
    fn preview_number(&self, value: f64) -> String {
        self.user_decimal(format_height(value))
    }

    /// A number written with a point, as the user writes numbers: with the
    /// system's decimal separator, so what the window shows reads like
    /// what they type.
    pub(crate) fn user_decimal(&self, number: String) -> String {
        match self.window.decimal {
            crate::length_input::DecimalSeparator::Comma => number.replace('.', ","),
            crate::length_input::DecimalSeparator::Point => number,
        }
    }

    /// Whether the value box takes one length (Move and Rectangle take more).
    fn value_box_takes_one_length(&self) -> bool {
        !matches!(self.active_tool, ActiveTool::Move | ActiveTool::Rectangle)
            && matches!(
                self.value_label_key(),
                "value-label-distance"
                    | "value-label-radius"
                    | "value-label-second-radius"
                    | "value-label-bulge"
                    | "value-label-thickness"
                    | "value-label-radius-distance"
                    | "value-label-mirror-offset"
            )
    }

    /// `3×200` typed where one length is taken: `x` separates values, so
    /// the field refuses it and says that `*` multiplies (review 2026-10-19
    /// P3-G, refused before without a word on why).
    pub(crate) fn value_box_separates_one_length(&self) -> bool {
        let input = &self.value_box.input;
        self.value_box_takes_one_length()
            && input.contains(['x', 'X', '×'])
            && crate::length_input::read_values(input, self.window.decimal)
                .is_ok_and(|values| values.len() > 1)
    }

    /// A comma typed where the decimal separator is a point: every field
    /// refuses it and says to separate values with `;` (`80;60`).
    pub(crate) fn value_box_refuses_comma(&self) -> bool {
        crate::length_input::read_values(&self.value_box.input, self.window.decimal)
            == Err(crate::length_input::Refusal::Comma)
    }

    /// The Move field's preview, read by the same `typed_move` the move is:
    /// how far and which way along a pinned axis ("= 80,6 mm (+Z)" on a comma
    /// system), a vector ("= 2; 5; 0 mm") typed or where a distance goes the way the pointer
    /// points, a distance with no way yet when it is an expression or a
    /// conversion, a copy array count never.
    fn move_preview(&self) -> Option<String> {
        let input = self.value_box.input.trim();
        if super::tool_gesture::is_copy_array(input) {
            return None;
        }
        let value = match self.typed_move()? {
            TypedMove::AlongAxis {
                axis,
                delta_mm: Some(delta_mm),
                distance_mm,
            } => {
                let sign = if dot(delta_mm, axis_direction(axis)) < 0.0 {
                    '−'
                } else {
                    '+'
                };
                let direction = format!("{sign}{}", super::transform::alignment_axis_label(axis));
                let value = self.preview_number(distance_mm.abs());
                return Some(self.catalog.format(
                    "value-move-axis-preview",
                    &BTreeMap::from([("value", value), ("direction", direction)]),
                ));
            }
            TypedMove::Vector(delta_mm)
            | TypedMove::To(delta_mm)
            | TypedMove::Distance {
                delta_mm: Some(delta_mm),
                ..
            } => [delta_mm.x, delta_mm.y, delta_mm.z]
                // `+ 0.0` shows -0 as 0.
                .map(|value| self.preview_number(value + 0.0))
                .join("; "),
            TypedMove::AlongAxis { distance_mm, .. } | TypedMove::Distance { distance_mm, .. } => {
                // A comma once separated Move values: `80,60` is 80.6 mm now.
                if crate::length_input::is_plain_mm(input, self.window.decimal)
                    && !input.contains(',')
                {
                    return None;
                }
                self.preview_number(distance_mm)
            }
        };
        Some(
            self.catalog
                .format("value-length-preview", &BTreeMap::from([("value", value)])),
        )
    }

    /// An offset or a length at an angle typed for the next point of a line or a grip,
    /// written as how far it goes along each axis.
    fn offset_preview(&self) -> Option<String> {
        use crate::length_input::{TypedOffset, parse_offset};
        if self.value_label_key() != "value-label-distance" {
            return None;
        }
        let along = |values: &[f64]| {
            let values = values.iter().map(|value| self.preview_number(value + 0.0));
            values.collect::<Vec<_>>().join("; ")
        };
        let value = match parse_offset(&self.value_box.input, self.window.decimal)? {
            TypedOffset::InPlane(values) => along(&values),
            TypedOffset::InSpace(values) => along(&values),
            TypedOffset::Distance(_) => return None,
        };
        Some(
            self.catalog
                .format("value-length-preview", &BTreeMap::from([("value", value)])),
        )
    }

    /// The Rectangle field's width and depth, read by the same
    /// `parse_rectangle_dimensions` the rectangle is, when either side is
    /// more than a plain number of millimetres.
    fn rectangle_preview(&self) -> Option<String> {
        let input = &self.value_box.input;
        let decimal = self.window.decimal;
        if input
            .split(crate::length_input::VALUE_SEPARATORS)
            .all(|side| crate::length_input::is_plain_mm(side, decimal))
        {
            return None;
        }
        let sides = crate::parse_rectangle_dimensions(input, decimal)?;
        let value = sides.map(|side| self.preview_number(side)).join("; ");
        Some(
            self.catalog
                .format("value-length-preview", &BTreeMap::from([("value", value)])),
        )
    }

    /// Colours every surface of the shell paints with.
    #[must_use]
    pub fn palette(&self) -> Palette {
        Palette::of(self.window.theme).with_background_brightness(self.background_brightness())
    }

    /// Which of the four appearances is showing.
    #[must_use]
    pub const fn theme(&self) -> ThemeKind {
        self.window.theme
    }

    /// Switch appearance. Purely presentational â€” the document never changes.
    pub fn set_theme(&mut self, theme: ThemeKind) {
        self.window.theme = theme;
        self.digest = self.catalog.text(theme.label_key());
        self.remember_display_settings();
    }

    pub(crate) fn show_top_bar(&mut self, ui: &mut egui::Ui) {
        let palette = self.palette();
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;

            let (logo, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
            ui.painter()
                .rect_filled(logo, egui::CornerRadius::same(7), palette.accent);
            theme::paint_icon(
                ui.painter(),
                logo,
                Icon::Logo,
                palette.accent_ink,
                palette.accent_ink,
                2.1,
            );
            ui.label(
                egui::RichText::new(self.catalog.text("app-title"))
                    .size(14.0)
                    .strong(),
            );

            vertical_rule(ui, palette);

            // The extension is set in the tertiary tone so the eye lands on the
            // model's name, and unsaved work is an accent dot instead of a `*`.
            let title = self.document_title();
            let (stem, extension) = title
                .trim_end_matches(" *")
                .rsplit_once('.')
                .map_or((title.trim_end_matches(" *"), ""), |(stem, extension)| {
                    (stem, extension)
                });
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.label(egui::RichText::new(stem).color(palette.dim));
            if !extension.is_empty() {
                ui.label(egui::RichText::new(format!(".{extension}")).color(palette.faint));
            }
            ui.spacing_mut().item_spacing.x = 8.0;
            if title.ends_with(" *") {
                let (dot, response) = ui.allocate_exact_size(Vec2::splat(9.0), Sense::hover());
                ui.painter()
                    .circle_filled(dot.center(), 2.5, palette.accent);
                response.on_hover_text(self.catalog.text("status-unsaved"));
            }

            ui.spacing_mut().item_spacing.x = 2.0;
            for (id, icon) in [
                (AppCommand::Undo, Icon::Undo),
                (AppCommand::Redo, Icon::Redo),
            ] {
                if self.icon_button(ui, id, icon, Vec2::new(28.0, 26.0)) {
                    self.dispatch_command(id);
                }
            }

            let views = [
                AppCommand::ViewIso,
                AppCommand::ViewTop,
                AppCommand::ViewBottom,
                AppCommand::ViewFront,
                AppCommand::ViewBack,
                AppCommand::ViewRight,
                AppCommand::ViewLeft,
                AppCommand::ZoomFit,
            ];
            let chips = ThemeKind::ALL;
            // Both clusters are laid out from the right so the centre one keeps
            // its place as the document name grows.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                segmented(ui, palette, |ui| {
                    for kind in chips {
                        self.theme_chip(ui, palette, kind);
                    }
                });
                ui.add_space(ui.available_width() * 0.5 - 150.0);
                segmented(ui, palette, |ui| {
                    for id in views {
                        if self.segment_button(ui, palette, id, false) {
                            self.dispatch_command(id);
                        }
                    }
                    vertical_rule(ui, palette);
                    if self.segment_button(ui, palette, AppCommand::ViewProjection, true) {
                        self.dispatch_command(AppCommand::ViewProjection);
                    }
                });
            });
        });
    }

    /// A frameless glyph button in the chrome, e.g. Undo.
    pub(crate) fn icon_button(
        &self,
        ui: &mut egui::Ui,
        id: AppCommand,
        icon: Icon,
        size: Vec2,
    ) -> bool {
        let palette = self.palette();
        let enabled = self.command_enabled(id);
        let label = self.command_label(id);
        let response = ui.add_enabled(enabled, egui::Button::new("").min_size(size).frame(false));
        let ink = if !enabled {
            palette.faint
        } else if response.hovered() {
            palette.text
        } else {
            palette.dim
        };
        if enabled && response.hovered() {
            ui.painter().rect_filled(
                response.rect,
                egui::CornerRadius::same(6),
                palette.surface_raised,
            );
        }
        theme::paint_icon(
            ui.painter(),
            shrink_to_icon(response.rect, 15.0),
            icon,
            ink,
            if enabled { palette.accent } else { ink },
            1.7,
        );
        name_widget(&response, enabled, &label);
        response
            .on_hover_text(keymap::shortcut_text(&self.catalog, id))
            .clicked()
    }

    /// One pill inside a segmented control. `accent_when_on` fills the pill.
    pub(crate) fn segment_button(
        &self,
        ui: &mut egui::Ui,
        palette: Palette,
        id: AppCommand,
        accent_when_on: bool,
    ) -> bool {
        let label = if id == AppCommand::ViewProjection {
            self.catalog.text(self.camera.projection_mode.label_key())
        } else {
            self.command_label(id)
        };
        let enabled = self.command_enabled(id);
        let response =
            ui.add_enabled(
                enabled,
                egui::Button::new(egui::RichText::new(&label).size(12.0).color(
                    if accent_when_on {
                        palette.accent_ink
                    } else {
                        palette.dim
                    },
                ))
                .fill(if accent_when_on {
                    palette.accent
                } else {
                    Color32::TRANSPARENT
                })
                .stroke(Stroke::NONE)
                .corner_radius(egui::CornerRadius::same(6))
                .min_size(Vec2::new(0.0, 26.0)),
            );
        name_widget(&response, enabled, &label);
        response.clicked()
    }

    /// A theme chip: colour swatch plus name, outlined while it is the active one.
    ///
    /// Drawn by hand rather than as a `Button`, because the swatch has to sit
    /// inside the chip's own padding and still belong to the same hit target.
    pub(crate) fn theme_chip(&mut self, ui: &mut egui::Ui, palette: Palette, kind: ThemeKind) {
        let selected = self.window.theme == kind;
        let label = self.catalog.text(kind.label_key());
        let font = egui::FontId::proportional(11.5);
        let galley = ui.painter().layout_no_wrap(
            label.clone(),
            font,
            if selected { palette.text } else { palette.dim },
        );
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(galley.size().x + 30.0, 24.0), Sense::click());
        let painter = ui.painter();
        let corner = egui::CornerRadius::same(6);
        if selected {
            painter.rect_filled(rect, corner, palette.surface_raised);
            painter.rect_stroke(
                rect,
                corner,
                Stroke::new(1.0_f32, palette.line),
                egui::StrokeKind::Inside,
            );
        } else if response.hovered() {
            painter.rect_filled(rect, corner, palette.surface);
        }
        painter.rect_filled(
            Rect::from_center_size(
                Pos2::new(rect.left() + 12.0, rect.center().y),
                Vec2::splat(12.0),
            ),
            egui::CornerRadius::same(4),
            Palette::of(kind).accent,
        );
        painter.galley(
            Pos2::new(rect.left() + 24.0, rect.center().y - galley.size().y * 0.5),
            galley,
            palette.text,
        );
        name_widget(&response, true, &label);
        if response.clicked() {
            self.set_theme(kind);
        }
    }

    pub(crate) fn show_menu_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            // A menu bar is not a row of buttons: the top-level entries stay
            // frameless until they are hovered, the way the platform draws them.
            let widgets = &mut ui.visuals_mut().widgets;
            widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
            widgets.inactive.bg_stroke = Stroke::NONE;
            widgets.hovered.bg_stroke = Stroke::NONE;
            widgets.active.bg_stroke = Stroke::NONE;
            widgets.open.bg_stroke = Stroke::NONE;
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.spacing_mut().button_padding = Vec2::new(9.0, 3.0);
            ui.menu_button(self.catalog.text("menu-file"), |ui| self.file_menu(ui));
            ui.menu_button(self.catalog.text("menu-edit"), |ui| {
                self.menu_command(ui, AppCommand::Undo);
                self.menu_command(ui, AppCommand::Redo);
                ui.separator();
                self.menu_command(ui, AppCommand::Copy);
                self.menu_command(ui, AppCommand::Cut);
                self.menu_command(ui, AppCommand::Paste);
                self.menu_command(ui, AppCommand::Duplicate);
                self.menu_command(ui, AppCommand::Delete);
                self.menu_command(ui, AppCommand::Group);
                self.menu_command(ui, AppCommand::Ungroup);
                self.menu_command(ui, AppCommand::MakeUnique);
                self.menu_command(ui, AppCommand::SelectAll);
                self.menu_command(ui, AppCommand::InvertSelection);
                self.menu_command(ui, AppCommand::Deselect);
            });
            ui.menu_button(self.catalog.text("menu-view"), |ui| {
                self.menu_command(ui, AppCommand::PreviousView);
                self.menu_command(ui, AppCommand::HomeView);
                self.menu_command(ui, AppCommand::ViewIso);
                self.menu_command(ui, AppCommand::ViewTop);
                self.menu_command(ui, AppCommand::ViewBottom);
                self.menu_command(ui, AppCommand::ViewFront);
                self.menu_command(ui, AppCommand::ViewBack);
                self.menu_command(ui, AppCommand::ViewRight);
                self.menu_command(ui, AppCommand::ViewLeft);
                self.menu_command(ui, AppCommand::ZoomFit);
                self.menu_command(ui, AppCommand::ZoomSelection);
                self.menu_command(ui, AppCommand::CenterSelection);
                self.menu_command(ui, AppCommand::ZoomWindow);
                self.menu_command(ui, AppCommand::ZoomIn);
                self.menu_command(ui, AppCommand::ZoomOut);
                ui.separator();
                self.background_brightness_slider(ui);
                if ui
                    .checkbox(
                        &mut self.window.thin_black_edges,
                        self.catalog.text("view-thin-black-edges"),
                    )
                    .changed()
                {
                    self.remember_display_settings();
                }
                ui.horizontal(|ui| {
                    self.menu_command(ui, AppCommand::ViewProjection);
                    self.menu_command(ui, AppCommand::View(ViewFlag::Grid));
                    self.menu_command(ui, AppCommand::View(ViewFlag::Axes));
                    self.menu_command(ui, AppCommand::View(ViewFlag::WhiteBackground));
                });
                ui.horizontal(|ui| {
                    self.menu_command(ui, AppCommand::View(ViewFlag::Shadows));
                    self.menu_command(ui, AppCommand::View(ViewFlag::Fog));
                    self.menu_command(ui, AppCommand::View(ViewFlag::HiddenObjects));
                });
                ui.horizontal(|ui| {
                    self.menu_command(ui, AppCommand::View(ViewFlag::Xray));
                    self.menu_command(ui, AppCommand::ViewShaded);
                    self.menu_command(ui, AppCommand::View(ViewFlag::Wireframe));
                });
                ui.horizontal(|ui| {
                    self.menu_command(ui, AppCommand::View(ViewFlag::Monochrome));
                    self.menu_command(ui, AppCommand::View(ViewFlag::HiddenLine));
                    self.menu_command(ui, AppCommand::View(ViewFlag::Edges));
                });
                ui.horizontal(|ui| {
                    self.menu_command(ui, AppCommand::View(ViewFlag::Profiles));
                    self.menu_command(ui, AppCommand::View(ViewFlag::DepthCue));
                    self.menu_command(ui, AppCommand::View(ViewFlag::Endpoints));
                });
                ui.horizontal(|ui| {
                    self.menu_command(ui, AppCommand::View(ViewFlag::FadeDistantEdges));
                    self.menu_command(ui, AppCommand::View(ViewFlag::HighContrastEdges));
                    self.menu_command(ui, AppCommand::View(ViewFlag::SelectionHalo));
                });
                ui.horizontal(|ui| {
                    self.menu_command(ui, AppCommand::View(ViewFlag::Midpoints));
                    self.menu_command(ui, AppCommand::View(ViewFlag::Extensions));
                    self.menu_command(ui, AppCommand::View(ViewFlag::Jitter));
                });
                ui.horizontal(|ui| {
                    self.menu_command(ui, AppCommand::View(ViewFlag::Dashes));
                    self.menu_command(ui, AppCommand::View(ViewFlag::ColorByAxis));
                    self.menu_command(ui, AppCommand::View(ViewFlag::Halos));
                });
                self.menu_command(ui, AppCommand::View(ViewFlag::DraftAnalysis));
                self.modeled_threads_checkbox(ui);
                ui.separator();
                self.menu_command(ui, AppCommand::Hide);
                self.menu_command(ui, AppCommand::Unhide);
            });
            ui.menu_button(self.catalog.text("menu-draw"), |ui| {
                self.menu_command(ui, AppCommand::Line);
                self.menu_command(ui, AppCommand::Rectangle);
                self.menu_command(ui, AppCommand::Circle);
                self.menu_command(ui, AppCommand::Arc);
                self.menu_command(ui, AppCommand::Polygon);
                self.menu_command(ui, AppCommand::Ellipse);
                self.menu_command(ui, AppCommand::Spline);
            });
            ui.menu_button(self.catalog.text("menu-tools"), |ui| {
                self.menu_command(ui, AppCommand::Select);
                self.menu_command(ui, AppCommand::PushPull);
                self.menu_command(ui, AppCommand::Move);
                self.menu_command(ui, AppCommand::Rotate);
                self.menu_command(ui, AppCommand::Mirror);
                self.menu_command(ui, AppCommand::Scale);
                self.menu_command(ui, AppCommand::Measure);
                self.analysis_menu(ui);
                self.menu_command(ui, AppCommand::FitUnderlay);
                ui.checkbox(
                    &mut self.gesture.underlay_fit.scaled,
                    self.catalog.text("tool-fit-underlay-scale"),
                );
                self.menu_command(ui, AppCommand::DrawIntoUnderlay);
                self.menu_command(ui, AppCommand::TextIntoUnderlay);
                self.menu_command(ui, AppCommand::DimensionIntoUnderlay);
                self.menu_command(ui, AppCommand::AlignedDimensionIntoUnderlay);
                self.menu_command(ui, AppCommand::ContinuedDimensionIntoUnderlay);
                self.menu_command(ui, AppCommand::BaselineDimensionIntoUnderlay);
                self.menu_command(ui, AppCommand::AngularDimensionIntoUnderlay);
                self.menu_command(ui, AppCommand::RadiusDimensionIntoUnderlay);
                self.menu_command(ui, AppCommand::DiameterDimensionIntoUnderlay);
                self.menu_command(ui, AppCommand::ElevationMarkIntoUnderlay);
                self.menu_command(ui, AppCommand::QuickDimensionIntoUnderlay);
                self.menu_command(ui, AppCommand::LeaderIntoUnderlay);
                self.menu_command(ui, AppCommand::HatchIntoUnderlay);
                if ui
                    .button(self.catalog.text("menu-dimension-style"))
                    .clicked()
                {
                    self.open_dimension_style();
                    ui.close();
                }
                self.menu_command(ui, AppCommand::TrimUnderlayLine);
                self.menu_command(ui, AppCommand::ExtendUnderlayLine);
                self.menu_command(ui, AppCommand::OffsetUnderlayLine);
                self.menu_command(ui, AppCommand::ExtrudeUnderlayArea);
                if ui
                    .add_enabled(
                        self.has_pulled_areas(),
                        egui::Button::new(self.catalog.text("menu-unlink-pulled-areas")),
                    )
                    .clicked()
                {
                    self.unlink_pulled_areas();
                    ui.close();
                }
                if ui
                    .button(self.catalog.text("menu-assign-production-codes"))
                    .clicked()
                {
                    self.assign_production_codes();
                    ui.close();
                }
                self.underlay_view_menu(ui);
                self.menu_command(ui, AppCommand::ExportUnderlayDxf);
                self.menu_command(ui, AppCommand::ExportUnderlayDwg);
                self.menu_command(ui, AppCommand::DiscardRefusedUnderlayEdit);
                self.menu_command(ui, AppCommand::Orbit);
                self.menu_command(ui, AppCommand::Pan);
            });
            ui.menu_button(self.catalog.text("menu-model"), |ui| {
                self.menu_command(ui, AppCommand::PlanarOffset);
                self.menu_command(ui, AppCommand::Helix);
                self.menu_command(ui, AppCommand::Sweep);
                self.menu_command(ui, AppCommand::Loft);
                self.menu_command(ui, AppCommand::Revolve);
                self.menu_command(ui, AppCommand::Shell);
                self.menu_command(ui, AppCommand::Fillet);
                self.menu_command(ui, AppCommand::Chamfer);
                self.menu_command(ui, AppCommand::Hole);
                self.menu_command(ui, AppCommand::Draft);
                ui.separator();
                self.menu_command(ui, AppCommand::LinearPattern);
                self.menu_command(ui, AppCommand::RectangularPattern);
                self.menu_command(ui, AppCommand::CircularPattern);
                ui.separator();
                self.menu_command(ui, AppCommand::SolidSubtract);
                self.menu_command(ui, AppCommand::SolidTrim);
                self.menu_command(ui, AppCommand::SolidUnion);
                self.menu_command(ui, AppCommand::SolidIntersect);
                self.menu_command(ui, AppCommand::SolidSplit);
                ui.separator();
                self.menu_command(ui, AppCommand::Group);
                self.menu_command(ui, AppCommand::Ungroup);
                self.menu_command(ui, AppCommand::MakeComponent);
                self.menu_command(ui, AppCommand::MakeUnique);
                self.menu_command(ui, AppCommand::HideOthers);
                self.menu_command(ui, AppCommand::UnhideAll);
                self.menu_command(ui, AppCommand::PurgeUnused);
                self.menu_command(ui, AppCommand::ConvertSelectedMeshToExact);
                self.menu_command(ui, AppCommand::ReplaceComponent);
                self.menu_command(ui, AppCommand::SelectAllInstances);
                self.menu_command(ui, AppCommand::AssignTag);
                self.menu_command(ui, AppCommand::AlignOccurrences);
                self.menu_command(ui, AppCommand::DistributeOccurrences);
                self.menu_command(ui, AppCommand::GroundOccurrence);
                self.menu_command(ui, AppCommand::UngroundOccurrence);
                self.menu_command(ui, AppCommand::RenameOccurrence);
                self.menu_command(ui, AppCommand::RenameDefinition);
                ui.separator();
            });
            ui.menu_button(self.catalog.text("menu-window"), |ui| {
                let mut dock_shown = !self.window.panes.dock_collapsed;
                if ui
                    .checkbox(&mut dock_shown, self.catalog.text("dock-side-panel"))
                    .changed()
                {
                    self.window.panes.dock_collapsed = !dock_shown;
                }
                ui.checkbox(
                    &mut self.window.panes.outliner_visible,
                    self.catalog.text("dock-outliner"),
                );
                ui.checkbox(
                    &mut self.window.panes.tags_visible,
                    self.catalog.text("dock-tags"),
                );
                ui.checkbox(
                    &mut self.window.panes.dimensions_visible,
                    self.catalog.text("dock-dimensions"),
                );
                ui.checkbox(
                    &mut self.window.panes.manual_cad_tools_visible,
                    self.catalog.text("dock-manual-cad"),
                );
                ui.separator();
                self.menu_command(ui, AppCommand::MaterialTakeoff);
                ui.separator();
                ui.menu_button(self.catalog.text("menu-language"), |ui| {
                    for language in language::UiLanguage::ALL {
                        if ui
                            .radio(self.language == Some(language), language.native_name())
                            .clicked()
                        {
                            self.set_ui_language(language);
                            ui.close();
                        }
                    }
                });
            });
            ui.menu_button(self.catalog.text("menu-plugins"), |ui| {
                self.show_plugins_menu(ui);
            });
            ui.menu_button(self.catalog.text("menu-help"), |ui| {
                self.menu_command(ui, AppCommand::Shortcuts);
                self.menu_command(ui, AppCommand::About);
            });
            ui.separator();
            self.show_command_search(ui);
        });
    }

    /// Feature history, bodies and assembly joints serve manual CAD editing only;
    /// they stay hidden unless Window > Manual CAD panels turns them on.
    pub(crate) fn show_manual_cad_tools(&mut self, ui: &mut egui::Ui) {
        if !self.window.panes.manual_cad_tools_visible {
            return;
        }
        self.show_feature_history(ui);
        self.show_body_editor(ui);
        self.show_assembly_editor(ui);
    }

    pub(crate) fn show_about_window(&mut self, context: &egui::Context) {
        if !self.window.panes.about_open {
            return;
        }
        let mut open = true;
        egui::Window::new(self.catalog.text("help-about"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(context, |ui| {
                ui.heading(self.catalog.text("app-title"));
                ui.label(self.catalog.text("about-description"));
                ui.label(self.catalog.format(
                    "about-version",
                    &BTreeMap::from([("version", Self::build_version().to_owned())]),
                ));
                ui.label(self.catalog.format(
                    "about-license",
                    &BTreeMap::from([("license", env!("CARGO_PKG_LICENSE").to_owned())]),
                ));
                // Review 2026-11-06 P3: a window logs to a file it never named.
                if let Some(log) = ketchup_rejection::dropped::log_file() {
                    ui.label(self.catalog.format(
                        "about-log",
                        &BTreeMap::from([("path", log.display().to_string())]),
                    ));
                }
                ui.separator();
                if ui.button(self.catalog.text("about-close")).clicked() {
                    self.window.panes.about_open = false;
                }
            });
        if !open {
            self.window.panes.about_open = false;
        }
    }

    /// The program the edit just detached, shown once per session: the model
    /// is no longer driven by it, and one click undoes the edit to keep it.
    /// Any later change, by the user or an MCP client, closes it, so the click
    /// never undoes a different edit.
    pub(crate) fn show_program_detach_notice(&mut self, context: &egui::Context) {
        let Some(notice) = &self.program_detach_notice else {
            return;
        };
        let detaching_revision = notice.revision_id;
        if self.document.current().revision_id() != detaching_revision {
            self.program_detach_notice = None;
            return;
        }
        let body = notice.body.clone();
        let mut open = true;
        let mut undo = false;
        egui::Window::new(self.catalog.text("program-detached-title"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_TOP, Vec2::new(0.0, 96.0))
            .show(context, |ui| {
                ui.label(body);
                ui.horizontal(|ui| {
                    undo = ui
                        .button(self.catalog.text("program-detached-undo"))
                        .clicked();
                    if ui
                        .button(self.catalog.text("program-detached-keep"))
                        .clicked()
                    {
                        self.program_detach_notice = None;
                    }
                });
            });
        if !open {
            self.program_detach_notice = None;
        }
        if undo {
            self.program_detach_notice = None;
            if self.document.current().revision_id() == detaching_revision {
                self.undo();
            }
        }
    }

    pub(crate) fn show_status_bar(&mut self, ui: &mut egui::Ui) {
        let palette = self.palette();
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 7.0;
            let (dot, _) = ui.allocate_exact_size(Vec2::splat(6.0), Sense::hover());
            ui.painter()
                .circle_filled(dot.center(), 3.0, palette.accent);
            ui.label(
                egui::RichText::new(self.catalog.text(self.active_tool.label_key()))
                    .strong()
                    .color(palette.text),
            );
            self.show_connected_ai(ui);

            // Everything after the tool name is running commentary, so it is set
            // in the tertiary tone and truncated rather than allowed to push the
            // measured chips off the right edge.
            let mut context = vec![self.catalog.format(
                "status-selected",
                &BTreeMap::from([("count", self.selection_count().to_string())]),
            )];
            let hidden = self.hidden_selected_count();
            if hidden > 0 {
                context.push(self.catalog.format(
                    "status-selected-hidden",
                    &BTreeMap::from([("count", hidden.to_string())]),
                ));
            }
            if !self.selection.edit_context.is_empty() {
                let names = self.edit_context_names().join(" > ");
                context.push(
                    self.catalog
                        .format("status-editing", &BTreeMap::from([("path", names)])),
                );
            }
            context.push(self.digest.clone());
            ui.add(
                egui::Label::new(
                    egui::RichText::new(context.join("  \u{b7}  "))
                        .size(11.5)
                        .color(palette.faint),
                )
                .truncate(),
            );

            // The measured facts are pinned right, in the same mono pill the
            // viewport readouts use, so they line up down the whole session.
            let mut chips = Vec::new();
            if let Some(program) = self.document.current_rule_program() {
                chips.push(self.catalog.format(
                    "status-program-owned",
                    &BTreeMap::from([("file", program.file_name.clone())]),
                ));
            } else if let Some(program) = self.document.detached_rule_program() {
                chips.push(self.catalog.format(
                    "status-program-detached",
                    &BTreeMap::from([("file", program.file_name.clone())]),
                ));
            }
            chips.extend([
                self.catalog.text(if self.face_workflow.snaps_enabled() {
                    "status-snap-on"
                } else {
                    "status-snap-off"
                }),
                if self.view.contains(ViewFlag::Grid) {
                    self.catalog
                        .format("status-grid", &BTreeMap::from([("step", "10".to_owned())]))
                } else {
                    self.catalog.text("status-grid-hidden")
                },
                self.catalog.text("status-refs-guaranteed"),
            ]);
            chips.push(
                if let Some((done, total)) = self.exact_geometry_progress() {
                    self.catalog.format(
                        "viewport-exact-progress",
                        &BTreeMap::from([("done", done.to_string()), ("total", total.to_string())]),
                    )
                } else if self.exact.results.is_empty() {
                    self.catalog.text("status-exact-unavailable")
                } else {
                    let (bodies, refs) = self.exact_status_counts();
                    self.catalog.format(
                        "status-exact-current",
                        &BTreeMap::from([
                            ("bodies", bodies.to_string()),
                            ("refs", refs.to_string()),
                        ]),
                    )
                },
            );
            if let Some(label) = self.file_activity_label() {
                chips.push(label);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(16.0);
                // Left-aligned inside its own box: egui reports a right-aligned
                // label's text to screen readers shifted right by its width.
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(format!("v{}", Self::build_version()))
                            .size(9.5)
                            .color(palette.faint),
                    )
                    .halign(egui::Align::LEFT),
                );
                // The buttons stay put when a chip gets longer or shorter: one that moved
                // between the press and the release was not clicked.
                self.ortho_button(ui);
                self.lineweights_button(ui);
                for text in chips.into_iter().rev() {
                    status_chip(ui, palette, &text);
                }
            });
        });
    }

    /// Draw the whole designed shell into an `egui` context.
    ///
    /// This is the single entry point used both by the windowed `eframe`
    /// integration and by the offscreen [`crate::testing::HeadlessShell`].
    pub fn ui(&mut self, context: &egui::Context) {
        self.begin_live_image_frame();
        self.file.activity.context = Some(context.clone());
        self.poll_live_consent(context);
        self.poll_live_bridge(context);
        self.ask_client_replace();
        self.poll_window_plugin(context);
        self.poll_window_variant(context);
        self.poll_window_edit(context);
        self.poll_validator_panel(context);
        self.poll_mesh_conversion(context);
        self.poll_feature_history_exact(context);
        self.poll_recent_pick();
        self.poll_btlx_saving();
        self.poll_display_saving();
        self.poll_style_library_saving(false);
        if let Some(program) = self.document.current_rule_program() {
            self.program_evaluations.warm(program, context);
        } else {
            self.program_evaluations.forget();
        }
        self.refresh_exact_products(context);
        // After the exact products are polled, so the frame that publishes the
        // awaited solid applies the value instead of waiting for another wake-up.
        if self.apply_awaited_value() {
            // The next frame starts the exact evaluation of what it changed.
            context.request_repaint();
        }
        self.poll_confirmation(context);
        self.poll_waiting_input(context);
        // A picture decoded or a large mesh built since on its own thread needs a
        // new plan to be shown. `|`, not `||`: both are received.
        if self.render.cache.receive_pictures()
            | self
                .render
                .cache
                .receive_meshes(self.file.container_data.blobs())
        {
            self.render.plan = None;
        }
        if self.poll_area_click()
            | self.poll_hatch_clicks()
            | self.poll_drawing_edit()
            | self.render.cache.decoding_pictures()
            | self.render.cache.building_meshes()
        {
            context.request_repaint_after(std::time::Duration::from_millis(30));
        }
        let palette = self.palette();
        super::ui_fonts::install_ui_fonts(context);
        apply_shell_style(context, palette);
        self.drop_covered_annotation_pick();
        self.handle_shortcuts(context);

        // Chrome surfaces carry a hairline on the edge they meet the viewport
        // on, so the shell reads as panels around a canvas rather than as one
        // flat sheet.
        let hairline = Stroke::new(1.0_f32, palette.line);
        let chrome = |bottom: bool, top: bool| {
            egui::Frame::new()
                .fill(palette.chrome)
                .inner_margin(egui::Margin::symmetric(12, 0))
                .stroke(Stroke::NONE)
                .outer_margin(egui::Margin::ZERO)
                .shadow(egui::epaint::Shadow::NONE)
                .stroke(if bottom || top {
                    hairline
                } else {
                    Stroke::NONE
                })
        };
        egui::TopBottomPanel::top("top-bar")
            .exact_height(46.0)
            .frame(chrome(true, false))
            .show(context, |ui| self.show_top_bar(ui));
        egui::TopBottomPanel::top("menu-bar")
            .exact_height(32.0)
            .frame(chrome(true, false))
            .show(context, |ui| self.show_menu_bar(ui));
        egui::TopBottomPanel::bottom("status-bar")
            .exact_height(32.0)
            .frame(chrome(false, true))
            .show(context, |ui| self.show_status_bar(ui));
        egui::SidePanel::left("tool-rail")
            .resizable(false)
            .exact_width(TOOL_RAIL_WIDTH)
            .frame(
                egui::Frame::new()
                    .fill(palette.chrome)
                    .inner_margin(egui::Margin::symmetric(0, 8))
                    .stroke(hairline),
            )
            .show(context, |ui| self.show_tool_rail(ui));
        self.show_right_side(
            context,
            egui::Frame::new()
                .fill(palette.chrome)
                .inner_margin(egui::Margin::symmetric(14, 8))
                .stroke(hairline),
        );
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(palette.viewport_outer))
            .show(context, |ui| self.viewport(ui));
        self.show_occurrence_rename_window(context);
        self.show_definition_rename_window(context);
        self.show_component_replacement_window(context);
        self.show_tag_creation_window(context);
        self.show_tag_deletion_window(context);
        self.show_tag_clear_window(context);
        self.show_tag_rename_window(context);
        self.show_tag_assignment_window(context);
        self.show_arrange_window(context);
        self.show_pattern_window(context);
        self.show_linetype_window(context);
        self.show_dimension_style_window(context);
        self.show_print_window_dialog(context);
        self.show_cam_export_window(context);
        self.show_presentation_window(context);
        self.show_fea_review_window(context);
        self.show_thermal_review_window(context);
        self.show_pdm_review_window(context);
        self.show_stl_import_window(context);
        self.show_dxf_import_window(context);
        self.show_underlay_unit_window(context);
        self.show_underlay_code_page_window(context);
        self.show_step_import_window(context);
        self.show_iges_import_window(context);
        self.show_sketchup_scene_import_window(context);
        self.show_glb_import_window(context);
        self.show_mesh_conversion_window(context);
        self.show_shortcuts_window(context);
        self.show_about_window(context);
        self.show_plugin_window(context);
        self.show_program_detach_notice(context);
        self.show_stale_ai_clients(context);
        self.show_material_takeoff_window(context);
        self.show_project_drawings_window(context);
        self.show_sheet_preview_window(context);
        self.finish_live_image_frame(context);
        self.finish_file_activity_frame(context);
        self.show_close_guard(context);
        self.refresh_work_recovery_checkpoint();
    }
}

/// One shared type scale and spacing rhythm for every surface of the shell.
///
/// Before this existed each panel picked its own font size, so a section title
/// was nearly twice the size of the text under it. The whole shell now derives
/// from four sizes: title, body, small and monospace.
fn apply_shell_style(context: &egui::Context, palette: Palette) {
    let mut visuals = if palette.dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    visuals.override_text_color = Some(palette.text);
    visuals.panel_fill = palette.chrome;
    visuals.window_fill = palette.surface;
    visuals.window_stroke = Stroke::new(1.0_f32, palette.line);
    visuals.extreme_bg_color = palette.bg;
    visuals.selection.bg_fill = palette.accent_wash(90);
    visuals.selection.stroke = Stroke::new(1.0_f32, palette.accent);
    visuals.hyperlink_color = palette.accent;
    visuals.widgets.noninteractive.bg_fill = palette.surface;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, palette.line);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, palette.dim);
    visuals.widgets.inactive.weak_bg_fill = palette.surface;
    visuals.widgets.inactive.bg_fill = palette.surface;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, palette.line);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, palette.text);
    visuals.widgets.hovered.weak_bg_fill = palette.surface_raised;
    visuals.widgets.hovered.bg_fill = palette.surface_raised;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, palette.line);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, palette.text);
    visuals.widgets.active.weak_bg_fill = palette.surface_raised;
    visuals.widgets.active.bg_fill = palette.surface_raised;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, palette.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, palette.text);
    visuals.widgets.open.weak_bg_fill = palette.surface_raised;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, palette.line);
    for widget in [
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.corner_radius = egui::CornerRadius::same(6);
    }

    let mut style = (*context.style()).clone();
    // The shell sets colours, not cursor behaviour: whoever runs it (the test
    // harness turns blinking off) keeps its cursor.
    visuals.text_cursor = style.visuals.text_cursor.clone();
    style.text_styles = [
        (
            egui::TextStyle::Heading,
            egui::FontId::proportional(SHELL_TITLE_SIZE),
        ),
        (
            egui::TextStyle::Body,
            egui::FontId::proportional(SHELL_BODY_SIZE),
        ),
        (
            egui::TextStyle::Button,
            egui::FontId::proportional(SHELL_BODY_SIZE),
        ),
        (
            egui::TextStyle::Small,
            egui::FontId::proportional(SHELL_SMALL_SIZE),
        ),
        (
            egui::TextStyle::Monospace,
            egui::FontId::monospace(SHELL_MONO_SIZE),
        ),
    ]
    .into();
    style.spacing.item_spacing = Vec2::new(6.0, 5.0);
    style.spacing.button_padding = Vec2::new(8.0, 4.0);
    style.spacing.interact_size.y = 22.0;
    style.spacing.combo_width = 180.0;
    style.spacing.text_edit_width = 160.0;
    style.visuals = visuals;
    context.set_style(style);
}

/// Draw a dock section title so every section reads at the same weight.
/// The right dock stacks every editor panel, so its content is routinely
/// taller than the window. Without a scroll area the overflow is simply
/// unreachable: the panel below the fold is painted outside the dock and no
/// click ever lands on it, which reads as a dead button rather than as
/// content that is merely out of view.
pub(crate) fn dock_scroll_area() -> egui::ScrollArea {
    egui::ScrollArea::vertical()
        .id_salt("right-dock-scroll")
        .auto_shrink([false, false])
}

pub(crate) fn section_header(ui: &mut egui::Ui, palette: Palette, title: &str) {
    ui.add_space(9.0);
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(title.to_uppercase())
                .size(SHELL_SECTION_SIZE)
                .strong()
                .color(palette.dim),
        );
    });
    ui.add_space(4.0);
}

/// One measured fact in the status bar, as a dotted monospace pill.
fn status_chip(ui: &mut egui::Ui, palette: Palette, text: &str) {
    let galley =
        ui.painter()
            .layout_no_wrap(text.to_owned(), egui::FontId::monospace(10.5), palette.dim);
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(galley.size().x + 26.0, galley.size().y + 6.0),
        Sense::hover(),
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, text));
    let painter = ui.painter();
    let corner = egui::CornerRadius::same(5);
    painter.rect_filled(rect, corner, palette.surface);
    painter.rect_stroke(
        rect,
        corner,
        Stroke::new(1.0_f32, palette.line),
        egui::StrokeKind::Inside,
    );
    painter.circle_filled(
        Pos2::new(rect.left() + 9.0, rect.center().y),
        2.5,
        palette.accent,
    );
    painter.galley(
        Pos2::new(rect.left() + 17.0, rect.center().y - galley.size().y * 0.5),
        galley,
        palette.dim,
    );
}

/// A hairline divider between two clusters inside a horizontal bar.
fn vertical_rule(ui: &mut egui::Ui, palette: Palette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(1.0, 20.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, palette.line);
}

/// Wrap `content` in the shell's segmented-control shell: a raised, outlined,
/// rounded tray whose children are flush pills.
pub(crate) fn segmented(ui: &mut egui::Ui, palette: Palette, content: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(palette.surface)
        .stroke(Stroke::new(1.0_f32, palette.line))
        .corner_radius(egui::CornerRadius::same(9))
        .inner_margin(egui::Margin::same(3))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            ui.spacing_mut().button_padding.x = 10.0;
            ui.horizontal(content);
        });
}

/// The square a glyph of `size` occupies inside a larger hit target.
pub(crate) fn shrink_to_icon(button: Rect, size: f32) -> Rect {
    Rect::from_center_size(button.center(), Vec2::splat(size))
}

/// Give a widget an accessible name.
///
/// Icon-only controls paint a glyph, which is useless both to a screen reader
/// and to an acceptance test. This publishes the command's localized name to
/// the accessibility tree instead.
pub(crate) fn name_widget(response: &egui::Response, enabled: bool, name: &str) {
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, name));
}

/// A button that shows only a glyph. `name` is its accessible name and its
/// hover hint, shown also while the button is disabled.
pub(crate) fn icon_button(
    ui: &mut egui::Ui,
    enabled: bool,
    glyph: &str,
    name: &str,
) -> egui::Response {
    let response = ui.add_enabled(enabled, egui::Button::new(glyph));
    name_widget(&response, enabled, name);
    response.on_hover_text(name).on_disabled_hover_text(name)
}
