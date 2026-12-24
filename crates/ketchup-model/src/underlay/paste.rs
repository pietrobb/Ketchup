//! Copies of objects of an underlay's drawing: each a copy of the object read, or of what
//! was drawn in Kečup, with the color, lineweight, linetype, layer, text and hatch change it
//! was given. What is copied may be of the drawing as it was earlier: a paste gives what was
//! copied, whatever was changed, taken out or undone since (R1223og-UL-2).

use std::collections::BTreeSet;

use super::edits::{
    UnderlayEdits, UnderlayObjectError, current_object, top_level, with_edits_on_layers,
};
use super::objects::Affine;
use super::{Underlay, UnderlayId, UnderlayLines, UnderlayPlanError};
use crate::document::{CommandBatch, Snapshot};

/// Objects of a drawing as they were when they were copied.
#[derive(Clone, Debug)]
pub struct CopiedObjects {
    pub underlay: Underlay,
    /// The lines of `underlay` as drawn then.
    pub lines: std::sync::Arc<UnderlayLines>,
    /// Top-level objects of `lines`.
    pub objects: BTreeSet<u32>,
}

impl CopiedObjects {
    /// Whether they can be pasted into `underlay` as copies of objects of its own drawing:
    /// it is the drawing they were copied from, read as it was.
    #[must_use]
    pub fn are_of(&self, underlay: &Underlay) -> bool {
        self.underlay.id == underlay.id
            && self.underlay.lines_sha256 == underlay.lines_sha256
            && self.underlay.offset_mm_bits == underlay.offset_mm_bits
    }
}

/// One batch, so one Undo step, that adds copies of `copied`, objects of the drawing of
/// underlay `id` ([`CopiedObjects::are_of`]), mapped by `map` from the lines as they were
/// then to those of the drawing now, whose lines as read are `read` and as drawn now `lines`.
/// A layer or linetype of theirs undone since comes back with them.
pub fn plan_underlay_object_paste(
    snapshot: &Snapshot,
    id: UnderlayId,
    read: &UnderlayLines,
    lines: &UnderlayLines,
    copied: &CopiedObjects,
    map: &Affine,
) -> Result<CommandBatch, UnderlayObjectError> {
    let underlay = (snapshot.underlay(id))
        .filter(|underlay| copied.are_of(underlay))
        .ok_or(UnderlayObjectError::Plan(UnderlayPlanError::NotFound(id)))?;
    if copied.objects.is_empty() {
        return Err(UnderlayObjectError::Empty);
    }
    let from = &copied.underlay.edits;
    let source = (from, copied.lines.as_ref());
    let mut edits = plan_copies(underlay, read, lines, source, &copied.objects, map)?;
    let mut layers = BTreeSet::new();
    for object in &copied.objects {
        let layer = (copied.lines.objects())
            .layer_name(top_level(&copied.lines.objects().objects, *object)?);
        if copied.underlay.layers.iter().any(|own| own.name == layer) {
            layers.insert(layer);
        }
        let named = from.linetyped_objects.get(object);
        let Some(name) = named.and_then(|given| given.name.as_ref()) else {
            continue;
        };
        let Some(linetype) = from.linetypes.get(name) else {
            continue;
        };
        let known = (edits.linetypes)
            .entry(name.clone())
            .or_insert_with(|| linetype.clone());
        if known != linetype {
            return Err(UnderlayObjectError::LinetypeDefinedOtherwise(name.clone()));
        }
    }
    with_edits_on_layers(snapshot, underlay, edits, &layers)
}

/// The edits of `underlay`, whose lines as read are `read` and as drawn now `lines`, with
/// copies of the top-level objects `ids` of `source`, lines of the same drawing as read and
/// the edits they are drawn with, mapped by `map`.
pub(super) fn plan_copies(
    underlay: &Underlay,
    read: &UnderlayLines,
    lines: &UnderlayLines,
    (from, drawn): (&UnderlayEdits, &UnderlayLines),
    ids: &BTreeSet<u32>,
    map: &Affine,
) -> Result<UnderlayEdits, UnderlayObjectError> {
    if !super::drawn::is_similarity(map) {
        return Err(UnderlayObjectError::InvalidMap);
    }
    let mut edits = underlay.edits.clone();
    let next = u32::try_from(lines.objects().objects.len()).unwrap_or(u32::MAX);
    super::weights::carry_to_copies(from, drawn, ids, map, &mut edits, next);
    for id in ids {
        let object = top_level(&drawn.objects().objects, *id)?;
        edits
            .added
            .push(current_object(from, object, *id)?.transformed(map));
    }
    // Measured as `Underlay::with_edits` measures them, against the lines as read: a copy of
    // a copy names the object read, which a removal leaves empty in the lines drawn now but
    // which it draws in full (review 2026-11-01 MD-100).
    let size = read.edited_size(&edits);
    if !size.fits() {
        return Err(UnderlayObjectError::TooLarge(size));
    }
    Ok(edits)
}
