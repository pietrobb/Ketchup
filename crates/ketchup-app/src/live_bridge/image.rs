//! CAD-only readback. The GUI framebuffer is never an image source.
use super::*;
use crate::delivery::Deliver;
use crate::{CameraViewState, ProjectedEdge, ProjectedFace, ProjectedViewportScene, ViewFlag};
use egui::{ColorImage, Rect, Shape};
use ketchup_interaction::{Vec3, projection::CanonicalInteractionProjection};
use ketchup_model::{
    document::{InstancePath, OccurrenceId},
    exact_product::ExactBodyPackage,
    topology::TopologicalElementKind,
};
use std::time::{Duration, Instant};

#[path = "image_look.rs"]
mod look;
#[cfg(test)]
#[path = "image_privacy_tests.rs"]
mod privacy_tests;
use look::Look;
#[path = "image_target.rs"]
mod target;

const MAX_SOURCE_PIXELS: usize = 16_777_216;
/// Every edge segment painted by the CPU is a shape: a see-through model of 88 parts with
/// 736 round holes has 110 000.
const MAX_SHAPES: usize = 400_000;
/// How long the window's own view may take to come back from the GPU.
const WINDOW_VIEW_TIME: Duration = Duration::from_secs(5);
/// The same for an image with its own camera: up to four pictures are painted and read back
/// one after another. The server waits longer ([`ketchup_mcp::DEFAULT_RESPONSE_WAIT`]).
const OWN_VIEW_TIME: Duration = Duration::from_secs(20);

#[derive(Default)]
pub(super) struct ImageState {
    pending: Option<PendingImage>,
    /// What this frame painted for the image: nothing while an image with a camera of its
    /// own waits, or once it is captured.
    painted: Option<Result<Vec<Painted>, &'static str>>,
}
impl ImageState {
    pub(super) fn is_pending(&self) -> bool {
        self.pending.is_some()
    }

    pub(super) fn revoke(&mut self) {
        if let Some(request) = self.pending.take() {
            drop(request.capture);
        }
        self.painted = None;
    }
    fn purge_abandoned(&mut self, session: u64) {
        if self.pending.as_ref().is_some_and(|r| {
            r.queued.session != session || r.queued.cancelled.load(Ordering::Acquire)
        }) {
            self.revoke();
        }
    }
}
struct PendingImage {
    queued: Queued,
    deadline: Instant,
    initial: VisualState,
    mode: CaptureMode,
    max_side_px: u32,
    framing: ImageFraming,
    detail: Option<ResolvedImageDetail>,
    nonce: CaptureNonce,
    /// The camera and display switches of the image, when they are not the window's.
    look: Option<Look>,
    /// Each picture of the image once it is painted; the window's view is one.
    capture: Vec<Shot>,
    /// A Zoom Fit was still pending when the image was requested, so the
    /// camera the request was issued with is intentionally superseded by the
    /// framed one. Any other camera change still makes the image stale.
    fit_pending_at_request: bool,
}
impl PendingImage {
    fn may_wait(&self) -> bool {
        Instant::now() + FIT_WAIT_RESERVE < self.deadline
    }
}
/// One painted picture on its way back from the GPU.
struct Shot {
    painted: Painted,
    /// None while an earlier picture of the image is on its way: several at once came back
    /// empty from the software renderer.
    readback: Option<target::Readback>,
    /// Rendered at once, not by a callback of the window's frame.
    direct: bool,
    pixels: Option<ColorImage>,
}
/// The pixels of one picture as they go into the image, and what part of the source they are.
struct Picture {
    size: [usize; 2],
    rgb: Vec<u8>,
    crop_px: [usize; 4],
}
/// Leave the last second of the image deadline for the capture itself.
const FIT_WAIT_RESERVE: Duration = Duration::from_secs(1);
#[derive(Clone)]
struct ResolvedImageDetail {
    request: ImageDetailTarget,
    /// The wire name of the framed element: "edge" or "face".
    kind_name: &'static str,
    reference_id: String,
    world_points: Vec<Vec3>,
}
#[derive(Clone, Debug, PartialEq)]
struct CaptureNonce([u8; 32]);
#[derive(Clone, PartialEq)]
struct VisualState {
    stamp: Stamp,
    camera: CameraViewState,
    distance: f64,
    selection: Result<Vec<u64>, selection_view::SelectionRefusal>,
    primary: Option<SelectionId>,
    exact: u64,
    topology: u64,
    exact_complete: bool,
    evaluating: bool,
    theme: String,
}
impl VisualState {
    fn read(app: &KetchupApp) -> Self {
        Self {
            stamp: app.live_bridge_stamp(),
            camera: app.camera_view_state(),
            distance: app.camera.distance_mm,
            selection: LiveBridge::viewed_selection(app),
            primary: app.selection.primary.clone(),
            exact: app.exact.results.contents_stamp(),
            topology: app.exact.topology_results.contents_stamp(),
            exact_complete: app.exact.source.as_ref()
                == Some(&ketchup_application::evaluation::exact_source(
                    &app.document.current(),
                )),
            evaluating: app.exact.task.is_some(),
            theme: format!("{:?}", app.window.theme),
        }
    }

    /// Whether both show the same model and selection, wherever their cameras are.
    fn same_but_for_the_camera(&self, other: &Self) -> bool {
        Self {
            camera: other.camera,
            distance: other.distance,
            ..self.clone()
        } == *other
    }
}
/// Where a scene is painted: its rectangle on a screen of its own.
#[derive(Clone, Copy)]
struct Canvas {
    rect: Rect,
    screen: Rect,
    ppp: f32,
    pass: u64,
}
struct Painted {
    state: VisualState,
    rect: Rect,
    crop: Rect,
    screen: Rect,
    ppp: f32,
    pass: u64,
    shapes: Vec<egui::epaint::ClippedShape>,
    callbacks: usize,
    jobs: Vec<egui::epaint::ClippedPrimitive>,
    atlas: ColorImage,
}
impl Painted {
    fn same(&self, other: &Self) -> bool {
        self.state == other.state
            && self.rect == other.rect
            && self.crop == other.crop
            && self.screen == other.screen
            && self.ppp == other.ppp
            && self.shapes == other.shapes
            && self.callbacks == other.callbacks
    }
}
// This only compares our private CAD output between frames. It is NOT a privacy
// whitelist. Callback provenance comes from paint_scene_base_layers, never from
// inspecting or downcasting arbitrary shapes in the application's graphics.
fn normalize(shape: &mut Shape, callbacks: &mut usize) {
    match shape {
        Shape::Callback(_) => {
            *callbacks += 1;
            *shape = Shape::Noop;
        }
        Shape::Vec(shapes) => {
            for shape in shapes {
                normalize(shape, callbacks);
            }
        }
        _ => {}
    }
}

fn nothing_drawn(selection: &[u64]) -> &'static str {
    failure(
        "invalid_image_framing",
        "The selected parts have nothing drawn in the view: they are hidden or still being evaluated.",
        json!({"selection": selection}),
    )
}

fn selection_crop(
    app: &KetchupApp,
    viewport: Rect,
    selection: &[u64],
    primary: Option<&SelectionId>,
    faces: &[ProjectedFace],
    edges: &[ProjectedEdge],
) -> Result<Rect, &'static str> {
    let mut target = primary.and_then(|primary| {
        faces
            .iter()
            .filter(|face| &face.selection == primary)
            .flat_map(|face| face.polygon.points())
            .chain(
                edges
                    .iter()
                    .filter(|edge| &edge.selection == primary)
                    .flat_map(|edge| edge.points.iter()),
            )
            .map(|point| Rect::from_min_max(*point, *point))
            .reduce(|left, right| left.union(right))
    });
    let selected = |id: &SelectionId| selection.contains(&id.instance_path.root_occurrence().0);
    if target.is_none() {
        // What is drawn of the selected parts, whatever their shape.
        target = faces
            .iter()
            .filter(|face| selected(&face.selection))
            .flat_map(|face| face.polygon.points())
            .chain(
                edges
                    .iter()
                    .filter(|edge| selected(&edge.selection))
                    .flat_map(|edge| edge.points.iter()),
            )
            .map(|point| Rect::from_min_max(*point, *point))
            .reduce(|left, right| left.union(right));
    }
    if target.is_none() {
        target = selection
            .iter()
            .filter_map(|id| app.occurrence_box_geometry(*id))
            .flat_map(|(origin, size)| {
                crate::box_corners(size.x, size.y, size.z)
                    .map(|point| app.project_to_screen(point + origin, viewport))
            })
            .map(|point| Rect::from_min_max(point, point))
            .reduce(|left, right| left.union(right));
    }
    let target = target.ok_or_else(|| nothing_drawn(selection))?;
    let padding = target.width().max(target.height()).mul_add(0.12, 8.0);
    let crop = target.expand(padding).intersect(viewport.shrink(2.0));
    if crop.width() < 2.0 || crop.height() < 2.0 {
        return Err(failure(
            "invalid_image_framing",
            "The selected parts are outside the current view, or the window is too small to draw them. Set view zoom_fit and retry.",
            json!({"selection": selection,
                "viewport_px": [viewport.width(), viewport.height()]}),
        ));
    }
    Ok(crop)
}

fn detail_crop(
    viewport: Rect,
    app: &KetchupApp,
    detail: &ResolvedImageDetail,
) -> Result<Rect, &'static str> {
    let target = detail
        .world_points
        .iter()
        .map(|point| app.project_to_screen(*point, viewport))
        .map(|point| Rect::from_min_max(point, point))
        .reduce(|left, right| left.union(right))
        .ok_or("invalid_image_framing")?;
    let padding = target.width().max(target.height()).mul_add(0.12, 8.0);
    let crop = target.expand(padding).intersect(viewport.shrink(2.0));
    if crop.width() < 2.0 || crop.height() < 2.0 {
        return Err("invalid_image_framing");
    }
    Ok(crop)
}

fn resolve_detail(
    app: &KetchupApp,
    query: &ModelQuery,
    target: &ImageDetailTarget,
) -> Result<ResolvedImageDetail, &'static str> {
    if target.occurrence_id == 0
        || target.entity_id == 0
        || !matches!(target.kind, EntityKind::Edges | EntityKind::Faces)
    {
        return Err("invalid_image_framing");
    }
    let snapshot = app.document.current();
    let detail = query
        .detail_with_topology(
            &snapshot,
            &app.exact.topology_results,
            target.kind,
            target.entity_id,
        )
        .map_err(|error| failure("invalid_image_framing", format!("{error:?}"), json!({})))?;
    let item = detail.get("item").ok_or("invalid_image_framing")?;
    let definition_id = item["definition_id"]
        .as_u64()
        .ok_or("invalid_image_framing")?;
    let ordinal = item["ordinal"]
        .as_u64()
        .and_then(|value| u32::try_from(value).ok())
        .ok_or("invalid_image_framing")?;
    let reference_id = item["reference_id"]
        .as_str()
        .filter(|value| !value.is_empty())
        .ok_or("invalid_image_framing")?
        .to_owned();
    let occurrence_path = InstancePath::root(OccurrenceId(target.occurrence_id));
    let projection = CanonicalInteractionProjection::from_snapshot(&snapshot);
    let occurrence = projection
        .occurrences()
        .iter()
        .find(|occurrence| occurrence.instance_path == occurrence_path)
        .filter(|occurrence| occurrence.body.definition_id.0 == definition_id)
        .ok_or("invalid_image_framing")?;
    let (kind, kind_name) = match target.kind {
        EntityKind::Edges => (TopologicalElementKind::Edge, "edge"),
        EntityKind::Faces => (TopologicalElementKind::Face, "face"),
        _ => return Err("invalid_image_framing"),
    };
    let mut local_bounds = None;
    for (key, package) in app
        .exact
        .topology_results
        .body_values(&snapshot)
        .map_err(|error| failed_because("invalid_image_framing", error))?
    {
        let ExactBodyPackage::Graph(package) = package.as_ref() else {
            continue;
        };
        if key.definition_id.0 != definition_id {
            continue;
        }
        let Some(reference) = package
            .topological_references
            .iter()
            .filter(|reference| reference.kind == kind)
            .nth(ordinal as usize)
        else {
            continue;
        };
        if reference.lineage_digest != reference_id {
            continue;
        }
        if local_bounds.is_some() {
            return Err("invalid_image_framing");
        }
        local_bounds = Some(match target.kind {
            EntityKind::Edges => package
                .edge_evidence
                .iter()
                .find(|evidence| evidence.edge_ordinal == ordinal)
                .map(|evidence| evidence.bounds_mm)
                .ok_or("invalid_image_framing")?,
            EntityKind::Faces => {
                let mut bounds = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
                let mut found = false;
                for triangle in package
                    .triangles
                    .iter()
                    .zip(package.triangle_face_ordinals.iter())
                    .filter(|(_, face_ordinal)| **face_ordinal == ordinal)
                    .map(|(triangle, _)| triangle)
                {
                    for index in triangle.vertex_indices {
                        let point = package
                            .vertices
                            .get(index as usize)
                            .ok_or("invalid_image_framing")?
                            .position_mm;
                        found = true;
                        for axis in 0..3 {
                            bounds[0][axis] = bounds[0][axis].min(point[axis]);
                            bounds[1][axis] = bounds[1][axis].max(point[axis]);
                        }
                    }
                }
                found.then_some(bounds).ok_or("invalid_image_framing")?
            }
            _ => return Err("invalid_image_framing"),
        });
    }
    let bounds = local_bounds.ok_or("invalid_image_framing")?;
    let matrix = occurrence.canonical_world_transform.matrix();
    let mut world_points = Vec::with_capacity(8);
    for x in [bounds[0][0], bounds[1][0]] {
        for y in [bounds[0][1], bounds[1][1]] {
            for z in [bounds[0][2], bounds[1][2]] {
                world_points.push(Vec3::new(
                    matrix[0] * x + matrix[1] * y + matrix[2] * z + matrix[3],
                    matrix[4] * x + matrix[5] * y + matrix[6] * z + matrix[7],
                    matrix[8] * x + matrix[9] * y + matrix[10] * z + matrix[11],
                ));
            }
        }
    }
    Ok(ResolvedImageDetail {
        request: target.clone(),
        kind_name,
        reference_id,
        world_points,
    })
}

impl KetchupApp {
    pub(crate) fn begin_live_image_frame(&mut self) {
        if let Some(bridge) = self.live.bridge.as_mut() {
            bridge.image.painted = None;
        }
    }
    /// Paints what the pending image shows: the scene of the window's view, or scenes of its
    /// own camera.
    pub(crate) fn record_live_image_scene(
        &mut self,
        ui: &egui::Ui,
        rect: Rect,
        scene: &ProjectedViewportScene,
    ) {
        let Some(pending) = self
            .live
            .bridge
            .as_ref()
            .and_then(|bridge| bridge.image.pending.as_ref())
        else {
            return;
        };
        let (mode, framing, detail) = (pending.mode, pending.framing, pending.detail.clone());
        let (look, max_side_px) = (pending.look.clone(), pending.max_side_px);
        // An image with its own camera is painted once, when no exact result is on its way.
        let painted_or_waits =
            !pending.capture.is_empty() || (self.exact.task.is_some() && pending.may_wait());
        let painted = (|| {
            let pass = ui.ctx().cumulative_pass_nr();
            if let Some(look) = look {
                if painted_or_waits {
                    return Ok(Vec::new());
                }
                let screen = look.canvas(rect, max_side_px);
                let canvas = Canvas {
                    rect: screen,
                    screen,
                    ppp: 1.0,
                    pass,
                };
                return look
                    .sides
                    .iter()
                    .map(|side| {
                        let bounds = match framing {
                            ImageFraming::Viewport if side.keeps_direction() => Vec::new(),
                            ImageFraming::Viewport => self.active_frame_bounds(),
                            ImageFraming::Selection => {
                                let selection = LiveBridge::viewed_selection(self)?;
                                let bounds = self
                                    .active_boxes()
                                    .into_iter()
                                    .filter(|part| {
                                        selection.contains(&part.instance_path.root_occurrence().0)
                                    })
                                    .map(|part| (part.origin_mm, part.size_mm))
                                    .collect::<Vec<_>>();
                                if bounds.is_empty() {
                                    return Err(nothing_drawn(&selection));
                                }
                                bounds
                            }
                            ImageFraming::DetailSelection => detail
                                .as_ref()
                                .ok_or("invalid_image_framing")?
                                .world_points
                                .iter()
                                .map(|point| (*point, Vec3::new(0.0, 0.0, 0.0)))
                                .collect(),
                        };
                        self.with_look(&look, *side, screen, &bounds, |app| {
                            let scene = app.project_viewport_scene(screen, false);
                            app.paint_cad(canvas, &scene)
                        })
                    })
                    .collect();
            }
            let screen = ui.ctx().screen_rect();
            if mode == CaptureMode::VisibleViewport
                && (!ui.is_visible()
                    || !ui.clip_rect().contains_rect(rect)
                    || !screen.contains_rect(rect))
            {
                return Err("hidden_viewport");
            }
            let mut painted = self.paint_cad(
                Canvas {
                    rect,
                    screen,
                    ppp: ui.ctx().pixels_per_point(),
                    pass,
                },
                scene,
            )?;
            match framing {
                ImageFraming::Viewport => {}
                ImageFraming::Selection => {
                    painted.crop = selection_crop(
                        self,
                        rect,
                        &painted.state.selection.clone()?,
                        painted.state.primary.as_ref(),
                        &scene.faces,
                        &scene.edges,
                    )?;
                }
                ImageFraming::DetailSelection => {
                    painted.crop =
                        detail_crop(rect, self, detail.as_ref().ok_or("invalid_image_framing")?)?;
                }
            }
            Ok(vec![painted])
        })();
        if let Some(bridge) = self.live.bridge.as_mut() {
            bridge.image.painted = Some(painted);
        }
    }
    /// Deliberately accepts CAD data, NOT a layer/range from the GUI context.
    /// No menus, chat, viewport readouts, debug plugins or externally supplied
    /// shapes can paint into this private context or its eventual GPU target.
    fn paint_cad(
        &self,
        canvas: Canvas,
        scene: &ProjectedViewportScene,
    ) -> Result<Painted, &'static str> {
        let Canvas {
            rect,
            screen,
            ppp,
            pass,
        } = canvas;
        let plan = &scene.scene_plan;
        target::dimensions(screen, ppp)?;
        let cad = egui::Context::default();
        cad.set_pixels_per_point(ppp);
        let output = cad.run(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                let painter = egui::Painter::new(ctx.clone(), egui::LayerId::background(), rect);
                let palette = self.palette();
                let (inner, outer) = if self.view.contains(ViewFlag::WhiteBackground) {
                    (egui::Color32::WHITE, egui::Color32::WHITE)
                } else {
                    (palette.viewport_inner, palette.viewport_outer)
                };
                crate::theme::paint_vignette(&painter, rect, inner, outer);
                self.paint_projected_shadows(&painter, rect, &scene.viewport_boxes);
                self.paint_scene_base_layers(&painter, rect, plan.clone());
                self.paint_projected_faces(&painter, &scene.faces);
                self.paint_projected_edges(&painter, &scene.edges);
                self.paint_viewport_fog(&painter, rect);
                self.paint_projected_selection(&painter, &scene.edges);
            },
        );
        if output.shapes.is_empty() {
            return Err("image_unavailable");
        }
        if output.shapes.len() > MAX_SHAPES {
            return Err(failure(
                "image_too_detailed",
                format!(
                    "The view draws {} lines and shapes; an image holds {MAX_SHAPES}.",
                    output.shapes.len()
                ),
                json!({"shapes": output.shapes.len(), "limit": MAX_SHAPES}),
            ));
        }
        let jobs = cad.tessellate(output.shapes.clone(), ppp);
        let atlas = cad.fonts(|f| f.image());
        let mut shapes = output.shapes;
        let mut callbacks = 0;
        for entry in &mut shapes {
            normalize(&mut entry.shape, &mut callbacks);
        }
        // paint_scene_base_layers adds one callback for the underlays, one for the scene.
        let painted_callbacks =
            usize::from(plan.is_some()) + usize::from(!self.render.underlay_frame.is_empty());
        if callbacks > painted_callbacks {
            return Err("unsupported_image_renderer");
        }
        Ok(Painted {
            state: VisualState::read(self),
            rect,
            crop: rect.shrink(look::MARGIN),
            screen,
            ppp,
            pass,
            shapes,
            callbacks,
            jobs,
            atlas,
        })
    }
    pub(crate) fn finish_live_image_frame(&mut self, ctx: &egui::Context) {
        let Some(mut bridge) = self.live.bridge.take() else {
            return;
        };
        bridge.finish_image(self, ctx);
        self.live.bridge = Some(bridge);
    }
}
impl LiveBridge {
    pub(super) fn request_image(
        &mut self,
        app: &KetchupApp,
        ctx: &egui::Context,
        image: ImageRequest,
        queued: Queued,
    ) {
        self.image.purge_abandoned(self.session);
        let result = (|| {
            let ImageRequest {
                expected,
                image_protocol_version,
                capture_mode,
                max_side_px,
                framing,
                detail_target,
                ..
            } = &image;
            if *image_protocol_version != IMAGE_PROTOCOL_VERSION {
                return Err("unsupported_image_protocol");
            }
            if !(MIN_IMAGE_SIDE_PX..=MAX_IMAGE_SIDE_PX).contains(max_side_px) {
                return Err("invalid_image_dimensions");
            }
            let look = Look::of(&image).map_err(look::LookRefusal::code)?;
            Self::guard(app, expected)?;
            Self::available(app, super::ui_busy(ctx))?;
            if self.image.pending.is_some() {
                return Err(failure(
                    "busy",
                    "An earlier image request is still waiting for its frame.",
                    json!({}),
                ));
            }
            let mut nonce = [0; 32];
            getrandom::fill(&mut nonce)
                .map_err(|error| failure("image_unavailable", error.to_string(), json!({})))?;
            let initial = VisualState::read(app);
            let detail = match (*framing, detail_target.as_ref()) {
                (ImageFraming::Viewport | ImageFraming::Selection, None) => None,
                (ImageFraming::DetailSelection, Some(target)) => {
                    Some(resolve_detail(app, &self.query, target)?)
                }
                (ImageFraming::DetailSelection, None) => {
                    return Err(failure(
                        "invalid_image_framing",
                        "framing detail_selection needs a detail target (occurrence, kind and entity ID from a faces/edges query).",
                        json!({}),
                    ));
                }
                (_, Some(_)) => {
                    return Err(failure(
                        "invalid_image_framing",
                        format!(
                            "A detail target only applies to framing detail_selection, not {}.",
                            framing.as_str()
                        ),
                        json!({}),
                    ));
                }
            };
            if *framing == ImageFraming::Selection && initial.selection.clone()?.is_empty() {
                return Err(failure(
                    "invalid_image_framing",
                    "Nothing is selected in the window. Select parts with the selection action first.",
                    json!({}),
                ));
            }
            Ok((
                initial,
                *capture_mode,
                *max_side_px,
                *framing,
                detail,
                look,
                CaptureNonce(nonce),
            ))
        })();
        match result {
            Ok((initial, mode, max_side_px, framing, detail, look, nonce)) => {
                self.image.pending = Some(PendingImage {
                    queued,
                    deadline: Instant::now()
                        + if look.is_some() {
                            OWN_VIEW_TIME
                        } else {
                            WINDOW_VIEW_TIME
                        },
                    initial,
                    mode,
                    max_side_px,
                    framing,
                    detail,
                    nonce,
                    look,
                    capture: Vec::new(),
                    fit_pending_at_request: app.camera.zoom_fit_pending,
                })
            }
            Err(code) => {
                queued.reply.deliver(Response::error(queued.id, code));
            }
        }
        ctx.request_repaint();
    }
    fn finish_image(&mut self, app: &KetchupApp, ctx: &egui::Context) {
        let Some(mut request) = self.image.pending.take() else {
            return;
        };
        if request.queued.cancelled.load(Ordering::Acquire)
            || request.queued.session != self.session
        {
            return;
        }
        let result = (|| {
            if Instant::now() >= request.deadline {
                return Err("image_timeout");
            }
            if request.initial.stamp.mutation_epoch != app.document.mutation_epoch() {
                return Err("stale_document");
            }
            Self::available(app, super::ui_busy(ctx))?;
            if request.mode == CaptureMode::VisibleViewport
                && (ctx.viewport_id() != egui::ViewportId::ROOT
                    || ctx.input(|i| i.viewport().minimized == Some(true) || !i.focused))
            {
                return Err("hidden_viewport");
            }
            let state = VisualState::read(app);
            let own_camera = request.look.is_some();
            if request.capture.is_empty() && (request.fit_pending_at_request || own_camera) {
                // A Zoom Fit asked for before the model was laid out or evaluated
                // (typically right after launch) may still be waiting to frame it;
                // photographing the unframed camera would show an empty grid.
                // Exact results landing mid-capture would also make it stale.
                let settling = state.evaluating
                    || (request.fit_pending_at_request && app.camera.zoom_fit_pending);
                if settling && request.may_wait() {
                    return Ok(None);
                }
                request.initial.camera = state.camera;
                request.initial.distance = state.distance;
            }
            let painted = self.image.painted.take().ok_or(
                if request.mode == CaptureMode::VisibleViewport {
                    "hidden_viewport"
                } else {
                    "image_unavailable"
                },
            )??;
            // The camera of the image is not the window's, so the user may turn that one.
            let current = |painted: &Painted| {
                if own_camera {
                    state.same_but_for_the_camera(&painted.state)
                } else {
                    state == painted.state
                }
            };
            if !painted.iter().all(current) {
                return Err("stale_image");
            }
            if request.capture.is_empty() {
                let Some(first) = painted.first() else {
                    return Ok(None);
                };
                if (!own_camera && first.state.camera != request.initial.camera)
                    || first.state.selection != request.initial.selection
                    || first.state.primary != request.initial.primary
                {
                    return Err("stale_image");
                }
                request.capture = painted
                    .into_iter()
                    .map(|painted| Shot {
                        painted,
                        readback: None,
                        direct: false,
                        pixels: None,
                    })
                    .collect();
            } else {
                let unchanged = if own_camera {
                    request.capture.iter().all(|shot| current(&shot.painted))
                } else {
                    let mut shots = request.capture.iter();
                    painted
                        .iter()
                        .all(|painted| shots.next().is_some_and(|shot| shot.painted.same(painted)))
                };
                if !unchanged {
                    return Err("stale_image");
                }
            }
            if let Some(shot) = request
                .capture
                .iter_mut()
                .find(|shot| shot.pixels.is_none())
            {
                let Some(readback) = &shot.readback else {
                    let (nonce, cancelled) =
                        (request.nonce.clone(), request.queued.cancelled.clone());
                    shot.readback = Some(match (&app.render.wgpu_device, &app.render.wgpu_queue) {
                        (Some(device), Some(queue)) if request.mode == CaptureMode::Offscreen => {
                            shot.direct = true;
                            target::submit(device, queue, &shot.painted, nonce, cancelled)?
                        }
                        _ => target::schedule(ctx, &shot.painted, nonce, cancelled)?,
                    });
                    return Ok(None);
                };
                // A discarded pass never executes its GPU callback. Do not attach
                // an old stamp to a later pass; fail closed rather than reuse it.
                let Some(pixels) = readback.take()? else {
                    return Ok(None);
                };
                if pixels.nonce != request.nonce
                    || pixels.pass != shot.painted.pass
                    || ctx.cumulative_pass_nr() <= shot.painted.pass
                {
                    return Err("invalid_image_callback");
                }
                shot.pixels = Some(pixels.image);
            }
            let mut pictures = Vec::with_capacity(request.capture.len());
            for shot in &request.capture {
                let Some(image) = &shot.pixels else {
                    return Ok(None);
                };
                pictures.push(sampled(&shot.painted, image, request.max_side_px)?);
            }
            Ok(described(&request, pictures))
        })();
        match result {
            Ok(None) => {
                self.image.pending = Some(request);
                ctx.request_repaint_after(Duration::from_millis(10));
            }
            Ok(Some(value)) => {
                let id = request.queued.id;
                finish_image_request(
                    app,
                    request,
                    Response {
                        version: 1,
                        id,
                        ok: true,
                        stamp: None,
                        result: Some(value),
                        error: None,
                    },
                );
            }
            Err(code) => {
                let response = Response::error(request.queued.id, code);
                finish_image_request(app, request, response);
            }
        }
    }
}
/// Answers a finished image request and revokes its retained callbacks,
/// including ones from discarded passes.
fn finish_image_request(app: &KetchupApp, request: PendingImage, mut response: Response) {
    response.stamp = Some(request.capture.first().map_or_else(
        || app.live_bridge_stamp(),
        |shot| shot.painted.state.stamp.clone(),
    ));
    if serde_json::to_vec(&response).map_or(true, |v| v.len() > MAX_IMAGE_FRAME_BYTES) {
        response = Response::error(request.queued.id, "response_limit");
    }
    if !request.queued.cancelled.load(Ordering::Acquire) {
        request.queued.reply.deliver(response);
    }
    drop(request.capture);
}
/// The cropped part of `capture`'s pixels, at most `max_side_px` long.
fn sampled(
    capture: &Painted,
    image: &ColorImage,
    max_side_px: u32,
) -> Result<Picture, &'static str> {
    let ppp = capture.ppp;
    let expected = target::dimensions(capture.screen, ppp)?.map(|v| v as usize);
    let count = image.size[0]
        .checked_mul(image.size[1])
        .ok_or("response_limit")?;
    if image.size != expected || count > MAX_SOURCE_PIXELS || image.pixels.len() != count {
        return Err("invalid_image_dimensions");
    }
    // This is an isolated CAD texture, never a crop of the GUI framebuffer.
    let rect = capture.crop;
    let [x0, y0, x1, y1] = [
        (rect.min.x * ppp).ceil() as usize,
        (rect.min.y * ppp).ceil() as usize,
        (rect.max.x * ppp).floor() as usize,
        (rect.max.y * ppp).floor() as usize,
    ];
    if x1 <= x0 || y1 <= y0 || x1 > image.size[0] || y1 > image.size[1] {
        return Err("invalid_image_dimensions");
    }
    let (sw, sh) = (x1 - x0, y1 - y0);
    let scale = f64::from(max_side_px) / sw.max(sh) as f64;
    let w = ((sw as f64 * scale.min(1.0)).floor() as usize).max(1);
    let h = ((sh as f64 * scale.min(1.0)).floor() as usize).max(1);
    let mut rgb = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        for x in 0..w {
            let pixel = image.pixels[(y0 + (2 * y + 1) * sh / (2 * h)) * image.size[0]
                + x0
                + (2 * x + 1) * sw / (2 * w)];
            if pixel.a() != 255 {
                return Err("incomplete_image");
            }
            rgb.extend_from_slice(&pixel.to_array()[..3]);
        }
    }
    Ok(Picture {
        size: [w, h],
        rgb,
        crop_px: [x0, y0, sw, sh],
    })
}

/// Where the camera of `state` looks from.
fn view_json(state: &VisualState) -> Value {
    let camera = &state.camera;
    json!({"projection":format!("{:?}",camera.projection_mode),"yaw":camera.yaw,"pitch":camera.pitch,
        "target_z_mm":camera.target_z,"zoom":camera.zoom,"pan":[camera.pan.x,camera.pan.y],"distance_mm":state.distance})
}

/// The answer to `request`, whose captured shots became `pictures`.
fn described(request: &PendingImage, pictures: Vec<Picture>) -> Option<Value> {
    let shot = request.capture.first()?;
    let (capture, state) = (&shot.painted, &shot.painted.state);
    let crop_px = pictures.first()?.crop_px;
    let mut view = view_json(state);
    let (size, rgb) = match &request.look {
        None => {
            let picture = pictures.into_iter().next()?;
            (picture.size, picture.rgb)
        }
        Some(look) => {
            let sheet = look.sheet(pictures);
            if let [side] = look.sides.as_slice() {
                view["name"] = json!(side.name);
            } else {
                view = look
                    .sides
                    .iter()
                    .zip(&request.capture)
                    .zip(&sheet.cells)
                    .map(|((side, shot), cell)| {
                        let mut view = view_json(&shot.painted.state);
                        view["name"] = json!(side.name);
                        view["px"] = json!(cell);
                        view
                    })
                    .collect();
            }
            (sheet.size, sheet.rgb)
        }
    };
    let framing = request.framing;
    let framing_occurrence_ids: Vec<u64> = match framing {
        ImageFraming::Viewport => Vec::new(),
        ImageFraming::Selection => state.selection.iter().flatten().copied().collect(),
        ImageFraming::DetailSelection => request
            .detail
            .iter()
            .map(|target| target.request.occurrence_id)
            .collect(),
    };
    let framing_detail = request.detail.as_ref().map(|target| {
        json!({"kind":target.kind_name,
            "entity_id":target.request.entity_id,"reference_id":target.reference_id})
    });
    let mode = request.mode;
    Some(
        json!({"mime_type":"image/png","encoding":"base64","data":base64(&png_rgb(size[0], size[1], &rgb)),"width":size[0],"height":size[1],
        "scope":"cad_viewport","image_protocol_version":IMAGE_PROTOCOL_VERSION,"capture_mode":mode.as_str(),"stamp":state.stamp,"capture_pass":capture.pass,
        "source_size_px":shot.pixels.as_ref().map(|image| image.size),"crop_px":crop_px,"pixels_per_point":capture.ppp,
        "sampling":"nearest_center","thumbnail":framing == ImageFraming::Viewport && request.look.is_none(),"requested_max_side_px":request.max_side_px,
        "framing":{"mode":framing.as_str(),"occurrence_ids":framing_occurrence_ids,"detail":framing_detail},
        "view":view,
        "selection":state.selection.as_ref().ok(),
        "render":{"render_correlated":true,"callback_correlated":!shot.direct,
            "viewport_visibility_required":mode == CaptureMode::VisibleViewport,
            "viewport_unoccluded":mode == CaptureMode::VisibleViewport,"geometry_complete":false,
            "source":"isolated_cad_target","gui_overlays_included":false,
            "completeness":"display_only_not_geometry_validation","exact_contents_stamp":state.exact,
            "topology_contents_stamp":state.topology,"exact_evaluation_complete":state.exact_complete,
            "exact_evaluation_pending":state.evaluating,"scene_callbacks":capture.callbacks,
            "paint_shape_count":capture.shapes.len(),"style":format!("{:?}",state.camera),"theme":state.theme}}),
    )
}
// Bounded RGB PNG using stored DEFLATE blocks: lossless and dependency-free.
fn png_rgb(w: usize, h: usize, rgb: &[u8]) -> Vec<u8> {
    let mut raw = Vec::with_capacity(rgb.len() + h);
    for row in rgb.chunks_exact(w * 3) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let mut z = vec![0x78, 0x01];
    let block_count = raw.len().div_ceil(u16::MAX as usize);
    for (index, block) in raw.chunks(u16::MAX as usize).enumerate() {
        z.push(u8::from(index + 1 == block_count));
        let n = block.len() as u16;
        z.extend_from_slice(&n.to_le_bytes());
        z.extend_from_slice(&(!n).to_le_bytes());
        z.extend_from_slice(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for byte in raw {
        a = (a + u32::from(byte)) % 65521;
        b = (b + a) % 65521;
    }
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::from((w as u32).to_be_bytes());
    ihdr.extend_from_slice(&(h as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    for (kind, data) in [
        (b"IHDR", ihdr.as_slice()),
        (b"IDAT", z.as_slice()),
        (b"IEND", &[][..]),
    ] {
        png.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = png.len();
        png.extend_from_slice(kind);
        png.extend_from_slice(data);
        let mut crc = !0u32;
        for byte in &png[start..] {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = (crc >> 1) ^ (0xedb88320 & (0u32.wrapping_sub(crc & 1)));
            }
        }
        png.extend_from_slice(&(!crc).to_be_bytes());
    }
    png
}
fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        out.push(TABLE[(n >> 18) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if c.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if c.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}
