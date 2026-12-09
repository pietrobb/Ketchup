//! The brush (Štetec, Peťo 2026-12-08, bod 16): objects of an underlay's drawing take the
//! layer, color, linetype and lineweight of one of its objects, the source, as the
//! Properties card shows them. A color, linetype or lineweight the source has as it was
//! read is given as it is drawn ([`super::drawn_style`]) to a target that has another,
//! ByLayer where the source takes it from its layer, so the target then follows its
//! layer too (run 1452); a pattern no linetype known draws is not given. An insert or dimension keeps its layer,
//! and only a line, arc, circle or polyline takes a color, linetype or lineweight here.

use super::drawn_style::drawn_style;
use super::edits::{UnderlayObjectError, top_level, with_edits};
use super::layering::takes_layer;
use super::linetypes::{ObjectLinetype, standard_linetypes};
use super::object_query::ObjectIndex;
use super::weights::{is_lineweight, takes_lineweight};
use super::{UnderlayId, UnderlayLines, UnderlayPlanError};
use crate::document::{CommandBatch, Snapshot};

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
    let index = ObjectIndex::new(lines);
    let standard = standard_linetypes();
    let drawn = |id: u32| {
        let known = (before.linetypes.iter())
            .map(|(name, linetype)| (name.as_str(), linetype))
            .chain(standard.iter().map(|(name, linetype)| (*name, linetype)));
        drawn_style(lines, &index, id, known)
    };
    let source_drawn = drawn(source);
    for target in targets.iter().copied().filter(|target| *target != source) {
        let object = top_level(objects, target)?;
        if layered && takes_layer(object) && lines.objects().layer_name(object) != layer {
            edits.layered_objects.insert(target, layer.to_owned());
        }
        if !(styled && takes_lineweight(object)) {
            continue;
        }
        // What the source was given in Kečup, else what it was read with (ByLayer where it
        // takes it from its layer) where the target has otherwise, as given or read.
        let target_drawn = drawn(target);
        let target_drawn = target_drawn.as_ref();
        let target_color =
            (before.colored_objects.get(&target).copied()).or_else(|| Some(target_drawn?.color));
        if let Some(color) = before.colored_objects.get(&source) {
            edits.colored_objects.insert(target, *color);
        } else if let Some(drawn) = &source_drawn
            && target_color != Some(drawn.color)
        {
            edits.colored_objects.insert(target, drawn.color);
        }
        let target_weight =
            (before.weighted_objects.get(&target).copied()).or_else(|| Some(target_drawn?.weight));
        if let Some(weight) = before.weighted_objects.get(&source) {
            edits.weighted_objects.insert(target, *weight);
        } else if let Some(drawn) = &source_drawn
            && is_lineweight(drawn.weight)
            && target_weight != Some(drawn.weight)
        {
            edits.weighted_objects.insert(target, drawn.weight);
        }
        let target_linetype = match before.linetyped_objects.get(&target) {
            Some(given) => given.name.clone(),
            None => target_drawn.and_then(|target| target.linetype.clone()),
        };
        if let Some(linetype) = before.linetyped_objects.get(&source) {
            edits.linetyped_objects.insert(target, linetype.clone());
        } else if let Some(name) = (source_drawn.as_ref())
            .and_then(|drawn| drawn.linetype.clone())
            .filter(|name| target_linetype.as_ref() != Some(name))
        {
            if let Some((_, definition)) = (standard.iter())
                .find(|(standard, _)| *standard == name && !before.linetypes.contains_key(&name))
            {
                edits.linetypes.insert(name.clone(), definition.clone());
            }
            let linetype = ObjectLinetype {
                name: Some(name),
                scale: 1.0,
            };
            edits.linetyped_objects.insert(target, linetype);
        }
    }
    if edits == *before {
        return Err(UnderlayObjectError::NothingToMatch);
    }
    Ok(with_edits(underlay, edits))
}
