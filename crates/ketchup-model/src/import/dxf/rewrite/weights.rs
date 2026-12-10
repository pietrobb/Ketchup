//! The lineweights given in Kečup ([`UnderlayEdits::weighted_objects`]) written as group
//! 370 of the entities' own records, kept or added: one the record has is set, else one
//! is put where AutoCAD writes it, after the layer, linetype and color of its AcDbEntity
//! groups. The linetypes given ([`super::linetypes`]) are written with them, and the colors
//! given ([`UnderlayEdits::colored_objects`]) as groups 62 and 420.

use std::collections::BTreeSet;

use super::{Drawing, DxfEditRefusal, EditedDxfError, Frame, pairs};
use crate::underlay::colors::ObjectColor;
use crate::underlay::edits::UnderlayEdits;
use crate::underlay::objects::UnderlayObject;
use crate::underlay::retext::{attribute_ids, placing_insert};

/// The groups of an AcDbEntity that come before its 370.
const BEFORE_WEIGHT: [i32; 5] = [8, 6, 62, 67, 420];
/// The groups of an AcDbEntity that come before its 62.
const BEFORE_COLOR: [i32; 4] = [67, 410, 8, 6];
/// The groups of an AcDbEntity that come before its 420.
const BEFORE_TRUE_COLOR: [i32; 6] = [67, 410, 8, 6, 62, 370];

impl Drawing<'_> {
    /// Gives the read entities of `edits.weighted_objects`, `edits.linetyped_objects` and
    /// `edits.colored_objects` (ids below `read_count`), not taken out, their 370, 6, 48, 62
    /// and 420: each one `replaced` as
    /// it is written, or else as the file has it.
    pub(super) fn style_read(
        &self,
        edits: &UnderlayEdits,
        frame: &Frame,
        objects: &[UnderlayObject],
        entity_of: &dyn Fn(u32) -> Result<usize, EditedDxfError>,
        replaced: &mut [Option<Option<Vec<u8>>>],
    ) -> Result<(), EditedDxfError> {
        let read_count = u32::try_from(objects.len()).unwrap_or(u32::MAX);
        // An attribute changed is written in its insert's entity, below.
        let attributes = (edits.retexted_objects.keys())
            .filter(|id| **id < read_count)
            .filter_map(|id| placing_insert(objects, *id))
            .filter(|insert| !edits.removed_objects.contains(insert))
            .collect::<BTreeSet<_>>();
        let styled = (edits.weighted_objects.keys())
            .chain(edits.linetyped_objects.keys())
            .chain(edits.colored_objects.keys())
            .chain(edits.layered_objects.keys())
            .chain(edits.retexted_objects.keys())
            .chain(edits.rehatched_objects.keys())
            .filter(|id| **id < read_count && !edits.removed_objects.contains(id))
            .filter(|id| placing_insert(objects, **id).is_none())
            .copied()
            .collect::<BTreeSet<_>>();
        let written = |replaced: &[Option<Option<Vec<u8>>>], entity: usize| match &replaced[entity]
        {
            Some(None) => None,
            Some(Some(bytes)) => Some(bytes.clone()),
            None => {
                let pairs = &self.entities[entity].pairs;
                let range = self.pairs[pairs.start].start()..self.pairs[pairs.end - 1].end();
                Some(self.source[range].to_vec())
            }
        };
        for object in styled {
            let entity = entity_of(object)?;
            let Some(bytes) = written(replaced, entity) else {
                continue;
            };
            replaced[entity] = Some(Some(self.styled(object, bytes, edits, frame)?));
        }
        for insert in attributes {
            let entity = entity_of(insert)?;
            let Some(bytes) = written(replaced, entity) else {
                continue;
            };
            let ids = attribute_ids(objects, insert);
            let edit_of = |nth: usize| edits.retexted_objects.get(ids.get(nth)?);
            replaced[entity] = Some(Some(self.attributes_retexted(&bytes, edit_of, frame)?));
        }
        Ok(())
    }

    /// `entity`, the records of a copy of read insert `of` whose first object is `copy`,
    /// with the changes of the copy's attributes (capability review 1496): they are as many
    /// objects past it as the insert's are past the insert.
    pub(super) fn copied_attributes(
        &self,
        entity: Vec<u8>,
        objects: &[UnderlayObject],
        of: u32,
        copy: u32,
        edits: &UnderlayEdits,
        frame: &Frame,
    ) -> Result<Vec<u8>, EditedDxfError> {
        let ids = attribute_ids(objects, of);
        let edit_of = |nth: usize| {
            let id = copy.checked_add(ids.get(nth)?.checked_sub(of)?)?;
            edits.retexted_objects.get(&id)
        };
        if (0..ids.len()).all(|nth| edit_of(nth).is_none()) {
            return Ok(entity);
        }
        self.attributes_retexted(&entity, edit_of, frame)
    }

    /// `entity`, the records of object `object` as written, with the lineweight, linetype,
    /// color, layer (group 8, which every entity has), text ([`super::retext`]) and hatch
    /// ([`super::rehatch`]) `edits` give it, if any.
    pub(super) fn styled(
        &self,
        object: u32,
        entity: Vec<u8>,
        edits: &UnderlayEdits,
        frame: &Frame,
    ) -> Result<Vec<u8>, EditedDxfError> {
        let entity = match edits.weighted_objects.get(&object) {
            Some(&weight) => self.weighed(object, &entity, weight)?,
            None => entity,
        };
        let entity = match edits.colored_objects.get(&object) {
            Some(&color) => self.colored(&entity, color)?,
            None => entity,
        };
        let entity = match edits.layered_objects.get(&object) {
            Some(layer) => self.with_group(&entity, 8, &self.name(layer), &[])?,
            None => entity,
        };
        let entity = match edits.linetyped_objects.get(&object) {
            Some(linetype) => self.linetyped(object, &entity, linetype, edits, frame)?,
            None => entity,
        };
        let entity = match edits.retexted_objects.get(&object) {
            Some(edit) => self.retexted(object, &entity, edit, frame)?,
            None => entity,
        };
        match edits.rehatched_objects.get(&object) {
            Some(hatch) => self.rehatched(object, &entity, hatch, frame),
            None => Ok(entity),
        }
    }

    /// `entity`, the records of object `object` as written, with the 370 of its first
    /// record `weight`. Refused in a drawing before DXF 2000, which has no lineweights.
    fn weighed(&self, object: u32, entity: &[u8], weight: i16) -> Result<Vec<u8>, EditedDxfError> {
        if !self.lineweights {
            return Err(DxfEditRefusal::LineweightBeforeDxf2000 { object }.into());
        }
        self.with_group(entity, 370, weight.to_string().as_bytes(), &BEFORE_WEIGHT)
    }

    /// `entity`, the records of an object as written, with the 62 of its first record
    /// `color`'s index and its 420 the true color, if any: none for ByLayer or an index,
    /// and none in a drawing before DXF 2004, which has no true colors.
    fn colored(&self, entity: &[u8], color: ObjectColor) -> Result<Vec<u8>, EditedDxfError> {
        let indexed = self.with_group(
            entity,
            62,
            color.index().to_string().as_bytes(),
            &BEFORE_COLOR,
        )?;
        match color {
            ObjectColor::True([red, green, blue]) if self.true_colors => {
                let value = u32::from_be_bytes([0, red, green, blue]);
                self.with_group(
                    &indexed,
                    420,
                    value.to_string().as_bytes(),
                    &BEFORE_TRUE_COLOR,
                )
            }
            _ => without_group(&indexed, 420),
        }
    }
}

/// `entity` without the group `code` of its first record, if it has one.
pub(super) fn without_group(entity: &[u8], code: i32) -> Result<Vec<u8>, EditedDxfError> {
    let pairs = pairs(entity)?;
    let record_end = (pairs.iter().skip(1))
        .position(|pair| pair.code == 0)
        .map_or(pairs.len(), |at| at + 1);
    Ok(
        match pairs[..record_end].iter().find(|pair| pair.code == code) {
            Some(own) => [&entity[..own.start()], &entity[own.end()..]].concat(),
            None => entity.to_vec(),
        },
    )
}
