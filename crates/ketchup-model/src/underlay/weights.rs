//! Lineweights given in Kečup to the lines, arcs, circles and polylines of an underlay's
//! drawing (Peťo 2026-12-08, bod 6): kept in [`UnderlayEdits::weighted_objects`] as group
//! 370 names them, drawn with them, and written back as their 370. Texts, dimensions,
//! fills and inserts keep theirs.
//!
//! ByLayer is written as such; drawn, an object set ByLayer takes its layer's weight
//! ([`super::by_layer`]), or keeps the one it was read with where the lines do not keep
//! the layers' (a blob before version 11).

use std::collections::{BTreeMap, BTreeSet};

use super::edits::{UnderlayEdits, UnderlayObjectError, top_level, with_edits};
use super::objects::UnderlayObject;
use super::style::LineStyle;
use super::{UnderlayId, UnderlayLines, UnderlayPlanError, index};
use crate::document::{CommandBatch, Snapshot};

/// Group 370's ByLayer: the weight of the object's layer.
pub const BY_LAYER: i16 = -1;

/// The weights group 370 names, in hundredths of a millimetre.
pub const LINEWEIGHTS_HMM: [i16; 24] = [
    0, 5, 9, 13, 15, 18, 20, 25, 30, 35, 40, 50, 53, 60, 70, 80, 90, 100, 106, 120, 140, 158, 200,
    211,
];

/// The weights offered to choose from, as Peťo asked (2026-12-08): 0.00 is drawn as thin
/// as a line can be.
pub const OFFERED_HMM: [i16; 11] = [0, 5, 9, 13, 15, 18, 25, 35, 50, 70, 100];

/// The kinds of object that take a lineweight.
const WEIGHED_KINDS: [&str; 7] = [
    "LINE",
    "ARC",
    "CIRCLE",
    "ELLIPSE",
    "SPLINE",
    "LWPOLYLINE",
    "POLYLINE",
];

/// Whether group 370 may hold `weight` for an entity: ByLayer or one of
/// [`LINEWEIGHTS_HMM`].
#[must_use]
pub fn is_lineweight(weight: i16) -> bool {
    weight == BY_LAYER || LINEWEIGHTS_HMM.contains(&weight)
}

/// Whether `object` is a line, arc, circle, ellipse, spline or polyline, which takes a
/// lineweight.
#[must_use]
pub fn takes_lineweight(object: &UnderlayObject) -> bool {
    WEIGHED_KINDS.contains(&object.kind.name())
}

/// One batch, so one Undo step, that gives the top-level objects `ids` of the drawing of
/// underlay `id`, whose lines as drawn now are `lines`, the lineweight `weight` (group
/// 370: hundredths of a millimetre or [`BY_LAYER`]). Those that take none (texts,
/// dimensions, fills, inserts) are passed over; refused when none of them takes one.
pub fn plan_underlay_lineweight(
    snapshot: &Snapshot,
    id: UnderlayId,
    lines: &UnderlayLines,
    ids: &[u32],
    weight: i16,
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
    if !is_lineweight(weight) {
        return Err(UnderlayObjectError::InvalidLineweight(weight));
    }
    let mut edits = underlay.edits.clone();
    let mut weighed = false;
    for object_id in ids {
        if takes_lineweight(top_level(objects, *object_id)?) {
            edits.weighted_objects.insert(*object_id, weight);
            weighed = true;
        }
    }
    if !weighed {
        return Err(UnderlayObjectError::NoLineToWeigh);
    }
    Ok(with_edits(underlay, edits))
}

/// Gives in `edits` the copies about to be added of the top-level objects `copied` of
/// `lines`, drawn with `from`, in that order and mapped by `map`, the lineweight, linetype,
/// color, layer, text and hatch change given in `from` to what they copy: the copies take
/// the ids from `next` on, each as many as its object is with all it placed.
pub(super) fn carry_to_copies(
    from: &UnderlayEdits,
    lines: &UnderlayLines,
    copied: &BTreeSet<u32>,
    map: &super::objects::Affine,
    edits: &mut UnderlayEdits,
    mut next: u32,
) {
    let objects = &lines.objects().objects;
    let attribute_edited = (from.retexted_objects.keys())
        .filter_map(|id| objects.get(index(*id))?.parent)
        .any(|parent| copied.contains(&parent));
    if !attribute_edited
        && !copied.iter().any(|id| {
            from.weighted_objects.contains_key(id)
                || from.linetyped_objects.contains_key(id)
                || from.colored_objects.contains_key(id)
                || from.layered_objects.contains_key(id)
                || from.retexted_objects.contains_key(id)
                || from.rehatched_objects.contains_key(id)
        })
    {
        return;
    }
    let mut sizes = BTreeMap::<u32, u32>::new();
    let mut tops = vec![u32::MAX; objects.len()];
    for (at, object) in objects.iter().enumerate() {
        let top = match object.parent {
            Some(parent) => tops.get(index(parent)).copied().unwrap_or(u32::MAX),
            None => u32::try_from(at).unwrap_or(u32::MAX),
        };
        tops[at] = top;
        if copied.contains(&top) {
            *sizes.entry(top).or_default() += 1;
        }
    }
    for id in copied {
        if let Some(&weight) = from.weighted_objects.get(id) {
            edits.weighted_objects.insert(next, weight);
        }
        if let Some(linetype) = from.linetyped_objects.get(id) {
            edits.linetyped_objects.insert(next, linetype.clone());
        }
        if let Some(&color) = from.colored_objects.get(id) {
            edits.colored_objects.insert(next, color);
        }
        if let Some(layer) = from.layered_objects.get(id) {
            edits.layered_objects.insert(next, layer.clone());
        }
        if let Some(edit) = from.retexted_objects.get(id) {
            edits.retexted_objects.insert(next, edit.transformed(map));
        }
        if let Some(hatch) = from.rehatched_objects.get(id) {
            edits.rehatched_objects.insert(next, hatch.transformed(map));
        }
        for (past, edit) in super::retext::attribute_edits(from, objects, *id, map) {
            edits
                .retexted_objects
                .insert(next.saturating_add(past), edit);
        }
        // A dimension drawn anew is one object, whatever its block placed.
        let anew = from.redimensioned_objects.contains_key(id);
        let size = sizes.get(id).copied().filter(|_| !anew);
        next = next.saturating_add(size.unwrap_or(1));
    }
}

impl UnderlayLines {
    /// Draws each object of `weights` not taken out, and all it placed, with its lineweight;
    /// one set ByLayer keeps its own.
    pub(super) fn reweighed(&mut self, weights: &BTreeMap<u32, i16>) {
        self.restyled(
            |id| {
                weights
                    .get(&id)
                    .and_then(|weight| u16::try_from(*weight).ok())
            },
            |style, weight_hmm| LineStyle {
                weight_hmm,
                ..style.clone()
            },
        );
    }

    /// Draws each object `own` gives a key, not taken out, and all it placed, in the style
    /// `make` makes of the one each of its polylines has and that key.
    pub(super) fn restyled<K: Copy + Ord>(
        &mut self,
        own: impl Fn(u32) -> Option<K>,
        make: impl Fn(&LineStyle, K) -> LineStyle,
    ) {
        let mut of_object = Vec::<Option<K>>::with_capacity(self.objects.objects.len());
        for (at, object) in self.objects.objects.iter().enumerate() {
            let placed_by = object
                .parent
                .and_then(|parent| of_object.get(index(parent)).copied().flatten());
            of_object.push(u32::try_from(at).ok().and_then(&own).or(placed_by));
        }
        if of_object.iter().all(Option::is_none) {
            return;
        }
        // An object with no style of its own draws in the first, or in `CONTINUOUS` when
        // there is none: that one is kept first.
        if self.styles.is_empty() {
            self.styles.push(super::style::CONTINUOUS.clone());
        }
        let mut restyled = BTreeMap::<(u32, K), u32>::new();
        for (object, key) in self.objects.objects.iter().zip(of_object) {
            let Some(key) = key.filter(|_| !object.removed) else {
                continue;
            };
            for part in &object.parts {
                let Some(layer) = self.layers.get_mut(index(part.layer)) else {
                    continue;
                };
                let mut restyle = |style: u32| {
                    *restyled.entry((style, key)).or_insert_with(|| {
                        let made = make(
                            self.styles
                                .get(index(style))
                                .unwrap_or(&super::style::CONTINUOUS),
                            key,
                        );
                        self.styles.push(made);
                        u32::try_from(self.styles.len() - 1).unwrap_or(u32::MAX)
                    })
                };
                // Its texts and fills are drawn in their style's color too (bod 16).
                let texts = index(part.texts.start).min(layer.texts.len())
                    ..index(part.texts.end).min(layer.texts.len());
                for text in &mut layer.texts[texts] {
                    text.style = restyle(text.style);
                }
                let fills = index(part.fills.start).min(layer.fills.len())
                    ..index(part.fills.end).min(layer.fills.len());
                for fill in &mut layer.fills[fills] {
                    fill.style = restyle(fill.style);
                }
                let (start, end) = (index(part.points.start), index(part.points.end));
                let first = layer
                    .ends
                    .partition_point(|&polyline_end| polyline_end <= start);
                for polyline in first..layer.ends.len() {
                    let polyline_start = polyline.checked_sub(1).map_or(0, |at| layer.ends[at]);
                    if polyline_start >= end {
                        break;
                    }
                    layer.styles[polyline] = restyle(layer.styles[polyline]);
                }
            }
        }
    }
}
