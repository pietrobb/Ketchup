//! Changes made in Kečup to an underlay's drawing: objects taken out of it, moved, and
//! drawn or copied into it ([`super::drawn`]). The blob of the drawing stays as it was
//! read, shared by every revision; the edits are a few numbers and shapes the underlay
//! carries, so the Undo step of an edit copies no lines. [`UnderlayLines::edited`] gives
//! the drawing with them, and everything that draws, snaps to or asks about an underlay's
//! lines reads that.

use std::collections::{BTreeMap, BTreeSet};

use super::drawn::{AddedObject, DrawnShape, is_similarity};
use super::follow_dimensions::{Moved, follow_dimensions};
use super::hatch_pattern::HatchPattern;
use super::line_edit::corners_of;
use super::object_query::ObjectIndex;
use super::objects::{Affine, LayerMaps, ObjectDetail, ObjectKind, UnderlayObject, apply};
use super::read_dimension::{ReadDimension, redimension};
use super::rehatch::follow_boundaries;
use super::{LayerLines, Underlay, UnderlayLayer, UnderlayLines, UnderlayPlanError, kept_at};
use crate::document::{CanonicalCommand, CommandBatch, Snapshot};

/// What was changed of an underlay's drawing. Objects added get the ids after the
/// drawing's own, in the order of `added`, so an id stays what it names.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct UnderlayEdits {
    /// The top-level objects taken out, by their index among the objects of the lines; an
    /// insert or dimension takes out what it placed with it.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub removed_objects: BTreeSet<u32>,
    /// Top-level objects of the drawing as read, by id, with the map from where they were
    /// read to where they are: a move, turn, mirror or uniform scale.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub moved_objects: BTreeMap<u32, Affine>,
    /// Straight lines of the drawing as read, by id, made shorter or longer (trimmed,
    /// extended) and maybe moved after: the map of their ends. Unlike a moved object's,
    /// their widths stay as read; written back, only their ends change, so the entity keeps
    /// its handle, colour, line type, lineweight and data (review 2026-10-29 CD-61). An id
    /// is in this or in `moved_objects`, not both.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub stretched_objects: BTreeMap<u32, Affine>,
    /// Polylines of the drawing as read whose points are their corners
    /// ([`super::objects::ObjectDetail::Corners`]), by id, with the points they have now:
    /// a corner or a side moved by its grip (Peťo 2026-12-08, bod 5). Written back, only
    /// their vertices change. An id is in this or in `moved_objects` or
    /// `stretched_objects`, not two of them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub reshaped_objects: BTreeMap<u32, Vec<[f64; 2]>>,
    /// Dimensions of the drawing as read (rotated, aligned, angular, radius, diameter), by
    /// id, with what they are now: one of their grips moved (Peťo 2026-12-08, bod 9). Drawn
    /// anew in their style instead of their block; written back with new points, value and
    /// block. An id is in this or in one of `moved_objects`, `stretched_objects` and
    /// `reshaped_objects`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub redimensioned_objects: BTreeMap<u32, ReadDimension>,
    /// What was drawn or copied into the drawing, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub added: Vec<AddedObject>,
    /// Groups of top-level objects, read or added, by id: a click on one picks them all
    /// (Peťo 2026-12-08, bod 15; [`super::groups`]). An object is in one group at most;
    /// one taken out stays named but is no member. They change no line, so they are not
    /// in [`Underlay::lines_key`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<BTreeSet<u32>>,
    /// The groups the drawing names ([`super::groups::ReadGroup`]) ended in Kečup, or
    /// joined into one of `groups`, by handle: a click picks their members one by one, and
    /// the drawing written back keeps each GROUP without members. Not in
    /// [`Underlay::lines_key`] either.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub ungrouped: BTreeSet<u64>,
    /// Lines, arcs, circles and polylines, read or added, by id, given a lineweight in
    /// Kečup ([`super::weights`], Peťo 2026-12-08, bod 6): as group 370 names it, hundredths
    /// of a millimetre or [`super::weights::BY_LAYER`]. Written back as their 370.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub weighted_objects: BTreeMap<u32, i16>,
    /// Lines, arcs, circles and polylines, read or added, by id, given a linetype or a
    /// linetype scale in Kečup ([`super::linetypes`], Peťo 2026-12-08, bod 7b). Written
    /// back as their groups 6 and 48.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub linetyped_objects: BTreeMap<u32, super::linetypes::ObjectLinetype>,
    /// The linetypes `linetyped_objects` name, by upper-case name, as they were given:
    /// written into the drawing's LTYPE table where it does not define them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub linetypes: BTreeMap<String, super::linetypes::Linetype>,
    /// Lines, arcs, circles and polylines, read or added, by id, given a color in Kečup
    /// ([`super::colors`], Peťo 2026-12-08, bod 8). Written back as their 62 and 420.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub colored_objects: BTreeMap<u32, super::colors::ObjectColor>,
    /// Objects, read or added, by id, moved to another of the drawing's layers in Kečup
    /// ([`super::layering`], Peťo 2026-12-08, bod 8). Written back as their group 8.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub layered_objects: BTreeMap<u32, String>,
    /// Texts, read or added, by id, changed in Kečup ([`super::retext`], Peťo 2026-12-08,
    /// bod 10): what they are now, moved, turned and scaled with them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub retexted_objects: BTreeMap<u32, super::retext::TextEdit>,
    /// The font every text of the drawing is set in ([`super::retext::DrawingFont`], Peťo
    /// k44420), before the changes of `retexted_objects`. Written back as its text styles.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_font: Option<super::retext::DrawingFont>,
    /// Hatches, read or added, by id, changed in Kečup ([`super::rehatch`], Peťo
    /// 2026-12-08, bod 11): their boundary and pattern as they are now, drawn anew from it,
    /// moved, turned and scaled with them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub rehatched_objects: BTreeMap<u32, super::rehatch::Hatch>,
}

impl UnderlayEdits {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.draws_as_read()
            && self.groups.is_empty()
            && self.ungrouped.is_empty()
            && self.linetypes.is_empty()
    }

    /// Whether the lines are drawn as read: nothing taken out, moved, reshaped, added or
    /// given a lineweight, linetype, color or layer.
    #[must_use]
    pub fn draws_as_read(&self) -> bool {
        self.weighted_objects.is_empty()
            && self.colored_objects.is_empty()
            && self.layered_objects.is_empty()
            && self.linetyped_objects.is_empty()
            && self.removed_objects.is_empty()
            && self.moved_objects.is_empty()
            && self.stretched_objects.is_empty()
            && self.reshaped_objects.is_empty()
            && self.redimensioned_objects.is_empty()
            && self.retexted_objects.is_empty()
            && self.text_font.is_none()
            && self.rehatched_objects.is_empty()
            && self.added.is_empty()
    }

    /// Whether read object `id` lies elsewhere or otherwise than it was read.
    #[must_use]
    pub fn changes(&self, id: u32) -> bool {
        self.map_of(id).is_some()
            || self.reshaped_objects.contains_key(&id)
            || self.redimensioned_objects.contains_key(&id)
    }

    /// The map of read object `id` from where it was read to where it is, and whether it
    /// was stretched rather than moved; `None` while it is where it was read.
    #[must_use]
    pub fn map_of(&self, id: u32) -> Option<(Affine, bool)> {
        self.stretched_objects
            .get(&id)
            .map(|map| (*map, true))
            .or_else(|| self.moved_objects.get(&id).map(|map| (*map, false)))
    }

    /// Whether every shape can be drawn, every map is a similarity, every polyline
    /// reshaped has two finite points or more, and no more objects are added than a
    /// drawing may hold ([`super::edited_size`] counts what they add).
    #[must_use]
    pub fn is_valid(&self) -> bool {
        let reshaped = |points: &Vec<[f64; 2]>| {
            points.len() >= 2 && points.iter().flatten().all(|value| value.is_finite())
        };
        let mut grouped = BTreeSet::new();
        self.added.len() <= ketchup_tolerance::limits::DRAWING_ENTITIES
            && self
                .groups
                .iter()
                .flatten()
                .all(|member| grouped.insert(*member))
            && self.groups.iter().all(|group| group.len() >= 2)
            && self.moved_objects.values().all(is_similarity)
            && self.stretched_objects.values().all(is_similarity)
            && self.reshaped_objects.values().all(reshaped)
            && (self.weighted_objects.values()).all(|weight| super::weights::is_lineweight(*weight))
            && super::linetypes::are_valid(self)
            && (self.colored_objects.values()).all(|color| color.is_valid())
            && super::layering::are_valid(self)
            && super::retext::are_valid(self)
            && self
                .text_font
                .is_none_or(super::retext::DrawingFont::is_valid)
            && super::rehatch::are_valid(self)
            && self
                .stretched_objects
                .keys()
                .all(|id| !self.moved_objects.contains_key(id))
            && self
                .reshaped_objects
                .keys()
                .all(|id| self.map_of(*id).is_none())
            && self.redimensioned_objects.iter().all(|(id, dimension)| {
                dimension.is_valid()
                    && self.map_of(*id).is_none()
                    && !self.reshaped_objects.contains_key(id)
            })
            && self.added.iter().all(|added| match added {
                AddedObject::Drawn { shape, .. } => shape.is_valid(),
                AddedObject::Copy { map, .. } | AddedObject::Stretched { map, .. } => {
                    is_similarity(map)
                }
                AddedObject::Reshaped { points_mm, .. } => reshaped(points_mm),
                AddedObject::Dimension { dimension, .. } => dimension.is_valid(),
                AddedObject::Redimensioned { dimension, .. } => dimension.is_valid(),
                AddedObject::Angular { dimension, .. } => dimension.is_valid(),
                AddedObject::Radial { dimension, .. } => dimension.is_valid(),
                AddedObject::Elevation { mark, .. } => mark.is_valid(),
                AddedObject::Leader { leader, .. } => leader.is_valid(),
            })
    }

    /// The bytes that name the edits in [`Underlay::lines_key`]: all but the groups.
    fn key_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::new();
        let lines = Self {
            groups: Vec::new(),
            ungrouped: BTreeSet::new(),
            ..self.clone()
        };
        ciborium::into_writer(&lines, &mut bytes).expect("edits serialize into memory");
        bytes
    }
}

impl Underlay {
    /// What names its lines as they are drawn: the blob's SHA-256 while nothing was
    /// changed, else the SHA-256 of that and its edits. Caches of decoded, drawn and
    /// snapped lines are kept under it.
    #[must_use]
    pub fn lines_key(&self) -> [u8; 32] {
        if self.edits.draws_as_read() {
            return self.lines_sha256;
        }
        use sha2::Digest;
        let mut hasher = sha2::Sha256::new();
        hasher.update(self.lines_sha256);
        hasher.update(self.edits.key_bytes());
        hasher.finalize().into()
    }

    /// Its lines as they are drawn: the blob `bytes` decoded, with its edits; refused
    /// before any copy is made when with them the drawing would hold more than a drawing
    /// read may ([`super::edited_size`]).
    pub fn read_lines(&self, bytes: &[u8]) -> Result<UnderlayLines, super::UnderlayLinesError> {
        self.with_edits(UnderlayLines::decode(bytes, self.layers.len())?)
    }

    /// `lines`, its blob as decoded, with its edits, refused as [`Self::read_lines`]
    /// refuses: so a caller keeping the decoded blob applies new edits without decoding
    /// it again (review 2026-10-29 UI-62).
    pub fn with_edits(
        &self,
        lines: UnderlayLines,
    ) -> Result<UnderlayLines, super::UnderlayLinesError> {
        if !self.edits.added.is_empty() {
            let size = lines.edited_size(&self.edits);
            if !size.fits() {
                return Err(super::UnderlayLinesError::EditedTooLarge(size));
            }
        }
        Ok(lines.edited(&self.edits, &self.layers))
    }
}

impl UnderlayLines {
    /// These lines with `edits`, the lines' layers named by `layers`: the lines, texts and
    /// fills of a removed object and of all it placed left out, the polylines they were
    /// part of split where they were; a moved object's put where it was moved; and the
    /// added objects after the drawing's own. A removed object keeps its index, so the
    /// others keep theirs, but it holds nothing and is [`UnderlayObject::removed`].
    #[must_use]
    pub fn edited(mut self, edits: &UnderlayEdits, layers: &[UnderlayLayer]) -> Self {
        if edits.draws_as_read() {
            return self;
        }
        // Of the dimensions as read, not as edited.
        self.dimension_numbers();
        let children = self.children_index();
        // A stretched line is drawn as a moved one: its widths are not drawn.
        let moved = edits
            .moved_objects
            .iter()
            .chain(&edits.stretched_objects)
            .filter(|(id, _)| !edits.removed_objects.contains(id))
            .filter_map(|(id, map)| Some((self.capture(*id, &children)?, *map)))
            .chain(
                edits
                    .reshaped_objects
                    .iter()
                    .filter(|(id, _)| !edits.removed_objects.contains(id))
                    .filter_map(|(id, points)| {
                        let captured = self.capture(*id, &children)?;
                        Some((captured.with_points(points), IDENTITY))
                    }),
            )
            .collect::<Vec<_>>();
        // Each object copied is taken once, however many times it is copied
        // (review 2026-11-01 MD-101).
        let mut taken = std::collections::BTreeMap::new();
        for of in edits.added.iter().filter_map(AddedObject::copy_of) {
            taken
                .entry(of)
                .or_insert_with(|| self.capture(of, &children));
        }
        // A leader read edited draws its text itself: the MTEXT it carried goes.
        let carried = (edits.redimensioned_objects.iter())
            .filter(|(id, now)| {
                matches!(now, ReadDimension::Leader(_)) && !edits.removed_objects.contains(id)
            })
            .filter_map(|(id, _)| {
                self.leader_text(&self.objects.objects.get(super::index(*id))?.detail)
            })
            .collect::<std::collections::BTreeSet<_>>();
        // A dimension read and drawn anew keeps the color, lineweight and font its block
        // drew it in (Peťo #16414 bod 9: its line went thin once a grip moved it).
        let read_styles = (edits.redimensioned_objects.keys())
            .filter_map(|id| Some((*id, self.capture(*id, &children)?.annotation_styles())))
            .collect::<BTreeMap<_, _>>();
        let removed =
            self.with_children(|id| edits.removed_objects.contains(&id) || carried.contains(&id));
        let moving =
            self.with_children(|id| edits.changes(id) && !edits.removed_objects.contains(&id));
        let gone = removed
            .iter()
            .zip(&moving)
            .map(|(removed, moving)| *removed || *moving)
            .collect::<Vec<_>>();
        self.cut(&gone);
        for (object, removed) in self.objects.objects.iter_mut().zip(removed) {
            object.removed = removed;
        }
        for (captured, map) in &moved {
            self.put(captured, map, true, None, false);
        }
        for (id, dimension) in &edits.redimensioned_objects {
            if edits.removed_objects.contains(id) {
                continue;
            }
            let Some(object) = self.objects.objects.get(super::index(*id)) else {
                continue;
            };
            let object_layer = object.layer;
            let lines_layer = self.lines_layer_of(object_layer, layers);
            let drawn = (dimension.detail(), dimension.drawing());
            let kind = dimension.kind();
            self.draw_annotation(Some(*id), lines_layer, object_layer, kind, drawn, None);
            if let Some(styles) = read_styles.get(id) {
                self.restyle(*id, *styles);
            }
        }
        for (added_by, added) in edits.added.iter().enumerate() {
            let copy = (added.copy_of()).and_then(|of| taken.get(&of)?.as_ref());
            let added_by = u32::try_from(added_by).expect("an edit count fits u32");
            let first = u32::try_from(self.objects.objects.len()).unwrap_or(u32::MAX);
            let removed = edits.removed_objects.contains(&first);
            match (added, copy) {
                (AddedObject::Drawn { layer, shape }, _) => {
                    let lines_layer = layers.iter().position(|known| known.name == *layer);
                    let object_layer = self.objects.layer_index(layer);
                    self.draw(
                        lines_layer.filter(|_| !removed),
                        object_layer,
                        shape,
                        added_by,
                    );
                }
                (
                    AddedObject::Copy { map, .. } | AddedObject::Stretched { map, .. },
                    Some(captured),
                ) => {
                    self.put(captured, map, false, Some(added_by), removed);
                }
                (AddedObject::Reshaped { points_mm, .. }, Some(captured)) => {
                    let reshaped = captured.with_points(points_mm);
                    self.put(&reshaped, &IDENTITY, false, Some(added_by), removed);
                }
                (AddedObject::Dimension { layer, dimension }, _) => {
                    let lines_layer = layers.iter().position(|known| known.name == *layer);
                    let object_layer = self.objects.layer_index(layer);
                    self.draw_dimension(
                        None,
                        lines_layer.filter(|_| !removed),
                        object_layer,
                        (dimension.detail(), dimension.drawing()),
                        Some(added_by),
                    );
                }
                (AddedObject::Angular { layer, dimension }, _) => {
                    let lines_layer = layers.iter().position(|known| known.name == *layer);
                    let object_layer = self.objects.layer_index(layer);
                    self.draw_dimension(
                        None,
                        lines_layer.filter(|_| !removed),
                        object_layer,
                        (dimension.detail(), dimension.drawing()),
                        Some(added_by),
                    );
                }
                (AddedObject::Radial { layer, dimension }, _) => {
                    let lines_layer = layers.iter().position(|known| known.name == *layer);
                    let object_layer = self.objects.layer_index(layer);
                    self.draw_dimension(
                        None,
                        lines_layer.filter(|_| !removed),
                        object_layer,
                        (dimension.detail(), dimension.drawing()),
                        Some(added_by),
                    );
                }
                (AddedObject::Elevation { layer, mark }, _) => {
                    let lines_layer = layers.iter().position(|known| known.name == *layer);
                    let object_layer = self.objects.layer_index(layer);
                    self.draw_dimension(
                        None,
                        lines_layer.filter(|_| !removed),
                        object_layer,
                        (mark.detail(), mark.drawing()),
                        Some(added_by),
                    );
                }
                (AddedObject::Leader { layer, leader }, _) => {
                    let lines_layer = layers.iter().position(|known| known.name == *layer);
                    let object_layer = self.objects.layer_index(layer);
                    self.draw_annotation(
                        None,
                        lines_layer.filter(|_| !removed),
                        object_layer,
                        ObjectKind::LEADER,
                        (ObjectDetail::None, leader.drawing()),
                        Some(added_by),
                    );
                }
                (AddedObject::Redimensioned { of, dimension }, Some(captured)) => {
                    let object_layer = self.objects.objects[super::index(*of)].layer;
                    let lines_layer = self.lines_layer_of(object_layer, layers);
                    self.draw_annotation(
                        None,
                        lines_layer.filter(|_| !removed),
                        object_layer,
                        dimension.kind(),
                        (dimension.detail(), dimension.drawing()),
                        Some(added_by),
                    );
                    self.restyle(first, captured.annotation_styles());
                }
                // A copy of no object of the drawing still takes its id, holding nothing.
                (
                    AddedObject::Copy { .. }
                    | AddedObject::Stretched { .. }
                    | AddedObject::Reshaped { .. }
                    | AddedObject::Redimensioned { .. },
                    None,
                ) => {
                    self.objects.objects.push(UnderlayObject {
                        kind: ObjectKind::from_dxf("INSERT").expect("a kind objects are kept of"),
                        handle: 0,
                        layer: 0,
                        parent: None,
                        parts: Vec::new(),
                        detail: ObjectDetail::None,
                        removed: true,
                        added_by: Some(added_by),
                    });
                    continue;
                }
            }
            if removed && let Some(object) = self.objects.objects.get_mut(super::index(first)) {
                object.removed = true;
            }
        }
        self.retexted(edits);
        self.rehatched(edits);
        self.relayered(&edits.layered_objects, layers);
        self.reweighed(&edits.weighted_objects);
        self.relinetyped(edits);
        self.recolored(&edits.colored_objects);
        self.by_layer_restyled(edits);
        self
    }

    /// The index among `layers`, the underlay's, of the layer the objects' layer
    /// `object_layer` names.
    fn lines_layer_of(&self, object_layer: u32, layers: &[UnderlayLayer]) -> Option<usize> {
        let name = self.objects.layers.get(super::index(object_layer))?;
        layers.iter().position(|known| known.name == *name)
    }

    /// For each object, whether it or an object that placed it is one `named`.
    pub(super) fn with_children(&self, named: impl Fn(u32) -> bool) -> Vec<bool> {
        let objects = &self.objects.objects;
        let mut marks = vec![false; objects.len()];
        for (index, object) in objects.iter().enumerate() {
            let by_id = u32::try_from(index).is_ok_and(&named);
            let by_parent = object
                .parent
                .and_then(|parent| marks.get(super::index(parent)).copied())
                .unwrap_or(false);
            marks[index] = by_id || by_parent;
        }
        marks
    }

    /// Takes out the lines, texts and fills of each object marked in `gone`, which then
    /// holds nothing.
    pub(super) fn cut(&mut self, gone: &[bool]) {
        let objects = &self.objects.objects;
        let removed = gone;
        // Per layer: which straight pieces (from point k to k + 1), texts and fills go.
        let mut cut = self
            .layers
            .iter()
            .map(|layer| {
                (
                    vec![false; layer.points_mm.len()],
                    vec![false; layer.texts.len()],
                    vec![false; layer.fills.len()],
                )
            })
            .collect::<Vec<_>>();
        for (object, _) in objects.iter().zip(removed).filter(|(_, gone)| **gone) {
            for part in &object.parts {
                let Some((pieces, texts, fills)) = cut.get_mut(super::index(part.layer)) else {
                    continue;
                };
                let range = |range: &std::ops::Range<u32>| {
                    super::index(range.start)..super::index(range.end)
                };
                let points = range(&part.points);
                let last_piece = points.end.saturating_sub(1).min(pieces.len());
                pieces[points.start.min(last_piece)..last_piece].fill(true);
                for (marks, range) in [(texts, range(&part.texts)), (fills, range(&part.fills))] {
                    let end = range.end.min(marks.len());
                    marks[range.start.min(end)..end].fill(true);
                }
            }
        }
        let mut maps = Vec::with_capacity(self.layers.len());
        for (layer, (pieces, texts, fills)) in self.layers.iter_mut().zip(&cut) {
            let (kept, map) = without(layer, pieces, texts, fills);
            *layer = kept;
            maps.push(map);
        }
        self.objects.remap(&maps);
        for (object, gone) in self.objects.objects.iter_mut().zip(gone) {
            if *gone {
                object.parts.clear();
            }
        }
    }
}

/// `layer` without the straight pieces, texts and fills marked in `pieces`, `texts` and
/// `fills`, and where each of its points, texts and fills went.
fn without(
    layer: &LayerLines,
    pieces: &[bool],
    texts: &[bool],
    fills: &[bool],
) -> (LayerLines, LayerMaps) {
    let mut kept = LayerLines::default();
    let mut map = LayerMaps {
        points: vec![u32::MAX; layer.points_mm.len()],
        ..LayerMaps::default()
    };
    let mut start = 0;
    for (&end, &style) in layer.ends.iter().zip(&layer.styles) {
        let mut run_start = None;
        let flush = |kept: &mut LayerLines, run_start: &mut Option<usize>| {
            if let Some(first) = run_start.take()
                && kept.points_mm.len() - first >= 2
            {
                kept.ends.push(kept.points_mm.len());
                kept.styles.push(style);
            }
        };
        for (piece, &gone) in pieces.iter().enumerate().take(end - 1).skip(start) {
            if gone {
                flush(&mut kept, &mut run_start);
                continue;
            }
            if run_start.is_none() {
                run_start = Some(kept.points_mm.len());
                map.points[piece] = kept_at(true, kept.points_mm.len());
                kept.points_mm.push(layer.points_mm[piece]);
            }
            map.points[piece + 1] = kept_at(true, kept.points_mm.len());
            kept.points_mm.push(layer.points_mm[piece + 1]);
        }
        flush(&mut kept, &mut run_start);
        start = end;
    }
    for (text, gone) in layer.texts.iter().zip(texts) {
        map.texts.push(kept_at(!gone, kept.texts.len()));
        if !gone {
            kept.texts.push(text.clone());
        }
    }
    for (fill, gone) in layer.fills.iter().zip(fills) {
        map.fills.push(kept_at(!gone, kept.fills.len()));
        if !gone {
            kept.fills.push(fill.clone());
        }
    }
    (kept, map)
}

/// Why objects of an underlay cannot be removed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum UnderlayObjectError {
    /// The document has no underlay of this id, or no id is left.
    Plan(UnderlayPlanError),
    /// The underlay was read before its objects were kept: its lines are not objects.
    NoObjects,
    /// The drawing has no object of this id, or it was removed already.
    NotFound(u32),
    /// The object is part of an insert or dimension, the top-level object `parent`;
    /// removing it alone would change every placement of a block.
    Placed { object: u32, parent: u32 },
    /// No object was named.
    Empty,
    /// The underlay has no layer of this name.
    UnknownLayer(String),
    /// The shape at this index of those given cannot be drawn: a number not finite, a
    /// radius or height not above zero, an arc ending where it starts, too few points, a
    /// fill of no area or a text without letters.
    InvalidShape(usize),
    /// The map is not a move, turn, mirror or uniform scale above zero.
    InvalidMap,
    /// The object is not one straight line, so it cannot be trimmed, extended or offset.
    NotALine(u32),
    /// No line of the drawing crosses the line where it was to be trimmed, or lies
    /// ahead of the end it was to be extended from.
    NoCrossing(u32),
    /// An offset distance not finite and above zero, or a side on the line itself.
    InvalidDistance,
    /// A group needs two objects or more, counting those of the groups they are in.
    TooFewToGroup,
    /// No object named is in a group.
    NotGrouped,
    /// Group 370 names no such lineweight.
    InvalidLineweight(i16),
    /// No object named is a line, arc, circle or polyline, which alone take a lineweight.
    NoLineToWeigh,
    /// A linetype a drawing cannot name or hold, or one named without its definition.
    InvalidLinetype(String),
    /// The drawing now draws the linetype of that name in another pattern than what is
    /// added to it does.
    LinetypeDefinedOtherwise(String),
    /// A linetype scale not finite and above zero.
    InvalidLinetypeScale,
    /// No object named is a line, arc, circle or polyline, which alone take a linetype.
    NoLineForLinetype,
    /// A color index 0, which names no color.
    InvalidColor,
    /// No object named is a line, arc, circle or polyline, which alone take a color here.
    NoLineToColor,
    /// No object named can be moved to another layer: inserts and dimensions keep theirs.
    NoObjectForLayer,
    /// The objects named have the source's layer, color, linetype and lineweight already,
    /// or take none of them.
    NothingToMatch,
    /// A dimension with a number not finite, its points not apart along it, or a size of
    /// its style not above zero.
    InvalidDimension,
    /// The object is not a rotated or aligned dimension, so it has no grips of one.
    NotADimension(u32),
    /// A leader of fewer than two points or more than
    /// [`super::leader::MAX_LEADER_POINTS`], its first two on one another, a number not
    /// finite, a size not above zero, or a text without letters or with a control character
    /// other than a line break.
    InvalidLeader,
    /// The object is not a leader drawn in Kečup, so it has no grips of one.
    NotALeader(u32),
    /// The object is not a text, so it has no letters to change.
    NotAText(u32),
    /// A text without letters, with a control character other than a line break, or a
    /// height or angle not finite, or a height not above zero.
    InvalidText,
    /// The object is not a hatch, so it has no boundary or pattern to change.
    NotAHatch(u32),
    /// A hatch boundary of no area or of points not finite, a scale not finite and above
    /// zero, an angle or origin not finite, or a pattern that cannot be drawn.
    InvalidHatch,
    /// The pattern at this scale draws more dashes in the area than a hatch may
    /// ([`super::hatch_pattern::MAX_DRAWN_DASHES`]), or lines on one another.
    HatchTooDense(super::hatch_pattern::PatternError),
    /// With the copies the drawing would hold this, more than a drawing read may
    /// ([`super::edited_size`]).
    TooLarge(super::edited_size::DrawingSize),
}

impl std::fmt::Display for UnderlayObjectError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Plan(error) => error.fmt(formatter),
            Self::NoObjects => formatter.write_str(
                "the drawing was imported before Kečup kept its objects; import it again to edit it",
            ),
            Self::NotFound(id) => write!(formatter, "the drawing has no object {id}"),
            Self::Placed { object, parent } => write!(
                formatter,
                "object {object} is part of object {parent}; remove {parent} instead"
            ),
            Self::Empty => formatter.write_str("no object was named"),
            Self::UnknownLayer(layer) => write!(formatter, "the drawing has no layer {layer:?}"),
            Self::InvalidShape(index) => write!(
                formatter,
                "shape {index} cannot be drawn: it needs finite numbers, a radius or height above zero, an arc whose end is not its start (an end whole turns from it draws a circle), two points or more (three when closed), a fill whose first ring has an area, and a text with letters"
            ),
            Self::InvalidMap => formatter.write_str(
                "the map must move, turn, mirror or scale uniformly by more than zero",
            ),
            Self::NotALine(id) => write!(
                formatter,
                "object {id} is not one straight line; only a line is trimmed, extended or offset"
            ),
            Self::NoCrossing(id) => write!(
                formatter,
                "no line of the drawing crosses object {id} there, or lies ahead of that end"
            ),
            Self::InvalidDistance => formatter.write_str(
                "the offset needs a distance above zero and a side off the line",
            ),
            Self::TooFewToGroup => {
                formatter.write_str("a group needs two objects or more of the drawing")
            }
            Self::NotGrouped => formatter.write_str("no object named is in a group"),
            Self::InvalidLineweight(weight) => {
                write!(formatter, "{weight} is no lineweight a drawing names")
            }
            Self::NoLineToWeigh => formatter.write_str(
                "only a line, arc, circle or polyline takes a lineweight; texts, dimensions, fills and inserts keep theirs",
            ),
            Self::InvalidLinetype(name) => write!(
                formatter,
                "linetype {name:?} needs a name without <>/\\\":;?*|,=` and 1 to {} dashes, gaps and dots, not all of them dots",
                super::linetypes::MAX_PATTERN
            ),
            Self::LinetypeDefinedOtherwise(name) => write!(
                formatter,
                "linetype {name:?} is now defined with another pattern in this drawing; give the lines drawn in it another linetype first"
            ),
            Self::InvalidLinetypeScale => {
                formatter.write_str("a linetype scale must be a number above zero")
            }
            Self::NoLineForLinetype => formatter.write_str(
                "only a line, arc, circle or polyline takes a linetype; texts, dimensions, fills and inserts keep theirs",
            ),
            Self::InvalidColor => formatter.write_str("a color index must be 1 to 255"),
            Self::NoLineToColor => formatter.write_str(
                "only a line, arc, circle or polyline takes a color here; texts, dimensions, fills and inserts keep theirs",
            ),
            Self::NoObjectForLayer => formatter
                .write_str("inserts and dimensions keep their layer; nothing else was named"),
            Self::NothingToMatch => formatter.write_str(
                "the objects have the source's layer, color, linetype and lineweight already, or take none of them",
            ),
            Self::InvalidDimension => formatter.write_str(
                "a dimension needs two points apart along it, finite numbers and sizes above zero",
            ),
            Self::NotADimension(id) => write!(
                formatter,
                "object {id} is not a linear dimension, so it has no dimension grips"
            ),
            Self::InvalidLeader => write!(
                formatter,
                "a leader needs 2 to {} finite points, its first two apart, sizes above zero and a text with letters",
                super::leader::MAX_LEADER_POINTS
            ),
            Self::NotALeader(id) => write!(
                formatter,
                "object {id} is not a leader drawn in Kečup, so it has no leader grips"
            ),
            Self::NotAText(id) => write!(formatter, "object {id} is not a text"),
            Self::NotAHatch(id) => write!(formatter, "object {id} is not a hatch"),
            Self::InvalidHatch => formatter.write_str(
                "a hatch needs a boundary of some area, a scale above zero, a finite angle and a pattern that can be drawn",
            ),
            Self::HatchTooDense(error) => write!(
                formatter,
                "at this scale the pattern cannot be drawn in the area ({error}); choose a larger scale"
            ),
            Self::InvalidText => formatter.write_str(
                "a text needs letters, no control character but a line break or tab, a height above zero and a finite angle",
            ),
            Self::TooLarge(size) => write!(
                formatter,
                "with these copies the drawing would hold {} objects in {} MiB, more than the {} objects and {} MiB a drawing may hold",
                size.objects,
                size.bytes >> 20,
                ketchup_tolerance::limits::DRAWING_ENTITIES,
                ketchup_tolerance::limits::UNDERLAY_LINES_BYTES >> 20
            ),
        }
    }
}

impl std::error::Error for UnderlayObjectError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::HatchTooDense(error) => Some(error),
            _ => None,
        }
    }
}

/// One batch, so one Undo step, that takes the top-level objects `ids` out of the drawing
/// of underlay `id`, whose lines as drawn now are `lines`; ids named twice count once.
pub fn plan_underlay_object_removal(
    snapshot: &Snapshot,
    id: super::UnderlayId,
    lines: &UnderlayLines,
    ids: &[u32],
) -> Result<CommandBatch, UnderlayObjectError> {
    let underlay = snapshot
        .underlay(id)
        .ok_or(UnderlayObjectError::Plan(UnderlayPlanError::NotFound(id)))?;
    let objects = &lines.objects().objects;
    if objects.is_empty() {
        return Err(UnderlayObjectError::NoObjects);
    }
    if ids.is_empty() {
        return Err(UnderlayObjectError::Empty);
    }
    let mut edits = underlay.edits.clone();
    for object_id in ids {
        top_level(objects, *object_id)?;
        edits.removed_objects.insert(*object_id);
    }
    Ok(with_edits(underlay, edits))
}

/// One batch, so one Undo step, that discards what was done in Kečup to the objects
/// `objects` the drawing of underlay `id`, whose lines as drawn now are `lines`, was read
/// with, and no other edit: each is put back where it was read, and copies of it are taken
/// out. A drawing written back refuses an edit of an object whose entity was changed in
/// the file since; this lets those edits alone go (review 2026-11-04 r19 CD-163), all at
/// once (review 2026-11-06 P3).
pub fn plan_underlay_edit_discard(
    snapshot: &Snapshot,
    id: super::UnderlayId,
    lines: &UnderlayLines,
    objects: &[u32],
) -> Result<CommandBatch, UnderlayObjectError> {
    let underlay = snapshot
        .underlay(id)
        .ok_or(UnderlayObjectError::Plan(UnderlayPlanError::NotFound(id)))?;
    if objects.is_empty() {
        return Err(UnderlayObjectError::Empty);
    }
    let mut edits = underlay.edits.clone();
    // The first object each edit added is its id. A copy is taken out where it is, as a
    // removed object, not out of `added`: that gave the objects added after it other ids,
    // so a removed one came back and another went (review 2026-11-08 CD-240).
    let mut first_of = BTreeMap::new();
    for (index, object) in lines.objects().objects.iter().enumerate() {
        if let (Some(added_by), Ok(index)) = (object.added_by, u32::try_from(index)) {
            first_of.entry(added_by).or_insert(index);
        }
    }
    for object in objects {
        let before = edits.clone();
        edits.removed_objects.remove(object);
        edits.moved_objects.remove(object);
        edits.stretched_objects.remove(object);
        edits.reshaped_objects.remove(object);
        edits.redimensioned_objects.remove(object);
        edits.weighted_objects.remove(object);
        edits.linetyped_objects.remove(object);
        edits.colored_objects.remove(object);
        edits.layered_objects.remove(object);
        edits.retexted_objects.remove(object);
        // And of its attributes.
        for (id, child) in lines.objects().objects.iter().enumerate() {
            if child.parent == Some(*object)
                && let Ok(id) = u32::try_from(id)
            {
                edits.retexted_objects.remove(&id);
            }
        }
        edits.rehatched_objects.remove(object);
        for (added_by, added) in edits.added.iter().enumerate() {
            let first = u32::try_from(added_by)
                .ok()
                .and_then(|added_by| first_of.get(&added_by));
            if added.copy_of() == Some(*object)
                && let Some(first) = first
            {
                edits.removed_objects.insert(*first);
            }
        }
        if edits == before {
            return Err(UnderlayObjectError::NotFound(*object));
        }
    }
    Ok(with_edits(underlay, edits))
}

/// One batch, so one Undo step, that draws `shapes` on the layer named `layer` of the
/// drawing of underlay `id`, each a new object.
pub fn plan_underlay_drawing(
    snapshot: &Snapshot,
    id: super::UnderlayId,
    layer: &str,
    shapes: Vec<DrawnShape>,
) -> Result<CommandBatch, UnderlayObjectError> {
    let underlay = snapshot
        .underlay(id)
        .ok_or(UnderlayObjectError::Plan(UnderlayPlanError::NotFound(id)))?;
    if shapes.is_empty() {
        return Err(UnderlayObjectError::Empty);
    }
    drawable_layer(underlay, layer)?;
    if let Some(index) = shapes.iter().position(|shape| !shape.is_valid()) {
        return Err(UnderlayObjectError::InvalidShape(index));
    }
    let mut edits = underlay.edits.clone();
    edits
        .added
        .extend(shapes.into_iter().map(|shape| AddedObject::Drawn {
            layer: layer.to_owned(),
            shape,
        }));
    with_edits_on(snapshot, underlay, edits, layer)
}

/// What a map does to objects of a drawing.
#[derive(Clone, Copy, Debug)]
pub enum ObjectTransform<'l> {
    /// It moves them. A hatch around which a closed polyline moves goes with it, one in a
    /// pattern of `known` ([`super::rehatch::follow_boundaries`], R1223og-AN-11), the
    /// dimensions that measure them go along ([`super::follow_dimensions`]), and an
    /// elevation mark moved without anything else of the drawing marks the level it lies on
    /// then ([`super::elevation_mark::ElevationMark::moved_alone`], R1223og-AN-7).
    Move { known: &'l [HatchPattern] },
    /// It adds copies of them there, measured against the drawing as read (its blob decoded).
    Copy { read: &'l UnderlayLines },
}

/// One batch, so one Undo step, that moves the top-level objects `ids` of the drawing of
/// underlay `id`, whose lines as drawn now are `lines`, by `map` (a move, turn, mirror or
/// uniform scale), or adds copies of them so moved.
pub fn plan_underlay_object_transform(
    snapshot: &Snapshot,
    id: super::UnderlayId,
    lines: &UnderlayLines,
    ids: &[u32],
    map: &Affine,
    transform: ObjectTransform<'_>,
) -> Result<CommandBatch, UnderlayObjectError> {
    let underlay = snapshot
        .underlay(id)
        .ok_or(UnderlayObjectError::Plan(UnderlayPlanError::NotFound(id)))?;
    let objects = &lines.objects().objects;
    if objects.is_empty() {
        return Err(UnderlayObjectError::NoObjects);
    }
    if ids.is_empty() {
        return Err(UnderlayObjectError::Empty);
    }
    if !is_similarity(map) {
        return Err(UnderlayObjectError::InvalidMap);
    }
    let unique = ids.iter().copied().collect::<BTreeSet<_>>();
    let known = match transform {
        ObjectTransform::Copy { read } => {
            let maps = &[*map];
            return plan_underlay_object_copies(snapshot, id, (read, lines), &unique, maps);
        }
        ObjectTransform::Move { known } => known,
    };
    let mut edits = underlay.edits.clone();
    let mark = |id: u32| lines.elevation_mark(&underlay.edits, id, underlay.scale());
    let levels = unique.iter().all(|id| mark(*id).is_some());
    let index = ObjectIndex::new(lines);
    let mut outlines = Vec::new();
    for &object_id in &unique {
        let object = top_level(objects, object_id)?;
        if let Some((before, true)) = corners_of(&edits, &index, object, object_id) {
            let after = before.iter().map(|corner| apply(map, *corner)).collect();
            outlines.push((before, after));
        }
        let raised = (mark(object_id).filter(|_| levels)).and_then(|mark| mark.moved_alone(map));
        if let Some(raised) = raised {
            let raised = ReadDimension::Elevation(raised);
            redimension(&mut edits, object.added_by, object_id, raised)?;
            continue;
        }
        let mapped = current_object(&edits, object, object_id)?.transformed(map);
        if let Some(edit) = edits.retexted_objects.get_mut(&object_id) {
            *edit = edit.transformed(map);
        }
        for (past, edit) in super::retext::attribute_edits(&edits, objects, object_id, map) {
            edits.retexted_objects.insert(object_id + past, edit);
        }
        if let Some(hatch) = edits.rehatched_objects.get_mut(&object_id) {
            *hatch = hatch.transformed(map);
        }
        if let Some(added_by) = object.added_by {
            edits.added[super::index(added_by)] = mapped;
        } else {
            edits.place_read(object_id, &mapped);
        }
    }
    // A hatch moved itself is where it goes already.
    follow_boundaries(&mut edits, lines, &outlines, &unique, known, Some(map));
    let moved = Moved::Whole { map, ids: &unique };
    follow_dimensions(&mut edits, underlay, (lines, &index), &moved)?;
    Ok(with_edits(underlay, edits))
}

/// One batch, so one Undo step, that adds a copy of the top-level objects `ids` of the drawing
/// of underlay `id` for each of `maps` (moves, turns, mirrors or uniform scales); its lines
/// are `lines`: as read and as drawn now (R1223og-UL-G9).
pub fn plan_underlay_object_copies(
    snapshot: &Snapshot,
    id: super::UnderlayId,
    (read, lines): (&UnderlayLines, &UnderlayLines),
    ids: &BTreeSet<u32>,
    maps: &[Affine],
) -> Result<CommandBatch, UnderlayObjectError> {
    let underlay = snapshot
        .underlay(id)
        .ok_or(UnderlayObjectError::Plan(UnderlayPlanError::NotFound(id)))?;
    if ids.is_empty() || maps.is_empty() {
        return Err(UnderlayObjectError::Empty);
    }
    let source = (&underlay.edits, lines);
    super::paste::plan_copies(underlay, read, lines, source, ids, maps)
        .map(|edits| with_edits(underlay, edits))
}

/// What the top-level `object`, object `id` of a drawing drawn with `edits`, is now: the
/// object added, or the one read as a copy of it ([`current_read`]).
pub(super) fn current_object(
    edits: &UnderlayEdits,
    object: &UnderlayObject,
    id: u32,
) -> Result<AddedObject, UnderlayObjectError> {
    match object.added_by {
        Some(added_by) => (edits.added.get(super::index(added_by)).cloned())
            .ok_or(UnderlayObjectError::NotFound(id)),
        None => Ok(current_read(edits, id)),
    }
}

pub(super) const IDENTITY: Affine = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];

/// What the read object `id` is now, as a copy of it as read: moved, stretched or
/// reshaped.
pub(super) fn current_read(edits: &UnderlayEdits, id: u32) -> AddedObject {
    if let Some(dimension) = edits.redimensioned_objects.get(&id) {
        return AddedObject::Redimensioned {
            of: id,
            dimension: dimension.clone(),
        };
    }
    if let Some(points) = edits.reshaped_objects.get(&id) {
        return AddedObject::Reshaped {
            of: id,
            points_mm: points.clone(),
        };
    }
    match edits.map_of(id) {
        Some((map, true)) => AddedObject::Stretched { of: id, map },
        Some((map, false)) => AddedObject::Copy { of: id, map },
        None => AddedObject::Copy {
            of: id,
            map: IDENTITY,
        },
    }
}

impl UnderlayEdits {
    /// How many times larger than read the read object `id` is drawn: a dimension so scaled
    /// still shows the text its block was read with.
    pub(super) fn moved_scale(&self, id: u32) -> f64 {
        self.moved_objects
            .get(&id)
            .map_or(1.0, super::drawn::scale_of)
    }

    /// Puts the read object `id` where `now`, a copy of it ([`current_read`]), lies. Put
    /// back where it was read, by hand or by turns that add up to none, it is no edit, or
    /// the unchanged drawing was saved in a format older readers refuse (review 2026-10-29
    /// on test 05699e9).
    pub(super) fn place_read(&mut self, id: u32, now: &AddedObject) {
        if let AddedObject::Reshaped { points_mm, .. } = now {
            self.moved_objects.remove(&id);
            self.stretched_objects.remove(&id);
            self.reshaped_objects.insert(id, points_mm.clone());
            self.redimensioned_objects.remove(&id);
            return;
        }
        if let AddedObject::Redimensioned { dimension, .. } = now {
            self.moved_objects.remove(&id);
            self.stretched_objects.remove(&id);
            self.reshaped_objects.remove(&id);
            self.redimensioned_objects.insert(id, dimension.clone());
            return;
        }
        self.reshaped_objects.remove(&id);
        self.redimensioned_objects.remove(&id);
        match now {
            AddedObject::Stretched { map, .. } | AddedObject::Copy { map, .. }
                if is_identity(map) =>
            {
                self.moved_objects.remove(&id);
                self.stretched_objects.remove(&id);
            }
            AddedObject::Stretched { map, .. } => {
                self.moved_objects.remove(&id);
                self.stretched_objects.insert(id, *map);
            }
            AddedObject::Copy { map, .. } => {
                self.stretched_objects.remove(&id);
                self.moved_objects.insert(id, *map);
            }
            AddedObject::Drawn { .. }
            | AddedObject::Reshaped { .. }
            | AddedObject::Dimension { .. }
            | AddedObject::Redimensioned { .. }
            | AddedObject::Angular { .. }
            | AddedObject::Radial { .. }
            | AddedObject::Elevation { .. }
            | AddedObject::Leader { .. } => {}
        }
    }
}

/// Whether `map` leaves every point where it is, but for the rounding of the maps it was
/// composed of: within [`crate::tolerance::ROUNDING`] in its turn and scale, and within
/// [`crate::tolerance::ACCUMULATED_ROUNDING`] millimetres in its move.
fn is_identity(map: &Affine) -> bool {
    use crate::tolerance::{ACCUMULATED_ROUNDING, ROUNDING};
    map.iter().zip(IDENTITY).all(|(row, identity)| {
        (row[0] - identity[0]).abs() <= ROUNDING
            && (row[1] - identity[1]).abs() <= ROUNDING
            && row[2].abs() <= ACCUMULATED_ROUNDING
    })
}

/// Object `id` of `objects` when it is there and placed by none.
pub(super) fn top_level(
    objects: &[UnderlayObject],
    id: u32,
) -> Result<&UnderlayObject, UnderlayObjectError> {
    let object = objects
        .get(super::index(id))
        .filter(|object| !object.removed)
        .ok_or(UnderlayObjectError::NotFound(id))?;
    if let Some(mut parent) = object.parent {
        while let Some(up) = objects.get(super::index(parent)).and_then(|p| p.parent) {
            parent = up;
        }
        return Err(UnderlayObjectError::Placed { object: id, parent });
    }
    Ok(object)
}

pub(super) fn with_edits(underlay: &Underlay, edits: UnderlayEdits) -> CommandBatch {
    CommandBatch::new(vec![CanonicalCommand::upsert_underlay(Underlay {
        edits,
        ..underlay.clone()
    })])
}

/// The layer every DXF and DWG drawing has, whether its layer table lists it or not.
pub const DEFAULT_LAYER: &str = "0";

/// Whether something may be drawn on the layer `layer` of `underlay`: one of its layers, or
/// [`DEFAULT_LAYER`], which [`with_edits_on`] adds to a drawing that has nothing on it.
pub(super) fn drawable_layer(underlay: &Underlay, layer: &str) -> Result<(), UnderlayObjectError> {
    if layer == DEFAULT_LAYER || underlay.layers.iter().any(|known| known.name == layer) {
        Ok(())
    } else {
        Err(UnderlayObjectError::UnknownLayer(layer.to_owned()))
    }
}

/// [`with_edits`], with the layer `layer` added to the drawing's layers, shown, when it has
/// none of that name: so a drawing of no line on layer 0 is drawn on it (Peťo #16428
/// k44487: "the drawing has no layer \"0\"").
pub(super) fn with_edits_on(
    snapshot: &Snapshot,
    underlay: &Underlay,
    edits: UnderlayEdits,
    layer: &str,
) -> Result<CommandBatch, UnderlayObjectError> {
    with_edits_on_layers(snapshot, underlay, edits, &BTreeSet::from([layer]))
}

/// [`with_edits_on`] every layer of `named`.
pub(super) fn with_edits_on_layers(
    snapshot: &Snapshot,
    underlay: &Underlay,
    edits: UnderlayEdits,
    named: &BTreeSet<&str>,
) -> Result<CommandBatch, UnderlayObjectError> {
    let mut last = snapshot.tags().map(|tag| tag.id().0).max().unwrap_or(0);
    let mut layers = underlay.layers.clone();
    let mut commands = Vec::new();
    for name in named {
        if underlay.layers.iter().any(|known| known.name == **name) {
            continue;
        }
        last = last.checked_add(1).ok_or(UnderlayObjectError::Plan(
            UnderlayPlanError::IdSpaceExhausted,
        ))?;
        let tag = crate::document::TagId(last);
        layers.push(UnderlayLayer {
            name: (*name).to_owned(),
            tag,
        });
        commands.push(CanonicalCommand::CreateTag {
            id: tag,
            name: format!("{} · {name}", underlay.name),
            visible: true,
        });
    }
    commands.push(CanonicalCommand::upsert_underlay(Underlay {
        layers,
        edits,
        ..underlay.clone()
    }));
    Ok(CommandBatch::new(commands))
}
