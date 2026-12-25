//! The dimension style of a dimension or leader drawn or edited in Kečup, written with its
//! entity as the override every CAD reads (`DSTYLE` in the extended data of application
//! ACAD): another program that draws it anew, as AutoCAD does after any edit of it, then
//! draws it as Kečup did, not in the sizes, marks and unit of the drawing's own dimension
//! style (R1223og-AN-12). Its factor (DIMLFAC) makes the measured length of the line the
//! length of the model in a drawing placed with a scale (R1223og-AN-6).

use super::linetypes::TableRecords;
use super::{Drawing, Frame, number, take_handle};
use crate::underlay::dimension::{DimensionMark, DimensionStyle, DimensionTextPlace};
use crate::underlay::drawn::AddedObject;
use crate::underlay::edits::UnderlayEdits;
use crate::underlay::leader::Leader;
use crate::underlay::read_dimension::ReadDimension;

/// The application the overrides of a dimension style belong to.
pub(super) const ACAD: &[u8] = b"ACAD";

/// The value of a variable of a dimension style.
enum Variable {
    Real(f64),
    Whole(i16),
    Text(&'static [u8]),
    /// The handle of no block: of an arrow, the filled one every CAD draws without a block.
    NoBlock,
}

impl Drawing<'_> {
    /// The extended data that has a dimension drawn in `style`, one of an angle or a length,
    /// read as Kečup draws it, at the end of its entity `out`.
    pub(super) fn dimension_override(
        &self,
        out: &mut Vec<u8>,
        style: &DimensionStyle,
        angle: bool,
        frame: &Frame,
    ) {
        use Variable::{NoBlock, Real, Text, Whole};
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
        self.style_override(out, &variables);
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
