//! The lineweights given in Kečup ([`UnderlayEdits::weighted_objects`]) written as group
//! 370 of the entities' own records, kept or added: one the record has is set, else one
//! is put where AutoCAD writes it, after the layer, linetype and color of its AcDbEntity
//! groups.

use super::{Drawing, DxfEditRefusal, EditedDxfError, pairs};
use crate::underlay::edits::UnderlayEdits;

/// The groups of an AcDbEntity that come before its 370.
const BEFORE_WEIGHT: [i32; 5] = [8, 6, 62, 67, 420];

impl Drawing<'_> {
    /// Gives the read entities of `edits.weighted_objects` (ids below `read_count`), not
    /// taken out, their 370: each one `replaced` as it is written, or else as the file has
    /// it. Refused in a drawing before DXF 2000, which has no lineweights.
    pub(super) fn weigh_read(
        &self,
        edits: &UnderlayEdits,
        read_count: u32,
        entity_of: &dyn Fn(u32) -> Result<usize, EditedDxfError>,
        replaced: &mut [Option<Option<Vec<u8>>>],
    ) -> Result<(), EditedDxfError> {
        let weighed = (edits.weighted_objects.iter())
            .filter(|(id, _)| **id < read_count && !edits.removed_objects.contains(id));
        for (&object, &weight) in weighed {
            let entity = entity_of(object)?;
            let written = match &replaced[entity] {
                Some(None) => continue,
                Some(Some(bytes)) => self.weighed(object, bytes, weight)?,
                None => {
                    let pairs = &self.entities[entity].pairs;
                    let range = self.pairs[pairs.start].start()..self.pairs[pairs.end - 1].end();
                    self.weighed(object, &self.source[range], weight)?
                }
            };
            replaced[entity] = Some(Some(written));
        }
        Ok(())
    }

    /// `entity`, the records of object `object` as written, with the 370 of its first
    /// record `weight`.
    pub(super) fn weighed(
        &self,
        object: u32,
        entity: &[u8],
        weight: i16,
    ) -> Result<Vec<u8>, EditedDxfError> {
        if !self.lineweights {
            return Err(DxfEditRefusal::LineweightBeforeDxf2000 { object }.into());
        }
        let pairs = pairs(entity)?;
        let record_end = (pairs.iter().skip(1))
            .position(|pair| pair.code == 0)
            .map_or(pairs.len(), |at| at + 1);
        let record = &pairs[..record_end];
        let mut value = weight.to_string().into_bytes();
        value.extend_from_slice(self.eol);
        let mut out = Vec::with_capacity(entity.len() + 16);
        if let Some(own) = record.iter().find(|pair| pair.code == 370) {
            out.extend_from_slice(&entity[..own.value().start]);
            out.extend_from_slice(&value);
            out.extend_from_slice(&entity[own.end()..]);
            return Ok(out);
        }
        // After the last group of its AcDbEntity that comes before 370, or its handle and
        // owner where it names none of them.
        let entity_groups = record
            .iter()
            .position(|pair| pair.code == 100)
            .map_or(0, |at| at + 1);
        let entity_end = (record.iter().skip(entity_groups))
            .position(|pair| pair.code == 100)
            .map_or(record.len(), |at| at + entity_groups);
        let after = (record[..entity_end].iter())
            .rposition(|pair| BEFORE_WEIGHT.contains(&pair.code))
            .unwrap_or(entity_end.saturating_sub(1));
        let at = record.get(after).map_or(entity.len(), |pair| pair.end());
        out.extend_from_slice(&entity[..at]);
        out.extend_from_slice(b"370");
        out.extend_from_slice(self.eol);
        out.extend_from_slice(&value);
        out.extend_from_slice(&entity[at..]);
        Ok(out)
    }
}
