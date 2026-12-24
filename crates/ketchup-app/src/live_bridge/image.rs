//! CAD-only readback. The GUI framebuffer is never an image source.
use super::*;
use crate::delivery::Deliver;
use crate::{CameraViewState, ProjectedEdge, ProjectedFace, RenderBox, ViewFlag};
use egui::{ColorImage, Rect, Shape};
use ketchup_interaction::{Vec3, projection::CanonicalInteractionProjection};
use ketchup_model::{
    document::{InstancePath, OccurrenceId},
    exact_product::ExactBodyPackage,
    topology::TopologicalElementKind,
};
use std::time::{Duration, Instant};

#[cfg(test)]
#[path = "image_privacy_tests.rs"]
mod privacy_tests;
#[path = "image_target.rs"]
mod target;

const MAX_SOURCE_PIXELS: usize = 16_777_216;

#[derive(Default)]
pub(super) struct ImageState {
    pending: Option<PendingImage>,
    painted: Option<Result<Painted, &'static str>>,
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
    capture: Option<(Painted, target::Readback, bool)>,
    /// A Zoom Fit was still pending when the image was requested, so the
    /// camera the request was issued with is intentionally superseded by the
    /// framed one. Any other camera change still makes the image stale.
    fit_pending_at_request: bool,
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
    fn read(app: &KetchupApp) -> Result<Self, &'static str> {
        Ok(Self {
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
        })
    }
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
    let target = target.ok_or_else(|| {
        failure(
            "invalid_image_framing",
            "The selected parts have nothing drawn in the view: they are hidden or still being evaluated.",
            json!({"selection": selection}),
        )
    })?;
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
    /// Deliberately accepts CAD data, NOT a layer/range from the GUI context.
    /// No menus, chat, viewport readouts, debug plugins or externally supplied
    /// shapes can paint into this private context or its eventual GPU target.
    pub(crate) fn record_live_image_scene(
        &mut self,
        ui: &egui::Ui,
        rect: Rect,
        boxes: &[RenderBox],
        faces: &[ProjectedFace],
        edges: &[ProjectedEdge],
        plan: Option<Arc<crate::InstancedRenderPlan>>,
    ) {
        let Some((mode, framing, detail)) = self
            .live
            .bridge
            .as_ref()
            .and_then(|bridge| bridge.image.pending.as_ref())
            .map(|request| (request.mode, request.framing, request.detail.clone()))
        else {
            return;
        };
        let painted = (|| {
            let screen = ui.ctx().screen_rect();
            let ppp = ui.ctx().pixels_per_point();
            if mode == CaptureMode::VisibleViewport
                && (!ui.is_visible()
                    || !ui.clip_rect().contains_rect(rect)
                    || !screen.contains_rect(rect))
            {
                return Err("hidden_viewport");
            }
            target::dimensions(screen, ppp)?;
            let cad = egui::Context::default();
            cad.set_pixels_per_point(ppp);
            let output = cad.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    let painter =
                        egui::Painter::new(ctx.clone(), egui::LayerId::background(), rect);
                    let palette = self.palette();
                    let (inner, outer) = if self.view.contains(ViewFlag::WhiteBackground) {
                        (egui::Color32::WHITE, egui::Color32::WHITE)
                    } else {
                        (palette.viewport_inner, palette.viewport_outer)
                    };
                    crate::theme::paint_vignette(&painter, rect, inner, outer);
                    self.paint_projected_shadows(&painter, rect, boxes);
                    self.paint_scene_base_layers(&painter, rect, plan.clone());
                    self.paint_projected_faces(&painter, faces);
                    self.paint_projected_edges(&painter, edges);
                    self.paint_viewport_fog(&painter, rect);
                    self.paint_projected_selection(&painter, edges);
                },
            );
            if output.shapes.is_empty() || output.shapes.len() > 100_000 {
                return Err("response_limit");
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
            let state = VisualState::read(self)?;
            let crop = match framing {
                ImageFraming::Viewport => rect.shrink(2.0),
                ImageFraming::Selection => selection_crop(
                    self,
                    rect,
                    &state.selection.clone()?,
                    state.primary.as_ref(),
                    faces,
                    edges,
                )?,
                ImageFraming::DetailSelection => {
                    detail_crop(rect, self, detail.as_ref().ok_or("invalid_image_framing")?)?
                }
            };
            Ok(Painted {
                state,
                rect,
                crop,
                screen,
                ppp,
                pass: ui.ctx().cumulative_pass_nr(),
                shapes,
                callbacks,
                jobs,
                atlas,
            })
        })();
        if let Some(bridge) = self.live.bridge.as_mut() {
            bridge.image.painted = Some(painted);
        }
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
            } = &image;
            if *image_protocol_version != IMAGE_PROTOCOL_VERSION {
                return Err("unsupported_image_protocol");
            }
            if !(MIN_IMAGE_SIDE_PX..=MAX_IMAGE_SIDE_PX).contains(max_side_px) {
                return Err("invalid_image_dimensions");
            }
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
            let initial = VisualState::read(app)?;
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
                CaptureNonce(nonce),
            ))
        })();
        match result {
            Ok((initial, mode, max_side_px, framing, detail, nonce)) => {
                self.image.pending = Some(PendingImage {
                    queued,
                    deadline: Instant::now() + Duration::from_secs(5),
                    initial,
                    mode,
                    max_side_px,
                    framing,
                    detail,
                    nonce,
                    capture: None,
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
            if request.capture.is_none() && request.fit_pending_at_request {
                // A Zoom Fit asked for before the model was laid out or evaluated
                // (typically right after launch) may still be waiting to frame it;
                // photographing the unframed camera would show an empty grid.
                let state = VisualState::read(app)?;
                // Exact results landing mid-capture would also make it stale.
                let settling = app.camera.zoom_fit_pending || state.evaluating;
                if settling && Instant::now() + FIT_WAIT_RESERVE < request.deadline {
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
            if VisualState::read(app)? != painted.state {
                return Err("stale_image");
            }
            if let Some((capture, readback, direct)) = &request.capture {
                if !capture.same(&painted) {
                    return Err("stale_image");
                }
                if let Some(pixels) = readback.take()? {
                    if pixels.nonce != request.nonce
                        || pixels.pass != capture.pass
                        || painted.pass <= capture.pass
                    {
                        return Err("invalid_image_callback");
                    }
                    return thumbnail(
                        capture,
                        &pixels.image,
                        request.mode,
                        request.max_side_px,
                        request.framing,
                        request.detail.as_ref(),
                        *direct,
                    )
                    .map(Some);
                }
                // A discarded pass never executes its GPU callback. Do not attach
                // an old stamp to a later pass; fail closed rather than reuse it.
            } else {
                if painted.state.camera != request.initial.camera
                    || painted.state.selection != request.initial.selection
                    || painted.state.primary != request.initial.primary
                {
                    return Err("stale_image");
                }
                let gpu = match (&app.render.wgpu_device, &app.render.wgpu_queue) {
                    (Some(device), Some(queue)) if request.mode == CaptureMode::Offscreen => {
                        Some((device, queue))
                    }
                    _ => None,
                };
                let direct = gpu.is_some();
                let readback = if let Some((device, queue)) = gpu {
                    target::submit(
                        device,
                        queue,
                        &painted,
                        request.nonce.clone(),
                        request.queued.cancelled.clone(),
                    )?
                } else {
                    target::schedule(
                        ctx,
                        &painted,
                        request.nonce.clone(),
                        request.queued.cancelled.clone(),
                    )?
                };
                request.capture = Some((painted, readback, direct));
            }
            Ok(None)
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
    response.stamp = Some(request.capture.as_ref().map_or_else(
        || app.live_bridge_stamp(),
        |(p, _, _)| p.state.stamp.clone(),
    ));
    if serde_json::to_vec(&response).map_or(true, |v| v.len() > MAX_IMAGE_FRAME_BYTES) {
        response = Response::error(request.queued.id, "response_limit");
    }
    if !request.queued.cancelled.load(Ordering::Acquire) {
        request.queued.reply.deliver(response);
    }
    drop(request.capture);
}
fn thumbnail(
    capture: &Painted,
    image: &ColorImage,
    mode: CaptureMode,
    max_side_px: u32,
    framing: ImageFraming,
    detail: Option<&ResolvedImageDetail>,
    direct: bool,
) -> Result<Value, &'static str> {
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
    let png = png_rgb(w, h, &rgb);
    let camera = &capture.state.camera;
    let framing_occurrence_ids = match framing {
        ImageFraming::Viewport => Vec::new(),
        ImageFraming::Selection => capture.state.selection.clone()?,
        ImageFraming::DetailSelection => detail
            .map(|target| vec![target.request.occurrence_id])
            .ok_or("invalid_image_framing")?,
    };
    let framing_detail = detail.map(|target| {
        json!({"kind":target.kind_name,
            "entity_id":target.request.entity_id,"reference_id":target.reference_id})
    });
    Ok(
        json!({"mime_type":"image/png","encoding":"base64","data":base64(&png),"width":w,"height":h,
        "scope":"cad_viewport","image_protocol_version":IMAGE_PROTOCOL_VERSION,"capture_mode":mode.as_str(),"stamp":capture.state.stamp,"capture_pass":capture.pass,
        "source_size_px":image.size,"crop_px":[x0,y0,sw,sh],"pixels_per_point":ppp,
        "sampling":"nearest_center","thumbnail":framing == ImageFraming::Viewport,"requested_max_side_px":max_side_px,
        "framing":{"mode":framing.as_str(),"occurrence_ids":framing_occurrence_ids,"detail":framing_detail},
        "view":{"projection":format!("{:?}",camera.projection_mode),"yaw":camera.yaw,"pitch":camera.pitch,
            "target_z_mm":camera.target_z,"zoom":camera.zoom,"pan":[camera.pan.x,camera.pan.y],"distance_mm":capture.state.distance},
        "selection":capture.state.selection.as_ref().ok(),
        "render":{"render_correlated":true,"callback_correlated":!direct,
            "viewport_visibility_required":mode == CaptureMode::VisibleViewport,
            "viewport_unoccluded":mode == CaptureMode::VisibleViewport,"geometry_complete":false,
            "source":"isolated_cad_target","gui_overlays_included":false,
            "completeness":"display_only_not_geometry_validation","exact_contents_stamp":capture.state.exact,
            "topology_contents_stamp":capture.state.topology,"exact_evaluation_complete":capture.state.exact_complete,
            "exact_evaluation_pending":capture.state.evaluating,"scene_callbacks":capture.callbacks,
            "paint_shape_count":capture.shapes.len(),"style":format!("{:?}",camera),"theme":capture.state.theme}}),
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
