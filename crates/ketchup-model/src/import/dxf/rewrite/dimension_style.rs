//! The dimension style of a dimension or leader drawn or edited in Kečup, written with its
//! entity as the override every CAD reads (`DSTYLE` in the extended data of application
//! ACAD): another program that draws it anew, as AutoCAD does after any edit of it, then
//! draws it as Kečup did, not in the sizes, marks and unit of the drawing's own dimension
//! style (R1223og-AN-12). Its factor (DIMLFAC) makes the measured length of the line the
//! length of the model in a drawing placed with a scale (R1223og-AN-6).

use std::collections::BTreeMap;

use super::linetypes::TableRecords;
use super::retext::{number_of, style_of};
use super::{Drawing, Frame, number, take_handle};
use crate::underlay::dimension::{DimensionMark, DimensionStyle, DimensionTextPlace};
use crate::underlay::drawn::AddedObject;
use crate::underlay::edits::UnderlayEdits;
use crate::underlay::leader::Leader;
use crate::underlay::read_dimension::ReadDimension;
use crate::underlay::retext::TextEdit;
use crate::underlay::text::UnderlayText;

/// The application the overrides of a dimension style belong to.
pub(super) const ACAD: &[u8] = b"ACAD";

/// The value of a variable of a dimension style.
enum Variable {
    Real(f64),
    Whole(i16),
    Text(&'static [u8]),
    /// The handle of no block: of an arrow, the filled one every CAD draws without a block.
    NoBlock,
    /// The handle of a record of the drawing.
    Handle(Vec<u8>),
}

impl Drawing<'_> {
    /// The extended data that has a dimension drawn in `style`, one of an angle or a length,
    /// read as Kečup draws it, at the end of its entity `out` of the dimension style `named`;
    /// `new_styles` are the text styles written beside it, by name.
    pub(super) fn dimension_override(
        &self,
        out: &mut Vec<u8>,
        style: &DimensionStyle,
        (named, new_styles): (Option<&[u8]>, &BTreeMap<&'static str, u64>),
        angle: bool,
        frame: &Frame,
    ) {
        use Variable::{Handle, NoBlock, Real, Text, Whole};
        let length = |value: f64| Real(value / frame.mm_per_unit);
        let decimals = Whole(i16::from(style.decimals));
        let zeros = |trimmed: i16| Whole(if style.value.trims_zeros { trimmed } else { 0 });
        // An oblique stroke reaches its size to either side along both axes (DIMTSZ).
        let stroke = match style.mark {
            DimensionMark::Tick => style.mark_size_mm / std::f64::consts::SQRT_2 / 2.0,
            DimensionMark::Arrow => 0.0,
        };
        let place = match style.text_place {
            DimensionTextPlace::On => 0,
            // Below the line came with DXF 2007.
            DimensionTextPlace::Below if self.utf8 => 4,
            DimensionTextPlace::Above | DimensionTextPlace::Below => 1,
        };
        let mut variables = vec![
            // DIMPOST: nothing around the value.
            (3, Text(b"")),
            // DIMSCALE, DIMASZ, DIMEXO, DIMEXE and DIMRND.
            (40, Real(1.0)),
            (41, length(style.mark_size_mm)),
            (42, length(style.extension_gap_mm)),
            (44, length(style.extension_beyond_mm)),
            (45, Real(0.0)),
            // DIMTOL, DIMLIM, DIMTIH, DIMTOH and DIMTAD: the value alone, along its line.
            (71, Whole(0)),
            (72, Whole(0)),
            (73, Whole(0)),
            (74, Whole(0)),
            // DIMSE1 and DIMSE2: both extension lines.
            (75, Whole(0)),
            (76, Whole(0)),
            (77, Whole(place)),
            // DIMZIN: zeros at the end left out (8), or written.
            (78, zeros(8)),
            // DIMTXT, DIMTSZ, DIMLFAC, DIMGAP and DIMALT.
            (140, length(style.text_height_mm)),
            (142, length(stroke)),
            (144, Real(style.value.factor * frame.mm_per_unit)),
            (147, length(style.text_gap_mm)),
            (170, Whole(0)),
            // DIMSAH: one arrow for both ends.
            (173, Whole(0)),
        ];
        if self.subclassed {
            // DIMDEC.
            variables.push((271, decimals));
        }
        if self.lineweights {
            // DIMLUNIT, decimal, and DIMDSEP, both of DXF 2000.
            let separator = if style.value.point { b'.' } else { b',' };
            variables.push((277, Whole(2)));
            variables.push((278, Whole(i16::from(separator))));
            // DIMSD1 and DIMSD2: the dimension line whole.
            variables.extend([281, 282].map(|half| (half, Whole(0))));
            // DIMTXSTY: a text style of a fixed height would set its own in place of DIMTXT.
            if let Some(handle) = self.text_style_of(style, named, new_styles) {
                variables.push((340, Handle(handle)));
            }
            // DIMBLK, DIMBLK1 and DIMBLK2: the arrow drawn here, not a block the drawing's
            // style names, by its handle since DXF 2000 and by its name before.
            variables.extend([342, 343, 344].map(|arrow| (arrow, NoBlock)));
            if angle {
                // DIMAZIN, DIMADEC and DIMAUNIT, in degrees.
                variables.push((79, zeros(2)));
                variables.push((179, Whole(i16::from(style.decimals))));
                variables.push((275, Whole(0)));
            }
        } else {
            variables.extend([5, 6, 7].map(|arrow| (arrow, Text(b""))));
        }
        if self.utf8 {
            // DIMFXLON, of DXF 2007: extension lines from the points measured, not of one
            // length.
            variables.push((290, Whole(0)));
        }
        self.style_override(out, &variables);
    }

    /// The handle of the text style a dimension of the dimension style `named`, drawn in
    /// `style`, is to be written in: that of the font given it, or where the text style
    /// `named` has fixes a height, STANDARD or the first of the drawing that fixes none;
    /// `None` where the one of `named` will do.
    fn text_style_of(
        &self,
        style: &DimensionStyle,
        named: Option<&[u8]>,
        new_styles: &BTreeMap<&'static str, u64>,
    ) -> Option<Vec<u8>> {
        let mut text = UnderlayText::new(String::new(), [0.0; 2], style.text_height_mm);
        text.face = style.face();
        let given = style_of(&TextEdit::of(&text)).map(|(name, _)| name);
        if let Some(handle) = given.and_then(|given| new_styles.get(given)) {
            return Some(format!("{handle:X}").into_bytes());
        }
        let tables = 0..self.body_start.unwrap_or(self.pairs.len());
        let value = |(start, end): (usize, usize), code: i32| {
            let at = (start..end).find(|&index| self.pairs[index].code == code)?;
            Some(self.value(at).trim_ascii())
        };
        let number = |(start, end): (usize, usize), code| {
            number_of(self.source, &self.pairs[start..end], code)
        };
        let is = |record, name: &[u8]| {
            value(record, 2).is_some_and(|own| own.eq_ignore_ascii_case(name.trim_ascii()))
        };
        let styles = self.records_named(tables.clone(), &[b"STYLE"]);
        let fixed = |record| number(record, 40).is_some_and(|height| height != 0.0);
        let own = (self.records_named(tables, &[b"DIMSTYLE"]).into_iter())
            .find(|record| named.is_some_and(|named| is(*record, named)))
            .and_then(|record| value(record, 340));
        let own = (styles.iter().copied()).find(|record| match own {
            Some(handle) => value(*record, 5).is_some_and(|at| at.eq_ignore_ascii_case(handle)),
            None => is(*record, b"STANDARD"),
        });
        let written = (styles.iter().copied())
            .find(|record| given.is_some_and(|given| is(*record, given.as_bytes())));
        let free = || {
            // A record of shapes (70 bit 1) sets no text.
            let sets_text = |record| number(record, 70).is_none_or(|flags| flags % 2.0 == 0.0);
            (styles.iter().copied())
                .filter(|record| sets_text(*record) && !fixed(*record))
                .min_by_key(|record| !is(*record, b"STANDARD"))
        };
        let named = written.or_else(|| own.filter(|own| fixed(*own)).and_then(|_| free()))?;
        value(named, 5).map(<[u8]>::to_vec)
    }

    /// As [`Self::dimension_override`] of the arrow and text of `leader`.
    pub(super) fn leader_override(&self, out: &mut Vec<u8>, leader: &Leader, frame: &Frame) {
        let length = |value: f64| Variable::Real(value / frame.mm_per_unit);
        let mut variables = vec![
            (40, Variable::Real(1.0)),
            (41, length(leader.mark_size_mm)),
            (140, length(leader.text_height_mm)),
        ];
        if self.lineweights {
            // DIMLDRBLK.
            variables.push((341, Variable::NoBlock));
        } else {
            variables.extend([5, 6].map(|arrow| (arrow, Variable::Text(b""))));
        }
        self.style_override(out, &variables);
    }

    fn style_override(&self, out: &mut Vec<u8>, variables: &[(i16, Variable)]) {
        self.push_pair(out, 1001, ACAD);
        self.push_pair(out, 1000, b"DSTYLE");
        self.push_pair(out, 1002, b"{");
        for (variable, value) in variables {
            self.push_pair(out, 1070, variable.to_string().as_bytes());
            match value {
                Variable::Real(value) => self.push_pair(out, 1040, number(*value).as_bytes()),
                Variable::Whole(value) => self.push_pair(out, 1070, value.to_string().as_bytes()),
                Variable::Text(value) => self.push_pair(out, 1000, value),
                Variable::NoBlock => self.push_pair(out, 1005, b"0"),
                Variable::Handle(handle) => self.push_pair(out, 1005, handle),
            }
        }
        self.push_pair(out, 1002, b"}");
    }

    /// The APPID record of ACAD where `edits` has a dimension or leader written with an
    /// override and the drawing does not name that application: extended data of one it does
    /// not name is no valid drawing.
    pub(super) fn application_written(
        &self,
        edits: &UnderlayEdits,
        handles: &mut Option<u64>,
    ) -> Option<TableRecords> {
        // DXF 12 has no LEADER: one is written as its lines.
        let mut written = (edits.redimensioned_objects.iter())
            .filter(|(id, _)| !edits.removed_objects.contains(id))
            .map(|(_, now)| self.subclassed || !matches!(now, ReadDimension::Leader(_)))
            .chain(edits.added.iter().map(|added| match added {
                AddedObject::Dimension { .. }
                | AddedObject::Angular { .. }
                | AddedObject::Radial { .. }
                | AddedObject::Elevation { .. }
                | AddedObject::Redimensioned { .. } => true,
                AddedObject::Leader { .. } => self.subclassed,
                AddedObject::Drawn { .. }
                | AddedObject::Copy { .. }
                | AddedObject::Stretched { .. }
                | AddedObject::Reshaped { .. } => false,
            }));
        if self.names_acad || !written.any(|written| written) {
            return None;
        }
        let table = self.application_table.as_ref();
        self.table_records(b"APPID", table, 1, handles, |out, owner, handles| {
            self.push_pair(out, 0, b"APPID");
            if let Some(handle) = take_handle(handles) {
                self.push_pair(out, 5, format!("{handle:X}").as_bytes());
            }
            if self.subclassed {
                if let Some(owner) = owner {
                    self.push_pair(out, 330, owner);
                }
                self.push_pair(out, 100, b"AcDbSymbolTableRecord");
                self.push_pair(out, 100, b"AcDbRegAppTableRecord");
            }
            self.push_pair(out, 2, ACAD);
            self.push_pair(out, 70, b"0");
        })
    }
}
