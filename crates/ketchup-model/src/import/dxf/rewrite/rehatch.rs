//! The hatches changed in Kečup ([`UnderlayEdits::rehatched_objects`], Peťo 2026-12-08 bod 11)
//! written into their HATCH entities, kept or added: the boundary as polyline paths, and
//! painted solid (70 = 1) or drawn in the pattern named (2) at its angle (52) and scale (41)
//! by its lines (53, 43-46, 79, 49) as placed, in the drawing's units, which a reader draws
//! from. The entity's own groups before its AcDbHatch ones (handle, owner, layer, color) and
//! its extended data stay; a boundary it followed is let go (71 = 0).
//!
//! [`UnderlayEdits::rehatched_objects`]: crate::underlay::edits::UnderlayEdits

use super::{Drawing, DxfEditRefusal, EditedDxfError, Frame, number, pairs};
use crate::underlay::hatch_pattern::standard_patterns;
use crate::underlay::rehatch::Hatch;

impl Drawing<'_> {
    /// `entity`, the records of hatch object `object` as written, drawn as `hatch` is.
    pub(super) fn rehatched(
        &self,
        object: u32,
        entity: &[u8],
        hatch: &Hatch,
        frame: &Frame,
    ) -> Result<Vec<u8>, EditedDxfError> {
        let pairs = pairs(entity)?;
        let record_end = (pairs.iter().skip(1))
            .position(|pair| pair.code == 0)
            .map_or(pairs.len(), |at| at + 1);
        let record = &pairs[..record_end];
        let kind = record
            .first()
            .map_or(&b""[..], |pair| entity[pair.value()].trim_ascii());
        if !kind.eq_ignore_ascii_case(b"HATCH") {
            return Err(DxfEditRefusal::NotMappable {
                object,
                kind: String::from_utf8_lossy(kind).into_owned(),
            }
            .into());
        }
        // The head: up to its elevation point, the first of its AcDbHatch groups; the tail:
        // its extended data.
        let body = (record.iter())
            .position(|pair| pair.code == 10)
            .unwrap_or(record.len())
            .max(1);
        let tail = (record.iter())
            .position(|pair| pair.code == 1001)
            .unwrap_or(record.len())
            .max(body);
        let elevation = (record.iter())
            .find(|pair| pair.code == 30)
            .map_or(&b"0"[..], |pair| entity[pair.value()].trim_ascii());
        let mut out = Vec::with_capacity(entity.len() + 512);
        out.extend_from_slice(&entity[..record[body - 1].end()]);
        self.hatch_body(&mut out, hatch, frame, elevation);
        let record_end_byte = record.last().map_or(0, |pair| pair.end());
        if let Some(first) = record.get(tail) {
            out.extend_from_slice(&entity[first.start()..record_end_byte]);
        }
        out.extend_from_slice(&entity[record_end_byte..]);
        Ok(out)
    }

    /// The AcDbHatch groups of `hatch` from its elevation point on, at Z `elevation`.
    fn hatch_body(&self, out: &mut Vec<u8>, hatch: &Hatch, frame: &Frame, elevation: &[u8]) {
        let mut pair = |code: i32, value: &[u8]| self.push_pair(out, code, value);
        pair(10, b"0");
        pair(20, b"0");
        pair(30, elevation);
        pair(210, b"0");
        pair(220, b"0");
        pair(230, b"1");
        pair(2, &self.name(hatch.pattern_name()));
        pair(70, if hatch.pattern.is_none() { b"1" } else { b"0" });
        pair(71, b"0");
        pair(91, hatch.rings_mm.len().to_string().as_bytes());
        for (at, ring) in hatch.rings_mm.iter().enumerate() {
            // Polyline (2), the first also external (1) and outermost (16).
            pair(92, if at == 0 { b"19" } else { b"2" });
            pair(72, b"0");
            pair(73, b"1");
            pair(93, ring.len().to_string().as_bytes());
            for corner in ring {
                let [x, y] = frame.point(*corner);
                pair(10, number(x).as_bytes());
                pair(20, number(y).as_bytes());
            }
            pair(97, b"0");
        }
        // Odd parity: the area inside an odd number of its rings.
        pair(75, b"0");
        let Some(pattern) = &hatch.pattern else {
            pair(76, b"1");
            pair(98, b"0");
            return;
        };
        // Predefined in acad.pat, else custom, of a .PAT file.
        let predefined = (standard_patterns().iter())
            .any(|known| known.name.eq_ignore_ascii_case(&pattern.name));
        pair(76, if predefined { b"1" } else { b"2" });
        pair(52, number(hatch.angle_deg.rem_euclid(360.0)).as_bytes());
        pair(41, number(hatch.scale).as_bytes());
        pair(77, b"0");
        let lines = pattern.placed(hatch.scale, hatch.angle_deg);
        pair(78, lines.len().to_string().as_bytes());
        let length = |mm: f64| number(mm / frame.mm_per_unit);
        for line in &lines {
            let [x, y] = frame.point([
                line.base_mm[0] + hatch.origin_mm[0],
                line.base_mm[1] + hatch.origin_mm[1],
            ]);
            pair(53, number(line.angle_deg.rem_euclid(360.0)).as_bytes());
            pair(43, number(x).as_bytes());
            pair(44, number(y).as_bytes());
            pair(45, length(line.offset_mm[0]).as_bytes());
            pair(46, length(line.offset_mm[1]).as_bytes());
            pair(79, line.dashes_mm.len().to_string().as_bytes());
            for dash in &line.dashes_mm {
                pair(49, length(*dash).as_bytes());
            }
        }
        pair(98, b"0");
    }
}
