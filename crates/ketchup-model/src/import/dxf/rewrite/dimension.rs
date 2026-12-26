//! Linear dimensions drawn or edited in Kečup (Peťo 2026-12-08, bod 9) written as the
//! DIMENSION entities a CAD reads: a rotated dimension (type 0) with its points 10, 11, 13
//! and 14, its value (42) and direction (50), and a block `*D<n>` of its own that draws what
//! [`LinearDimension::drawing`] makes, on layer 0 ByBlock so it takes the dimension's layer
//! and colour. An angular one is written as one by three points (type 5) with its vertex
//! (15) and its value in radians, a radius (type 4) or diameter (type 3) one with the
//! point of its circle (15) and its leader length (40), an elevation mark as a Y ordinate
//! one (type 6) from its datum (10) to its tip (13) with its level as its text. Each carries
//! the style it is drawn in ([`super::dimension_style`]).

use std::collections::BTreeSet;

use super::retext::style_of;
use super::{Drawing, DxfEditRefusal, Frame, NewBlocks, Out, number, take_handle};
use crate::underlay::angular_dimension::AngularDimension;
use crate::underlay::dimension::{DimensionDrawing, LinearDimension};
use crate::underlay::elevation_mark::{ElevationGrip, ElevationMark};
use crate::underlay::leader::Leader;
use crate::underlay::radial_dimension::{RadialDimension, RadialKind};
use crate::underlay::read_dimension::ReadDimension;
use crate::underlay::retext::TextEdit;

/// A dimension drawn or edited in Kečup, as it is written.
#[derive(Clone, Copy)]
pub(super) enum Measured<'d> {
    Linear(&'d LinearDimension),
    Angular(&'d AngularDimension),
    Radial(&'d RadialDimension),
    Elevation(&'d ElevationMark),
}

impl<'d> Measured<'d> {
    /// A dimension of the drawing edited as it is written; `Err` with a leader, which is
    /// written as one ([`Drawing::leader_entities`]).
    pub(super) fn of(dimension: &'d ReadDimension) -> Result<Self, &'d Leader> {
        Ok(match dimension {
            ReadDimension::Linear(dimension) => Self::Linear(dimension),
            ReadDimension::Angular(dimension) => Self::Angular(dimension),
            ReadDimension::Radial(dimension) => Self::Radial(dimension),
            ReadDimension::Elevation(mark) => Self::Elevation(mark),
            ReadDimension::Leader(leader) => return Err(leader),
        })
    }
}

/// Where a dimension's entity takes what it has besides its dimension data from.
pub(super) enum DimensionHead<'r> {
    /// A new entity on the layer of that name.
    New(&'r str),
    /// The drawing's DIMENSION `entity`, which keeps its handle, owner, layer, style and
    /// dimension style, without what it names of the `removed` handles; as a copy, with
    /// handles of its own and none of its reactors.
    Of {
        entity: usize,
        copy: bool,
        removed: &'r BTreeSet<u64>,
    },
}

/// The groups of a DIMENSION that are its dimension data, written anew.
fn is_dimension_data(code: i32) -> bool {
    matches!(
        code,
        1 | 2 | 3 | 10..=16 | 20..=26 | 30..=36 | 40..=42 | 50..=53 | 70..=75 | 210 | 220 | 230 | 280
    )
}

impl Drawing<'_> {
    /// The DIMENSION entity of `dimension`, of the underlay's millimetres, with `head`, and
    /// the block it draws, added to `blocks`. The entity takes the next handle first.
    pub(super) fn dimension_entity(
        &self,
        object: u32,
        dimension: Measured<'_>,
        head: &DimensionHead<'_>,
        frame: &Frame,
        handles: &mut Option<u64>,
        blocks: &mut NewBlocks,
    ) -> Result<Vec<u8>, DxfEditRefusal> {
        let mut out = Vec::new();
        let mut style = None;
        match *head {
            DimensionHead::New(layer) => {
                self.push_pair(&mut out, 0, b"DIMENSION");
                if let Some(handle) = take_handle(handles) {
                    self.push_pair(&mut out, 5, format!("{handle:X}").as_bytes());
                }
                if self.subclassed {
                    if let Some(owner) = &self.owner {
                        self.push_pair(&mut out, 330, owner);
                    }
                    self.push_pair(&mut out, 100, b"AcDbEntity");
                }
                self.push_pair(&mut out, 8, &self.layer_bytes(layer));
            }
            DimensionHead::Of {
                entity,
                copy,
                removed,
            } => {
                let entity = &self.entities[entity];
                if entity.records.len() != 1 || entity.records[0].1 != "DIMENSION" {
                    return Err(DxfEditRefusal::NotMappable {
                        object,
                        kind: entity.records[0].1.clone(),
                    });
                }
                let mut kept = Vec::new();
                for index in entity.pairs.clone() {
                    let code = self.pairs[index].code;
                    if code >= 1000 {
                        break;
                    }
                    if code == 3 && style.is_none() {
                        style = Some(self.value(index).to_vec());
                    }
                    let entity_marker =
                        code == 100 && self.value(index).eq_ignore_ascii_case(b"AcDbEntity");
                    if (code == 100 && !entity_marker) || is_dimension_data(code) {
                        continue;
                    }
                    kept.push(Out::Raw(index));
                }
                self.drop_references("DIMENSION", &mut kept, removed);
                let own = copy.then(|| take_handle(handles));
                let copy = own.map(|own| (own, own, entity.handle));
                self.write_record(&mut out, &kept, copy);
            }
        }
        let drawing = match dimension {
            Measured::Linear(dimension) => dimension.drawing(),
            Measured::Angular(dimension) => dimension.drawing(),
            Measured::Radial(dimension) => dimension.drawing(),
            Measured::Elevation(mark) => mark.drawing(),
        };
        let name = self.drawn_dimension_block(&drawing, frame, handles, blocks)?;
        let subclass = |out: &mut Vec<u8>, name: &[u8]| {
            if self.subclassed {
                self.push_pair(out, 100, name);
            }
        };
        let point = |out: &mut Vec<u8>, code: i32, at: [f64; 2]| {
            let [x, y] = frame.point(at);
            self.push_pair(out, code, number(x).as_bytes());
            self.push_pair(out, code + 10, number(y).as_bytes());
            self.push_pair(out, code + 20, b"0");
        };
        subclass(&mut out, b"AcDbDimension");
        self.push_pair(&mut out, 2, name.as_bytes());
        let (text_override, text_middle, on_line) = match dimension {
            Measured::Linear(dimension) => (
                dimension.text_override.clone(),
                dimension.text_middle(),
                dimension.ends()[1],
            ),
            Measured::Angular(dimension) => (
                dimension.text_override.clone(),
                dimension.text_middle(),
                dimension.arc_mm,
            ),
            Measured::Radial(dimension) => (
                dimension.text_override.clone(),
                dimension.text_middle(),
                dimension.start(),
            ),
            // Its value is the rise in drawing units; the level in metres is its text.
            Measured::Elevation(mark) => (mark.text(), mark.text_middle(), mark.datum_mm),
        };
        point(&mut out, 10, on_line);
        point(&mut out, 11, text_middle);
        // Rotated (0), diameter (3), radius (4), angular by three points (5) or Y ordinate
        // (6), its block its own (32), its text where 11 puts it (128).
        let flags: &[u8] = match dimension {
            Measured::Linear(_) => b"160",
            Measured::Radial(RadialDimension {
                kind: RadialKind::Diameter,
                ..
            }) => b"163",
            Measured::Radial(_) => b"164",
            Measured::Angular(_) => b"165",
            Measured::Elevation(_) => b"166",
        };
        self.push_pair(&mut out, 70, flags);
        if !text_override.is_empty() {
            // Read as the letters of an MTEXT.
            self.push_pair(&mut out, 1, &self.mtext(&text_override));
        }
        let named = style.or_else(|| self.dimension_style());
        if let Some(style) = &named {
            self.push_pair(&mut out, 3, style);
        }
        match dimension {
            Measured::Linear(dimension) => {
                let measured = dimension.measurement() / frame.mm_per_unit;
                self.push_pair(&mut out, 42, number(measured).as_bytes());
                subclass(&mut out, b"AcDbAlignedDimension");
                point(&mut out, 13, dimension.first_mm);
                point(&mut out, 14, dimension.second_mm);
                let angle = dimension.angle_deg.rem_euclid(360.0);
                self.push_pair(&mut out, 50, number(angle).as_bytes());
                subclass(&mut out, b"AcDbRotatedDimension");
            }
            Measured::Angular(dimension) => {
                // A drawing records an angle in radians.
                let measured = dimension.measurement().to_radians();
                self.push_pair(&mut out, 42, number(measured).as_bytes());
                subclass(&mut out, b"AcDb3PointAngularDimension");
                point(&mut out, 13, dimension.first_mm);
                point(&mut out, 14, dimension.second_mm);
                point(&mut out, 15, dimension.vertex_mm);
            }
            Measured::Radial(dimension) => {
                let measured = dimension.measurement() / frame.mm_per_unit;
                self.push_pair(&mut out, 42, number(measured).as_bytes());
                let name: &[u8] = match dimension.kind {
                    RadialKind::Radius => b"AcDbRadialDimension",
                    RadialKind::Diameter => b"AcDbDiametricDimension",
                };
                subclass(&mut out, name);
                point(&mut out, 15, dimension.chord_mm);
                let leader = dimension.text_beyond_mm.max(0.0) / frame.mm_per_unit;
                self.push_pair(&mut out, 40, number(leader).as_bytes());
            }
            Measured::Elevation(mark) => {
                let measured = mark.rise_mm() / frame.mm_per_unit;
                self.push_pair(&mut out, 42, number(measured).as_bytes());
                subclass(&mut out, b"AcDbOrdinateDimension");
                point(&mut out, 13, mark.point_mm);
                point(&mut out, 14, mark.grip(ElevationGrip::Text));
            }
        }
        let (style, angle) = match dimension {
            Measured::Linear(dimension) => (&dimension.style, false),
            Measured::Angular(dimension) => (&dimension.style, true),
            Measured::Radial(dimension) => (&dimension.style, false),
            Measured::Elevation(mark) => (&mark.style, false),
        };
        let named = named.as_deref();
        let handles = &blocks.text_styles;
        self.dimension_override(&mut out, style, (named, handles), angle, frame);
        Ok(out)
    }

    /// A new block `*D<n>` drawing `drawing`, added to `blocks` with its block record in
    /// the drawings that have them; its name.
    fn drawn_dimension_block(
        &self,
        drawing: &DimensionDrawing,
        frame: &Frame,
        handles: &mut Option<u64>,
        blocks: &mut NewBlocks,
    ) -> Result<String, DxfEditRefusal> {
        let text = &drawing.text;
        let characters = self.text_characters(&text.text);
        if characters > super::super::MAX_DXF_LINE_CHARS {
            return Err(DxfEditRefusal::DrawnTextTooLong {
                starts: text.text.chars().take(20).collect(),
                characters,
                written: None,
            });
        }
        let name = format!("*D{}", blocks.next_dimension);
        blocks.next_dimension = blocks.next_dimension.saturating_add(1);
        let record = self.block_record(&name, handles, blocks);
        let owner = record.map(|handle| format!("{handle:X}").into_bytes());
        let out = &mut blocks.blocks;
        // The head of a record of the block, on layer 0, of colour `color` if any.
        let head = |out: &mut Vec<u8>, handles: &mut Option<u64>, kind: &[u8], color: bool| {
            self.push_pair(out, 0, kind);
            if let Some(handle) = take_handle(handles) {
                self.push_pair(out, 5, format!("{handle:X}").as_bytes());
            }
            if self.subclassed {
                if let Some(owner) = &owner {
                    self.push_pair(out, 330, owner);
                }
                self.push_pair(out, 100, b"AcDbEntity");
            }
            self.push_pair(out, 8, b"0");
            if color {
                // ByBlock: the dimension's own colour.
                self.push_pair(out, 62, b"0");
            }
        };
        let subclass = |out: &mut Vec<u8>, name: &[u8]| {
            if self.subclassed {
                self.push_pair(out, 100, name);
            }
        };
        let point = |out: &mut Vec<u8>, code: i32, at: [f64; 2]| {
            let [x, y] = frame.point(at);
            self.push_pair(out, code, number(x).as_bytes());
            self.push_pair(out, code + 10, number(y).as_bytes());
            self.push_pair(out, code + 20, b"0");
        };
        head(out, handles, b"BLOCK", false);
        subclass(out, b"AcDbBlockBegin");
        self.push_pair(out, 2, name.as_bytes());
        self.push_pair(out, 70, b"1");
        for code in [10, 20, 30] {
            self.push_pair(out, code, b"0");
        }
        self.push_pair(out, 3, name.as_bytes());
        for run in &drawing.lines {
            for piece in run.windows(2) {
                head(out, handles, b"LINE", true);
                subclass(out, b"AcDbLine");
                point(out, 10, piece[0]);
                point(out, 11, piece[1]);
            }
        }
        for arrow in &drawing.fills {
            if self.subclassed {
                // A solid hatch, which reads back as the fill it is.
                head(out, handles, b"HATCH", true);
                subclass(out, b"AcDbHatch");
                for code in [10, 20, 30, 210, 220] {
                    self.push_pair(out, code, b"0");
                }
                self.push_pair(out, 230, b"1");
                self.push_pair(out, 2, b"SOLID");
                for (code, value) in [(70, "1"), (71, "0"), (91, "1"), (92, "3")] {
                    self.push_pair(out, code, value.as_bytes());
                }
                for (code, value) in [(72, "0"), (73, "1"), (93, "3")] {
                    self.push_pair(out, code, value.as_bytes());
                }
                for corner in arrow {
                    let [x, y] = frame.point(*corner);
                    self.push_pair(out, 10, number(x).as_bytes());
                    self.push_pair(out, 20, number(y).as_bytes());
                }
                for (code, value) in [(97, "0"), (75, "0"), (76, "1"), (98, "0")] {
                    self.push_pair(out, code, value.as_bytes());
                }
            } else {
                // DXF 12 has no HATCH: a SOLID of its three corners, the last twice.
                head(out, handles, b"SOLID", true);
                for (code, corner) in [10, 11, 12, 13].into_iter().zip([0, 1, 2, 2]) {
                    point(out, code, arrow[corner]);
                }
            }
        }
        head(out, handles, b"TEXT", true);
        subclass(out, b"AcDbText");
        point(out, 10, text.anchor_mm);
        let height = text.height_mm / frame.mm_per_unit;
        self.push_pair(out, 40, number(height).as_bytes());
        self.push_pair(out, 1, &self.text(&text.text));
        let rotation = text.rotation_rad.to_degrees().rem_euclid(360.0);
        self.push_pair(out, 50, number(rotation).as_bytes());
        // In the text style of the font given it, as a text changed on the Text card is.
        if let Some((style, _)) = style_of(&TextEdit::of(text)) {
            self.push_pair(out, 7, &self.name(style));
        }
        // Centred (72 = 1) on its middle (73 = 2) at 11.
        self.push_pair(out, 72, b"1");
        point(out, 11, text.anchor_mm);
        subclass(out, b"AcDbText");
        self.push_pair(out, 73, b"2");
        head(out, handles, b"ENDBLK", false);
        subclass(out, b"AcDbBlockEnd");
        Ok(name)
    }

    /// A new BLOCK_RECORD named `name`, added to `blocks` in a drawing that has them; its
    /// handle.
    pub(super) fn block_record(
        &self,
        name: &str,
        handles: &mut Option<u64>,
        blocks: &mut NewBlocks,
    ) -> Option<u64> {
        let (_, table) = self.block_records.as_ref().filter(|_| self.subclassed)?;
        let handle = take_handle(handles)?;
        let out = &mut blocks.records;
        self.push_pair(out, 0, b"BLOCK_RECORD");
        self.push_pair(out, 5, format!("{handle:X}").as_bytes());
        if let Some(table) = table {
            self.push_pair(out, 330, table);
        }
        self.push_pair(out, 100, b"AcDbSymbolTableRecord");
        self.push_pair(out, 100, b"AcDbBlockTableRecord");
        self.push_pair(out, 2, name.as_bytes());
        Some(handle)
    }

    /// The name of the dimension style a new dimension is given: the drawing's STANDARD,
    /// else the first it has; none in a drawing without one.
    pub(super) fn dimension_style(&self) -> Option<Vec<u8>> {
        let mut first = None;
        let mut in_style = false;
        for (index, pair) in self.pairs.iter().enumerate() {
            match pair.code {
                0 => {
                    let value = self.value(index);
                    if value.eq_ignore_ascii_case(b"ENDTAB") && first.is_some() {
                        break;
                    }
                    in_style = value.eq_ignore_ascii_case(b"DIMSTYLE");
                }
                2 if in_style => {
                    let name = self.value(index);
                    if name.eq_ignore_ascii_case(b"STANDARD") {
                        return Some(name.to_vec());
                    }
                    first.get_or_insert_with(|| name.to_vec());
                }
                _ => {}
            }
        }
        first
    }

    /// The bytes the drawing writes the layer named `layer` in.
    pub(super) fn layer_bytes(&self, layer: &str) -> Vec<u8> {
        self.layers
            .iter()
            .find(|(name, _)| name == layer)
            .map_or_else(|| self.name(layer), |(_, raw)| raw.clone())
    }
}
