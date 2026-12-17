//! New, open and save, work recovery, revisions, undo and redo.

use crate::*;
use ketchup_model::persistence::LoadNotice;

/// Why a save wrote nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SaveFailure {
    /// The request lost its authority (cancelled or out of time) before writing.
    Cancelled,
    /// The user refused a confirmation: overwriting a file or keeping only the current state.
    Declined,
    /// The file could not be prepared or written; the status line names why.
    Failed,
}

impl std::fmt::Display for SaveFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Cancelled => "the save was cancelled before it wrote",
            Self::Declined => "the save was declined",
            Self::Failed => "the save failed; the status line says why",
        })
    }
}

impl KetchupApp {
    #[must_use]
    pub const fn build_version() -> &'static str {
        ketchup_mcp::VERSION
    }

    #[must_use]
    pub fn title() -> String {
        LocaleCatalog::english().text("app-title")
    }

    pub(crate) fn document_title(&self) -> String {
        let name = self
            .file
            .path
            .as_deref()
            .or_else(|| {
                self.file
                    .recovery_open
                    .as_ref()
                    .map(|recovery| recovery.requested_path.as_path())
            })
            .and_then(Path::file_name)
            .map_or_else(
                || self.catalog.text("document-untitled"),
                |name| name.to_string_lossy().into_owned(),
            );
        self.catalog.format(
            if self.is_dirty() {
                "document-title-dirty"
            } else {
                "document-title-clean"
            },
            &BTreeMap::from([("name", name)]),
        )
    }

    pub(crate) fn reset_document_presentation(&mut self) {
        self.file.generation += 1;
        // Its underlay ids start at 1 again: a refused edit of the one that went
        // is not discarded in this one, nor its drawing taken for this one's source
        // (review 2026-11-06 P3).
        self.file.activity.underlay.refused_edit = None;
        self.file.activity.underlay.sources.clear();
        // Nor are the drawing and layer drawn into its drawing and layer (Peťo #16428
        // k44487: drawn on layer 0 of a drawing that had none).
        self.gesture.underlay_draw = None;
        // Another document's program is detached with its own warning
        // (review 2026-10-19 WB-7).
        self.program_detach_warned = false;
        self.invalidate_pending_import_reviews();
        self.cancel_mesh_conversion();
        // The pictures still queued are the old document's: dropping its cache leaves
        // them undecoded (review 2026-11-13 R1113 P3).
        self.render.cache = crate::renderer::DerivedRenderCache::for_viewport();
        self.tool_preview = None;
        self.drawings = crate::app_state::DrawingsState::default();
        // Its ids are of the document that goes; dropping its run stops it
        // (review 2026-11-04 r19 MCP-160).
        self.reviews.fea_review_dialog = None;
        self.reviews.thermal_review_dialog = None;
        self.viewer_prep = crate::app_state::ViewerPrepState::default();
        self.push_pull.smart_proposal = None;
        self.push_pull.smart_planning = None;
        self.solid_tools.target = None;
        self.solid_tools.revolve = None;
        self.clear_helix_preview();
        self.solid_tools.loft_input_sections = None;
        self.solid_tools.pocket_editor_feature = None;
        self.solid_tools.pocket_depth_input.clear();
        self.solid_tools.pocket_depth_source.clear();
        self.parameter.editor_node = None;
        self.parameter.expression_input.clear();
        self.parameter.canonical_source.clear();
        self.parameter.provenance = None;
        self.parameter.last_recomputed_nodes.clear();
        self.assembly_editor = assembly_ui::AssemblyEditorState::default();
        self.body_editor = body_ui::BodyEditorState::default();
        self.face_workflow = face_workflow_ui::FaceWorkflowUiState::default();
        self.feature_history = feature_history_ui::FeatureHistoryUiState::default();
        self.selection = SelectionState::default();
        self.hover.target = None;
        self.hover.pick = None;
        self.hover.snap = None;
        self.hover.overlap_index = 0;
        self.hover.pointer = None;
        self.hover.projection_cache.get_mut().take();
        self.hover.exact_projection_cache.get_mut().take();
        self.hover.mesh_projection_cache.get_mut().take();
        self.hover.mesh_share.clear();
        // All are of the parts that go, ~15 MB on a large import.
        self.hover.triangle_indices.clear();
        self.hover.snap_parts.clear();
        self.render.projected_overlay_edges.get_mut().clear();
        self.render.occurrence_overlays.get_mut().clear();
        self.render.mesh_overlays.get_mut().clear();
        self.gesture.drag.close::<ZoomWindowDrag>();
        self.active_tool = ActiveTool::Select;
        self.side_effect_receipts.clear();
        self.gesture.drag.close::<PushPullDrag>();
        self.gesture.drag.close::<PushPullAnchor>();
        self.push_pull.last = None;
        self.reset_transform_interaction();
        self.end_transform_correction();
        self.clipboard.occurrences.clear();
        self.clipboard.cut_occurrences.clear();
        self.gesture.sketch.armed = false;
        self.gesture.sketch.start = None;
        self.gesture.sketch.end = None;
        self.gesture.sketch.cursor = None;
        self.gesture.sketch.chain_origin = None;
        self.gesture.sketch.chain_points.clear();
        self.gesture.sketch.chain_items.clear();
        self.gesture.sketch.axis_lock = None;
        self.clear_measurement();
        self.value_box.input.clear();
        self.value_box.focus = false;
        if let Some(task) = self.exact.task.take() {
            task.cancelled.store(true, Ordering::Release);
        }
        self.exact.results.clear();
        self.exact.topology_results.clear();
        self.exact.result_history.clear();
        self.exact.topology_result_history.clear();
        self.render.plan = None;
        self.exact.source = None;
        self.exact.retry_at = None;
        self.status_key = "status-ready";
    }

    pub(crate) fn new_document(&mut self) {
        let mut live_bridge = self.live.bridge.take();
        if let Some(bridge) = live_bridge.as_mut() {
            bridge.invalidate_document_context();
        }
        let live_consent_broker = self.live.consent_broker.take();
        let live_consent_attached = self.live.consent_attached;
        let live_launch_attached = self.live.launch_attached;
        let live_client_name = self.live.client_name.take();
        let live_previous_client = self.live.previous_client.take();
        let live_write_log = std::mem::take(&mut self.live.write_log);
        let dialogs = std::mem::replace(&mut self.dialogs, Box::new(NativeFileDialogs::default()));
        let catalog = self.catalog.clone();
        let exact_worker_path = self.exact.worker_path.clone();
        let exact_worker_attempted = self.exact.worker_attempted;
        // The graphics device outlives the document: losing its target format
        // here would silently drop the whole instanced scene until restart.
        let wgpu_target_format = self.render.wgpu_target_format;
        let wgpu_device = self.render.wgpu_device.clone();
        let wgpu_queue = self.render.wgpu_queue.clone();
        let generation = self.file.generation + 1;
        let mut fresh = Self::with_catalog_and_initial_box(catalog, false).with_dialogs(dialogs);
        // The window's settings are not the document's: New keeps the whole
        // struct, so a setting added to it is kept too (review 2026-11-04 r19).
        std::mem::swap(&mut fresh.window, &mut self.window);
        *self = fresh;
        self.live.bridge = live_bridge;
        self.live.consent_broker = live_consent_broker;
        self.live.consent_attached = live_consent_attached;
        self.live.launch_attached = live_launch_attached;
        self.live.client_name = live_client_name;
        self.live.previous_client = live_previous_client;
        self.live.write_log = live_write_log;
        self.render.wgpu_target_format = wgpu_target_format;
        self.render.wgpu_device = wgpu_device;
        self.render.wgpu_queue = wgpu_queue;
        self.exact.worker_path = exact_worker_path;
        self.exact.worker_attempted = exact_worker_attempted;
        self.file.generation = generation;
        self.digest = self.catalog.text("digest-new-document");
    }

    pub(crate) fn open_document_from(&mut self, path: &Path) -> bool {
        self.open_document_with_discard(path, false)
    }

    pub(crate) fn open_document_with_discard(
        &mut self,
        path: &Path,
        discard_confirmed: bool,
    ) -> bool {
        self.open_document_in_context(path, discard_confirmed, None)
    }

    pub(crate) fn open_document_in_context(
        &mut self,
        path: &Path,
        discard_confirmed: bool,
        context: Option<&egui::Context>,
    ) -> bool {
        if self.refuse_non_document(path) {
            return false;
        }
        self.settle_background_checkpoint(true);
        let discard_owned = discard_confirmed
            && self.file.work_recovery_lock.is_some()
            && (self.file.path.as_deref() == Some(path)
                || self
                    .file
                    .recovery_open
                    .as_ref()
                    .is_some_and(|recovery| recovery.requested_path == path));
        // Keep ownership throughout a confirmed reopen, including failed loads.
        let recovery_lock = if discard_owned {
            let result = ketchup_model::persistence::check_work_recovery_identity(
                path,
                self.file.work_recovery_identity,
            )
            .and_then(|()| {
                ketchup_model::persistence::clear_work_recovery(
                    path,
                    self.file.work_recovery_identity,
                )
            });
            if let Err(error) = result {
                self.report_file_persistence_error("error-open-document", path, &error);
                return false;
            }
            self.file.work_recovery_identity = None;
            self.file.work_recovery_digest = None;
            None
        } else {
            match ketchup_model::persistence::WorkRecoveryLock::acquire_unless_read_only(path) {
                Ok(lock) => lock,
                Err(error) => {
                    self.report_file_persistence_error("error-open-document", path, &error);
                    return false;
                }
            }
        };
        if let Some(context) = context {
            self.start_document_read(path.to_owned(), recovery_lock, context);
            return true;
        }
        self.install_loaded_document(
            path,
            recovery_lock,
            ketchup_model::persistence::load_file_with_source(path),
        )
    }

    /// Refuses a file that does not begin as a Kečup document, such as a PDF, before
    /// it is locked or the user is asked to discard changes: every way a file reaches
    /// the window (start, the macOS open event, MCP `open`, the Open command) passes
    /// here (review 2026-11-01/11-02 UI-101). A file that cannot be read, or one an
    /// interrupted save damaged that has a `.recovery` backup, is left to the open,
    /// which says why or opens the backup.
    pub(crate) fn refuse_non_document(&mut self, path: &Path) -> bool {
        if ketchup_model::persistence::may_open_as_document(path).unwrap_or(true) {
            return false;
        }
        self.digest = self.catalog.format(
            "error-not-document",
            &BTreeMap::from([("path", path.display().to_string())]),
        );
        true
    }

    pub(crate) fn install_loaded_document(
        &mut self,
        path: &Path,
        recovery_lock: Option<ketchup_model::persistence::WorkRecoveryLock>,
        result: Result<
            ketchup_model::persistence::LoadedFile,
            ketchup_model::persistence::FilePersistenceError,
        >,
    ) -> bool {
        match result {
            Ok(loaded_file) => {
                let work_recovery_base = loaded_file.work_recovery_base();
                let (outcome, effective_path, source, work_recovery_identity) =
                    loaded_file.into_parts();
                if !outcome.is_editable() {
                    // A document came to the window for its review: a late
                    // answer of Open Recent opens nothing over it (review
                    // 2026-11-06 r23 P3).
                    self.file.generation += 1;
                    let plan = match self.prepare_migration_review_plan(
                        path,
                        effective_path,
                        source,
                        &outcome,
                    ) {
                        Ok(plan) => plan,
                        Err(reason) => {
                            self.file.review_candidate = None;
                            self.file.migration_review_plan = None;
                            self.digest = self.catalog.format(
                                "error-open-document",
                                &BTreeMap::from([
                                    ("path", path.display().to_string()),
                                    ("reason", reason.to_string()),
                                ]),
                            );
                            return false;
                        }
                    };
                    self.file.review_candidate = Some(outcome);
                    self.file.migration_review_plan = Some(plan);
                    self.digest = self.catalog.format(
                        "error-open-document",
                        &BTreeMap::from([
                            ("path", path.display().to_string()),
                            (
                                "reason",
                                "document requires read-only migration review".to_owned(),
                            ),
                        ]),
                    );
                    return false;
                }
                let file_identity = (effective_path == path)
                    .then(|| ketchup_model::persistence::FileIdentity::from_bytes(&source));
                let recovery_open =
                    (effective_path != path).then(|| app_state::RecoveryOpenState {
                        requested_path: path.to_owned(),
                        source_path: effective_path,
                        work_recovery_base,
                    });
                let notices = outcome.audit().notices.clone();
                // The window's lock is this file's only on a reopen of its own file;
                // another file's lock says nothing of this one's folder (review
                // 2026-10-24 UI-20).
                let own_file = self.file.path.as_deref() == Some(path)
                    || self
                        .file
                        .recovery_open
                        .as_ref()
                        .is_some_and(|recovery| recovery.requested_path == path);
                let kept_lock = self.file.work_recovery_lock.take().filter(|_| own_file);
                // A checkpoint this file cannot use would refuse every later one,
                // so the first edit would fail; it is kept, under another name.
                let set_aside = notices
                    .iter()
                    .any(|notice| matches!(notice, LoadNotice::WorkRecoveryUnusable { .. }))
                    .then(|| {
                        recovery_lock.as_ref().or(kept_lock.as_ref()).map_or(
                            Err(ketchup_model::persistence::FilePersistenceError::ExternalConflict),
                            |lock| ketchup_model::persistence::set_aside_work_recovery(path, lock),
                        )
                    });
                let Ok((mut document, container_data)) = outcome.into_editable_with_container()
                else {
                    unreachable!("editable load outcome must contain an editable document");
                };
                document
                    .configure_human_confirmation_policy(
                        self.confirmation_surface.verifying_key(),
                        1,
                    )
                    .expect("an opened document accepts the application confirmation policy");
                // A client's job was asked of the document that goes (review 2026-11-02 MCP-122).
                if let Some(bridge) = self.live.bridge.as_mut() {
                    bridge.invalidate_document_context();
                }
                self.document = document;
                self.file.container_data = container_data;
                self.mark_kept_sheet_settings();
                self.file.review_candidate = None;
                self.file.migration_review_plan = None;
                self.file.path = recovery_open.is_none().then(|| path.to_owned());
                self.file.recovery_open = recovery_open;
                self.file.identity = file_identity;
                self.file.work_recovery_identity = work_recovery_identity;
                // Only a read-only folder opens without a lock of its own or kept.
                self.file.work_recovery_off = recovery_lock.is_none() && kept_lock.is_none();
                self.file.work_recovery_lock =
                    work_recovery_identity.and(recovery_lock.or(kept_lock));
                self.file.work_recovery_digest = None;
                self.file.saved_digest = self.document.history_digest();
                self.reset_document_presentation();
                let framed = !self.show_opening_view();
                self.camera.zoom_fit_pending = framed;
                self.camera.zoom_fit_pending_quiet = framed;
                if self.file.recovery_open.is_some() {
                    self.status_key = "status-recovery";
                }
                // Every warning of the open is shown, not only the first.
                let requested = path.display().to_string();
                let mut warnings: Vec<String> = notices
                    .into_iter()
                    .map(|notice| {
                        let (key, mut args) = match notice {
                            LoadNotice::OpenedBackup { path } => (
                                "digest-opened-recovery",
                                vec![("source", path.display().to_string())],
                            ),
                            LoadNotice::OpenedWorkRecovery { path } => (
                                "digest-opened-work-recovery",
                                vec![("source", path.display().to_string())],
                            ),
                            LoadNotice::HistoryDiscarded { reason } => {
                                ("digest-opened-without-history", vec![("reason", reason)])
                            }
                            LoadNotice::UndoStepsNotRestored { steps } => (
                                "digest-opened-without-saved-undo",
                                vec![("steps", steps.to_string())],
                            ),
                            LoadNotice::WorkRecoveryStepDamaged { reason } => (
                                "digest-opened-work-recovery-step-damaged",
                                vec![("reason", reason)],
                            ),
                            LoadNotice::UnderlayReset { name, reason } => (
                                "digest-opened-underlay-reset",
                                vec![("underlay", name), ("reason", reason)],
                            ),
                            LoadNotice::WorkRecoveryUnusable { reason } => match &set_aside {
                                Some(Ok(moved)) => (
                                    "digest-opened-work-recovery-set-aside",
                                    vec![
                                        ("reason", reason),
                                        ("set_aside", moved.display().to_string()),
                                    ],
                                ),
                                moved => (
                                    "error-work-recovery-set-aside",
                                    vec![
                                        ("reason", reason),
                                        (
                                            "error",
                                            moved
                                                .iter()
                                                .flat_map(|m| m.as_ref().err())
                                                .map(ToString::to_string)
                                                .collect(),
                                        ),
                                    ],
                                ),
                            },
                        };
                        args.push(("path", requested.clone()));
                        args.push(("requested", requested.clone()));
                        self.catalog.format(key, &args.into_iter().collect())
                    })
                    .collect();
                if self.file.work_recovery_off {
                    warnings.push(self.catalog.format(
                        "digest-opened-without-work-recovery",
                        &BTreeMap::from([("path", requested)]),
                    ));
                }
                self.digest = if warnings.is_empty() {
                    self.catalog.format(
                        "digest-opened-document",
                        &BTreeMap::from([("path", path.display().to_string())]),
                    )
                } else {
                    warnings.join(" ")
                };
                self.remember_recent_file(path);
                true
            }
            Err(error) => {
                self.digest = self.catalog.format(
                    "error-open-document",
                    &BTreeMap::from([
                        ("path", path.display().to_string()),
                        ("reason", error.to_string()),
                    ]),
                );
                false
            }
        }
    }

    pub(crate) fn authorize_path_side_effect(
        &mut self,
        class: HighRiskClass,
        operation: &str,
        title: &str,
        risk: &str,
        path: &Path,
        payload: &[u8],
    ) -> Result<(), Rejection> {
        let asked = Asked { risk, listed: &[] };
        self.authorize_path_side_effect_listing(class, operation, title, asked, path, payload)
    }

    /// [`Self::authorize_path_side_effect`] with the lines `asked` lists shown
    /// after the path.
    fn authorize_path_side_effect_listing(
        &mut self,
        class: HighRiskClass,
        operation: &str,
        title: &str,
        Asked { risk, listed }: Asked<'_>,
        path: &Path,
        payload: &[u8],
    ) -> Result<(), Rejection> {
        // Owner decision R1 (review 2026-11-19 og): a connected AI writes every export, a
        // release to manufacturing too, without a prompt; only replacing a file asks.
        if self.live.client_export.is_some()
            && class == HighRiskClass::ReleaseManufacturingExportWithWarnings
        {
            return Ok(());
        }
        // Asked while the client's request waited, a user away from the window held it
        // until the client gave up after 15 minutes; the window asks once it is answered.
        if self.live.client_export.is_some() && class == HighRiskClass::Overwrite {
            return self.client_overwrite_consent(path);
        }
        let scope = HighRiskScope::new(class, None, None, Some(path.display().to_string()))
            .map_err(|error| failed("side_effect.scope", error))?;
        let proposal = self
            .document
            .prepare_high_risk_side_effect(
                operation,
                ProposalPrincipal::LocalAssistant,
                scope,
                payload,
            )
            .map_err(|error| failed("side_effect.prepare", error))?;
        let lines = [format!("Risk: {risk}"), format!("Path: {}", path.display())]
            .into_iter()
            .chain(listed.iter().cloned())
            .chain([
                format!("Document revision: {}", proposal.provenance_revision()),
                format!("Payload SHA-256: {}", proposal.payload_digest()),
                format!("Operation digest: {}", proposal.operation_digest()),
            ]);
        let Some(approving_human) = self
            .dialogs
            .confirm_high_risk(HighRiskConfirmationRequest::new(title, lines))
        else {
            return Err(
                Rejection::new("side_effect.declined", RejectionPhase::Validation)
                    .reason(format!("authenticated human declined {risk}")),
            );
        };
        // The user may take minutes to answer; a client that asked for this
        // export and left meanwhile gets nothing written on its behalf.
        if self
            .live
            .client_export
            .as_ref()
            .is_some_and(|cancelled| cancelled.load(std::sync::atomic::Ordering::Acquire))
        {
            return Err(
                Rejection::new("side_effect.client_gone", RejectionPhase::Validation)
                    .reason("the client that asked for this disconnected before it was confirmed"),
            );
        }
        let now_ms = current_unix_time_ms()?;
        let approval = self
            .confirmation_surface
            .issue_side_effect(
                &proposal,
                AuthenticatedApprover::Human(approving_human),
                now_ms,
                now_ms
                    .checked_add(MAX_HUMAN_CONFIRMATION_LIFETIME_MS)
                    .ok_or_else(|| {
                        Rejection::new("side_effect.clock", RejectionPhase::Planning)
                            .reason("confirmation expiry exceeds the supported clock")
                    })?,
            )
            .map_err(|error| failed("side_effect.approval", error))?;
        let receipt = self
            .document
            .authorize_high_risk_side_effect(&proposal, &approval, now_ms)
            .map_err(|error| failed("side_effect.authorize", error))?;
        self.side_effect_receipts.push(receipt);
        Ok(())
    }

    pub(crate) fn authorize_overwrite(
        &mut self,
        path: &Path,
        payload: &[u8],
    ) -> Result<(), Rejection> {
        self.side_effect_receipts.clear();
        self.authorize_path_side_effect(
            HighRiskClass::Overwrite,
            "overwrite-native-document",
            "Confirm high-risk overwrite",
            "overwrite existing file",
            path,
            payload,
        )
    }

    /// Asks the user before a client takes over another project's drawing set
    /// listed at `list`, naming every file of it that is replaced (review
    /// 2026-11-09 SEC-304: only the list was named, not its sheets). The
    /// approval is bound to those files.
    pub(crate) fn authorize_set_take_over(
        &mut self,
        list: &Path,
        replaced: &[&Path],
    ) -> Result<(), Rejection> {
        self.side_effect_receipts.clear();
        let names: Vec<String> = replaced
            .iter()
            .map(|path| format!("  {}", path.display()))
            .collect();
        let listed: Vec<String> = std::iter::once(format!(
            "Replaces {} files of the other project's set:",
            replaced.len()
        ))
        .chain(names.iter().cloned())
        .collect();
        self.authorize_path_side_effect_listing(
            HighRiskClass::Overwrite,
            "overwrite-native-document",
            "Confirm high-risk overwrite",
            Asked {
                risk: "take over another project's drawing set",
                listed: &listed,
            },
            list,
            names.join("\n").as_bytes(),
        )
    }

    pub(crate) fn retry_pending_work_recovery_cleanup(
        &mut self,
    ) -> Result<(), ketchup_model::persistence::FilePersistenceError> {
        let Some((path, identity)) = self.file.pending_work_recovery_cleanup.clone() else {
            return Ok(());
        };
        ketchup_model::persistence::clear_work_recovery(&path, Some(identity))?;
        self.file.pending_work_recovery_cleanup = None;
        Ok(())
    }

    pub(super) fn report_file_persistence_error(
        &mut self,
        key: &str,
        path: &Path,
        error: &ketchup_model::persistence::FilePersistenceError,
    ) {
        let reason = match error {
            ketchup_model::persistence::FilePersistenceError::ExternalConflict => {
                self.catalog.text("reason-external-conflict")
            }
            _ => error.to_string(),
        };
        self.digest = self.catalog.format(
            key,
            &BTreeMap::from([("path", path.display().to_string()), ("reason", reason)]),
        );
    }

    /// Where the window checkpoints its work and the file the checkpoints are
    /// made from: its own file, or the one a checkpoint was opened for. None in
    /// a read-only folder.
    pub(super) fn checkpoint_target(
        &self,
    ) -> Option<(PathBuf, ketchup_model::persistence::FileIdentity)> {
        if self.file.work_recovery_off {
            return None;
        }
        match (
            &self.file.path,
            self.file.identity,
            &self.file.recovery_open,
        ) {
            (Some(path), Some(identity), _) => Some((path.clone(), identity)),
            (
                _,
                _,
                Some(app_state::RecoveryOpenState {
                    requested_path,
                    work_recovery_base: Some(base),
                    ..
                }),
            ) => Some((requested_path.clone(), *base)),
            _ => None,
        }
    }

    pub(super) fn acquire_work_recovery_lock(
        &mut self,
    ) -> Result<(), ketchup_model::persistence::FilePersistenceError> {
        if self.file.work_recovery_lock.is_none()
            && let Some((path, _)) = self.checkpoint_target()
        {
            // Another user's lock file this session cannot write is locked through a
            // read-only handle, as on open (review 2026-10-26 MD-44); where none can be
            // taken, the edits go on without a checkpoint.
            match ketchup_model::persistence::WorkRecoveryLock::acquire_unless_read_only(&path)? {
                Some(lock) => self.file.work_recovery_lock = Some(lock),
                None => self.file.work_recovery_off = true,
            }
        }
        Ok(())
    }

    pub(crate) fn refresh_work_recovery_checkpoint(&mut self) {
        if !self.settle_background_checkpoint(false) {
            return;
        }
        // While a file is read the window's work is on its way out: a checkpoint written
        // now would bring back edits the user discarded, since the read may find it. A
        // cancelled or failed open leaves the work, and the next frame checkpoints it.
        if self.file.activity.saving.is_some() || self.reading_document() {
            return;
        }
        if let Err(error) = self.retry_pending_work_recovery_cleanup() {
            let path = self
                .file
                .pending_work_recovery_cleanup
                .as_ref()
                .expect("failed cleanup remains pending")
                .0
                .clone();
            self.report_file_persistence_error("error-save-document", &path, &error);
            return;
        }
        let checkpoint_digest = self.document.history_digest();
        if !self.is_dirty() {
            if let Some(path) = self.file.path.clone()
                && !self.file.work_recovery_off
                && let Err(error) = ketchup_model::persistence::clear_work_recovery(
                    &path,
                    self.file.work_recovery_identity,
                )
            {
                self.report_file_persistence_error("error-save-document", &path, &error);
                return;
            }
            self.file.work_recovery_lock = None;
            self.file.work_recovery_identity = None;
            self.file.work_recovery_digest = None;
            return;
        }
        if self.file.work_recovery_digest.as_deref() == Some(&checkpoint_digest) {
            return;
        }
        let Some((path, identity)) = self.checkpoint_target() else {
            return;
        };
        let acquired = self.acquire_work_recovery_lock();
        if acquired.is_ok() && self.file.work_recovery_off {
            return;
        }
        let result = acquired.and_then(|()| {
            ketchup_model::persistence::publish_work_recovery(
                &path,
                &self.document,
                &self.file.container_data,
                identity,
                self.file.work_recovery_identity,
            )
        });
        match result {
            Ok(checkpoint_identity) => {
                self.file.work_recovery_identity = Some(checkpoint_identity);
                self.file.work_recovery_digest = Some(checkpoint_digest);
            }
            Err(error) => {
                if let Some(identity) =
                    error.published_identity(&ketchup_model::persistence::work_recovery_path(&path))
                {
                    self.file.work_recovery_identity = Some(identity);
                    self.file.work_recovery_digest = Some(checkpoint_digest);
                }
                self.report_file_persistence_error("error-save-document", &path, &error);
            }
        }
        if self.file.work_recovery_identity.is_none() {
            self.file.work_recovery_lock = None;
        }
    }

    pub(crate) fn save_document_to(&mut self, path: &Path) -> bool {
        self.save_document_to_while(path, || true).is_ok()
    }

    pub(crate) fn save_document_to_while(
        &mut self,
        path: &Path,
        request_authorized: impl Fn() -> bool,
    ) -> Result<(), SaveFailure> {
        self.save_document_prepared_while(path, request_authorized, None, None)
    }

    pub(super) fn save_document_prepared_while(
        &mut self,
        path: &Path,
        request_authorized: impl Fn() -> bool,
        prepared: Option<super::save_activity::PreparedSave>,
        context: Option<&egui::Context>,
    ) -> Result<(), SaveFailure> {
        if self.native_save_is_writing() || !request_authorized() {
            return Err(SaveFailure::Cancelled);
        }
        self.settle_background_checkpoint(true);
        if path.is_dir() {
            self.digest = self.catalog.format(
                "error-save-document",
                &BTreeMap::from([
                    ("path", path.display().to_string()),
                    ("reason", "the target path is a directory".to_owned()),
                ]),
            );
            return Err(SaveFailure::Failed);
        }
        if let Err(error) = self.retry_pending_work_recovery_cleanup() {
            self.digest = self.catalog.format(
                "error-save-document",
                &BTreeMap::from([
                    ("path", path.display().to_string()),
                    ("reason", error.to_string()),
                ]),
            );
            return Err(SaveFailure::Failed);
        }
        let active_target = self.file.path.as_deref() == Some(path)
            || self
                .file
                .recovery_open
                .as_ref()
                .is_some_and(|recovery| recovery.requested_path == path);
        // A lock file another user left where none can be taken (review 2026-10-24
        // UI-21) is no reason to refuse the save: the file is written as it was
        // opened, without a checkpoint.
        let target_lock = if active_target && self.file.work_recovery_lock.is_some() {
            None
        } else {
            match ketchup_model::persistence::WorkRecoveryLock::acquire_unless_read_only(path) {
                Ok(lock) => lock,
                Err(error) => {
                    self.report_file_persistence_error("error-save-document", path, &error);
                    return Err(SaveFailure::Failed);
                }
            }
        };
        // Save As must not overwrite an abandoned recovery branch either.
        let expected_recovery = active_target
            .then_some(self.file.work_recovery_identity)
            .flatten();
        if let Err(error) =
            ketchup_model::persistence::check_work_recovery_identity(path, expected_recovery)
        {
            self.report_file_persistence_error("error-save-document", path, &error);
            return Err(SaveFailure::Failed);
        }
        if prepared.is_none() {
            self.token_for_save(path);
            self.keep_opening_view();
        }
        let prepared = match prepared.unwrap_or_else(|| {
            super::save_activity::prepare_save(&self.document, &self.file.container_data)
        }) {
            Ok(prepared) => prepared,
            Err(error) => {
                self.digest = self.catalog.format(
                    "error-save-document",
                    &BTreeMap::from([
                        ("path", path.display().to_string()),
                        ("reason", error.to_string()),
                    ]),
                );
                return Err(SaveFailure::Failed);
            }
        };
        let saved_identity = prepared.identity();
        let owned_identity = (self.file.path.as_deref() == Some(path))
            .then_some(self.file.identity)
            .flatten();
        let expected_identity =
            match ketchup_model::persistence::read_native_document_identity(path) {
                Ok(identity) => Some(identity),
                Err(ketchup_model::persistence::FilePersistenceError::Io(error))
                    if error.kind() == std::io::ErrorKind::NotFound =>
                {
                    None
                }
                Err(error) => {
                    self.digest = self.catalog.format(
                        "error-save-document",
                        &BTreeMap::from([
                            ("path", path.display().to_string()),
                            ("reason", error.to_string()),
                        ]),
                    );
                    return Err(SaveFailure::Failed);
                }
            };
        if owned_identity.is_some_and(|owned| Some(owned) != expected_identity) {
            self.digest = self.catalog.format(
                "error-save-document",
                &BTreeMap::from([
                    ("path", path.display().to_string()),
                    ("reason", self.catalog.text("reason-external-conflict")),
                ]),
            );
            return Err(SaveFailure::Failed);
        }
        // Saving over this document's own, unchanged file is a plain Save: only
        // replacing some other existing file needs the user's consent.
        if expected_identity.is_some()
            && owned_identity.is_none()
            && let Err(error) = self.authorize_overwrite(path, prepared.bytes())
        {
            self.digest = self.catalog.format(
                "error-save-document",
                &BTreeMap::from([
                    ("path", path.display().to_string()),
                    ("reason", error.reason_text().to_owned()),
                ]),
            );
            return Err(SaveFailure::Declined);
        }
        if !request_authorized() {
            return Err(SaveFailure::Cancelled);
        }
        if let Some(context) = context {
            let target_lock = target_lock.or_else(|| self.file.work_recovery_lock.take());
            self.start_prepared_write(path, prepared, expected_identity, target_lock, context);
            return Ok(());
        }
        let lockless = target_lock.is_none() && self.file.work_recovery_lock.is_none();
        let result = ketchup_model::persistence::publish_document(
            path,
            &prepared,
            ketchup_model::persistence::Publish::over(expected_identity),
        );
        let finished = self.finish_document_save(path, saved_identity, result);
        if lockless && self.file.path.as_deref() == Some(path) {
            self.file.work_recovery_off = true;
        }
        finished
    }

    pub(super) fn finish_document_save(
        &mut self,
        path: &Path,
        saved_identity: ketchup_model::persistence::FileIdentity,
        result: Result<(), ketchup_model::persistence::FilePersistenceError>,
    ) -> Result<(), SaveFailure> {
        self.settle_background_checkpoint(true);
        let (result, publication_error) = match result {
            Err(error) if error.published_identity(path).is_some() => (Ok(()), Some(error)),
            result => (result, None),
        };
        match result {
            Ok(()) => {
                let owned_recovery_path = self.file.path.clone().or_else(|| {
                    self.file
                        .recovery_open
                        .as_ref()
                        .map(|recovery| recovery.requested_path.clone())
                });
                if let (Some(recovery_path), Some(recovery_identity)) =
                    (owned_recovery_path, self.file.work_recovery_identity)
                    && ketchup_model::persistence::clear_work_recovery(
                        &recovery_path,
                        Some(recovery_identity),
                    )
                    .is_err()
                {
                    self.file.pending_work_recovery_cleanup =
                        Some((recovery_path, recovery_identity));
                }
                // Save As and the first save of a new model; a plain Save
                // leaves Open Recent as it is.
                let new_name = self.file.path.as_deref() != Some(path);
                let before = self.file.path.replace(path.to_owned());
                self.drawings_saved(before.as_deref());
                self.file.recovery_open = None;
                self.file.identity = Some(saved_identity);
                self.file.work_recovery_lock = None;
                self.file.work_recovery_off = false;
                self.file.work_recovery_identity = None;
                self.file.work_recovery_digest = None;
                self.file.saved_digest = self.document.history_digest();
                self.drawings.unsaved = false;
                self.viewer_prep.unsaved = false;
                self.digest = self.catalog.format(
                    "digest-saved-document",
                    &BTreeMap::from([("path", path.display().to_string())]),
                );
                if new_name {
                    self.remember_recent_file(path);
                }
                if let Some(error) = publication_error {
                    self.report_file_persistence_error("error-save-document", path, &error);
                    return Err(SaveFailure::Failed);
                }
                Ok(())
            }
            Err(error) => {
                self.digest = self.catalog.format(
                    "error-save-document",
                    &BTreeMap::from([
                        ("path", path.display().to_string()),
                        ("reason", error.to_string()),
                    ]),
                );
                Err(SaveFailure::Failed)
            }
        }
    }

    pub(crate) fn confirm_discard_if_dirty(&mut self) -> bool {
        if !self.is_dirty() {
            return true;
        }
        let title = self.catalog.text("dialog-unsaved-title");
        let description = self.catalog.text("dialog-unsaved-description");
        self.dialogs.confirm_discard(DiscardRequest {
            title: &title,
            description: &description,
        })
    }

    pub(crate) fn choose_save_path(&mut self) -> Option<PathBuf> {
        let filter_label = self.catalog.text("file-filter-ketchup");
        let title = self.document_title();
        let suggested_name = title.trim_end_matches(" *");
        self.dialogs.pick_save_path(SaveRequest {
            filter_label: &filter_label,
            suggested_name,
        })
    }

    pub(crate) fn dispatch_file_command(&mut self, id: AppCommand) {
        match id {
            AppCommand::New if self.confirm_discard_if_dirty() => self.new_document(),
            AppCommand::Open if self.confirm_discard_if_dirty() => {
                if let Some(path) = self.choose_open_path() {
                    self.open_document_with_discard(&path, true);
                }
            }
            AppCommand::Save => {
                if let Some(path) = self.file.path.clone().or_else(|| self.choose_save_path()) {
                    self.save_document_to(&path);
                }
            }
            AppCommand::SaveAs => {
                if let Some(path) = self.choose_save_path() {
                    self.save_document_to(&path);
                }
            }
            AppCommand::ImportMeshStl => {
                if let Some(path) = self.choose_stl_import_path() {
                    self.start_stl_import_review(path);
                }
            }
            AppCommand::ImportExactStep => {
                if let Some(path) = self.choose_step_import_path() {
                    self.start_exact_import_read(ImportFormat::Step, path);
                }
            }
            AppCommand::ImportExactIges => {
                if let Some(path) = self.choose_iges_import_path() {
                    self.start_exact_import_read(ImportFormat::Iges, path);
                }
            }
            AppCommand::ImportSketchupScene => {
                if let Some(path) = self.choose_sketchup_scene_import_path() {
                    let result =
                        read_import_source(ImportFormat::SketchupScene, &path).and_then(|source| {
                            let source_plan = ImportSourcePlan::seal(
                                ImportFormat::SketchupScene,
                                path.clone(),
                                source,
                                (),
                                &self.document.current(),
                            );
                            let plan =
                                self.prepare_sketchup_scene_import_preview_plan(source_plan)?;
                            Ok(PendingSketchupSceneImport {
                                plan,
                                invalidated: false,
                            })
                        });
                    match result {
                        Ok(pending) => self.modal.open(pending),
                        Err(reason) => {
                            self.modal.close::<PendingSketchupSceneImport>();
                            self.report_import_failure(&path, &reason);
                        }
                    }
                }
            }
            AppCommand::ImportBlenderGlb => self.begin_glb_import(),
            AppCommand::ImportDrawingDxf => {
                if let Some(path) = self.choose_dxf_import_path() {
                    // In a frame a DWG file is read on a thread while the window shows it.
                    let context = self.file.activity.context.clone();
                    match context {
                        Some(context) if crate::app::dwg_import::is_dwg_path(&path) => {
                            self.start_dwg_read(path, &context);
                        }
                        _ => match Self::read_dxf_source(&path) {
                            Ok(source) => self.open_drawing_import(path, source),
                            Err(reason) => self.report_import_failure(&path, &reason),
                        },
                    }
                }
            }
            AppCommand::ImportDrawingUnderlay => {
                if let Some(path) = self.choose_underlay_import_path() {
                    self.file.activity.underlay.revision_of = None;
                    self.start_underlay_read(path, None, None);
                }
            }
            AppCommand::CompareUnderlayRevision => self.begin_underlay_revision(),
            AppCommand::ExportDrawingDxf => {
                self.export_from_menu("dxf", Self::export_current_profiles_dxf_to);
            }
            AppCommand::ExportExactStep => {
                self.export_from_menu("step", Self::export_current_model_step_to);
            }
            AppCommand::ExportExactIges => {
                self.export_from_menu("iges", Self::export_current_model_iges_to);
            }
            AppCommand::ExportMeshStl => {
                self.export_from_menu("stl", Self::export_current_model_stl_to);
            }
            AppCommand::ExportPrintThreeMf => {
                self.export_from_menu("3mf", Self::export_current_model_three_mf_to);
            }
            AppCommand::ExportBlenderGlb => {
                self.export_from_menu("glb", Self::export_current_model_glb_to);
            }
            AppCommand::ExportSketchupDae => {
                self.export_from_menu("dae", Self::export_current_model_dae_to);
            }
            AppCommand::ExportViewer => {
                self.export_from_menu("ketchup-view", Self::export_current_model_viewer_to);
            }
            AppCommand::ExportGeneralFabrication => {
                self.export_from_menu("csv", Self::export_current_general_fabrication_to);
            }
            AppCommand::ExportWeldmentCutList => {
                self.export_from_menu("csv", Self::export_current_member_cut_list_to);
            }
            AppCommand::ExportProjectDrawings => self.open_project_drawings_window(),
            AppCommand::ExportSheetMetalManufacturing => {
                match self.sole_exportable_sheet_metal_feature_id() {
                    Ok(feature_id) => self.export_from_menu("dxf", |app, path| {
                        app.export_current_sheet_metal_manufacturing_to(feature_id, path)
                    }),
                    Err(error) => {
                        self.digest = self.catalog.format(
                            "error-export-general-fabrication",
                            &BTreeMap::from([
                                ("path", "sheet-metal flat pattern".to_owned()),
                                ("reason", error.to_string()),
                            ]),
                        );
                    }
                }
            }
            AppCommand::ReviewCamExport => {
                let plan_id = self
                    .document
                    .current()
                    .cam_plans()
                    .next()
                    .map(|plan| plan.id());
                match (plan_id, super::cam_export::cam_dialect_choices()) {
                    (None, _) => {
                        self.reviews.cam_export_dialog = None;
                        self.digest = self.catalog.text("cam-review-no-plan");
                    }
                    (Some(_), Err(error)) => {
                        self.reviews.cam_export_dialog = None;
                        self.digest = error.to_string();
                    }
                    (Some(plan_id), Ok(dialect_choices)) => {
                        self.reviews.cam_export_dialog = Some(CamExportDialog {
                            plan_id,
                            operation: Default::default(),
                            face: None,
                            dialect_id: dialect_choices
                                .first()
                                .map_or_else(String::new, |(id, _)| id.clone()),
                            dialect_choices,
                            review: None,
                            running: None,
                        });
                    }
                }
            }
            AppCommand::ReviewStaticFea => {
                let result = (|| {
                    let selected = self
                        .selected_root_occurrence_ids()
                        .map_err(|error| self.root_occurrence_selection_error(&error))?;
                    if selected.len() != 1 {
                        return Err(self.catalog.refusal("fea-review-select-one"));
                    }
                    let occurrence_id = *selected.iter().next().expect("one selected occurrence");
                    let snapshot = self.document.current();
                    let occurrence = snapshot
                        .occurrence(occurrence_id)
                        .ok_or_else(|| self.catalog.refusal("fea-review-select-one"))?;
                    let terminals =
                        exact_body_terminal_features(&snapshot, occurrence.definition_id())
                            .map_err(|error| failed("fea_review.terminal_features", error))?;
                    let terminal_features = terminals.values().copied().collect::<Vec<_>>();
                    let [feature_id] = terminal_features.as_slice() else {
                        return Err(self.catalog.refusal("fea-review-one-body"));
                    };
                    Ok(FeaReviewDialog {
                        document_id: snapshot.document_id(),
                        definition_id: occurrence.definition_id(),
                        feature_id: *feature_id,
                        occurrence_id,
                        case_id: "linear-static-case".to_owned(),
                        youngs_modulus_mpa: "200000".to_owned(),
                        poisson_ratio: "0.3".to_owned(),
                        yield_strength_mpa: "250".to_owned(),
                        constrained_face_ordinals: "0".to_owned(),
                        loaded_face_ordinal: "1".to_owned(),
                        traction_x_n_per_mm2: "0".to_owned(),
                        traction_y_n_per_mm2: "0".to_owned(),
                        traction_z_n_per_mm2: "-1".to_owned(),
                        coarse_deflection_mm: "0.3".to_owned(),
                        fine_deflection_mm: "0.12".to_owned(),
                        review: None,
                        running: None,
                    })
                })();
                match result {
                    Ok(dialog) => self.reviews.fea_review_dialog = Some(dialog),
                    Err(error) => self.digest = error.reason_text().to_owned(),
                }
            }
            AppCommand::ReviewSteadyThermal => match ThermalReviewDialog::for_selection(self) {
                Ok(dialog) => self.reviews.thermal_review_dialog = Some(dialog),
                Err(error) => self.digest = error.reason_text().to_owned(),
            },
            AppCommand::ReviewLocalPdm => {
                let snapshot = self.document.current();
                let repository = self
                    .file
                    .path
                    .as_deref()
                    .and_then(Path::parent)
                    .map_or_else(
                        || PathBuf::from(".ketchup-pdm"),
                        |parent| parent.join(".ketchup-pdm"),
                    );
                self.reviews.pdm_review_dialog = Some(PdmReviewDialog {
                    source: PdmSourceIdentity::observed(&snapshot, self.document.mutation_epoch()),
                    repository: repository.display().to_string(),
                    parent_release_id: String::new(),
                    release_id: String::new(),
                    compare_release_id: String::new(),
                    dependencies: String::new(),
                    actor: "local-user".to_owned(),
                    note: String::new(),
                    catalog: Vec::new(),
                    opened: None,
                    comparison: None,
                });
            }
            AppCommand::ExportHomagMpr => {
                // Several parts get one program per piece in a ZIP (MF-102).
                let several_parts =
                    self.current_general_fabrication_projection()
                        .is_ok_and(|projection| {
                            projection
                                .bom
                                .rows
                                .iter()
                                .filter(|row| row.item_kind.is_shop_made())
                                .count()
                                > 1
                        });
                let extension = if several_parts { "mpr-zip" } else { "mpr" };
                self.export_from_menu(extension, Self::export_current_model_homag_mpr_to);
            }
            AppCommand::ExportHundeggerBtlx => {
                self.export_from_menu("btlx", Self::export_current_model_btlx_to);
            }
            AppCommand::ExportWorkshopPackage => {
                self.export_from_menu("workshop-zip", Self::export_current_workshop_package_to);
            }
            AppCommand::ExportShaperOrigin => {
                self.export_from_menu("shaper-zip", Self::export_current_shaper_origin_to);
            }
            AppCommand::New | AppCommand::Open => {}
            _ => unreachable!("only file commands are routed here"),
        }
    }

    /// Runs one export the menu chose a file for. The export has shown its outcome in
    /// the digest; the menu has no caller to pass a refusal on to, so it is logged with
    /// its cause too (review 2026-11-04 TST-140).
    fn export_from_menu(
        &mut self,
        extension: &str,
        export: impl FnOnce(
            &mut Self,
            &Path,
        )
            -> Result<crate::export_bundle::Written, crate::export_bundle::ExportError>,
    ) {
        let Some(path) = self.choose_export_path(extension) else {
            return;
        };
        if let Err(error) = export(self, &path) {
            ketchup_rejection::log!("{extension} export to {} refused: {error}", path.display());
        }
    }

    #[must_use]
    pub fn document_revision(&self) -> u64 {
        self.document.current().revision_id()
    }

    #[must_use]
    pub fn document_snapshot(&self) -> Snapshot {
        self.document.current()
    }

    #[must_use]
    pub fn revision_catalog(&self) -> Vec<ketchup_model::document::RevisionCatalogEntry> {
        self.document.revision_catalog()
    }

    /// Canonical identity of the active document: schema, units, IDs,
    /// hierarchy, parameters, transforms, and sharing folded into one value.
    #[must_use]
    pub fn canonical_digest(&self) -> String {
        self.document.current().canonical_digest()
    }

    #[must_use]
    pub fn last_side_effect_receipt(&self) -> Option<&SideEffectAuthorizationReceipt> {
        self.side_effect_receipts.last()
    }

    #[must_use]
    pub fn side_effect_receipt_count(&self) -> usize {
        self.side_effect_receipts.len()
    }

    pub fn is_dirty(&self) -> bool {
        self.file.recovery_open.is_some()
            || self.document.history_digest() != self.file.saved_digest
            || self.drawings.unsaved
            || self.viewer_prep.unsaved
    }

    /// Opens a native Kečup document from a caller-provided path.
    pub fn open_document_path(&mut self, path: &Path) -> bool {
        self.open_document_from(path)
    }

    /// Path the active document is bound to, if it has been saved or opened.
    #[must_use]
    pub fn document_path(&self) -> Option<&Path> {
        self.file.path.as_deref()
    }

    /// Corrupt-primary path whose backup is active until an explicit Save As succeeds.
    #[must_use]
    pub fn recovery_requested_path(&self) -> Option<&Path> {
        self.file
            .recovery_open
            .as_ref()
            .map(|recovery| recovery.requested_path.as_path())
    }

    /// Actual backup source supplying the active recovered document.
    #[must_use]
    pub fn recovery_source_path(&self) -> Option<&Path> {
        self.file
            .recovery_open
            .as_ref()
            .map(|recovery| recovery.source_path.as_path())
    }

    /// The action digest the shell is currently reporting to the user.
    #[must_use]
    pub fn action_digest(&self) -> &str {
        &self.digest
    }

    /// The localization catalog the shell paints with.
    ///
    /// Acceptance tests resolve expected labels through this catalog instead of
    /// hard-coding English, so a translation change cannot break them.
    #[must_use]
    pub fn catalog(&self) -> &LocaleCatalog {
        &self.catalog
    }

    #[must_use]
    pub fn document_height_mm(&self) -> f64 {
        self.box_height_mm(INITIAL_BOX_DEFINITION)
            .expect("the initial box definition exists")
    }

    #[must_use]
    pub fn can_undo(&self) -> bool {
        self.document.visible_undo_steps() > 0
    }

    #[must_use]
    pub fn can_redo(&self) -> bool {
        self.document.visible_redo_steps() > 0
    }

    pub(crate) fn mutate_document_with_work_recovery<T, E>(
        &mut self,
        checkpoint: super::work_recovery_activity::Checkpoint,
        mutate: impl FnOnce(&mut DocumentStore) -> Result<T, E>,
    ) -> Result<
        (T, Option<ketchup_model::persistence::FilePersistenceError>),
        WorkRecoveryMutationError<E>,
    > {
        // While a checkpoint is written on a thread the edit does not wait for it
        // (0.5 s for an imported 2.6 million triangles): its own checkpoint is left
        // due, as while a file is read, and the frame writes it once that one is in.
        let checkpoint_pending = !self.settle_background_checkpoint(false);
        if let Err(error) = self.acquire_work_recovery_lock() {
            let path = self
                .checkpoint_target()
                .map(|(path, _)| path)
                .unwrap_or_default();
            // Another window holds this file's crash backup: nothing was saved.
            if matches!(
                error,
                ketchup_model::persistence::FilePersistenceError::ExternalConflict
            ) {
                self.digest = self.catalog.format(
                    "error-edit-file-in-other-window",
                    &BTreeMap::from([("path", path.display().to_string())]),
                );
            } else {
                self.report_file_persistence_error("error-save-document", &path, &error);
            }
            return Err(WorkRecoveryMutationError::Recovery(error));
        }
        let document_path = self
            .file
            .path
            .clone()
            .filter(|_| !self.file.work_recovery_off);
        let checkpoint_target = self.checkpoint_target();
        let recovery_open = self.file.recovery_open.is_some();
        let saved_digest = self.file.saved_digest.clone();
        let container_data = &self.file.container_data;
        let work_recovery_identity = self.file.work_recovery_identity;
        let work_recovery_digest = self.file.work_recovery_digest.clone();
        // As in `refresh_work_recovery_checkpoint`: while a file is read, a checkpoint
        // (from a late exact result, say) would bring back edits the user discarded.
        let reading = self.reading_document();
        let mut next_work_recovery_identity = work_recovery_identity;
        let mut publication_error = None;
        let mut on_thread = false;
        let result = self.document.try_canonical_transaction(
            |document| mutate(document).map_err(WorkRecoveryMutationError::Mutation),
            |document| {
                if checkpoint_pending {
                    return Ok(());
                }
                let dirty = recovery_open || document.history_digest() != saved_digest;
                if !dirty {
                    if let Some(path) = document_path.as_deref() {
                        ketchup_model::persistence::clear_work_recovery(
                            path,
                            work_recovery_identity,
                        )
                        .map_err(WorkRecoveryMutationError::Recovery)?;
                    }
                    next_work_recovery_identity = None;
                    return Ok(());
                }
                let Some((path, identity)) = checkpoint_target
                    .as_ref()
                    .map(|(path, identity)| (path.as_path(), *identity))
                    .filter(|_| !reading)
                else {
                    return Ok(());
                };
                // A mutation that left the history as the checkpoint already holds it
                // (a carried-forward exact publication) has nothing new to recover.
                if work_recovery_identity.is_some()
                    && work_recovery_digest
                        .as_deref()
                        .is_some_and(|digest| *digest == document.history_digest())
                {
                    return Ok(());
                }
                if checkpoint == super::work_recovery_activity::Checkpoint::OnThread {
                    on_thread = true;
                    return Ok(());
                }
                match ketchup_model::persistence::publish_work_recovery(
                    path,
                    document,
                    container_data,
                    identity,
                    work_recovery_identity,
                ) {
                    Ok(identity) => next_work_recovery_identity = Some(identity),
                    Err(error) => {
                        if let Some(identity) = error.published_identity(
                            &ketchup_model::persistence::work_recovery_path(path),
                        ) {
                            next_work_recovery_identity = Some(identity);
                            publication_error = Some(error);
                        } else {
                            return Err(WorkRecoveryMutationError::Recovery(error));
                        }
                    }
                }
                Ok(())
            },
        );
        if !checkpoint_pending
            && ((result.is_ok() && next_work_recovery_identity.is_none() && !on_thread)
                || (result.is_err() && work_recovery_identity.is_none()))
        {
            self.file.work_recovery_lock = None;
        }
        match result {
            Ok(value) if checkpoint_pending => Ok((value, None)),
            Ok(value) => {
                self.file.work_recovery_identity = next_work_recovery_identity;
                // A skipped checkpoint stays due, for the frame after a cancelled open.
                self.file.work_recovery_digest =
                    (self.is_dirty() && checkpoint_target.is_some() && !reading && !on_thread)
                        .then(|| self.document.history_digest());
                if on_thread {
                    self.start_background_checkpoint();
                }
                if let Some(error) = &publication_error {
                    let path = checkpoint_target
                        .as_ref()
                        .map_or_else(|| Path::new(""), |(path, _)| path.as_path());
                    self.report_file_persistence_error("error-save-document", path, error);
                }
                Ok((value, publication_error))
            }
            Err(
                error @ (WorkRecoveryMutationError::Mutation(_)
                | WorkRecoveryMutationError::Program(_)),
            ) => Err(error),
            Err(WorkRecoveryMutationError::Recovery(error)) => {
                let path = document_path
                    .as_deref()
                    .map(ketchup_model::persistence::work_recovery_path)
                    .unwrap_or_default();
                self.report_file_persistence_error("error-save-document", &path, &error);
                Err(WorkRecoveryMutationError::Recovery(error))
            }
        }
    }

    pub(crate) fn complete_mutation_with_work_recovery<T, E>(
        &mut self,
        mutate: impl FnOnce(&mut DocumentStore) -> Result<T, E>,
    ) -> Result<T, WorkRecoveryMutationError<E>> {
        self.complete_mutation_with_publication(
            super::work_recovery_activity::Checkpoint::WithEdit,
            |document| mutate(document).map(|value| (value, ())),
            |_, ()| {},
        )
    }

    pub(crate) fn apply_batch_with_work_recovery(
        &mut self,
        batch: &CommandBatch,
    ) -> Result<(), WorkRecoveryMutationError<CanonicalError>> {
        self.apply_drawing_batch_with_work_recovery(batch)
            .map(|_| ())
    }

    /// [`Self::apply_batch_with_work_recovery`], with what the batch changed of the program
    /// sections that follow a drawing it edits.
    pub(crate) fn apply_drawing_batch_with_work_recovery(
        &mut self,
        batch: &CommandBatch,
    ) -> Result<
        Vec<crate::live_bridge::underlay_binding::FollowedChange>,
        WorkRecoveryMutationError<CanonicalError>,
    > {
        if let Some((source, plan, changes)) = self
            .plan_underlay_program_update(batch)
            .map_err(|error| WorkRecoveryMutationError::Program(Box::new(error)))?
        {
            return self
                .publish_underlay_program_update(batch, source, plan)
                .map(|_| changes)
                .map_err(|error| WorkRecoveryMutationError::Program(Box::new(error)));
        }
        self.complete_mutation_with_work_recovery(|document| {
            document.apply_batch(batch).map(|_| ())
        })
        .map(|()| Vec::new())
    }

    pub(crate) fn commit_proposal_with_work_recovery(
        &mut self,
        proposal: &Proposal,
    ) -> Result<(), WorkRecoveryMutationError<ProposalCommitError>> {
        self.commit_verified_proposal_with_work_recovery(proposal)
            .map(|_| ())
    }

    pub(crate) fn commit_verified_proposal_with_work_recovery(
        &mut self,
        proposal: &Proposal,
    ) -> Result<
        ketchup_model::document::VerifiedProposalCommit,
        WorkRecoveryMutationError<ProposalCommitError>,
    > {
        if let Some((source, plan, _)) = self
            .plan_underlay_program_update(proposal.batch())
            .map_err(|error| WorkRecoveryMutationError::Program(Box::new(error)))?
        {
            // Verify the original proposal (including authority/staleness) before
            // extending it with deterministic program-derived commands.
            self.document
                .fork_for_planning()
                .commit_verified_proposal(proposal)
                .map_err(WorkRecoveryMutationError::Mutation)?;
            return self
                .publish_underlay_program_update(proposal.batch(), source, plan)
                .map_err(|error| WorkRecoveryMutationError::Program(Box::new(error)));
        }
        self.complete_mutation_with_work_recovery(|document| {
            document.commit_verified_proposal(proposal)
        })
    }

    pub(crate) fn commit_verified_proposal_with_container_work_recovery(
        &mut self,
        proposal: &Proposal,
        staged_container: ContainerData,
    ) -> Result<
        ketchup_model::document::VerifiedProposalCommit,
        WorkRecoveryMutationError<ProposalCommitError>,
    > {
        self.with_staged_container(staged_container, |app| {
            app.commit_verified_proposal_with_work_recovery(proposal)
        })
    }

    /// [`Self::apply_batch_with_work_recovery`] of a batch that reads blobs of
    /// `staged_container`, the document's container with them added.
    pub(crate) fn apply_batch_with_container_work_recovery(
        &mut self,
        batch: &CommandBatch,
        staged_container: ContainerData,
    ) -> Result<(), WorkRecoveryMutationError<CanonicalError>> {
        self.with_staged_container(staged_container, |app| {
            app.apply_batch_with_work_recovery(batch)
        })
    }

    /// `mutate` with `staged_container` as the document's container, which stays unless
    /// the mutation fails before it is published.
    fn with_staged_container<T, E>(
        &mut self,
        staged_container: ContainerData,
        mutate: impl FnOnce(&mut Self) -> Result<T, WorkRecoveryMutationError<E>>,
    ) -> Result<T, WorkRecoveryMutationError<E>> {
        let previous_container = std::mem::replace(&mut self.file.container_data, staged_container);
        let result = mutate(self);
        if result.as_ref().is_err_and(|error| {
            let published = match error {
                WorkRecoveryMutationError::Recovery(error) => matches!(
                    error,
                    ketchup_model::persistence::FilePersistenceError::Published { .. }
                ),
                WorkRecoveryMutationError::Program(error) => matches!(
                    error.as_ref(),
                    ketchup_application::RuleProgramApplyError::Session(
                        ketchup_application::SessionError::Persistence(
                            ketchup_model::persistence::FilePersistenceError::Published { .. }
                        )
                    )
                ),
                WorkRecoveryMutationError::Mutation(_) => false,
            };
            !published
        }) {
            self.file.container_data = previous_container;
        }
        result
    }

    pub(crate) fn mutate_history_with_work_recovery(
        &mut self,
        mutate: impl FnOnce(&mut DocumentStore) -> Option<Snapshot>,
    ) -> bool {
        self.complete_mutation_with_work_recovery(|document| {
            Ok::<_, std::convert::Infallible>(mutate(document))
        })
        .is_ok_and(|snapshot| snapshot.is_some())
    }

    pub fn undo(&mut self) -> bool {
        if self.cancel_ephemeral_edit_for_history() {
            return false;
        }
        if !self.mutate_history_with_work_recovery(DocumentStore::undo) {
            return false;
        }
        self.invalidate_pending_import_reviews();
        self.clear_ephemeral_edit_state();
        self.end_transform_correction();
        self.cancel_rectangle_sketch();
        self.parameter.editor_node = None;
        self.parameter.provenance = None;
        self.parameter.last_recomputed_nodes.clear();
        self.reconcile_selection();
        self.status_key = "status-undo";
        // An Undo that gives the program back (the notice's "Undo the edit"
        // among them) warns again when an edit detaches it next.
        if self.document.current_rule_program().is_some() {
            self.program_detach_warned = false;
        }
        true
    }

    pub fn redo(&mut self) -> bool {
        if self.cancel_ephemeral_edit_for_history() {
            return false;
        }
        if !self.mutate_history_with_work_recovery(DocumentStore::redo) {
            return false;
        }
        self.invalidate_pending_import_reviews();
        self.clear_ephemeral_edit_state();
        self.end_transform_correction();
        self.cancel_rectangle_sketch();
        self.parameter.editor_node = None;
        self.parameter.provenance = None;
        self.parameter.last_recomputed_nodes.clear();
        self.reconcile_selection();
        self.status_key = "status-redo";
        true
    }

    pub(crate) fn show_pdm_review_window(&mut self, context: &egui::Context) {
        let Some(mut pending) = self.reviews.pdm_review_dialog.take() else {
            return;
        };
        let mut open = true;
        let mut refresh = false;
        let mut open_release = false;
        let mut compare = false;
        let mut create = false;
        let mut cancel = false;
        egui::Window::new(self.catalog.text("pdm-review-title"))
            .id(egui::Id::new("local-pdm-review"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .show(context, |ui| {
                ui.label(format!(
                    "Revision {} · Epoch {} · SHA-256 {}",
                    pending.source.revision,
                    pending.source.mutation_epoch,
                    pending.source.canonical_digest
                ));
                for (label, value) in [
                    ("pdm-repository", &mut pending.repository),
                    ("pdm-parent-release", &mut pending.parent_release_id),
                    ("pdm-release-id", &mut pending.release_id),
                    ("pdm-compare-release", &mut pending.compare_release_id),
                    ("pdm-audit-actor", &mut pending.actor),
                    ("pdm-audit-note", &mut pending.note),
                ] {
                    ui.horizontal(|ui| {
                        ui.label(self.catalog.text(label));
                        ui.text_edit_singleline(value);
                    });
                }
                ui.label(self.catalog.text("pdm-dependencies"));
                ui.text_edit_multiline(&mut pending.dependencies);
                ui.label(self.catalog.text("pdm-dependencies-help"));
                if !pending.catalog.is_empty() {
                    ui.separator();
                    ui.label(self.catalog.format(
                        "pdm-catalog-count",
                        &BTreeMap::from([("count", pending.catalog.len().to_string())]),
                    ));
                    for entry in pending.catalog.iter().rev().take(4) {
                        ui.monospace(format!(
                            "{} · r{} · {} · {} dependencies",
                            entry.release_id,
                            entry.revision,
                            entry.audit.actor,
                            entry.dependency_count
                        ));
                    }
                }
                if let Some(manifest) = &pending.opened {
                    ui.separator();
                    ui.label(self.catalog.text("pdm-open-verified"));
                    ui.monospace(format!(
                        "{} · r{} · SHA-256 {}",
                        manifest.release_id,
                        manifest.document.revision,
                        manifest.document.canonical_digest
                    ));
                }
                if let Some(comparison) = &pending.comparison {
                    ui.separator();
                    let verdict = match comparison.conflict_verdict {
                        ReleaseConflictVerdict::AlreadyCurrent => "already current",
                        ReleaseConflictVerdict::FastForward => "fast forward",
                        ReleaseConflictVerdict::IncomingBehind => "incoming behind",
                        ReleaseConflictVerdict::DivergedConflict => "diverged conflict",
                        ReleaseConflictVerdict::UnrelatedConflict => "unrelated conflict",
                    };
                    ui.label(format!(
                        "{}: {verdict} · document changed: {} · dependency changes: {}",
                        self.catalog.text("pdm-comparison"),
                        comparison.document_changed,
                        comparison.dependency_changes.len()
                    ));
                }
                ui.horizontal(|ui| {
                    if ui
                        .button(self.catalog.text("pdm-catalog-refresh"))
                        .clicked()
                    {
                        refresh = true;
                    }
                    if ui.button(self.catalog.text("pdm-open-release")).clicked() {
                        open_release = true;
                    }
                    if ui
                        .button(self.catalog.text("pdm-compare-releases"))
                        .clicked()
                    {
                        compare = true;
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button(self.catalog.text("pdm-confirm-create")).clicked() {
                        create = true;
                    }
                    if ui.button(self.catalog.text("dialog-cancel")).clicked() {
                        cancel = true;
                    }
                });
            });

        let cancelled = AtomicBool::new(false);
        let current =
            PdmDocumentState::observed(self.document.current(), self.document.mutation_epoch());
        if refresh {
            match self.reviews.pdm.catalog(
                &current,
                &pending.source,
                &pending.repository,
                &cancelled,
            ) {
                Ok(catalog) => {
                    if let Some(latest) = catalog
                        .iter()
                        .rev()
                        .find(|entry| entry.document_id == self.document.current().document_id().0)
                    {
                        if pending.parent_release_id.is_empty() {
                            pending.parent_release_id.clone_from(&latest.release_id);
                        }
                        if pending.release_id.is_empty() {
                            pending.release_id.clone_from(&latest.release_id);
                        }
                    }
                    pending.catalog = catalog;
                    self.digest = self.catalog.text("pdm-catalog-ready");
                }
                Err(error) => self.digest = error.to_string(),
            }
        }
        if open_release {
            match self.reviews.pdm.open(
                &current,
                &pending.source,
                &pending.repository,
                pending.release_id.trim(),
                &cancelled,
            ) {
                Ok(release) => {
                    pending.opened = Some(release.manifest);
                    self.digest = self.catalog.text("pdm-open-verified");
                }
                Err(error) => self.digest = error.to_string(),
            }
        }
        if compare {
            match self.reviews.pdm.compare(
                &current,
                &pending.source,
                &pending.repository,
                pending.release_id.trim(),
                pending.compare_release_id.trim(),
                &cancelled,
            ) {
                Ok(comparison) => {
                    pending.comparison = Some(comparison);
                    self.digest = self.catalog.text("pdm-comparison-ready");
                }
                Err(error) => self.digest = error.to_string(),
            }
        }
        if create {
            let result = (|| {
                let dependencies = pending
                    .dependencies
                    .lines()
                    .filter(|line| !line.trim().is_empty())
                    .map(|line| {
                        line.split_once('=')
                            .map(|(logical, source)| (logical.trim(), source.trim()))
                            .filter(|(logical, source)| !logical.is_empty() && !source.is_empty())
                            .map(|(logical, source)| ReleaseDependencyInput::new(logical, source))
                            .ok_or_else(|| {
                                Rejection::new("pdm.dependency_line", RejectionPhase::Validation)
                                    .target(line.to_owned())
                                    .reason(format!(
                                        "PDM dependency line {line:?} must use logical/path=source/path"
                                    ))
                            })
                    })
                    .collect::<Result<Vec<_>, Rejection>>()?;
                let request = PdmCreateReleaseRequest {
                    repository: PathBuf::from(pending.repository.trim()),
                    parent_release_id: (!pending.parent_release_id.trim().is_empty())
                        .then(|| pending.parent_release_id.trim().to_owned()),
                    dependencies,
                    audit: ReleaseAudit::new(
                        pending.actor.trim(),
                        current_unix_time_ms()?,
                        pending.note.trim(),
                    ),
                };
                self.reviews
                    .pdm
                    .create(
                        &current,
                        &self.file.container_data,
                        &pending.source,
                        &request,
                        true,
                        &cancelled,
                    )
                    .map_err(|error| failed("pdm.create", error))
            })();
            match result {
                Ok(manifest) => {
                    pending.release_id.clone_from(&manifest.release_id);
                    pending.parent_release_id.clone_from(&manifest.release_id);
                    pending.opened = Some(manifest);
                    self.digest = self.catalog.text("pdm-release-created");
                }
                Err(error) => self.digest = error.reason_text().to_owned(),
            }
        }
        if open && !cancel {
            self.reviews.pdm_review_dialog = Some(pending);
        }
    }
}

/// What the user is asked to confirm: the risk in a few words, and lines listing
/// what it touches beyond its path.
struct Asked<'a> {
    risk: &'a str,
    listed: &'a [String],
}

fn current_unix_time_ms() -> Result<u64, Rejection> {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| failed("clock", error))?
        .as_millis();
    u64::try_from(millis).map_err(|error| failed("clock", error))
}
