//! The linetypes given in Kečup ([`UnderlayEdits::linetyped_objects`]) written as groups 6
//! and 48 of the entities' own records, kept or added, and each linetype they name that the
//! drawing does not define written into its LTYPE table: added to the table, or with the
//! table, or with a TABLES section holding it, where the drawing has none.
//!
//! The 48 written draws the line in AutoCAD as Kečup draws it: a linetype's pattern units
//! by the drawing's `$LTSCALE` and unit ([`Frame::pattern_units`]), and a linetype the
//! drawing defines with other lengths than Kečup's by the ratio of their lengths.

use std::ops::Range;

use super::{Drawing, DxfEditRefusal, EditedDxfError, Frame, number, pairs, take_handle};
use crate::tolerance::NEGLIGIBLE;
use crate::underlay::edits::UnderlayEdits;
use crate::underlay::linetypes::{BY_LAYER, CONTINUOUS, Linetype, ObjectLinetype};

/// The groups of an AcDbEntity that come before its 6.
const BEFORE_LINETYPE: [i32; 3] = [67, 410, 8];
/// The groups of an AcDbEntity that come before its 48.
const BEFORE_SCALE: [i32; 7] = [67, 410, 8, 6, 347, 62, 370];

impl Drawing<'_> {
    /// `entity`, the records of object `object` as written, with linetype `linetype`: its
    /// 6 named (unless it keeps its own), its 48 set where it is not 1 or the record has
    /// one. A scale in a drawing before DXF 13, which has no 48, is refused.
    pub(super) fn linetyped(
        &self,
        object: u32,
        entity: &[u8],
        linetype: &ObjectLinetype,
        edits: &UnderlayEdits,
        frame: &Frame,
    ) -> Result<Vec<u8>, EditedDxfError> {
        let own = self.group_number(entity, 48)?;
        // Kept or ByLayer, the line draws its own pattern by the scale; named, Kečup's.
        let scale = match linetype.name.as_deref() {
            None | Some(BY_LAYER | CONTINUOUS) => own.unwrap_or(1.0) * linetype.scale,
            Some(name) => {
                let ratio = match (edits.linetypes.get(name), self.linetypes.get(name)) {
                    (Some(given), Some(file)) => pattern_ratio(given, file),
                    _ => 1.0,
                };
                linetype.scale * frame.pattern_units * ratio
            }
        };
        let entity = match linetype.name.as_deref() {
            Some(name) => self.with_group(entity, 6, &self.name(name), &BEFORE_LINETYPE)?,
            None => entity.to_vec(),
        };
        if own.is_none() && (scale - 1.0).abs() <= NEGLIGIBLE {
            return Ok(entity);
        }
        if !self.subclassed {
            return Err(DxfEditRefusal::LinetypeScaleInDxf12 { object }.into());
        }
        self.with_group(&entity, 48, number(scale).as_bytes(), &BEFORE_SCALE)
    }

    /// The number of the first group `code` of the first record of `entity`, if it has one.
    fn group_number(&self, entity: &[u8], code: i32) -> Result<Option<f64>, EditedDxfError> {
        let pairs = pairs(entity)?;
        let record_end = (pairs.iter().skip(1))
            .position(|pair| pair.code == 0)
            .map_or(pairs.len(), |at| at + 1);
        Ok(pairs[..record_end]
            .iter()
            .find(|pair| pair.code == code)
            .and_then(|pair| std::str::from_utf8(entity[pair.value()].trim_ascii()).ok())
            .and_then(|text| text.parse::<f64>().ok())
            .filter(|value| value.is_finite() && *value > 0.0))
    }

    /// The LTYPE records of the linetypes the objects of `edits` still there name that the
    /// drawing does not define, and where they go: before the LTYPE table's `ENDTAB`; else
    /// in a table of their own at the end of the TABLES section; else in a TABLES section
    /// of its own before the BLOCKS or ENTITIES section. Each record takes a handle where
    /// the drawing has them.
    pub(super) fn linetypes_written(
        &self,
        edits: &UnderlayEdits,
        handles: &mut Option<u64>,
    ) -> Option<(Range<usize>, Vec<u8>)> {
        let mut names = edits
            .linetyped_objects
            .iter()
            .filter(|(id, _)| !edits.removed_objects.contains(id))
            .filter_map(|(_, linetype)| linetype.name.as_deref())
            .filter(|name| !self.linetypes.contains_key(*name))
            .filter_map(|name| Some((name, edits.linetypes.get(name)?)))
            .collect::<Vec<_>>();
        names.sort_by_key(|(name, _)| *name);
        names.dedup_by_key(|(name, _)| *name);
        if names.is_empty() {
            return None;
        }
        let (at, owner, table) = match &self.linetype_table {
            Some((endtab, owner)) => (*endtab, owner.clone(), false),
            None => (self.tables_end.or(self.body_start)?, None, true),
        };
        let mut out = Vec::new();
        let in_section = table && self.tables_end.is_none();
        if in_section {
            self.push_pair(&mut out, 0, b"SECTION");
            self.push_pair(&mut out, 2, b"TABLES");
        }
        let owner = if table {
            let handle = take_handle(handles);
            self.push_pair(&mut out, 0, b"TABLE");
            self.push_pair(&mut out, 2, b"LTYPE");
            if let Some(handle) = handle {
                self.push_pair(&mut out, 5, format!("{handle:X}").as_bytes());
            }
            if self.subclassed {
                self.push_pair(&mut out, 330, b"0");
                self.push_pair(&mut out, 100, b"AcDbSymbolTable");
            }
            self.push_pair(&mut out, 70, names.len().to_string().as_bytes());
            handle.map(|handle| format!("{handle:X}").into_bytes())
        } else {
            owner
        };
        for (name, linetype) in names {
            self.linetype_record(&mut out, name, linetype, owner.as_deref(), handles);
        }
        if table {
            self.push_pair(&mut out, 0, b"ENDTAB");
        }
        if in_section {
            self.push_pair(&mut out, 0, b"ENDSEC");
        }
        let start = self.pairs[at].start();
        Some((start..start, out))
    }

    /// Writes the LTYPE record of `linetype` named `name` to `out`, owned by the table of
    /// handle `owner`.
    fn linetype_record(
        &self,
        out: &mut Vec<u8>,
        name: &str,
        linetype: &Linetype,
        owner: Option<&[u8]>,
        handles: &mut Option<u64>,
    ) {
        self.push_pair(out, 0, b"LTYPE");
        if let Some(handle) = take_handle(handles) {
            self.push_pair(out, 5, format!("{handle:X}").as_bytes());
        }
        if self.subclassed {
            if let Some(owner) = owner {
                self.push_pair(out, 330, owner);
            }
            self.push_pair(out, 100, b"AcDbSymbolTableRecord");
            self.push_pair(out, 100, b"AcDbLinetypeTableRecord");
        }
        self.push_pair(out, 2, &self.name(name));
        self.push_pair(out, 70, b"0");
        self.push_pair(out, 3, &self.text(&linetype.description));
        self.push_pair(out, 72, b"65");
        self.push_pair(out, 73, linetype.pattern.len().to_string().as_bytes());
        let total = linetype
            .pattern
            .iter()
            .map(|length| length.abs())
            .sum::<f64>();
        self.push_pair(out, 40, number(total).as_bytes());
        for length in &linetype.pattern {
            self.push_pair(out, 49, number(*length).as_bytes());
            if self.subclassed {
                self.push_pair(out, 74, b"0");
            }
        }
    }

    /// `entity` with the value of group `code` of its first record `value`: set where the
    /// record has the group, else put after the last of its AcDbEntity groups `before`, or
    /// its handle and owner where it has none of them.
    pub(super) fn with_group(
        &self,
        entity: &[u8],
        code: i32,
        value: &[u8],
        before: &[i32],
    ) -> Result<Vec<u8>, EditedDxfError> {
        let pairs = pairs(entity)?;
        let record_end = (pairs.iter().skip(1))
            .position(|pair| pair.code == 0)
            .map_or(pairs.len(), |at| at + 1);
        let record = &pairs[..record_end];
        let mut out = Vec::with_capacity(entity.len() + 16);
        if let Some(own) = record.iter().find(|pair| pair.code == code) {
            out.extend_from_slice(&entity[..own.value().start]);
            out.extend_from_slice(value);
            out.extend_from_slice(self.eol);
            out.extend_from_slice(&entity[own.end()..]);
            return Ok(out);
        }
        let entity_groups = record
            .iter()
            .position(|pair| pair.code == 100)
            .map_or(0, |at| at + 1);
        let entity_end = (record.iter().skip(entity_groups))
            .position(|pair| pair.code == 100)
            .map_or(record.len(), |at| at + entity_groups);
        let after = (record[..entity_end].iter())
            .rposition(|pair| before.contains(&pair.code))
            .unwrap_or(entity_end.saturating_sub(1));
        let at = record.get(after).map_or(entity.len(), |pair| pair.end());
        out.extend_from_slice(&entity[..at]);
        self.push_pair(&mut out, code, value);
        out.extend_from_slice(&entity[at..]);
        Ok(out)
    }
}

/// How many times the lengths of `file`'s pattern `given`'s are, so a scale draws the one
/// as long as the other.
fn pattern_ratio(given: &Linetype, file: &[f64]) -> f64 {
    let total = |pattern: &[f64]| pattern.iter().map(|length| length.abs()).sum::<f64>();
    let file = total(file);
    if file > 0.0 {
        total(&given.pattern) / file
    } else {
        1.0
    }
}
