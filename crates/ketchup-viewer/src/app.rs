//! The Viewer window: toolbar, scenes, component information and 3D view.
//! Shared by the desktop binary and the mobile entry points.

use crate::{
    camera::{Camera, StandardView},
    dimensions,
    gpu::{MeshRenderer, RenderTarget, RenderView},
    measure::{Measure, Pointer},
    model::Model,
    preferences::Preferences,
    review::{Review, Written},
    text::Language,
};
use eframe::egui;
use ketchup_rejection::{Rejection, RejectionPhase};
use ketchup_view_format::{
    CommentView, DisplayStyle, FittedProjection, InstancePath, LocalDimensions, PathCover, Section,
};
use num_traits::ToPrimitive;
use std::{
    io::{Read, Write},
    path::Path,
};

#[cfg(not(target_arch = "wasm32"))]
pub mod benchmark;
mod comments_section;
mod measure_section;
pub(crate) mod session;
mod settings_section;
mod startup;
pub use session::{SessionKeeper, SessionMark};
pub use startup::StartupOpen;

/// Screens narrower than this (in points) get the phone layout.
const NARROW_WIDTH: f32 = 650.0;

/// A file action the host performs for the Viewer when it has no native file
/// dialogs, as in a web page: it picks or downloads the file itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileRequest {
    OpenPackage,
    OpenComments,
    SaveComments,
    SaveCommentedCopy,
    /// Hand the comments file to the system share sheet (mail, chat), offered
    /// only by hosts set up [`ViewerApp::with_host_sharing`].
    ShareComments,
    /// Save the earlier content of a file whose cut-off save could not be
    /// finished, which the host keeps where the customer cannot reach it;
    /// offered only while the host says so ([`ViewerApp::offer_kept`]).
    SaveKept,
}

/// The read-only Viewer window: one opened package, its active scene and the
/// viewer-only state (selection, visibility, camera) that never edits the package.
pub struct ViewerApp {
    model: Option<Model>,
    camera: Option<Camera>,
    selected: Option<usize>,
    scene: Option<usize>,
    visible: Vec<bool>,
    style: DisplayStyle,
    section: Option<Section>,
    /// Axes and ground grid, on by default as in the Kečup editor.
    guides: bool,
    /// The customer's "Show dimensions" switch over the scene's dimensions.
    dimensions: bool,
    /// The customer's "Perspective" switch: once switched, every view shown,
    /// a scene's or a comment's too, uses this projection. Until then a
    /// fitted view is in the package's projection (perspective unless the
    /// author chose parallel) and a scene or a comment keeps the projection
    /// it was saved in (review 2026-10-24 VW-22). Each opened package starts
    /// with the projection chosen in Settings, or none.
    perspective: Option<bool>,
    /// Comments on the opened package.
    review: Option<Review>,
    /// `Some` while the Measure tool is on; never saved anywhere.
    measure: Option<Measure>,
    error: Option<Rejection>,
    render_state: Option<eframe::egui_wgpu::RenderState>,
    renderer: Option<MeshRenderer>,
    target: Option<(RenderTarget, egui::TextureId)>,
    language: Language,
    /// What the Settings menu set; `preferences_changed` until the host took them.
    preferences: Preferences,
    preferences_changed: bool,
    /// `Some` when the host handles file actions; the requests wait here.
    host_files: Option<Vec<FileRequest>>,
    /// The host can share the comments file with other apps.
    host_sharing: bool,
    /// Where the share button was last tapped.
    share_anchor: Option<egui::Rect>,
    /// The host is still downloading the shared model.
    loading: bool,
    /// The host keeps earlier content the customer can save elsewhere.
    kept: bool,
    /// Packages shown so far, so a [`PendingOpen`] knows it was superseded.
    shown: u64,
    /// The session kept from the last start did not open and its comments
    /// are unsaved: kept untouched until the customer, warned (`true`),
    /// opens another package anyway.
    unopened_session: Option<bool>,
    /// Back found nothing to close; the host sends the app to the background.
    leave: bool,
    /// Notes of the picked component and dimensions on screen in the last
    /// frame, for the web Viewer's status mark.
    drawn: Drawn,
}

/// What the last frame showed of the author's annotations.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Drawn {
    /// Notes in the information of the picked component.
    pub notes: usize,
    /// Dimensions drawn over the 3D image: the scene's and the picked
    /// component's overall size, without those behind the camera.
    pub dimensions: usize,
}

/// An open the host started and finishes later, as the download of a shared
/// link: a package opened in the meantime supersedes it, so a late result
/// never replaces what the customer opened and commented on (review
/// 2026-10-19 VW-16).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PendingOpen(u64);

impl ViewerApp {
    /// An empty Viewer in the system language; `render_state` is `None` in tests.
    pub fn new(render_state: Option<eframe::egui_wgpu::RenderState>) -> Self {
        Self {
            language: Language::detect(None),
            preferences: Preferences::default(),
            preferences_changed: false,
            model: None,
            camera: None,
            selected: None,
            scene: None,
            visible: vec![],
            style: DisplayStyle::ShadedEdges,
            section: None,
            guides: true,
            dimensions: true,
            perspective: None,
            review: None,
            measure: None,
            error: None,
            render_state,
            renderer: None,
            target: None,
            host_files: None,
            host_sharing: false,
            share_anchor: None,
            loading: false,
            kept: false,
            shown: 0,
            unopened_session: None,
            leave: false,
            drawn: Drawn::default(),
        }
    }

    /// Start an open the host finishes with [`Self::finish_open`] or
    /// [`Self::fail_open`]; the empty view says it is loading meanwhile.
    pub fn begin_open(&mut self) -> PendingOpen {
        self.loading = true;
        PendingOpen(self.shown)
    }

    /// Open what `pending` delivered, unless another package was opened
    /// since: then nothing changes and `Ok(false)` says it came too late.
    pub fn finish_open(
        &mut self,
        pending: PendingOpen,
        reader: impl Read,
    ) -> Result<bool, Rejection> {
        self.loading = false;
        if pending.0 != self.shown {
            return Ok(false);
        }
        self.open(reader).map(|()| true)
    }

    /// `pending` failed; the failure shows unless another package was opened since.
    pub fn fail_open(&mut self, pending: PendingOpen, error: Rejection) {
        self.loading = false;
        if pending.0 == self.shown {
            self.report(error);
        }
    }

    /// Whether to offer saving earlier content the host keeps
    /// ([`FileRequest::SaveKept`]).
    pub fn offer_kept(&mut self, offered: bool) {
        self.kept = offered;
    }

    /// While the host downloads or reads a model the empty view says so.
    pub fn set_loading(&mut self, loading: bool) {
        self.loading = loading;
    }

    /// Let the host pick and download files: the file buttons queue
    /// [`FileRequest`]s for [`Self::take_file_requests`] instead of opening dialogs.
    #[must_use]
    pub fn with_host_files(mut self) -> Self {
        self.host_files = Some(vec![]);
        self
    }

    /// Host files plus a button that sends the comments through the system
    /// share sheet, as phones offer.
    #[must_use]
    pub fn with_host_sharing(mut self) -> Self {
        self.host_sharing = true;
        self.with_host_files()
    }

    /// Where the share button last tapped is, in egui points: the iPad's
    /// share sheet is a popover that must point at it.
    pub fn share_anchor(&self) -> Option<egui::Rect> {
        self.share_anchor
    }

    /// File actions the customer asked for since the last call.
    pub fn take_file_requests(&mut self) -> Vec<FileRequest> {
        self.host_files
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default()
    }

    fn request_file(&mut self, request: FileRequest) {
        if let Some(requests) = &mut self.host_files {
            requests.push(request);
        }
    }

    /// Show a failure the host met while reading or writing files.
    pub fn report(&mut self, error: Rejection) {
        self.error = Some(error);
    }

    /// The failure the Viewer shows now, if any.
    pub fn error(&self) -> Option<&Rejection> {
        self.error.as_ref()
    }

    /// Use `language` instead of the system language.
    #[must_use]
    pub fn with_language(mut self, language: Language) -> Self {
        self.language = language;
        self
    }

    /// The interface text for `key` in the active language.
    fn t(&self, key: &'static str) -> &'static str {
        self.language.text(key)
    }

    /// Show `camera`, saved in a scene or a comment, in the projection the
    /// customer chose, or in its own.
    fn show_saved_camera(&mut self, mut camera: Camera) {
        if let Some(perspective) = self.perspective {
            camera.set_perspective(perspective);
        }
        self.camera = Some(camera);
    }

    /// Show a fitted `camera` in the projection the customer chose, else the
    /// package author's, else in perspective.
    fn show_fitted_camera(&mut self, mut camera: Camera) {
        let authored = self
            .model
            .as_ref()
            .and_then(|model| model.manifest().fitted_projection);
        camera.set_perspective(
            self.perspective
                .unwrap_or(authored != Some(FittedProjection::Orthographic)),
        );
        self.camera = Some(camera);
    }

    /// Back to the active scene's visibility; viewer-only, the package is unchanged.
    fn restore_scene_visibility(&mut self) {
        if let Some(model) = &self.model {
            self.visible = visibility(model, self.scene);
        }
    }

    /// Hide the picked component and drop the selection.
    fn hide_selected(&mut self) {
        if let Some(index) = self.selected.take() {
            self.visible[index] = false;
        }
    }

    /// Show only the picked component.
    fn isolate_selected(&mut self) {
        if let Some(index) = self.selected {
            self.visible.iter_mut().for_each(|visible| *visible = false);
            self.visible[index] = true;
        }
    }

    // Mobile adapters can supply bytes from their sandbox or document picker.
    /// Comments saved into a commented copy are opened with it.
    pub fn open(&mut self, reader: impl Read) -> Result<(), Rejection> {
        self.show_prepared(Prepared::read(reader)?)
    }

    /// Replaces what is open with `prepared`; only its GPU upload is left to fail.
    fn show_prepared(&mut self, prepared: Prepared) -> Result<(), Rejection> {
        let Prepared {
            model,
            scene,
            camera,
            review,
        } = prepared;
        let renderer = self
            .render_state
            .as_ref()
            .map(|state| MeshRenderer::new(&state.device, &model))
            .transpose()?;
        self.visible = visibility(&model, scene);
        self.style = scene.map_or(DisplayStyle::ShadedEdges, |i| {
            model.manifest().scenes[i].style.clone()
        });
        self.section = scene.and_then(|i| model.manifest().scenes[i].section.clone());
        self.model = Some(model);
        self.review = Some(review);
        self.renderer = renderer;
        // Every package starts in the projection set in Settings, if any.
        self.perspective = self.preferences.projection.map(is_perspective);
        if scene.is_some() {
            self.show_saved_camera(camera);
        } else {
            self.show_fitted_camera(camera);
        }
        self.scene = scene;
        self.selected = None;
        self.measure = None;
        // Held unsaved comments stay announced over whatever opens next.
        self.error = self.unopened_session.map(|_| unopened_session_error());
        self.shown += 1;
        Ok(())
    }

    /// Open a local `.ketchup-view`, or a `.ketchup-comments` with the
    /// package it was written on: the open one, else the matching package in
    /// the same folder. The current model and comments stay when nothing
    /// matches or the comments do not fit the package found; comments of
    /// another export of the open model are refused as such.
    pub fn open_path(&mut self, path: &Path) -> Result<(), Rejection> {
        let is_comments = path
            .extension()
            .and_then(|value| value.to_str())
            .is_some_and(|value| value.eq_ignore_ascii_case("ketchup-comments"));
        if !is_comments {
            return self.open(std::io::BufReader::new(open_file(path)?));
        }
        let mut bytes = Vec::new();
        open_file(path)?
            .read_to_end(&mut bytes)
            .map_err(|error| file_error(path, error))?;
        let export = ketchup_view_format::Comments::read_unbound(bytes.as_slice())?.export;
        let wanted = export.package_sha256;
        let open = self
            .model
            .as_ref()
            .is_some_and(|model| model.export().payload_sha256() == wanted);
        if !open {
            let found = sibling_package(path, &wanted);
            // Written on another export of the open model: say that, as the
            // phones do, rather than that their package is elsewhere.
            if found.is_err()
                && self.model.as_ref().is_some_and(|model| {
                    model.manifest().source.document_id == export.source.document_id
                })
            {
                return self.open_comments(bytes.as_slice());
            }
            let prepared = Prepared::new(found?, None)?;
            let review = Review::open(bytes.as_slice(), &prepared.model)?;
            return self.show_prepared(Prepared { review, ..prepared });
        }
        self.open_comments(bytes.as_slice())
    }

    /// Switch to a saved scene: its camera, visibility, style and section.
    fn activate_scene(&mut self, index: usize) -> Result<(), Rejection> {
        let Some(model) = &self.model else {
            return Ok(());
        };
        let scene = &model.manifest().scenes[index];
        let camera = Camera::from_scene(model, &scene.camera)?;
        self.visible = visibility(model, Some(index));
        self.style = scene.style.clone();
        self.section = scene.section.clone();
        self.show_saved_camera(camera);
        self.scene = Some(index);
        if self.selected.is_some_and(|i| !self.visible[i]) {
            self.selected = None;
        }
        Ok(())
    }

    /// The desktop Open button with the system file dialog.
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    fn open_with_dialog(&mut self, ui: &mut egui::Ui) {
        if ui.button(self.t("viewer-open")).clicked()
            && self.may_discard_comments()
            && let Some(path) = rfd::FileDialog::new()
                .add_filter(self.t("viewer-file-filter"), &["ketchup-view"])
                .pick_file()
            && let Err(error) = self.open_path(&path)
        {
            self.error = Some(error);
        }
    }

    /// Standard views and the axes/grid and dimensions switches.
    fn view_controls(&mut self, ui: &mut egui::Ui) {
        for view in StandardView::ALL {
            let label = self.t(match view {
                StandardView::Iso => "viewer-view-iso",
                StandardView::Front => "viewer-view-front",
                StandardView::Back => "viewer-view-back",
                StandardView::Left => "viewer-view-left",
                StandardView::Right => "viewer-view-right",
                StandardView::Top => "viewer-view-top",
            });
            if ui.small_button(label).clicked()
                && let (Some(model), Some(camera)) = (&self.model, &mut self.camera)
            {
                camera.standard(model, view);
            }
        }
        let label = self.t("viewer-perspective");
        // The switch shows the projection of the view on screen.
        let mut perspective = self
            .camera
            .as_ref()
            .map_or_else(|| self.perspective.unwrap_or(true), Camera::is_perspective);
        if ui.checkbox(&mut perspective, label).changed() {
            self.perspective = Some(perspective);
            if let Some(camera) = &mut self.camera {
                camera.set_perspective(perspective);
            }
        }
        let guides = self.t("viewer-guides");
        ui.checkbox(&mut self.guides, guides);
        if self.model.is_some() {
            let label = self.t("viewer-dimensions");
            ui.checkbox(&mut self.dimensions, label);
        }
    }

    /// Back found nothing to close: the host sends the app to the background.
    pub fn take_leave_request(&mut self) -> bool {
        std::mem::take(&mut self.leave)
    }

    /// The phone's Back: closes the innermost thing open — a menu, an arrow
    /// being placed, Measure, a comment draft with nothing written — and
    /// says whether it closed one. A draft with writing stays open: leaving
    /// keeps it, the session saves it.
    fn back(&mut self, ctx: &egui::Context) -> bool {
        if egui::Popup::is_any_open(ctx) {
            egui::Popup::close_all(ctx);
            return true;
        }
        let review = self.review.as_mut();
        if let Some(draft) = review.and_then(|review| review.draft.as_mut())
            && draft.placing.take().is_some()
        {
            return true;
        }
        if self.measure.take().is_some() {
            return true;
        }
        if let Some(review) = &mut self.review
            && review.draft.is_some()
            && !review.draft_changed()
        {
            review.draft = None;
            return true;
        }
        false
    }

    /// Toolbar with scenes on top, part information at the side (bottom on
    /// narrow phone screens) and the 3D view in the middle.
    pub fn show(&mut self, ctx: &egui::Context) {
        let narrow = ctx.screen_rect().width() < NARROW_WIDTH;
        self.drawn = Drawn::default();
        if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            self.measure = None;
        }
        if ctx.input(|input| input.key_pressed(egui::Key::BrowserBack)) && !self.back(ctx) {
            self.leave = true;
        }
        egui::TopBottomPanel::top("viewer_toolbar").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                if !narrow {
                    ui.heading(self.t("viewer-title"));
                }
                if self.host_files.is_some() {
                    if ui.button(self.t("viewer-open")).clicked() && self.may_discard_comments() {
                        self.request_file(FileRequest::OpenPackage);
                    }
                } else {
                    #[cfg(any(target_os = "windows", target_os = "macos"))]
                    self.open_with_dialog(ui);
                }
                if ui.button(self.t("viewer-fit")).clicked()
                    && let Some(model) = &self.model
                {
                    let fitted = Camera::fit(model);
                    self.show_fitted_camera(fitted);
                }
                self.measure_switch(ui);
                // On a phone the views and switches fold into one menu, so the
                // toolbar stays one row and the model keeps the screen.
                if narrow {
                    ui.menu_button(self.t("viewer-views"), |ui| self.view_controls(ui));
                } else {
                    self.view_controls(ui);
                }
                self.settings_menu(ui);
            });
            let mut requested = None;
            if let Some(model) = &self.model {
                ui.horizontal_wrapped(|ui| {
                    for (i, scene) in model.manifest().scenes.iter().enumerate() {
                        if ui
                            .selectable_label(self.scene == Some(i), &scene.name)
                            .clicked()
                        {
                            requested = Some(i);
                        }
                    }
                });
            }
            if let Some(index) = requested
                && let Err(error) = self.activate_scene(index)
            {
                self.error = Some(error);
            }
            // A translated headline; the rejection itself is the technical detail.
            // With a model on screen the failure was a file action, not the model.
            if let Some(error) = &self.error {
                let headline = if self.model.is_some() {
                    "viewer-error-file"
                } else {
                    "viewer-error"
                };
                ui.colored_label(egui::Color32::LIGHT_RED, self.t(headline));
                let words = refusal_words(error);
                for key in words {
                    ui.label(self.t(key));
                }
                if words.is_empty() {
                    technical_lines(ui, error);
                } else {
                    // Said in the customer's words; the English check is for
                    // whoever helps them.
                    egui::CollapsingHeader::new(self.t("viewer-error-details"))
                        .id_salt("viewer_error_details")
                        .show(ui, |ui| technical_lines(ui, error));
                }
            }
            if self.kept
                && self.host_files.is_some()
                && ui.button(self.t("viewer-save-kept")).clicked()
            {
                self.request_file(FileRequest::SaveKept);
            }
        });
        if narrow {
            // As tall as its content was last frame, up to a share of the
            // screen: a scroll area left to size itself shrinks the strip
            // below the model to two lines, too little to write a comment,
            // and a fixed share leaves empty space under short content.
            let most = (ctx.screen_rect().height() * 0.35).clamp(160.0, 360.0);
            let needed_id = egui::Id::new("viewer_info_mobile_needed");
            let needed = ctx.data(|data| data.get_temp::<f32>(needed_id));
            let height = needed.map_or(most, |needed| needed.min(most));
            let shown = egui::TopBottomPanel::bottom("viewer_info_mobile")
                .exact_height(height)
                .show(ctx, |ui| {
                    // The strip's own margins: what it is tall minus what it gives its content.
                    let margins = height - ui.available_height();
                    let content = egui::ScrollArea::vertical()
                        .show(ui, |ui| {
                            self.measure_info(ui);
                            self.information(ui);
                            self.comments(ui);
                        })
                        .content_size
                        .y;
                    content + margins
                })
                .inner;
            if needed.is_none_or(|needed| (needed - shown).abs() > 0.5) {
                ctx.data_mut(|data| data.insert_temp(needed_id, shown));
                ctx.request_repaint();
            }
        } else {
            // A fixed minimum width keeps the side from jumping wider when a comment starts.
            egui::SidePanel::right("viewer_info")
                .default_width(220.0)
                .min_width(220.0)
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        self.measure_info(ui);
                        self.information(ui);
                        self.comments(ui);
                    })
                });
        }
        egui::CentralPanel::default().show(ctx, |ui| self.viewport(ui));
    }

    /// The author's notes come first; name, material and own size follow.
    fn information(&mut self, ui: &mut egui::Ui) {
        ui.heading(self.t("viewer-component"));
        let (Some(index), Some(model)) = (self.selected, &self.model) else {
            ui.label(self.t("viewer-pick-prompt"));
            if self.visible.iter().any(|visible| !visible)
                && ui.button(self.t("viewer-show-scene")).clicked()
            {
                self.restore_scene_visibility();
            }
            return;
        };
        let occurrence = &model.manifest().occurrences[index];
        let definition = model
            .manifest()
            .definitions
            .iter()
            .find(|d| d.id == occurrence.definition_id)
            .expect("validated definition");
        ui.label(egui::RichText::new(&occurrence.name).strong().size(18.0));
        for note in [&occurrence.note, &definition.note].into_iter().flatten() {
            ui.label(egui::RichText::new(note).size(16.0));
            self.drawn.notes += 1;
        }
        if let Some(material) = occurrence
            .material
            .as_ref()
            .or(definition.material.as_ref())
        {
            ui.label(
                self.language
                    .format("viewer-material", &[("material", material)]),
            );
        }
        if let Some(dimensions) = &definition.local_dimensions {
            let (label, size) = match dimensions {
                LocalDimensions::AuthoredAxes { size_mm } => ("viewer-size", *size_mm),
                LocalDimensions::LocalBounds { min_mm, max_mm } => (
                    "viewer-own-size",
                    std::array::from_fn(|i| max_mm[i] - min_mm[i]),
                ),
            };
            let [x, y, z] = size.map(|value| millimetres(self.language, value));
            ui.label(
                self.language
                    .format(label, &[("x", &x), ("y", &y), ("z", &z)]),
            );
        }
        if !occurrence.attributes.is_empty() {
            egui::CollapsingHeader::new(self.t("viewer-attributes")).show(ui, |ui| {
                for (name, value) in &occurrence.attributes {
                    ui.label(format!("{name}: {value}"));
                }
            });
        }
        let path = occurrence.path.glb_key();
        ui.small(
            self.language
                .format("viewer-source-path", &[("path", &path)]),
        );
        ui.horizontal_wrapped(|ui| {
            if ui.button(self.t("viewer-hide")).clicked() {
                self.hide_selected();
            }
            if ui.button(self.t("viewer-isolate")).clicked() {
                self.isolate_selected();
            }
            if ui.button(self.t("viewer-show-scene")).clicked() {
                self.restore_scene_visibility();
            }
        });
    }

    /// The 3D view: orbit, pan, zoom and pick, then draw the GPU frame.
    fn viewport(&mut self, ui: &mut egui::Ui) {
        let (rect, response) =
            ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
        let viewport_label = self.t("viewer-viewport");
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Image, true, viewport_label)
        });
        let prompt = self.t(if self.loading {
            "viewer-loading"
        } else {
            "viewer-open-prompt"
        });
        let (Some(model), Some(camera)) = (&self.model, &mut self.camera) else {
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                prompt,
                egui::FontId::proportional(20.0),
                egui::Color32::WHITE,
            );
            return;
        };
        // Two quick clicks while measuring are two points, not a fit.
        if response.double_clicked() && self.measure.is_none() {
            *camera = Camera::fit(model);
            camera.set_perspective(self.perspective.unwrap_or(true));
        }
        let aspect = rect.width().max(1.0) / rect.height().max(1.0);
        let touch = ui.input(egui::InputState::multi_touch);
        let short_px = rect.width().min(rect.height()).max(1.0);
        if let Some(touch) = touch.filter(|touch| touch.num_touches > 1) {
            // Two fingers move and pinch the model; only one finger orbits.
            camera.pan(
                [touch.translation_delta.x, touch.translation_delta.y],
                short_px,
            );
        } else if response.dragged() {
            // As in SketchUp: left or middle button orbits, Shift with either
            // pans; the right button pans too, there is no context menu.
            let (delta, pan) = ui.input(|input| {
                (
                    input.pointer.delta(),
                    input.pointer.secondary_down() || input.modifiers.shift,
                )
            });
            if pan {
                camera.pan([delta.x, delta.y], short_px);
            } else {
                camera.orbit([delta.x, delta.y]);
            }
        }
        let multitouch = touch.is_some_and(|touch| touch.num_touches > 1);
        if response.hovered() || multitouch {
            let factor =
                ui.input(|input| input.zoom_delta() * (input.smooth_scroll_delta.y * 0.002).exp());
            if factor != 1.0 {
                // Zoom towards the pointer, or the pinch centre on a phone.
                let anchor = touch
                    .filter(|touch| touch.num_touches > 1)
                    .map(|touch| touch.center_pos)
                    .or_else(|| response.hover_pos());
                match anchor {
                    Some(point) => camera.zoom_at(factor, ndc(rect, point), aspect),
                    None => camera.zoom(factor),
                }
            }
        }
        if let Some(measure) = &mut self.measure {
            let pointer = |at: egui::Pos2| Pointer {
                ndc: ndc(rect, at),
                size: [rect.width(), rect.height()],
                visible: &self.visible,
                section: self.section.as_ref(),
            };
            // Not while the view turns: snapping reads the whole mesh near the pointer.
            measure.hover = response
                .hover_pos()
                .filter(|_| !response.dragged())
                .and_then(|at| measure.snap(model, camera, &pointer(at)));
            if response.clicked()
                && let Some(at) = response.interact_pointer_pos()
                && let Some(snap) = measure.snap(model, camera, &pointer(at))
            {
                measure.place(snap);
            }
        } else if response.clicked()
            && let Some(point) = response.interact_pointer_pos()
        {
            let at = ndc(rect, point);
            let hit = camera.pick_point(model, at, aspect, &self.visible, self.section.as_ref());
            match &mut self.review {
                // While placing an arrow, clicks place its ends, not a selection.
                Some(review)
                    if review
                        .draft
                        .as_ref()
                        .is_some_and(|draft| draft.placing.is_some()) =>
                {
                    review.place_arrow_end(model, hit, camera.point_on_view_plane(at, aspect));
                }
                _ => self.selected = hit.map(|(index, _)| index),
            }
        }
        if let (Some(state), Some(renderer)) = (&self.render_state, &self.renderer) {
            let pixels = ui.ctx().pixels_per_point();
            let limit = state.device.limits().max_texture_dimension_2d;
            let size = [
                (rect.width() * pixels).to_u32().unwrap_or(1),
                (rect.height() * pixels).to_u32().unwrap_or(1),
            ]
            .map(|value| value.clamp(1, limit));
            if self
                .target
                .as_ref()
                .is_none_or(|(target, _)| target.size != size)
            {
                let mut egui_renderer = state.renderer.write();
                if let Some((_, id)) = self.target.take() {
                    egui_renderer.free_texture(&id);
                }
                let target = RenderTarget::new(&state.device, size);
                let id = egui_renderer.register_native_texture(
                    &state.device,
                    &target.view,
                    wgpu::FilterMode::Linear,
                );
                self.target = Some((target, id));
            }
            if let Some((target, id)) = &self.target {
                renderer.render(
                    &state.device,
                    &state.queue,
                    target,
                    camera,
                    &RenderView {
                        selected: self.selected,
                        visible: &self.visible,
                        style: &self.style,
                        section: self.section.as_ref(),
                        guides: self.guides,
                    },
                );
                ui.painter().image(
                    *id,
                    rect,
                    egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                    egui::Color32::WHITE,
                );
            }
        }
        if self.dimensions {
            let placed = shown_dimensions(
                model,
                self.scene,
                &self.visible,
                self.section.as_ref(),
                self.selected,
                self.language,
            );
            self.drawn.dimensions = paint_dimensions(&ui.painter_at(rect), rect, camera, &placed);
        }
        if let Some(review) = &self.review {
            let arrows = review
                .visible_arrows()
                .iter()
                .filter_map(|arrow| {
                    Some((
                        dimensions::world_point(model, &arrow.tail, &self.visible)?,
                        dimensions::world_point(model, &arrow.tip, &self.visible)?,
                    ))
                })
                .collect::<Vec<_>>();
            paint_arrows(&ui.painter_at(rect), rect, camera, &arrows);
        }
        if let Some(measure) = &self.measure {
            measure_section::paint_measure(
                &ui.painter_at(rect),
                rect,
                camera,
                measure,
                self.language,
            );
        }
    }

    /// What is shown now, for a new comment.
    fn current_view(&self) -> Option<(CommentView, Option<InstancePath>)> {
        let (model, camera) = (self.model.as_ref()?, self.camera.as_ref()?);
        let mut view = CommentView {
            camera: camera.to_scene(),
            hidden: vec![],
            style: self.style.clone(),
            section: self.section.clone(),
            scene: None,
            shown: None,
        };
        view.set_visibility(model.manifest(), &self.visible);
        let occurrences = &model.manifest().occurrences;
        Some((
            view,
            self.selected.map(|index| occurrences[index].path.clone()),
        ))
    }

    /// Restore the view comment `id` was written in.
    fn show_comment(&mut self, id: u64) -> Result<(), Rejection> {
        let (Some(model), Some(review)) = (&self.model, &mut self.review) else {
            return Ok(());
        };
        let Some(comment) = review.comments.comments.iter().find(|c| c.id == id) else {
            return Ok(());
        };
        let camera = Camera::from_scene(model, &comment.view.camera)?;
        let occurrences = &model.manifest().occurrences;
        self.visible = comment.view.visibility(model.manifest());
        self.style = comment.view.style.clone();
        self.section = comment.view.section.clone();
        self.selected = comment
            .selected
            .as_ref()
            .and_then(|path| occurrences.iter().position(|o| &o.path == path));
        review.active = Some(id);
        self.show_saved_camera(camera);
        self.scene = None;
        Ok(())
    }

    /// Comments returned for the opened package; the current ones stay on failure.
    pub fn open_comments(&mut self, reader: impl Read) -> Result<(), Rejection> {
        let Some(model) = &self.model else {
            return Err(
                Rejection::new("viewer.comments.open", RejectionPhase::Request)
                    .reason("Open the Viewer package the comments belong to first.")
                    .fix_hint("Open the .ketchup-view, then its .ketchup-comments."),
            );
        };
        self.review = Some(Review::open(reader, model)?);
        Ok(())
    }

    /// Write the comments for the author; the package file is never touched.
    /// `None` when nothing is open. Pass the result to
    /// [`Self::comments_written`] once the host has kept the file.
    pub fn save_comments(&self, writer: impl Write) -> Result<Option<Written>, Rejection> {
        match (&self.model, &self.review) {
            (Some(model), Some(review)) => review.save(writer, model).map(Some),
            _ => Ok(None),
        }
    }

    /// Write a copy of the package with every comment in it; the opened
    /// file is untouched unless the customer chooses its path. Saved as
    /// [`Self::save_comments`].
    pub fn save_commented_copy(&self, writer: impl Write) -> Result<Option<Written>, Rejection> {
        match (&self.model, &self.review) {
            (Some(model), Some(review)) => review.save_copy(writer, model).map(Some),
            _ => Ok(None),
        }
    }

    /// The host kept the file `written` came from; a cancelled save dialog
    /// or a share sheet, whose outcome the host never learns, keeps nothing.
    pub fn comments_written(&mut self, written: Option<Written>) {
        if let (Some(review), Some(written)) = (&mut self.review, written) {
            review.written(written);
        }
    }

    /// Components, scenes and comments of the opened package, for the
    /// headless `--verify-open` check of an installed Viewer.
    pub fn opened_counts(&self) -> Option<[usize; 3]> {
        let model = self.model.as_ref()?;
        Some([
            model.manifest().occurrences.len(),
            model.manifest().scenes.len(),
            self.review
                .as_ref()
                .map_or(0, |review| review.comments.comments.len()),
        ])
    }

    /// The notes and dimensions the last frame showed.
    pub fn drawn(&self) -> Drawn {
        self.drawn
    }

    /// Unsaved comments, or a changed comment being written, would be lost by
    /// opening another package or comments file, or by closing.
    pub fn has_unsaved_comments(&self) -> bool {
        self.unopened_session.is_some() || self.review.as_ref().is_some_and(Review::has_unkept_work)
    }

    /// Whether the opened comments and the one being written may be replaced
    /// now; the first attempt with unsaved work only shows a warning.
    pub fn may_discard_comments(&mut self) -> bool {
        if self.unopened_session == Some(false) {
            self.unopened_session = Some(true);
            self.error = Some(unopened_session_error());
            return false;
        }
        let allowed = self.review.as_mut().is_none_or(Review::may_discard);
        if allowed {
            self.unopened_session = None;
        }
        if !allowed {
            self.error = Some(
                Rejection::new("viewer.comments.unsaved", RejectionPhase::Request)
                    .reason("The comments, or the comment being written, have not been saved.")
                    .fix_hint("Save them, or repeat the action to discard them."),
            );
        }
        allowed
    }
}

/// The kept session's comments are unsaved but their model did not open.
fn unopened_session_error() -> Rejection {
    Rejection::new("viewer.session.unopened", RejectionPhase::Request)
        .reason(
            "Unsaved comments from the last start are kept, but their model could not be opened.",
        )
        .fix_hint("Open that model again to get them back, or repeat the action to discard them.")
}

/// Comment arrows from tail to tip, drawn over the 3D image.
fn paint_arrows(
    painter: &egui::Painter,
    rect: egui::Rect,
    camera: &Camera,
    arrows: &[([f64; 3], [f64; 3])],
) {
    let aspect = rect.width().max(1.0) / rect.height().max(1.0);
    let stroke = egui::Stroke::new(3.0_f32, egui::Color32::from_rgb(64, 200, 255));
    let screen = |point: [f64; 3]| {
        let p = camera.project(point.map(|v| v.to_f32().unwrap_or(f32::MAX)), aspect);
        ((0.0..=1.0).contains(&p[2]) && p[0].is_finite() && p[1].is_finite()).then(|| {
            egui::pos2(
                rect.left() + (p[0] + 1.0) * 0.5 * rect.width(),
                rect.top() + (1.0 - p[1]) * 0.5 * rect.height(),
            )
        })
    };
    for &(tail, tip) in arrows {
        let (Some(tail), Some(tip)) = (screen(tail), screen(tip)) else {
            continue;
        };
        painter.line_segment([tail, tip], stroke);
        let back = (tail - tip).normalized();
        if back.is_finite() && back != egui::Vec2::ZERO {
            let base = tip + back * 16.0;
            let across = back.rot90() * 7.0;
            painter.add(egui::Shape::convex_polygon(
                vec![tip, base + across, base - across],
                stroke.color,
                egui::Stroke::NONE,
            ));
        }
        painter.circle_filled(tip, 3.0, stroke.color);
    }
}

/// Extension lines, the dimension line with arrows and the value label,
/// drawn over the 3D image; points behind the camera are left out. Returns
/// how many were drawn.
fn paint_dimensions(
    painter: &egui::Painter,
    rect: egui::Rect,
    camera: &Camera,
    placed: &[dimensions::Placed],
) -> usize {
    let mut drawn = 0;
    let aspect = rect.width().max(1.0) / rect.height().max(1.0);
    let line = egui::Stroke::new(1.5_f32, egui::Color32::from_rgb(255, 214, 102));
    let screen = |point: [f64; 3]| {
        let p = camera.project(point.map(|v| v.to_f32().unwrap_or(f32::MAX)), aspect);
        ((0.0..=1.0).contains(&p[2]) && p[0].is_finite() && p[1].is_finite()).then(|| {
            egui::pos2(
                rect.left() + (p[0] + 1.0) * 0.5 * rect.width(),
                rect.top() + (1.0 - p[1]) * 0.5 * rect.height(),
            )
        })
    };
    for dimension in placed {
        let shifted = |p: [f64; 3]| std::array::from_fn(|i| p[i] + dimension.offset[i]);
        let (Some(from), Some(to), Some(a), Some(b)) = (
            screen(dimension.from),
            screen(dimension.to),
            screen(shifted(dimension.from)),
            screen(shifted(dimension.to)),
        ) else {
            continue;
        };
        painter.line_segment([from, a], line);
        painter.line_segment([to, b], line);
        painter.line_segment([a, b], line);
        let along = (b - a).normalized();
        if along.is_finite() && along != egui::Vec2::ZERO {
            let across = along.rot90() * 4.0;
            for (tip, back) in [(a, along), (b, -along)] {
                let base = tip + back * 10.0;
                painter.line_segment([tip, base + across], line);
                painter.line_segment([tip, base - across], line);
            }
        }
        let galley = painter.layout_no_wrap(
            dimension.text.clone(),
            egui::FontId::proportional(14.0),
            egui::Color32::WHITE,
        );
        let label = egui::Rect::from_center_size(a.lerp(b, 0.5), galley.size()).expand(3.0);
        painter.rect_filled(label, 3.0, egui::Color32::from_black_alpha(190));
        painter.galley(
            label.min + egui::vec2(3.0, 3.0),
            galley,
            egui::Color32::WHITE,
        );
        drawn += 1;
    }
    drawn
}

/// A screen point as normalized device coordinates of the 3D view `rect`.
fn ndc(rect: egui::Rect, point: egui::Pos2) -> [f32; 2] {
    [
        (point.x - rect.left()) / rect.width() * 2.0 - 1.0,
        1.0 - (point.y - rect.top()) / rect.height() * 2.0,
    ]
}

/// The dimensions on screen: the scene's, and the overall size of the picked
/// component, written with the language's decimal mark as the measurements
/// are (review 2026-10-31 VW-40).
fn shown_dimensions(
    model: &Model,
    scene: Option<usize>,
    visible: &[bool],
    section: Option<&Section>,
    selected: Option<usize>,
    language: Language,
) -> Vec<dimensions::Placed> {
    let mut placed = dimensions::placed(model, scene, visible, section);
    if let Some(index) = selected {
        placed.extend(dimensions::overall(model, index));
    }
    let mark = language.text("viewer-decimal-mark");
    for dimension in &mut placed {
        dimension.text = dimension.text.replace('.', mark);
    }
    placed
}

/// Millimetres with at most two decimals, no trailing zeros and the
/// language's decimal mark: `600`, `18.5`, `18,5`; a value that rounds to
/// zero is `0`, not `-0`.
fn millimetres(language: Language, value: f64) -> String {
    let text = format!("{value:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    let text = if text == "-0" { "0" } else { text };
    text.replace('.', language.text("viewer-decimal-mark"))
}

/// Per occurrence: visible unless the scene hides it or one of its ancestors.
fn is_perspective(projection: FittedProjection) -> bool {
    projection == FittedProjection::Perspective
}

fn visibility(model: &Model, scene: Option<usize>) -> Vec<bool> {
    let hidden = scene.map(|i| PathCover::new(&model.manifest().scenes[i].hidden));
    model
        .manifest()
        .occurrences
        .iter()
        .map(|occurrence| hidden.as_ref().is_none_or(|h| !h.covers(&occurrence.path)))
        .collect()
}

/// What is wrong with a refused package or comments file and what to do, as
/// text keys in the customer's words; the technical lines name the exact
/// check. Empty where only those lines can tell: a file not written, or one
/// the system would not give, whose answer says why.
fn refusal_words(error: &Rejection) -> &'static [&'static str] {
    match (error.code(), error.target_name()) {
        ("viewer.package.invalid", "output") => &[],
        ("viewer.package.invalid", "header" | "payload") => {
            &["viewer-package-truncated", "viewer-package-ask"]
        }
        ("viewer.package.invalid", "version") => &["viewer-package-foreign", "viewer-package-ask"],
        ("viewer.package.invalid", "checksum") => &["viewer-package-changed", "viewer-package-ask"],
        ("viewer.package.invalid", "comments.export") => &["viewer-comments-other-export"],
        ("viewer.package.invalid", target) if target.starts_with("comments") => {
            &["viewer-comments-foreign", "viewer-comments-ask"]
        }
        ("viewer.package.invalid" | "viewer.model.invalid" | "viewer.camera.range", _) => {
            &["viewer-package-invalid", "viewer-package-ask"]
        }
        ("viewer.comments.open", _) if error.phase() == RejectionPhase::Request => {
            &["viewer-comments-no-model", "viewer-comments-model-first"]
        }
        ("viewer.comments.package", _) => &[
            "viewer-comments-no-package",
            "viewer-comments-beside-package",
        ],
        _ => &[],
    }
}

/// The check that refused, what the system answered and the fix, in English.
fn technical_lines(ui: &mut egui::Ui, error: &Rejection) {
    // Display ends with the hint; it gets a line of its own instead.
    let technical = match error.target_name() {
        "" => format!("{}: {}", error.code(), error.reason_text()),
        target => format!("{} at {target}: {}", error.code(), error.reason_text()),
    };
    ui.small(technical);
    // What the system answered, e.g. that the file may not be read.
    for cause in error.causes() {
        ui.small(cause);
    }
    ui.small(error.fix_hint_text());
}

fn file_error(path: &Path, error: std::io::Error) -> Rejection {
    Rejection::new("viewer.file.open", RejectionPhase::Io)
        .target(path.display().to_string())
        .reason("The local file could not be opened.")
        .fix_hint("Choose an accessible .ketchup-view or .ketchup-comments file.")
        .caused_by(error)
}

/// A package read and checked, every scene's camera included, before it
/// replaces what is open; it needs no window, so it can be made on another
/// thread.
pub(crate) struct Prepared {
    model: Model,
    scene: Option<usize>,
    camera: Camera,
    review: Review,
}

impl Prepared {
    fn new(
        package: ketchup_view_format::IdentifiedPackage,
        comments: Option<ketchup_view_format::Comments>,
    ) -> Result<Self, Rejection> {
        let model = Model::from_identified(package)?;
        let cameras = model
            .manifest()
            .scenes
            .iter()
            .map(|s| Camera::from_scene(&model, &s.camera))
            .collect::<Result<Vec<_>, _>>()?;
        let scene = model
            .manifest()
            .start_scene
            .and_then(|id| model.manifest().scenes.iter().position(|s| s.id == id));
        let camera = scene.map_or_else(|| Camera::fit(&model), |i| cameras[i].clone());
        let review = match comments {
            Some(comments) => Review::with(comments),
            None => Review::new(&model)?,
        };
        Ok(Self {
            model,
            scene,
            camera,
            review,
        })
    }

    /// The package and the comments saved into it, read from `reader`.
    pub(crate) fn read(reader: impl Read) -> Result<Self, Rejection> {
        let (package, comments) =
            ketchup_view_format::IdentifiedPackage::read_with_comments(reader)?;
        Self::new(package, comments)
    }
}

fn open_file(path: &Path) -> Result<std::fs::File, Rejection> {
    std::fs::File::open(path).map_err(|error| file_error(path, error))
}

/// The `.ketchup-view` next to `comments` whose payload has `sha256`; other
/// packages and unreadable files are skipped, never matched by name.
fn sibling_package(
    comments: &Path,
    sha256: &str,
) -> Result<ketchup_view_format::IdentifiedPackage, Rejection> {
    let folder = comments.parent().unwrap_or_else(|| Path::new("."));
    let entries = std::fs::read_dir(folder).map_err(|error| file_error(folder, error))?;
    entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .and_then(|value| value.to_str())
                .is_some_and(|value| value.eq_ignore_ascii_case("ketchup-view"))
        })
        .filter_map(|path| {
            let file = std::io::BufReader::new(std::fs::File::open(path).ok()?);
            Some(ketchup_view_format::IdentifiedPackage::read_with_comments(file).ok()?.0)
        })
        .find(|package| package.payload_sha256() == sha256)
        .ok_or_else(|| {
            Rejection::new("viewer.comments.package", RejectionPhase::Request)
                .target(comments.display().to_string())
                .reason("The Viewer package these comments were written on is not in this folder.")
                .fix_hint("Put the .ketchup-comments next to its .ketchup-view, or open that package first.")
        })
}

impl eframe::App for ViewerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Closing with unsaved comments warns once; closing again discards them.
        if ctx.input(|input| input.viewport().close_requested()) && !self.may_discard_comments() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        self.show(ctx);
    }
}

#[cfg(test)]
pub(crate) mod tests;
