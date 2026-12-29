//! Platform clipboard: only selected geometry, no document, source paths or commands.
use super::selection::delete_commands;
use super::underlay_draw::UnderlayDrawTarget;
use super::underlay_edit::{FindRegions, UnderlayEditError};
use super::underlay_loose_dimensions::DrawingEdited;
use crate::*;
use ketchup_application::copies::{CopyRoots, CopySource, FreeNames, NewIds};
use ketchup_model::document::PartHolder;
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
    /// The name of the shape, when the part has another.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    shape: Option<String>,
    outline: Vec<[f64; 2]>,
    height: f64,
    matrix: [f64; 16],
    color: Option<[u8; 3]>,
    /// The copied groups the part lies in, the outermost first. A copy of an older version
    /// has neither these nor `hidden`, and an older version pastes the parts without them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    groups: Vec<PartGroup>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    hidden: bool,
}

#[derive(Serialize, Deserialize)]
struct PartGroup {
    /// The same number for parts of the same group. Never an ID of the document.
    key: usize,
    name: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    logical: bool,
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
        // Drawn by no preview, but pasted with the rest and held to the same limits.
        let mut hidden_edges = Vec::new();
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
                let all_hidden = parts.iter().all(|part| part.hidden);
                let named = |name: &str| {
                    !name.trim().is_empty() && name.len() <= limits::CLIPBOARD_NAME_BYTES
                };
                for part in parts {
                    let transform =
                        transfer_step("part transform", Transform::from_matrix(part.matrix))?;
                    if !named(&part.name)
                        || !part.shape.as_deref().is_none_or(named)
                        || part.groups.len() > limits::CLIPBOARD_GROUP_DEPTH
                        || !part.groups.iter().all(|group| named(&group.name))
                        || part.outline.len() < 3
                        || part.outline.len() > limits::CLIPBOARD_OUTLINE_POINTS
                        || !(0.0..=1e9).contains(&part.height)
                        || part.height == 0.
                    {
                        return None;
                    }
                    let edges = if part.hidden && !all_hidden {
                        &mut hidden_edges
                    } else {
                        &mut edges
                    };
                    let corner =
                        |p: [f64; 2], z| transform_model_point(transform, Vec3::new(p[0], p[1], z));
                    for (i, p) in part.outline.iter().enumerate() {
                        let q = part.outline[(i + 1) % part.outline.len()];
                        for z in [0., part.height] {
                            edges.push([corner(*p, z), corner(q, z)]);
                        }
                        edges.push([corner(*p, 0.), corner(*p, part.height)]);
                    }
                    if edges.len() > limits::CLIPBOARD_EDGES {
                        return None;
                    }
                }
            }
        }
        if edges.len() + hidden_edges.len() > limits::CLIPBOARD_EDGES
            || (edges.iter().chain(&hidden_edges))
                .flatten()
                .any(|p| ![p.x, p.y, p.z].iter().all(|n| n.abs() <= 1e10))
        {
            return None;
        }
        Some((edges.first()?[0], edges))
    }
}

impl KetchupApp {
    pub(crate) fn copy_selection_to_clipboard(&mut self) -> bool {
        if let Some((id, objects)) = self.picked_underlay_objects() {
            return self.copy_drawing_objects(id, objects);
        }
        let copied = self
            .selected_copy_source()
            .and_then(|source| Ok((self.parts_transfer(&source)?, source)));
        let Some((text, source)) = self.refused(copied) else {
            return false;
        };
        self.clipboard.told = self.told_parts(&source);
        self.digest = self.catalog.format(
            "digest-copied-to-clipboard",
            &BTreeMap::from([("count", source.part_count().to_string())]),
        );
        self.clipboard.text = text;
        self.clipboard.drawing = None;
        self.clipboard.local = Some(source);
        true
    }

    /// What Cut takes. Groups go with everything in them, hidden parts too: the clipboard
    /// brings them back. A part that something else names stays, for the clipboard carries
    /// parts and not the joints that hold them (MD-62).
    pub(crate) fn cut_source(&self) -> Result<CopySource, Rejection> {
        let source = self.selected_copy_source()?;
        let refusal = self.cut_held_by(&source, |holder| {
            matches!(
                holder,
                PartHolder::Collection(_)
                    | PartHolder::AssemblyMate(_)
                    | PartHolder::AssemblyJoint(_)
                    | PartHolder::PinJoint(_)
            )
        });
        refusal.map_or(Ok(source), Err)
    }

    /// Why the parts of `source` stay: the first of the things that `keeps` one of them.
    fn cut_held_by(
        &self,
        source: &CopySource,
        keeps: impl Fn(&PartHolder) -> bool,
    ) -> Option<Rejection> {
        let members: BTreeSet<_> = source.members().collect();
        let held = source
            .snapshot()
            .held_parts(|path| members.contains(&path.root_occurrence()));
        let held = held.iter().find(|held| keeps(&held.holder))?;
        Some(
            Rejection::new("cut.part_held", RejectionPhase::Planning)
                .target(format!("occurrence:{}", held.path.root_occurrence().0))
                .reason(self.held_part_text(held)),
        )
    }

    pub(crate) fn cut_selection_to_clipboard(&mut self) -> bool {
        // With no transfer to name them, Ctrl+V could not bring the parts back.
        let cut = self
            .cut_source()
            .and_then(|source| Ok((self.parts_transfer(&source)?, source)))
            .and_then(|(text, source)| {
                let told = self.told_parts(&source);
                self.delete_cut(&source)?;
                Ok((text, source, told))
            });
        let Some((text, source, told)) = self.refused(cut) else {
            return false;
        };
        self.clipboard.told = told;
        self.selection.clear();
        self.tool_preview.close::<EphemeralBoxPreview>();
        self.status_key = "status-object-deleted";
        self.digest = self.catalog.format(
            "digest-cut-to-clipboard",
            &BTreeMap::from([("count", source.part_count().to_string())]),
        ) + &self.lost_in_cut_note(&source);
        self.clipboard.text = text;
        self.clipboard.drawing = None;
        self.clipboard.local = Some(source);
        true
    }

    /// Deletes the parts and groups of `source` as Delete does: from the program that makes
    /// them, else from the document.
    fn delete_cut(&mut self, source: &CopySource) -> Result<(), Rejection> {
        let commands = delete_commands(source.snapshot(), source.members(), source.groups());
        let in_program = self
            .delete_groups_in_program(source.roots().clone())
            .or_else(|| self.publish_commands(&commands));
        if let Some(deleted) = in_program {
            return deleted;
        }
        let deleted = self.apply_batch_with_work_recovery(&CommandBatch::new(commands));
        deleted.map(|_| ()).map_err(|error| {
            // What the document drops with a part was not in the way.
            let keeps = |holder: &PartHolder| {
                !matches!(holder, PartHolder::Grounding | PartHolder::ContactJoint(_))
            };
            match self.cut_held_by(source, keeps) {
                Some(refusal) => refusal.caused_by(error),
                None => failed("cut.commit", error),
            }
        })
    }

    /// What was said about the cut parts and no paste brings back, or nothing.
    fn lost_in_cut_note(&self, source: &CopySource) -> String {
        let lost = source.lost_with_original();
        let named = [
            ("cut-lost-joints", lost.joints),
            ("cut-lost-grounding", lost.grounded),
            ("cut-lost-categories", lost.categories),
        ];
        let what = (named.into_iter())
            .filter(|(_, count)| *count > 0)
            .map(|(key, count)| {
                let count = BTreeMap::from([("count", count.to_string())]);
                self.catalog.format(key, &count)
            })
            .collect::<Vec<_>>();
        if what.is_empty() {
            return String::new();
        }
        let what = BTreeMap::from([("what", what.join(", "))]);
        format!(" · {}", self.catalog.format("cut-lost", &what))
    }

    /// Edit > Paste, which has no pointer to follow: a copied drawing waits for its place,
    /// parts and groups land beside where they were copied.
    pub fn paste_clipboard(&mut self) -> bool {
        if self.clipboard.drawing.is_some() {
            let text = self.clipboard.text.clone();
            self.receive_clipboard(&text);
            return self.clipboard.pending.is_some();
        }
        let Some(source) = self.clipboard.local.clone() else {
            return false;
        };
        let place = self.free_place_beside(&source);
        let pasted = place.and_then(|map| self.paste_copied(&source, map));
        self.refused(pasted).is_some()
    }

    /// Pastes what was copied, moved by `map`, into the open group and selects it.
    fn paste_copied(&mut self, source: &CopySource, map: Transform) -> Result<(), Rejection> {
        if !self.component_is_closed() {
            return Err(self.catalog.refusal("command-unavailable-open-component"));
        }
        let copy = self.commit_copy(source, map)?;
        if let Some(told) = self.clipboard.told.clone() {
            self.keep_told_parts(told);
        }
        self.select_copy(source, &copy, None);
        self.say_copied("digest-pasted-parts", "digest-pasted-copies", source);
        Ok(())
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

    /// What the platform clipboard gets for `source`: its geometry, or for parts it cannot
    /// carry (holes, curves, imports, …) the mark that this document has them.
    fn parts_transfer(&self, source: &CopySource) -> Result<String, Rejection> {
        portable_parts(source)
            .or_else(|| Transfer::Local.encode())
            .ok_or_else(|| self.catalog.refusal("digest-clipboard-unsupported"))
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
        if self.wait_with(super::waiting_input::Waiting::Paste(text.to_owned())) {
            return;
        }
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
            Ok(Transfer::Local) if own => {
                self.paste_clipboard();
                return;
            }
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
        if !self.component_is_closed() {
            self.digest = self.catalog.text("command-unavailable-open-component");
            return;
        }
        let Some(placement) = data.and_then(|data| self.clipboard_placement(data)) else {
            self.digest = self.catalog.text("digest-clipboard-unsupported");
            return;
        };
        self.dispatch_command(AppCommand::Select);
        self.clipboard.pending = Some(placement);
        self.digest = self.catalog.text("digest-drawing-paste-place");
    }

    fn clipboard_placement(&self, data: Transfer) -> Option<Placement> {
        if self.ephemeral_edit_active() {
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
                let local = self.clipboard.local.clone();
                let pasted = local.map(|source| {
                    Transform::from_translation(delta.x, delta.y, delta.z)
                        .map_err(|error| failed("paste.place", error))
                        .and_then(|map| self.paste_copied(&source, map))
                });
                let pasted = match pasted {
                    // The text still has the shapes as they were copied.
                    Some(Err(refusal))
                        if matches!(refusal.code(), "copy.shape_gone" | "copy.shape_changed") =>
                    {
                        self.place_parts(parts, delta)
                    }
                    Some(pasted) => pasted,
                    None => self.place_parts(parts, delta),
                };
                self.refused(pasted);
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
    ) -> Result<DrawingEdited, UnderlayEditError> {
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
                    "digest-drawing-pasted",
                    &BTreeMap::from([("count", items.len().to_string())]),
                ) + &self.followed_note(&changes)
            }
        }
    }

    /// Makes the parts of a clipboard text, with the groups they lay in, in the open group.
    fn place_parts(&mut self, parts: Vec<Part>, delta: Vec3) -> Result<(), Rejection> {
        let snapshot = self.document.current();
        let exhausted = || failed("paste.numbers", CanonicalError::IdExhausted);
        let mut ids = NewIds::new(&[&snapshot], parts.len())?;
        let mut group_names = FreeNames::beside(snapshot.groups().map(Group::name));
        let mut part_names = FreeNames::beside(snapshot.occurrences().map(Occurrence::name));
        let mut def = snapshot.definitions().map(|d| d.id().0).max().unwrap_or(0);
        let mut feature = snapshot.features().map(|f| f.id().0).max().unwrap_or(0);
        let mut commands = Vec::new();
        let mut made = CopyRoots::default();
        let mut groups = BTreeMap::<Vec<usize>, GroupId>::new();
        let count = parts.len().to_string();
        for part in parts {
            def = def.checked_add(1).ok_or_else(exhausted)?;
            feature = feature.checked_add(2).ok_or_else(exhausted)?;
            let definition_id = DefinitionId(def);
            let id = ids.part()?;
            let profile = FeatureId(feature - 1);
            let world = Transform::from_matrix(part.matrix)
                .and_then(|original| translated_transform(original, delta))
                .map_err(|error| failed("paste.place", error))?;
            let (open, transform) = self.placed_in_open_group(world).ok_or_else(|| {
                let name = BTreeMap::from([("name", part.name.clone())]);
                self.catalog.refusal_with("copy-refused-placement", &name)
            })?;
            let mut parent = open;
            let mut path = Vec::new();
            for group in &part.groups {
                path.push(group.key);
                if let Some(id) = groups.get(&path) {
                    parent = Some(*id);
                    continue;
                }
                let id = ids.group()?;
                commands.push(CanonicalCommand::CreateGroup {
                    id,
                    name: group_names.take(&group.name, None),
                    transform: Transform::identity(),
                    parent,
                });
                if group.logical {
                    commands.push(CanonicalCommand::SetGroupLogical { id, logical: true });
                }
                if path.len() == 1 {
                    made.groups.insert(id);
                }
                groups.insert(path.clone(), id);
                parent = Some(id);
            }
            if part.groups.is_empty() {
                made.parts.insert(id);
            }
            let height = Dimension::new(format_height(part.height), part.height)
                .map_err(|error| failed("paste.height", error))?;
            let name = part_names.take(&part.name, part.shape.as_deref());
            commands.push(CanonicalCommand::CreateDefinition {
                id: definition_id,
                name: part.shape.unwrap_or(part.name),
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
                name,
                transform,
                parent,
                tags: Default::default(),
                visible: !part.hidden,
            });
            if part.color.is_some() {
                commands.push(CanonicalCommand::SetOccurrenceColor {
                    id,
                    color: part.color,
                });
            }
        }
        self.apply_batch_with_work_recovery(&CommandBatch::new(commands))
            .map_err(|error| failed("paste.commit", error))?;
        let new_groups = made.groups.into_iter().map(PickedObject::Group);
        let loose = made.parts.into_iter().map(InstancePath::root);
        let made = new_groups.chain(loose.map(PickedObject::Occurrence));
        self.select_objects(made, false);
        self.digest = self
            .catalog
            .format("digest-pasted-parts", &BTreeMap::from([("count", count)]));
        Ok(())
    }
}

/// The geometry of `source` for another document, when it is all plain bodies.
fn portable_parts(source: &CopySource) -> Option<String> {
    let snapshot = source.snapshot();
    let keys: BTreeMap<_, _> = source
        .groups()
        .enumerate()
        .map(|(key, id)| (id, key))
        .collect();
    let mut parts = Vec::new();
    for id in source.members() {
        let occ = snapshot.occurrence(id)?;
        let def = snapshot.definition(occ.definition_id())?;
        let [profile, extrusion] = def.feature_ids() else {
            return None;
        };
        if snapshot.feature_is_suppressed(*profile) || snapshot.feature_is_suppressed(*extrusion) {
            return None;
        }
        let outline = snapshot.feature(*profile)?.kind().polygon_points()?;
        let FeatureKind::Pad(PadSpec {
            profile: PadProfile::Feature(drawn),
            direction: FeatureDirection::AlongNormal,
            extent: FeatureExtent::Blind(height),
            operation: PadOperation::NewBody,
        }) = snapshot.feature(*extrusion)?.kind()
        else {
            return None;
        };
        if drawn != profile {
            return None;
        }
        // The groups that are not copied stay out of the text.
        let around = std::iter::successors(occ.parent(), |id| snapshot.group(*id)?.parent());
        let mut groups = around
            .filter_map(|id| {
                let group = snapshot.group(id)?;
                Some(PartGroup {
                    key: *keys.get(&id)?,
                    name: group.name().to_owned(),
                    logical: group.logical(),
                })
            })
            .collect::<Vec<_>>();
        groups.reverse();
        parts.push(Part {
            name: occ.name().to_owned(),
            shape: (def.name() != occ.name()).then(|| def.name().to_owned()),
            outline,
            height: height.millimetres(),
            matrix: *snapshot.world_transform_for_occurrence(id)?.matrix(),
            color: occ.color(),
            groups,
            // The tag that hides a part does not go along.
            hidden: snapshot.occurrence_effectively_visible(id) != Some(true),
        });
    }
    let data = Transfer::Parts(parts);
    data.preview()?;
    data.encode()
}
