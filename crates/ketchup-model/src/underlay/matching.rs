//! The brush (Štetec, Peťo 2026-12-08, bod 16): objects of an underlay's drawing take the
//! layer, color, linetype and lineweight of one of its objects, the source, as the
//! Properties card shows them. A color, linetype or lineweight the source has as it was
//! read is the target's as it was read again. An insert or dimension keeps its layer, and
//! only a line, arc, circle or polyline takes a color, linetype or lineweight here.

use std::collections::BTreeMap;

use super::edits::{UnderlayObjectError, top_level, with_edits};
use super::layering::takes_layer;
use super::weights::takes_lineweight;
use super::{UnderlayId, UnderlayLines, UnderlayPlanError};
use crate::document::{CommandBatch, Snapshot};

/// `value` given to `id` in `given`, or what it was read with for `None`.
fn give<T>(given: &mut BTreeMap<u32, T>, id: u32, value: Option<T>) {
    match value {
        Some(value) => given.insert(id, value),
        None => given.remove(&id),
    };
}

/// One batch, so one Undo step, that gives the top-level objects `targets` of the drawing
/// of underlay `id`, whose lines as drawn now are `lines`, the layer, color, linetype and
/// lineweight of its top-level object `source`. The source among them is passed over;
/// refused when none of them changes.
pub fn plan_underlay_match(
    snapshot: &Snapshot,
    id: UnderlayId,
    lines: &UnderlayLines,
    source: u32,
    targets: &[u32],
) -> Result<CommandBatch, UnderlayObjectError> {
    let underlay = snapshot
        .underlay(id)
        .ok_or(UnderlayObjectError::Plan(UnderlayPlanError::NotFound(id)))?;
    let objects = &lines.objects().objects;
    if objects.is_empty() {
        return Err(UnderlayObjectError::NoObjects);
    }
    if targets.is_empty() {
        return Err(UnderlayObjectError::Empty);
    }
    let from = top_level(objects, source)?;
    let layer = lines.objects().layer_name(from);
    let layered = takes_layer(from) && underlay.layers.iter().any(|known| known.name == layer);
    let styled = takes_lineweight(from);
    let before = &underlay.edits;
    let mut edits = before.clone();
    for target in targets.iter().copied().filter(|target| *target != source) {
        let object = top_level(objects, target)?;
        if layered && takes_layer(object) && lines.objects().layer_name(object) != layer {
            edits.layered_objects.insert(target, layer.to_owned());
        }
        if styled && takes_lineweight(object) {
            give(
                &mut edits.colored_objects,
                target,
                before.colored_objects.get(&source).copied(),
            );
            give(
                &mut edits.weighted_objects,
                target,
                before.weighted_objects.get(&source).copied(),
            );
            give(
                &mut edits.linetyped_objects,
                target,
                before.linetyped_objects.get(&source).cloned(),
            );
        }
    }
    if edits == *before {
        return Err(UnderlayObjectError::NothingToMatch);
    }
    Ok(with_edits(underlay, edits))
}
