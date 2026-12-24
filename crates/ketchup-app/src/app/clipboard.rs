//! Platform clipboard: only selected geometry, no document, source paths or commands.
use super::underlay_draw::UnderlayDrawTarget;
use super::underlay_edit::{FindRegions, FollowedChange, UnderlayEditError};
use crate::*;
use ketchup_model::underlay::colors::ObjectColor;
use ketchup_model::underlay::drawn::{AddedObject, DrawnShape, inverse, then};
use ketchup_model::underlay::drawn_style::drawn_style;
use ketchup_model::underlay::edits::UnderlayObjectError;
use ketchup_model::underlay::object_query::ObjectIndex;
use ketchup_model::underlay::objects::ObjectDetail;
use ketchup_model::underlay::paste::{CopiedObjects, plan_underlay_object_paste};
use ketchup_model::underlay::{UnderlayId, UnderlayLayer, UnderlayPlanError, linetypes, weights};
use serde::{Deserialize, Serialize};

pub(super) const MAX_BYTES: usize = 16 * 1024 * 1024;
const PREFIX: &str = "Ketchup selection v1 ";

#[derive(Serialize, Deserialize)]
enum Transfer {
    Drawing(Vec<DrawingItem>),
    Parts(Vec<Part>),
    /// Parts only this document can paste, from its own copy (R1223og-MV-1). It takes
    /// the place of an older transfer on the platform clipboard.
    Local,
    /// A copy that took nothing; in the same way it leaves no older transfer to paste.
    Nothing,
}

#[derive(Serialize, Deserialize)]
struct DrawingItem {
    shape: DrawnShape,
    layer: String,
    style: Option<DrawingStyle>,
}

#[derive(Serialize, Deserialize)]
struct DrawingStyle {
    weight: Option<i16>,
    color: Option<ObjectColor>,
    linetype: Option<linetypes::ObjectLinetype>,
    // Compare the named definition, never infer a name from rendered dashes.
    pattern: Option<Vec<f64>>,
    pattern_unit_mm: Option<f64>,
}

impl DrawingStyle {
    fn is_valid_for(&self, shape: &DrawnShape) -> bool {
        if !self.weight.is_none_or(weights::is_lineweight)
            || !self.color.is_none_or(ObjectColor::is_valid)
        {
            return false;
        }
        let round = matches!(shape, DrawnShape::Arc { .. } | DrawnShape::Circle { .. });
        (round || shape.kind() == "LINE")
            && self.linetype.as_ref().is_none_or(|lt| {
                lt.scale.is_finite()
                    && lt.scale > 0.
                    && lt.name.as_deref().map_or(round, linetypes::is_record_name)
            })
    }
}

#[derive(Serialize, Deserialize)]
struct Part {
    name: String,
    outline: Vec<[f64; 2]>,
    height: f64,
    matrix: [f64; 16],
    color: Option<[u8; 3]>,
}

enum Payload {
    Drawing(Vec<DrawingItem>, UnderlayDrawTarget),
    Parts(Vec<Part>),
}

pub(crate) struct Placement {
    revision: u64,
    data: Payload,
    anchor: Vec3,
    edges: Vec<[Vec3; 2]>,
}

fn transfer_step<T, E: std::fmt::Display>(step: &str, result: Result<T, E>) -> Option<T> {
    match result {
        Ok(value) => Some(value),
        Err(error) => {
            ketchup_rejection::log!("Clipboard {step} failed: {error}");
            None
        }
    }
}

impl Transfer {
    fn encode(&self) -> Option<String> {
        let text = format!(
            "{PREFIX}{:016x} {}",
            transfer_step("nonce", getrandom::u64())?,
            transfer_step("encoding", serde_json::to_string(self))?
        );
        (text.len() <= MAX_BYTES).then_some(text)
    }

    fn preview(&self) -> Option<(Vec3, Vec<[Vec3; 2]>)> {
        let mut edges = Vec::new();
        match self {
            Self::Local | Self::Nothing => return None,
            Self::Drawing(shapes) => {
                for DrawingItem {
                    shape,
                    layer,
                    style,
                } in shapes
                {
                    if !shape.is_valid()
                        || !linetypes::is_record_name(layer)
                        || style.as_ref().is_some_and(|s| !s.is_valid_for(shape))
                        || edges.len() > limits::CLIPBOARD_EDGES
                    {
                        return None;
                    }
                    let mut line = |points: &[[f64; 2]], closed: bool| {
                        let world = |p: [f64; 2]| Vec3::new(p[0], p[1], 0.);
                        for pair in points.windows(2) {
                            edges.push([world(pair[0]), world(pair[1])]);
                        }
                        if closed && points.len() > 2 {
                            edges.push([world(points[points.len() - 1]), world(points[0])]);
                        }
                    };
                    match shape {
                        DrawnShape::Polyline { points_mm, closed } => line(points_mm, *closed),
                        DrawnShape::Arc {
                            center_mm,
                            radius_mm,
                            start_deg,
                            end_deg,
                        } => {
                            style.as_ref()?;
                            let at = |deg: f64| {
                                let (s, c) = deg.to_radians().sin_cos();
                                [center_mm[0] + radius_mm * c, center_mm[1] + radius_mm * s]
                            };
                            line(
                                &profile_arc_polyline(
                                    at(*start_deg),
                                    at(*end_deg),
                                    *center_mm,
                                    false,
                                    64,
                                ),
                                false,
                            );
                        }
                        DrawnShape::Hatch { rings_mm } => {
                            for ring in rings_mm {
                                line(ring, true);
                            }
                        }
                        DrawnShape::Text {
                            anchor_mm: [x, y],
                            height_mm,
                            rotation_deg,
                            text,
                        } => {
                            let (s, c) = rotation_deg.to_radians().sin_cos();
                            let chars =
                                transfer_step("text length", u32::try_from(text.chars().count()))?;
                            let w = height_mm * f64::from(chars) * 0.6;
                            line(
                                &[
                                    [*x, *y],
                                    [x + c * w, y + s * w],
                                    [x + c * w - s * height_mm, y + s * w + c * height_mm],
                                    [x - s * height_mm, y + c * height_mm],
                                ],
                                true,
                            );
                        }
                        DrawnShape::Circle {
                            center_mm: [x, y],
                            radius_mm,
                        } => {
                            style.as_ref()?;
                            // Start at +X, the same placement anchor as a DXF circle.
                            let mut points = [[0.; 2]; 64];
                            for (i, point) in (0_u32..).zip(&mut points) {
                                let (s, c) = (std::f64::consts::TAU * f64::from(i) / 64.).sin_cos();
                                *point = [x + radius_mm * c, y + radius_mm * s];
                            }
                            line(&points, true);
                        }
                    }
                }
            }
            Self::Parts(parts) => {
                if parts.len() > limits::CLIPBOARD_PARTS {
                    return None;
                }
                for part in parts {
                    let transform =
                        transfer_step("part transform", Transform::from_matrix(part.matrix))?;
                    if part.name.trim().is_empty()
                        || part.name.len() > limits::CLIPBOARD_NAME_BYTES
                        || part.outline.len() < 3
                        || part.outline.len() > limits::CLIPBOARD_OUTLINE_POINTS
                        || !(0.0..=1e9).contains(&part.height)
                        || part.height == 0.
                    {
                        return None;
                    }
                    let corner =
                        |p: [f64; 2], z| transform_model_point(transform, Vec3::new(p[0], p[1], z));
                    for (i, p) in part.outline.iter().enumerate() {
                        let q = part.outline[(i + 1) % part.outline.len()];
                        for z in [0., part.height] {
                            edges.push([corner(*p, z), corner(q, z)]);
                        }
                        edges.push([corner(*p, 0.), corner(*p, part.height)]);
                    }
                }
            }
        }
        if edges.len() > limits::CLIPBOARD_EDGES
            || edges
                .iter()
                .flatten()
                .any(|p| ![p.x, p.y, p.z].iter().all(|n| n.abs() <= 1e10))
        {
            return None;
        }
        Some((edges.first()?[0], edges))
    }
}

impl KetchupApp {
    /// The parts Copy, Cut and Duplicate take. Whole groups are refused here, in one place,
    /// until those commands can make a group of the copies.
    pub(crate) fn copy_source_plan(&self) -> Option<CopySourcePlan> {
        if !self.selection.groups.is_empty() {
            return None;
        }
        let occurrence_ids = self.selected_occurrence_ids();
        let occurrence_count = occurrence_ids.len();
        let snapshot = self.document.current();
        (occurrence_count > 0
            && occurrence_ids.iter().all(|id| {
                snapshot.occurrence(*id).is_some_and(|occurrence| {
                    snapshot.definition(occurrence.definition_id()).is_some()
                        && self.occurrence_in_active_context(&InstancePath::root(*id))
                })
            }))
        .then_some(CopySourcePlan {
            occurrence_ids,
            occurrence_count,
        })
    }

    pub(crate) fn apply_copy_source_plan(&mut self, plan: CopySourcePlan) -> bool {
        if plan.occurrence_count != plan.occurrence_ids.len()
            || self.copy_source_plan().as_ref() != Some(&plan)
        {
            return false;
        }
        self.clipboard.drawing = None;
        self.clipboard.occurrences = plan.occurrence_ids.into_iter().collect();
        self.clipboard.cut_occurrences.clear();
        self.digest = self.catalog.format(
            "digest-copied-to-clipboard",
            &BTreeMap::from([("count", plan.occurrence_count.to_string())]),
        );
        true
    }

    pub(crate) fn copy_selection_to_clipboard(&mut self) -> bool {
        if let Some((id, objects)) = self.picked_underlay_objects() {
            return self.copy_drawing_objects(id, objects);
        }
        let Some(plan) = self.copy_source_plan() else {
            return false;
        };
        let Some(text) = self.parts_transfer(&plan.occurrence_ids) else {
            return false;
        };
        self.clipboard.text = text;
        self.clipboard.local_revision = Some(self.document.current().revision_id());
        self.apply_copy_source_plan(plan)
    }

    pub(crate) fn cut_source_plan(&self) -> Option<CutSourcePlan> {
        if !self.component_is_closed() {
            return None;
        }
        let CopySourcePlan {
            occurrence_ids,
            occurrence_count,
        } = self.copy_source_plan()?;
        let DeleteSelectionSourcePlan { commands, .. } = self.delete_selection_source_plan()?;
        // The clipboard carries parts, not the joints that hold them (MD-62).
        if self.held_by_joints(&occurrence_ids) {
            return None;
        }
        let deleted_ids = commands
            .iter()
            .map(|command| match command {
                CanonicalCommand::DeleteOccurrence { id } => Some(*id),
                _ => None,
            })
            .collect::<Option<BTreeSet<_>>>()?;
        if occurrence_count != commands.len() || deleted_ids != occurrence_ids {
            return None;
        }
        let snapshot = self.document.current();
        let clipboard = occurrence_ids
            .iter()
            .copied()
            .map(|source_occurrence_id| {
                let occurrence = snapshot.occurrence(source_occurrence_id)?;
                Some(CutClipboardOccurrence {
                    color: occurrence.color(),
                    source_occurrence_id,
                    definition_id: occurrence.definition_id(),
                    transform: occurrence.transform(),
                    parent: occurrence.parent(),
                    tags: occurrence.tags().clone(),
                    visible: occurrence.visible(),
                })
            })
            .collect::<Option<Vec<_>>>()?;
        Some(CutSourcePlan {
            source_revision: snapshot.revision_id(),
            occurrence_ids,
            occurrence_count,
            clipboard,
            commands,
        })
    }

    pub(crate) fn apply_cut_source_plan(&mut self, plan: CutSourcePlan) -> bool {
        if plan.source_revision != self.document.current().revision_id()
            || plan.occurrence_count != plan.occurrence_ids.len()
            || plan.clipboard.len() != plan.occurrence_count
            || self.cut_source_plan().as_ref() != Some(&plan)
        {
            return false;
        }
        let CutSourcePlan {
            occurrence_ids,
            occurrence_count,
            clipboard,
            commands,
            ..
        } = plan;
        let Some(text) = self.parts_transfer(&occurrence_ids) else {
            // With no transfer to name them, Ctrl+V could not bring the parts back.
            self.digest = self.catalog.text("digest-clipboard-unsupported");
            return false;
        };
        if self
            .apply_batch_with_work_recovery(&CommandBatch::new(commands))
            .is_err()
        {
            return false;
        }
        self.clipboard.text = text;
        self.clipboard.local_revision = Some(self.document.current().revision_id());
        self.clipboard.drawing = None;
        self.clipboard.occurrences = occurrence_ids.into_iter().collect();
        self.clipboard.cut_occurrences = clipboard;
        self.selection.clear();
        self.tool_preview.close::<EphemeralBoxPreview>();
        self.status_key = "status-object-deleted";
        self.digest = self.catalog.format(
            "digest-cut-to-clipboard",
            &BTreeMap::from([("count", occurrence_count.to_string())]),
        );
        true
    }

    pub(super) fn drawing_transfer(&self, id: UnderlayId, ids: &[u32]) -> Option<String> {
        let snapshot = self.document.current();
        let u = snapshot.underlay(id)?;
        u.plan_height()?;
        let lines = self.cached_underlay_lines(u)?;
        let index = ObjectIndex::with_tree(&lines, self.cached_object_tree(u, &lines));
        let mut shapes = Vec::new();
        let mut pending = ids.iter().rev().copied().collect::<Vec<_>>();
        let mut seen = BTreeSet::new();
        while let Some(id) = pending.pop() {
            if !seen.insert(id) {
                continue;
            }
            let object = index.object(id)?;
            pending.extend(index.children(id).iter().rev().copied());
            let edited = u.edits.linetyped_objects.get(&id);
            let mut linetype = edited.cloned();
            if matches!(object.kind.name(), "LINE" | "ARC" | "CIRCLE")
                && edited.is_none_or(|lt| lt.name.is_none())
            {
                let original = object
                    .added_by
                    .and_then(|n| {
                        u.edits
                            .added
                            .get(transfer_step("object index", usize::try_from(n))?)
                    })
                    .and_then(AddedObject::copy_of)
                    .unwrap_or(id);
                linetype = lines.read_linetype(original).cloned().or_else(|| {
                    (lines.objects().read_by_layer(original)
                        & ketchup_model::underlay::by_layer::LINETYPE
                        != 0)
                        .then(|| linetypes::ObjectLinetype {
                            name: Some(linetypes::BY_LAYER.to_owned()),
                            scale: 1.0,
                        })
                });
                if let (Some(lt), Some(multiplier)) = (&mut linetype, edited) {
                    lt.scale *= multiplier.scale;
                }
            }
            let pattern = linetype
                .as_ref()
                .and_then(|lt| lt.name.as_deref())
                .and_then(|name| {
                    if edited.is_some_and(|lt| lt.name.is_some()) {
                        u.edits.linetypes.get(name)
                    } else {
                        lines.read_linetype_definition(name)
                    }
                })
                .map(|lt| lt.pattern.clone());
            let pattern_unit_mm = pattern.as_ref().map(|_| lines.pattern_unit_mm());
            // Keep native curves; the polyline is only their display tessellation.
            let original = |id| lines.read_arc(id).or_else(|| lines.read_circle(id));
            let added = object.added_by.and_then(|n| {
                u.edits
                    .added
                    .get(transfer_step("object index", usize::try_from(n))?)
            });
            let curve = match added {
                Some(AddedObject::Drawn {
                    shape: shape @ (DrawnShape::Arc { .. } | DrawnShape::Circle { .. }),
                    ..
                }) => Some(shape.clone()),
                Some(AddedObject::Copy { of, map }) if object.parent.is_none() => {
                    original(*of).map(|shape| shape.transformed(map))
                }
                None => original(id).map(|shape| match u.edits.moved_objects.get(&id) {
                    Some(map) => shape.transformed(map),
                    None => shape,
                }),
                _ => None,
            };
            if let Some(shape) = curve {
                let drawn = match added {
                    None | Some(AddedObject::Copy { .. }) => {
                        drawn_style(&lines, &u.edits, &index, id, std::iter::empty())
                    }
                    _ => None,
                };
                shapes.push(DrawingItem {
                    shape: shape.transformed(&u.plane_map()),
                    layer: lines.objects().layer_name(object).to_owned(),
                    style: Some(DrawingStyle {
                        weight: u.edits.weighted_objects.get(&id).copied().or_else(|| {
                            drawn
                                .as_ref()
                                .map(|s| s.weight)
                                .filter(|&w| weights::is_lineweight(w))
                        }),
                        color: u
                            .edits
                            .colored_objects
                            .get(&id)
                            .copied()
                            .or_else(|| drawn.as_ref().map(|s| s.color)),
                        linetype,
                        pattern,
                        pattern_unit_mm,
                    }),
                });
                continue;
            }
            // An object that draws nothing of its own (a point) has nothing to carry.
            let mut add = |shape: DrawnShape| {
                let style = if object.kind.name() == "LINE" && shape.kind() == "LINE" {
                    let drawn = drawn_style(&lines, &u.edits, &index, id, std::iter::empty());
                    Some(DrawingStyle {
                        weight: u
                            .edits
                            .weighted_objects
                            .get(&id)
                            .copied()
                            .or_else(|| drawn.as_ref().map(|s| s.weight))
                            .filter(|&w| weights::is_lineweight(w) && w != weights::BY_LAYER),
                        color: u
                            .edits
                            .colored_objects
                            .get(&id)
                            .copied()
                            .or_else(|| drawn.as_ref().map(|s| s.color))
                            .filter(|&c| c != ObjectColor::ByLayer),
                        linetype: linetype.clone(),
                        pattern: pattern.clone(),
                        pattern_unit_mm,
                    })
                } else {
                    None
                };
                shapes.push(DrawingItem {
                    shape: shape.transformed(&u.plane_map()),
                    layer: lines.objects().layer_name(object).to_owned(),
                    style,
                })
            };
            if let ObjectDetail::Hatch {
                solid: true, rings, ..
            } = &object.detail
            {
                add(DrawnShape::Hatch {
                    rings_mm: rings.clone(),
                });
            } else {
                for points in index.own_polylines(id) {
                    let closed = points.len() > 3 && points.first() == points.last();
                    add(DrawnShape::Polyline {
                        points_mm: points[..points.len() - usize::from(closed)].to_vec(),
                        closed,
                    });
                }
                // What it paints besides: a SOLID, the arrow of a dimension.
                for fill in index.own_fills(id) {
                    add(DrawnShape::Hatch {
                        rings_mm: fill.rings().map(<[_]>::to_vec).collect(),
                    });
                }
            }
            for t in index.own_texts(id) {
                add(DrawnShape::Text {
                    anchor_mm: t.anchor_mm,
                    height_mm: t.height_mm,
                    rotation_deg: t.rotation_rad.to_degrees(),
                    text: t.text.clone(),
                });
            }
        }
        let data = Transfer::Drawing(shapes);
        data.preview()?;
        data.encode()
    }

    /// What the platform clipboard gets for the parts `ids`: their geometry, or for parts
    /// it cannot carry (holes, curves, imports, …) the mark that this document has them.
    fn parts_transfer(&self, ids: &BTreeSet<OccurrenceId>) -> Option<String> {
        self.portable_parts(ids)
            .or_else(|| Transfer::Local.encode())
    }

    /// Writes a copy or cut not yet written to the platform clipboard; one that took
    /// nothing replaces what was there as well, never by a sentence of the window.
    pub(super) fn announce_clipboard(&mut self, context: &egui::Context) {
        if !std::mem::take(&mut self.clipboard.announce) {
            return;
        }
        let text = if self.clipboard.text.is_empty() {
            Transfer::Nothing.encode()
        } else {
            Some(self.clipboard.text.clone())
        };
        if let Some(text) = text {
            context.copy_text(text);
        }
    }

    fn portable_parts(&self, ids: &BTreeSet<OccurrenceId>) -> Option<String> {
        let snapshot = self.document.current();
        let mut parts = Vec::new();
        for &id in ids {
            let occ = snapshot.occurrence(id)?;
            let def = snapshot.definition(occ.definition_id())?;
            let [profile, extrusion] = def.feature_ids() else {
                return None;
            };
            if snapshot.feature_is_suppressed(*profile)
                || snapshot.feature_is_suppressed(*extrusion)
            {
                return None;
            }
            let outline = snapshot.feature(*profile)?.kind().polygon_points()?;
            let FeatureKind::Pad(PadSpec {
                profile: PadProfile::Feature(source),
                direction: FeatureDirection::AlongNormal,
                extent: FeatureExtent::Blind(height),
                operation: PadOperation::NewBody,
            }) = snapshot.feature(*extrusion)?.kind()
            else {
                return None;
            };
            if source != profile {
                return None;
            }
            parts.push(Part {
                name: def.name().to_owned(),
                outline,
                height: height.millimetres(),
                matrix: *snapshot.world_transform_for_occurrence(id)?.matrix(),
                color: occ.color(),
            });
        }
        let data = Transfer::Parts(parts);
        data.preview()?;
        data.encode()
    }

    pub(super) fn handle_pending_paste(&mut self, id: AppCommand) -> bool {
        if id == AppCommand::Undo && self.clipboard.pending.take().is_some() {
            self.digest.clear();
            return true;
        }
        if !matches!(
            id,
            AppCommand::ZoomIn | AppCommand::ZoomOut | AppCommand::ZoomFit | AppCommand::View(_)
        ) {
            self.clipboard.pending = None;
        }
        false
    }

    pub(super) fn receive_clipboard(&mut self, text: &str) {
        self.clipboard.pending = None;
        let own = text == self.clipboard.text;
        if !own {
            self.clipboard = Default::default();
        }
        let Some((_, json)) = text
            .strip_prefix(PREFIX)
            .and_then(|s| s.split_once(' '))
            .filter(|(nonce, _)| {
                nonce.len() == size_of::<u64>() * 2 && nonce.bytes().all(|b| b.is_ascii_hexdigit())
            })
        else {
            self.digest = self.catalog.text("digest-clipboard-holds-other-content");
            return;
        };
        let data = match serde_json::from_str(json) {
            Ok(Transfer::Local) if own => return self.paste_local_copy(),
            Ok(Transfer::Local) => {
                self.digest = self.catalog.text("digest-clipboard-other-document");
                return;
            }
            Ok(Transfer::Nothing) => {
                self.digest = self.command_unavailable_reason(AppCommand::Paste);
                return;
            }
            Ok(data) => Some(data),
            Err(error) => {
                // The raw error can include private clipboard contents.
                ketchup_rejection::log!(
                    "Clipboard JSON {:?} at {}:{}",
                    error.classify(),
                    error.line(),
                    error.column()
                );
                None
            }
        };
        let Some(placement) = data.and_then(|data| self.clipboard_placement(data)) else {
            self.digest = self.catalog.text("digest-clipboard-unsupported");
            return;
        };
        self.dispatch_command(AppCommand::Select);
        self.clipboard.pending = Some(placement);
        self.digest = self.catalog.text("digest-drawing-paste-place");
    }

    /// Pastes this document's own copy as Edit > Paste does.
    fn paste_local_copy(&mut self) {
        if self.command_enabled(AppCommand::Paste) {
            self.dispatch_command(AppCommand::Paste);
        } else {
            self.digest = self.command_unavailable_reason(AppCommand::Paste);
        }
    }

    fn clipboard_placement(&self, data: Transfer) -> Option<Placement> {
        if !self.component_is_closed() || self.ephemeral_edit_active() {
            return None;
        }
        let (anchor, edges) = data.preview()?;
        let data = match data {
            Transfer::Drawing(items) => {
                let underlay = self.drawing_to_draw_into()?;
                self.document.current().underlay(underlay)?.plan_height()?;
                let layer = self.underlay_draw_layer(underlay)?;
                Payload::Drawing(items, UnderlayDrawTarget { underlay, layer })
            }
            Transfer::Parts(parts) => Payload::Parts(parts),
            Transfer::Local | Transfer::Nothing => return None,
        };
        Some(Placement {
            revision: self.document.current().revision_id(),
            data,
            anchor,
            edges,
        })
    }

    fn placement_delta(&self, response: &egui::Response) -> Option<Vec3> {
        let pending = self.clipboard.pending.as_ref()?;
        if pending.revision != self.document.current().revision_id() {
            return None;
        }
        let pos = response.hover_pos()?;
        let point = if let Payload::Drawing(_, target) = &pending.data {
            let z = self
                .document
                .current()
                .underlay(target.underlay)?
                .plan_height()?;
            let frame = WorkplaneFrame::principal(PrincipalPlane::Xy).offset(z);
            self.scene_snap_at_screen(pos, response.rect, 8., Some(frame))
                .map(|hit| hit.position_mm)
                .or_else(|| self.screen_to_plane(pos, response.rect, z))?
        } else {
            self.measurement_point_at_screen(pos, response.rect, 0.)?
        };
        Some(point - pending.anchor)
    }

    pub(super) fn paint_clipboard(&self, response: &egui::Response, painter: &egui::Painter) {
        let Some(pending) = &self.clipboard.pending else {
            return;
        };
        let Some(delta) = self.placement_delta(response) else {
            return;
        };
        let stroke = Stroke::new(1.7_f32, self.palette().accent);
        for edge in &pending.edges {
            painter.line_segment(
                edge.map(|point| self.project(point + delta, response.rect)),
                stroke,
            );
        }
    }

    pub(super) fn place_clipboard(&mut self, response: &egui::Response) {
        let delta = self.placement_delta(response);
        let Some(pending) = self.clipboard.pending.take() else {
            return;
        };
        let Some(delta) = delta else {
            self.digest = self.catalog.text("error-preview-stale");
            return;
        };
        match pending.data {
            Payload::Drawing(shapes, target) => {
                let copied = (self.clipboard.drawing.as_ref()).filter(|copied| {
                    (self.document.current().underlay(target.underlay))
                        .is_some_and(|underlay| copied.are_of(underlay))
                });
                if let Some(copied) = copied {
                    let copied = copied.clone();
                    self.paste_copied_objects(target.underlay, copied, [delta.x, delta.y]);
                    return;
                }
                let Some(mut map) = self
                    .document
                    .current()
                    .underlay(target.underlay)
                    .and_then(|u| inverse(&u.plane_map()))
                else {
                    self.digest = self.catalog.text("digest-clipboard-unsupported");
                    return;
                };
                for row in &mut map {
                    row[2] += row[0] * delta.x + row[1] * delta.y;
                }
                let mut items = shapes;
                for item in &mut items {
                    item.shape = item.shape.transformed(&map);
                }
                self.paste_styled_drawing(target, items);
            }
            Payload::Parts(parts) => {
                if self.place_parts(parts, delta).is_none() {
                    self.digest = self.catalog.text("digest-clipboard-unsupported");
                }
            }
        }
    }

    /// Pastes `copied` into `underlay`, the drawing they were copied from, moved by `by` in
    /// the document from where they were then, one Undo step. What is picked stays picked.
    fn paste_copied_objects(&mut self, underlay: UnderlayId, copied: CopiedObjects, by: [f64; 2]) {
        let result = self.plan_copied_paste(underlay, &copied, by);
        match result {
            Err(UnderlayEditError::FindingRegions(batch)) => {
                self.await_followed_regions(batch, move |app| {
                    app.paste_copied_objects(underlay, copied, by);
                })
            }
            Err(UnderlayEditError::Plan(UnderlayObjectError::LinetypeDefinedOtherwise(name))) => {
                self.digest = self.catalog.format(
                    "digest-clipboard-linetype-otherwise",
                    &BTreeMap::from([("name", name)]),
                );
            }
            Err(error) => self.refuse_underlay_edit(error.to_string()),
            Ok(changes) => {
                self.status_key = "status-object-copied";
                self.digest = self.catalog.format(
                    "digest-underlay-objects-copied",
                    &BTreeMap::from([("count", copied.objects.len().to_string())]),
                ) + &self.followed_note(&changes);
            }
        }
    }

    fn plan_copied_paste(
        &mut self,
        underlay: UnderlayId,
        copied: &CopiedObjects,
        [x, y]: [f64; 2],
    ) -> Result<Vec<FollowedChange>, UnderlayEditError> {
        let snapshot = self.document.current();
        let found = snapshot.underlay(underlay).ok_or(UnderlayEditError::Plan(
            UnderlayObjectError::Plan(UnderlayPlanError::NotFound(underlay)),
        ))?;
        let read = self
            .cached_decoded_underlay_lines(found)
            .ok_or(UnderlayEditError::NoLines)?;
        let back = inverse(&found.plane_map())
            .ok_or(UnderlayEditError::Plan(UnderlayObjectError::InvalidMap))?;
        // Into the document where it was, moved, and back into the lines as they lie now.
        let moved = then(
            &copied.underlay.plane_map(),
            &[[1.0, 0.0, x], [0.0, 1.0, y]],
        );
        let map = then(&moved, &back);
        self.edit_underlay_drawing(underlay, FindRegions::OffUiThread, |snapshot, lines| {
            plan_underlay_object_paste(snapshot, underlay, &read, lines, copied, &map)
        })
    }

    fn paste_styled_drawing(&mut self, target: UnderlayDrawTarget, items: Vec<DrawingItem>) {
        let mut next_tag = self.next_tag_id();
        let result = self.edit_underlay_drawing(
            target.underlay,
            FindRegions::OffUiThread,
            |snapshot, lines| {
                let mut u = snapshot
                    .underlay(target.underlay)
                    .ok_or(UnderlayObjectError::NoObjects)?
                    .clone();
                let mut layers: BTreeSet<_> = u.layers.iter().map(|l| l.name.clone()).collect();
                let mut commands = Vec::new();
                for (i, item) in items.iter().enumerate() {
                    if !item.shape.is_valid() {
                        return Err(UnderlayObjectError::InvalidShape(i));
                    }
                    let layer = &item.layer;
                    if layers.insert(layer.clone()) {
                        let tag = next_tag.ok_or(UnderlayObjectError::Plan(
                            UnderlayPlanError::IdSpaceExhausted,
                        ))?;
                        next_tag = tag.0.checked_add(1).map(TagId);
                        commands.push(CanonicalCommand::CreateTag {
                            id: tag,
                            name: format!("{} · {layer}", u.name),
                            visible: true,
                        });
                        u.layers.push(UnderlayLayer {
                            name: layer.clone(),
                            tag,
                        });
                    }
                    let id = u32::try_from(lines.objects().objects.len() + i).map_err(
                        |_out_of_range: std::num::TryFromIntError| {
                            UnderlayObjectError::InvalidShape(i)
                        },
                    )?;
                    u.edits.added.push(AddedObject::Drawn {
                        layer: layer.clone(),
                        shape: item.shape.clone(),
                    });
                    if let Some(style) = &item.style {
                        if let Some(weight) = style.weight {
                            u.edits.weighted_objects.insert(id, weight);
                        }
                        if let Some(color) = style.color {
                            u.edits.colored_objects.insert(id, color);
                        }
                        if let Some(lt) = &style.linetype {
                            if let Some(name) = &lt.name
                                && name != linetypes::CONTINUOUS
                                && name != linetypes::BY_LAYER
                            {
                                let imported = lines.read_linetype_definition(name);
                                let known =
                                    u.edits.linetypes.get(name).or(imported).ok_or_else(|| {
                                        UnderlayObjectError::InvalidLinetype(name.clone())
                                    })?;
                                if style.pattern.as_ref() != Some(&known.pattern)
                                    || style.pattern_unit_mm != Some(lines.pattern_unit_mm())
                                    || imported.is_some_and(|file| file.pattern != known.pattern)
                                    || !known.pattern.iter().all(|length| {
                                        (length * lt.scale * lines.pattern_unit_mm()).is_finite()
                                    })
                                {
                                    return Err(UnderlayObjectError::InvalidLinetype(name.clone()));
                                }
                                // A validated edit needs the destination's own record, never clipboard data.
                                if let Some(file) = imported {
                                    u.edits
                                        .linetypes
                                        .entry(name.clone())
                                        .or_insert_with(|| file.clone());
                                }
                            }
                            u.edits.linetyped_objects.insert(id, lt.clone());
                        }
                    }
                }
                commands.push(CanonicalCommand::upsert_underlay(u));
                Ok(CommandBatch::new(commands))
            },
        );
        match result {
            Err(UnderlayEditError::FindingRegions(batch)) => self
                .await_followed_regions(batch, move |app| app.paste_styled_drawing(target, items)),
            Err(UnderlayEditError::Plan(UnderlayObjectError::InvalidLinetype(name))) => {
                self.digest = self.catalog.format(
                    "digest-clipboard-linetype",
                    &BTreeMap::from([("name", name)]),
                );
            }
            Err(error) => {
                self.digest = self.catalog.format(
                    "digest-underlay-edit-failed",
                    &BTreeMap::from([("reason", error.to_string())]),
                )
            }
            Ok(changes) => {
                self.digest = self.catalog.format(
                    "digest-pasted-from-clipboard",
                    &BTreeMap::from([("count", items.len().to_string())]),
                ) + &self.followed_note(&changes)
            }
        }
    }

    fn place_parts(&mut self, parts: Vec<Part>, delta: Vec3) -> Option<()> {
        let snapshot = self.document.current();
        if self.clipboard.local_revision == Some(snapshot.revision_id())
            && self.clipboard.occurrences.len() == parts.len()
            && self.clipboard.occurrences.iter().all(|id| {
                snapshot
                    .occurrence(*id)
                    .is_some_and(|o| o.parent().is_none())
            })
        {
            if self.paste_local_at(delta) {
                self.clipboard.local_revision = Some(self.document.current().revision_id());
                return Some(());
            }
            return None;
        }
        let mut def = snapshot.definitions().map(|d| d.id().0).max().unwrap_or(0);
        let mut feature = snapshot.features().map(|f| f.id().0).max().unwrap_or(0);
        let mut occ = snapshot.occurrences().map(|o| o.id().0).max().unwrap_or(0);
        let mut commands = Vec::new();
        let mut selection = BTreeSet::new();
        for part in parts {
            def = def.checked_add(1)?;
            feature = feature.checked_add(2)?;
            occ = occ.checked_add(1)?;
            let definition_id = DefinitionId(def);
            let id = OccurrenceId(occ);
            let profile = FeatureId(feature - 1);
            let original = transfer_step("part transform", Transform::from_matrix(part.matrix))?;
            let world = transfer_step("placement", translated_transform(original, delta))?;
            let (parent, transform) = self.placed_in_open_group(world)?;
            let height = transfer_step(
                "height",
                Dimension::new(format_height(part.height), part.height),
            )?;
            commands.push(CanonicalCommand::CreateDefinition {
                id: definition_id,
                name: part.name.clone(),
            });
            commands.push(CanonicalCommand::CreateFeature {
                id: profile,
                definition_id,
                name: self.catalog.text("model-default-profile"),
                kind: FeatureKind::polygon(&part.outline),
            });
            commands.push(CanonicalCommand::CreateFeature {
                id: FeatureId(feature),
                definition_id,
                name: self.catalog.text("model-default-extrusion"),
                kind: FeatureKind::extrusion(profile, height),
            });
            commands.push(CanonicalCommand::CreateOccurrence {
                id,
                definition_id,
                name: part.name,
                transform,
                parent,
                tags: Default::default(),
                visible: true,
            });
            if part.color.is_some() {
                commands.push(CanonicalCommand::SetOccurrenceColor {
                    id,
                    color: part.color,
                });
            }
            selection.insert(InstancePath::root(id));
        }
        transfer_step(
            "commit",
            self.apply_batch_with_work_recovery(&CommandBatch::new(commands)),
        )?;
        self.selection.clear();
        self.selection.occurrences = selection;
        self.digest = self.catalog.format(
            "digest-pasted-from-clipboard",
            &BTreeMap::from([("count", self.selection.occurrences.len().to_string())]),
        );
        Some(())
    }
}
