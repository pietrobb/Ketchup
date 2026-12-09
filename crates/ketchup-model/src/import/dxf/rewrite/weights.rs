//! The lineweights given in Kečup ([`UnderlayEdits::weighted_objects`]) written as group
//! 370 of the entities' own records, kept or added: one the record has is set, else one
//! is put where AutoCAD writes it, after the layer, linetype and color of its AcDbEntity
//! groups. The linetypes given ([`super::linetypes`]) are written with them.

use std::collections::BTreeSet;

use super::{Drawing, DxfEditRefusal, EditedDxfError, Frame};
use crate::underlay::edits::UnderlayEdits;

/// The groups of an AcDbEntity that come before its 370.
const BEFORE_WEIGHT: [i32; 5] = [8, 6, 62, 67, 420];

impl Drawing<'_> {
    /// Gives the read entities of `edits.weighted_objects` and `edits.linetyped_objects`
    /// (ids below `read_count`), not taken out, their 370, 6 and 48: each one `replaced` as
    /// it is written, or else as the file has it.
    pub(super) fn style_read(
        &self,
        edits: &UnderlayEdits,
        frame: &Frame,
        read_count: u32,
        entity_of: &dyn Fn(u32) -> Result<usize, EditedDxfError>,
        replaced: &mut [Option<Option<Vec<u8>>>],
    ) -> Result<(), EditedDxfError> {
        let styled = (edits.weighted_objects.keys())
            .chain(edits.linetyped_objects.keys())
            .filter(|id| **id < read_count && !edits.removed_objects.contains(id))
            .copied()
            .collect::<BTreeSet<_>>();
        for object in styled {
            let entity = entity_of(object)?;
            let bytes = match &replaced[entity] {
                Some(None) => continue,
                Some(Some(bytes)) => bytes.clone(),
                None => {
                    let pairs = &self.entities[entity].pairs;
                    let range = self.pairs[pairs.start].start()..self.pairs[pairs.end - 1].end();
                    self.source[range].to_vec()
                }
            };
            replaced[entity] = Some(Some(self.styled(object, bytes, edits, frame)?));
        }
        Ok(())
    }

    /// `entity`, the records of object `object` as written, with the lineweight and
    /// linetype `edits` give it, if any.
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
        match edits.linetyped_objects.get(&object) {
            Some(linetype) => self.linetyped(object, &entity, linetype, edits, frame),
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
}
