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

/// Records written into a table of the drawing: before the `ENDTAB` of the one it has (the
/// pair), or as a new table ([`Drawing::tables_written`]).
pub(super) enum TableRecords {
    Into(usize, Vec<u8>),
    New(Vec<u8>),
}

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
    /// drawing does not define ([`Self::table_records`]).
    pub(super) fn linetypes_written(
        &self,
        edits: &UnderlayEdits,
        handles: &mut Option<u64>,
    ) -> Option<TableRecords> {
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
        let table = self.linetype_table.as_ref();
        self.table_records(
            b"LTYPE",
            table,
            names.len(),
            handles,
            |out, owner, handles| {
                for (name, linetype) in names {
                    self.linetype_record(out, name, linetype, owner, handles);
                }
            },
        )
    }

    /// `count` records of table `kind`, which `records` writes owned by the table of the
    /// handle it is given: into `table`, the drawing's own (its `ENDTAB` and handle), else
    /// into a new one, which takes a handle before them. Each record takes a handle where
    /// the drawing has them. None where a new table has nowhere to go
    /// ([`Self::tables_written`]).
    pub(super) fn table_records(
        &self,
        kind: &[u8],
        table: Option<&(usize, Option<Vec<u8>>)>,
        count: usize,
        handles: &mut Option<u64>,
        records: impl FnOnce(&mut Vec<u8>, Option<&[u8]>, &mut Option<u64>),
    ) -> Option<TableRecords> {
        let mut out = Vec::new();
        if let Some((endtab, owner)) = table {
            records(&mut out, owner.as_deref(), handles);
            return Some(TableRecords::Into(*endtab, out));
        }
        self.tables_end.or(self.body_start)?;
        let handle = take_handle(handles);
        self.push_pair(&mut out, 0, b"TABLE");
        self.push_pair(&mut out, 2, kind);
        if let Some(handle) = handle {
            self.push_pair(&mut out, 5, format!("{handle:X}").as_bytes());
        }
        if self.subclassed {
            self.push_pair(&mut out, 330, b"0");
            self.push_pair(&mut out, 100, b"AcDbSymbolTable");
        }
        self.push_pair(&mut out, 70, count.to_string().as_bytes());
        let owner = handle.map(|handle| format!("{handle:X}").into_bytes());
        records(&mut out, owner.as_deref(), handles);
        self.push_pair(&mut out, 0, b"ENDTAB");
        Some(TableRecords::New(out))
    }

    /// Where the records of `tables` go: before the `ENDTAB` of the drawing's table; a new
    /// table at the end of the TABLES section, else in a TABLES section of its own before
    /// the BLOCKS or ENTITIES section, the new tables together.
    pub(super) fn tables_written(
        &self,
        tables: impl IntoIterator<Item = Option<TableRecords>>,
    ) -> Vec<(Range<usize>, Vec<u8>)> {
        let mut edits = Vec::new();
        let mut new = Vec::new();
        for table in tables.into_iter().flatten() {
            match table {
                TableRecords::Into(endtab, records) => {
                    let at = self.pairs[endtab].start();
                    edits.push((at..at, records));
                }
                TableRecords::New(table) => new.extend(table),
            }
        }
        let Some(at) = self
            .tables_end
            .or(self.body_start)
            .filter(|_| !new.is_empty())
        else {
            return edits;
        };
        let in_section = self.tables_end.is_none();
        let mut out = Vec::new();
        if in_section {
            self.push_pair(&mut out, 0, b"SECTION");
            self.push_pair(&mut out, 2, b"TABLES");
        }
        out.extend(new);
        if in_section {
            self.push_pair(&mut out, 0, b"ENDSEC");
        }
        let start = self.pairs[at].start();
        edits.push((start..start, out));
        edits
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
