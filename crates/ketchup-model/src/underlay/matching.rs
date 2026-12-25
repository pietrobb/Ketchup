//! The brush (Štetec, Peťo 2026-12-08, bod 16): objects of an underlay's drawing take the
//! layer, color, linetype and lineweight of one of its objects, the source, as the
//! Properties card shows them. A color, linetype or lineweight the source has as it was
//! read is given as it is drawn ([`super::drawn_style`]) to a target that has another,
//! ByLayer where the source takes it from its layer, so the target then follows its
//! layer too (run 1452); a pattern no linetype known draws is not given. An insert or dimension keeps its layer.
//!
//! As AutoCAD's MATCHPROP (Peťo #16428 k44459, bod 16): every kind of object but an insert
//! takes the color and lineweight, and all but an insert or a hatch, whose pattern draws its
//! own dashes, the linetype. Between objects of one kind their own goes too: a hatch takes
//! the source's pattern, scale and angle, a text its height and face, a dimension its style.

use super::drawn_style::drawn_style;
use super::edits::{UnderlayObjectError, top_level, with_edits};
use super::hatch_pattern::HatchPattern;
use super::layering::takes_layer;
use super::linetypes::{ObjectLinetype, standard_linetypes};
use super::object_query::ObjectIndex;
use super::objects::UnderlayObject;
use super::read_dimension::{ReadDimension, redimension};
use super::rehatch::{hatch_of, is_hatch, is_kept_as_read};
use super::retext::{in_read_font, is_text, text_edit_of};
use super::weights::is_lineweight;
use super::{UnderlayId, UnderlayLines, UnderlayPlanError};
use crate::document::{CommandBatch, Snapshot};

/// Whether `object` takes a color and lineweight from the brush: all but an insert.
fn takes_style(object: &UnderlayObject) -> bool {
    object.kind.name() != "INSERT"
}

/// Whether `object` takes a linetype from the brush: all but an insert or a hatch.
fn takes_linetype(object: &UnderlayObject) -> bool {
    takes_style(object) && !is_hatch(object)
}

/// One batch, so one Undo step, that gives the top-level objects `targets` of the drawing
/// of underlay `id`, whose lines as drawn now are `lines`, the layer, color, linetype and
/// lineweight of its top-level object `source`, and what a target of its kind has of its
/// own (hatch patterns `known` as the Hatch card offers them). The source among them is
/// passed over; refused when none of them changes.
pub fn plan_underlay_match(
    snapshot: &Snapshot,
    id: UnderlayId,
    lines: &UnderlayLines,
    source: u32,
    targets: &[u32],
    known: &[HatchPattern],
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
    let styled = takes_style(from);
    let before = &underlay.edits;
    // One in a pattern of no lines kept has none to give.
    let source_hatch = hatch_of(lines, before, source, known)
        .filter(|hatch| is_hatch(from) && !is_kept_as_read(from, hatch));
    let source_text = text_edit_of(lines, before, source).filter(|_| is_text(from));
    let source_dimension = lines.linear_dimension(before, source);
    let mut edits = before.clone();
    let index = ObjectIndex::new(lines);
    let standard = standard_linetypes();
    let drawn = |id: u32| {
        let known = (before.linetypes.iter())
            .map(|(name, linetype)| (name.as_str(), linetype))
            .chain(standard.iter().map(|(name, linetype)| (*name, linetype)));
        drawn_style(lines, before, &index, id, known)
    };
    let source_drawn = drawn(source);
    for target in targets.iter().copied().filter(|target| *target != source) {
        let object = top_level(objects, target)?;
        if layered && takes_layer(object) && lines.objects().layer_name(object) != layer {
            edits.layered_objects.insert(target, layer.to_owned());
        }
        if let Some(from) = &source_hatch
            && is_hatch(object)
            && let Some(hatch) = hatch_of(lines, before, target, known)
        {
            let matched = super::rehatch::Hatch {
                pattern: from.pattern.clone(),
                scale: from.scale,
                angle_deg: from.angle_deg,
                ..hatch.clone()
            };
            if matched != hatch && matched.is_valid() && matched.dashes().is_ok() {
                edits.rehatched_objects.insert(target, matched);
            }
        }
        if let Some(from) = &source_text
            && is_text(object)
            && lines.leader(before, target).is_none()
            && let Some(text) = text_edit_of(lines, before, target)
        {
            let matched = super::retext::TextEdit {
                height_mm: from.height_mm,
                font: from.font,
                bold: from.bold,
                italic: from.italic,
                ..text.clone()
            };
            if matched != text && matched.is_valid() {
                (edits.retexted_objects).insert(target, in_read_font(lines, target, matched));
            }
        }
        if let Some(from) = &source_dimension
            && let Some(dimension) = lines.linear_dimension(before, target)
        {
            // How it looks, not the number it shows: a detail's scale stays the detail's.
            let matched = super::dimension::LinearDimension {
                style: super::dimension::DimensionStyle {
                    decimals: dimension.style.decimals,
                    value: dimension.style.value,
                    ..from.style
                },
                ..dimension.clone()
            };
            if matched != dimension && matched.is_valid() {
                let matched = ReadDimension::Linear(matched);
                redimension(&mut edits, underlay, lines, target, matched)?;
            }
        }
        if !(styled && takes_style(object)) {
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
        if !takes_linetype(object) {
            continue;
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
