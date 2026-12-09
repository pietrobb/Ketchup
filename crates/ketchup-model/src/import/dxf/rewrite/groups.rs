//! The groups of objects made in Kečup (Peťo 2026-12-08, bod 15) written as GROUP objects
//! of the drawing: unnamed (`*A<n>`, as AutoCAD's quick group names them) and selectable, in
//! the `ACAD_GROUP` dictionary of the root dictionary, which is written when the drawing
//! has none. Their members get no reactor naming the group; AutoCAD and ezdxf read a group
//! by its member handles (340).

use super::{Drawing, ObjectEdits, hex, take_handle};

impl Drawing<'_> {
    /// Writes `groups`, each the handles of its members, as GROUP objects. A drawing before
    /// DXF 13, or without the OBJECTS section or its root dictionary, cannot hold them, nor
    /// can one whose `ACAD_GROUP` entry names no dictionary of it: they are left out.
    pub(super) fn groups_written(
        &self,
        groups: &[Vec<u64>],
        handles: &mut Option<u64>,
        edits: &mut ObjectEdits,
    ) {
        let Some(objects_end) = self.objects_end else {
            return;
        };
        let Some(&root_start) = self.objects.first() else {
            return;
        };
        if groups.is_empty()
            || !self.subclassed
            || !self.value(root_start).eq_ignore_ascii_case(b"DICTIONARY")
        {
            return;
        }
        let root = self.record_at(root_start);
        let Some(root_handle) = self.own_handle(&root) else {
            return;
        };
        let named = self
            .entry_of(&root, b"ACAD_GROUP")
            .map(|at| hex(self.value(at)));
        let dictionary = match named {
            Some(Some(handle)) => match self.object_of(handle, objects_end) {
                Some(record) => Some((handle, record)),
                None => return,
            },
            Some(None) => return,
            None => None,
        };
        // The next unnamed group's number, past those of the drawing.
        let mut number = dictionary.as_ref().map_or(1, |(_, record)| {
            record
                .clone()
                .filter(|index| self.pairs[*index].code == 3)
                .filter_map(|index| {
                    let name = self.value(index);
                    let digits = name
                        .strip_prefix(b"*A")
                        .or_else(|| name.strip_prefix(b"*a"))?;
                    (!digits.is_empty()).then_some(())?;
                    digits.iter().try_fold(0_u64, |number, digit| {
                        digit.is_ascii_digit().then(|| {
                            number
                                .saturating_mul(10)
                                .saturating_add(u64::from(digit - b'0'))
                        })
                    })
                })
                .max()
                .map_or(1, |last| last.saturating_add(1))
        });
        let dictionary_handle = match &dictionary {
            Some((handle, _)) => *handle,
            None => {
                let Some(handle) = take_handle(handles) else {
                    return;
                };
                handle
            }
        };
        let dictionary_hex = format!("{dictionary_handle:X}").into_bytes();
        let mut entries = Vec::new();
        let mut records = Vec::new();
        for members in groups {
            let Some(group) = take_handle(handles) else {
                return;
            };
            let group_hex = format!("{group:X}").into_bytes();
            self.push_pair(&mut entries, 3, format!("*A{number}").as_bytes());
            self.push_pair(&mut entries, 350, &group_hex);
            number = number.saturating_add(1);
            self.push_pair(&mut records, 0, b"GROUP");
            self.push_pair(&mut records, 5, &group_hex);
            self.reactor(&mut records, &dictionary_hex);
            self.push_pair(&mut records, 100, b"AcDbGroup");
            self.push_pair(&mut records, 300, b"");
            self.push_pair(&mut records, 70, b"1");
            self.push_pair(&mut records, 71, b"1");
            for member in members {
                self.push_pair(&mut records, 340, format!("{member:X}").as_bytes());
            }
        }
        let at = self.pairs[objects_end].start();
        match dictionary {
            Some((_, record)) => {
                let end = self.pairs[record.end - 1].end();
                edits.push((end..end, entries));
            }
            None => {
                let mut entry = Vec::new();
                self.push_pair(&mut entry, 3, b"ACAD_GROUP");
                self.push_pair(&mut entry, 350, &dictionary_hex);
                let end = self.pairs[root.end - 1].end();
                edits.push((end..end, entry));
                let mut added = Vec::new();
                self.push_pair(&mut added, 0, b"DICTIONARY");
                self.push_pair(&mut added, 5, &dictionary_hex);
                self.reactor(&mut added, format!("{root_handle:X}").as_bytes());
                self.push_pair(&mut added, 100, b"AcDbDictionary");
                self.push_pair(&mut added, 281, b"1");
                added.extend(entries);
                edits.push((at..at, added));
            }
        }
        edits.push((at..at, records));
    }
}
