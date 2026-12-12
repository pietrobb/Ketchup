//! Objects of an underlay's drawing moved to another of its layers in Kečup (Peťo
//! 2026-12-08, bod 8): kept in [`UnderlayEdits::layered_objects`] by layer name, drawn on
//! that layer, so shown and hidden with it, and written back as their group 8. An insert
//! or dimension keeps its layer: what it places lies on layers of its own.

use std::collections::BTreeMap;

use super::edits::{IDENTITY, UnderlayEdits, UnderlayObjectError, top_level, with_edits};
use super::objects::UnderlayObject;
use super::{UnderlayId, UnderlayLayer, UnderlayLines, UnderlayPlanError, index};
use crate::document::{CommandBatch, Snapshot};

/// Whether `object` can be moved to another layer here: anything but an insert or a
/// dimension.
#[must_use]
pub fn takes_layer(object: &UnderlayObject) -> bool {
    !matches!(object.kind.name(), "INSERT" | "DIMENSION")
}

/// One batch, so one Undo step, that moves the top-level objects `ids` of the drawing of
/// underlay `id`, whose lines as drawn now are `lines`, to its layer `layer`. Inserts and
/// dimensions are passed over; refused when none of them can be moved, or for a layer the
/// drawing has not.
pub fn plan_underlay_layer(
    snapshot: &Snapshot,
    id: UnderlayId,
    lines: &UnderlayLines,
    ids: &[u32],
    layer: &str,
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
    if !underlay.layers.iter().any(|known| known.name == layer) {
        return Err(UnderlayObjectError::UnknownLayer(layer.to_owned()));
    }
    let mut edits = underlay.edits.clone();
    let mut moved = false;
    for object_id in ids {
        if takes_layer(top_level(objects, *object_id)?) {
            edits.layered_objects.insert(*object_id, layer.to_owned());
            moved = true;
        }
    }
    if !moved {
        return Err(UnderlayObjectError::NoObjectForLayer);
    }
    Ok(with_edits(underlay, edits))
}

/// Whether every layer an object is moved to is named.
pub(super) fn are_valid(edits: &UnderlayEdits) -> bool {
    edits
        .layered_objects
        .values()
        .all(|layer| !layer.is_empty())
}

impl UnderlayLines {
    /// Draws each object of `layered` not taken out on its layer, one of `layers`, the
    /// lines' layers; an object moved to a layer they do not name stays where it is.
    pub(super) fn relayered(&mut self, layered: &BTreeMap<u32, String>, layers: &[UnderlayLayer]) {
        let mut moving = Vec::new();
        for (id, name) in layered {
            let present = self
                .objects
                .objects
                .get(index(*id))
                .is_some_and(|object| !object.removed);
            let lines_layer = layers.iter().position(|known| known.name == *name);
            if let (true, Some(lines_layer)) = (present, lines_layer) {
                moving.push((*id, lines_layer, self.objects.layer_index(name)));
            }
        }
        if moving.is_empty() {
            return;
        }
        let children = self.children_index();
        let captured = moving
            .iter()
            .filter_map(|(id, lines_layer, object_layer)| {
                Some(
                    self.capture(*id, &children)?
                        .on_layer(*lines_layer, *object_layer),
                )
            })
            .collect::<Vec<_>>();
        let gone = self.with_children(|id| moving.iter().any(|(moved, ..)| *moved == id));
        self.cut(&gone);
        for captured in &captured {
            self.put(captured, &IDENTITY, true, None, false);
        }
    }
}
