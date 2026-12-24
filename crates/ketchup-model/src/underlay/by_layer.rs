//! What the objects of an underlay's drawing take from their layer (ByLayer), as AutoCAD
//! draws it: of each object read, whether its color, linetype and lineweight are its
//! layer's (group 62 missing or 256, 6 missing or BYLAYER, 370 missing or -1), and of each
//! layer the style that draws them. An object ByLayer moved to another layer in Kečup, or
//! set ByLayer there, is drawn in that layer's style; the Properties card says ByLayer and
//! the brush gives ByLayer (capability review 2026-12-09, run 1452). Kept in the blob from
//! version 11, written where an object takes something from a layer the drawing defines;
//! lines without either, and a blob before, know neither and are drawn as they were read.

use super::edits::UnderlayEdits;
use super::linetypes::BY_LAYER as LINETYPE_BY_LAYER;
use super::objects::UnderlayObjects;
use super::style::LineStyle;
use super::weights::BY_LAYER as WEIGHT_BY_LAYER;
use super::{
    Reader, UnderlayLines, UnderlayLinesBuilder, UnderlayLinesError, colors::ObjectColor, index,
    push_count,
};

/// The color is the layer's.
pub const COLOR: u8 = 1;
/// The linetype is the layer's.
pub const LINETYPE: u8 = 2;
/// The lineweight is the layer's.
pub const WEIGHT: u8 = 4;
pub(super) const ALL: u8 = COLOR | LINETYPE | WEIGHT;

impl UnderlayObjects {
    /// Which of [`COLOR`], [`LINETYPE`] and [`WEIGHT`] object `id` took from its layer as
    /// the drawing was read; none for an object added in Kečup or a blob before 11.
    #[must_use]
    pub fn read_by_layer(&self, id: u32) -> u8 {
        self.read_by_layer.get(index(id)).copied().unwrap_or(0)
    }

    /// The style layer `layer` (an index into [`Self::layers`]) draws what takes it ByLayer;
    /// `None` for a layer the drawing does not define, or a blob before 11.
    #[must_use]
    pub fn layer_style(&self, layer: u32) -> Option<&LineStyle> {
        self.layer_styles.get(index(layer))?.as_ref()
    }

    /// Whether an existing object takes a property from a layer the drawing defines.
    pub(super) fn knows_by_layer(&self) -> bool {
        (0u32..).zip(&self.objects).any(|(id, object)| {
            self.read_by_layer(id) != 0 && self.layer_style(object.layer).is_some()
        })
    }
}

impl UnderlayLinesBuilder {
    /// Keeps that object `object` takes `by_layer` ([`COLOR`], [`LINETYPE`], [`WEIGHT`])
    /// from its layer.
    pub fn set_read_by_layer(&mut self, object: u32, by_layer: u8) {
        let at = index(object);
        if at >= self.objects.read_by_layer.len() {
            self.objects.read_by_layer.resize(at + 1, 0);
        }
        self.objects.read_by_layer[at] = by_layer & ALL;
    }
}

impl UnderlayLines {
    /// Keeps the style each layer of the objects draws what takes it ByLayer, `style` of
    /// its name; where no object takes anything from a layer so known, nothing of it, as
    /// the blob keeps nothing of it then.
    pub fn set_layer_styles(&mut self, style: impl Fn(&str) -> Option<LineStyle>) {
        let objects = &mut self.objects;
        objects.layer_styles = objects.layers.iter().map(|name| style(name)).collect();
        if objects.knows_by_layer() {
            objects
                .read_by_layer
                .resize(objects.objects.len().max(objects.read_by_layer.len()), 0);
        } else {
            objects.layer_styles.clear();
            objects.read_by_layer.clear();
        }
    }

    /// A paste may be the first use of a styled layer. Keep its style in the object
    /// dictionary only, without creating a drawing layer, tag or object.
    pub(crate) fn keep_unused_layer_styles(
        &mut self,
        mut styles: std::collections::BTreeMap<String, LineStyle>,
    ) {
        let objects = &mut self.objects;
        for name in &objects.layers {
            if styles.is_empty() {
                return;
            }
            styles.remove(&name.to_ascii_uppercase());
        }
        for (name, style) in styles {
            objects.layer_styles.resize(objects.layers.len(), None);
            objects.layers.push(name);
            objects.layer_styles.push(Some(style));
        }
    }

    /// Draws each object ByLayer that `edits` set ByLayer or moved to another layer, and
    /// all it placed, in the style of the layer it is on now, where that layer's is known.
    pub(super) fn by_layer_restyled(&mut self, edits: &UnderlayEdits) {
        if self.objects.layer_styles.is_empty() {
            return;
        }
        let keys = (0u32..)
            .zip(&self.objects.objects)
            .map(|(id, object)| {
                let moved = edits.layered_objects.contains_key(&id);
                let read = self.objects.read_by_layer(id);
                let taken = |given: Option<bool>, flag: u8| match given {
                    Some(true) => flag,
                    Some(false) => 0,
                    None if moved => read & flag,
                    None => 0,
                };
                let linetype = edits.linetyped_objects.get(&id);
                let flags = taken(
                    edits
                        .colored_objects
                        .get(&id)
                        .map(|c| *c == ObjectColor::ByLayer),
                    COLOR,
                ) | taken(
                    linetype.map(|given| given.name.as_deref() == Some(LINETYPE_BY_LAYER)),
                    LINETYPE,
                ) | taken(
                    edits
                        .weighted_objects
                        .get(&id)
                        .map(|w| *w == WEIGHT_BY_LAYER),
                    WEIGHT,
                );
                let scale = linetype.map_or(1.0, |given| given.scale);
                (flags != 0 && self.objects.layer_style(object.layer).is_some()).then_some((
                    flags,
                    object.layer,
                    scale.to_bits(),
                ))
            })
            .collect::<Vec<_>>();
        let styles = self.objects.layer_styles.clone();
        self.restyled(
            |id| keys.get(index(id)).copied().flatten(),
            |style, (flags, layer, scale)| {
                let Some(Some(own)) = styles.get(index(layer)) else {
                    return style.clone();
                };
                let scale = f64::from_bits(scale);
                LineStyle {
                    color: if flags & COLOR == 0 {
                        style.color
                    } else {
                        own.color
                    },
                    weight_hmm: if flags & WEIGHT == 0 {
                        style.weight_hmm
                    } else {
                        own.weight_hmm
                    },
                    pattern_mm: if flags & LINETYPE == 0 {
                        style.pattern_mm.clone()
                    } else {
                        own.pattern_mm.iter().map(|length| length * scale).collect()
                    },
                    ..style.clone()
                }
            },
        );
    }
}

/// Writes what is ByLayer after the pattern unit of a blob of version 11: the flags of
/// each object, then of each layer whether its style is known and the style.
pub(super) fn encode(objects: &UnderlayObjects, bytes: &mut Vec<u8>) {
    push_count(bytes, objects.read_by_layer.len());
    bytes.extend_from_slice(&objects.read_by_layer);
    push_count(bytes, objects.layer_styles.len());
    for style in &objects.layer_styles {
        bytes.push(u8::from(style.is_some()));
        if let Some(style) = style {
            style.encode(bytes, false);
        }
    }
}

/// Reads what [`encode`] wrote into `objects`: no more flags than objects nor styles than
/// layers.
pub(super) fn decode(
    reader: &mut Reader<'_>,
    objects: &mut UnderlayObjects,
) -> Result<(), UnderlayLinesError> {
    let count = reader.count()?;
    if count > objects.objects.len() {
        return Err(UnderlayLinesError::InvalidObject);
    }
    let flags = reader.take(count, 1)?;
    if flags.iter().any(|flag| flag & !ALL != 0) {
        return Err(UnderlayLinesError::InvalidObject);
    }
    objects.read_by_layer = flags.to_vec();
    let count = reader.count()?;
    if count > objects.layers.len() {
        return Err(UnderlayLinesError::InvalidStyle);
    }
    let mut styles = Vec::with_capacity(count);
    for _ in 0..count {
        styles.push(match reader.take(1, 1)?[0] {
            0 => None,
            1 => Some(LineStyle::decode(reader, false)?),
            _ => return Err(UnderlayLinesError::InvalidStyle),
        });
    }
    objects.layer_styles = styles;
    Ok(())
}
