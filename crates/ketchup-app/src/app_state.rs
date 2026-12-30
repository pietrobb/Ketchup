//! The shell state of [`crate::KetchupApp`] grouped by what it serves, so each
//! part of the window owns one small struct instead of loose fields.

use super::*;

/// The open file: where it lives, what was saved, and the recovery and
/// migration reviews around opening it.
pub(crate) struct FileState {
    pub(crate) activity: crate::app::file_activity::FileActivity,
    pub(crate) container_data: ketchup_model::persistence::ContainerData,
    pub(crate) review_candidate: Option<ketchup_model::persistence::LoadOutcome>,
    pub(crate) migration_review_plan: Option<MigrationReviewPlan>,
    pub(crate) recovery_open: Option<RecoveryOpenState>,
    pub(crate) path: Option<PathBuf>,
    pub(crate) identity: Option<ketchup_model::persistence::FileIdentity>,
    pub(crate) work_recovery_identity: Option<ketchup_model::persistence::FileIdentity>,
    pub(crate) work_recovery_lock: Option<ketchup_model::persistence::WorkRecoveryLock>,
    /// The file's folder is read-only, so it was opened without a work-recovery
    /// checkpoint and edits are not checkpointed until it is saved elsewhere.
    pub(crate) work_recovery_off: bool,
    pub(crate) pending_work_recovery_cleanup:
        Option<(PathBuf, ketchup_model::persistence::FileIdentity)>,
    pub(crate) work_recovery_digest: Option<String>,
    pub(crate) saved_digest: String,
    /// Counts the documents the window has held: New and each open take the next,
    /// so what was begun for one is not applied to another (review 2026-11-06).
    pub(crate) generation: u64,
}

/// A file opened from a recovery copy in place of the one the user asked for.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct RecoveryOpenState {
    pub(crate) requested_path: PathBuf,
    pub(crate) source_path: PathBuf,
    /// The file a work-recovery checkpoint opened in its place was made from;
    /// the window's own checkpoints are made from it too. None for a backup.
    pub(crate) work_recovery_base: Option<ketchup_model::persistence::FileIdentity>,
}

/// The live AI bridge and the consent that attaches it.
pub(crate) struct LiveState {
    pub(crate) bridge: Option<live_bridge::LiveBridge>,
    pub(crate) consent_broker: Option<live_bridge::consent::ConsentBroker>,
    pub(crate) consent_attached: bool,
    /// The client that started this window (`open_window`) holds it until its
    /// connection ends; another client's attach then takes the window over.
    pub(crate) launch_attached: bool,
    /// The name the attached AI gives itself (MCP `clientInfo`), shown in the
    /// status line; on each new attach the name it gave when it asked.
    pub(crate) client_name: Option<String>,
    /// The AI the attached one took the window over from, as the status line
    /// and the Connect tab name it (owner decision R2 of review 2026-11-19 og).
    pub(crate) previous_client: Option<String>,
    /// The files the window's AI wrote, listed in the Connect tab.
    pub(crate) write_log: live_bridge::write_log::WriteLog,
    /// An export a client asked for is running: its loss report goes back to the
    /// client instead of a lossy-conversion prompt. It replaces an existing file only
    /// with `client_overwrite`: unasked the pair Kečup wrote there and nobody changed
    /// since, any other once the user agrees in the window.
    /// Holds the request's cancel flag, set once the client's connection ends.
    pub(crate) client_export: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    pub(crate) client_overwrite: bool,
    /// The parts that export writes instead of the visible ones, when the client chose them.
    pub(crate) client_parts:
        Option<std::sync::Arc<live_bridge::interchange::chosen_parts::ChosenParts>>,
    /// Whether a client's export may replace a file it did not write: asked in
    /// the window after the request is answered, not while it waits.
    pub(crate) replace_asks: live_bridge::consent::replace_consent::ReplaceAsks,
    /// Plugins the user allowed in this window, each bound to its files' hashes
    /// and the permissions shown; nothing is kept after the window closes.
    pub(crate) plugin_consents: Vec<live_bridge::plugin_consent::PluginConsent>,
    pub(crate) plugin_menu: live_bridge::plugin_menu::PluginMenu,
    pub(crate) variants: live_bridge::variant_window::VariantDock,
    /// A pattern confirmed in the window, sent as one MCP CAD edit.
    pub(crate) edits: live_bridge::window_edit::WindowEdits,
    /// What Claude Code and Codex start as `ketchup`, read when Connect AI opens.
    pub(crate) harnesses: Option<Vec<crate::live_bridge::mcp_setup::HarnessRow>>,
    /// How the rows are read, off the window's thread.
    pub(crate) harness_rows: fn(&std::path::Path) -> Vec<crate::live_bridge::mcp_setup::HarnessRow>,
    /// The rows being read, or a client being set up.
    pub(crate) harness_work: Option<crate::app::connect_ai::HarnessWork>,
    /// Why Connect could not make this the window a `connect` without an id
    /// goes to (#2687 point 16); the AI then asks which window.
    pub(crate) chosen_window_error: Option<std::io::Error>,
    /// The start-up check for a client that starts a deleted Kečup.
    pub(crate) stale_clients: crate::app::stale_ai_clients::StaleClientCheck,
}

/// Push/Pull input and the last committed push/pull.
pub(crate) struct PushPullState {
    pub(crate) distance_input: String,
    pub(crate) smart_proposal: Option<SmartPushPullProposal>,
    pub(crate) smart_planning: Option<SmartPushPullPlanning>,
    pub(crate) last: Option<LastPushPull>,
    /// How far the last Push/Pull went, which a double click does again to another face.
    pub(crate) repeats_mm: Option<f64>,
    /// The text that tells of an outline which does not divide what was pushed last.
    pub(crate) note: Option<&'static str>,
    /// When and where the press that began the open gesture was.
    pub(crate) pressed: Option<(f64, Pos2)>,
    /// The last re-planned preview and the command digest it re-planned to,
    /// `None` when the preview no longer re-plans to itself.
    pub(crate) preview_check: std::cell::RefCell<Option<(PreviewCheckKey, Option<String>)>>,
}

/// Targets and typed inputs of the solid tools (revolve, pocket editor).
pub(crate) struct SolidToolInputs {
    pub(crate) target: Option<SelectionId>,
    pub(crate) revolve: Option<RevolveToolState>,
    /// The value Fillet, Chamfer or Shell offers for what is picked next.
    pub(crate) finish_offer: String,
    pub(crate) pocket_editor_feature: Option<FeatureId>,
    pub(crate) pocket_depth_input: String,
    /// The depth the input was loaded from; the input differs only after typing.
    pub(crate) pocket_depth_source: String,
    /// A click of Pull area that waits for the regions of the drawings to be found off
    /// the UI thread (review 2026-10-26 UO-40).
    pub(crate) area_click_awaits_regions: Option<crate::app::underlay_extrude::AreaClick>,
    /// Clicks of the Hatch tool that wait for the regions of the drawing to be found off
    /// the UI thread (Peťo #16428 k44473, bod 11).
    pub(crate) hatch_clicks_await_regions: Vec<crate::app::underlay_hatch_tool::HatchClick>,
    /// A 2D edit of a drawing that waits for the regions of the areas that follow it to be
    /// found off the UI thread (review 2026-10-29 UO-40).
    pub(crate) drawing_edit_awaits_regions: Option<crate::app::underlay_edit::AwaitedDrawingEdit>,
}

/// The running Move/Rotate/Scale session, its typed input and a correction of
/// the last transform.
pub(crate) struct TransformToolState {
    pub(crate) session: Option<ToolSession>,
    pub(crate) input: TransformInputInterpreter,
    pub(crate) correction: Option<CorrectionSession>,
    pub(crate) drawing_copy: Option<crate::gesture::DrawingCopyCorrection>,
}

impl TransformToolState {
    pub(crate) fn end_correction(&mut self) {
        self.correction = None;
        self.drawing_copy = None;
    }
}

/// The typed value box under the viewport.
pub(crate) struct ValueBox {
    pub(crate) input: String,
    pub(crate) focus: bool,
    /// What the status line said of the last value refused.
    pub(crate) refusal: Option<String>,
}

/// The parameter editor and the provenance of the last recompute.
pub(crate) struct ParameterEditor {
    pub(crate) editor_node: Option<NodeId>,
    pub(crate) expression_input: String,
    pub(crate) canonical_source: String,
    pub(crate) provenance: Option<(DocumentId, u64, String)>,
    pub(crate) last_recomputed_nodes: BTreeSet<NodeId>,
}

/// Which validators the panel runs and its last report.
pub(crate) struct ValidatorPanel {
    pub(crate) selection: BTreeSet<&'static str>,
    pub(crate) report: Option<ValidatorPanelReport>,
    pub(crate) state: validator_ui::ValidatorPanelState,
}

/// Where the camera looks from, the viewport it draws into and a pending Zoom
/// Fit.
pub(crate) struct CameraState {
    pub(crate) projection_mode: ProjectionMode,
    pub(crate) distance_mm: f64,
    pub(crate) yaw: f32,
    pub(crate) pitch: f32,
    pub(crate) target_z: f64,
    pub(crate) zoom: f32,
    pub(crate) pan: Vec2,
    pub(crate) previous_view: Option<CameraViewState>,
    pub(crate) drag_active: bool,
    pub(crate) orbit_anchor: Option<(Vec3, Pos2)>,
    pub(crate) wheel_active: bool,
    pub(crate) viewport_rect: Option<Rect>,
    /// A saved view shown before the viewport was laid out; it is fitted to the window by the
    /// next frame.
    pub(crate) saved_view_pending: Option<ketchup_model::document::SavedCamera>,
    /// The saved view shown last, as it was saved and as the camera shows it in this window.
    pub(crate) saved_view_shown: Option<[ketchup_model::document::SavedCamera; 2]>,
    /// Zoom Fit was requested before the viewport was laid out or had anything
    /// to frame (e.g. right after launch); it is applied on the next frame that can.
    pub(crate) zoom_fit_pending: bool,
    /// The pending fit frames a just-opened document and must not replace its
    /// open/recovery status message.
    pub(crate) zoom_fit_pending_quiet: bool,
}

/// What the pointer is over and what it would snap to.
pub(crate) struct HoverState {
    pub(crate) target: Option<SelectionId>,
    /// The group or component a click takes instead of the part under the pointer.
    pub(crate) object: Option<crate::app::object_pick::PickedObject>,
    /// The profile a drawing tool just created, with the revision it created;
    /// Push/Pull targets it next while that revision is current.
    pub(crate) drawn_profile: Option<(u64, SelectionId)>,
    pub(crate) pick: Option<PickResult>,
    pub(crate) snap: Option<SnapResult>,
    pub(crate) overlap_index: usize,
    /// The non-front choice was made with Alt: it lasts while Alt is held or
    /// the pointer stays put, so a stray Alt never leaves a hidden part chosen.
    pub(crate) alt_choice: bool,
    /// The non-front face is hovered because the faces came in another order under a
    /// resting pointer; nobody chose it, so moving the pointer drops it.
    pub(crate) kept_tie: bool,
    pub(crate) pointer: Option<Pos2>,
    /// The face under the pointer as the drawing tools last read it.
    pub(crate) flat_face: RefCell<crate::app::flat_face::FlatFaceMemo>,
    pub(crate) sweep: RefCell<Option<crate::app::sweep_tool::HoveredSweep>>,
    /// What Push/Pull takes of the picked and of the hovered face or outline.
    pub(crate) rings: Vec<drawn_shape::HoveredRing>,
    pub(crate) projection_cache: RefCell<Option<InteractionProjectionCache>>,
    /// The parts below the open context, asked for by every pick and every painted frame.
    pub(crate) reach: RefCell<Option<crate::app::object_pick::PickReachCache>>,
    /// The parts the selection takes, asked for by the status line and the tool rail.
    pub(crate) selected_parts: RefCell<Option<crate::app::object_pick::SelectedPartsCache>>,
    /// What the copy commands would copy, asked for in every painted frame.
    pub(crate) copy_source: RefCell<
        Option<(
            crate::app::copy_selection::SelectedCopy,
            ketchup_application::copies::CopySource,
        )>,
    >,
    /// Set while the viewport's frame searches snaps: the searches take the
    /// parts the store's thread has answered and wait for none. A click
    /// waits for them before.
    pub(crate) answered_parts_only: std::cell::Cell<bool>,
    /// The last viewport frame asked for another to snap to parts that had
    /// not come.
    pub(crate) awaits_snaps: std::cell::Cell<bool>,
    /// The revision this viewport frame searches snaps in, and whether the last frame's `snap`
    /// was found in the same one.
    pub(crate) snapped_revision: std::cell::Cell<Option<u64>>,
    pub(crate) snap_is_current: std::cell::Cell<bool>,
    /// Exact parts missing from `snap_parts` with at least this many
    /// triangles together build their snaps off the UI thread.
    pub(crate) background_snap_triangles: usize,
    /// The snaps of exact parts, kept for parts an edit leaves as they were
    /// and for parts that only moved.
    pub(crate) snap_parts: crate::scene_snapping::SnapPartStore,
    /// Every exact part of the last snapshot `exact_projection` was asked for,
    /// keyed by that snapshot and the stamp of the results it used.
    pub(crate) exact_projection_cache:
        RefCell<Option<(ExactProjectionKey, ExactInteractionProjection)>>,
    /// Every mesh part of the last snapshot `mesh_projection` was asked for;
    /// rebuilding it per zoom step copied and rescanned a 2.6M-triangle STL.
    pub(crate) mesh_projection_cache: RefCell<Option<MeshInteractionProjection>>,
    /// The mesh bodies and triangle indices that projection and the hover's share.
    pub(crate) mesh_share: ketchup_interaction::mesh_projection::MeshShare,
    /// The last pick under the pointer passed a mesh whose triangle index is
    /// still being built, so it picked nothing yet (R1202ac-MESH-1300).
    pub(crate) mesh_indexing: std::cell::Cell<bool>,
    /// The triangle indices both cached projections pick with, built off the
    /// UI thread and kept for parts an edit leaves as they were.
    pub(crate) triangle_indices: ketchup_interaction::exact_projection::TriangleIndexStore,
    /// The parts the last two Select presses hit, the latest last (none for a
    /// press that picked an annotation): a double click opens a part only when
    /// both of its presses hit it.
    pub(crate) presses: [Option<InstancePath>; 2],
    /// Where on screen the last two Select presses were: a double click selects a whole
    /// drawing only when both were on the same spot, not two quick picks of two objects.
    pub(crate) press_points: [Option<Pos2>; 2],
    /// The top-level object of a drawing under the pointer while Select waits for a
    /// click: drawn faintly highlighted before it is picked (Peťo 2026-12-08, bod 4).
    pub(crate) underlay_object: Option<(ketchup_model::underlay::UnderlayId, u32)>,
    /// The layer whose row in Layers the pointer is over: all its objects are drawn
    /// faintly highlighted (bod 13).
    pub(crate) layer_row: Option<TagId>,
}

/// The window's settings: they outlive the document, so File > New keeps the
/// whole struct rather than a list of fields copied back (review 2026-11-04 r19,
/// where that list missed the theme).
pub(crate) struct WindowSettings {
    pub(crate) theme: ThemeKind,
    /// How much lighter (positive) or darker the drawing area is than each
    /// theme paints it, in percent, by [`ThemeKind::index`].
    pub(crate) background_brightness: [i8; 4],
    /// Lines drawn, moves and grips go only along an axis (bod 7).
    pub(crate) ortho: bool,
    /// The lines of drawings are as wide as their real weights (bod 6), else whole pixels.
    pub(crate) lineweights: bool,
    pub(crate) thin_black_edges: bool,
    /// The style new dimensions are drawn in (bod 9).
    pub(crate) dimension: crate::app::dimension_style::DimensionSettings,
    /// How every field of the window reads a decimal number: the system's
    /// separator, read once at startup.
    pub(crate) decimal: crate::length_input::DecimalSeparator,
    /// Whether a language picked in the menu is remembered for the next start.
    pub(crate) remember_language: bool,
    pub(crate) panes: Panes,
    /// The dock page the user picked; `None` lets the dock choose.
    pub(crate) dock_tab: Option<crate::DockTab>,
    /// File > Open Recent.
    pub(crate) recent: crate::recent_files::RecentFiles,
    /// Where the drawing files each saved document wrote are kept between
    /// windows; `None` keeps them in memory (review 2026-11-06 SEC-182).
    pub(crate) written_drawings: Option<crate::recent_files::user_settings::SettingsFile>,
    /// How the File menu writes BTLx, a setting of the machine, not of the
    /// document.
    pub(crate) btlx: BtlxSettings,
    /// Where the BTLx options are kept between starts; `None` keeps them for
    /// this window only.
    pub(crate) btlx_settings: Option<crate::recent_files::user_settings::SettingsFile>,
    /// The BTLx options being kept on a worker.
    pub(crate) btlx_saving: crate::recent_files::user_settings::SettingsSaving,
    /// Where the color scheme is kept between starts; `None` keeps it for
    /// this window only.
    pub(crate) display_settings: Option<crate::recent_files::user_settings::SettingsFile>,
    /// The color scheme being kept on a worker.
    pub(crate) display_saving: crate::recent_files::user_settings::SettingsSaving,
    /// The user's linetypes offered in every document (bod 8, 11).
    pub(crate) styles: crate::app::style_library::StyleLibrary,
}

/// Which side panes and windows are open.
pub(crate) struct Panes {
    pub(crate) outliner_visible: bool,
    pub(crate) tags_visible: bool,
    pub(crate) dimensions_visible: bool,
    pub(crate) manual_cad_tools_visible: bool,
    pub(crate) shortcuts_open: bool,
    pub(crate) about_open: bool,
    /// The right dock is folded to a strip of its tab icons.
    pub(crate) dock_collapsed: bool,
}

/// The right dock's pages.
#[derive(Default)]
pub(crate) struct Dock {
    /// What is typed in the search over the list of parts.
    pub(crate) part_search: String,
    /// The program page brings the selected part's lines into view again.
    pub(crate) reveal_program_lines: bool,
    /// The Properties card of objects picked in a drawing scrolls into view.
    pub(crate) reveal_properties: bool,
    /// The Text card of a text picked alone in a drawing.
    pub(crate) text_draft: Option<crate::app::underlay_text_card::TextDraft>,
    /// A double-click on a text asked for the cursor in its letters.
    pub(crate) focus_text: bool,
    /// The attribute shown on the Text card of an insert picked alone; its first while none
    /// of its own is chosen.
    pub(crate) text_attribute: Option<u32>,
    /// The Hatch card of a hatch picked alone in a drawing.
    pub(crate) hatch_draft: Option<crate::app::underlay_hatch_card::HatchDraft>,
    /// The Dimension card of a linear dimension picked alone in a drawing.
    pub(crate) dimension_draft: Option<crate::app::underlay_dimension_card::DimensionDraft>,
    /// The coordinate of the selection's lowest corner being typed over.
    pub(crate) position_draft: Option<crate::app::selection_position_ui::PositionDraft>,
}

/// The command search field: typed text, highlighted result, focus request.
#[derive(Default)]
pub(crate) struct CommandSearch {
    pub(crate) query: String,
    /// The result Enter runs; arrows move it.
    pub(crate) highlight: usize,
    /// Ctrl+K asked for keyboard focus in the search field.
    pub(crate) focus: bool,
}

/// Typed names in the classification panel.
pub(crate) struct ClassificationInputs {
    pub(crate) dimension_name_input: String,
    pub(crate) category_name_input: String,
    pub(crate) selected_dimension: Option<ClassificationDimensionId>,
}

#[cfg(test)]
pub(crate) const SYSTEM_CLIPBOARD_TEXT: &str = "Ketchup object selection";

/// The platform text is a frozen selection, never an id into another window.
#[derive(Default)]
pub(crate) struct Clipboard {
    pub(crate) text: String,
    pub(crate) pending: Option<crate::app::clipboard::Placement>,
    /// The parts, components and groups copied or cut, as they were then.
    pub(crate) local: Option<ketchup_application::copies::CopySource>,
    /// What the program said of them, when it owned them: a cut takes them out of it.
    pub(crate) told: Option<crate::app::ToldParts>,
    /// The objects of a drawing copied, as they were then.
    pub(crate) drawing: Option<ketchup_model::underlay::paste::CopiedObjects>,
    /// A copy or cut not yet written to the system clipboard.
    pub(crate) announce: bool,
}

#[cfg(test)]
impl Clipboard {
    /// The parts copied, those of groups too.
    pub(crate) fn copied_parts(&self) -> Vec<OccurrenceId> {
        self.local
            .iter()
            .flat_map(|source| source.members())
            .collect()
    }
}

/// CAM, FEA and PDM review workflows and their open dialogs.
pub(crate) struct ReviewWorkflows {
    pub(crate) cam_reviews: CamReviewWorkflow,
    pub(crate) cam_export_dialog: Option<CamExportDialog>,
    pub(crate) fea_review_dialog: Option<FeaReviewDialog>,
    pub(crate) thermal_review_dialog: Option<crate::app::ThermalReviewDialog>,
    pub(crate) pdm_review_dialog: Option<PdmReviewDialog>,
    /// The PDM operation running on its thread.
    pub(crate) pdm_job: Option<crate::app::pdm_activity::PdmJob>,
    /// The next PDM thread meets a test here before it works.
    #[cfg(feature = "testing")]
    pub(crate) pdm_gate: Option<std::sync::Arc<std::sync::Barrier>>,
}

/// The exact worker, the running evaluation and the exact and topology results
/// by source.
pub(crate) struct ExactState {
    pub(crate) worker_path: Option<PathBuf>,
    pub(crate) worker_attempted: bool,
    /// How long a confirmation waits for the exact result of its edit.
    pub(crate) confirmation_wait: Duration,
    /// The exact solid the open tool previews.
    pub(crate) live: crate::app::live_exact_preview::LiveExactPreview,
    /// The confirmed edit whose exact solid is being calculated.
    pub(crate) confirming: Option<crate::app::exact_confirmation::ConfirmingEdit>,
    /// Its finished evaluation, while the edit is confirmed again with it.
    pub(crate) confirmed_answer: Option<crate::app::exact_candidate::ExactCandidate>,
    /// The program edit planned when it was confirmed first.
    pub(crate) confirmed_plan: Option<crate::program_transform::PlannedProgramEdit>,
    /// What was asked for while an edit was calculated, in order.
    pub(crate) waiting: crate::app::waiting_input::WaitingInput,
    pub(crate) task: Option<ExactEvaluationTask>,
    /// When the running evaluation started; progress is shown only for long ones.
    pub(crate) task_started: Option<Instant>,
    /// How many producers the started evaluations sent to the exact worker;
    /// producers whose exact results are current are reused, not counted.
    pub(crate) producers_requested: usize,
    pub(crate) mutation_readiness: MutationReadiness,
    pub(crate) results: ExactResultRegistry,
    pub(crate) topology_results: ExactResultRegistry,
    pub(crate) result_history: BTreeMap<ExactSource, ExactResultRegistry>,
    pub(crate) topology_result_history: BTreeMap<ExactSource, ExactResultRegistry>,
    pub(crate) source: Option<ExactSource>,
    pub(crate) retry_at: Option<Instant>,
    /// What no solid can be built of.
    pub(crate) refused: BTreeSet<DefinitionId>,
    /// Those of it the status line named last, and in which words.
    pub(crate) named_refused: Option<(BTreeSet<DefinitionId>, String)>,
    /// Status-bar body and reference counts for (document, revision, exact
    /// contents): counting checks every package's freshness, too slow per frame.
    pub(crate) status_counts: std::cell::Cell<Option<(ExactCacheKey, usize, usize)>>,
    /// The unique current topology package per definition for (document,
    /// revision, topology contents): hover resolves the face of every body
    /// under the pointer, and each lookup checked every package's freshness.
    pub(crate) topology_by_definition: std::cell::RefCell<Option<TopologyByDefinition>>,
    /// Where the dimensions on the model are, asked for in every frame that shows one.
    pub(crate) followed: std::cell::RefCell<Option<crate::app::followed_dimensions::FollowedCache>>,
    /// What the clicked face and the opening clicked through belong to, asked for in every
    /// frame that shows them.
    pub(crate) clicked_features: std::cell::RefCell<Vec<crate::app::feature_card::FeatureCache>>,
    /// A box face the user clicked in the viewport before that body's exact
    /// result was shown; the selection moves to the exact face once it is.
    pub(crate) clicked_box_face: Option<ketchup_interaction::SelectionId>,
    /// The document's mutation epoch before and after the last publication
    /// of exact solids: what a client saw at the first is what the second
    /// draws, the solids of the same document.
    pub(crate) published_epochs: Option<(u64, u64)>,
}

/// The material takeoff window and the takeoff it shows.
#[derive(Default)]
pub(crate) struct TakeoffState {
    pub(crate) open: bool,
    /// The takeoff for (document, revision, exact contents); the program model
    /// it counts is kept while the program text is unchanged.
    pub(crate) cache: std::cell::RefCell<Option<TakeoffCache>>,
}

/// The project drawings window: the sheet settings being edited there.
#[derive(Default)]
pub(crate) struct DrawingsState {
    pub(crate) open: bool,
    pub(crate) editing: ketchup_manufacturing::title_block::SheetSettings,
    /// The defaults the title block fields showed in the last frame.
    pub(crate) shown_defaults: BTreeMap<ketchup_manufacturing::title_block::TitleField, String>,
    /// The document's stored settings as the window last read or wrote them:
    /// their bytes, what the window's fields keep of them, and why they do
    /// not read. The window reads them again only when the bytes change.
    pub(crate) seen_bytes: Option<Vec<u8>>,
    pub(crate) kept: ketchup_manufacturing::title_block::SheetSettings,
    pub(crate) unreadable: Option<String>,
    /// The document's sheet settings changed since it was opened or saved.
    pub(crate) unsaved: bool,
    /// The drawing files the window wrote for the document while they are
    /// not kept with the user's settings, by canonical path, with the SHA-256
    /// of each (review 2026-11-06 SEC-182).
    pub(crate) written: BTreeMap<PathBuf, String>,
    /// The worker forgetting the document's written drawings that are gone
    /// (review 2026-11-06 r23 SEC-202).
    pub(crate) forgetting: Option<std::thread::JoinHandle<()>>,
    /// The worker keeping the drawings of a file moved before it was saved by
    /// the file saved (review 2026-11-06 r23 SEC-203).
    pub(crate) settling: Option<std::thread::JoinHandle<()>>,
    /// The token and identity of the document's file as on disk while a save
    /// of it has not succeeded (review 2026-11-06 r23 P3).
    pub(crate) on_disk: Option<crate::app::written_drawings::OnDisk>,
    /// The document's file as resolved for its written drawings, so the disk
    /// is asked once per file opened or saved, not at each export or check
    /// (review 2026-11-07 P3 `written_owner`).
    pub(crate) resolved: std::cell::RefCell<Option<crate::app::written_drawings::Resolved>>,
    /// The set the last export was refused at as another project's, with
    /// what it was exported from, offered to take over (review 2026-11-04 r19
    /// MF-162).
    pub(crate) another_projects_set: Option<(
        std::path::PathBuf,
        crate::app::project_drawings::SetFileFormat,
        String,
    )>,
    /// The set at this path the user takes over: the next export to it
    /// replaces its sheets.
    pub(crate) taking_over: Option<std::path::PathBuf>,
    /// Why the title block template the user last picked was not taken.
    pub(crate) template_refused: Option<String>,
    /// The ground floor found for ±0,000 in the document as it was then,
    /// shown in the window, which asks every frame; found on a worker.
    pub(crate) found_zero:
        std::cell::RefCell<Option<(ExactCacheKey, crate::app::project_drawings::FoundZero)>>,
    /// The set previewed beside the window.
    pub(crate) preview: crate::app::sheet_preview::SheetPreviewState,
    /// The views placed on their sheets, which Undo takes back.
    pub(crate) view_places: crate::app::view_place_history::ViewPlaceHistory,
}

/// Viewer sharing preparation kept as project companion data, not CAD.
#[derive(Default)]
pub(crate) struct ViewerPrepState {
    /// Notes or sharing choices changed since the document was opened or saved.
    pub(crate) unsaved: bool,
    /// Since when the work-recovery checkpoint lacks a note or choice stored here.
    pub(crate) recovery_behind: Option<std::time::Instant>,
    /// Customer comments returned on an export of this document.
    pub(crate) received: crate::app::received_comments::ReceivedComments,
}

pub(crate) struct TakeoffCache {
    pub(crate) program: (String, String, BTreeMap<String, f64>),
    pub(crate) model: Result<Arc<ketchup_program::ProgramModel>, ketchup_program::ProgramError>,
    pub(crate) key: ExactCacheKey,
    pub(crate) takeoff: Result<Arc<ketchup_program::takeoff::Takeoff>, TakeoffError>,
}

/// How the File menu writes BTLX and the HOMAG programs for the machine.
pub(crate) struct BtlxSettings {
    pub(crate) profile_strategy: BtlxProfileStrategy,
    pub(crate) intermediate_saw_cuts: u8,
    /// The machine's largest drill, mm; 0 mills every round hole (review
    /// 2026-11-06 r23 MF-202: it was never set, so every one was milled).
    pub(crate) largest_drill_mm: f64,
    /// The HOMAG router's tool number that mills outlines and pockets; 0 none,
    /// so a through hole is refused (#2706 review run 1587).
    pub(crate) homag_router_tool: u32,
}

impl Default for BtlxSettings {
    fn default() -> Self {
        Self {
            profile_strategy: BtlxProfileStrategy::EdgeSawCutsThenMillContour,
            intermediate_saw_cuts: 0,
            largest_drill_mm: ketchup_manufacturing::fabrication::DEFAULT_LARGEST_DRILL_MM,
            homag_router_tool: 0,
        }
    }
}

/// Why there is no material takeoff, or why it could not be written.
#[derive(Clone, Debug)]
pub(crate) enum TakeoffError {
    NoProgram,
    /// The program is still being evaluated in the background.
    Planning,
    /// A quote was asked of a program that declares no `price()`.
    NoPrices,
    Program(ketchup_program::ProgramError),
    Write(Arc<std::io::Error>),
}

/// Document, revision and exact registry contents stamp that derived exact
/// data was computed for.
pub(crate) type ExactCacheKey = (DocumentId, u64, u64);
pub(crate) type ExactProjectionKey = (DocumentId, u64, String, u64);

pub(crate) struct TopologyByDefinition {
    pub(crate) key: ExactCacheKey,
    pub(crate) packages: BTreeMap<DefinitionId, Arc<ExactBodyPackage>>,
}

/// Derived render data and the GPU handles it draws with.
pub(crate) struct RenderState {
    pub(crate) cache: DerivedRenderCache,
    pub(crate) plan: Option<Arc<InstancedRenderPlan>>,
    /// `plan` was built while the program was still being evaluated, so it
    /// lacks the threads of program parts until it is built again.
    pub(crate) plan_awaits_program: bool,
    /// The plan of the document with the solid the open tool previews.
    pub(crate) preview_plan: Option<crate::app::scene_plan::PreviewPlan>,
    /// The last Move/Rotate/Scale preview plan: its base plan, the placements
    /// it shows and the plan itself.
    pub(crate) moved_plan: Option<MovedPlan>,
    pub(crate) overlay_edge_cache: RefCell<BTreeMap<DefinitionId, OverlayEdges>>,
    /// The overlay edges last projected for a few occurrences.
    pub(crate) projected_overlay_edges: RefCell<crate::app::overlay_edges::ProjectedOverlayEdges>,
    /// The overlay vertices and face elements last worked out for a few occurrences.
    pub(crate) occurrence_overlays: RefCell<crate::app::occurrence_overlay::OccurrenceOverlays>,
    /// The same of mesh bodies.
    pub(crate) mesh_overlays: RefCell<
        crate::app::occurrence_overlay::OccurrenceOverlays<
            crate::app::mesh_overlay::MeshOverlayKey,
            crate::app::mesh_overlay::MeshOverlay,
        >,
    >,
    /// The GPU vertices of the underlays' lines, by the SHA-256 of their blob.
    pub(crate) underlays: BTreeMap<[u8; 32], Arc<crate::renderer::underlay::UnderlayGeometry>>,
    /// The snap indexes of the underlays' lines, by the SHA-256 of their blob.
    pub(crate) underlay_snaps:
        RefCell<BTreeMap<[u8; 32], crate::app::underlay_snapping::UnderlaySnapSlot>>,
    /// The bounds of each layer of the underlays' lines, by the SHA-256 of their blob: what
    /// framing the view takes of them.
    pub(crate) underlay_extents: RefCell<BTreeMap<[u8; 32], crate::app::underlay::UnderlayExtent>>,
    /// The lines and objects of the underlays with their edits, by
    /// [`ketchup_model::underlay::Underlay::lines_key`].
    pub(crate) underlay_lines:
        RefCell<BTreeMap<[u8; 32], Arc<ketchup_model::underlay::UnderlayLines>>>,
    /// The underlays' blobs as decoded, before their edits, by the SHA-256 of the blob and
    /// the underlay's layer count, so an edit does not decode the blob again (UI-62).
    pub(crate) underlay_decoded:
        RefCell<BTreeMap<DecodedBlobKey, Arc<ketchup_model::underlay::UnderlayLines>>>,
    /// The children and bounds of the objects of `underlay_lines`, by the same key, so
    /// picking and painting picked objects does not work them out each frame (UI-62).
    pub(crate) underlay_object_trees:
        RefCell<BTreeMap<[u8; 32], Arc<ketchup_model::underlay::object_query::ObjectTree>>>,
    /// The images of the raster underlays, by the SHA-256 of their file, decoding or
    /// decoded.
    pub(crate) underlay_rasters: BTreeMap<[u8; 32], crate::app::underlay::RasterSlot>,
    /// What the viewport paints of them this frame.
    pub(crate) underlay_frame: Vec<crate::renderer::underlay::UnderlayDraw>,
    pub(crate) wgpu_target_format: Option<eframe::wgpu::TextureFormat>,
    pub(crate) wgpu_device: Option<eframe::wgpu::Device>,
    pub(crate) wgpu_queue: Option<eframe::wgpu::Queue>,
}

/// An underlay's blob by its SHA-256 and the layer count it is decoded with.
pub(crate) type DecodedBlobKey = ([u8; 32], usize);

/// Per-instance changes to the viewport only: moved, copied and highlighted.
pub(crate) type Placements = (
    BTreeMap<InstancePath, Transform>,
    BTreeMap<InstancePath, Transform>,
    BTreeSet<InstancePath>,
);

pub(crate) type MovedPlan = (
    Arc<InstancedRenderPlan>,
    Placements,
    Arc<InstancedRenderPlan>,
);

impl RenderState {
    /// Lets the next frame build its plans again.
    pub(crate) fn forget_plans(&mut self) {
        self.plan = None;
        self.preview_plan = None;
    }

    /// `plan` with a Move/Rotate/Scale preview's instances placed and Rotate's
    /// copies added; `plan` itself without either. A frame whose placements did not
    /// change (the camera turned, the pointer rested) gets the same plan back, so the
    /// GPU keeps its upload.
    pub(crate) fn moved_plan(
        &mut self,
        plan: &Arc<InstancedRenderPlan>,
        placements: Placements,
    ) -> Arc<InstancedRenderPlan> {
        if placements.0.is_empty() && placements.1.is_empty() && placements.2.is_empty() {
            return Arc::clone(plan);
        }
        if let Some((base, placed, moved)) = &self.moved_plan
            && Arc::ptr_eq(base, plan)
            && *placed == placements
        {
            return Arc::clone(moved);
        }
        let moved =
            Arc::new(plan.with_transform_overrides(&placements.0, &placements.1, &placements.2));
        self.moved_plan = Some((Arc::clone(plan), placements, Arc::clone(&moved)));
        moved
    }
}
